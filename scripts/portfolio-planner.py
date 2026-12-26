"""Portfolio-scoped stdio MCP server for the embedded planner."""
import concurrent.futures
import contextlib
import fcntl
import hashlib
import tempfile
import stat
import threading
import time
import uuid
import json
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import re

WORKER = """You are the project worker for {}. Work only in this project.
Complete and verify the assignment below. Report changes, tests and blockers.
Do not delegate to another project or change unrelated files.\n"""


def display(text):
    return ''.join(c if c.isprintable() or c == '\n' else ' ' for c in text)


def identity(pid):
    # Linux process birth time survives exec but distinguishes reused PIDs.
    try:
        fields = Path(f'/proc/{pid}/stat').read_text(errors='replace').rsplit(')', 1)[1].split()
        if fields[0] in ('Z', 'X'):
            return None
        return Path('/proc/sys/kernel/random/boot_id').read_text().strip() + ':' + fields[19]
    except (FileNotFoundError, ProcessLookupError):
        return None


def private_file(path, flags):
    fd = os.open(path, flags | os.O_NOFOLLOW | os.O_NONBLOCK, 0o600)
    info = os.fstat(fd)
    if (not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid()
            or info.st_mode & 0o077 or info.st_nlink != 1):
        os.close(fd)
        raise ValueError('Unsafe activity file')
    return os.fdopen(fd, 'rb')


def activity(portfolio, change=None):
    root = Path(portfolio['projects'])
    for part in ('portfolio-agents', portfolio['session'], portfolio['id'], 'activity'):
        if not re.fullmatch('[a-zA-Z0-9_-]{1,64}', part):
            raise ValueError('Invalid scope')
        root /= part
        root.mkdir(mode=0o700, exist_ok=True)
        info = root.lstat()
        if (not stat.S_ISDIR(info.st_mode) or info.st_uid != os.getuid()
                or info.st_mode & (0o077 if part == 'activity' else 0o022)):
            raise ValueError('Unsafe activity directory')
    path = root / 'state.json'
    with private_file(root / 'state.lock', os.O_CREAT | os.O_RDWR) as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        scope = dict(version=1, session=portfolio['session'], portfolio=portfolio['id'])
        try:
            with private_file(path, os.O_RDONLY) as source:
                data = json.load(source)
        except FileNotFoundError:
            data = dict(scope, jobs=[], previews=[])
        if any(data[k] != v for k, v in scope.items()):
            raise ValueError('Invalid activity scope')
        before = json.dumps(data)
        now = int(time.time() * 1000)
        for job in data['jobs']:
            if job['status'] in ('submitted', 'running') and (
                    identity(job['owner_pid']) != job['owner_birth']):
                job.update(status='abandoned', finished_at=now)
        for item in data['previews']:
            if item['status'] == 'pending' and now >= item['expires_at']:
                item.update(status='expired', updated_at=now)
        result = change(data, now) if change else data
        for key in ('jobs', 'previews'):
            while len(data[key]) > 128:
                for i, row in enumerate(data[key]):
                    if row['status'] not in ('submitted', 'running', 'pending'):
                        del data[key][i]
                        break
                else:
                    raise ValueError('Activity capacity reached')
        if json.dumps(data) != before:
            tmp = root / '.planner.tmp'
            tmp.unlink(missing_ok=True)
            try:
                with os.fdopen(os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), 'w') as out:
                    json.dump(data, out)
                    out.flush()
                    os.fsync(out)
                os.replace(tmp, path)
                directory = os.open(root, os.O_DIRECTORY)
                try:
                    os.fsync(directory)
                finally:
                    os.close(directory)
            finally:
                tmp.unlink(missing_ok=True)
        return result


def update(portfolio, change):
    for attempt in range(51):
        try:
            return activity(portfolio, change)
        except BlockingIOError:
            if attempt == 50:
                raise ValueError('Activity store busy') from None
            time.sleep(.01)


def local_preview(member):
    target = 'projects/EVE/eve-convex'
    return (member and member['host'] is None and member['ssh_config'] is None
            and member['directory'] in ('~/' + target, str(Path.home() / target)))


LAUNCH_HINTS = {
    'flux-build': 'Check the Nix dependency build in the terminal',
    'flux-tests-codex-writer': 'Failed test agent_state::tests::codex_resume_checks_live_writer_and_allows_released_files',
    'flux-tests': 'Check failed Cargo tests in the terminal',
    'preparation': 'Check reviewed inputs and builds',
    'preflight': 'Check display, workspace and host readiness',
    'spawn': 'Check viewer executable and reservation',
    'placement': 'Inspect viewer and workspace before retry',
    'recovery': 'Inspect existing viewer and desktop binding',
    'attach-spawn': 'Check attach support and desktop binding',
    'attach-placement': 'Inspect attached viewer before retry',
}


def launch_status():
    unknown = dict(freshness='unknown')
    try:
        root = Path.home() / '.starflux-preview'
        info = root.lstat()
        if not (stat.S_ISDIR(info.st_mode) and info.st_uid == os.getuid()
                and stat.S_IMODE(info.st_mode) == 0o700):
            return unknown
        with private_file(root / 'latest', os.O_RDONLY) as source:
            if stat.S_IMODE(os.fstat(source.fileno()).st_mode) != 0o600:
                return unknown
            match = re.fullmatch(rb'([1-9][0-9]{12}) ([1-9][0-9]?) ([a-z-]+) (running|failed|interrupted|verified)'
                                 rb'(?: (wm|hypr):(occupied|pinned|viewer|slots|dock|count|peer|inventory)'
                                 rb':([0-9]{1,5}):([0-9]{1,5}):([0-9]{1,5}):([0-9]{1,5}):([A-Z-]))?\n',
                                 source.read(129))
            if not match or match.end() > 128:
                return unknown
            stamp, workspace, stage, outcome = (x.decode('ascii') for x in match.groups()[:4])
            details = {}
            if match[5]:
                if outcome != 'failed':
                    return unknown
                details = dict(backend=match[5].decode(), reason_code=match[6].decode(),
                               windows=int(match[7]), target=int(match[8]), pinned=int(match[9]),
                               panels=int(match[10]), slot=match[11].decode())
            age = time.time_ns() // 1_000_000 - int(stamp)
            if age < 0 or stage not in LAUNCH_HINTS or (
                    outcome == 'verified' and stage not in ('placement', 'attach-placement', 'recovery')):
                return unknown
            if outcome == 'running':
                try:
                    fcntl.flock(source, fcntl.LOCK_SH | fcntl.LOCK_NB)
                    outcome = 'interrupted'
                except BlockingIOError:
                    pass
            fresh = age < 900_000
            reason = {'running': 'Await placement checks', 'verified': 'Viewer placement checked only'}.get(
                outcome, LAUNCH_HINTS[stage])
            return dict(**details, attempt_ms=int(stamp), workspace=int(workspace), stage=stage,
                        outcome=outcome, reason=reason, freshness='current' if fresh else 'stale',
                        placement_verified=fresh and outcome == 'verified')
    except (OSError, ValueError):
        return unknown


WORKER_PREVIEW = 'Request desktop review of eve-convex on workspace 2 on the main monitor. Reply only STARFLUX_PREVIEW_REVIEW_V1.'
PREVIEW_REPLY = 'STARFLUX_PREVIEW_REVIEW_V1'


def worker_preview(portfolio, sender, cancel):
    def authorize():
        if cancel and cancel.is_set():
            raise concurrent.futures.CancelledError()
        current = list(members(portfolio))
        root = 'projects/star/starflux'
        if (sender not in current or sender['host'] is not None or sender['ssh_config'] is not None
                or sender['directory'] not in ('~/' + root, str(Path.home() / root))):
            raise ValueError('Expected current local STAR/FLUX worker')
        targets = [m['id'] for m in current if local_preview(m)]
        if len(targets) != 1:
            raise ValueError('Expected one local eve-convex portfolio member')
        return targets[0]

    key = authorize()
    row = preview(portfolio, key, {'project': key, 'workspace': 2}, authorize)
    return json.dumps({'preview': row})


def preview(portfolio, key, args, authorize=None):
    workspace = args.get('workspace')
    if (set(args) - {'project', 'workspace'} or 'workspace' in args and
            (type(workspace) is not int or not 1 <= workspace <= 99)):
        raise ValueError('Expected optional workspace 1–99')

    def create(data, now):
        if authorize and authorize() != key:
            raise ValueError('Portfolio changed')
        member = next((m for m in members(portfolio) if m['id'] == key), None)
        if not local_preview(member):
            raise ValueError('Expected registered local eve-convex project')
        for row in data['previews']:
            if row['status'] in ('pending', 'accepted') and now < row['expires_at']:
                if row['project'] != key or (authorize and row['workspace'] != 2):
                    raise ValueError('Preview already requested')
                return row
        row = dict(id=uuid.uuid4().hex, project=key, target='eve-convex', workspace=workspace,
                   status='pending', created_at=now, updated_at=now, expires_at=now + 300000)
        data['previews'].append(row)
        return row
    return update(portfolio, create)


# Only the trusted desktop calls prepare_nix. Delegation reads a receipt and
# never evaluates a flake, sources shell code, or asks a daemon to build.
NIX_PATHS = {"PATH", "PKG_CONFIG_PATH", "LIBCLANG_PATH", "LD_LIBRARY_PATH",
             "PYTHONPATH", "CMAKE_PREFIX_PATH", "GST_PLUGIN_SYSTEM_PATH_1_0",
             "ALSA_PLUGIN_DIR", "LIBGL_DRIVERS_PATH"}
STORE = re.compile(r"/nix/store/[0-9a-z]{32}-[A-Za-z0-9+._?=-]+(?:/[A-Za-z0-9+._?=-]+)*")


def pinned_tools(values):
    if not isinstance(values, dict) or "PATH" not in values or values.keys() - NIX_PATHS - {"BINDGEN_EXTRA_CLANG_ARGS"}:
        raise ValueError("Invalid Nix environment")
    for key, value in values.items():
        if not isinstance(value, str) or len(value) > 65536:
            raise ValueError("Invalid Nix variable")
        if key == "BINDGEN_EXTRA_CLANG_ARGS":
            if not value.startswith("-I"):
                raise ValueError("Unsupported bindgen flags")
            value = value[2:]
        for part in value.split(":"):
            path = Path(part)
            if (not STORE.fullmatch(part) or {"..", "."}.intersection(path.parts)
                    or str(path) != part or not path.is_dir()
                    or not path.resolve().is_relative_to("/nix/store")):
                raise ValueError(f"Missing or unsafe Nix {key}. Refresh in the desktop")
    return values


def nix_identity(key, directory):
    root = Path(directory).expanduser()
    if not root.is_absolute() or root.resolve(strict=True) != root or root == Path("/"):
        raise ValueError("Use a canonical local Nix project")
    hashes = []
    for name in ("flake.nix", "flake.lock"):
        path = root / name
        if not stat.S_ISREG(path.lstat().st_mode) or not 0 < path.stat().st_size <= 4194304:
            raise ValueError("Invalid Nix project files")
        hashes.append(hashlib.sha256(path.read_bytes()).hexdigest())
    return [key, str(root), *hashes]


def nix_receipt(projects, key):
    folder = projects / "worker-nix"
    try:
        info = folder.lstat()
    except FileNotFoundError:
        pass
    else:
        if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.getuid() or info.st_mode & 0o077:
            raise ValueError("Unsafe Nix state directory")
    return folder / (key + ".json")


# Fixed release policy. Neither the worker nor the checkout selects an executable.
PACKAGE_ROOT = "/home/bstar/projects/star/starflux"
PACKAGE_PINS = ["e8fbeab2c3ebfdb99451a8a62d9a79030b8e19f2a86f064822f8b68e74776a2f",
                "14f322fc7515056aecacfd2672dbb631e76756403d8a49ec3437e33c34dd9e43"]
PACKAGE_ARGS = ["build", "--offline", "--no-update-lock-file", "--no-accept-flake-config",
                "--no-link", ".#starflux"]
PACKAGE_REQUEST = "STARFLUX_PACKAGE_REVIEW_V1"
PACKAGE_STATUS = "STARFLUX_PACKAGE_STATUS_V1"


def package_source(destination=None):
    # A private non-Git snapshot includes unindexed modules. Traverse with
    # directory descriptors so a concurrent symlink swap cannot redirect reads.
    digest = hashlib.sha256()
    total = 0

    def visit(parent, name, relative):
        nonlocal total
        fd = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=parent)
        try:
            info = os.fstat(fd)
            if stat.S_ISDIR(info.st_mode):
                digest.update(json.dumps([str(relative)]).encode())
                if destination:
                    (destination / relative).mkdir()
                for child in sorted(os.listdir(fd)):
                    if child not in (".git", "__pycache__", "target"):
                        visit(fd, child, relative / child)
                return
            if not stat.S_ISREG(info.st_mode):
                raise ValueError("Invalid package input")
            with os.fdopen(fd, "rb", closefd=False) as stream:
                content = stream.read(16777217)
            total += len(content)
            if len(content) > 16777216 or total > 67108864:
                raise ValueError("Oversized package input")
            executable = bool(info.st_mode & 0o100)
            digest.update(json.dumps([str(relative), executable, hashlib.sha256(content).hexdigest()]).encode())
            if destination:
                output = destination / relative
                output.write_bytes(content)
                output.chmod(0o755 if executable else 0o644)
        finally:
            os.close(fd)

    root = os.open(PACKAGE_ROOT, os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        for name in ("flake.nix", "flake.lock", "Cargo.toml", "Cargo.lock", "LICENSE", "LICENSES",
                     "README.md", "src", "native", "terminal-client", "vendor", "scripts", "docs",
                     "examples", "themes", "testdata", "packaging"):
            visit(root, name, Path(name))
    finally:
        os.close(root)
    return digest.hexdigest()


def publish_receipt(receipt, data):
    with tempfile.NamedTemporaryFile(dir=receipt.parent, delete=False) as temp:
        temp.write(json.dumps(data).encode())
    os.replace(temp.name, receipt)


def package_nix(nix):
    if (not isinstance(nix, str) or not STORE.fullmatch(nix) or not nix.endswith("/bin/nix")
            or ".." in Path(nix).parts or not Path(nix).resolve(strict=True).is_relative_to("/nix/store")
            or not os.access(nix, os.X_OK)):
        raise ValueError("Missing pinned Nix")


def package_action(projects, member, mode, nix=None, approval=None):
    # Caller holds the same exclusive project lock as preparation/delegation.
    key = member["id"]
    if (str(Path(member["directory"]).expanduser()) != PACKAGE_ROOT or member["host"] is not None
            or nix_identity(key, PACKAGE_ROOT)[2:] != PACKAGE_PINS
            or not worker_tools(projects, member, "codex")):
        raise ValueError("Prepare the locked local STAR/FLUX project first")
    receipt = nix_receipt(projects, key)
    with private_file(receipt, os.O_RDONLY) as stream:
        raw = stream.read(1048577)
    data = json.loads(raw)

    def project_scope():
        config = (projects / (key + ".json")).read_bytes()
        saved = json.loads(config)
        session = saved.get("collection") or "default"
        if (saved["workspace"] != key or saved.get("host") is not None
                or str(Path(saved["directory"]).expanduser()) != PACKAGE_ROOT
                or not re.fullmatch("[a-zA-Z0-9_-]{1,64}", session)):
            raise ValueError("Changed package project")
        order = projects.parent / "sessions" / (session + ".order.json")
        categories = json.loads(order.read_text()).get("categories", {}) if order.exists() else {}
        group = categories.get("assignments", {}).get(key, "uncategorized")
        return hashlib.sha256(config + json.dumps([key, group]).encode()).hexdigest()

    scope = project_scope()
    source = package_source()
    previous = data.get("package", {})
    current = previous.get("source") == source and previous.get("scope") == scope
    status = previous.get("status") if current else "none"
    if status not in ("pending", "running", "failed", "succeeded"):
        status = "none"
    if status == "pending" and not 0 <= time.time() - previous["time"] < 600:
        status = "expired"
    if status == "running":
        # Holding the exclusive lock means the previous controller exited.
        status = "interrupted"

    def save(state):
        data["package"] = dict(status=state, source=source, scope=scope,
                               time=time.time(), generation=uuid.uuid4().hex)
        publish_receipt(receipt, data)

    if mode == PACKAGE_STATUS:
        return json.dumps(dict(target=".#starflux", source=source, status=status))
    if mode == PACKAGE_REQUEST:
        if status != "pending":
            save("pending")
        return json.dumps(dict(target=".#starflux", source=source, status="pending"))
    package_nix(nix)
    now = time.monotonic_ns()
    issued = str(now) if mode == "review" else (approval or "").partition("-")[0]
    context = json.dumps([source, scope, nix, status, issued]).encode()
    token = issued + "-" + hashlib.sha256(raw + context).hexdigest()
    if mode == "review":
        return [token, source, status, nix, " ".join(PACKAGE_ARGS)]
    if (mode != "build" or approval != token or not issued.isdecimal()
            or not 0 <= now - int(issued) < 300_000_000_000):
        raise ValueError("Stale package review")
    save("running")  # Consume before spawn, including failure and interruption.
    try:
        with tempfile.TemporaryDirectory(dir=receipt.parent) as tmp:
            snapshot = Path(tmp) / "source"
            snapshot.mkdir()
            if (package_source(snapshot) != source or nix_identity(key, snapshot)[2:] != PACKAGE_PINS
                    or project_scope() != scope):
                raise ValueError("Package changed")
            subprocess.run([nix, *PACKAGE_ARGS], cwd=snapshot, env={"HOME": tmp, "PATH": str(Path(nix).parent),
                           # Keep the desktop fetcher cache with an isolated HOME.
                           "XDG_CACHE_HOME": os.getenv("XDG_CACHE_HOME") or str(Path.home() / ".cache"),
                           "NIX_CONFIG": "experimental-features = nix-command flakes"},
                           stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                           stderr=subprocess.DEVNULL, check=True, timeout=3600)
    except BaseException:
        save("failed")
        raise
    save("succeeded")


def prepare_nix(projects, identity, mode, nix="nix", approval=None):
    key, directory, *_ = identity
    if mode not in ("prepare", "disable", "review", "build") or not re.fullmatch("[A-Za-z0-9_-]{1,32}", key):
        raise ValueError("Invalid Nix action")
    locks = projects / "portfolio-locks"
    locks.mkdir(mode=0o700, exist_ok=True)
    with (locks / (key + ".lock")).open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        receipt = nix_receipt(projects, key)
        if mode == "disable":
            receipt.unlink(missing_ok=True)
            return

        def check():
            config = json.loads((projects / (key + ".json")).read_text())
            if (config["workspace"] != key or config.get("host") is not None
                    or str(Path(config["directory"]).expanduser()) != directory
                    or nix_identity(key, directory) != identity
                    or projects.resolve().is_relative_to(Path(directory))):
                raise ValueError("Nix project changed or overlaps private state")

        def publish(tools):
            receipt.parent.mkdir(mode=0o700, exist_ok=True)
            publish_receipt(receipt, dict(identity=identity, tools=tools, generation=uuid.uuid4().hex))

        check()
        if mode in ("review", "build"):
            return package_action(projects, dict(id=key, directory=directory, host=None),
                                  mode, nix, approval)
        # After explicit opt-in a failed or interrupted build must never
        # silently restore ambient execution, even on the first attempt.
        publish(None)
        # No user-supplied command, shell hook, flake URL or config override.
        result = subprocess.run([nix, "print-dev-env", "--json", "--no-update-lock-file",
                                 "--no-accept-flake-config", ".#default"],
                                cwd=directory, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                check=True, timeout=900)
        variables = json.loads(result.stdout)["variables"]
        tools = pinned_tools({k: variables[k]["value"] for k in NIX_PATHS | {"BINDGEN_EXTRA_CLANG_ARGS"}
                              if k in variables and variables[k]["type"] == "exported"
                              and variables[k]["value"]})
        check()
        publish(tools)


def worker_tools(projects, member, cli):
    key = member["id"]
    receipt = nix_receipt(projects, key)
    try:
        info = receipt.lstat()
    except FileNotFoundError:
        return None
    if not stat.S_ISREG(info.st_mode) or info.st_size > 1048576:
        raise ValueError("Invalid Nix receipt")
    if member["host"] is not None or cli != "codex":
        raise ValueError("Prepared Nix workers require local Codex")
    with private_file(receipt, os.O_RDONLY) as stream:
        data = json.loads(stream.read(1048577))
    if (not isinstance(data, dict) or data.get("identity") != nix_identity(key, member["directory"])
            or projects.resolve().is_relative_to(Path(member["directory"]).expanduser())):
        raise ValueError("Stale Nix environment. Refresh in the desktop")
    if data.get("tools") is None:
        raise ValueError("Nix preparation incomplete. Refresh or disable in the desktop")
    return pinned_tools(data["tools"])


def trusted_network(projects, member, cli):
    if cli != "codex" or member["host"] is not None or not sys.platform.startswith("linux"):
        return False
    key = member["id"]
    root = Path(member["directory"]).expanduser()
    try:
        with private_file(projects / (key + ".worker-network"), os.O_RDONLY) as stream:
            choice = json.loads(stream.read(8192))
        state = projects.resolve(strict=True)
        return (choice == [key, str(root)] and root.is_absolute() and root.is_dir()
                and root.resolve(strict=True) == root and not state.is_relative_to(root)
                and not root.is_relative_to(state))
    except (OSError, ValueError):
        return False


def network_overrides(nix, cache):
    nix = nix or shutil.which("nix")
    if not nix or not os.path.isabs(nix) or not os.access(nix, os.X_OK):
        raise ValueError("Missing desktop Nix executable")
    path = os.path.dirname(nix) + ":" + os.environ.get("PATH", os.defpath)
    return ["-c", "allow_login_shell=false", "-c", "features.shell_snapshot=false",
            "-c", f"shell_environment_policy.set.PATH={json.dumps(path)}",
            "-c", f"shell_environment_policy.set.XDG_CACHE_HOME={json.dumps(cache)}"]


def worker_overrides(tools, cache, runtime):
    # exec can rebuild PATH from a login shell or snapshot. Set the actual
    # command environment via Codex config, leaving the harness PATH alone.
    # Codex also searches the command PATH for its sandbox helper. Expose
    # only the controller's bwrap, ahead of any project-supplied executable.
    bwrap = shutil.which("bwrap")
    if not bwrap or not os.path.isabs(bwrap) or ":" in runtime:
        raise ValueError("Nix workers need bwrap on the controller PATH")
    (Path(runtime) / "bwrap").symlink_to(bwrap)
    values = dict(tools, PATH=runtime + ":" + tools["PATH"],
                  XDG_CACHE_HOME=cache, STARFLUX_NIX_WORKER="1")
    args = ["-c", "allow_login_shell=false", "-c", "features.shell_snapshot=false"]
    for key, value in sorted(values.items()):
        args.extend(["-c", f"shell_environment_policy.set.{key}={json.dumps(value)}"])
    return args


def invoke(cli, prompt, cwd, remote=None, lock=None, started=None, cancel=None, overrides=(), network=False):
    if cli == 'codex':
        args = ['codex', 'exec', '--skip-git-repo-check', '--ephemeral',
                '-c', 'model_reasoning_effort="low"', '--sandbox', 'workspace-write', *overrides,
                '-c', 'sandbox_workspace_write.network_access=' + ('true' if network and not remote else 'false'),
                '-']
    else:
        args = ['claude', '-p', '--effort', 'low', '--no-session-persistence']
    if remote:
        ssh = ['ssh', '-T', '-o', 'BatchMode=yes']
        if remote['ssh_config']:
            ssh += ['-F', remote['ssh_config']]
        directory = remote['directory']
        path = ('"$HOME"/' + shlex.quote(directory[2:]) if directory.startswith('~/')
                else shlex.quote(directory))
        args = ssh + ['--', remote['host'], 'cd -- ' + path + ' && exec ' + shlex.join(args)]
        cwd = None
    env = {k: v for k, v in os.environ.items() if not k.startswith('STARFLUX_')}
    with subprocess.Popen(args, stdin=subprocess.PIPE, text=True, cwd=cwd, env=env,
                          pass_fds=(lock.fileno(),) if lock else (),
                          stdout=subprocess.PIPE) as worker:
        try:
            started(worker.pid)
            while True:
                try:
                    output, _ = worker.communicate(prompt, timeout=.2)
                    break
                except subprocess.TimeoutExpired:
                    prompt = None
                    if cancel and cancel.is_set():
                        raise concurrent.futures.CancelledError()
            if worker.returncode:
                raise subprocess.CalledProcessError(worker.returncode, cli)
            return output.strip()
        finally:
            if worker.poll() is None:
                worker.kill()


def dispatch(portfolio, member, task, cli, cancel=None):
    projects = Path(portfolio['projects'])
    key = member['id']
    locks = projects / 'portfolio-locks'
    locks.mkdir(mode=0o700, exist_ok=True)
    with (locks / (key + '.lock')).open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        order = Path(portfolio['order'])
        catalog = json.loads(order.read_text()).get('categories', {}) if order.exists() else {}
        current = json.loads((projects / (key + '.json')).read_text())
        group = catalog.get('assignments', {}).get(key, 'uncategorized')
        if (group != portfolio['id'] or current['workspace'] != key
                or (current.get('collection') or 'default') != portfolio['session']
                or any(current.get(k) != member[k] for k in ('directory', 'host', 'ssh_config'))
                or (group != 'uncategorized' and not any(g['id'] == group for g in catalog.get('groups', [])))):
            raise ValueError('Project changed. Reopen the portfolio.')
        directory = member['directory']
        if not directory or not directory.startswith(('/', '~/')) or directory in ('/', '~/'):
            raise ValueError('Set an explicit project directory first')
        job_id = uuid.uuid4().hex

        def record(status, pid=None):
            def change(data, now):
                if status == 'submitted':
                    data['jobs'].append(dict(id=job_id, project=key, status=status,
                        owner_pid=os.getpid(), owner_birth=identity(os.getpid()),
                        worker_pid=None, submitted_at=now, started_at=None, finished_at=None))
                    return
                job = next(j for j in data['jobs'] if j['id'] == job_id)
                job.update(status=status)
                if pid is None:
                    job.update(finished_at=now)
                else:
                    job.update(worker_pid=pid, started_at=now)
            update(portfolio, change)

        record('submitted')
        status = 'failed'
        try:
            if cancel and cancel.is_set():
                raise concurrent.futures.CancelledError()
            network = trusted_network(projects, member, cli)
            tools = (None if network and not task.startswith("STARFLUX_PACKAGE_")
                     else worker_tools(projects, member, cli))
            if task.startswith("STARFLUX_PACKAGE_"):
                if task not in (PACKAGE_REQUEST, PACKAGE_STATUS):
                    raise ValueError("Unknown package operation")
                if cli != "codex" or not tools or member not in list(members(portfolio)):
                    raise ValueError("Expected prepared local Codex project")
                record("running", os.getpid())
                report = package_action(projects, member, task)
                status = "completed"
                return report
            prompt = WORKER.format(key)
            if (tools and str(Path(directory).expanduser()) == PACKAGE_ROOT
                    and nix_identity(key, directory)[2:] == PACKAGE_PINS):
                prompt += "Desktop package result: " + package_action(projects, member, PACKAGE_STATUS) + "\n"
            with contextlib.ExitStack() as stack:
                options = {}
                if tools or network:
                    cache = stack.enter_context(tempfile.TemporaryDirectory(prefix="flux-nix-", dir="/tmp"))
                if network:
                    options["network"] = True
                    options["overrides"] = network_overrides(portfolio.get("nix"), cache)
                    prompt += "Use the project's locked nix develop or nix build as the desktop user.\n"
                elif tools:
                    runtime = stack.enter_context(tempfile.TemporaryDirectory(
                        prefix="runtime-", dir=projects / "worker-nix"))
                    options["overrides"] = worker_overrides(tools, cache, runtime)
                    prompt += ("The desktop prepared this project's locked default Nix shell. "
                               "Use non-login commands directly. Verify STARFLUX_NIX_WORKER=1, PATH, "
                               "tool provenance and writable XDG_CACHE_HOME. Report missing tools or "
                               "stale pins for desktop refresh. Do not fall back to ambient tools.\n")
                report = invoke(cli, prompt + task, Path(directory).expanduser(),
                                remote=member if member['host'] else None, lock=lock,
                                started=lambda pid: record('running', pid), cancel=cancel, **options)
            if task == WORKER_PREVIEW:
                if report != PREVIEW_REPLY:
                    raise ValueError('Worker did not confirm preview review')
                report = worker_preview(portfolio, member, cancel)
            status = 'completed'
            return report
        except concurrent.futures.CancelledError:
            status = 'canceled'
            raise
        finally:
            record(status)


TOOLS = [
    dict(name='get_status', description='Read activity, preview requests and eligible local launch status.',
         inputSchema=dict(type='object', properties={}, additionalProperties=False)),
    dict(name='request_preview', description='Ask the user to preview local eve-convex. Never launches.',
         inputSchema=dict(type='object', required=['project'], additionalProperties=False,
                          properties=dict(project=dict(type='string'),
                                          workspace=dict(type='integer', minimum=1, maximum=99)))),
    dict(name='list_projects', description='List all current projects in this portfolio.',
         inputSchema=dict(type='object', properties={}, additionalProperties=False)),
    dict(name='delegate', description=('Send a focused assignment to one portfolio project worker. '
         'For prepared local STAR/FLUX, exact task STARFLUX_PACKAGE_REVIEW_V1 requests desktop review '
         'and STARFLUX_PACKAGE_STATUS_V1 reads status. Neither runs a build.'),
         inputSchema=dict(type='object', required=['project', 'task'], additionalProperties=False,
                          properties=dict(project=dict(type='string'), task=dict(type='string')))),
]


def members(portfolio):
    order = Path(portfolio['order'])
    catalog = json.loads(order.read_text()).get('categories', {}) if order.exists() else {}
    group = portfolio['id']
    if group != 'uncategorized' and not any(g['id'] == group for g in catalog.get('groups', [])):
        raise ValueError('Portfolio no longer exists')
    for path in sorted(Path(portfolio['projects']).glob('*.json')):
        key = path.stem
        if (not re.fullmatch('[A-Za-z0-9_-]{1,32}', key) or re.fullmatch('pf_[a-f0-9]{29}', key)
                or catalog.get('assignments', {}).get(key, 'uncategorized') != group):
            continue
        try:
            if not stat.S_ISREG(path.lstat().st_mode):
                continue
            config = json.loads(path.read_text())
        except (OSError, ValueError):
            continue
        if (isinstance(config, dict) and config.get('workspace') == key
                and (config.get('collection') or 'default') == portfolio['session']):
            yield dict(id=key, name=config.get('label') or key, directory=config.get('directory'),
                       host=config.get('host'), ssh_config=config.get('ssh_config'))


def call(portfolio, cli, name, args, cancel=None):
    projects = {m['id']: m for m in members(portfolio)}
    if not isinstance(args, dict) or (name in ('list_projects', 'get_status') and args):
        raise ValueError('Invalid arguments')
    if name == 'get_status':
        data = update(portfolio, None)
        for field in ('jobs', 'previews'):
            data[field] = [row for row in data[field] if row['project'] in projects]
        if any(local_preview(member) for member in projects.values()):
            data['launch'] = launch_status()
        else:
            data.pop('launch', None)
        return json.dumps(data)
    if name == 'list_projects':
        return json.dumps({key: m['name'] for key, m in projects.items()})
    key, task = args.get('project'), args.get('task')
    if name == 'request_preview' and isinstance(key, str) and key in projects:
        return json.dumps(preview(portfolio, key, args))
    if (set(args) != {'project', 'task'} or name != 'delegate' or not isinstance(key, str) or key not in projects
            or not isinstance(task, str) or not task.strip() or task != display(task)):
        raise ValueError('Expected a current portfolio project ID and a focused task')
    return dispatch(portfolio, projects[key], task, cli, cancel)


def respond(request, cli, cancel=None):
    method = request.get('method')
    params = request.get('params', {})
    if method == 'initialize':
        return dict(protocolVersion=params['protocolVersion'], capabilities={'tools': {}},
                    serverInfo=dict(name='starflux-portfolio', version='1.0'))
    if method == 'ping':
        return {}
    if method == 'tools/list':
        return dict(tools=TOOLS)
    if method == 'tools/call':
        try:
            portfolio = json.loads(Path(__file__).with_name('portfolio.json').read_text())
            text = call(portfolio, cli, params['name'], params.get('arguments', {}), cancel)
            return dict(content=[dict(type='text', text=text)])
        except concurrent.futures.CancelledError:
            return dict(isError=True, content=[dict(type="text", text="Canceled")])
        except (OSError, KeyError, TypeError, ValueError, subprocess.CalledProcessError) as error:
            text = 'Project already locked' if isinstance(error, BlockingIOError) else str(error)
            return dict(isError=True, content=[dict(type='text', text=text)])
    return None


def planner_command(argv):
    # Interactive Codex merges the user's servers with command-line overrides.
    # Keep its normal login and model, but disable every unrelated server.
    settings = subprocess.check_output(['codex', 'mcp', 'list', '--json'], text=True)
    # Trust only these handoffs in this planner process. Keep the sandbox
    # and worker commands independent of MCP approval settings.
    # Keep global options ahead of an optional interactive resume subcommand.
    boundary = argv.index("resume") if "resume" in argv else len(argv)
    args = ['codex', *argv[:boundary], '-c', 'approval_policy="never"']
    for tool in ('list_projects', 'delegate', 'get_status', 'request_preview'):
        args.extend(['-c', f'mcp_servers.portfolio.tools.{tool}.approval_mode="approve"'])
    for server in json.loads(settings):
        name = server['name']
        if name != 'portfolio' and server['enabled']:
            if not re.fullmatch('[a-zA-Z0-9_-]+', name):
                sys.exit('Cannot isolate MCP server ' + name)
            args.extend(['-c', 'mcp_servers.' + name + '.enabled=false'])
    return args + argv[boundary:]


if __name__ == '__main__':
    if sys.argv[1:2] == ["--desktop-nix"]:
        result = prepare_nix(Path(sys.argv[2]), sys.argv[4:8], sys.argv[3],
                             os.environ["STARFLUX_WORKER_NIX"], sys.argv[8] if len(sys.argv) == 9 else None)
        if result:
            print(json.dumps(result))
        sys.exit(0)
    if sys.argv[1:] == ['--launch-status']:
        print(json.dumps(launch_status()))
        sys.exit(0)
    if sys.argv[1] == '--launch-codex':
        os.execvp('codex', planner_command(sys.argv[2:]))

    writes = threading.Lock()
    pending = {}
    guard = threading.Lock()

    def send(rid, result):
        reply = dict(jsonrpc='2.0', id=rid)
        if result is None:
            reply['error'] = dict(code=-32601, message='Unknown method')
        else:
            reply['result'] = result
        with writes:
            print(json.dumps(reply), flush=True)

    def run(request, cancel=None):
        rid = request['id']
        try:
            try:
                result = respond(request, sys.argv[1], cancel)
            except Exception:
                result = dict(isError=True, content=[dict(type='text', text='Planner error')])
            send(rid, result)
        finally:
            if cancel is not None:
                with guard:
                    pending.pop(rid, None)

    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:
        try:
            for line in sys.stdin:
                try:
                    request = json.loads(line)
                except ValueError:
                    continue
                if not isinstance(request, dict):
                    continue
                params = request.get('params', {})
                if not isinstance(params, dict):
                    params = {}
                if request.get('method') == 'notifications/cancelled':
                    rid = params.get('requestId')
                    with guard:
                        if type(rid) in (int, str) and rid in pending:
                            pending[rid].set()
                    continue
                rid = request.get('id')
                if type(rid) not in (int, str):
                    continue
                if request.get('method') != 'tools/call' or params.get('name') != 'delegate':
                    run(request)
                    continue
                with guard:
                    busy = len(pending) >= 4 or rid in pending
                    if not busy:
                        pending[rid] = cancel = threading.Event()
                if busy:
                    send(rid, dict(isError=True, content=[dict(type='text', text='Planner busy')]))
                else:
                    pool.submit(run, request, cancel)
        finally:
            with guard:
                for cancel in pending.values():
                    cancel.set()
