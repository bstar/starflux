"""Exercise a real controller on an isolated Wayland seat with disposable PTYs."""
import argparse
import json
import os
from pathlib import Path
import socket
import struct
import subprocess as sp
import tempfile
import time

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--dock", action="store_true", help="exercise the STAR/WM panel")
dock = parser.parse_args().dock
app_id = "starwm.dock.starflux" if dock else "starflux"
height = 2084 if dock else 960

repo = Path(__file__).resolve().parents[2]
controller = repo / "scripts/run-local.sh"
viewer = repo / "scripts/run-native-preview.sh"


def wait(predicate):
    for _ in range(200):
        if value := predicate():
            return value
        time.sleep(.05)
    raise AssertionError(f"timeout at line {predicate.__code__.co_firstlineno}")


def retire(data):
    owner = data / "starflux/native-sources/owner.json"
    if not owner.exists():
        return
    instance = json.loads(owner.read_text())["owner"]["instance"]
    token = json.loads(owner.with_name("token.json").read_text())
    with socket.socket(socket.AF_UNIX) as peer:
        peer.settimeout(5)
        peer.connect(str(owner.with_name("broker.sock")))
        request = dict(version=1, id=1, token=token, action=dict(op="shutdown", instance=instance))
        peer.sendall((json.dumps(request)+"\n").encode())
        assert json.loads(peer.makefile("rb").readline(65536))["ok"]


with tempfile.TemporaryDirectory(prefix="flux-wl-", dir="/tmp") as tmp:
    root = Path(tmp)
    data = root / "data"
    state = root / "starflux"
    state.mkdir(mode=0o700)
    (state / "config.json").write_text(json.dumps(dict(theme="playtronics")))
    shell = root / "shell"
    shell.write_text("#!/usr/bin/python3\nimport sys\nprint('NATIVE_READY',flush=True)\n"
                     "for line in sys.stdin:print('REPLY='+line.strip(),flush=True)\n")
    shell.chmod(0o700)
    for name, session in [("original", "base"), ("other", "extra")]:
        (state / (name + ".json")).write_text(json.dumps(dict(
            workspace=name, label=name.title(), collection=session, host=None, directory=tmp,
            agent=None, executable=str(controller), project_host=True, native_terminals=True,
            desktop_helper=str(controller))))
    env = dict(HOME=tmp, PATH=os.environ["PATH"], LANG="C.UTF-8", TMPDIR=tmp,
               XDG_RUNTIME_DIR=tmp, XDG_CONFIG_HOME=tmp, XDG_DATA_HOME=str(data),
               XDG_CACHE_HOME=tmp, XDG_STATE_HOME=tmp, WLR_BACKENDS="headless",
               WLR_HEADLESS_OUTPUTS="1", WLR_RENDERER="pixman", SHELL=str(shell),
               DBUS_SESSION_BUS_ADDRESS="unix:path="+tmp+"/none")
    (root / "sway.conf").write_text("xwayland disable\ndefault_border none\n"
                                   f"output HEADLESS-1 mode 1343x{height}\nseat seat0 fallback true\n")

    def call(*args):
        return sp.check_output(args, env=env, cwd=root, timeout=5)

    def snapshot():
        try:
            return json.loads(next(state.glob("v-*.state.json")).read_text())
        except (StopIteration, FileNotFoundError, json.JSONDecodeError):
            return {}

    def shot(name):
        if directory := os.environ.get("FLUX_PROOF_IMAGES"):
            time.sleep(.3)
            (Path(directory) / (name+".png")).write_bytes(call("grim", "-"))

    def sidebar():
        return snapshot().get("project_navigation", {}).get("sidebar_width")

    def click(x, y, drag=False, probe=None, scroll=False):
        with socket.socket(socket.AF_UNIX) as client:
            client.settimeout(3)
            client.connect(str(root/env['WAYLAND_DISPLAY']))

            def send(obj, opcode, payload=b''):
                client.sendall(struct.pack('=II', obj, ((8 + len(payload)) << 16) | opcode) + payload)

            send(1, 1, struct.pack('=I', 2))  # wl_display.get_registry
            send(1, 0, struct.pack('=I', 3))  # wl_display.sync
            with client.makefile('rb') as connection:
                while True:
                    obj, header = struct.unpack('=II', connection.read(8))
                    payload = connection.read((header >> 16) - 8)
                    assert obj != 3, 'virtual pointer protocol unavailable'
                    if obj == 2 and payload[8:].split(b'\0')[0] == b'zwlr_virtual_pointer_manager_v1':
                        send(2, 0, payload[:-4] + struct.pack('=II', 1, 4))  # bind v1
                        break
            send(4, 0, struct.pack('=II', 0, 5))  # create_virtual_pointer

            def move(x, y):
                stamp = int(time.monotonic() * 1000) & 0xffffffff
                size = (700, 440) if scroll else (1343, height)
                send(5, 1, struct.pack('=5I', stamp, x, y, *(probe[:2] if probe else size)))
                send(5, 4)  # frame

            if probe:
                width, pixels_high, sample = probe

                def color():
                    raw = call("grim", "-t", "ppm", "-").split(b"\n", 3)[3]
                    assert len(raw) == width*pixels_high*3
                    offset = 3*(width*sample[1]+sample[0])
                    return raw[offset:offset+3]

                move(width-18, pixels_high-16)
                time.sleep(.4)
                before = color()
                move(x, y)
                wait(lambda: color() != before)
                move(width-18, pixels_high-16)
                wait(lambda: color() == before)
                return
            move(0, 0)
            time.sleep(.15)
            move(x, y)
            time.sleep(.2)
            for pressed in (1, 0):
                stamp = int(time.monotonic() * 1000) & 0xffffffff
                send(5, 2, struct.pack('=3I', stamp, 0x110, pressed))
                send(5, 4)
                time.sleep(.1)
                if scroll and pressed:
                    move(x, 354)
                    wait(lambda: snapshot()["project_navigation"]["scroll"] > 0)
                if drag and pressed:
                    # Grab off-center. Observe a live intermediate width before release.
                    for target in [290, 340]:
                        move(target - 4, y)
                        wait(lambda: sidebar() == target)

    sway = sp.Popen(["sway", "-c", "sway.conf"], cwd=root, env=env, stdin=sp.DEVNULL)
    try:
        env["SWAYSOCK"] = str(wait(lambda: next(root.glob("sway-ipc*.sock"), None)))
        env["WAYLAND_DISPLAY"] = wait(lambda: next(
            (p.name for p in root.glob("wayland-*") if p.is_socket()), None))
        command = [viewer, "--session", "base"]
        if dock:
            command.append("--dock")
        process = sp.Popen(command, cwd=root, env=env, stdin=sp.DEVNULL)
        try:
            wait(lambda: "NATIVE_READY" in str(snapshot().get("direct_terminals")))
            wait(lambda: json.dumps(app_id).encode() in call("swaymsg", "-rt", "get_tree"))
            wait(lambda: snapshot().get("viewport", {}).get("height") == height // 16 * 16)
            shot("workspace")
            assert snapshot()["active_project"] == "original"
            call("wtype", "-s", "300", "-d", "25", "quiet", "-k", "Return", "-s", "200")
            wait(lambda: "REPLY=quiet" in str(snapshot().get("direct_terminals")))
            wait(lambda: sidebar() == 252)
            click(44, 28, probe=(1343, height, (80, 28)))
            original = snapshot()
            click(248, 260, drag=True)
            preference = data / "starflux/projects/sidebar-width"
            wait(lambda: preference.exists() and preference.read_text() == "340")
            assert snapshot()["viewport"] == original["viewport"]
            assert snapshot()["direct_terminals"][0]["attachment_pid"] == original["direct_terminals"][0]["attachment_pid"]
            click(320, 26)
            wait(lambda: sidebar() == 0)
            click(26, 26)
            wait(lambda: sidebar() == 340)
            folded = snapshot()["categories"]["collapsed"]
            click(22, 117)
            wait(lambda: snapshot().get("categories", {}).get("collapsed", folded) != folded)
            shot("folded")
            click(22, 117)
            wait(lambda: snapshot().get("categories", {}).get("collapsed") == folded)
            click(45, 42)
            wait(lambda: snapshot().get("modal_open"))
            shot("sessions")
            call("wtype", "-s", "250", "-k", "Escape", "-s", "200")
            wait(lambda: snapshot().get("modal_open") is False)
            click(45, 42)
            wait(lambda: snapshot().get("modal_open"))
            click(74, 162)
            wait(lambda: snapshot().get("active_project") == "other")
            wait(lambda: "NATIVE_READY" in str(snapshot().get("direct_terminals")))
            click(45, 42)
            wait(lambda: snapshot().get("modal_open"))
            click(74, 119)
            wait(lambda: snapshot().get("active_project") == "original")
            wait(lambda: "REPLY=quiet" in str(snapshot().get("direct_terminals")))
            call("swaymsg", "output HEADLESS-1 mode 700x780")
            wait(lambda: snapshot().get("viewport", {}).get("width") == 700)
            wait(lambda: sidebar() == 300)
            shot("narrow-native")
            call("swaymsg", "output HEADLESS-1 mode 440x780")
            wait(lambda: sidebar() == 0)
            click(18, 14, probe=(440, 780, (8, 9)))
            call("swaymsg", "output HEADLESS-1 mode 880x1560 scale 2")
            wait(lambda: snapshot().get("viewport", {}).get("width") == 875)
            click(40, 30, probe=(880, 1560, (80, 28)))
            call("swaymsg", "output HEADLESS-1 scale 1")
            assert preference.read_text() == "340"
            call("swaymsg", f'[pid={process.pid}] kill')
            assert process.wait(timeout=5) == 0
            call("swaymsg", f"output HEADLESS-1 mode 1343x{height}")
            for index in range(12):
                extra = json.loads((state / "original.json").read_text())
                name = f"zproject{index}"
                extra.update(workspace=name, label=name, directory=str(root / name))
                (root / name).mkdir()
                (state / (name + ".json")).write_text(json.dumps(extra))
            for stale in state.glob("v-*.state.json"):
                stale.unlink(missing_ok=True)
            process = sp.Popen(command, cwd=root, env=env, stdin=sp.DEVNULL)
            wait(lambda: sidebar() == 340)
            wait(lambda: "REPLY=quiet" in str(snapshot().get("direct_terminals")))
            call("swaymsg", "output HEADLESS-1 mode 700x440")
            wait(lambda: sidebar() == 300 and snapshot()["project_navigation"]["scroll"] == 0)
            click(290, 122, scroll=True)
            assert snapshot()["active_project"] == "original"
            call("swaymsg", f'[pid={process.pid}] kill')
            assert process.wait(timeout=5) == 0
            print("PASS", app_id, "production controller, hover, scaling, scrollbar, input, session menu, resize and detach")
        except BaseException:
            shot("failure")
            for log in state.glob("v-*.log"):
                print(log.read_text()[-500:])
            print("sidebar", sidebar(), "viewer exit", process.poll(), "state", {
                k: snapshot().get(k) for k in ("status","viewport","modal_open")})
            raise
        finally:
            if process.poll() is None:
                process.terminate()
                process.wait(timeout=5)
            retire(data)
    finally:
        sway.terminate()
        sway.wait(timeout=5)
