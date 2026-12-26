"""Run with locked nix develop -c python3 -IB scripts/test-preview-headless.py
WM_OUTPUT PORT_OUTPUT ../starport/tests/named_screen.py WM_ENV_JSON

Use WM's pinned shell LD_LIBRARY_PATH and __EGL_VENDOR_LIBRARY_FILENAMES
in WM_ENV_JSON. Only the PTY peer is simulated. No desktop preflight or SSH.
"""
import json
import os
from pathlib import Path
import runpy
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from types import SimpleNamespace

ui = runpy.run_path(str(Path(__file__).with_name("preview-workspace.py")))


def exercise(root, wm, port, fixture, wm_env):
    env = {k: os.environ[k] for k in ("LIBGL_DRIVERS_PATH", "__EGL_VENDOR_LIBRARY_FILENAMES", "VK_DRIVER_FILES")}
    env.update(HOME=str(root), PATH=str(Path(shutil.which("sleep")).parent),
               XDG_RUNTIME_DIR=str(root), XDG_CONFIG_HOME=str(root / "config"),
               XDG_STATE_HOME=str(root / "state"), XDG_DATA_HOME=str(root / "data"),
               XDG_CACHE_HOME=str(root / "cache"), DBUS_SESSION_BUS_ADDRESS=f"unix:path={root}/none",
               WLR_BACKENDS="headless", WLR_HEADLESS_OUTPUTS="1", WLR_RENDERER="pixman",
               LIBGL_ALWAYS_SOFTWARE="1", STARWM_NOTIFICATIONS="0", STARWM_WL_EXIT_WITH_CHILD="1")
    children = []

    def start(*argv):
        proc = subprocess.Popen(argv, cwd=root, env=env, start_new_session=True,
                                stdin=subprocess.DEVNULL)
        children.append(proc)
        return proc

    def wait(check):
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline:
            for child in children:
                if child.poll() is not None:
                    raise RuntimeError(f"{child.args} exited {child.returncode}")
            if value := check():
                return value
            time.sleep(.05)
        raise TimeoutError(check.__code__.co_firstlineno)

    try:
        config = root / "sway.conf"
        config.write_text("xwayland disable\nseat seat0 fallback true\n")
        start(shutil.which("sway"), "-c", config)
        env["WAYLAND_DISPLAY"] = wait(lambda: next((p.name for p in root.glob("wayland-*") if p.is_socket()), None))
        graphics = json.loads(wm_env.read_text())
        for key in ("LD_LIBRARY_PATH", "__EGL_VENDOR_LIBRARY_FILENAMES"):
            env[key] = graphics[key]
        if "LIBGL_DRIVERS_PATH" in graphics:
            env["LIBGL_DRIVERS_PATH"] = graphics["LIBGL_DRIVERS_PATH"]
        start(wm / "bin/starwm", "session", "--window", "--", shutil.which("sleep"), "90")
        control = wait(lambda: next(root.glob("starwm-wayland-*.sock"), None))
        env["WAYLAND_DISPLAY"] = control.name.removeprefix("starwm-").removesuffix(".sock")
        args = SimpleNamespace(session="flux-a", workspace=2)
        print(ui["request"](args, env, "status", "--json"), flush=True)
        rows, _ = ui["inventory"](args, env)
        args.main, args.description = ui["select_display"](rows, None)
        assert not ui["available"](args, env)[1]
        ui["dispatch"](args, env, "workspace", 2)
        assert ui["available"](args, env)[1]
        screen = root / "starscreen"
        (root / "current").mkdir()
        screen.write_text(f"#!{sys.executable} -IB\n" + fixture.read_text())
        screen.chmod(0o700)
        env["STARSCREEN_BIN"] = str(screen)
        binary = port / "bin/starport"
        child = start(binary, "desktop", "--session", args.session, "--starflux")
        wait(lambda: json.loads(ui["request"](args, env, "status", "--json"))["windows"])
        print(ui["request"](args, env, "status", "--json"), flush=True)
        _, selected, count, clients = ui["snapshot"](args, env)
        (address, client), = clients.items()
        assert selected and count == 1 and client["pid"] == child.pid
        assert ui["named_viewer"](args, env, client) and not client["hidden"]
        identity = ui["identity"](child.pid)
        assert ui["port_executable"](binary, identity[2])
        record = dict(address=address, pid=child.pid, identity=identity, monitor=args.main,
                      workspace=2, parent=args.parent)
        ui["request"](args, env, "ws", "1", args.main)
        assert ui["snapshot"](args, env)[3][address]["hidden"]
        recovered = ui["focus_existing"](args, env, record)
        assert recovered["status"] == "viewer-placed" and recovered["pid"] == child.pid
        print(recovered)
        wait(lambda: (root / "current/input").exists())
        def mapped():
            window, = json.loads(ui["request"](args, env, "status", "--json"))["windows"]
            return window["visible"] and window["pid"] == child.pid and window["w"] > 0 and window["h"] > 0 and window

        print(wait(mapped))
        assert json.loads((root / "current/argv").read_text()) == ["--port", args.session, "--starflux"]
    finally:
        for proc in reversed(children):
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            proc.wait()


if __name__ == "__main__":
    if not __debug__:
        sys.exit("Assertions must be enabled")
    with tempfile.TemporaryDirectory(dir="/tmp") as tmp:
        exercise(Path(tmp), *map(Path, sys.argv[1:]))
