"""Validate a pair or open FLUX inside a selected STAR/PORT desktop."""
import argparse
import contextlib
import hashlib
import fcntl
import json
import os
from pathlib import Path
import pwd
import re
import stat
import sys
import shutil
import subprocess
import tempfile
from subprocess import run as run_checker


def private(path):
    st = path.lstat()
    return (not path.is_symlink() and path.is_dir() and st.st_uid == os.getuid()
            and st.st_mode & 0o077 == 0)


def workspace_inventory(tree):
    # SHA-256 map of the base workspace plus the seven reviewed overlay files.
    files = {}
    for directory, dirs, names in os.walk(tree / "workspace", onerror=raise_walk_error):
        root = Path(directory)
        if root.is_symlink() or any((root / d).is_symlink() for d in dirs) or not (dirs or names):
            raise ValueError("redirected or empty workspace directory")
        for name in names:
            path = root / name
            info = path.lstat()
            if (not stat.S_ISREG(info.st_mode) or info.st_nlink != 1
                    or info.st_uid != os.getuid() or info.st_mode & 0o022):
                raise ValueError("unsafe workspace file")
            files[str(path.relative_to(tree))] = hashlib.sha256(path.read_bytes()).hexdigest()
    if hashlib.sha256(json.dumps(files, sort_keys=True).encode()).hexdigest() != (
            "729d32e85faa0d8cf58cb91ef5d8ea13eef6eee61244e96980bd139e736ae781"):
        raise ValueError("unexpected workspace inventory")


def raise_walk_error(error):
    raise error


def preview_binding(plan, slot, display, shutdown=False):
    tree = Path(plan["cwd"])
    trees = Path(pwd.getpwuid(os.getuid()).pw_dir) / ".flux-preview-trees"
    rows = [["flux-" + s, "eve", str(trees / ("eve-" + s))] for s in "ab"]
    base, host, fields = read_mapping()
    if (host != "godvii" or fields != sum(rows, []) or not private(trees)
            or tree != trees / ("eve-" + slot) or tree.resolve() != tree or not private(tree)
            or plan["session"] != "flux-" + slot or plan["env"]["HOME"] != str(base / plan["session"] / "home")):
        parser.error("wrong prepared slot")
    marker = trees / ".preview-receipt"
    info = marker.lstat()
    if (not stat.S_ISREG(info.st_mode) or info.st_nlink != 1 or info.st_uid != os.getuid()
            or stat.S_IMODE(info.st_mode) != 0o600):
        parser.error("unsafe receipt")
    original, revision, digest, recorded = json.loads(marker.read_bytes())
    original = Path(original)
    if (recorded != rows or revision != "f0d3112d181fe340fdabda8848aa35559def9522"
            or digest != "70e85d12748e391262f6de1485266388c2b113f5cec1d9b1808da8c009a351ec"
            or not original.is_absolute() or original.is_relative_to(trees)):
        parser.error("unreviewed preview receipt")
    link = tree / ".git"
    if link.is_symlink() or not link.is_file():
        parser.error("missing worktree registration")
    gitdir = Path(link.read_text().removeprefix("gitdir: ").rstrip("\n"))
    if (link.read_text() != f"gitdir: {gitdir}\n" or gitdir.parent != original / ".git/worktrees"
            or gitdir.resolve() != gitdir or (gitdir / "HEAD").is_symlink() or (gitdir / "gitdir").is_symlink()
            or (gitdir / "gitdir").read_text() != str(link) + "\n"
            or (gitdir / "HEAD").read_text() != revision + "\n"):
        parser.error("wrong detached checkout")
    checker = original / "workspace/android-preview.py"
    if checker.resolve() != checker or not checker.is_file() or checker.stat().st_nlink != 1:
        parser.error("unsafe original checker")
    code = checker.read_bytes()
    if hashlib.sha256(code).hexdigest() != "806557fcba28c3d21629602dff773e08ce676bc7de2385a9f43311cd5a6b0fc5":
        parser.error("unapproved checker")
    workspace_inventory(tree)
    bootstrap = ("import sys; sys.argv.pop(0); __file__ = sys.argv[0]; "
                 "exec(compile(" + repr(code) + ", __file__, 'exec'))")
    result = run_checker([sys.executable, "-IB", "-c", bootstrap, str(checker),
                          "--shutdown" if shutdown else "--runtime"], cwd=tree,
                         env={"HOME": "/dev/null"}, stdin=subprocess.DEVNULL, capture_output=True)
    if result.returncode or result.stdout != (digest + "\n").encode():
        parser.error("selected Android checkout failed validation")
    if shutdown:
        return
    script = tree / "workspace/android-transaction.py"
    code = script.read_bytes()
    if hashlib.sha256(code).hexdigest() != "16e595d8bb70d80a496316c5606541cf117607cb8a121172355aeae43d0e2437":
        parser.error("unreviewed Android transaction")
    namespace = {"__name__": "binding_check"}
    exec(compile(code, str(script), "exec"), namespace)
    namespace["ENV"] = {"EVE_FLUX_HOME": plan["env"]["HOME"], "EVE_DISPLAY": str(display)}
    with contextlib.chdir(tree):
        namespace["binding"](slot)
        with namespace["compositor"](display, slot):
            pass


LIVE_ACTIONS = ("update", "unit", "logs")


def require_supervisor(tree, slot):
    root = tree / "android/.local" / slot
    marker = root / "preview.started"
    if (root.resolve() != root or not root.is_dir() or not private(root) or os.path.lexists(root / "manual.started")
            or marker.is_symlink() or not marker.is_file() or marker.stat().st_nlink != 1
            or marker.stat().st_uid != os.getuid() or marker.stat().st_mode & 0o077):
        parser.error("expected a private graphical preview reservation")
    with marker.open("rb") as receipt:
        if not receipt.readline(4096).startswith(os.fsencode(root) + b"/"):
            parser.error("wrong preview reservation")
        try:
            fcntl.flock(receipt, fcntl.LOCK_SH | fcntl.LOCK_NB)
        except BlockingIOError:
            return
    parser.error("no live graphical supervisor, inspect preview.started")


def preview_run(command, plan, env, slot):
    result = subprocess.run(command, cwd=plan["cwd"], env=env, stdin=subprocess.DEVNULL,
                            stdout=subprocess.PIPE)
    if result.returncode:
        if result.stdout:
            sys.stdout.buffer.write(result.stdout)
        raise SystemExit(result.returncode)
    try:
        ready = json.loads(result.stdout)
    except ValueError:
        parser.error("missing or malformed Android result, inspect session before retry")
    if command[-1] == "logs":
        tags = ("AndroidRuntime", "System.err", "OpenGLRenderer", "Choreographer", "EveFixture", "other")
        if (not isinstance(ready, dict) or set(ready) != {"status", "events"}
                or ready["status"] != "logs" or not isinstance(ready["events"], list)
                or len(ready["events"]) > 64 or not all(
                    isinstance(event, list) and len(event) == 2 and event[0] in ("W", "E", "F")
                    and event[1] in tags for event in ready["events"])):
            parser.error("invalid fixture log events")
    elif (not isinstance(ready, dict) or ready.get("status") != "foreground"
            or ready.get("serial") != {"a": "emulator-5560", "b": "emulator-5562"}[slot]
            or ready.get("activity") != "com.mysticaleve.fixture/.MainActivity"
            or type(ready.get("pid")) is not int or ready["pid"] <= 0):
        parser.error("unverified Android foreground result, inspect session before retry")
    # Emit only the validated fields even if the transport supplied duplicate JSON keys.
    if command[-1] == "logs":
        print(json.dumps(ready))
    else:
        sys.stdout.write(result.stdout.decode())
    raise SystemExit(0)


def setup_guard(plan, slot, socket, record, binding):
    if ("EVE_ANDROID_LICENSE_ACCEPTED" in os.environ
            or any(key in os.environ for key in ("SSH_CONNECTION", "SSH_TTY", "TMUX", "STY"))
            or not all(stream.isatty() for stream in (sys.stdin, sys.stdout, sys.stderr))
            or len({os.ttyname(fd) for fd in range(3)}) != 1
            or os.tcgetpgrp(0) != os.getpgrp()):
        parser.error("use a private foreground local terminal without inherited approval")
    tree = Path(plan["cwd"])
    reservation = record.parent.parent / ".preview-started"
    if os.path.lexists(reservation):
        info = reservation.lstat()
        if (not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid() or info.st_nlink != 1
                or info.st_mode & 0o077 or reservation.read_bytes() not in (b"flux-a\n", b"flux-b\n")):
            parser.error("shared or ambiguous viewer reservation")
    if (record.is_symlink() or json.loads(record.read_text()) != binding
            or socket.stat().st_ino != binding["inode"]
            or os.environ.get("HOME") != plan["env"]["HOME"]):
        parser.error("desktop changed during setup")
    preview_binding(plan, slot, socket)
    fd = os.open(tree, os.O_RDONLY | os.O_DIRECTORY)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        root = tree / "android/.local" / slot
        for directory in (tree / "android", root.parent, root):
            if os.path.lexists(directory) and (directory.is_symlink() or not directory.is_dir()
                                               or directory.stat().st_uid != os.getuid()):
                parser.error("ambiguous Android directory")
        if any(os.path.lexists(root / name) for name in ("manual.started", "preview.started")):
            parser.error("Android reserved, inspect before setup")
        return root.exists() and any(root.iterdir())
    finally:
        os.close(fd)


def setup_checklist(session, check, existing):
    # Only the operator can observe the other terminal's exit status.
    def ask(message):
        answer = input(f"[{session}] {message} (anything else cancels) ")
        return answer, check()

    print("No SDK command runs here. Use a second private development terminal in", session)
    print("Stop if terms are incomplete or unacceptable, or slot status is uncertain.")
    answer, occupied = ask("Type fresh for a new stopped slot or ready for an already provisioned stopped slot")
    if answer == "fresh" and (existing or occupied):
        parser.error("existing slot data, inspect manually before provisioning")
    if answer == "ready" and not occupied:
        parser.error("missing provisioned slot")
    if answer not in ("fresh", "ready"):
        raise SystemExit(1)
    steps = ("state",) if answer == "ready" else ("versions", "provision", "state")
    for step in steps:
        while True:
            if step == "provision":
                answer, _ = ask("Only if still unprovisioned and stopped, type show provision")
                if answer != "show provision":
                    raise SystemExit(1)
            print("Decide independently after personal review. Never export approval or save shell history.")
            print("May download dependencies." if step != "state" else "Offline cache check.")
            print(f"EVE_ANDROID_LICENSE_ACCEPTED=1 starflux-android {step}")
            answer, _ = ask(f"After exit zero type {step} done, after inspecting failure type retry {step}")
            if answer == f"{step} done":
                break
            if answer != f"retry {step}":
                raise SystemExit(1)
    print(f"{session}: operator reported offline state success. No preview started.")
    raise SystemExit(0)


def startup_phase(phase):
    # Only the private named launch has this directory. A failed diagnostic
    # write must never prevent the desktop from opening.
    if sys.argv[1:3] != ["--desktop-start", "--session"] or sys.argv[3:] not in (["flux-a"], ["flux-b"]):
        return
    try:
        state = Path(pwd.getpwuid(os.getuid()).pw_dir) / ".flux-pair"
        if sys.argv[3] == "flux-b":
            if not private(state):
                return
            state = state / ".preview-b"
        home = state / ".preview-home"
        if not private(state) or not private(home) or os.environ.get("HOME") != str(home):
            return
        with tempfile.TemporaryDirectory(dir=home) as tmp:
            path = Path(tmp) / "startup"
            with os.fdopen(os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "w") as out:
                out.write(phase)
            os.replace(path, home / ".startup")
        return home
    except (OSError, KeyError):
        pass


def run_session(plan, pair, action, tools, android):
    root = Path(plan["state"])
    if not private(root.parent):
        parser.error("use a private owned state parent (0700)")
    startup_phase("display")
    runtime = os.environ.get("XDG_RUNTIME_DIR")
    display = os.environ.get("WAYLAND_DISPLAY")
    if android == "stop":
        socket = None
    elif not runtime or not Path(runtime).is_absolute() or not display:
        parser.error("run inside the selected Wayland desktop")
    else:
        socket = (Path(runtime) / display).resolve()
    if socket and (not socket.is_socket() or socket.stat().st_uid != os.getuid()):
        parser.error("expected an owned Wayland socket")
    binding = dict(pair=pair, display=str(socket), inode=socket.stat().st_ino if socket else None)
    record = root / "desktop.json"
    children = [Path(value) for key, value in plan["env"].items()
                if key not in ("PATH", "SHELL")]
    if action == "launch":
        parent = os.open(root.parent, os.O_RDONLY | os.O_DIRECTORY)
        try:
            startup_phase("state-lock")
            fcntl.flock(parent, fcntl.LOCK_EX)
            startup_phase("sibling")
            other = next(Path(item["state"]) for item in pair if item["session"] != plan["session"])
            if os.path.lexists(other):
                if not private(other) or (other / "desktop.json").is_symlink():
                    parser.error("unsafe sibling state")
                sibling = json.loads((other / "desktop.json").read_text())
                if sibling["pair"] != pair or sibling["display"] == str(socket):
                    parser.error("pair mismatch or desktop already assigned")
            startup_phase("state-create")
            root.mkdir(mode=0o700)
            for child in children:
                child.mkdir(mode=0o700)
            startup_phase("binding-write")
            with record.open("x") as out:
                json.dump(binding, out)
        finally:
            os.close(parent)
    if (not private(root) or not all(map(private, children))
            or (socket and (record.is_symlink() or not record.is_file()
                            or json.loads(record.read_text()) != binding))):
        parser.error("desktop, pair or private state mismatch")
    if android:
        if os.environ.get("HOME") != plan["env"]["HOME"]:
            parser.error("expected the selected FLUX home")
        workspace = Path(plan["cwd"]) / "workspace"
        if (workspace.is_symlink() or not all(
                (workspace / name).is_file() and not (workspace / name).is_symlink()
                for name in ("flake.nix", "flake.lock"))):
            parser.error("expected a locked workspace in the configured eve-convex checkout")
        slot = "a" if pair[0]["session"] == plan["session"] else "b"
        command = [tools["nix"], "run", "--impure", "--no-update-lock-file",
                   f"path:./workspace#android-{slot}", "--", android]
        env = dict(plan["env"], WAYLAND_DISPLAY=str(socket) if socket else "",
                   NIX_CONFIG="experimental-features = nix-command flakes")
        for key in ("LANG", "USER", "LOGNAME", "SSL_CERT_FILE", "NIX_SSL_CERT_FILE"):
            if key in os.environ:
                env[key] = os.environ[key]
        if android in ("review", "setup"):
            expected = root.parent.parent / ".flux-preview-trees" / f"eve-{slot}"
            if plan["session"] != f"flux-{slot}" or Path(plan["cwd"]) != expected:
                parser.error("wrong Android review target")
            if android == "setup":
                paths = (Path(plan["cwd"]), root, record, root.parent / "sessions.json", Path(plan["env"]["HOME"]))
                identity = [path.lstat() for path in paths]

                def check():
                    if any(not os.path.samestat(before, path.lstat()) for before, path in zip(identity, paths)):
                        parser.error("setup identity changed")
                    return setup_guard(plan, slot, socket, record, binding)

                existing = check()
                if input(f"Disconnect viewers. Type private {plan['session']} to confirm exclusive local input: ") != (
                        "private " + plan["session"]):
                    raise SystemExit(1)
                check()
            else:
                preview_binding(plan, slot, socket)
            env["NIX_USER_CONF_FILES"] = "/dev/null"
            terms = subprocess.run(
                [tools["nix"], "eval", "--offline", "--no-update-lock-file", "--raw",
                 "path:./workspace#androidLicense.x86_64-linux"],
                cwd=plan["cwd"], env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE)
            if terms.returncode or not terms.stdout.strip():
                parser.error("pinned terms unavailable, stop here")
            guide = (workspace / "ANDROID.md").read_text()
            if not guide.strip():
                parser.error("missing Android guide, stop here")
            print(f"Android fixture review only · {plan['session']} · {plan['cwd']}")
            print(guide)
            print(terms.stdout.decode())
            print(f"End of review · {plan['session']} · no approval or launch.")
            if android == "setup":
                check()
                setup_checklist(plan["session"], check, existing)
            print("Stop if any terms are missing or unacceptable. Close to cancel.")
            print("Disconnect interactive viewers. Only a trusted operator in a private shell in this session may proceed.")
            print("After personal acceptance, manually prefix starflux-android preview with")
            print("EVE_ANDROID_LICENSE_ACCEPTED set to 1 for that invocation only. Never export it.")
            raise SystemExit(0)
        approval = os.environ.get("EVE_ANDROID_LICENSE_ACCEPTED")
        if approval == "1":
            env["EVE_ANDROID_LICENSE_ACCEPTED"] = approval
        # An explicitly approved state probe checks the same cached SDK app.
        # Plain state remains available without license approval.
        offline = android in ("preview", *LIVE_ACTIONS, "stop") or (android == "state" and approval == "1")
        if offline or android not in ("state", "accel"):
            if approval != "1":
                parser.error("prior explicit SDK approval required, see workspace/ANDROID.md")
            env["NIX_USER_CONF_FILES"] = "/dev/null"
        preview_binding(plan, slot, socket, android == "stop")
        if offline:
            command = [tools["nix"], "run", "--offline", "--impure", "--no-update-lock-file",
                       "--option", "builders", "", "--option", "max-jobs", "0",
                       f"path:./workspace#android-{slot}", "--", android]
        tree = Path(plan["cwd"])
        # Serialize across Nix evaluation too, before the shell selects its unit branch.
        if android not in (*LIVE_ACTIONS, "preview", "stop"):
            raise SystemExit(subprocess.run(command, cwd=plan["cwd"], env=env, stdin=subprocess.DEVNULL).returncode)
        lock = os.open(tree, os.O_RDONLY | os.O_DIRECTORY)
        try:
            try:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                parser.error("Android session busy, wait for completion")
            if android in LIVE_ACTIONS:
                require_supervisor(tree, slot)
            if android in ("preview", "update", "logs"):
                preview_run(command, plan, env, slot)
            raise SystemExit(subprocess.run(command, cwd=plan["cwd"], env=env, stdin=subprocess.DEVNULL).returncode)
        finally:
            os.close(lock)
    if action == "reattach":
        print(json.dumps(dict(verified=plan["session"], display=str(socket))))
        return
    startup_phase("binding-lock")
    with record.open() as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        env = {k: v for k, v in os.environ.items() if k in (
            "LANG", "LC_ALL", "TZ", "USER", "LOGNAME", "DBUS_SESSION_BUS_ADDRESS",
            "VK_DRIVER_FILES", "LIBGL_DRIVERS_PATH", "__EGL_VENDOR_LIBRARY_FILENAMES",
            "LD_LIBRARY_PATH", "XDG_DATA_DIRS", "NIX_SSL_CERT_FILE", "SSL_CERT_FILE")}
        env.update(plan["env"], WAYLAND_DISPLAY=str(socket),
                   PIPEWIRE_RUNTIME_DIR=runtime, XDG_SESSION_TYPE="wayland",
                   NIX_CONFIG="experimental-features = nix-command flakes")
        # Never import the outer desktop's editor command or shell fragments.
        for key in ("EDITOR", "VISUAL"):
            override = os.environ.get(key, "")
            trusted = (re.fullmatch(r"/nix/store/[a-z0-9]{32}-[\w.+-]+/bin/[\w+-]+", override)
                       and shutil.which(Path(override).name, path=env["PATH"]) == override)
            env[key] = override if trusted else tools["nvim"]
        home = startup_phase("kitty")
        with contextlib.ExitStack() as stack:
            errors = None
            if home:
                with contextlib.suppress(OSError):
                    fd = os.open(home / ".kitty-errors", os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
                    errors = stack.enter_context(os.fdopen(fd, "wb"))
            result = subprocess.run([tools["kitty"], "-o", "linux_display_server=wayland",
                                     *plan["argv"]], cwd=plan["cwd"], env=env, stderr=errors)
        startup_phase("kitty-failed" if result.returncode else "kitty-closed")
        raise SystemExit(result.returncode)


def desktop_args(argv, android):
    # The desktop supplies only a slug. Never select configuration via HOME,
    # XDG overrides, the working directory or a client-provided pathname.
    if len(argv) != 2 or argv[0] != "--session" or not re.fullmatch(
            r"[a-z][a-z0-9-]{0,34}", argv[1]):
        raise ValueError("usage: starflux-desktop-start --session NAME")
    base, host, fields = read_mapping()
    if argv[1] not in fields[::3]:
        raise ValueError("session is not configured in sessions.json")
    return ["--reattach" if android else "--launch", argv[1], "--host", host, "--state", str(base),
            "--", *fields]


def read_mapping():
    uid = os.getuid()
    home = Path(pwd.getpwuid(uid).pw_dir)
    base = home / ".flux-pair"
    if (not home.is_absolute() or home.resolve() != home or home.stat().st_uid != uid
            or home.stat().st_mode & 0o022 or not private(base)):
        raise ValueError(f"expected secure owned home and private {base} (0700)")
    mapping = base / "sessions.json"
    fd = os.open(mapping, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as stream:
        info = os.fstat(fd)
        if (not stat.S_ISREG(info.st_mode) or info.st_uid != uid
                or stat.S_IMODE(info.st_mode) != 0o600 or info.st_nlink != 1):
            raise ValueError(f"expected private owned regular file {mapping} (0600)")
        data = json.load(stream)
    if (not isinstance(data, dict) or set(data) != {"host", "pair"}
            or not isinstance(data["host"], str)
            or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9.-]*", data["host"])
            or not isinstance(data["pair"], list) or len(data["pair"]) != 2):
        raise ValueError(f"expected host and ordered pair in {mapping}")
    fields = []
    for row in data["pair"]:
        if (not isinstance(row, list) or len(row) != 3
                or not all(isinstance(v, str) and chr(0) not in v for v in row)
                or not Path(row[2]).is_absolute() or ".." in Path(row[2]).parts):
            raise ValueError("expected [session, project, absolute worktree] in pair")
        fields.extend(row)
    return base, data["host"], fields


parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
parser.add_argument("--host", required=True, help="Omarchy SSH alias in STAR/PORT")
parser.add_argument("--state", required=True, type=Path)
mode = parser.add_mutually_exclusive_group()
mode.add_argument("--plan-only", action="store_true")
for action in ("launch", "reattach", "recover"):
    mode.add_argument("--" + action, metavar="SESSION")
parser.add_argument("--require-claude", action="store_true")
parser.add_argument("pair", nargs=6, metavar="FIELD",
                    help="SESSION PROJECT WORKTREE, repeated twice")
def make_plans(args, base, selected, tools, search):
    plans = []
    trees = []
    for name, project, directory in (args.pair[:3], args.pair[3:]):
        if not re.fullmatch(r"[a-z][a-z0-9-]{0,34}", name) or not project.strip():
            parser.error("use a lowercase session slug and nonempty project")
        tree = Path(directory).expanduser().resolve()
        root = base / name
        if not tree.is_dir() or not os.access(tree, os.W_OK) or tree.is_relative_to("/nix/store"):
            parser.error("expected writable project directory")
        if (not selected and os.path.lexists(root)) or any(p["session"] == name for p in plans):
            parser.error("session state exists or name repeated")
        if any(tree.is_relative_to(t) or t.is_relative_to(tree) for t in trees):
            parser.error("worktrees must be disjoint")
        trees.append(tree)
        env = {key: str(root / child) for key, child in {
            "HOME": "home", "XDG_RUNTIME_DIR": "run", "XDG_DATA_HOME": "data", "XDG_CONFIG_HOME": "config",
            "XDG_CACHE_HOME": "cache", "XDG_STATE_HOME": "state", "TMPDIR": "tmp",
            "CODEX_HOME": "codex", "CLAUDE_CONFIG_DIR": "claude",
            "CARGO_HOME": "cargo", "CARGO_TARGET_DIR": "target",
            "GRADLE_USER_HOME": "gradle", "ANDROID_AVD_HOME": "avd",
        }.items()}
        if tools:
            env.update(PATH=search, SHELL=tools["bash"])
        plans.append(dict(host=args.host, session=name, project=project, cwd=str(tree),
                          state=str(root), env=env,
                          argv=[tools.get("starflux", "starflux"), "--graphical",
                                "--workspace", name, "--directory", str(tree)]))
    for plan in plans:
        root = Path(plan["state"])
        if any(root.is_relative_to(t) or t.is_relative_to(root) for t in trees):
            parser.error("session state overlaps a worktree")
    return plans


def main():
    argv = sys.argv[1:]
    android = None
    if argv[:1] == ["--android-review"]:
        if len(argv) != 2 or argv[1] not in ("flux-a", "flux-b"):
            parser.error("expected a named Android review session")
        android = "review"
        argv = ["--desktop-start", "--session", argv[1]]
    if argv[:1] == ["--android"]:
        parser.prog = "starflux-android"
        actions = ("setup", "versions", "state", "accel", "provision", "emulator", "run", "instrument", "cold", "stop", "preview", *LIVE_ACTIONS)
        if argv[1:] == ["--help"]:
            print("starflux-android ACTION  (" + ", ".join(actions) + ")\n"
                  "setup opens pinned review and a manual checklist in a private local terminal. "
                  "Disconnect viewers first. It never runs SDK actions.\n"
                  "With one-shot SDK approval in the matching live preview, update rebuilds, "
                  "unit runs offline debug tests and logs shows up to 64 fixture severity/tag pairs.\n"
                  "Use instrument and cold only on a separate manual emulator. "
                  "Inspect private android/.local/<slot>/<action>.*/result and the reported Gradle log on failure.")
            raise SystemExit(0)
        if len(argv) != 2 or argv[1] not in actions:
            parser.error("expected one action from " + ", ".join(actions))
        android = argv[1]
        session = Path(os.environ.get("HOME", "")).parent.name
        argv = ["--desktop-start", "--session", session]
    if argv[:1] == ["--desktop-start"]:
        if not android:
            parser.prog = "starflux-desktop-start"
        try:
            startup_phase("mapping")
            argv = desktop_args(argv[1:], android)
        except (OSError, ValueError, KeyError) as error:
            parser.error(f"cannot load host session mapping: {error}")
    args = parser.parse_args(argv)
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9.-]*", args.host):
        parser.error("expected SSH host alias")
    base = args.state.expanduser().resolve()
    if base.is_relative_to("/nix/store") or not base.is_dir() or not os.access(base, os.W_OK):
        parser.error("choose an existing writable state parent outside the store")

    selected = next((v for v in (args.launch, args.reattach, args.recover)
                     if v is not None), None)
    if selected is not None and (not selected or selected not in args.pair[::3]):
        parser.error("select a session from the pair")
    tools = {}
    startup_phase("tool-path")
    search = os.environ.get("STARFLUX_REMOTE_PATH", "")
    if android or (not args.plan_only and args.reattach is None):
        if not search or any(not Path(d).is_relative_to("/nix/store") or ".." in Path(d).parts
                             for d in search.split(":")):
            parser.error("enter the locked remote shell")
        required = ["starflux", "codex", "git", "bash", "nix", "kitty", "nvim", "python3"]
        if android:
            required = ["nix", "bash"]
        elif args.require_claude or shutil.which("claude", path=search):
            required.append("claude")
        for tool in required:
            startup_phase("tool-" + tool)
            path = shutil.which(tool, path=search)
            if not path or not Path(path).resolve().is_relative_to("/nix/store"):
                parser.error(f"missing locked {tool} in remote shell")
            if tool == "starflux" and os.environ.get("STARFLUX_BIN", path) != path:
                parser.error("STARFLUX_BIN differs from locked starflux")
            tools[tool] = path
        if not android:
            skill = Path(__file__).resolve().parents[1] / "docs/agent-skill.md"
            startup_phase("skill")
            check = subprocess.run([tools["starflux"], "agent", "skill"],
                                   env={"PATH": search, "HOME": "/dev/null", "LC_ALL": "C"},
                                   cwd="/", stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                   stderr=subprocess.DEVNULL)
            if check.returncode or check.stdout != skill.read_bytes():
                parser.error("embedded agent skill differs from checkout")

    startup_phase("plans")
    plans = make_plans(args, base, selected, tools, search)
    if selected:
        plan = next(p for p in plans if p["session"] == selected)
        pair = [{k: p[k] for k in ("host", "session", "project", "cwd", "state")} for p in plans]
        try:
            action = "launch" if args.launch else "recover" if args.recover else "reattach"
            run_session(plan, pair, action, tools, android)
        except (EOFError, KeyboardInterrupt):
            if android == "setup":
                raise SystemExit(1)
            raise
        except (OSError, ValueError, KeyError, TypeError, RuntimeError, IndexError) as error:
            parser.error(str(error))
        raise SystemExit
    print(json.dumps(dict(dry_run=True, tools=tools, sessions=plans), indent=2))


if __name__ in ("__main__", "<run_path>"):
    try:
        main()
    finally:
        if sys.argv[1:2] == ["--android-review"] and sys.stdin.isatty():
            try:
                input("Press Enter to close this read-only review. ")
            except EOFError:
                pass
