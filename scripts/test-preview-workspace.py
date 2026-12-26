"""Offline compositor and PORT fixtures."""
import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tempfile
import time
from types import SimpleNamespace as NS
import unittest
from unittest.mock import patch

module = runpy.run_path(str(Path(__file__).with_name("preview-workspace.py")))
host = module["host"]
# Captured with desktop --help from the current debug and stale release builds.
CURRENT = Path(__file__).with_name("starport-current-help.txt").read_bytes()
STALE = Path(__file__).with_name("starport-stale-help.txt").read_bytes()
popen = subprocess.Popen
which = shutil.which


class Preview(unittest.TestCase):
    def setUp(self):
        self.args = NS(host="godvii", session="a", pair=["a", "p", "/a", "b", "p", "/b"],
                       main="DP-1", description="Panel", hyprctl="/test/hyprctl", launch=True)
        self.monitor = dict(name="DP-1", description="Panel", id=4, focused=True,
                            activeWorkspace=dict(id=2), specialWorkspace=dict(id=0))
        self.space = dict(id=2, monitor="DP-1", windows=0)
        self.client = dict(address="0x1", pid=42, workspace=dict(id=2), monitor=4,
                           mapped=True, hidden=False, title="STAR/PORT", initialTitle="",
                           initialClass="", **{"class": "starport"})
        self.result = dict(desktop_preflight_passed=True, android_prerequisites_passed=False,
                           checks={"kvm": False}, paths={k: "/test/" + k for k in (*host["HELP"], *host["TOOLS"])})
        self.args.state = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.events = []
        self.args.progress = self.events.append
        self.report = {}
        self.enterContext(patch.dict(os.environ, HYPRLAND_INSTANCE_SIGNATURE="test",
                                     STARFLUX_REMOTE_PATH="/test"))
        self.enterContext(patch("os.uname", return_value=NS(nodename="godvii")))
        self.enterContext(patch.dict(host, validate=lambda a, *, local: self.result if local else None,
                                     store_binary=lambda p, n: p,
                                     probe=lambda argv: CURRENT))
        self.enterContext(patch("shutil.which", side_effect=lambda name, path: "/test/" + name))
        self.enterContext(patch.dict(module["preview"].__globals__, identity=lambda pid: ["boot", "123", "port"],
                                     port_executable=lambda path, exe: exe == "port"))
        self.spawn = self.enterContext(patch("subprocess.Popen"))
        self.spawn.return_value.pid = 42
        self.spawn.return_value.poll.return_value = None
        self.query = self.enterContext(patch("subprocess.run"))

    def check(self, before=None, after=None):
        rows = [[self.monitor], [self.space], before or [], [self.monitor],
                [dict(self.space, windows=1)], after or [self.client]]
        self.query.side_effect = [NS(stdout=json.dumps(r)) for r in rows]
        module["preview"](self.args, self.report)

    def native_fixture(self):
        self.enterContext(patch.dict(os.environ, WAYLAND_DISPLAY="wayland-0",
                                     XDG_RUNTIME_DIR="/run/user/1000", HYPRLAND_INSTANCE_SIGNATURE=""))
        namespace = module["preview"].__globals__
        self.enterContext(patch.dict(namespace, port_process=lambda pid: (
            (namespace["identity"](pid), [b"desktop"]) if pid == 42 else
            (["boot", str(pid), module["LOCAL_PORT"]], []))))
        self.args.hyprctl = None
        self.args.main = "DP-4"
        self.args.description = self.args.parent = "STAR/WM wayland-0 55 77 88"
        self.other = dict(slot="A", app="editor", title="doc", pid=33, output="DP-1",
                          workspace=2, pinned=False, docked=None)
        self.port = dict(self.other, slot="B", app="starport", title="STAR/PORT · a", visible=True, pid=42, output="DP-4")
        self.calls = []
        self.status = dict(workspaces=5, outputs=[dict(name="DP-1", workspace=2),
                           dict(name="DP-4", workspace=1)], windows=[self.other])

        def request(args, env, *words):
            self.calls.append(words)
            if words == ("ws", "2", "DP-4"):
                self.status["outputs"][1]["workspace"] = 2
                if self.port in self.status["windows"] and not getattr(self, "stay_hidden", False):
                    self.port["visible"] = True
                return ""
            self.assertEqual(words, ("status", "--json"))
            return json.dumps(self.status)
        self.enterContext(patch.dict(module["preview"].__globals__, request=request))

    def test_native_window_schema(self):
        self.native_fixture()
        inventory = module["inventory"]
        self.assertFalse(inventory(self.args, os.environ)[1]["0x41"]["pinned"])
        for change in (dict(slot=0), dict(slot="AA"), dict(slot="a"), dict(docked=False)):
            self.status["windows"] = [dict(self.other, **change)]
            with self.assertRaises(module["Refused"]):
                inventory(self.args, os.environ)

    def test_fresh_b_proof_and_isolation(self):
        self.native_fixture()
        self.args.session = self.args.pair[3] = "flux-b"
        self.port["title"] = "STAR/PORT · flux-b"
        state = self.args.state
        (state / "sessions.json").write_bytes(b"mapping")
        (state / ".preview-started").write_bytes(b"flux-a\n")
        target = state / ".preview-b"
        self.args.reserve_b = lambda: target.mkdir() or target
        self.spawn.side_effect = lambda *a, **kw: (self.status["windows"].append(self.port)
                                                   or self.spawn.return_value)
        raw = b"/test/starport\0desktop\0--session\0flux-b\0--starflux\0"
        read = Path.read_bytes
        with patch("os.getsid", return_value=42), patch.object(Path, "read_bytes", lambda path:
                raw if str(path) == "/proc/42/cmdline" else read(path)):
            module["preview"](self.args, self.report)
        self.assertEqual(self.spawn.call_args.kwargs["env"]["HOME"], str(target / ".preview-home"))
        self.assertEqual(self.spawn.call_args.args[0][1:], ["desktop", "--session", "flux-b", "--starflux"])
        self.assertEqual((state / ".preview-started").read_bytes(), b"flux-a\n")
        self.assertFalse((state / ".preview-viewer").exists())
        self.assertEqual((target / ".preview-started").read_bytes(), b"flux-b\n")
        for name in (".preview-spawn", ".preview-viewer"):
            self.assertEqual(json.loads((target / name).read_text())["identity"], ["boot", "123", "port"])

    def test_native_launch_and_recovery(self):
        self.native_fixture()
        self.args.state = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.spawn.side_effect = lambda *a, **kw: (self.status["windows"].append(self.port)
                                                   or self.spawn.return_value)
        module["preview"](self.args, self.report)
        record = json.loads((self.args.state / ".preview-viewer").read_text())
        self.assertEqual(record["identity"], ["boot", "123", "port"])
        self.assertEqual(record["parent"], self.args.parent)
        self.assertEqual(self.calls[1], ("ws", "2", "DP-4"))
        self.status["outputs"][1]["workspace"] = 3
        self.port["visible"] = False
        focus = module["focus_existing"]
        self.assertEqual(focus(self.args, os.environ, record)["pid"], 42)
        for change in (dict(parent="nested"), dict(pid=43), dict(identity=[])):
            with self.assertRaises(module["Refused"]):
                focus(self.args, os.environ, dict(record, **change))
        for change in (dict(app="starport.desktop"), dict(title="STAR/PORT · b"),
                       dict(pid=77), dict(visible=False), dict(visible=1)):
            self.status["windows"] = [self.other, dict(self.port, **change)]
            with self.assertRaises(module["Refused"]):
                focus(self.args, os.environ, record)
        self.assertEqual(self.calls.count(("ws", "2", "DP-4")), 2)
        self.status["outputs"][1]["workspace"] = 3
        self.status["windows"] = [self.other, self.port]
        self.port["visible"] = False
        self.stay_hidden = True
        with self.assertRaises(module["Refused"]):
            focus(self.args, os.environ, record)
        self.assertEqual(self.calls.count(("ws", "2", "DP-4")), 3)
        self.query.assert_not_called()
        self.spawn.assert_called_once()

    def panels(self):
        self.status["docks"] = [dict(app=f"panel-{i}", running=True) for i in range(7)]
        self.status["windows"] = [
            dict(self.other, slot=slot, output="DP-4", workspace=1, pinned=True,
                 app=f"playtronics-{i}", docked=f"panel-{i}", pid=100+i,
                 visible=i == 0, minimized=i != 0, all_workspaces=i >= 3)
            for i, slot in enumerate("ACDEFGH")]

    def test_native_only_inventoried_panels_exempt(self):
        self.native_fixture()
        for change in (dict(docked=None), dict(docked=None, pinned=False, workspace=2),
                       dict(pinned=False, workspace=2), dict(docked="unknown"),
                       dict(docked="panel-1"), dict(app="starport.desktop"),
                       dict(title="STAR/PORT · a")):
            self.panels()
            self.status["windows"][0].update(change)
            with self.subTest(change=change), self.assertRaises(module["Refused"]):
                module["available"](self.args, os.environ)
        for docks in ([], [dict(app="panel-0", running=False)],
                      [dict(app="panel-0", running=1)], [dict(app="panel-0", running=True)] * 2):
            self.panels()
            self.status["docks"][:1] = docks
            with self.subTest(docks=docks), self.assertRaises(module["Refused"]):
                module["available"](self.args, os.environ)
        self.assertEqual(set(self.calls), {("status", "--json")})
        self.spawn.assert_not_called()

    def test_native_panel_loses_inventory_on_switch(self):
        self.native_fixture()
        self.panels()
        self.args.state = Path(self.enterContext(tempfile.TemporaryDirectory()))
        namespace = module["preview"].__globals__
        dispatch = namespace["dispatch"]

        def switch(*args):
            dispatch(*args)
            self.status["docks"][0]["running"] = False

        with patch.dict(namespace, dispatch=switch), self.assertRaisesRegex(module["Refused"], "panel"):
            module["preview"](self.args, self.report)
        self.spawn.assert_not_called()
        self.assertFalse((self.args.state / ".preview-started").exists())

    def test_native_seven_panels_survive_launch_focus_and_attach(self):
        self.native_fixture()
        self.panels()
        self.args.state = Path(self.enterContext(tempfile.TemporaryDirectory()))
        windows = self.status["windows"]
        self.status["docks"][-1]["app"] = "starport"
        windows[-1].update(slot="I", app="starport", docked="starport", title="STAR/PORT")
        windows.append(dict(self.other, slot="K", output="DP-4", workspace=1,
                            app="starport", title="STAR/PORT", visible=True, pid=111))
        baseline = [dict(w) for w in windows]
        self.spawn.side_effect = lambda *a, **kw: windows.append(self.port) or self.spawn.return_value
        module["preview"](self.args, self.report)
        receipt = self.args.state / ".preview-viewer"
        record = json.loads(receipt.read_text())
        module["focus_existing"](self.args, os.environ, record)
        windows.append(dict(self.other, slot="J", output="DP-4"))
        with self.assertRaisesRegex(module["Refused"], "occupied"):
            module["focus_existing"](self.args, os.environ, record)
        windows.pop()
        windows.remove(self.port)
        self.args.attach = True
        module["preview"](self.args, self.report)
        self.assertEqual(self.spawn.call_args.args[0][-1], "--attach-only")
        self.assertEqual(json.loads(receipt.read_text())["address"], "0x42")
        self.assertEqual(windows[:-1], baseline)
        self.assertEqual(set(self.calls), {("status", "--json"), ("ws", "2", "DP-4")})

    def test_native_terminal_process_and_reuse(self):
        self.native_fixture()
        self.other.update(app="starport", title="STAR/PORT", output="DP-4", workspace=1)
        namespace = module["preview"].__globals__
        for exe in [module["LOCAL_PORT"], module["LOCAL_PORT"] + " (deleted)",
                    *module["WRAPPED_PORTS"]]:
            self.args._terminals = {}
            with patch.dict(namespace, port_process=lambda pid: (["boot", "1", exe], [b"--", b"desktop"])):
                module["available"](self.args, os.environ)
            with patch.dict(namespace, port_process=lambda pid: (["boot", "2", exe], [])), \
                    self.assertRaisesRegex(module["Refused"], "process-changed"):
                module["available"](self.args, os.environ)
        with patch.dict(namespace, port_process=lambda pid: (["boot", "1", "/tmp/starport"], [])), \
                self.assertRaisesRegex(module["Refused"], "untrusted-executable"):
            module["available"](self.args, os.environ)
        with patch.dict(namespace, port_process=lambda pid: (["boot", "1", exe], [])), \
                self.assertRaisesRegex(module["Refused"], "desktop viewer"):
            module["desktop_process"](33)

    def test_native_terminal_loses_owner_or_changes_during_read(self):
        namespace = module["port_process"].__globals__
        with patch.object(Path, "read_bytes", return_value=b"starport\0"):
            for second in (PermissionError(), FileNotFoundError(), ["boot", "2", module["LOCAL_PORT"]]):
                with patch.dict(namespace, identity=unittest.mock.Mock(
                        side_effect=[["boot", "1", module["LOCAL_PORT"]], second])):
                    client = {"class": "starport", "title": "STAR/PORT", "docked": None, "pid": 33}
                    self.assertEqual(module["terminal_conflict"](self.args, client),
                                     "owner-or-process-unavailable")

    def test_native_conflicts(self):
        self.native_fixture()
        self.status["windows"] = [dict(self.port, title="private document")]
        with self.assertRaisesRegex(module["Refused"], "slot B on DP-4 workspace 2") as error:
            module["available"](self.args, os.environ)
        self.assertNotIn("private document", str(error.exception))
        self.status["windows"] = [dict(self.other, slot=chr(n)) for n in range(65, 91)]
        with self.assertRaisesRegex(module["Refused"], "slots A-Z"):
            module["available"](self.args, os.environ)
        self.spawn.assert_not_called()
        self.args.state = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.status["windows"] = [self.other]
        def replace(*a, **kw):
            self.status["windows"] = [dict(self.other, pid=99), self.port]
            return self.spawn.return_value
        self.spawn.side_effect = replace
        with self.assertRaisesRegex(module["Refused"], "slot A changed"):
            module["preview"](self.args, self.report)
        self.assertFalse((self.args.state / ".preview-viewer").exists())
        self.assertTrue((self.args.state / ".preview-started").exists())

    def test_native_occupied_ambiguous_and_dry_run(self):
        self.native_fixture()
        self.args.launch = False
        module["preview"](self.args, self.report)
        self.assertEqual(self.report["status"], "dry-run")
        for window in (self.port, dict(self.port, workspace=4, pinned=True),
                       dict(self.other),
                       dict(self.port, output="unknown"), dict(self.port, pid=True)):
            self.status["windows"] = [self.other, window]
            with self.assertRaises(module["Refused"]):
                module["available"](self.args, os.environ)
        self.status["windows"] = []
        self.status["outputs"].append(self.status["outputs"][0])
        with self.assertRaises(module["Refused"]):
            module["available"](self.args, os.environ)
        self.assertEqual(set(self.calls), {("status", "--json")})
        self.spawn.assert_not_called()

    def test_native_attach_and_wrong_executable(self):
        self.native_fixture()
        self.args.attach = True
        state = self.args.state = Path(self.enterContext(tempfile.TemporaryDirectory()))
        marker, receipt = state / ".preview-started", state / ".preview-viewer"
        marker.write_text("a\n")
        module["viewer_home"](state, False)
        receipt.write_text("old")
        self.spawn.side_effect = lambda *a, **kw: (self.status["windows"].append(self.port)
                                                   or self.spawn.return_value)
        with (patch.dict(module["preview"].__globals__, identity=lambda pid: ["boot", "123", "other"]),
              self.assertRaisesRegex(module["Refused"], "executable")):
            module["preview"](self.args, self.report)
        self.assertEqual(self.spawn.call_args.args[0][-1], "--attach-only")
        self.assertEqual(marker.read_text(), "a\n")
        self.assertFalse(receipt.exists())
        self.assertEqual(self.events, ["attach-spawn", "attach-placement"])

    def test_interrupted_placement(self):
        # A newly mapped surface can be hidden and untitled on its first frame.
        self.native_fixture()
        self.spawn.side_effect = lambda *a, **kw: (
            self.status["windows"].append(dict(self.port, title="STAR/PORT", visible=False))
            or self.spawn.return_value)
        def settle(_):
            self.status["windows"][-1] = self.port
        with patch("time.sleep", side_effect=settle) as sleep:
            module["preview"](self.args, self.report)
        sleep.assert_called_once()
        self.assertEqual(self.events, ["spawn", "placement", "verified"])
        self.spawn.assert_called_once()

    def test_native_bad_placement(self):
        self.native_fixture()
        self.status["docks"] = [dict(app="panel", running=True)]
        for change in (dict(app="starport.desktop"), dict(title="STAR/PORT · b"),
                       dict(visible=False), dict(visible=1), dict(output="DP-1"), dict(pid=77), dict(workspace=1), dict(pinned=True), dict(docked="panel")):
            self.args.state = Path(self.enterContext(tempfile.TemporaryDirectory()))
            self.status["windows"] = [self.other]
            self.spawn.side_effect = lambda *a, **kw: (
                self.status["windows"].append(dict(self.port, **change)) or self.spawn.return_value)
            with patch("time.monotonic", side_effect=[0, 0, 16]), self.assertRaisesRegex(module["Refused"], "placement"):
                module["preview"](self.args, self.report)
            self.assertNotIn("verified", self.events)

    def test_native_parent_and_wire(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        env = dict(XDG_RUNTIME_DIR=str(root), WAYLAND_DISPLAY="wayland-0")
        for display in ("../wayland-1", "/tmp/wayland-2", "wayland-3\n"):
            with self.assertRaises(module["Refused"]):
                module["parent_socket"](dict(env, WAYLAND_DISPLAY=display))
        with (patch("socket.socket") as sock, patch.object(Path, "read_bytes") as cmdline,
              patch.dict(module["request"].__globals__, connect_parent=lambda peer, path: (55, 9)),
              patch.object(Path, "resolve", autospec=True,
                           side_effect=lambda p, **kw: Path("/bin/starwm") if p.name == "exe" else p)):
            peer = sock.return_value.__enter__.return_value
            cmdline.return_value = b"starwm\0wayland\0--port\0"
            with self.assertRaises(module["Refused"]):
                module["request"](self.args, env, "status", "--json")
            peer.sendall.assert_not_called()
            cmdline.return_value = b"starwm\0drm\0"
            peer.recv.side_effect = [b"+ ", b"{}\n", b""]
            self.assertEqual(module["request"](self.args, env, "status", "--json"), "{}")
            peer.sendall.assert_called_once_with(b"status\x1f--json\n")
            self.assertEqual(module["parent_socket"](env)[1], root / "starwm-wayland-0.sock")
            peer.recv.side_effect = [b"- denied\n", b""]
            with self.assertRaises(module["Refused"]):
                module["request"](self.args, env, "status", "--json")
            with self.assertRaises(module["Refused"]):
                module["request"](self.args, dict(env, WAYLAND_DISPLAY="wayland-1"), "status", "--json")

    def test_hyprland_refusals_are_distinct(self):
        ordinary = dict(self.client, title="PRIVATE", **{"class": "monitor"})
        for clients, count, reason in [([ordinary], 1, "occupied"),
                                       ([dict(ordinary, workspace=dict(id=1), pinned=True)], 0, "pinned"),
                                       ([], 1, "count"), ([dict(self.client, workspace=dict(id=1))], 0, "viewer")]:
            self.query.side_effect = [NS(stdout=json.dumps(r)) for r in
                                      ([self.monitor], [dict(self.space, windows=count)], clients)]
            with self.assertRaises(module["Refused"]) as error:
                module["available"](self.args, os.environ)
            self.assertTrue(error.exception.detail.startswith("hypr:" + reason + ":"))
            self.assertNotIn("PRIVATE", str(error.exception))
        self.spawn.assert_not_called()

    def test_selection(self):
        select = module["select_display"]
        other = dict(self.monitor, name="DP-2", focused=False, description="Main")
        self.assertEqual(select([other], None), ("DP-2", "Main"))
        for selector in (None, "missing"):
            with self.assertRaisesRegex(module["Refused"], "DP-1.*DP-2"):
                select([self.monitor, other], selector)
        self.assertEqual(select([self.monitor, other], "DP-2"), ("DP-2", "Main"))

    def test_parser_and_retry(self):
        state = Path(self.enterContext(tempfile.TemporaryDirectory()))
        argv = ["preview", "--state", str(state)]
        for key in ("host", "main", "description", "session", "hyprctl"):
            argv.extend(["--" + key, getattr(self.args, key)])
        for key in host["HELP"]:
            argv.extend(["--" + key, "/test/" + key])
        argv.extend(["--", *self.args.pair])
        with patch.object(sys, "argv", argv), patch("builtins.print"):
            self.query.side_effect = [NS(stdout=json.dumps(r)) for r in
                                      ([self.monitor], [self.space], [])]
            self.assertEqual(module["main"](), 0)
            self.assertFalse(list(state.iterdir()))
            argv.insert(argv.index("--"), "--launch")
            self.query.side_effect = [NS(stdout=json.dumps(r)) for r in
                                      ([self.monitor], [self.space], [], [self.monitor],
                                       [dict(self.space, windows=1)], [self.client])]
            reader, writer = os.pipe()
            with os.fdopen(reader, "rb") as events, patch.dict(os.environ, STARFLUX_PREVIEW_PROGRESS=str(writer)):
                self.assertEqual(module["main"](), 0)
                self.assertEqual(events.read(3), b"SPV")
            self.assertEqual(module["main"](), 1)
            self.spawn.assert_called_once()

    def test_share_first_creation(self):
        state = Path(self.enterContext(tempfile.TemporaryDirectory()))
        (state / "sessions.json").touch()
        relay = "/home/bstar/.flux-ssh/starscreen"
        self.enterContext(patch.dict(module["preview"].__globals__, shared_launcher=lambda paths: relay))
        self.args.state, self.args.share = state, True
        self.args.session = self.args.pair[0] = "flux-a"
        refused = module["Refused"]
        with patch("sys.stdin.isatty", return_value=False), self.assertRaises(refused):
            self.check()
        with (patch("sys.stdin.isatty", return_value=True),
              patch("sys.stderr.isatty", return_value=True),
              patch("sys.stderr.write") as warning,
              patch("sys.stdin.readline", side_effect=["", "yes\n", KeyboardInterrupt(), "SHARE flux-a\n"]) as answer):
            for key, value in (("attach", True), ("launch", False), ("workspace", 3)):
                with patch.object(self.args, key, value, create=True), self.assertRaises(refused):
                    self.check()
            for flag in (b"--share", b"--ssh", b"--remote-executable"):
                with patch.dict(host, probe=lambda argv: CURRENT.replace(flag + b" ", flag + b"-old ")), self.assertRaises(refused):
                    self.check()
            other = state / "flux-a"
            other.mkdir()
            with self.assertRaises(refused):
                self.check()
            other.rmdir()
            answer.assert_not_called()
            for _ in range(3):
                with self.assertRaisesRegex(refused, "cancelled"):
                    self.check()
            self.assertIn("ENTIRE flux-a desktop", str(warning.call_args_list))
            self.assertIn("SAME ACCOUNT", str(warning.call_args_list))
            self.spawn.assert_not_called()
            self.check()
            self.assertEqual(self.spawn.call_args.args[0],
                             ["/test/starport", "desktop", "--session", "flux-a", "--starflux", "--share",
                              "--ssh", "godvii", "--remote-executable", relay])
            if binary := os.environ.get("PREVIEW_TEST_PORT"):
                self.check_port_cli(binary, self.spawn.call_args.args[0][1:])
            self.assertEqual((state / ".preview-started").read_text(), "shared flux-a\n")
            with self.assertRaises(refused):
                self.check()
            self.spawn.assert_called_once()

    def check_port_cli(self, binary, generated):
        # A bad pin stops PORT immediately after parsing, before GUI or SSH.
        with tempfile.TemporaryDirectory() as tmp:
            for args, valid in ((generated, True), (generated[:5], False),
                                (["desktop", "--session", "flux-a", "--attach-only"], True),
                                (generated + ["--attach-only"], False),
                                (generated[:3] + ["--view-only"] + generated[5:], True)):
                with popen([binary, *args], cwd=tmp, env=dict(HOME=tmp, PATH=tmp,
                           STARSCREEN_BIN="/dev/null/missing"), stderr=subprocess.PIPE) as proc:
                    error = proc.communicate(timeout=5)[1]
                    self.assertEqual(proc.returncode, 1 if valid else 2, error)
                    self.assertIn(b"STARSCREEN_BIN" if valid else b"Usage:", error)

    def test_explicit_workspace(self):
        self.args.workspace = 7
        self.space["id"] = self.monitor["activeWorkspace"]["id"] = self.client["workspace"]["id"] = 7
        self.check()
        self.assertEqual(self.report["workspace"], 7)
        for invalid in (0, -1, 100, True):
            self.args.workspace = invalid
            with self.assertRaises(module["Refused"]):
                module["workspace"](self.args)

    def test_existing_viewer_rechecked(self):
        record = dict(address="0x1", pid=42, identity=["boot", "123", "port"],
                      monitor="DP-1", workspace=2)
        snapshot = (self.monitor, True, 1, {"0x1": self.client})
        focus = module["focus_existing"]
        with patch.dict(focus.__globals__, snapshot=lambda *_: snapshot):
            self.query.return_value.stdout = b"ok"
            self.assertEqual(focus(self.args, {}, record)["status"], "viewer-placed")
            self.assertEqual(self.query.call_args.args[0][-2:], ["focuswindow", "address:0x1"])
            for change in (dict(pid=43), dict(identity=[]), dict(workspace=3), dict(monitor="DP-2")):
                with self.assertRaises(module["Refused"]):
                    focus(self.args, {}, dict(record, **change))
            snapshot[3]["0x2"] = dict(self.client, pid=66, pinned=True, title="editor",
                                      workspace=dict(id=4), **{"class": "editor"})
            with self.assertRaises(module["Refused"]):
                focus(self.args, {}, record)
            self.query.assert_called_once()
            self.spawn.assert_not_called()

    def test_port_help(self):
        for output in (STALE, CURRENT.replace(b"--session <", b"--session-old <"),
                       CURRENT.replace(b"--starflux ", b"--starflux-old "),
                       CURRENT.replace(b"[OPTIONS]", b"--ssh <HOST> [OPTIONS]"),
                       CURRENT.replace(b"starport desktop", b"starport relay")):
            for self.args.attach in (False, True):
                with patch.dict(host, probe=lambda argv: output), self.assertRaises(module["Refused"]):
                    self.check()
        self.spawn.assert_not_called()
        self.query.assert_not_called()

    def test_proc_identity(self):
        boot, start, exe = module["identity"](os.getpid())
        self.assertEqual(boot, Path("/proc/sys/kernel/random/boot_id").read_text().strip())
        self.assertTrue(start.isdecimal())
        self.assertEqual(exe, str(Path(sys.executable).resolve()))
        self.assertTrue(module["port_executable"](sys.executable, exe))
        self.assertFalse(module["port_executable"](sys.executable, exe + " (deleted)"))

    def test_named_launch_receipt(self):
        state = self.args.state = Path(self.enterContext(tempfile.TemporaryDirectory()))
        target = state / "package/bin/starport"
        target.parent.mkdir(parents=True)
        target.touch(mode=0o700)
        wrapped = target.with_name(".starport-wrapped")
        wrapped.touch(mode=0o700)
        named = state / "named/bin/starport"
        named.parent.mkdir(parents=True)
        named.symlink_to(target)
        self.result["paths"]["starport"] = str(named)
        with patch.dict(module["preview"].__globals__, port_executable=module["port_executable"],
                        identity=lambda pid: ["boot", "123", str(wrapped)],
                        launch_environment=lambda paths: {}):
            self.check()
        self.assertEqual(self.events, ["spawn", "placement", "verified"])
        receipt = json.loads((state / ".preview-viewer").read_text())
        self.assertEqual(receipt["identity"][2], str(wrapped))
        self.assertEqual(self.spawn.call_args.args[0], [str(named), "desktop", "--session", "a", "--starflux"])

    def test_wrong_child_executable(self):
        with patch.dict(module["preview"].__globals__, identity=lambda pid: ["boot", "123", "other"]):
            with self.assertRaisesRegex(module["Refused"], "executable"):
                self.check()
        self.assertNotEqual(self.report["status"], "viewer-placed")
        self.assertEqual(self.events, ["spawn", "placement"])

    def test_attach_only(self):
        self.args.attach = True
        state = self.args.state = Path(self.enterContext(tempfile.TemporaryDirectory()))
        marker, receipt = state / ".preview-started", state / ".preview-viewer"
        marker.write_text("a\n")
        module["viewer_home"](state, False)
        receipt.write_text("old")
        with patch.dict(host, probe=lambda argv: CURRENT.replace(b"--attach-only ", b"--attach-only-old ")):
            with self.assertRaisesRegex(module["Refused"], "attach-only"):
                self.check()
        with patch.dict(host, probe=lambda argv: CURRENT):
            with self.assertRaisesRegex(module["Refused"], "occupied"):
                self.check(before=[dict(self.client, title="editor", **{"class": "editor"})])
            self.spawn.assert_not_called()
            self.assertEqual(receipt.read_text(), "old")
            self.check()
        self.assertEqual(self.events, ["attach-spawn", "attach-placement", "verified"])
        self.spawn.assert_called_once()
        self.assertEqual(self.spawn.call_args.args[0],
                         ["/test/starport", "desktop", "--session", "a", "--attach-only"])
        self.assertEqual(marker.read_text(), "a\n")
        self.assertEqual(json.loads(receipt.read_text())["pid"], 42)

    def test_screen_home_survives_detach(self):
        with patch.dict(os.environ, HOME="/host", SSH_AUTH_SOCK="secret"):
            self.check()
            home = Path(self.spawn.call_args.kwargs["env"]["HOME"])
            self.assertEqual(home, self.args.state / ".preview-home")
            self.assertEqual(home.stat().st_uid, os.getuid())
            self.assertEqual(home.stat().st_mode & 0o7777, 0o700)
            self.assertEqual(list(home.iterdir()), [])
            project = home / "Videos/STAR-PORT/flux-a.starscreen"
            project.mkdir(parents=True)
            self.args.attach = True
            self.check()
            self.assertEqual(self.spawn.call_args.kwargs["env"]["HOME"], str(home))
            self.assertTrue(project.is_dir())
            self.assertNotIn("SSH_AUTH_SOCK", self.spawn.call_args.kwargs["env"])

    def test_unsafe_screen_home_preserves_receipt(self):
        self.args.attach = True
        receipt = self.args.state / ".preview-viewer"
        receipt.write_text("old")
        home = self.args.state / ".preview-home"
        for kind in ("missing", "symlink", "file"):
            if kind == "symlink":
                home.symlink_to(self.args.state)
            elif kind == "file":
                home.unlink()
                home.touch()
            with self.assertRaises((OSError, module["Refused"])):
                self.check()
            self.assertEqual(receipt.read_text(), "old")
        self.spawn.assert_not_called()

    def test_failed_spawn_cleans_only_new_home(self):
        self.spawn.side_effect = OSError("spawn failed")
        with self.assertRaisesRegex(OSError, "spawn failed"):
            self.check()
        self.assertFalse((self.args.state / ".preview-home").exists())
        self.assertTrue((self.args.state / ".preview-started").exists())

    def test_partial(self):
        self.check()
        self.assertEqual(self.report["status"], "viewer-placed")
        self.assertFalse(self.report["android_prerequisites_passed"])
        self.assertEqual(self.spawn.call_args.args[0],
                         ["/test/starport", "desktop", "--session", "a", "--starflux"])
        self.assertEqual([c.args[0][1:] for c in self.query.call_args_list],
                         [["-j", k] for k in ("monitors", "workspaces", "clients")] * 2)

    def test_local_chain(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        log = root / "calls"
        stale = root / "stale"
        stale.mkdir()
        paths = self.result["paths"]
        for name in paths:
            binary = root / name / name
            binary.parent.mkdir()
            binary.write_text(f"#!{sys.executable}\nlog = {str(log)!r}\n" + """
import json, os, sys, time
env = os.environ
args = sys.argv[1:]
with open(log, "a") as out:
    print(json.dumps([sys.argv, dict(env)]), file=out)
name = os.path.basename(sys.argv[0])
if name == "starport" and args[0] == "desktop":
    cmd = [env["STARSCREEN_BIN"], "--port", args[2], "--starflux"]
elif name == "starscreen":
    env["PATH"] = env["STARSCREEN_PORT_PATH"]
    cmd = [env["STARWM_BIN"], "wayland", "--port", "--", env["STARPORT_BIN"],
           "--start-starflux-session", args[1]]
elif name == "starwm":
    cmd = [env["STARPORT_BIN"], *args[4:]]
elif name == "starport":
    cmd = [env["STARFLUX_DESKTOP_START_BIN"], "--session", args[1]]
elif name == "starflux-desktop-start":
    open(log + ".ready", "w").close()
    time.sleep(10)
    sys.exit()
else:
    sys.exit(1)
os.execv(cmd[0], cmd)
""")
            binary.chmod(0o700)
            paths[name] = str(binary)
            bogus = stale / name
            bogus.write_text(f"#!{sys.executable}\nraise SystemExit(99)\n")
            bogus.chmod(0o700)
        remote = [str(Path(paths[n]).parent) for n in host["TOOLS"]]
        os.environ.update({key: str(stale / name) for key, name in module["PINS"].items()})
        os.environ.update(PATH=str(stale), STARSCREEN_PORT_PATH=str(stale),
                          STARFLUX_REMOTE_PATH=":".join(remote), SSH_AUTH_SOCK="secret",
                          CODEX_HOME="secret", XDG_CONFIG_HOME="secret", API_TOKEN="secret")
        self.enterContext(patch("shutil.which", which))

        def start(*args, **kwargs):
            child = popen(*args, **kwargs)
            self.addCleanup(child.wait, timeout=3)
            self.addCleanup(child.terminate)
            self.client["pid"] = child.pid
            return child

        self.spawn.side_effect = start
        # Supply compositor responses only after the real child PID is known.
        def snapshot(args, env):
            return self.monitor, True, 1, {"0x1": self.client}

        self.enterContext(patch.dict(module["preview"].__globals__,
                                     available=lambda a, e: (self.monitor, True, {}),
                                     snapshot=snapshot))
        for key, name in module["PINS"].items():
            with patch.dict(paths, {name: str(root / "missing" / name)}), self.assertRaises(
                    module["Refused"], msg=key):
                module["preview"](self.args, self.report)
        self.spawn.assert_not_called()
        module["preview"](self.args, self.report)
        for _ in range(300):
            if log.with_suffix(".ready").exists():
                break
            time.sleep(0.01)
        self.assertTrue(log.with_suffix(".ready").exists())
        rows = [json.loads(line) for line in log.read_text().splitlines()]
        self.assertEqual([argv for argv, _ in rows], [
            [paths["starport"], "desktop", "--session", "a", "--starflux"],
            [paths["starscreen"], "--port", "a", "--starflux"],
            [paths["starwm"], "wayland", "--port", "--", paths["starport"],
             "--start-starflux-session", "a"],
            [paths["starport"], "--start-starflux-session", "a"],
            [paths["starflux-desktop-start"], "--session", "a"],
        ])
        expected = ":".join([*(str(root / n) for n in host["HELP"]), *remote])
        for _, env in rows:
            self.assertEqual(env["HOME"], str(self.args.state / ".preview-home"))
            self.assertEqual(env["PATH"], expected)
            self.assertEqual(env["STARSCREEN_PORT_PATH"], expected)
            self.assertEqual(env["SHELL"], paths["bash"])
            for key, name in module["PINS"].items():
                self.assertEqual(env[key], paths[name])
            self.assertNotIn("secret", env.values())
            self.assertNotIn(str(stale), json.dumps(env))

    def test_select_from_other_output(self):
        inactive = dict(self.monitor, activeWorkspace=dict(id=1))
        rows = [[dict(inactive, focused=False)], [], [], "ok",
                [inactive], [], [], "ok", [self.monitor], [self.space], [],
                [self.monitor], [dict(self.space, windows=1)], [self.client]]
        self.query.side_effect = [NS(stdout=b"ok" if r == "ok" else json.dumps(r)) for r in rows]
        module["preview"](self.args, self.report)
        self.assertEqual(self.report["status"], "viewer-placed")
        self.assertEqual([c.args[0][2:] for c in self.query.call_args_list
                          if c.args[0][1] == "dispatch"], [["focusmonitor", "4"], ["workspace", "2"]])

    def test_occupied_after_switch(self):
        rows = [[dict(self.monitor, activeWorkspace=dict(id=3))], [], [],
                [self.monitor], [dict(self.space, windows=1)], [self.client]]
        responses = [NS(stdout=json.dumps(r)) for r in rows]
        responses.insert(3, NS(stdout=b"ok"))
        self.query.side_effect = responses
        with self.assertRaises(module["Refused"]):
            module["preview"](self.args, self.report)
        self.spawn.assert_not_called()

    def test_dry(self):
        self.monitor.update(focused=False, activeWorkspace=dict(id=1))
        self.args.launch = False
        self.check()
        self.assertEqual(self.report["status"], "dry-run")
        self.spawn.assert_not_called()

    def test_refuse(self):
        for obj, changes in [(self.monitor, dict(description="other")),
                             (self.monitor, dict(specialWorkspace=dict(id=1))),
                             (self.space, dict(monitor="other")),
                             (self.space, dict(windows=1)),
                             (self.result, dict(desktop_preflight_passed=False)),
                             (vars(self.args), dict(session="unknown")),
                             (host, dict(probe=lambda argv: b"desktop --ssh HOST"))]:
            with patch.dict(obj, changes), self.assertRaises(module["Refused"]):
                self.check()
        for number in (2, 3):
            with self.assertRaises(module["Refused"]):
                self.check(before=[dict(self.client, workspace=dict(id=number))])
        self.spawn.assert_not_called()

    def test_timeout_keeps_reservation_without_dispatching_again(self):
        with tempfile.TemporaryDirectory() as state, patch("time.monotonic", side_effect=[0, 15]):
            self.args.state = Path(state)
            with self.assertRaisesRegex(module["Refused"], "viewer timeout"):
                self.check()
            self.assertEqual((self.args.state / ".preview-started").read_text(), "a\n")
            self.assertFalse((self.args.state / ".preview-viewer").exists())
            with self.assertRaises(FileExistsError):
                self.check()
            self.spawn.assert_called_once()

    def test_unverified(self):
        for changes in (dict(title="Other", **{"class": "other"}), dict(pid=43), dict(monitor=3), dict(workspace=dict(id=1)), dict(hidden=True)):
            with self.assertRaises(module["Refused"]):
                self.check(after=[dict(self.client, **changes)])
            self.args.state = Path(self.enterContext(tempfile.TemporaryDirectory()))
            self.assertEqual(self.report["status"], "started-unverified")
        with self.assertRaises(module["Refused"]):
            self.check(after=[self.client, dict(self.client, address="0x2")])

    def test_untrusted(self):
        with self.assertRaises(ValueError):
            runpy.run_path(
                str(Path(__file__).with_name("validate-host.py")))["store_binary"]("/tmp/starport", "starport")


if __name__ == "__main__":
    unittest.main()
