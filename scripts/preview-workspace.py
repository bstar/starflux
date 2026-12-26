"""Check or launch a local godvii preview on the selected main workspace."""
import argparse
import contextlib
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import runpy
import shutil
import socket
import struct
import stat
import subprocess
import sys
import time

host = runpy.run_path(str(Path(__file__).with_name("validate-host.py")))


class Refused(Exception):
    detail = None


def conflict(backend, code, message, total=0, target=0, pinned=0, panels=0, slot="-"):
    # Only fixed codes, validated slots and aggregate counts cross the receipt pipe.
    counts = [min(n, 99999) for n in (total, target, pinned, panels)]
    error = Refused(f"{message} [backend={backend} reason={code} windows={counts[0]} "
                    f"target={counts[1]} pinned={counts[2]} panels={counts[3]} slot={slot}]")
    error.detail = ":".join(map(str, (backend, code, *counts, slot)))
    raise error


def require(ok, reason):
    if not ok:
        raise Refused(reason)


def native(env):
    display = env.get("WAYLAND_DISPLAY")
    if env.get("HYPRLAND_INSTANCE_SIGNATURE"):
        if display and env.get("XDG_RUNTIME_DIR"):
            control = Path(env["XDG_RUNTIME_DIR"]) / f"starwm-{display}.sock"
            require(not os.path.lexists(control), "ambiguous outer desktop")
        return False
    return bool(display)


def parent_socket(env):
    runtime = Path(env["XDG_RUNTIME_DIR"])
    display = env["WAYLAND_DISPLAY"]
    require(runtime.is_absolute() and runtime.resolve(strict=True) == runtime
            and host["launcher"]["private"](runtime)
            and re.fullmatch(r"wayland-[0-9]+", display), "invalid outer Wayland display")
    return runtime / display, runtime / f"starwm-{display}.sock"


def connect_parent(peer, path):
    info = path.lstat()
    require(stat.S_ISSOCK(info.st_mode) and info.st_uid == os.getuid(), "unsafe parent socket")
    peer.settimeout(2)
    peer.connect(str(path))
    pid, uid, _ = struct.unpack("3i", peer.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12))
    if pid <= 0 or uid != os.getuid():
        conflict("wm", "peer", "wrong parent peer")
    return pid, info.st_ino


def request(args, env, *words):
    display, control = parent_socket(env)
    with socket.socket(socket.AF_UNIX) as wayland, socket.socket(socket.AF_UNIX) as peer:
        pid, inode = connect_parent(wayland, display)
        owner, endpoint = connect_parent(peer, control)
        proc = Path("/proc") / str(pid)
        argv = (proc / "cmdline").read_bytes().split(b"\0")
        require(pid == owner and (proc / "exe").resolve(strict=True).name in
                ("starwm", ".starwm-wrapped") and b"--port" not in argv
                and b"wayland" not in argv and b"--start-starflux-session" not in argv,
                "wrong or nested STAR/WM peer")
        binding = f"STAR/WM {display.name} {pid} {inode} {endpoint}"
        require(getattr(args, "parent", binding) == binding, "outer STAR/WM changed")
        args.parent = binding
        require(all(re.fullmatch(r"[A-Za-z0-9_.-]+", w) for w in words), "invalid argument")
        peer.sendall(("\x1f".join(words) + "\n").encode())
        peer.shutdown(socket.SHUT_WR)
        deadline = time.monotonic() + 3
        data = bytearray()
        while True:
            remaining = deadline - time.monotonic()
            require(remaining > 0, "STAR/WM timeout")
            peer.settimeout(remaining)
            chunk = peer.recv(65536)
            if not chunk:
                break
            data.extend(chunk)
            require(len(data) <= 1048576, "oversized STAR/WM reply")
        require(data.startswith(b"+"), "STAR/WM rejected " + words[0])
        return data[1:].decode().strip()


def inventory(args, env):
    try:
        return parse_inventory(args, env)
    except (Refused, KeyError, TypeError, ValueError, OSError) as exc:
        if isinstance(exc, Refused) and exc.detail:
            raise
        conflict("wm", "inventory", str(exc) if isinstance(exc, Refused) else "invalid STAR/WM snapshot")


def parse_inventory(args, env):
    def unique(pairs):
        require(len(dict(pairs)) == len(pairs), "duplicate STAR/WM field")
        return dict(pairs)

    status = json.loads(request(args, env, "status", "--json"), object_pairs_hook=unique)
    limit = status["workspaces"]

    def valid(n):
        return type(n) is int and 1 <= n <= limit

    require(type(limit) is int and valid(workspace(args)), "workspace outside STAR/WM bank")
    rows, clients = [], {}
    names = set()
    for output in status["outputs"]:
        name = output["name"]
        require(isinstance(name, str) and re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.-]{0,63}", name)
                and name not in names and valid(output["workspace"]), "invalid STAR/WM output")
        names.add(name)
        rows.append(dict(name=name, description=args.parent, id=name, focused=True,
                         activeWorkspace=dict(id=output["workspace"])))
    require(rows and isinstance(status["windows"], list), "invalid STAR/WM inventory")
    docks = status.get("docks", [])
    require(isinstance(docks, list), "invalid STAR/WM docks")
    running = {}
    for dock in docks:
        require(isinstance(dock, dict) and isinstance(dock.get("app"), str)
                and dock["app"].strip() and dock["app"] not in running
                and type(dock.get("running")) is bool, "ambiguous STAR/WM dock")
        running[dock["app"]] = dock["running"]
    for w in status["windows"]:
        slot, output, pid = w["slot"], w["output"], w["pid"]
        require(isinstance(slot, str) and re.fullmatch("[A-Z]", slot)
                and hex(ord(slot)) not in clients
                and output in names and valid(w["workspace"])
                and type(pid) is int and pid >= 0
                and type(w["pinned"]) is bool
                and (w["docked"] is None or isinstance(w["docked"], str))
                and all(isinstance(w[k], str) for k in ("app", "title")),
                "ambiguous STAR/WM window")
        # The compositor links a panel by docked, not by its client title or app ID.
        if w["docked"] is not None:
            if not running.pop(w["docked"], False):
                conflict("wm", "dock", "unverified or duplicate STAR/WM panel",
                         len(status["windows"]), panels=sum(c["docked"] is not None
                                                           for c in clients.values()), slot=slot)
        # Slot is a receipt key only. Never send a slot command.
        clients[hex(ord(slot))] = dict(pid=pid, monitor=output, workspace=dict(id=w["workspace"]),
                                  pinned=w["pinned"], docked=w["docked"], mapped=True,
                                  hidden=w.get("visible") is not True,
                                  title=w["title"], initialTitle="", initialClass="", **{"class": w["app"]})
    return rows, clients


def on_target(args, client):
    return (client["workspace"]["id"] == workspace(args)
            and (not hasattr(args, "parent") or client["monitor"] == args.main))


def query(args, env, kind):
    if native(env):
        require(kind == "monitors", "expected one native snapshot")
        return inventory(args, env)[0]
    result = subprocess.run([args.hyprctl, "-j", kind], env=env, timeout=4,
                            check=True, capture_output=True, stdin=subprocess.DEVNULL)
    rows = json.loads(result.stdout)
    require(isinstance(rows, list), "invalid compositor response")
    return rows


def select_display(rows, connector):
    choices = [(m["name"], m["description"]) for m in rows]
    require(all(isinstance(v, str) and v.strip() for pair in choices for v in pair)
            and len({name for name, _ in choices}) == len(rows), "invalid monitor inventory")
    matches = [pair for pair in choices if connector is None or pair[0] == connector]
    require(len(matches) == 1, "select --main CONNECTOR from " + json.dumps(choices))
    return matches[0]


def workspace(args):
    value = getattr(args, "workspace", 2)
    require(type(value) is int and 1 <= value <= 99, "choose workspace 1–99")
    return value


def snapshot(args, env):
    if native(env):
        rows, clients = inventory(args, env)
        require(select_display(rows, args.main) == (args.main, args.description),
                "outer STAR/WM binding changed")
        monitor = next(m for m in rows if m["name"] == args.main)
        return (monitor, monitor["activeWorkspace"]["id"] == workspace(args),
                sum(on_target(args, c) for c in clients.values()), clients)
    monitors, spaces, clients = (query(args, env, k) for k in ("monitors", "workspaces", "clients"))
    outputs = [m for m in monitors if m["name"] == args.main]
    require(args.main.strip() and args.description.strip() and len(outputs) == 1
            and outputs[0]["description"] == args.description, "unknown main display")
    monitor = outputs[0]
    require(monitor["specialWorkspace"]["id"] == 0, "special workspace open")
    targets = [w for w in spaces if w["id"] == workspace(args)]
    require(not targets or (len(targets) == 1 and targets[0]["monitor"] == args.main),
            f"workspace {workspace(args)} on wrong output or ambiguous")
    windows = {c["address"]: c for c in clients}
    require(len(windows) == len(clients) and all(re.fullmatch(r"0x[0-9a-fA-F]+", a)
                                                for a in windows), "ambiguous clients")
    selected = bool(targets and monitor["focused"] is True
                    and monitor["activeWorkspace"]["id"] == workspace(args))
    return monitor, selected, targets[0]["windows"] if targets else 0, windows


def native_neighbors(args, clients, reserved=None):
    local = [c for c in clients.values() if c is not reserved and c["monitor"] == args.main]
    counts = (len(clients), sum(on_target(args, c) for c in local),
              sum(c["pinned"] for c in local),
              sum(c["pinned"] and c["docked"] is not None for c in local))
    for address, c in clients.items():
        if c is reserved:
            continue
        slot = chr(int(address, 16))
        location = f"STAR/WM slot {slot} on {c['monitor']} workspace {c['workspace']['id']}"
        reason = terminal_conflict(args, c) if viewer(c) else None
        if reason:
            conflict("wm", "viewer", f"possible existing viewer in {location}, inspect flux-a before retry "
                     f"(classification={reason})",
                     *counts, slot)
        if c["monitor"] == args.main and (on_target(args, c) or c["pinned"]):
            if not (c["pinned"] and c["docked"] is not None):
                conflict("wm", "pinned" if c["pinned"] else "occupied",
                         f"occupied workspace or pinned window in {location}", *counts, slot)
    if reserved is None and len(clients) >= 26:
        conflict("wm", "slots", "all STAR/WM slots A-Z occupied, retry when a slot is free", *counts)


def unchanged_slots(before, after):
    # Visibility can change on workspace selection and titles can change at any time.
    for address, c in before.items():
        require(address in after and all(c[k] == after[address][k] for k in
                ("pid", "class", "monitor", "workspace", "pinned", "docked")),
                f"STAR/WM slot {chr(int(address, 16))} changed, inspect placement before retry")


def exclusive_workspace(args, monitor, count, clients, reserved=None):
    others = [c for c in clients.values() if c is not reserved]
    return count == int(reserved is not None) and not any(
        on_target(args, c) or (c.get("pinned") and c["monitor"] == monitor["id"]) for c in others)


def available(args, env):
    monitor, selected, count, windows = snapshot(args, env)
    if native(env):
        native_neighbors(args, windows)
        return monitor, selected, windows
    pinned = sum(bool(c.get("pinned")) and c["monitor"] == monitor["id"] for c in windows.values())
    target = sum(on_target(args, c) for c in windows.values())
    require(type(count) is int and count >= 0, "invalid Hyprland workspace count")
    if not exclusive_workspace(args, monitor, count, windows):
        code = "pinned" if pinned else "occupied" if target else "count"
        conflict("hypr", code, f"workspace {workspace(args)} occupied or pinned on Hyprland "
                 f"(reported={count})", len(windows), target, pinned)
    if any(viewer(c) for c in windows.values()):
        conflict("hypr", "viewer", "possible existing viewer", len(windows), target, pinned)
    return monitor, selected, windows


def dispatch(args, env, action, target):
    if native(env):
        require(action == "workspace" and target == workspace(args), "unsafe native action")
        request(args, env, "ws", str(target), args.main)
        return
    result = subprocess.run([args.hyprctl, "dispatch", action, str(target)], env=env,
                            timeout=4, check=True, capture_output=True, stdin=subprocess.DEVNULL)
    require(result.stdout.strip() == b"ok", "workspace selection failed")


def named_viewer(args, env, client):
    if native(env):
        return client["class"] == "starport" and client["title"] == f"STAR/PORT · {args.session}"
    return viewer(client)


def viewer(client):
    return any("starport" in re.sub("[^a-z0-9]", "", client[key].lower())
               for key in ("class", "initialClass", "title", "initialTitle"))


PINS = {
    "STARPORT_BIN": "starport",
    "STARSCREEN_BIN": "starscreen",
    "STARWM_BIN": "starwm",
    "STARFLUX_BIN": "starflux",
    "STARFLUX_DESKTOP_START_BIN": "starflux-desktop-start",
}


def port_executable(port, executable):
    # The named output links to wrapProgram's launcher in the actual package.
    target = Path(port).resolve(strict=True)
    wrapped = target.with_name(".starport-wrapped")
    return executable == str(target) or (
        executable == str(wrapped) and not wrapped.is_symlink()
        and wrapped.is_file() and os.access(wrapped, os.X_OK))


def identity(pid):
    require(type(pid) is int and pid > 0, "invalid viewer PID")
    proc = Path("/proc") / str(pid)
    require(proc.stat().st_uid == os.getuid(), "wrong viewer owner")
    return [Path("/proc/sys/kernel/random/boot_id").read_text().strip(),
            (proc / "stat").read_text().rsplit(")", 1)[1].split()[19],
            os.readlink(proc / "exe")]


# Discovery precedes the companion build. Trust the workstation release
# location and known immutable PORT outputs, never a store basename alone.
LOCAL_PORT = "/home/bstar/projects/star/starport/target/release/starport"
WRAPPED_PORTS = {
    "/nix/store/6wqy7jnz7i202mix40hp7i120wyjwwp1-starport-0.1.0/bin/.starport-wrapped",
    "/nix/store/8xsrmpjjgkgrndmmlvg2810bvh9zkhpq-starport-0.1.0/bin/.starport-wrapped",
}


def port_process(pid):
    # Bracket argv with owner, boot, start time and kernel executable checks.
    process = identity(pid)
    raw = (Path("/proc") / str(pid) / "cmdline").read_bytes()
    require(identity(pid) == process, "process-changed")
    require(raw.endswith(b"\0") and raw[0] != 0, "missing-argv")
    return process, raw[:-1].split(b"\0")[1:]


def terminal_conflict(args, client):
    if client["class"] != "starport" or client["title"] != "STAR/PORT":
        return "app-or-title"
    if client["docked"] not in (None, "starport"):
        return "dock-mismatch"
    try:
        pid = client["pid"]
        process, argv = port_process(pid)
        exe = process[2]
        if (exe not in (LOCAL_PORT, LOCAL_PORT + " (deleted)") and exe not in WRAPPED_PORTS
                and not (getattr(args, "starport", None) and port_executable(args.starport, exe))):
            return "untrusted-executable"
        if argv and (argv[0] != b"--" or len(argv) < 2 or not argv[1]):
            return "desktop-mode" if argv[0] == b"desktop" else "unknown-mode"
        # Carry the first verified identity across discovery, workspace
        # selection, placement and focus even when the numeric PID survives.
        if not hasattr(args, "_terminals"):
            args._terminals = {}
        if args._terminals.setdefault(pid, process) != process:
            return "process-changed"
    except (Refused, OSError, IndexError, OverflowError, UnicodeError):
        return "owner-or-process-unavailable"
    return None


def desktop_process(pid):
    try:
        process, argv = port_process(pid)
        require(argv[:1] == [b"desktop"], "reserved process is not a desktop viewer")
        return process
    except (OSError, IndexError, OverflowError, UnicodeError) as exc:
        raise Refused("viewer process unavailable") from exc


def focus_existing(args, env, record):
    def verify():
        monitor, selected, count, clients = snapshot(args, env)
        address = record["address"]
        client = clients.get(address)
        if native(env):
            native_neighbors(args, clients, client)
        require(record.get("parent") == getattr(args, "parent", None)
                and client and named_viewer(args, env, client) and client["pid"] == record["pid"]
                and client["mapped"] is True and not client.get("pinned") and client.get("docked") is None
                and (not client["hidden"] or (native(env) and not selected))
                and monitor["id"] == client["monitor"] and args.main == record["monitor"]
                and workspace(args) == record["workspace"] == client["workspace"]["id"]
                and (native(env) or exclusive_workspace(args, monitor, count, clients, client))
                and not any(c is not client and (c["pid"] == client["pid"] or (not native(env) and viewer(c)))
                            for c in clients.values())
                and record["identity"] == (desktop_process(client["pid"]) if native(env) else identity(client["pid"])),
                "reserved viewer changed or closed, inspect flux-a before retry")
        return selected, address, clients

    _, address, before = verify()
    if native(env):
        dispatch(args, env, "workspace", workspace(args))
    else:
        dispatch(args, env, "focuswindow", "address:" + address)
    selected, _, after = verify()
    if native(env):
        unchanged_slots(before, after)
    require(selected, "viewer workspace focus failed")
    return dict(status="viewer-placed", monitor=args.main, workspace=workspace(args),
                address=address, pid=record["pid"], full_app_readiness="untested")


def launch_environment(paths, *, remote_path=None):
    # SCREEN replaces PATH for the nested desktop. Give both generations
    # of PORT the same search path, including the remote shell's helper.
    bins = [str(Path(paths[name]).parent) for name in host["HELP"]]
    search = os.pathsep.join(dict.fromkeys(
        bins + (remote_path or os.environ["STARFLUX_REMOTE_PATH"]).split(os.pathsep)))
    for name, path in paths.items():
        require(shutil.which(name, path=search) == path, "pinned tool shadowed: " + name)
    env = {key: os.environ[key] for key in (
        "XDG_RUNTIME_DIR", "WAYLAND_DISPLAY", "HYPRLAND_INSTANCE_SIGNATURE",
        "LANG", "LC_ALL", "USER", "LOGNAME", "VK_DRIVER_FILES",
        "LIBGL_DRIVERS_PATH", "__EGL_VENDOR_LIBRARY_FILENAMES",
    ) if key in os.environ}
    env.update({key: paths[name] for key, name in PINS.items()})
    env.update(PATH=search, STARSCREEN_PORT_PATH=search, SHELL=paths["bash"], HOME="/dev/null")
    return env


def viewer_home(state, attach):
    # One locked reservation owns the SCREEN project, including while detached.
    # Retire it with the pair only after the server has stopped.
    home = state / ".preview-home"
    if not attach:
        home.mkdir(mode=0o700)
    require(home.is_absolute() and home.resolve(strict=True) == home
            and host["launcher"]["private"](home)
            and stat.S_IMODE(home.stat().st_mode) == 0o700, "unsafe preview home")
    return home


def shared_launcher(paths):
    prep = runpy.run_path(str(Path(__file__).with_name("prepare-preview.py")))
    return prep["shared_launcher"](paths)


def reservation(state, pid, process, args, port):
    def stamp(path):
        st = path.lstat()
        return [st.st_dev, st.st_ino, st.st_ctime_ns]

    marker = state / ".preview-started"
    session = args.session.encode()
    require(marker.read_bytes() == session + b"\n", "reservation changed")
    home = viewer_home(state, True)
    raw = (Path("/proc") / str(pid) / "cmdline").read_bytes()
    require(raw.split(b"\0")[1:] == [b"desktop", b"--session", session, b"--starflux", b""]
            and raw.split(b"\0", 1)[0] in {os.fsencode(port), os.fsencode(process[2])}
            and identity(pid) == process and os.getsid(pid) == pid, "viewer argv or session mismatch")
    return dict(pid=pid, identity=process, parent=args.parent, monitor=args.main,
                command=hashlib.sha256(raw).hexdigest(),
                workspace=workspace(args), port=port, marker=stamp(marker),
                home=stamp(home)[:2], mapping=hashlib.sha256(
                    (args.state / "sessions.json").read_bytes()).hexdigest())


def placement_guard(args, env, client, pid, output):
    for guard, ok in (
        ("pid", client["pid"] == pid), ("monitor", client["monitor"] == output),
        ("workspace", client["workspace"]["id"] == workspace(args)),
        ("pinned", not client.get("pinned")), ("docked", client.get("docked") is None),
        ("label", named_viewer(args, env, client)),
        ("visibility", client["mapped"] is True and not client["hidden"]),
    ):
        if not ok:
            return guard
    return None


def preview(args, report):
    require(os.uname().nodename == args.host == "godvii", "wrong workstation")
    require(args.session in args.pair[::3], "unmapped session")
    result = host["validate"](args, local=True)
    report.update(desktop_preflight_passed=result["desktop_preflight_passed"],
                  android_prerequisites_passed=result["android_prerequisites_passed"],
                  failed_checks=[k for k, ok in result["checks"].items() if not ok])
    require(result["desktop_preflight_passed"], "desktop prerequisites failed")
    if not native(os.environ):
        require(os.environ.get("HYPRLAND_INSTANCE_SIGNATURE") and args.hyprctl,
                "missing outer Hyprland session or tool")
        host["store_binary"](args.hyprctl, "hyprctl")
    paths = result["paths"]
    port = paths["starport"]
    usage = host["probe"]([port, "desktop", "--help"]).decode()
    flags = host["port_flags"](usage)
    require({"--session", "--starflux"} <= flags, "local desktop syntax unconfirmed")
    if native(os.environ):
        require(not getattr(args, "hyprctl", None), "outer desktop changed")
        args.parent = args.description
    env = launch_environment(paths)
    attach = getattr(args, "attach", False)
    if attach:
        require("--attach-only" in flags,
                "STAR/PORT lacks --attach-only, inspect flux-a")
    argv = [port, "desktop", "--session", args.session, "--attach-only" if attach else "--starflux"]
    share = getattr(args, "share", False)
    if share:
        require(args.launch and not attach and args.session == "flux-a" and workspace(args) == 2
                and hasattr(args, "state") and {"--share", "--ssh", "--remote-executable"} <= flags,
                "sharing requires first flux-a launch on workspace 2 and capable STAR/PORT")
        require(sys.stdin.isatty() and sys.stderr.isatty(), "sharing requires an owner terminal")
        require(set(args.state.iterdir()) == {args.state / "sessions.json"},
                "existing or ambiguous preview state")
        relay = shared_launcher(paths)
        print("WARNING: Creation uses SSH to godvii. Trusted viewers using the SAME ACCOUNT can see the ENTIRE flux-a desktop, "
              "including terminals, secrets, notifications and future windows. Only proceed if "
              "you trust everyone with account access. Use Stop sharing or detach to revoke viewing.\n"
              "Owner: type SHARE flux-a to continue: ", file=sys.stderr, end="", flush=True)
        try:
            answer = sys.stdin.readline()
        except KeyboardInterrupt:
            raise Refused("sharing cancelled") from None
        require(answer == "SHARE flux-a\n", "sharing cancelled")
        argv.extend(["--share", "--ssh", "godvii", "--remote-executable", relay])
    monitor, selected, before = available(args, env)
    output = monitor["id"]
    require((native(env) and output == args.main) or (type(output) is int and output >= 0), "invalid output ID")
    if not args.launch:
        report.update(status="dry-run", argv=argv, monitor=args.main, workspace=workspace(args))
        return
    if not monitor["focused"]:
        dispatch(args, env, "focusmonitor", output)
        monitor, selected, before = available(args, env)
        require(monitor["id"] == output and monitor["focused"] is True, "focus failed")
    if native(env) or not selected:
        previous = before
        dispatch(args, env, "workspace", workspace(args))
        monitor, selected, before = available(args, env)
        if native(env):
            unchanged_slots(previous, before)
        require(monitor["id"] == output and selected, "workspace selection failed")
    state = getattr(args, "state", None)
    if attach:
        # The caller holds the same directory lock as main(). Leave the
        # reservation alone and invalidate old placement before attempting spawn.
        home = viewer_home(args.state, True)
        (args.state / ".preview-viewer").unlink()
    else:
        # State may change while waiting for the owner or switching workspaces.
        if share:
            require(shared_launcher(paths) == relay and set(args.state.iterdir()) == {args.state / "sessions.json"},
                    "preview state changed during confirmation")
        # Keep the reservation even on timeout or a failed spawn.
        if hasattr(args, "reserve_b"):
            require(native(env) and not share and args.session == "flux-b", "private flux-b only")
            state = args.reserve_b()
        if getattr(args, "restart_b", False):
            require(hasattr(args, "reserve_b"), "missing B reservation")
            home = viewer_home(state, True)
        else:
            with (state / ".preview-started").open("x") as marker:
                marker.write(("shared " if share else "") + args.session + "\n")
            home = viewer_home(state, False)
    evidence = state / ".restart" if getattr(args, "restart_b", False) else state
    env["HOME"] = str(home)
    progress = getattr(args, "progress", lambda event: None)
    try:
        progress("attach-spawn" if attach else "spawn")
        with contextlib.ExitStack() as stack:
            errors = subprocess.DEVNULL
            if hasattr(args, "reserve_b"):
                fd = os.open((evidence if getattr(args, "restart_b", False) else home) / ".viewer-errors", os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
                errors = stack.enter_context(os.fdopen(fd, "wb"))
            child = subprocess.Popen(argv, cwd="/", env=env, stdin=subprocess.DEVNULL,
                                     stdout=subprocess.DEVNULL, stderr=errors, start_new_session=True)
    except OSError:
        if not attach and not hasattr(args, "reserve_b"):
            home.rmdir()  # Only an empty, never-spawned home is safe to remove.
        raise
    progress("attach-placement" if attach else "placement")
    report.update(status="started-unverified", pid=child.pid)
    deadline = time.monotonic() + 15
    pending = False
    observed = None
    while time.monotonic() < deadline:
        require(child.poll() is None, f"viewer exited during placement ({child.returncode})")
        if (not pending and native(env) and not attach and not share
                and (args.session == "flux-a" or hasattr(args, "reserve_b")) and state is not None):
            # Capture the child while it is still ours. The Nix wrapper may
            # briefly be bash before exec, so never persist the wrapper PID alone.
            process = identity(child.pid)
            if port_executable(port, process[2]):
                proof = reservation(state, child.pid, process, args, port)
                require(child.poll() is None, "viewer exited before reservation proof")
                prep = runpy.run_path(str(Path(__file__).with_name("prepare-preview.py")))
                prep["publish"](evidence / ".preview-spawn", json.dumps(proof).encode())
                pending = True
        current, selected, count, clients = snapshot(args, env)
        require(current["id"] == output and selected, "output changed")
        added = clients.keys() - before.keys()
        require(len(added) <= 1 and (native(env) or not any(
            viewer(clients[a]) for a in clients.keys() & before.keys())),
                "ambiguous new viewer")
        if native(env):
            unchanged_slots(before, clients)
            native_neighbors(args, clients, clients[next(iter(added))] if added else None)
        if added:
            address, = added
            client = clients[address]
            require(observed in (None, address), "viewer placement slot changed")
            observed = address
            guard = placement_guard(args, env, client, child.pid, output)
            require(sum(c["pid"] == child.pid for c in clients.values()) == 1,
                    "viewer placement PID count")
            # STAR/WM can report the new surface before its title or first
            # visible frame. Retry only this child, rechecking every guard.
            if native(env) and guard in ("label", "visibility") and (
                    guard == "visibility" or (client["class"] in ("", "starport")
                    and client["title"] in ("", "STAR/PORT", f"STAR/PORT · {args.session}"))):
                report["waiting_for"] = guard
                time.sleep(0.2)
                continue
            require(not guard, f"viewer placement mismatch ({guard})")
            report.pop("waiting_for", None)
            require((native(env) or exclusive_workspace(args, current, count, clients, client))
                    and child.poll() is None, "viewer identity or placement mismatch")
            process = desktop_process(child.pid) if native(env) else identity(child.pid)
            require(port_executable(port, process[2]) and child.poll() is None,
                    "viewer executable does not match pinned STAR/PORT")
            if native(env) and not attach and not share and (args.session == "flux-a" or hasattr(args, "reserve_b")) and not pending:
                continue
            report.update(status="viewer-placed", address=address, monitor=args.main, workspace=workspace(args))
            if hasattr(args, "state"):
                record = dict(report, identity=process)
                if native(env):
                    record["parent"] = args.parent
                require(child.poll() is None, f"viewer exited during placement ({child.returncode})")
                if pending:
                    require(proof == reservation(state, child.pid, process, args, port),
                            "viewer reservation changed")
                publisher = runpy.run_path(str(Path(__file__).with_name("prepare-preview.py")))["publish"]
                publisher(evidence / ".preview-viewer", json.dumps(record).encode())
            progress("verified")
            return
        time.sleep(0.2)
    raise Refused("viewer timeout during placement: " + report.get("waiting_for", "window"))


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--share", action="store_true")
    parser.add_argument("--launch", action="store_true")
    parser.add_argument("--workspace", type=int, default=2)
    parser.add_argument("--hyprctl")
    for name in ("main", "description", "session", *host["HELP"]):
        parser.add_argument("--" + name, required=True)
    parser.add_argument("--host", choices=["godvii"], required=True)
    parser.add_argument("--state", type=Path, required=True)
    parser.add_argument("pair", nargs=6)
    args = parser.parse_args()
    channel = os.environ.pop("STARFLUX_PREVIEW_PROGRESS", None)
    stream = None
    if channel is not None:
        fd = int(channel)
        require(fd > 2 and stat.S_ISFIFO(os.fstat(fd).st_mode), "invalid progress pipe")
        os.set_inheritable(fd, False)
        stream = os.fdopen(fd, "wb", buffering=0)

        def progress(event):
            try:
                stream.write({"spawn": b"S", "placement": b"P", "verified": b"V"}[event])
            except OSError:
                pass  # Parent interrupted. Preserve reservation and placement checks.
        if args.launch:
            args.progress = progress
    report = dict(status="refused", full_app_readiness="untested")
    try:
        fd = os.open(args.state, os.O_DIRECTORY | os.O_NOFOLLOW)
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
            require(not os.path.lexists(args.state / ".preview-started"),
                    "previous launch reserved, inspect session before retry")
            preview(args, report)
        finally:
            os.close(fd)
    except (Refused, OSError, ValueError, KeyError, AttributeError, TypeError,
            RuntimeError, subprocess.SubprocessError) as exc:
        report["reason"] = str(exc) if isinstance(exc, Refused) else type(exc).__name__
        if isinstance(exc, Refused) and exc.detail and stream is not None:
            try:
                stream.write(b"!" + exc.detail.encode("ascii") + b"\n")
            except OSError:
                pass
        print(json.dumps(report))
        return 1
    finally:
        if stream is not None:
            stream.close()
    print(json.dumps(report))
    return 0


if __name__ == "__main__":
    sys.exit(main())
