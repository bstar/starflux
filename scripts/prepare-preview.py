"""Plan or prepare private godvii preview inputs. Launch only with --godvii --launch."""
import argparse
import contextlib
import fcntl
import functools
import hashlib
import json
import os
from pathlib import Path
import pwd
import re
import runpy
import shutil
import socket
import struct
import stat
import subprocess
import sys
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[1]
BASE = "f0d3112d181fe340fdabda8848aa35559def9522"
CHECKER = "workspace/android-preview.py"
CHECKSUM = "806557fcba28c3d21629602dff773e08ce676bc7de2385a9f43311cd5a6b0fc5"
RAW_SHA256 = "857e4172de27c364ecc73dfbb784cdbee8a8ed1ca3da7624e55a631b6e2411e9"
MANIFEST_SHA256 = "70e85d12748e391262f6de1485266388c2b113f5cec1d9b1808da8c009a351ec"
REPLACE = {"workspace/flake.nix", "workspace/flake.lock"}


@functools.cache
def host_checks():
    return runpy.run_path(str(ROOT / "scripts/validate-host.py"))


def binary(path, name):
    return host_checks()["store_binary"](path, name)


def require(ok, message):
    if not ok:
        raise ValueError(message)


SOURCE_FILES = ("flake.nix", "flake.lock", "scripts/remote-preflight.py",
                  "scripts/validate-host.py", "scripts/preview-workspace.py",
                  "scripts/prepare-preview.py", "docs/agent-skill.md")
# x86_64-linux outputs of the nixpkgs revision in flake.lock.
SOURCE_TOOLS = {
    "python3": "/nix/store/d64q19q1xjdwfhqx6czvrjgrhq0n3lcc-python3-3.14.7/bin/python3",
    "git": "/nix/store/msr1v91ybfw6j12rs5mfl8ghb2rqsnsr-git-2.55.0/bin/git",
}


def source_tools():
    pins = json.loads(read(ROOT / "scripts/preview-source-pins.json"), object_pairs_hook=reviewed)
    require(pins == {f: digest(read(ROOT / f)) for f in SOURCE_FILES}, "stale source pins")
    require(sys.flags.isolated and sys.dont_write_bytecode
            and sys.executable == SOURCE_TOOLS["python3"], "wrong source interpreter")
    for name, path in SOURCE_TOOLS.items():
        binary(path, name)
    return SOURCE_TOOLS, ":".join(str(Path(p).parent) for p in SOURCE_TOOLS.values())


def remote():
    tools = json.loads(os.environ["STARFLUX_REMOTE_TOOLS"])
    search = os.environ["STARFLUX_REMOTE_PATH"]
    source = Path(os.environ["STARFLUX_REMOTE_SOURCE"]).resolve(strict=True)
    require(source.is_relative_to("/nix/store") and all(
        (source / f).read_bytes() == (ROOT / f).read_bytes()
        for f in SOURCE_FILES), "stale remote shell")
    host = host_checks()
    require(set(host["TOOLS"]) <= tools.keys() <= set(host["TOOLS"] + ["claude"])
            and set(search.split(":")) == {str(Path(v).parent) for v in tools.values()}
            and Path(tools["python3"]).samefile(sys.executable), "wrong remote environment")
    for name, path in tools.items():
        require(shutil.which(name, path=search) == binary(path, name), "shadowed tool")
    tools["nix-build"] = binary(str(Path(tools["nix"]).with_name("nix-build")), "nix-build")
    return tools, search


def canonical(path):
    require(path.is_absolute() and path.resolve() == path, "expected canonical absolute path")
    return path


def private(path, mode):
    info = path.lstat()
    require(info.st_uid == os.getuid() and stat.S_IMODE(info.st_mode) == mode
            and (stat.S_ISDIR(info.st_mode) if mode == 0o700 else
                 stat.S_ISREG(info.st_mode) and info.st_nlink == 1), "unsafe private asset")


def names(lines):
    result = set()
    for name in lines:
        require(isinstance(name, str) and re.fullmatch(r"[A-Za-z0-9_+@./-]+", name)
                and not name.startswith(("/", "-")) and name not in result
                and all(p not in ("", ".", "..", ".git") for p in name.split("/")),
                "unsafe or duplicate manifest entry")
        result.add(name)
    require(result, "empty manifest")
    return result


def read(path):
    canonical(path)
    require(stat.S_ISREG(path.lstat().st_mode), "expected regular input")
    return path.read_bytes()


def reviewed(pairs):
    keys = names([key for key, _ in pairs])
    for key in keys:
        require(not any(part.lower() in {".ssh", ".aws", ".gnupg", ".config", ".gradle",
                                         "local.properties", "keystore.properties", "credentials",
                                         "id_rsa", "id_ed25519", "google-services.json"}
                        or part.lower().startswith(".env")
                        or part.lower().endswith((".pem", ".key", ".jks", ".keystore", ".p12"))
                        for part in key.split("/")), "sensitive input")
    return dict(pairs)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def publish(path, data, mode=0o600):
    with tempfile.NamedTemporaryFile(dir=path.parent) as tmp:
        tmp.write(data)
        tmp.flush()
        os.fchmod(tmp.fileno(), mode)
        os.link(tmp.name, path)


def run(argv, cwd, env):
    return subprocess.run(argv, cwd=cwd, env=env, check=True, stdin=subprocess.DEVNULL,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE).stdout


def companions(a, tools, env, roots=None):
    def link(name, disabled):
        return ["--out-link", str(roots / name)] if roots else [disabled]

    def build(root, name, command):
        output, = run(command, root, env).decode().splitlines()
        return binary(output + "/bin/" + name, name)

    legacy = [tools["nix-build"], "default.nix"]
    port = build(a.port, "starport", [*legacy, *link("starport", "--no-out-link"), "-A", "named"])
    wm = build(a.wm, "starwm", [*legacy, *link("starwm", "--no-out-link")])
    listing = read(a.screen / a.screen_list)
    entries = [line for line in listing.decode().splitlines()
               if line and not line.startswith("#")]
    files = names(entries)
    # Keep package order and stage flake evaluation files separately.
    manifest = ("\n".join(entries) + "\n").encode()
    files.update({"flake.nix", "flake.lock", a.screen_list})
    with tempfile.TemporaryDirectory(dir="/tmp") as tmp:
        clean = Path(tmp)
        for name in sorted(files):
            target = clean / name
            target.parent.mkdir(parents=True, exist_ok=True)
            source = a.screen / name
            if name == a.screen_list:
                publish(target, manifest)
                continue
            publish(target, read(source), 0o700 if source.stat().st_mode & 0o111 else 0o600)
        screen = build(clean, "starscreen", [tools["nix"], "build", "--offline",
                       "--no-update-lock-file", *link("starscreen", "--no-link"), "--print-out-paths",
                       f"path:{clean}#starscreen"])
    return dict(starport=port, starscreen=screen, starwm=wm)


def build_environment(home, search):
    return dict(PATH=search, HOME=str(home), NIX_USER_CONF_FILES="/dev/null", LC_ALL="C", GIT_CONFIG_NOSYSTEM="1",
               GIT_CONFIG_GLOBAL="/dev/null", GIT_TERMINAL_PROMPT="0", GIT_NO_REPLACE_OBJECTS="1", GIT_NO_LAZY_FETCH="1",
               GIT_ALLOW_PROTOCOL="", GIT_OPTIONAL_LOCKS="0", NIX_PATH="",
               NIX_CONFIG="extra-experimental-features = nix-command flakes\nsubstituters =\nbuilders =\nflake-registry =")


def prepare(a, home, tools, search, *, resume=False):
    require(not (a.preflight and a.prepare), "conflicting modes")
    canonical(a.eve)
    env = build_environment(home, search)

    def git(root, *args):
        return run([tools["git"], "-c", "core.hooksPath=/dev/null", "-c",
                    "core.fsmonitor=false", *args], root, env).decode().rstrip("\n")

    require(git(a.eve, "rev-parse", "--show-toplevel") == str(a.eve)
            and git(a.eve, "rev-parse", "--verify", BASE + "^{commit}") == BASE,
            "wrong checkout or revision")
    code = read(a.eve / CHECKER)
    require(digest(code) == CHECKSUM, "unapproved checker")

    def check(flag, cwd=a.eve):
        # Execute the exact bytes we hashed, preserving script argv and __file__.
        bootstrap = ("import sys; sys.argv.pop(0); __file__ = sys.argv[0]; "
                     "exec(compile(" + repr(code) + ", __file__, 'exec'))")
        return run([tools["python3"], "-IB", "-c", bootstrap, str(a.eve / CHECKER), flag],
                   cwd, dict(env, HOME="/dev/null"))

    raw = check("--json")
    require(digest(raw) == RAW_SHA256, "unapproved raw manifest")
    expected = json.loads(raw, object_pairs_hook=reviewed)
    require(isinstance(expected, dict) and len(expected) == 42 and REPLACE <= expected.keys()
            and CHECKER not in expected and all(isinstance(v, str) and
            re.fullmatch("[0-9a-f]{64}", v) for v in expected.values()), "invalid pilot manifest")
    inputs = set(expected)
    listing = check("--list").decode("ascii").removesuffix("\n").split("\n")
    require(names(listing) == inputs, "list mismatch")
    manifest_hash = digest(json.dumps(expected, sort_keys=True, separators=(",", ":")).encode())
    require(manifest_hash == MANIFEST_SHA256, "unapproved pilot manifest")

    def snapshot():
        data = {name: read(a.eve / name) for name in inputs}
        require(read(a.eve / CHECKER) == code and {k: digest(v) for k, v in data.items()} == expected,
                "reviewed inputs changed")
        return data

    data = snapshot()
    tracked_controls = set()
    base = {}
    parents = {str(p) for name in inputs for p in Path(name).parents}
    for row in git(a.eve, "ls-tree", "-rtz", BASE).split("\0"):
        if not row:
            continue
        meta, name = row.split("\t", 1)
        mode, kind, oid = meta.split()
        if kind == "blob" and not name.endswith(".kt"):
            tracked_controls.add(name)
        if name in parents:
            require(kind == "tree", "unsafe base directory")
        if name in inputs or name == CHECKER:
            require(name in REPLACE and kind == "blob" and mode == "100644",
                    "unexpected tracked input")
            base[name] = run([tools["git"], "cat-file", "blob", oid], a.eve, env)
    require(base.keys() == REPLACE and all(base[n] != data[n] for n in base),
            "expected two tracked replacements")
    if a.preflight:
        return dict(status="source_only_validated", revision=BASE, new=len(inputs - REPLACE), replacements=sorted(base),
                    manifest_sha256=manifest_hash)

    state = canonical(home) / ".flux-pair"
    roots = [a.port, a.screen, a.wm, a.eve, ROOT]
    for root in roots:
        require(canonical(root).is_dir(), "missing project root")
    require(home.stat().st_uid == os.getuid() and not home.stat().st_mode & 0o022,
            "unsafe account home")
    trees = canonical(a.trees)
    require(trees.parent.is_dir() and trees.parent.stat().st_uid == os.getuid()
            and not trees.parent.stat().st_mode & 0o022, "unsafe trees parent")
    for dest in (trees, state):
        for root in [*roots, state if dest == trees else trees]:
            require(not dest.is_relative_to(root) and not root.is_relative_to(dest), "overlap")
    require(a.main.strip() and a.description.strip(),
            "expected explicit display")
    names([a.screen_list])
    require(Path(a.screen_list).name == "package-files.txt", "wrong SCREEN list")
    for path in (a.port / "default.nix", a.wm / "default.nix", a.screen / a.screen_list):
        read(path)
    if not hasattr(a, "parent"):
        binary(a.hyprctl, "hyprctl")
    pair = [["flux-" + slot, "eve", str(trees / ("eve-" + slot))] for slot in "ab"]
    mapping = (json.dumps(dict(host="godvii", pair=pair)) + "\n").encode()
    receipt = json.dumps([str(a.eve), BASE, manifest_hash, pair]).encode()
    marker = trees / ".preview-receipt"
    config = state / "sessions.json"

    def registered(tree, common):
        directory = str(tree)
        private(tree, 0o700)
        gitdir = Path(git(tree, "rev-parse", "--absolute-git-dir"))
        require(gitdir.parent == Path(common) / "worktrees"
                and read(gitdir / "gitdir").decode().rstrip("\n") == str(tree / ".git")
                and read(tree / ".git").decode().rstrip("\n") == "gitdir: " + str(gitdir),
                "unregistered worktree")
        require(git(tree, "rev-parse", "--show-toplevel") == directory
                and git(tree, "rev-parse", "--path-format=absolute", "--git-common-dir") == common
                and git(tree, "rev-parse", "HEAD") == BASE
                and git(tree, "rev-parse", "--abbrev-ref", "HEAD") == "HEAD", "wrong worktree revision")

    if resume:
        # The caller holds the state lock throughout validation and placement.
        private(state, 0o700)
        private(config, 0o600)
        require(read(config) == mapping, "mapping mismatch")
        private(trees, 0o700)
        private(marker, 0o600)
        require(read(marker) == receipt, "wrong prepared pair")
        common = git(a.eve, "rev-parse", "--path-format=absolute", "--git-common-dir")
        for _, _, directory in pair:
            tree = Path(directory)
            registered(tree, common)
            changed = git(tree, "diff", "--no-ext-diff", "--no-textconv", "--name-only", "-z", "HEAD")
            require(all(not name or name in REPLACE or name.endswith(".kt")
                        for name in changed.split("\0")), "changed tracked control outside Kotlin")
            for name in inputs:
                if name.startswith("android/") or name.endswith(".kt"):
                    continue
                target = canonical(tree / name)
                private(target, 0o600)
                require(read(target) == data[name], "changed preview control: " + name)
        return sum(pair, [])

    if os.path.lexists(state):
        private(state, 0o700)
        require(not os.path.lexists(state / ".preview-started"),
                "previous launch reserved, inspect session before retry")
        require(set(state.iterdir()) <= {config}, "existing session state")
    mapped = os.path.lexists(config)
    if mapped:
        private(config, 0o600)
        require(read(config) == mapping, "mapping mismatch")
    existing = os.path.lexists(trees)
    require(existing or not mapped, "orphan mapping")
    if existing:
        private(trees, 0o700)
        private(marker, 0o600)
        require(read(marker) == receipt and set(trees.iterdir()) <=
                {marker, *(Path(row[2]) for row in pair)}, "foreign trees")
    if not a.prepare:
        return dict(status="plan", host="godvii", workspace=getattr(a, "workspace", 2), pair=pair, state=str(state),
                    main=a.main, description=a.description, revision=BASE, reuse=existing)

    if getattr(a, "share", False):
        # Nix can replace output links. Give each attempt fresh private names.
        roots = Path(tempfile.mkdtemp(prefix=".flux-preview-roots-", dir=home))
        print(f"Keep companion GC roots: {roots}", file=sys.stderr, flush=True)
        outputs = companions(a, tools, env, roots)
    else:
        outputs = companions(a, tools, env)
    require(snapshot() == data, "changed during build")
    state.mkdir(mode=0o700, exist_ok=True)
    private(state, 0o700)
    with lock(state):
        require(set(state.iterdir()) == ({config} if mapped else set()), "state changed")
        if existing:
            private(trees, 0o700)
            private(marker, 0o600)
            require(read(marker) == receipt, "receipt changed")
        else:
            trees.mkdir(mode=0o700)
            publish(marker, receipt)
        common = git(a.eve, "rev-parse", "--path-format=absolute", "--git-common-dir")
        for _, _, directory in pair:
            tree = Path(directory)
            fresh = not os.path.lexists(tree)
            if fresh:
                require(not mapped, "missing mapped tree")
                git(a.eve, "worktree", "add", "--detach", directory, BASE)
            registered(tree, common)
            require(set(git(tree, "diff", "--no-ext-diff", "--name-only", "-z", "HEAD").split("\0")) <= REPLACE | {""}
                    and git(tree, "diff", "--cached", "--name-only") == ""
                    and set(git(tree, "ls-files", "--others", "-z").split("\0")) <= inputs | {""},
                    "foreign or dirty worktree")
            tracked = set(git(tree, "ls-files", "-z").split("\0"))
            require(tracked & inputs == REPLACE, "unexpected index")
            for name in sorted(REPLACE):
                target = canonical(tree / name)
                info = target.lstat()
                require(info.st_nlink == 1 and info.st_uid == os.getuid()
                        and not info.st_mode & 0o133, "unsafe replacement")
                current = read(target)
                require(not fresh or current == base[name], "unclean checkout")
                if current != data[name]:
                    require(not mapped and current == base[name], "modified base file")
                    with tempfile.TemporaryDirectory(dir=target.parent) as tmp:
                        replacement = Path(tmp) / "replacement"
                        publish(replacement, data[name])
                        require(read(target) == base[name], "base changed")
                        os.replace(replacement, target)
            for name in sorted(inputs):
                target = canonical(tree / name)
                if not os.path.lexists(target):
                    require(not mapped and name not in tracked, "missing asset")
                    target.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
                    publish(target, data[name])
                private(target, 0o600)
                require(read(target) == data[name], "asset conflict")
            require(check("--json", tree) == raw, "destination manifest mismatch")
            require(host_checks()["workspace"](tree), "invalid workspace lock")
        require(snapshot() == data, "changed during preparation")
        if not mapped:
            publish(config, mapping)
        private(config, 0o600)
        require(read(config) == mapping, "mapping changed")
        if getattr(a, "share", False):
            controls = tracked_controls | {n for n in inputs if not n.startswith("android/")
                                           and not n.endswith(".kt")}
            pin = save_local(home, pair, outputs, controls)
            print("Save for private reattach: --local-pin " + pin, file=sys.stderr, flush=True)
    argv = [tools["python3"], "-I", "-B", str(ROOT / "scripts/preview-workspace.py"),
            "--workspace", str(getattr(a, "workspace", 2)),
            "--host", "godvii", "--state", str(state), "--session", "flux-a",
            "--main", a.main, "--description", a.description]
    if not hasattr(a, "parent"):
        argv.extend(["--hyprctl", a.hyprctl])
    for name, path in outputs.items():
        argv.extend(["--" + name, path])
    return dict(status="prepared", workspace=getattr(a, "workspace", 2), argv=[*argv, "--", *sum(pair, [])])


@contextlib.contextmanager
def lock(state):
    fd = os.open(state, os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield
    finally:
        os.close(fd)


def projects(a, home):
    star = home / "projects/star"
    a.port, a.screen, a.wm = (star / name for name in ("starport", "starscreen", "starwm"))
    a.eve = home / "projects/EVE/eve-convex"
    a.trees = home / ".flux-preview-trees"
    lists = [name for name in ("package-files.txt", "packaging/package-files.txt")
             if os.path.lexists(a.screen / name)]
    require(len(lists) == 1, "expected one SCREEN package-files.txt")
    a.screen_list, = lists


def relay_environment(home, paths, search):
    ui = runpy.run_path(str(ROOT / "scripts/preview-workspace.py"))
    pins = ui["PINS"]
    require(set(pins.values()) <= paths.keys(), "missing relay pins")
    for name, path in paths.items():
        binary(path, name)
    for key, name in pins.items():
        require(os.environ.get(key, paths[name]) == paths[name], "conflicting " + key)
    private(canonical(Path(os.environ["XDG_RUNTIME_DIR"])), 0o700)
    require(canonical(home).stat().st_uid == os.getuid() and home.is_dir()
            and not home.stat().st_mode & 0o022, "unsafe home")
    try:
        env = ui["launch_environment"](paths, remote_path=search)
    except ui["Refused"] as exc:
        raise ValueError(str(exc)) from exc
    for key in ("WAYLAND_DISPLAY", "HYPRLAND_INSTANCE_SIGNATURE"):
        env.pop(key, None)
    for key in ("TZ", "SSL_CERT_FILE", "NIX_SSL_CERT_FILE"):
        if key in os.environ:
            env[key] = os.environ[key]
    env.update(HOME=str(home), STARFLUX_REMOTE_PATH=search, SHELL=paths["bash"])
    return env


def relay(home, paths, search, runtime):
    try:
        env = relay_environment(Path(home), paths, search)
        require(env["XDG_RUNTIME_DIR"] == runtime, "SSH runtime differs from preparation")
        screen = paths["starscreen"]
        os.execve(screen, [screen, *sys.argv[1:]], env)
    except (KeyError, ValueError, OSError, RuntimeError) as exc:
        sys.exit(f"SSH desktop refused ({type(exc).__name__}): {exc}")


def prepare_ssh(a, home, tools, search):
    for root in (a.port, a.screen, a.wm):
        require(canonical(root).is_dir(), "missing companion checkout")
    paths = companions(a, tools, build_environment(home, search))
    paths.update({k: v for k, v in tools.items() if k != "nix-build"})
    data = launcher_bytes(home, paths, search)
    directory = home / ".flux-ssh"
    directory.mkdir(mode=0o700, exist_ok=True)
    private(directory, 0o700)
    target = directory / "starscreen"
    with lock(directory):
        if os.path.lexists(target):
            check_launcher(target)
        with tempfile.TemporaryDirectory(dir=directory) as tmp:
            staged = Path(tmp) / "launcher"
            publish(staged, data, 0o700)
            os.replace(staged, target)
    return str(target)


def check_launcher(target):
    info = target.lstat()
    require(stat.S_ISREG(info.st_mode) and info.st_uid == os.getuid()
            and info.st_nlink == 1 and stat.S_IMODE(info.st_mode) == 0o700,
            "unsafe launcher")


def launcher_bytes(home, paths, search):
    paths = dict(sorted(paths.items()))
    runtime = relay_environment(home, paths, search)["XDG_RUNTIME_DIR"]
    source = Path(os.environ["STARFLUX_REMOTE_SOURCE"]).resolve(strict=True) / "scripts/prepare-preview.py"
    # Only the immutable host source and validated outputs enter the script.
    return (f"#!{paths['python3']} -I\n"
            "import runpy\n"
            f"runpy.run_path({str(source)!r})['relay']({str(home)!r}, {paths!r}, {search!r}, {runtime!r})\n").encode()


def shared_launcher(paths, home=Path("/home/bstar")):
    target = home / ".flux-ssh/starscreen"
    private(target.parent, 0o700)
    check_launcher(target)
    require(read(target) == launcher_bytes(home, paths, os.environ["STARFLUX_REMOTE_PATH"]),
            "stale SSH launcher, rerun --prepare-ssh")
    return str(target)


def main_display(a, ui, env):
    def monitors():
        return [m for m in ui["query"](a, env, "monitors")
                if not m.get("disabled") and m.get("mirrorOf") in (None, "", "none")]

    rows = monitors()
    require(rows, "no usable displays")
    select = ui["select_display"]
    if a.main is not None or len(rows) == 1:
        return select(rows, a.main)

    # Validate the inventory before numbering it. Focus is unrelated to preference.
    choices = [select(rows, m["name"]) for m in rows]
    lines = [f"Main display for workspace {a.workspace}:"]
    for i, (m, (connector, description)) in enumerate(zip(rows, choices), 1):
        details = [connector, description]
        if "width" in m and "height" in m:
            details.append(f'{m["width"]}x{m["height"]}')
        if "x" in m and "y" in m:
            details.append(f'at ({m["x"]}, {m["y"]})')
        active = m.get("activeWorkspace") or {}
        current = active.get("name") or active.get("id")
        if current is not None:
            details.append(f"workspace {current}")
        label = "  ".join(details)
        lines.append(f"  {i}. " + "".join(c if c.isprintable() else "?" for c in label))
    menu = "\n".join(lines)
    require(sys.stdin.isatty() and sys.stderr.isatty(),
            menu + "\nRun in an interactive terminal or append --main CONNECTOR.")
    print(menu, file=sys.stderr)
    try:
        print("Choose a number (Enter or q to cancel): ", file=sys.stderr, end="", flush=True)
        answer = input().strip()
    except (EOFError, KeyboardInterrupt):
        raise ValueError("display selection cancelled") from None
    require(answer.lower() not in ("", "q"), "display selection cancelled")
    options = {str(i): pair for i, pair in enumerate(choices, 1)}
    require(answer in options, "invalid display number, rerun to choose again")
    chosen = options[answer]
    require(select(monitors(), chosen[0]) == chosen, "display changed, rerun to choose again")
    return chosen


def named_peer(display, wm, session):
    with socket.socket(socket.AF_UNIX) as peer:
        peer.settimeout(2)
        peer.connect(str(display))
        pid, uid, _ = struct.unpack("3i", peer.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12))
    proc = Path("/proc") / str(pid)
    exe = Path(wm).resolve(strict=True)
    argv = (proc / "cmdline").read_bytes().rstrip(b"\0").split(b"\0")
    require(uid == os.getuid() and (proc / "exe").resolve(strict=True) in
            {exe, exe.with_name(".starwm-wrapped")}
            and argv[1:] == [b"wayland", b"--port", b"--", b"starport",
                             b"--start-starflux-session", session.encode()],
            "wrong named STAR/WM desktop")


def ready(a):
    launcher = host_checks()["launcher"]
    plans = launcher["make_plans"](a, a.state, a.session, {}, "")
    pair = [{k: plan[k] for k in ("host", "session", "project", "cwd", "state")}
            for plan in plans]
    plan = next(item for item in plans if item["session"] == a.session)
    root = Path(plan["state"])
    for path in (root, *map(Path, plan["env"].values())):
        private(path, 0o700)
    binding = root / "desktop.json"
    private(binding, 0o600)
    record = json.loads(read(binding), object_pairs_hook=unique)
    display = canonical(Path(record["display"]))
    info = display.stat()
    require(record == dict(pair=pair, display=str(display), inode=info.st_ino)
            and stat.S_ISSOCK(info.st_mode) and info.st_uid == os.getuid(),
            "desktop binding mismatch")
    with binding.open() as handle:
        try:
            fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            pass
        else:
            raise ValueError("development terminal no longer running")
    named_peer(display, a.starwm, a.session)


def unique(items):
    require(len(dict(items)) == len(items), "duplicate receipt key")
    return dict(items)


def local_snapshot(home, pair, outputs, controls):
    # Bind both registrations and non-Kotlin controls without running Git on reconnect.
    def fingerprint(path):
        content = read(path)
        info = path.lstat()
        return [digest(content), stat.S_IMODE(info.st_mode), info.st_uid, info.st_nlink]

    records = []
    for _, _, directory in pair:
        tree = canonical(Path(directory))
        private(tree, 0o700)
        link = read(tree / ".git").decode().rstrip("\n")
        admin = canonical(Path(link.removeprefix("gitdir: ")))
        require(link == "gitdir: " + str(admin)
                and read(admin / "gitdir").decode().rstrip("\n") == str(tree / ".git")
                and read(admin / "HEAD").decode().strip() == BASE, "wrong worktree registration")
        records.append(dict(admin=str(admin), inode=tree.stat().st_ino,
                            files={name: fingerprint(tree / name) for name in controls}))
    return json.dumps(dict(source=str(ROOT), pair=pair, outputs=outputs, trees=records,
                           receipt=digest(read(home / ".flux-preview-trees/.preview-receipt")),
                           mapping=digest(read(home / ".flux-pair/sessions.json"))),
                      sort_keys=True).encode()


def save_local(home, pair, outputs, controls):
    directory = home / ".flux-ssh"
    private(directory, 0o700)
    data = local_snapshot(home, pair, outputs, controls)
    pin = digest(data)
    target = directory / ("local-" + pin + ".json")
    if not os.path.lexists(target):
        publish(target, data)
    private(target, 0o600)
    require(read(target) == data, "conflicting local receipt")
    return pin


def local_pair(a, home, tools):
    require(re.fullmatch("[0-9a-f]{64}", a.local_pin), "expected saved local pin")
    directory = home / ".flux-ssh"
    private(directory, 0o700)
    target = directory / ("local-" + a.local_pin + ".json")
    private(target, 0o600)
    data = read(target)
    require(digest(data) == a.local_pin, "changed local receipt")
    saved = json.loads(data, object_pairs_hook=unique)
    trees = home / ".flux-preview-trees"
    private(trees, 0o700)
    private(trees / ".preview-receipt", 0o600)
    private(a.state / "sessions.json", 0o600)
    pair = [["flux-" + slot, "eve", str(trees / ("eve-" + slot))] for slot in "ab"]
    outputs = saved["outputs"]
    require(set(outputs) == {"starport", "starscreen", "starwm"}
            and local_snapshot(home, pair, outputs, saved["trees"][0]["files"]) == data,
            "changed prepared pair or launcher")
    # Compare the private relay as bytes only. Never import or execute it.
    shared_launcher({**{k: v for k, v in tools.items() if k != "nix-build"}, **outputs}, home)
    vars(a).update(outputs)
    return sum(pair, [])


def resume(a, home, tools, search, ui, env):
    a.state = home / ".flux-pair"
    private(a.state, 0o700)
    with lock(a.state):
        marker, receipt = a.state / ".preview-started", a.state / ".preview-viewer"
        private(marker, 0o600)
        private(receipt, 0o600)
        shared = getattr(a, "reattach_private", False)
        require(read(marker) == (b"shared flux-a\n" if shared else b"flux-a\n"),
                "wrong reservation mode, shared reservations require --reattach-private")
        record = json.loads(read(receipt), object_pairs_hook=unique)
        pid = record["pid"]
        require(record.get("parent") == getattr(a, "parent", None)
                and record["status"] == "viewer-placed" and record["monitor"] == a.main
                and record["workspace"] == a.workspace and type(pid) is int and pid > 0
                and re.fullmatch(r"0x[0-9a-fA-F]+", record["address"])
                and isinstance(record["identity"], list) and len(record["identity"]) == 3
                and all(isinstance(x, str) and x for x in record["identity"])
                and record["identity"][0] == Path("/proc/sys/kernel/random/boot_id").read_text().strip()
                and record["identity"][1].isdecimal(),
                "unverified viewer or different target")
        a.host, a.session = "godvii", "flux-a"
        if shared:
            require(not getattr(a, "share", False) and a.workspace == 2, "private attach only")
            a.pair = local_pair(a, home, tools)
        else:
            projects(a, home)
            a.preflight, a.prepare = False, True
            a.pair = prepare(a, home, tools, search, resume=True)
        try:
            (Path("/proc") / str(pid)).stat()
        except FileNotFoundError:
            pass
        else:
            require(not shared, "detach the existing controller before private reattach")
            if hasattr(a, "parent"):
                port = companions(a, tools, build_environment(home, search))["starport"]
                require(ui["port_executable"](port, record["identity"][2]),
                        "running viewer executable does not match pinned STAR/PORT")
            report = ui["focus_existing"](a, env, record)
            if hasattr(a, "progress"):
                a.progress("verified")
            return report
        _, _, clients = ui["available"](a, env)
        require(record["address"] not in clients and all(c["pid"] != pid for c in clients.values()),
                "old viewer still listed")
        if not shared:
            vars(a).update(companions(a, tools, build_environment(home, search)))
        require(ui["port_executable"](a.starport, record["identity"][2]),
                "previous viewer executable does not match pinned STAR/PORT")
        a.attach = True
        ready(a)
        report = dict(full_app_readiness="untested")
        ui["preview"](a, report)
        return report


class Launch:
    """Only the most recently admitted attempt may replace latest.

    Hold the published inode open (prevents reuse) and locked (liveness).
    Directory flock serializes compare-and-replace, never the launch itself.
    """
    def __init__(self, home, workspace):
        self.root = home / ".starflux-preview"
        self.root.mkdir(mode=0o700, exist_ok=True)
        private(self.root, 0o700)
        self.workspace = workspace
        self.current = None
        self.detail = None
        self.verified = False
        self.update("preparation")

    def update(self, stage, outcome="running"):
        with contextlib.ExitStack() as stack:
            directory = os.open(self.root, os.O_DIRECTORY | os.O_NOFOLLOW)
            stack.callback(os.close, directory)
            fcntl.flock(directory, fcntl.LOCK_EX)
            info = os.fstat(directory)
            require(info.st_uid == os.getuid() and stat.S_IMODE(info.st_mode) == 0o700,
                    "Unsafe launch directory")
            if self.current is None:
                self.started = time.time_ns() // 1_000_000
            else:
                try:
                    latest = os.stat("latest", dir_fd=directory, follow_symlinks=False)
                except FileNotFoundError:
                    return
                if not os.path.samestat(os.fstat(self.current.fileno()), latest):
                    return
            try:
                self.publish(directory, stage, outcome)
            except OSError:
                # Never retain a previous success if admission fails (e.g. ENOSPC).
                with contextlib.suppress(OSError):
                    os.unlink("latest", dir_fd=directory)
                raise ValueError("Cannot publish private launch status") from None

    def publish(self, directory, stage, outcome):
        # A fixed staging name bounds debris even after SIGKILL.
        with contextlib.suppress(FileNotFoundError):
            os.unlink(".next", dir_fd=directory)
        fd = os.open(".next", os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600, dir_fd=directory)
        new = os.fdopen(fd, "w")
        try:
            fcntl.flock(fd, fcntl.LOCK_EX)
            suffix = " " + self.detail if outcome == "failed" and self.detail else ""
            new.write(f"{self.started} {self.workspace} {stage} {outcome}{suffix}\n")
            new.flush()
            os.replace(".next", "latest", src_dir_fd=directory, dst_dir_fd=directory)
        except BaseException:
            new.close()
            raise
        if self.current:
            self.current.close()
        self.current = new
        self.stage = stage

    def progress(self, event):
        if event == "verified":
            self.verified = self.stage in ("placement", "recovery", "attach-placement")
        elif event in ("spawn", "placement", "attach-spawn", "attach-placement"):
            self.update(event)

    def run(self, command):
        # Only the pinned workspace helper gets this pipe. Its normal
        # stdout, stderr, interactive stdin and exit status stay untouched.
        read_fd, write_fd = os.pipe()
        with os.fdopen(read_fd, "rb", buffering=0) as reader, os.fdopen(write_fd, "wb") as writer:
            def receive():
                events = {b"S": "spawn", b"P": "placement", b"V": "verified"}
                while code := reader.read(1):
                    try:
                        if code == b"!":
                            detail = reader.readline(80)
                            if re.fullmatch(rb"(wm|hypr):(occupied|pinned|viewer|slots|dock|count|peer|inventory)"
                                            rb"(:[0-9]{1,5}){4}:[A-Z-]\n", detail):
                                self.detail = detail[:-1].decode("ascii")
                            continue
                        self.progress(events[code])
                    except (OSError, ValueError, KeyError):
                        # Keep draining without leaking exceptions or blocking the child.
                        self.verified = False

            thread = threading.Thread(target=receive)
            thread.start()
            try:
                fd = writer.fileno()
                return subprocess.run(command, pass_fds=(fd,), env=dict(
                    os.environ, STARFLUX_PREVIEW_PROGRESS=str(fd))).returncode
            finally:
                writer.close()
                thread.join()


@contextlib.contextmanager
def runtime_environment(home, bootstrap, launch):
    if not bootstrap:
        yield
        return
    nix, drv = bootstrap
    if launch:
        launch.update("flux-build")
    # A unique out-link roots the entire tool closure through execute(), even
    # across concurrent builds. Never re-evaluate the mutable checkout.
    with tempfile.TemporaryDirectory() as directory:
        link = Path(directory) / "runtime"
        command = [nix, "build", "--offline", "--no-update-lock-file", "-L",
                   "--out-link", str(link), drv + "^out"]
        env = build_environment(home, str(Path(nix).parent))
        tests = writer_failure = False
        writer = b"agent_state::tests::codex_resume_checks_live_writer_and_allows_released_files"
        with subprocess.Popen(command, env=env, stderr=subprocess.PIPE) as child:
            while chunk := child.stderr.readline(8192):
                sys.stderr.buffer.write(chunk)
                sys.stderr.buffer.flush()
                # Persist only fixed stage codes. Accept rustc's test line, panic
                # header or failure list, including Nix's build-log prefix.
                line = chunk.rsplit(b"> ", 1)[-1].strip()
                writer_failure |= (line == writer or line == b"test " + writer + b" ... FAILED"
                                   or line.startswith(b"thread '" + writer + b"' ")
                                   or line == b"---- " + writer + b" stdout ----")
                tests |= (bool(re.search(rb"test result: FAILED\b", chunk)) or b"error: test failed," in chunk
                          or b"cargo test" in chunk and b"101" in chunk)
            code = child.wait()
        if code:
            if launch and tests and code > 0:
                launch.update("flux-tests-codex-writer" if writer_failure else "flux-tests")
            raise SystemExit(code)
        values = json.loads(link.read_bytes(), object_pairs_hook=unique)
        require(set(values) == {"STARFLUX_REMOTE_TOOLS", "STARFLUX_REMOTE_PATH",
                                "STARFLUX_REMOTE_SOURCE", "STARFLUX_HYPRCTL"}, "invalid runtime")
        os.environ.update(values)
        yield


def child_environment(pid, home, outer):
    proc = Path("/proc") / str(pid)
    values = dict(item.split(b"=", 1) for item in (proc / "environ").read_bytes().split(b"\0") if item)
    def get(key):
        return os.fsdecode(values.get(key.encode(), b""))

    # PORT wraps its own PATH and SHELL. SCREEN restores this separate
    # search path for the WM child, which launches the desktop helper.
    search = get("STARSCREEN_PORT_PATH")
    safe = all(re.fullmatch(r"/nix/store/[a-z0-9]{32}-[\w.+-]+/bin", d) for d in search.split(":"))

    def resolves(name, key):
        path = get(key)
        return bool(re.fullmatch(r"/nix/store/[a-z0-9]{32}-[\w.+-]+/bin/" + name, path)
                    and safe and shutil.which(name, path=search) == path)

    pins = {}
    for key, name in (("STARPORT_BIN", "starport"), ("STARSCREEN_BIN", "starscreen"),
                      ("STARWM_BIN", "starwm"), ("STARFLUX_BIN", "starflux"),
                      ("STARFLUX_DESKTOP_START_BIN", "starflux-desktop-start")):
        match = re.fullmatch(r"/nix/store/([a-z0-9]{32})-[\w.+-]+/bin/" + name, get(key))
        if match:
            pins[name] = match[1]
    cwd = os.readlink(proc / "cwd")
    return dict(pins=pins, graphics={k: bool(get(k)) for k in ("VK_DRIVER_FILES", "LIBGL_DRIVERS_PATH",
                                                        "__EGL_VENDOR_LIBRARY_FILENAMES")},
                home="preview" if get("HOME") == str(home) else "other" if get("HOME") else "unset",
                cwd="root" if cwd == "/" else "preview" if cwd == str(home) else "other",
                outer=all(get(k) == outer[k] for k in ("WAYLAND_DISPLAY", "XDG_RUNTIME_DIR")),
                xdg={k: bool(get("XDG_" + k)) for k in ("CONFIG_HOME", "DATA_HOME", "CACHE_HOME",
                                                          "STATE_HOME", "RUNTIME_DIR")},
                screen_path=safe, viewer_path_matches=bool(search) and get("PATH") == search,
                wm=resolves("starwm", "STARWM_BIN"), port=resolves("starport", "STARPORT_BIN"),
                helper=resolves("starflux-desktop-start", "STARFLUX_DESKTOP_START_BIN"),
                flux=resolves("starflux", "STARFLUX_BIN"),
                store_path=safe, tools={n: safe and bool(re.fullmatch(r"/nix/store/[a-z0-9]{32}-[\w.+-]+/bin/" + n,
                                            shutil.which(n, path=search) or ""))
                       for n in ("bash", "env", "git", "kitty", "nix", "python3", "codex", "nvim")})


def inner_evidence(ui, pid, home, env, report, session=b"flux-a"):
    # Follow only this viewer's owned descendants. Never print argv, paths,
    # environment values, log lines, titles or arbitrary exception text.
    todo, seen = [pid], set()
    rows = report["children"] = []
    # A named SCREEN server may have reparented. Include exact session
    # candidates for observation only. They never establish launch identity.
    detached = set()
    for proc in Path("/proc").iterdir():
        if not proc.name.isdecimal() or int(proc.name) == pid:
            continue
        try:
            if proc.stat().st_uid != os.getuid() or Path(os.readlink(proc / "exe")).name not in (
                    "starwm", ".starwm-wrapped", "starscreen", ".starscreen-wrapped",
                    "starport", ".starport-wrapped"):
                continue
            _, args = ui["port_process"](int(proc.name))
            if session in args and (b"--port" in args or b"--start-starflux-session" in args
                                     or args[:1] == [b"desktop"]):
                detached.add(int(proc.name))
            elif session == b"flux-b" and args[:2] == [b"--serve", b"port-flux-b"]:
                detached.add(int(proc.name))
        except (OSError, ValueError, ui["Refused"]):
            continue
    while (todo or detached) and len(seen) < 128:
        if not todo:
            todo.append(detached.pop())
        child = todo.pop()
        if child in seen:
            continue
        seen.add(child)
        try:
            ident, argv = ui["port_process"](child)
            proc = Path("/proc") / str(child)
            for task in (proc / "task").iterdir():
                todo.extend(map(int, (task / "children").read_text().split()))
            name = Path(ident[2]).name.removeprefix(".").removesuffix("-wrapped")
            if child == pid:
                continue
            if name.startswith("python") and argv[-3:] == [b"--desktop-start", b"--session", session]:
                name = "helper"
            if name not in ("starscreen", "starwm", "starport", "helper", "starflux", "kitty"):
                continue
            row = dict(role=name, starflux=b"--starflux" in argv, graphical=b"--graphical" in argv, session=session in argv, port=b"--port" in argv,
                       startup=b"--start-starflux-session" in argv,
                       environment=child_environment(child, home, env))
            if ui["identity"](child) == ident:
                rows.append(row)
        except (OSError, ValueError, ui["Refused"]):
            report["partial_process_inventory"] = True
    if todo or detached:
        report["partial_process_inventory"] = True


def startup_evidence(state, session, viewer_home, ui, report):
    phase = viewer_home / ".startup"
    report["helper_phase"] = "unrecorded"
    if os.path.lexists(phase):
        private(phase, 0o600)
        require(phase.stat().st_size <= 64, "phase")
        value = read(phase).decode()
        if value in {"mapping", "tool-path", "skill", "plans", "display", "state-lock",
                     "sibling", "state-create", "binding-write", "binding-lock", "kitty",
                     "kitty-failed", "kitty-closed", *("tool-" + n for n in ui["host"]["TOOLS"] + ["claude"])}:
            report["helper_phase"] = value
    root = state / session
    report["inner"] = "before-state"
    if os.path.lexists(root):
        private(root, 0o700)
        report["inner"] = "binding-present" if os.path.lexists(root / "desktop.json") else "partial-state"
    log = viewer_home / ".local/starscreen/cache/starscreen.log"
    report["screen_log"] = "absent"
    if os.path.lexists(log):
        report["guard"] = "screen-log"
        private(canonical(log), 0o600)
        with log.open("rb") as stream:
            stream.seek(max(0, log.stat().st_size - 65536))
            tail = stream.read(65536)
        report["screen_log"] = "transport" if b"Preview transport negotiated" in tail else "present"
        report["log_signals"] = [code for code, phrase in (
            ("attachment-timeout", b"Graphical attachment disconnected timed_out=true"),
            ("wm-started", b"STAR/FLUX STAR/WM child started"),
            ("wm-failed", b"STAR/FLUX STAR/WM child failed"),
            ("wm-exited", b"STAR/FLUX STAR/WM child exited"),
            ("missing-command", b"No such file or directory"), ("permission", b"Permission denied"),
            ("mapping", b"cannot load host session mapping"), ("tools", b"missing locked"),
            ("socket", b"expected an owned Wayland socket"), ("skill", b"embedded agent skill"),
            ("pin", b"STARFLUX_BIN differs"), ("error", b" ERROR ")) if phrase in tail]


def b_records(home):
    ui = runpy.run_path(str(ROOT / "scripts/preview-workspace.py"))
    state = home / ".flux-pair"
    base = state / ".preview-b"
    for directory in (state, base):
        private(canonical(directory), 0o700)
    marker, spawn, receipt = (base / name for name in
                              (".preview-started", ".preview-spawn", ".preview-viewer"))
    for path in (marker, spawn, receipt, state / "sessions.json"):
        private(path, 0o600)
    require(read(marker) == b"flux-b\n", "wrong reservation")
    attempt = base / ".restart"
    if os.path.lexists(attempt):
        private(attempt, 0o700)
        spawn, receipt = attempt / spawn.name, attempt / receipt.name
        for path in (spawn, receipt):
            private(path, 0o600)
    proof, record = (json.loads(read(path), object_pairs_hook=unique) for path in (spawn, receipt))
    pid = record["pid"]
    viewer = ui["viewer_home"](base, True)
    require(type(pid) is int and pid > 0 and record["status"] == "viewer-placed"
            and record["session"] == "flux-b" and record["workspace"] == 2
            and all(record[key] == proof[key] for key in ("pid", "identity", "monitor", "workspace", "parent"))
            and proof["mapping"] == digest(read(state / "sessions.json"))
            and proof["home"] == [viewer.stat().st_dev, viewer.stat().st_ino]
            and proof["marker"] == [marker.stat().st_dev, marker.stat().st_ino, marker.stat().st_ctime_ns],
            "inconsistent B evidence")
    return state, viewer, proof, record


def inspect_b(home):
    ui = runpy.run_path(str(ROOT / "scripts/preview-workspace.py"))
    state, viewer, proof, record = b_records(home)
    pid = record["pid"]
    report = dict(session="flux-b", placement="recorded", full_app_readiness="untested",
                  viewer_process="unavailable")
    startup_evidence(state, "flux-b", viewer, ui, report)
    report.pop("guard", None)
    for name in ("viewer", "kitty"):
        path = viewer / ("." + name + "-errors")
        if os.path.lexists(path):
            private(canonical(path), 0o600)
            with path.open("rb") as stream:
                data = stream.read(65536)
            report[name + "_errors"] = [phrase for phrase in (
                "Failed to initialize EGL", "Failed to connect to DBUS session bus",
                "Permission denied", "No such file or directory", "failed to create dri2 screen",
                "failed to choose pdev") if phrase.encode() in data]
    try:
        ident, argv = ui["port_process"](pid)
        if (ident != record["identity"] or ident[2] not in ui["WRAPPED_PORTS"]
                or argv != [b"desktop", b"--session", b"flux-b", b"--starflux"]):
            report["viewer_process"] = "mismatch"
            return report
        env = {k: os.environ.get(k, "") for k in ("WAYLAND_DISPLAY", "XDG_RUNTIME_DIR")}
        report.update(viewer_process="matched", environment=child_environment(pid, viewer, env))
        inner_evidence(ui, pid, viewer, env, report, b"flux-b")
        require(ui["identity"](pid) == ident, "viewer changed")
    except (OSError, ui["Refused"]):
        report["partial_process_inventory"] = True
    return report


def inspect_placement(a, home):
    ui = runpy.run_path(str(ROOT / "scripts/preview-workspace.py"))
    env = {k: os.environ.get(k, "") for k in ("WAYLAND_DISPLAY", "XDG_RUNTIME_DIR")}
    state = a.state = home / ".flux-pair"
    a.session = "flux-a"
    report = dict(version=1, checked=int(time.time()), recovery="unavailable", guard="outer-display")
    try:
        require(ui["native"](os.environ) and a.main and a.workspace == 2, "outer")
        a.main, a.description = ui["select_display"](ui["query"](a, env, "monitors"), a.main)
        report["guard"] = "state"
        private(state, 0o700)
        with lock(state):
            marker, receipt, spawn = (state / name for name in
                                      (".preview-started", ".preview-viewer", ".preview-spawn"))
            report["guard"] = "private-reservation"
            private(marker, 0o600)
            require(read(marker) == b"flux-a\n", "marker")
            viewer_home = ui["viewer_home"](state, True)
            report.update(receipt=os.path.lexists(receipt), spawn_proof=os.path.lexists(spawn))
            startup_evidence(state, "flux-a", viewer_home, ui, report)
            report["guard"] = "inventory"
            _, selected, _, clients = ui["snapshot"](a, env)
            matches = [(k, c) for k, c in clients.items() if ui["named_viewer"](a, env, c)]
            report.update(selected=selected, labeled=len(matches))
            report["guard"] = "unique-label"
            require(len(matches) == 1, "label")
            address, client = matches[0]
            pid = client["pid"]
            report["placement"] = ui["placement_guard"](a, env, client, pid, a.main) or "matched"
            report["guard"] = "viewer-process"
            process, argv = ui["port_process"](pid)
            report.update(pid=pid, known_port=process[2] in ui["WRAPPED_PORTS"],
                          argv=argv == [b"desktop", b"--session", b"flux-a", b"--starflux"],
                          session_leader=os.getsid(pid) == pid,
                          environment=child_environment(pid, viewer_home, env))
            inner_evidence(ui, pid, viewer_home, env, report)
            report["guard"] = "duplicate-or-incomplete"
            require(not report.get("partial_process_inventory") and not any(
                row["role"] == "starport" and row["session"] and not row["startup"]
                for row in report["children"]), "duplicate")
            report["guard"] = "neighbors"
            ui["native_neighbors"](a, clients, client)
            report["guard"] = "existing-receipt"
            require(not report["receipt"], "receipt")
            report["guard"] = "missing-original-spawn-identity"
            require(report["spawn_proof"], "proof")
            report["guard"] = "spawn-proof"
            private(spawn, 0o600)
            proof = json.loads(read(spawn), object_pairs_hook=unique)
            port = binary(proof["port"], "starport")
            require(proof == ui["reservation"](state, pid, process, a, port)
                    and ui["port_executable"](port, process[2]), "identity")
            report["guard"] = "process-or-display"
            require(report["argv"] and report["session_leader"] and report["environment"]["outer"]
                    and report["environment"]["home"] == "preview" and selected
                    and report["placement"] == "matched" and sum(c["pid"] == pid for c in clients.values()) == 1,
                    "viewer")
            report["guard"] = "prepared-pair"
            tools, search = remote()
            projects(a, home)
            a.prepare, a.preflight = True, False
            if not a.recover_placement:
                report.update(guard="pair-revalidation-required", recovery="opt-in")
                return report
            prepare(a, home, tools, search, resume=True)
            report["guard"] = "pinned-port"
            require(companions(a, tools, build_environment(home, search))["starport"] == port, "port")
            report["guard"] = "final-recheck"
            private(marker, 0o600)
            private(spawn, 0o600)
            private(state, 0o700)
            final = {}
            inner_evidence(ui, pid, viewer_home, env, final)
            require(not final.get("partial_process_inventory") and not any(
                row["role"] == "starport" and row["session"] and not row["startup"]
                for row in final["children"]), "duplicate")
            _, active, _, current = ui["snapshot"](a, env)
            ui["native_neighbors"](a, current, current.get(address))
            require(active and current.get(address) == client and sum(c["pid"] == pid for c in current.values()) == 1
                    and ui["port_process"](pid) == (process, argv)
                    and child_environment(pid, viewer_home, env) == report["environment"]
                    and os.getsid(pid) == pid and proof == ui["reservation"](state, pid, process, a, port)
                    and json.loads(read(spawn), object_pairs_hook=unique) == proof, "changed")
            record = dict(status="viewer-placed", pid=pid, address=address, monitor=a.main,
                          workspace=a.workspace, parent=a.parent, identity=process, full_app_readiness="untested")
            publish(receipt, json.dumps(record).encode())
            report.update(guard="verified", recovery="receipt-restored")
    except (ui["Refused"], OSError, ValueError, KeyError, TypeError, AttributeError,
            IndexError, OverflowError, RuntimeError, subprocess.SubprocessError) as exc:
        if isinstance(exc, ui["Refused"]) and exc.detail:
            report["conflict"] = exc.detail
    return report


def unused_b(runtime):
    # A stale entry is also a conflict. Never ask SCREEN to reuse or clean it.
    directory = runtime / "starcore-starscreen"
    private(canonical(directory), 0o700)
    require(not any(path.name.startswith("port-flux-b.") for path in directory.iterdir())
            and "port-flux-b." not in Path("/proc/net/unix").read_text(),
            "flux-b runtime already present")
    for proc in Path("/proc").iterdir():
        if not proc.name.isdecimal():
            continue
        try:
            if proc.stat().st_uid != os.getuid():
                continue
            argv = (proc / "cmdline").read_bytes().split(b"\0")
        except ProcessLookupError:
            continue
        except FileNotFoundError:
            if not proc.exists():
                continue
            raise
        require(not any(arg in (b"flux-b", b"port-flux-b") or arg.endswith(b"=flux-b") for arg in argv),
                "possible existing flux-b process")


def restart_evidence(a, home, ui, runtime):
    base = a.state / ".preview-b"
    require(not os.path.lexists(base / ".restart"), "B restart already reserved, inspect B")
    require(not os.path.lexists(a.state / "flux-b"), "B state or binding exists, inspect B")
    _, _, proof, record = b_records(home)
    require(isinstance(proof["identity"], list) and len(proof["identity"]) == 3
            and all(isinstance(x, str) for x in proof["identity"])
            and type(proof["pid"]) is int and type(proof["workspace"]) is int
            and type(record["workspace"]) is int and record["desktop_preflight_passed"] is True
            and re.fullmatch(r"0x[0-9a-fA-F]+", record["address"]), "invalid B receipt")
    binary(proof["port"], "starport")
    boot, start, exe = proof["identity"]
    require(boot == Path("/proc/sys/kernel/random/boot_id").read_text().strip()
            and isinstance(start, str) and start.isdecimal() and int(start) > 0
            and proof["parent"] == a.parent and proof["monitor"] == a.main
            and exe in ui["WRAPPED_PORTS"] and ui["port_executable"](proof["port"], exe)
            and proof["command"] == digest(os.fsencode(proof["port"])
                                             + b"\0desktop\0--session\0flux-b\0--starflux\0"),
            "stale or mismatched B spawn proof")
    try:
        unused_b(runtime)
        try:
            (Path("/proc") / str(record["pid"])).stat()
        except FileNotFoundError:
            pass
        else:
            raise ValueError("viewer PID present")
    except ValueError as exc:
        raise ValueError(f"{exc}. With no recording/export active, use Ctrl+Esc then lowercase q "
                         "in B to save and quit SCREEN. Wait for controller and viewer exit. "
                         "If already closed, inspect runtime files without deleting them.") from exc
    return proof, record, [(st.st_dev, st.st_ino, st.st_ctime_ns) for st in
                           (p.lstat() for p in (base, base / ".preview-spawn", base / ".preview-viewer"))]


def fresh_b(a, home, tools, search, ui, env):
    state = a.state = home / ".flux-pair"
    private(canonical(state), 0o700)
    a.host, a.session = "godvii", "flux-b"
    a.preflight, a.prepare = False, True
    projects(a, home)
    marker = state / ".preview-started"
    runtime, _ = ui["parent_socket"](env)
    target = state / ".preview-b"

    restart = getattr(a, "restart_b", False)
    expected = {"sessions.json", ".preview-home", ".preview-started"}
    if restart:
        expected.add(".preview-b")

    def check():
        private(state, 0o700)
        require({p.name for p in state.iterdir()} == expected,
                "expected only the interrupted private reservation")
        private(marker, 0o600)
        require(read(marker) == b"flux-a\n", "expected private flux-a")
        original = ui["viewer_home"](state, True)
        stamp = [(st.st_dev, st.st_ino, st.st_ctime_ns) for st in
                 (p.lstat() for p in (state, marker, original, state / "sessions.json"))]
        if restart:
            return stamp, restart_evidence(a, home, ui, runtime.parent)
        unused_b(runtime.parent)
        return stamp

    with lock(state), contextlib.ExitStack() as locks:
        if restart:
            private(canonical(target), 0o700)
            locks.enter_context(lock(target))
        prior = check()
        a.pair = prepare(a, home, tools, search, resume=True)
        inventory = ui["available"](a, env)
        vars(a).update(companions(a, tools, build_environment(home, search)))
        if restart:
            _, _, windows = inventory
            proof, record, _ = prior[1]
            require(proof["port"] == a.starport, "B PORT pin changed")
            # STAR/WM recycles letter slots. The old PID and session were
            # checked above. An unrelated window may now occupy that letter.
            occupant = windows.get(record["address"])
            reused = (occupant is not None and a.parent.startswith("STAR/WM ")
                      and occupant["pid"] > 0 and not ui["viewer"](occupant))
            require((occupant is None or reused)
                    and all(c["pid"] != record["pid"] for c in windows.values()),
                    "old B viewer still listed")

        def reserve():
            require(prepare(a, home, tools, search, resume=True) == a.pair
                    and check() == prior, "prepared pair or reservation changed")
            if restart:
                (target / ".restart").mkdir(mode=0o700)
            else:
                target.mkdir(mode=0o700)
            return target

        a.reserve_b = reserve
        report = dict(full_app_readiness="untested", session=a.session)
        ui["preview"](a, report)
        return report


def workstation(argv, bootstrap=None):
    parser = argparse.ArgumentParser(prog="preview", allow_abbrev=False)
    parser.add_argument("--workspace", type=int, default=2)
    parser.add_argument("--main", metavar="CONNECTOR")
    mode = parser.add_mutually_exclusive_group()
    parser.add_argument("--share", action="store_true", help="confirm whole-desktop sharing at first launch only")
    mode.add_argument("--launch", action="store_true")
    mode.add_argument("--inspect-b", action="store_true", help="read only private B startup evidence")
    mode.add_argument("--restart-b", action="store_true", help="retry a proven failed B after SCREEN quits")
    mode.add_argument("--fresh-b", action="store_true",
                      help="start a separate private flux-b after interrupted flux-a")
    mode.add_argument("--inspect-placement", action="store_true",
                      help="inspect interrupted private STAR/WM placement without launching")
    mode.add_argument("--recover-placement", action="store_true",
                      help="restore only a proven private viewer receipt")
    parser.add_argument("--save-report", action="store_true", help="save limited placement inspection privately")
    mode.add_argument("--diagnose", action="store_true",
                      help="inspect the outer desktop and target without preparing or launching")
    mode.add_argument("--reattach-private", action="store_true",
                      help="attach only after detaching a previously shared controller")
    parser.add_argument("--local-pin", action="append", help="digest saved at shared creation")
    mode.add_argument("--prepare-ssh", action="store_true")
    a = parser.parse_args(argv)
    if a.fresh_b or a.restart_b:
        require(a.main and a.workspace == 2 and not a.share and not a.save_report
                and sys.stdin.isatty() and sys.stderr.isatty(),
                "B launch requires an owner terminal, --main and workspace 2")
        a.launch = True
    if a.reattach_private:
        require(a.workspace == 2 and not a.share and argv.count("--reattach-private") == 1,
                "private reattach requires workspace 2 without sharing")
        require(a.local_pin and len(a.local_pin) == 1 and re.fullmatch("[0-9a-f]{64}", a.local_pin[0]),
                "private reattach requires one saved --local-pin")
        a.local_pin, = a.local_pin
        a.launch = True
    else:
        require(a.local_pin is None, "--local-pin requires --reattach-private")
    if a.share:
        require(a.launch and a.workspace == 2 and argv.count("--share") == 1
                and argv.count("--launch") == 1
                and sum(arg.split("=")[0] == "--workspace" for arg in argv) <= 1,
                "--share requires one first --launch on workspace 2")
        require(sys.stdin.isatty() and sys.stderr.isatty(), "sharing requires an owner terminal")
    require(1 <= a.workspace <= 99, "choose workspace 1–99")
    require(os.uname().nodename == "godvii", "wrong workstation")
    home = Path(pwd.getpwuid(os.getuid()).pw_dir)
    require(home == Path("/home/bstar"), "wrong workstation account")
    if a.inspect_b:
        require(not a.share and not a.save_report and a.workspace == 2, "read-only B inspection")
        print(json.dumps(inspect_b(home)))
        return
    if a.inspect_placement or a.recover_placement:
        require(a.main and a.workspace == 2, "placement inspection requires --main and workspace 2")
        report = inspect_placement(a, home)
        data = json.dumps(report) + "\n"
        print(data, end="", flush=True)
        if a.save_report:
            root = home / ".starflux-preview"
            private(root, 0o700)
            with tempfile.TemporaryDirectory(dir=root) as tmp:
                staged = Path(tmp) / "inspection"
                publish(staged, data.encode())
                os.replace(staged, root / "inspection")
        if a.recover_placement and report["recovery"] != "receipt-restored":
            raise SystemExit(1)
        return
    require(not a.save_report, "--save-report requires placement inspection")
    if a.diagnose and not os.environ.get("HYPRLAND_INSTANCE_SIGNATURE"):
        return execute(a, home)
    if not a.launch:
        with runtime_environment(home, bootstrap, None):
            return execute(a, home)
    launch = Launch(home, a.workspace)
    a.progress = launch.progress
    try:
        with runtime_environment(home, bootstrap, launch):
            result = execute(a, home, launch)
    except BaseException as exc:
        interrupted = (isinstance(exc, KeyboardInterrupt)
                       or isinstance(exc, SystemExit) and isinstance(exc.code, int) and exc.code < 0
                       or isinstance(exc, subprocess.CalledProcessError) and exc.returncode < 0)
        launch.update(launch.stage, "interrupted" if interrupted else "failed")
        raise
    else:
        launch.update(launch.stage, "verified" if launch.verified else "failed")
        if result is not None:
            sys.exit(result)
    finally:
        launch.current.close()


def execute(a, home, launch=None):
    if a.prepare_ssh:
        require(a.main is None, "display selection does not apply to SSH")
        projects(a, home)
        print(prepare_ssh(a, home, *remote()))
        return
    if a.launch:
        launch.update("preflight")
    require(os.environ.get("WAYLAND_DISPLAY") and os.environ.get("XDG_RUNTIME_DIR"),
            "run inside the outer godvii STAR/WM or Hyprland session")
    diagnostic = getattr(a, "diagnose", False)
    if not diagnostic:
        tools, search = remote()
    if os.environ.get("HYPRLAND_INSTANCE_SIGNATURE"):
        a.hyprctl = binary(os.environ["STARFLUX_HYPRCTL"], "hyprctl")
    host = host_checks()
    require(host["owned_display"](), "missing owned Wayland socket")
    if not diagnostic:
        require(host["render_access"](), "no accessible render node")
    ui = runpy.run_path(str(ROOT / "scripts/preview-workspace.py"))
    if a.launch or diagnostic:
        print(f"preview source={ROOT.name} backend_hint="
              + ("hypr" if os.environ.get("HYPRLAND_INSTANCE_SIGNATURE") else "wm"),
              file=sys.stderr, flush=True)
    env = {k: os.environ[k] for k in ("HYPRLAND_INSTANCE_SIGNATURE", "XDG_RUNTIME_DIR",
                                      "WAYLAND_DISPLAY") if k in os.environ}
    try:
        if a.main is None:
            a.main = os.environ.get("STARFLUX_PREVIEW_MAIN") or None
        if diagnostic:
            rows = ui["query"](a, env, "monitors")
            print(json.dumps(dict(desktop=getattr(a, "parent", "Hyprland"),
                                  outputs=[(m["name"], m["activeWorkspace"]["id"]) for m in rows],
                                  configured=a.main)), flush=True)
            a.main, a.description = ui["select_display"](rows, a.main)
            ui["available"](a, env)
            print(json.dumps(dict(status="available", monitor=a.main, workspace=a.workspace)))
            return
        a.main, a.description = main_display(a, ui, env)
        state = home / ".flux-pair"
        if getattr(a, "fresh_b", False) or getattr(a, "restart_b", False):
            require(ui["native"](os.environ), "B launch requires outer STAR/WM")
            launch.update("recovery")
            print(json.dumps(fresh_b(a, home, tools, search, ui, env)))
            return
        if a.reattach_private or (a.launch and os.path.lexists(state / ".preview-started")):
            launch.update("recovery")
            require(not a.share, "sharing is only available at first creation")
            try:
                print(json.dumps(resume(a, home, tools, search, ui, env)))
            except (ui["Refused"], OSError, ValueError, KeyError, TypeError, RuntimeError,
                    subprocess.SubprocessError, SystemExit) as exc:
                if isinstance(exc, ui["Refused"]):
                    launch.detail = getattr(exc, "detail", None)
                raise ValueError(f"{exc}. Inspect flux-a and its desktop binding before recovery. "
                                 "Keep the reservation and both worktrees.") from exc
            return
        ui["available"](a, env)
    except ui["Refused"] as exc:
        if launch:
            launch.detail = getattr(exc, "detail", None)
        raise ValueError(str(exc)) from exc

    if a.launch:
        launch.update("preparation")
    projects(a, home)
    a.preflight, a.prepare = False, a.launch
    result = prepare(a, home, tools, search)
    if not a.launch:
        print(json.dumps(result))
        return
    launch.update("preflight")
    command = result["argv"]
    code = launch.run(command)
    if code:
        sys.exit(code)
    if a.share:
        command.insert(command.index("--"), "--share")
    command.insert(command.index("--"), "--launch")
    code = launch.run(command)
    if code:
        sys.exit(code)
    return code


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    if sys.argv[1:2] in (["--godvii"], ["--bootstrap"]):
        os.umask(0o077)
        try:
            if sys.argv[1] == "--bootstrap":
                return workstation(sys.argv[4:], sys.argv[2:4])
            return workstation(sys.argv[2:])
        except (ValueError, KeyError, TypeError, OSError, RuntimeError,
                subprocess.SubprocessError) as exc:
            sys.exit(f"preview refused ({type(exc).__name__}): {exc}")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--prepare", action="store_true")
    mode.add_argument("--preflight", action="store_true")
    parser.add_argument("--eve", type=Path, required=True)
    for key in ("port", "screen", "wm", "trees"):
        parser.add_argument("--" + key, type=Path)
    for key in ("main", "description", "hyprctl"):
        parser.add_argument("--" + key)
    parser.add_argument("--screen-list", default="package-files.txt")
    args = parser.parse_args()
    os.umask(0o077)
    try:
        if not args.preflight and not all(vars(args)[k] for k in
                ("port", "screen", "wm", "trees", "main", "description", "hyprctl")):
            parser.error("plan and preparation require companion, trees and display arguments")
        require(args.preflight or os.uname().nodename == "godvii", "wrong workstation")
        home = Path(pwd.getpwuid(os.getuid()).pw_dir)
        tools, search = source_tools() if args.preflight else remote()
        print(json.dumps(prepare(args, home, tools, search)))
    except (ValueError, KeyError, TypeError, OSError, RuntimeError, subprocess.SubprocessError) as exc:
        reason = str(exc) if type(exc) is ValueError else type(exc).__name__
        sys.exit("preparation refused: " + reason)


if __name__ == "__main__":
    main()
