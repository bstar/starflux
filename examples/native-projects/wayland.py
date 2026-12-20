"""Private native-window smoke test. No access to an existing compositor or PTY."""
import json
import os
from pathlib import Path
import subprocess as sp
import tempfile
import time

target = Path(__file__).resolve().parents[2] / "target"
binary = target / "flux-preview/release/flux-native-preview"


def wait(check):
    for _ in range(160):
        if value := check():
            return value
        time.sleep(.05)
    raise AssertionError(f"timeout on line {check.__code__.co_firstlineno}")


def stop(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=4)
        except sp.TimeoutExpired:
            process.kill()
            process.wait()


with tempfile.TemporaryDirectory(dir=target, prefix="wl-") as tmp:
    root = Path(tmp)
    env = dict(HOME=tmp, PATH=os.environ["PATH"], LANG="C.UTF-8", TMPDIR=tmp,
               XDG_RUNTIME_DIR=tmp, XDG_CONFIG_HOME=tmp, XDG_DATA_HOME=tmp,
               XDG_CACHE_HOME=tmp, XDG_STATE_HOME=tmp, WLR_BACKENDS="headless",
               WLR_HEADLESS_OUTPUTS="1", WLR_RENDERER="pixman",
               DBUS_SESSION_BUS_ADDRESS="unix:path="+tmp+"/absent")
    config = root / "sway.conf"
    config.write_text("xwayland disable\ndefault_border none\n"
                      "output HEADLESS-1 mode 1500x860\nseat seat0 fallback true\n")

    def launch(*args):
        child_env = dict(env)
        if args[0] == binary:
            child_env["LD_LIBRARY_PATH"] = os.environ.get("LD_LIBRARY_PATH", "")
        return sp.Popen(args, env=child_env, cwd=root, start_new_session=True, stdin=sp.DEVNULL)

    def call(*args):
        return sp.check_output(args, env=env, cwd=root, timeout=6)

    def frame(label, modal=False):
        # Wait for the right frame instead of assuming an unoptimized build
        # has finished shaping text and compositing a whole output in 700 ms.
        narrow = label in ("narrow", "restored")
        width, height = (440, 840) if narrow else (1500, 860)
        if narrow:
            x, y, color = 0, 62, "16181a" if label == "narrow" else "1a1d20"
        elif modal:
            x, y, color = 0, height - 40, "16191d"
        else:
            x, y, color = (61 if label.startswith("focus") else 253), 400, "353b40"
        start = 3*(y*width+x)

        def current():
            pixels = call("grim", "-t", "ppm", "-").split(b"\n", 3)[3]
            if len(pixels) == width*height*3 and pixels[start:start+3] == bytes.fromhex(color):
                return pixels
        pixels = wait(current)
        if not modal:
            assert pixels.count(bytes.fromhex("16181a")) > 40000
        assert pixels.count(bytes.fromhex("84d6ff")) >= 80
        if os.getenv("FLUX_PROOF_IMAGES"):
            (target/("proof-"+label+".png")).write_bytes(call("grim", "-"))
        return pixels

    def shortcut(key):
        call("wtype", "-s", "150", "-M", "ctrl", "-M", "shift", "-s", "100", "-k", key, "-s", "100", "-m", "shift", "-m", "ctrl", "-s", "800")

    def check_sessions(label, before):
        shortcut("s")
        after = frame(label+"-sessions", modal=True)
        # The center of the session selector covers any blinking terminal cursor.
        start = 3*(385*1500+540)
        assert before[start:start+3*1500*85] != after[start:start+3*1500*85]
        call("wtype", "-s", "500", "-k", "Escape", "-s", "1100")
        frame(label+"-dismissed")

    sway = launch("sway", "-c", config)
    try:
        env["SWAYSOCK"] = str(wait(lambda: next(root.glob("sway-ipc*.sock"), None)))
        env["WAYLAND_DISPLAY"] = wait(lambda: next(
            (p.name for p in root.glob("wayland-*") if p.is_socket()), None))
        assert "DISPLAY" not in env
        viewer = launch(binary, "--fixture", "--reduced-motion")
        try:
            wait(lambda: '"app_id": "starflux"' in json.dumps(json.loads(call("swaymsg", "-rt", "get_tree"))))
            first = frame("projects")
            check_sessions("projects", first)
            call("wtype", "-s", "150", "-d", "30", "draft", "-s", "120")
            shortcut("l")
            second = frame("focus")
            check_sessions("focus", second)
            assert first != second and second[3*(500*1500+140):3*(500*1500+140)+3] == bytes.fromhex("16181a")
            call("swaymsg", "output HEADLESS-1 mode 440x840")
            narrow = frame("narrow")
            assert len(narrow) == 440*840*3
            shortcut("l")
            assert frame("restored") != narrow
            shortcut("q")
            assert viewer.wait(timeout=6) == 0
            print("PASS starflux app_id, native Wayland, no DISPLAY, 1500x860 and 440x840")
        finally:
            if viewer.poll() is None:
                call("swaymsg", '[app_id="^starflux$"] kill')
                try:
                    viewer.wait(timeout=4)
                except sp.TimeoutExpired:
                    stop(viewer)
    finally:
        stop(sway)
