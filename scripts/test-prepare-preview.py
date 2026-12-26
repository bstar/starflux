"""Synthetic tests. Use the locked source tools."""
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from types import SimpleNamespace
from unittest.mock import patch
import zlib

spec = importlib.util.spec_from_file_location("prep", Path(__file__).with_name("prepare-preview.py"))
prep = importlib.util.module_from_spec(spec)
spec.loader.exec_module(prep)
GIT = prep.source_tools()[0]["git"]


class Receipt(unittest.TestCase):
    def setUp(self):
        self.home = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.dict(os.environ, HOME=str(self.home)))
        self.read = prep.runpy.run_path(str(Path(__file__).with_name("portfolio-planner.py")))["launch_status"]
        self.root = self.home / ".starflux-preview"
        self.path = self.root / "latest"

    def test_inspection_uses_screen_child_path_after_port_wraps_path(self):
        search = str(Path(sys.executable).parent)
        outer = dict(WAYLAND_DISPLAY="wayland-1", XDG_RUNTIME_DIR=str(self.home))
        for child_path, expected in [(search, True), ("", False), (search + ":.", False)]:
            env = dict(outer, PATH="/wrapper", STARSCREEN_PORT_PATH=child_path)
            raw = b"".join(os.fsencode(k + "=" + v) + bytes(1) for k, v in env.items())
            with patch.object(Path, "read_bytes", return_value=raw):
                report = prep.child_environment(os.getpid(), self.home, outer)
            self.assertEqual(report["screen_path"], expected)
            self.assertEqual(report["tools"]["python3"], expected)
            self.assertFalse(report["viewer_path_matches"])

    def test_private_inspection_report(self):
        self.root.mkdir(mode=0o700)
        self.path.write_bytes(b"unchanged")
        inspection = self.root / "inspection"
        inspection.symlink_to(self.path)
        report = {"guard": "missing-original-spawn-identity", "recovery": "unavailable"}
        with (patch.object(prep, "Path", return_value=self.home),
              patch.object(prep, "inspect_placement", return_value=report),
              patch.object(prep.os, "uname", return_value=SimpleNamespace(nodename="godvii")),
              patch("builtins.print")):
            prep.workstation(["--inspect-placement", "--main", "DP-4", "--save-report"])
        self.assertEqual(self.path.read_bytes(), b"unchanged")
        self.assertEqual(json.loads(inspection.read_bytes()), report)
        self.assertEqual(inspection.stat().st_mode & 0o777, 0o600)

    def test_b_status_without_process_visibility(self):
        state = self.home / ".flux-pair"
        base = state / ".preview-b"
        viewer = base / ".preview-home"
        for directory in (state, base, viewer):
            directory.mkdir(mode=0o700)
        def write(path, data):
            path.write_bytes(data)
            path.chmod(0o600)
        write(state / "sessions.json", b"{}")
        marker = base / ".preview-started"
        write(marker, b"flux-b\n")
        st = marker.stat()
        common = dict(pid=99999999, identity=[], monitor="DP-4", workspace=2, parent="wm")
        write(base / ".preview-spawn", json.dumps(dict(common, mapping=prep.digest(b"{}"),
              home=[viewer.stat().st_dev, viewer.stat().st_ino],
              marker=[st.st_dev, st.st_ino, st.st_ctime_ns])).encode())
        write(base / ".preview-viewer", json.dumps(dict(common, status="viewer-placed",
                                                       session="flux-b")).encode())
        write(viewer / ".startup", b"kitty-failed")
        write(viewer / ".kitty-errors", b"private Failed to initialize EGL")
        report = prep.inspect_b(self.home)
        self.assertEqual(report["viewer_process"], "unavailable")
        self.assertEqual(report["helper_phase"], "kitty-failed")
        self.assertEqual(report["kitty_errors"], ["Failed to initialize EGL"])
        self.assertEqual(report["full_app_readiness"], "untested")
        self.assertFalse((state / "flux-b").exists())
        write(marker, b"flux-a\n")
        with self.assertRaises(ValueError):
            prep.inspect_b(self.home)

    def test_fresh_b_guard(self):
        state = self.home / ".flux-pair"
        state.mkdir(mode=0o700)
        (state / ".preview-home").mkdir(mode=0o700)
        marker = state / ".preview-started"
        prep.publish(marker, b"flux-a\n")
        prep.publish(state / "sessions.json", b"mapping")
        runtime = self.home / "starcore-starscreen"
        runtime.mkdir(mode=0o700)
        ui = prep.runpy.run_path(str(prep.ROOT / "scripts/preview-workspace.py"))
        ui.update(parent_socket=lambda env: (self.home / "wayland-1", None),
                  available=lambda *args: None, preview=lambda a, report: a.reserve_b())
        self.enterContext(patch.object(prep, "projects"))
        self.enterContext(patch.object(prep, "prepare", return_value=["pair"]))
        self.enterContext(patch.object(prep, "companions", return_value={}))
        def launch():
            prep.fresh_b(SimpleNamespace(), self.home, {}, "", ui, {})
        proc = self.home / "42"
        proc.mkdir()
        (proc / "cmdline").write_bytes(b"starport\0desktop\0--session\0flux-b\0")
        with patch.object(Path, "read_text", return_value=""), patch.object(Path, "iterdir",
                autospec=True, side_effect=(iter([]), iter([proc]))):
            with self.assertRaisesRegex(ValueError, "process"):
                prep.unused_b(self.home)
        stale = runtime / "port-flux-b.window"
        stale.touch()
        with self.assertRaisesRegex(ValueError, "runtime"):
            launch()
        stale.unlink()
        self.enterContext(patch.object(prep, "unused_b"))
        for name in ("flux-a", "flux-b", ".preview-viewer", ".preview-spawn", ".preview-b"):
            conflict = state / name
            conflict.touch()
            with self.assertRaises(ValueError):
                launch()
            conflict.unlink()
        marker.write_bytes(b"shared flux-a\n")
        with self.assertRaises(ValueError):
            launch()
        marker.write_bytes(b"flux-a\n")
        def replace_marker(*args):
            replacement = self.home / "replacement"
            prep.publish(replacement, marker.read_bytes())
            replacement.replace(marker)
            return {}
        with patch.object(prep, "companions", side_effect=replace_marker):
            with self.assertRaisesRegex(ValueError, "changed"):
                launch()
        self.assertFalse((state / ".preview-b").exists())
        launch()
        with self.assertRaises(ValueError):
            launch()
        self.assertEqual(marker.read_bytes(), b"flux-a\n")

    def test_restart_b_preserves_history_and_rejects_stale_proof(self):
        state = self.home / ".flux-pair"
        base = state / ".preview-b"
        viewer = base / ".preview-home"
        for directory in (state, state / ".preview-home", base, viewer):
            directory.mkdir(mode=0o700)
        prep.publish(state / ".preview-started", b"flux-a\n")
        prep.publish(state / "sessions.json", b"mapping")
        marker = base / ".preview-started"
        prep.publish(marker, b"flux-b\n")
        st = marker.stat()
        port = "/pinned/bin/starport"
        common = dict(pid=99999999, identity=[Path("/proc/sys/kernel/random/boot_id").read_text().strip(),
                      "123", "wrapped"], monitor="DP-4", workspace=2, parent="STAR/WM test")
        proof = dict(common, port=port, mapping=prep.digest(b"mapping"),
                     home=[viewer.stat().st_dev, viewer.stat().st_ino],
                     marker=[st.st_dev, st.st_ino, st.st_ctime_ns],
                     command=prep.digest(os.fsencode(port) + b"\0desktop\0--session\0flux-b\0--starflux\0"))
        spawn = base / ".preview-spawn"
        prep.publish(spawn, json.dumps(proof).encode())
        receipt = base / ".preview-viewer"
        prep.publish(receipt, json.dumps(dict(common, status="viewer-placed", session="flux-b",
                     address="0x4a", desktop_preflight_passed=True)).encode())
        saved = {p: p.read_bytes() for p in (marker, spawn, receipt)}
        ui = prep.runpy.run_path(str(prep.ROOT / "scripts/preview-workspace.py"))
        ui.update(parent_socket=lambda env: (self.home / "wayland-1", None),
                  available=lambda *args: (None, None, {}), preview=lambda a, report: a.reserve_b(),
                  WRAPPED_PORTS={"wrapped"}, port_executable=lambda *args: True)
        for name in ("binary", "projects", "unused_b"):
            self.enterContext(patch.object(prep, name))
        self.enterContext(patch.object(prep, "prepare", return_value=["pair"]))
        self.enterContext(patch.object(prep, "companions", return_value=dict(starport=port)))

        def restart():
            args = SimpleNamespace(restart_b=True, parent="STAR/WM test", main="DP-4")
            prep.fresh_b(args, self.home, {}, "", ui, {})

        for path in (base, state):
            with prep.lock(path), self.assertRaises(BlockingIOError):
                restart()
        with patch.object(prep, "unused_b", side_effect=ValueError("runtime")):
            with self.assertRaisesRegex(ValueError, "Ctrl\\+Esc"):
                restart()
        for field in ("mapping", "command", "parent", "home", "marker"):
            spawn.write_text(json.dumps(dict(proof, **{field: "changed"})))
            with self.assertRaises(ValueError):
                restart()
        spawn.write_bytes(saved[spawn])
        (state / "flux-b").mkdir()
        with self.assertRaises(ValueError):
            restart()
        (state / "flux-b").rmdir()
        self.assertFalse((base / ".restart").exists())
        # STAR/WM can reuse the receipt letter after the old process exits.
        window = {"pid": 123, "class": "starport", "title": "STAR/PORT",
                  "initialTitle": "", "initialClass": ""}
        ui["available"] = lambda *args: (None, None, {"0x4a": window})
        with self.assertRaisesRegex(ValueError, "old B viewer"):
            restart()
        window.update({"class": "editor", "title": "Editor", "pid": common["pid"]})
        with self.assertRaisesRegex(ValueError, "old B viewer"):
            restart()
        window["pid"] = 123
        restart()
        self.assertTrue((base / ".restart").is_dir())
        with self.assertRaises(ValueError):
            restart()
        self.assertEqual(saved, {p: p.read_bytes() for p in saved})

    def test_interrupted_proof(self):
        state = self.home / ".flux-pair"
        state.mkdir(mode=0o700)
        viewer = state / ".preview-home"
        viewer.mkdir(mode=0o700)
        prep.publish(state / ".preview-started", b"flux-a\n")
        prep.publish(state / "sessions.json", b"mapping")
        ui = prep.runpy.run_path(str(prep.ROOT / "scripts/preview-workspace.py"))
        a = SimpleNamespace(main="DP-4", parent="parent", workspace=2, recover_placement=True)
        client = dict(pid=42, title="STAR/PORT · flux-a", monitor=a.main, workspace=dict(id=2),
                      mapped=True, hidden=False, pinned=False, docked=None, **{"class": "starport"})
        process = ["boot", "123", "/test/starport"]
        argv = [b"desktop", b"--session", b"flux-a", b"--starflux"]
        ui.update(query=lambda *args: [dict(name=a.main, description=a.parent)],
                  snapshot=lambda *args: ({}, True, 1, {"0x48": client}),
                  port_process=lambda pid: (process, argv), port_executable=lambda *args: True)
        self.enterContext(patch.dict(os.environ, WAYLAND_DISPLAY="wayland-4", HYPRLAND_INSTANCE_SIGNATURE=""))
        self.enterContext(patch.object(prep.runpy, "run_path", return_value=ui))
        self.enterContext(patch.object(prep, "inner_evidence", side_effect=lambda *args: args[-1].update(children=[])))
        self.enterContext(patch.object(prep, "child_environment", return_value=dict(home="preview", outer=True)))
        self.enterContext(patch.object(prep, "binary", side_effect=lambda path, name: path))
        self.enterContext(patch.object(prep, "projects"))
        self.enterContext(patch.object(prep, "remote", return_value=({}, "")))
        prepare = self.enterContext(patch.object(prep, "prepare"))
        self.enterContext(patch.object(prep, "companions", return_value=dict(starport=process[2])))
        self.enterContext(patch("os.getsid", return_value=42))
        self.enterContext(patch.dict(ui["reservation"].__globals__, identity=lambda pid: process))
        read = Path.read_bytes
        self.enterContext(patch.object(Path, "read_bytes", lambda path:
            b"/test/starport\0desktop\0--session\0flux-a\0--starflux\0"
            if str(path) == "/proc/42/cmdline" else read(path)))
        def inspect():
            return prep.inspect_placement(a, self.home)["guard"]
        log = viewer / ".local/starscreen/cache/starscreen.log"
        log.parent.mkdir(parents=True)
        prep.publish(log, b"STAR/FLUX STAR/WM child started pid=42\n"
                          b"STAR/FLUX STAR/WM child exited status=1\n"
                          b"STAR/FLUX STAR/WM child failed reason=PRIVATE\n")
        report = prep.inspect_placement(a, self.home)
        self.assertEqual(report["log_signals"], ["wm-started", "wm-failed", "wm-exited"])
        self.assertNotIn("PRIVATE", json.dumps(report))
        self.assertEqual(report["guard"], "missing-original-spawn-identity")
        proof = ui["reservation"](state, 42, process, a, process[2])
        prep.publish(state / ".preview-spawn", json.dumps(proof).encode())
        process[1] = "124"
        self.assertEqual(inspect(), "spawn-proof")
        process[1] = "123"
        client["hidden"] = True
        self.assertEqual(inspect(), "process-or-display")
        client["hidden"] = False
        marker = state / ".preview-started"
        marker.rename(state / "old-marker")
        prep.publish(marker, b"flux-a\n")
        self.assertEqual(inspect(), "spawn-proof")
        # A fresh fixture proof binds the replacement inode for remaining checks.
        proof = ui["reservation"](state, 42, process, a, process[2])
        (state / ".preview-spawn").write_text(json.dumps(proof))
        prepare.assert_not_called()
        a.recover_placement = False
        self.assertEqual(inspect(), "pair-revalidation-required")
        self.assertFalse((state / ".preview-viewer").exists())
        a.recover_placement = True
        self.assertEqual(inspect(), "verified")
        self.assertEqual(json.loads((state / ".preview-viewer").read_bytes())["identity"], process)
        self.assertEqual(inspect(), "existing-receipt")
        prepare.assert_called_once()

    def start(self, workspace=2):
        launch = prep.Launch(self.home, workspace)
        self.addCleanup(lambda: launch.current.close())
        return launch

    def test_private_refusal_pipe(self):
        launch = self.start()
        launch.update("preflight")
        for message, code in [("!wm:pinned:8:0:8:7:H", "pinned"),
                              ("!hypr:count:2:0:0:0:-", "count")]:
            result = launch.run([sys.executable, "-IB", "-c",
                "import os,sys; os.write(int(os.environ['STARFLUX_PREVIEW_PROGRESS']), "
                "(sys.argv[1]+chr(10)).encode()); sys.exit(1)", message])
            self.assertEqual(result, 1)
            launch.update("preflight", "failed")
            self.assertEqual(self.read()["reason_code"], code)
            self.assertFalse(self.read()["placement_verified"])
        self.path.write_text(f"{launch.started} 2 preflight failed wm:PRIVATE:8:0:8:7:H\n")
        self.assertEqual(self.read(), {"freshness": "unknown"})

    def test_initial_workspace_refusal_reaches_receipt(self):
        ui = prep.runpy.run_path(str(Path(__file__).with_name("preview-workspace.py")))
        row = dict(slot="I", app="monitor", title="PRIVATE", workspace=1, output="DP-4",
                   pid=100, pinned=True, docked=None, visible=True)
        def status(args, env, *words):
            self.assertEqual(words, ("status", "--json"))
            args.parent = "STAR/WM wayland-0 55 77 88"
            return json.dumps(dict(workspaces=10, outputs=[dict(name="DP-4", workspace=1)],
                                   windows=[row], docks=[]))
        factory = prep.Launch
        with (patch.dict(os.environ, WAYLAND_DISPLAY="wayland-0", XDG_RUNTIME_DIR="/tmp",
                         HYPRLAND_INSTANCE_SIGNATURE=""),
              patch.object(os, "uname", return_value=SimpleNamespace(nodename="godvii")),
              patch.object(prep.pwd, "getpwuid", return_value=SimpleNamespace(pw_dir="/home/bstar")),
              patch.object(prep, "Launch", lambda home, ws: factory(self.home, ws)),
              patch.object(prep, "remote", return_value=({}, "")),
              patch.object(prep, "host_checks", return_value=dict(owned_display=lambda: True,
                                                                  render_access=lambda: True)),
              patch.object(prep.runpy, "run_path", return_value=ui),
              patch.dict(ui["query"].__globals__, request=status),
              patch.object(os.path, "lexists", return_value=False),
              patch.object(prep, "prepare", side_effect=AssertionError),
              self.assertRaisesRegex(ValueError, "backend=wm reason=pinned")):
            prep.workstation(["--launch", "--workspace", "2", "--main", "DP-4"])
        self.assertEqual(self.read()["reason_code"], "pinned")
        self.assertEqual(self.read()["slot"], "I")
        self.assertNotIn("PRIVATE", self.path.read_text())

    def test_deferred_runtime(self):
        nix = self.home / "nix"
        drv = "/nix/store/fixture.drv"
        payload = self.home / "env"
        payload.write_text(json.dumps(dict(STARFLUX_REMOTE_TOOLS="{}",
            STARFLUX_REMOTE_PATH="fixture", STARFLUX_REMOTE_SOURCE="source",
            STARFLUX_HYPRCTL="hyprctl")))
        log = self.home / "calls"
        factory = prep.Launch
        def execute(a, home, launch):
            self.assertEqual(os.environ["STARFLUX_REMOTE_PATH"], "fixture")
            self.assertTrue(Path(log.read_text().splitlines()[-1]).is_symlink())
            self.assertEqual(self.read()["stage"], "flux-build")
            launch.update("placement")
            launch.progress("verified")
            return 0

        import io
        terminal = io.BytesIO()
        with (patch.object(os, "uname", return_value=SimpleNamespace(nodename="godvii")),
              patch.object(prep.pwd, "getpwuid", return_value=SimpleNamespace(pw_dir="/home/bstar")),
              patch.object(prep, "Launch", lambda home, ws: factory(self.home, ws)),
              patch.object(sys, "stderr", SimpleNamespace(buffer=terminal)),
              patch.object(prep, "execute", side_effect=execute) as run):
            for index, (action, expected) in enumerate([
                ("print('cargo test exited with code 101 /secret TOKEN', file=sys.stderr); sys.exit(1)",
                 ("flux-tests", "failed")),
                ("print('builder failed with exit code 101 /secret TOKEN', file=sys.stderr); "
                 "print('starflux> test agent_state::tests::codex_resume_checks_live_writer_and_allows_released_files ... FAILED', file=sys.stderr); "
                 "print('starflux> test result: FAILED', file=sys.stderr); sys.exit(1)",
                 ("flux-tests-codex-writer", "failed")),
                ("print('starflux> test agent_state::tests::codex_resume_checks_live_writer_and_allows_released_files_extra ... FAILED', file=sys.stderr); "
                 "print('test result: FAILED. TOKEN', file=sys.stderr); sys.exit(1)",
                 ("flux-tests", "failed")),
                ("print('builder failed with exit code 101', file=sys.stderr); sys.exit(1)", ("flux-build", "failed")),
                ("os.kill(os.getpid(), 15)", ("flux-build", "interrupted")),
                ("link.symlink_to(payload)", ("placement", "verified")),
            ], 1):
                nix.write_text(f"""#!{sys.executable} -I
import os, sys
from pathlib import Path
link = Path(sys.argv[-2])
assert sys.argv[1:] == ['build','--offline','--no-update-lock-file','-L','--out-link',str(link),'{drv}^out']
assert Path('{self.path}').read_text().endswith(' 2 flux-build running\\n')
payload = Path('{payload}')
with open('{log}', 'a') as calls:
    print(link, file=calls)
{action}
""")
                nix.chmod(0o700)
                with self.assertRaises(SystemExit) as result:
                    prep.workstation(["--launch", "--workspace", "2"], [str(nix), drv])
                self.assertEqual(result.exception.code, [1, 1, 1, 1, -15, 0][index-1])
                status = self.read()
                self.assertEqual((status["stage"], status["outcome"]), expected)
                if expected[0] == "flux-tests-codex-writer":
                    self.assertEqual(status["reason"], "Failed test agent_state::tests::codex_resume_checks_live_writer_and_allows_released_files")
                    self.assertNotIn("agent_state", self.path.read_text())
                self.assertNotIn("TOKEN", self.path.read_text() + str(status))
                links = log.read_text().splitlines()
                self.assertEqual(len(set(links)), index)
                self.assertFalse(os.path.lexists(links[-1]))
            run.assert_called_once()
            self.assertIn(b"/secret TOKEN", terminal.getvalue())

    def test_read_only_cli_and_dead_writer(self):
        def inspect():
            return json.loads(subprocess.check_output([
                sys.executable, "-IB", str(Path(__file__).with_name("portfolio-planner.py")),
                "--launch-status"]))
        self.assertEqual(inspect(), {"freshness": "unknown"})
        self.assertFalse(self.root.exists())
        launch = self.start()
        launch.update("spawn")
        stat = self.path.stat()
        self.assertEqual(inspect()["outcome"], "running")
        launch.current.close()
        self.assertEqual(inspect()["outcome"], "interrupted")
        self.assertEqual(self.path.stat().st_mtime_ns, stat.st_mtime_ns)
        self.assertEqual(stat.st_mode & 0o777, 0o600)
        self.assertEqual(self.root.stat().st_mode & 0o777, 0o700)

    def test_overlapping_attempts_same_clock(self):
        with patch.object(prep.time, "time_ns", return_value=prep.time.time_ns()):
            first = self.start()
            first.update("placement")
            second = self.start(3)
            second.update("preflight", "failed")
            first.update("placement", "verified")
            self.assertEqual(list(self.root.iterdir()), [self.path])
            self.assertEqual(self.read()["workspace"], 3)
            self.assertEqual(self.read()["outcome"], "failed")
            self.assertFalse(self.read()["placement_verified"])

    def test_late_build_failure(self):
        with patch.object(prep.time, "time_ns", return_value=prep.time.time_ns()):
            first = self.start()
            first.update("flux-build")
            self.assertEqual(self.read()["stage"], "flux-build")
            second = self.start(3)
            second.update("preflight", "failed")
            first.update("flux-tests", "failed")
            self.assertEqual(list(self.root.iterdir()), [self.path])
            self.assertEqual(self.read()["stage"], "preflight")
            self.assertEqual(self.read()["workspace"], 3)
            self.assertEqual(self.read()["outcome"], "failed")
            self.assertFalse(self.read()["placement_verified"])

    def test_failed_publication_never_reuses_success(self):
        old = self.start()
        old.update("placement", "verified")
        with patch.object(os, "replace", side_effect=OSError("secret")):
            with self.assertRaisesRegex(ValueError, "Cannot publish"):
                self.start()
        self.assertEqual(self.read(), {"freshness": "unknown"})
        self.start()
        self.assertEqual(list(self.root.iterdir()), [self.path])

    def test_parallel_admission(self):
        from concurrent.futures import ThreadPoolExecutor
        with ThreadPoolExecutor(max_workers=6) as pool:
            attempts = list(pool.map(self.start, range(1, 13)))
            latest = self.read()["workspace"]
            def finish(attempt):
                attempt.update("placement", "failed" if attempt.workspace == latest else "verified")
            list(pool.map(finish, attempts))
        self.assertEqual(self.read()["workspace"], latest)
        self.assertEqual(self.read()["outcome"], "failed")

    def test_untrusted_or_stale_receipt(self):
        launch = self.start()
        launch.update("placement", "verified")
        self.assertTrue(self.read()["placement_verified"])
        with patch.object(prep.time, "time_ns", return_value=(launch.started + 900000)*1000000):
            self.assertEqual(self.read()["freshness"], "stale")
            self.assertFalse(self.read()["placement_verified"])
        unknown = {"freshness": "unknown"}
        for path, mode in [(self.root, 0o755), (self.path, 0o644)]:
            path.chmod(mode)
            self.assertEqual(self.read(), unknown)
            path.chmod(0o700 if path == self.root else 0o600)
        for bad in ["preparation verified", "placement /secret", "spawn failed\nTOKEN", "x"*128]:
            self.path.write_text(f"{launch.started} 2 {bad}\n")
            self.assertEqual(self.read(), unknown)
        self.path.unlink()
        self.path.symlink_to(self.home / "secret")
        self.assertEqual(self.read(), unknown)
        self.path.unlink()
        os.mkfifo(self.path, 0o600)
        self.assertEqual(self.read(), unknown)

    def test_workstation_interruption_and_private_progress(self):
        factory = prep.Launch
        def execute(a, home, launch):
            return launch.run([sys.executable, "-IB", "-c",
                "import os; os.write(int(os.environ['STARFLUX_PREVIEW_PROGRESS']), b'SPV')"])
        with (patch.object(os, "uname", return_value=SimpleNamespace(nodename="godvii")),
              patch.object(prep.pwd, "getpwuid", return_value=SimpleNamespace(pw_dir="/home/bstar")),
              patch.object(prep, "Launch", lambda home, ws: factory(self.home, ws)),
              patch.object(prep, "execute", side_effect=execute) as run):
            args = ["--launch", "--workspace", "2"]
            with self.assertRaises(SystemExit) as result:
                prep.workstation(args)
            self.assertEqual(result.exception.code, 0)
            self.assertTrue(self.read()["placement_verified"])
            for error, outcome in [(ValueError("/secret TOKEN"), "failed"),
                                   (KeyboardInterrupt(), "interrupted")]:
                run.side_effect = error
                with self.assertRaises(type(error)):
                    prep.workstation(args)
                self.assertEqual(self.read()["outcome"], outcome)
                self.assertNotIn("secret", self.path.read_text())
                self.assertFalse(self.read()["placement_verified"])


class LocalOnly(unittest.TestCase):
    def test_flags(self):
        for args in ([], ["--share"], ["--local-pin", "bad"], ["--workspace", "3"],
                     ["--local-pin", "a"*64]*2):
            with self.assertRaises(ValueError):
                prep.workstation(["--reattach-private", *args])
        with self.assertRaises(ValueError):
            prep.workstation(["--local-pin", "a"*64])

    def test_no_fetch(self):
        from unittest.mock import Mock
        self.addCleanup(os.umask, os.umask(0o077))
        home = Path(self.enterContext(tempfile.TemporaryDirectory()))
        state, trees, relay = (home / n for n in (".flux-pair", ".flux-preview-trees", ".flux-ssh"))
        for path in (state, trees, relay):
            path.mkdir()
        pair = []
        for slot in "ab":
            tree, admin = trees / ("eve-" + slot), home / slot
            tree.mkdir()
            admin.mkdir()
            (tree / ".git").write_text("gitdir: " + str(admin))
            (admin / "gitdir").write_text(str(tree / ".git"))
            (admin / "HEAD").write_text(prep.BASE)
            (tree / "control").write_text("original")
            pair.append(["flux-" + slot, "eve", str(tree)])
        (state / "sessions.json").write_text(json.dumps(dict(host="godvii", pair=pair)))
        (trees / ".preview-receipt").write_text("prepared")
        (state / ".preview-home").mkdir(mode=0o700)
        marker = state / ".preview-started"
        marker.write_text("shared flux-a\n")
        outputs = {n: str(home / n) for n in ("starport", "starwm", "starscreen")}
        for exe in outputs.values():
            Path(exe).touch(mode=0o700)
        tools = {n: str(home / n) for n in ("git", "nix", "nix-build", "ssh")}
        pin = prep.save_local(home, pair, outputs, {"control"})
        a = SimpleNamespace(local_pin=pin, reattach_private=True, workspace=2, main="DP-1",
                            share=False, launch=True, hyprctl="/fake/hyprctl")
        edit = tree / "Main.kt"
        edit.write_text("unsaved elsewhere")
        inode = edit.stat().st_ino
        boot = Path("/proc/sys/kernel/random/boot_id").read_text().strip()
        receipt = state / ".preview-viewer"
        receipt.write_text(json.dumps(dict(status="viewer-placed", monitor=a.main, workspace=2,
            pid=2147483647, address="0x12", identity=[boot, "1", outputs["starport"]])))
        wrapper = relay / "starscreen"
        wrapper.write_bytes(b"expected")
        wrapper.chmod(0o700)
        ui = prep.runpy.run_path(str(prep.ROOT / "scripts/preview-workspace.py"))
        ui["available"] = lambda *_: (None, True, {})
        spawn = Mock()
        spawn.return_value.pid = 2147483647
        spawn.return_value.poll.return_value = None
        monitor = dict(id=4, focused=True)
        client = dict(pid=2147483647, mapped=True, hidden=False, monitor=4,
                      workspace=dict(id=2), title="STAR/PORT", initialTitle="",
                      initialClass="", **{"class": "starport"})
        self.enterContext(patch.dict(ui["preview"].__globals__,
            identity=lambda pid: [boot, "2", outputs["starport"]],
            snapshot=lambda *_: (monitor, True, 1, {"0x13": client}),
            available=lambda *_: (monitor, True, {}), launch_environment=lambda paths: {},
            subprocess=SimpleNamespace(Popen=spawn, DEVNULL=subprocess.DEVNULL)))
        self.enterContext(patch.dict(ui["host"], store_binary=lambda *args: None,
            probe=lambda argv: Path(__file__).with_name("starport-current-help.txt").read_bytes(),
            validate=lambda *args, **kw: dict(desktop_preflight_passed=True,
                android_prerequisites_passed=False, checks={}, paths=outputs)))
        self.enterContext(patch.object(os, "uname", return_value=SimpleNamespace(nodename="godvii")))
        def expected(*args):
            for path in outputs.values():
                Path(path).stat()
            return b"expected"
        def reconnect():
            prep.resume(a, home, tools, "", ui, {})
        with (patch.dict(os.environ, STARFLUX_REMOTE_PATH="fixture", HYPRLAND_INSTANCE_SIGNATURE="outer"),
              patch.object(prep, "launcher_bytes", side_effect=expected),
              patch.object(prep, "ready") as ready,
              patch.object(prep, "companions", side_effect=AssertionError),
              patch.object(prep, "prepare", side_effect=AssertionError),
              patch.object(subprocess, "Popen", side_effect=AssertionError)):
            reconnect()
            self.assertTrue(a.attach and not a.share)
            self.assertEqual(a.pair, sum(pair, []))
            self.assertEqual(a.starport, outputs["starport"])
            for path in (wrapper, relay / ("local-" + pin + ".json"), tree / "control",
                         admin / "HEAD", state / "sessions.json", marker):
                original = path.read_bytes()
                path.write_bytes(b"raise SystemExit(42)")
                with self.assertRaises(ValueError):
                    reconnect()
                path.write_bytes(original)
            Path(outputs["starscreen"]).unlink()
            with self.assertRaises(FileNotFoundError):
                reconnect()
            wrapper.unlink()
            with self.assertRaises(FileNotFoundError):
                reconnect()
            ready.assert_called_once()
            spawn.assert_called_once()
            self.assertEqual(spawn.call_args.args[0], [outputs["starport"], "desktop",
                                                      "--session", "flux-a", "--attach-only"])
        self.assertEqual((edit.stat().st_ino, edit.read_text()), (inode, "unsaved elsewhere"))
        self.assertEqual(marker.read_text(), "shared flux-a\n")


class Preview(unittest.TestCase):
    def setUp(self):
        self.addCleanup(os.umask, os.umask(0o077))
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = h = Path(tmp.name)
        self.state = h / ".flux-pair"
        self.config = self.state / "sessions.json"
        self.a = a = SimpleNamespace(**{k: h / k for k in
            ("port", "screen", "wm", "eve", "trees")})
        a.main, a.description, a.prepare = "DP-1", "Main Panel", True
        a.preflight = False
        a.screen_list = "package-files.txt"
        for root in (a.port, a.wm, a.screen, a.eve):
            root.mkdir()
        for root in (a.port, a.wm):
            (root / "default.nix").touch()
        for name in ("flake.nix", "flake.lock", "secret"):
            (a.screen / name).touch()
        compositor = a.screen / "src/compositor"
        compositor.mkdir(parents=True)
        (compositor / "linux.rs").touch()
        (compositor / "nested.rs").write_text("gate")
        (a.screen / a.screen_list).write_text("src/compositor/linux.rs\nsrc/compositor/nested.rs\n")
        subprocess.run([GIT, "init", "-q", "--template=", a.eve], check=True,
                       env=dict(HOME=tmp.name, GIT_CONFIG_NOSYSTEM="1"))
        # Materialize a fixed fixture object graph directly, without staging or committing.
        def obj(kind, content):
            raw = f"{kind} {len(content)}\0".encode() + content
            oid = hashlib.sha1(raw).hexdigest()
            dest = a.eve / ".git/objects" / oid[:2] / oid[2:]
            dest.parent.mkdir(exist_ok=True)
            dest.write_bytes(zlib.compress(raw))
            return oid

        blob = bytes.fromhex(obj("blob", b"base"))
        ws = obj("tree", b"100644 flake.lock\0" + blob + b"100644 flake.nix\0" + blob)
        tree = obj("tree", b"40000 workspace\0" + bytes.fromhex(ws))
        actor = "Fixture <fixture@example.invalid> 1234567890 +0000"
        a.rev = obj("commit", f"tree {tree}\nauthor {actor}\ncommitter {actor}\n\nfixture\n".encode())
        self.ws = a.eve / "workspace"
        self.ws.mkdir()
        (self.ws / "flake.nix").write_text("{}")
        (self.ws / "flake.lock").write_text('{"root":"root","nodes":{"root":{}}}')
        self.script = self.ws / "android-preview.py"
        self.enterContext(patch.object(prep, "BASE", a.rev))
        for i in range(40):
            (self.ws / f"file{i}").write_text(str(i))
        (self.ws / "file33").rename(self.ws / "Main.kt")
        self.expected = {"workspace/" + f.name: prep.digest(f.read_bytes())
                         for f in self.ws.iterdir()}
        raw = (json.dumps(self.expected) + "\n").encode()
        self.enterContext(patch.object(prep, "RAW_SHA256", prep.digest(raw)))
        canonical = json.dumps(self.expected, sort_keys=True, separators=(",", ":")).encode()
        self.enterContext(patch.object(prep, "MANIFEST_SHA256", prep.digest(canonical)))
        self.install_checker("import sys,json,pathlib\n"
                             "assert sys.flags.isolated and sys.dont_write_bytecode\n"
                             "assert pathlib.Path(__file__).parent.parent.name == 'eve'\n"
                             f"files = {self.expected!r}\n"
                             r'print(json.dumps(files) if sys.argv[1]=="--json" else "\n".join(files))')
        self.tools = dict(git=GIT, python3=sys.executable, nix="fake-nix", **{"nix-build":"fake-build"})
        for name in ("starport", "starwm", "starscreen", "hyprctl"):
            exe = h / name / "bin" / name
            exe.parent.mkdir(parents=True)
            exe.touch(mode=0o700)
        a.hyprctl = str(exe)
        def check(path, name):
            prep.require(Path(path).name == name and os.access(path, os.X_OK), "stale binary")
            return path
        self.enterContext(patch.object(prep, "binary", check))
        real = prep.run
        self.calls = []

        def fake(argv, cwd, env):
            if argv[0] not in ("fake-build", "fake-nix", str(h / "nix/bin/nix")):
                return real(argv, cwd, env)
            self.calls.append(argv)
            if "--out-link" in argv:
                i = argv.index("--out-link")
                link = Path(argv[i + 1])
                name = "starscreen" if argv[0] != "fake-build" else (
                    "starport" if cwd == a.port else "starwm")
                self.assertEqual(link.name, name)
                link.symlink_to(h / name)
                argv = argv[:i] + (["--no-out-link"] if argv[0] == "fake-build" else []) + argv[i+2:]
            if argv[0] != "fake-build":
                self.assertEqual({p.relative_to(cwd).as_posix() for p in cwd.rglob("*") if p.is_file()},
                                 {"flake.nix", "flake.lock", a.screen_list,
                                  "src/compositor/linux.rs", "src/compositor/nested.rs"})
                self.assertEqual((cwd / a.screen_list).read_text().splitlines(),
                                 ["src/compositor/linux.rs", "src/compositor/nested.rs"])
                self.assertEqual((cwd / "src/compositor/nested.rs").read_text(), "gate")
                self.assertEqual(argv[-1], f"path:{cwd}#starscreen")
                name = "starscreen"
            else:
                name = "starport" if cwd == a.port else "starwm"
                self.assertEqual(argv[1:], ["default.nix", "--no-out-link"] +
                                 (["-A", "named"] if name == "starport" else []))
            return str(h / name).encode()
        self.enterContext(patch.object(prep, "run", fake))

    def install_checker(self, code):
        self.script.write_text(code)
        self.enterContext(patch.object(prep, "CHECKSUM", prep.digest(self.script.read_bytes())))

    def test_screen_already_lists_nested(self):
        listing = self.a.screen / self.a.screen_list
        original = listing.read_text()
        prep.companions(self.a, self.tools, {})
        self.assertEqual(listing.read_text(), original)

    def test_screen_only_stages_declared_modules(self):
        listing = self.a.screen / self.a.screen_list
        listing.write_text("src/compositor/linux.rs\n")
        def inspect(argv, cwd, env):
            if cwd not in (self.a.port, self.a.wm):
                self.assertFalse((cwd / "src/compositor/nested.rs").exists())
                self.assertEqual((cwd / self.a.screen_list).read_bytes(), listing.read_bytes())
            return b"/fixture"
        with patch.object(prep, "run", inspect), patch.object(prep, "binary"):
            prep.companions(self.a, self.tools, {})

    def test_identity(self):
        self.script.write_text("open('executed','w').close()")
        with self.assertRaisesRegex(ValueError, "unapproved checker"):
            self.invoke()
        self.assertFalse((self.a.eve / "executed").exists() or self.calls)

    def test_ssh_launcher(self):
        root = self.home
        runtime = root / "run"
        runtime.mkdir()
        # Substitute only store admission in a temporary host source copy.
        scripts = root / "scripts"
        scripts.mkdir()
        for name in ("prepare-preview", "preview-workspace", "remote-preflight", "validate-host"):
            file = name + ".py"
            (scripts / file).write_bytes(Path(__file__).with_name(file).read_bytes())
        with (scripts / "validate-host.py").open("a") as out:
            out.write("\ndef store_binary(value, name):\n"
                      "    if Path(value).name != name or not os.access(value, os.X_OK):\n"
                      "        raise ValueError\n    return value\n")
        tools = dict(self.tools)
        for name in ("starflux", "starflux-desktop-start", "bash", "nix", "env"):
            path = root / name / "bin" / name
            path.parent.mkdir(parents=True)
            path.touch(mode=0o700)
            tools[name] = str(path)
        search = ":".join(str(Path(v).parent) for k, v in tools.items() if k != "nix-build")
        screen = root / "starscreen/bin/starscreen"
        screen.write_text(f"#!{sys.executable} -I\n" + """
import os, sys, json, shutil
os.environ["PATH"] = os.environ["STARSCREEN_PORT_PATH"]
print(json.dumps([sys.argv, dict(os.environ), shutil.which("starflux-desktop-start"), os.getpid()]))
""")
        stale = root / "stale"
        stale.mkdir()
        for name in ("starport", "starscreen", "starwm", "starflux", "starflux-desktop-start"):
            (stale / name).touch(mode=0o700)
        env = dict(PATH=str(stale), STARSCREEN_PORT_PATH=str(stale), HOME="/dev/null",
                   STARFLUX_REMOTE_PATH=str(stale), XDG_RUNTIME_DIR=str(runtime),
                   WAYLAND_DISPLAY="outer", DISPLAY=":2", SWAYSOCK="outer",
                   HYPRLAND_INSTANCE_SIGNATURE="outer", DBUS_SESSION_BUS_ADDRESS="outer")
        with patch.dict(os.environ, dict(env, STARFLUX_REMOTE_SOURCE=str(root)), clear=True):
            launcher = prep.prepare_ssh(self.a, root, tools, search)
            self.assertEqual(launcher, prep.prepare_ssh(self.a, root, tools, search))
            paths = {k: v for k, v in tools.items() if k != "nix-build"}
            paths.update({k: str(root / k / "bin" / k) for k in ("starport", "starwm", "starscreen")})
            os.environ["STARFLUX_REMOTE_PATH"] = search
            self.assertEqual(prep.shared_launcher(paths, root), launcher)
            with open(launcher, "a") as out:
                out.write("# stale")
            with self.assertRaisesRegex(ValueError, "stale SSH"):
                prep.shared_launcher(paths, root)
            prep.prepare_ssh(self.a, root, tools, search)
        self.assertFalse(self.state.exists() or self.a.trees.exists())
        expected = ":".join([*(str(root / n / "bin") for n in
                              ("starport", "starscreen", "starwm")), search])
        directory = "~/Videos/STAR-PORT/work.starscreen"
        hook = ":starscreen-starflux:"
        for tail in (
            ["port-work", "--directory", directory],
            ["port-work", "--directory", hook],
            ["port-work", "--attach-only", "--directory", directory],
            [".share-port-work", "--directory", hook],
            [".share-port-work", "--directory", directory],
            [".view-port-flux-a", "--attach-only"],
            ["port-work", "--attach-only"],
            ["port-work", "--directory", "literal $HOME ; *"],
        ):
            args = ["--graphical-relay", *tail]
            with subprocess.Popen([launcher, *args], env=env, stdout=subprocess.PIPE) as proc:
                argv, child, helper, pid = json.loads(proc.communicate(timeout=5)[0])
                self.assertEqual(pid, proc.pid)
                self.assertEqual(proc.returncode, 0)
            self.assertEqual(argv, [str(screen), *args])
            self.assertEqual(child["XDG_RUNTIME_DIR"], str(runtime))
            self.assertEqual(child["STARSCREEN_PORT_PATH"], expected)
            self.assertEqual(child["SHELL"], tools["bash"])
            self.assertEqual(child["HOME"], str(root))
            self.assertEqual(child["STARFLUX_REMOTE_PATH"], search)
            self.assertEqual(child["PATH"], expected)
            self.assertEqual(helper, tools["starflux-desktop-start"])
            self.assertNotIn("outer", child.values())
            self.assertNotIn("DISPLAY", child)
            for key in ("STARPORT_BIN", "STARSCREEN_BIN", "STARWM_BIN", "STARFLUX_BIN",
                        "STARFLUX_DESKTOP_START_BIN"):
                self.assertEqual(child[key], str(root / Path(child[key]).name / "bin" /
                                                 Path(child[key]).name))
        def refused(values):
            result = subprocess.run([launcher, "--graphical-relay", "port-work", "--attach-only"], env=values, capture_output=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse(result.stdout)
        for key in ("STARPORT_BIN", "STARSCREEN_BIN", "STARWM_BIN", "STARFLUX_BIN",
                    "STARFLUX_DESKTOP_START_BIN"):
            refused(dict(env, **{key: str(stale / "starscreen")}))
        refused({})
        other = root / "other-runtime"
        other.mkdir(mode=0o700)
        refused(dict(env, XDG_RUNTIME_DIR=str(other)))
        link = root / "link"
        link.symlink_to(runtime)
        for bad in ("relative", str(link), str(screen), "/tmp"):
            refused(dict(env, XDG_RUNTIME_DIR=bad))
        runtime.chmod(0o755)
        refused(env)
        runtime.chmod(0o700)
        shadow = root / "starport/bin/starflux-desktop-start"
        shadow.touch(mode=0o700)
        refused(env)
        shadow.unlink()
        Path(helper).unlink()
        refused(env)

    def test_workstation_dispatch(self):
        for action in ("--launch", "--prepare-ssh"):
            with (patch.object(sys, "argv", ["preview", "--godvii", action]),
                  patch.object(prep, "workstation") as workstation):
                prep.main()
                workstation.assert_called_once_with([action])
        with patch("sys.stderr"), self.assertRaises(SystemExit):
            prep.workstation(["--prepare-ssh", "--launch"])
        for flag in ("--prepare", "--preflight", "--launch-extra"):
            with self.subTest(flag=flag), patch("sys.stderr"), self.assertRaises(SystemExit) as error:
                prep.workstation([flag])
            self.assertEqual(error.exception.code, 2)

    def test_terminal_display(self):
        from io import StringIO
        from unittest.mock import Mock
        ui = prep.runpy.run_path(str(prep.ROOT / "scripts/preview-workspace.py"))
        first = dict(name="DP-1", description="Side", focused=True)
        second = dict(name="DP-2", description="Panel", focused=False, width=1920,
                      height=1080, x=-1920, y=0, activeWorkspace=dict(id=5))
        rows = [first, second]
        args = SimpleNamespace(main=None, workspace=2)
        def choose(*states):
            ui["query"] = Mock(side_effect=states)
            return prep.main_display(args, ui, {})

        with (patch("sys.stderr", new_callable=StringIO) as err,
              patch("sys.stdin.isatty", return_value=True) as tty,
              patch("builtins.input") as answer):
            with self.assertRaisesRegex(ValueError, "--main CONNECTOR"):
                choose(rows)
            err.isatty = lambda: True
            tty.return_value = False
            with self.assertRaisesRegex(ValueError, "DP-1.*Side"):
                choose(rows)
            tty.return_value = True
            self.assertEqual(choose([second, dict(first, disabled=True),
                                     dict(first, mirrorOf="DP-2")]), ("DP-2", "Panel"))
            args.main = "DP-2"
            self.assertEqual(choose(rows), ("DP-2", "Panel"))
            args.main = "missing"
            with self.assertRaises(ui["Refused"]):
                choose(rows)
            answer.assert_not_called()
            args.main = None
            answer.return_value = "2"
            self.assertEqual(choose(rows, rows[::-1]), ("DP-2", "Panel"))
            for part in ("workspace 2", "DP-2", "Panel", "1920x1080", "(-1920, 0)", "workspace 5"):
                self.assertIn(part, err.getvalue())
            with self.assertRaisesRegex(ValueError, "changed"):
                choose(rows, [first, dict(second, description="Replacement")])
            with self.assertRaises(ui["Refused"]):
                choose(rows, [first])
            for response in ("", "q", "0", "3", "x", EOFError(), KeyboardInterrupt()):
                answer.side_effect = [response]
                with self.assertRaisesRegex(ValueError, "cancelled|invalid"):
                    choose(rows)

    def test_native_diagnose_without_build_or_state(self):
        env = dict(WAYLAND_DISPLAY="wayland-0", XDG_RUNTIME_DIR="/run/user/1000",
                   STARFLUX_PREVIEW_MAIN="DP-4")
        ui = prep.runpy.run_path(str(Path(__file__).with_name("preview-workspace.py")))
        def request(args, env, *words):
            self.assertEqual(words, ("status", "--json"))
            args.parent = "STAR/WM wayland-0 55 77 88"
            return json.dumps(dict(workspaces=4, windows=[], outputs=[
                dict(name="DP-1", workspace=2), dict(name="DP-4", workspace=3)]))
        with (patch.dict(os.environ, env, clear=True),
              patch.object(os, "uname", return_value=SimpleNamespace(nodename="godvii")),
              patch.object(prep.pwd, "getpwuid", return_value=SimpleNamespace(pw_dir="/home/bstar")),
              patch.object(prep, "host_checks", return_value=dict(owned_display=lambda: True)),
              patch.object(prep.runpy, "run_path", return_value=ui),
              patch.dict(ui["query"].__globals__, request=request),
              patch.object(prep, "Launch", side_effect=AssertionError),
              patch.object(prep, "remote", side_effect=AssertionError),
              patch.object(prep, "prepare", side_effect=AssertionError),
              patch.object(subprocess, "Popen", side_effect=AssertionError),
              patch("builtins.print") as output):
            prep.workstation(["--diagnose"], bootstrap=("unused", "unused"))
            self.assertEqual(json.loads(output.call_args.args[0]),
                             dict(status="available", monitor="DP-4", workspace=2))
            del os.environ["STARFLUX_PREVIEW_MAIN"]
            with self.assertRaisesRegex(ValueError, "select --main"):
                prep.workstation(["--diagnose"])

    def test_workstation_cli(self):
        launch = prep.Launch
        self.enterContext(patch.object(prep, "Launch", lambda home, ws: launch(self.home, ws)))
        from unittest.mock import Mock
        env = dict(HYPRLAND_INSTANCE_SIGNATURE="outer", WAYLAND_DISPLAY="wayland-0",
                   XDG_RUNTIME_DIR="/run/user/1000", STARFLUX_HYPRCTL=self.a.hyprctl)
        ui = dict(query=Mock(return_value=[dict(name="DP-2")]), select_display=Mock(return_value=("DP-2", "Panel")),
                  available=Mock(), Refused=ValueError)
        host = dict(owned_display=lambda: True, render_access=lambda: True)
        command = ["python", "preview", "--", "flux-a", "eve", "/a", "flux-b", "eve", "/b"]
        with (patch.dict(os.environ, env, clear=True),
              patch.object(os, "uname", return_value=SimpleNamespace(nodename="godvii")),
              patch.object(prep.pwd, "getpwuid", return_value=SimpleNamespace(pw_dir="/home/bstar")),
              patch.object(prep, "remote", return_value=({}, "")),
              patch.object(prep, "host_checks", return_value=host),
              patch.object(prep.runpy, "run_path", return_value=ui),
              patch.object(os.path, "lexists", side_effect=lambda p: p.parent.name == "starscreen"),
              patch.object(prep, "prepare", return_value={"status": "plan"}) as prepare,
              patch("builtins.print"), patch.object(subprocess, "run") as run):
            with patch.object(prep, "prepare_ssh") as ssh:
                prep.workstation(["--prepare-ssh"])
                ssh.assert_called_once()
                prepare.assert_not_called()
                ui["query"].assert_not_called()
            rows = [dict(name="DP-1"), dict(name="DP-2")]
            with (patch.dict(ui, query=Mock(return_value=rows)),
                  patch.object(ui["select_display"], "side_effect",
                               lambda inventory, name: (name, "Panel")),
                  patch("sys.stdin.isatty", return_value=True),
                  patch("sys.stderr.isatty", return_value=True),
                  patch("builtins.input", side_effect=["q", "2"])):
                with self.assertRaisesRegex(ValueError, "cancelled"):
                    prep.workstation(["--launch"])
                ui["available"].assert_not_called()
                ui["available"].side_effect = ValueError("workspace 2 occupied")
                with self.assertRaisesRegex(ValueError, "occupied"):
                    prep.workstation(["--launch"])
                chosen = ui["available"].call_args.args[0]
                self.assertEqual((chosen.main, chosen.workspace), ("DP-2", 2))
                ui["available"].side_effect = None
                prepare.assert_not_called()
                run.assert_not_called()
            prep.workstation([])
            plan = prepare.call_args.args[0]
            self.assertFalse(plan.prepare)
            self.assertEqual(plan.trees, Path("/home/bstar/.flux-preview-trees"))
            self.assertEqual(plan.eve, Path("/home/bstar/projects/EVE/eve-convex"))
            run.assert_not_called()
            with patch.object(prep, "resume", side_effect=FileNotFoundError) as resume:
                with self.assertRaisesRegex(ValueError, "Keep the reservation"):
                    prep.workstation(["--main", "DP-2", "--reattach-private", "--local-pin", "a"*64])
                self.assertTrue(resume.call_args.args[0].reattach_private)
                run.assert_not_called()
            with self.assertRaisesRegex(ValueError, "without sharing"):
                prep.workstation(["--reattach-private", "--share"])
            prepare.return_value = {"argv": command}
            calls = []
            def execute(argv, **kwargs):
                calls.append(list(argv))
                return SimpleNamespace(returncode=0)
            run.side_effect = execute
            with self.assertRaises(SystemExit) as result:
                prep.workstation(["--main", "DP-2", "--launch"])
            self.assertEqual(result.exception.code, 0)
            # A zero exit without a verified placement event proves nothing.
            self.assertTrue((self.home / ".starflux-preview/latest").read_text().endswith("preflight failed\n"))
            self.assertTrue(prepare.call_args.args[0].prepare)
            self.assertNotIn("--launch", calls[0])
            self.assertEqual(calls[1][2:4], ["--launch", "--"])
            with patch("sys.stdin.isatty", return_value=False), self.assertRaises(ValueError):
                prep.workstation(["--launch", "--share"])
            with patch("sys.stdin.isatty", return_value=True), patch("sys.stderr.isatty", return_value=True):
                for flags in ([], ["--prepare-ssh"], ["--launch", "--workspace", "3"],
                              ["--launch", "--share"]):
                    with self.assertRaises(ValueError):
                        prep.workstation(["--share", *flags])
                with patch.object(os.path, "lexists", return_value=True), self.assertRaisesRegex(ValueError, "first creation"):
                    prep.workstation(["--launch", "--share"])
                prepare.return_value = {"argv": calls[0].copy()}
                with self.assertRaises(SystemExit):
                    prep.workstation(["--launch", "--share"])
                self.assertNotIn("--share", calls[2])
                self.assertEqual(calls[3][2:5], ["--share", "--launch", "--"])

    def test_preflight(self):
        self.a.prepare, self.a.preflight = False, True
        self.assertEqual(self.invoke()["new"], 40)
        self.assertFalse(self.calls or self.state.exists() or self.a.trees.exists())
        (self.ws / "file1").write_text("modified")
        with self.assertRaises(ValueError):
            self.invoke()

    def test_stale_source(self):
        with patch.object(prep, "digest", return_value="0" * 64), self.assertRaisesRegex(
                ValueError, "stale source pins"):
            prep.source_tools()

    def test_conflicting_modes(self):
        with (patch.object(sys, "argv", ["prep", "--preflight", "--prepare", "--eve",
                                         str(self.a.eve)]), patch("sys.stderr"),
              patch.object(prep, "prepare") as prepare, self.assertRaises(SystemExit) as error):
            prep.main()
        self.assertEqual(error.exception.code, 2)
        prepare.assert_not_called()

    def test_source_cli(self):
        argv = ["prepare-preview.py", "--eve", str(self.a.eve), "--preflight"]
        with patch.dict(os.environ, {}, clear=True), patch.object(sys, "argv", argv), patch(
                "builtins.print") as output:
            prep.main()
            result = json.loads(output.call_args.args[0])
            self.assertEqual(result["status"], "source_only_validated")
            self.assertNotIn("argv", result)
        self.assertFalse(self.calls or self.state.exists() or self.a.trees.exists())

    def test_partial_prepare_rejected(self):
        argv = ["prepare-preview.py", "--prepare", "--eve", str(self.a.eve)]
        for key in ("port", "screen", "wm", "trees", "main", "description", "hyprctl"):
            argv.extend(["--" + key, str(getattr(self.a, key))])
        env = dict(STARFLUX_REMOTE_TOOLS=json.dumps(prep.SOURCE_TOOLS),
                   STARFLUX_REMOTE_PATH=prep.source_tools()[1],
                   STARFLUX_REMOTE_SOURCE="/nix/store")
        # Simulate matching immutable source bytes and the intended workstation.
        with (patch.dict(os.environ, env, clear=True), patch.object(sys, "argv", argv),
              patch.object(os, "uname", return_value=SimpleNamespace(nodename="godvii")),
              patch.object(Path, "read_bytes", return_value=b"matching"),
              patch.object(prep, "prepare") as prepare,
              self.assertRaisesRegex(SystemExit, "wrong remote environment")):
            prep.main()
        prepare.assert_not_called()

    def test_unsafe_replacement(self):
        original = prep.run
        def modify(argv, cwd, env):
            result = original(argv, cwd, env)
            if "worktree" in argv:
                target = self.a.trees / "eve-a/workspace/flake.nix"
                target.write_text("edited")
            return result
        with patch.object(prep, "run", modify), self.assertRaises(ValueError):
            self.invoke()
        self.assertEqual((self.a.trees / "eve-a/workspace/flake.nix").read_text(), "edited")
        self.assertFalse(self.config.exists())

    def invoke(self):
        return prep.prepare(self.a, self.home, self.tools, str(Path(GIT).parent))

    def test_plan(self):
        self.a.prepare = False
        with patch.object(prep, "companions", side_effect=AssertionError):
            self.assertEqual(self.invoke()["status"], "plan")
        self.assertFalse(self.state.exists() or self.a.trees.exists())
        self.assertFalse((self.a.eve / ".git/worktrees").exists())

    def real_pair(self):
        # Keep Git registration and all writes inside the disposable fixture.
        original = Path(os.environ["EVE_CHECKOUT"])
        reviewed = prep.runpy.run_path(str(prep.ROOT / "scripts/prepare-preview.py"))
        for key in ("CHECKSUM", "BASE", "MANIFEST_SHA256", "RAW_SHA256"):
            self.enterContext(patch.object(prep, key, reviewed[key]))
        code = (original / prep.CHECKER).read_bytes()
        self.assertEqual(prep.digest(code), prep.CHECKSUM)
        raw = subprocess.check_output([sys.executable, "-IB", "-c", code, "--json"],
                                      cwd=original, stdin=subprocess.DEVNULL)
        self.assertEqual(prep.digest(raw), prep.RAW_SHA256)
        inputs = json.loads(raw)
        self.assertEqual(len(inputs), 42)
        def verify_original():
            self.assertEqual((original / prep.CHECKER).read_bytes(), code)
            self.assertEqual({k: prep.digest((original / k).read_bytes()) for k in inputs}, inputs)

        self.addCleanup(verify_original)
        self.responses = {Path(k).name: v for k, v in inputs.items()
                          if k.startswith("android/app/src/main/res/raw/")}
        self.assertEqual(len(self.responses), 13)
        oracle = original / "ios/Packages/EveKit/Sources/FeatureAstrology/Resources/free-decks.json"
        resource = "android/app/src/main/res/raw/free_decks.json"
        self.assertEqual((original / resource).read_bytes(), oracle.read_bytes())
        self.assertEqual(inputs[resource], prep.digest(oracle.read_bytes()))
        (self.a.eve / ".git/objects/info/alternates").write_text(str(original / ".git/objects") + "\n")
        self.script.write_bytes(code)
        for name in inputs:
            dest = self.a.eve / name
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes((original / name).read_bytes())
        self.a.trees = self.home / ".flux-preview-trees"
        first = self.invoke()
        self.assertEqual(first, self.invoke())
        for slot in "ab":
            tree = self.a.trees / ("eve-" + slot)
            self.assertEqual({name: prep.digest((tree / name).read_bytes()) for name in inputs}, inputs)
            self.assertFalse((tree / prep.CHECKER).exists())
            calendar = tree / "android/app/src/main/res/raw/calendar.json"
            fixture = "ios/App/PreviewFixtures/sky.getRetrogradeCalendar.json"
            self.assertEqual(calendar.read_bytes(), (tree / fixture).read_bytes())
            self.check_artwork(tree)

    def check_artwork(self, tree):
        # Check the Git checkout itself before exercising the private snapshot.
        manifest = tree / "android/artwork.sha256"
        entries = [line.split("  ") for line in manifest.read_text().splitlines()]
        self.assertEqual(len(entries), 215)
        self.assertEqual(sum("/backs/" in name for _, name in entries), 5)
        expected = {}
        for digest, name in entries:
            data = (tree / name).read_bytes()
            self.assertEqual(prep.digest(data), digest)
            expected[Path("app/src/debug/assets") / Path(name).relative_to("public")] = data
        self.assertEqual(len(expected), 215)
        snapshot = prep.runpy.run_path(str(tree / "workspace/android-transaction.py"))["inputs"]
        with tempfile.TemporaryDirectory(dir=self.home) as tmp:
            root = Path(tmp)
            snapshot(tree, root)
            self.assertEqual({p.relative_to(root): p.read_bytes() for p in root.rglob("*.webp")},
                             expected)
            art = tree / "public/decks-online/previews"
            art.rename(root / "held")
            try:
                fallback = root / "fallback"
                snapshot(tree, fallback)
                self.assertFalse(list(fallback.rglob("*.webp")))
                self.assertTrue((fallback / "app/src/main/res/raw/free_decks.json").is_file())
            finally:
                (root / "held").rename(art)
        self.assertFalse(list((tree / "android").rglob("*.webp")))

    @unittest.skipUnless(os.environ.get("EVE_CHECKOUT"), "set EVE_CHECKOUT for real resume")
    def test_real_resume(self):
        self.real_pair()
        self.resume_edited_pair(real=True)

    @unittest.skipUnless(os.environ.get("EVE_CHECKOUT"), "set EVE_CHECKOUT for real overlay replay")
    def test_android_transaction(self):
        import contextlib
        import io
        import struct

        import shutil
        run = subprocess.run
        bins = []
        for tool in ("bash", "flock", "cp", "python3"):
            path = Path(shutil.which(tool))
            self.assertTrue(path.is_relative_to("/nix/store"))
            bins.append(str(path.parent))
        bins = ":".join(bins)
        self.real_pair()
        rows = json.loads(self.config.read_bytes())["pair"]
        remote = prep.runpy.run_path(str(prep.ROOT / "scripts/remote-preflight.py"), run_name="remote")
        self.enterContext(patch("pwd.getpwuid", return_value=SimpleNamespace(pw_dir=str(self.home))))
        self.enterContext(patch("shutil.which", return_value=sys.executable))
        self.enterContext(patch.dict(os.environ, dict(
            STARFLUX_REMOTE_PATH=str(Path(sys.executable).parent), XDG_RUNTIME_DIR=str(self.home),
            DISPLAY=":99", XAUTHORITY="/host", WAYLAND_SOCKET="42",
            ANDROID_SERIAL="foreign", NIX_CONFIG="foreign"),
            clear=True))
        child = self.enterContext(patch("subprocess.run"))
        child.return_value.returncode = 0
        errors = self.enterContext(contextlib.redirect_stderr(io.StringIO()))
        self.enterContext(contextlib.redirect_stdout(io.StringIO()))

        def invoke(status, *args):
            with patch.object(sys, "argv", ["remote", *args]), self.assertRaises(SystemExit) as exc:
                remote["main"]()
            self.assertEqual(exc.exception.code, status, errors.getvalue()[-500:])

        # No host display. Model the kernel peer credentials and socket inode.
        self.enterContext(patch.object(Path, "is_socket", lambda p: p.name in ("flux-a", "flux-b")))
        peer = self.enterContext(patch("socket.socket")).return_value
        peer.getsockopt.return_value = struct.pack("3i", os.getpid(), os.getuid(), 0)
        ui = prep.runpy.run_path(str(prep.ROOT / "scripts/preview-workspace.py"))
        paths = {name: f"/nix/store/test/bin/{name}" for name in ui["PINS"].values()}
        paths["bash"] = "/nix/store/test/bin/bash"
        paths["starflux"] = sys.executable
        search = os.environ["STARFLUX_REMOTE_PATH"]
        with patch("shutil.which", side_effect=lambda name, path: paths[name]):
            outer = ui["launch_environment"](paths)
        self.assertEqual(outer["STARWM_BIN"], paths["starwm"])
        for slot, (session, _, tree) in zip("ab", rows):
            display = self.home / session
            display.touch()
            # STAR/WM preserves HOME and runtime and supplies a relative socket.
            os.environ.clear()
            os.environ.update(outer, WAYLAND_DISPLAY=display.name, STARFLUX_REMOTE_PATH=search,
                              EVE_ANDROID_LICENSE_ACCEPTED="1")
            self.assertNotIn("XAUTHORITY", os.environ)
            child.return_value.stdout = (prep.ROOT / "docs/agent-skill.md").read_bytes()
            invoke(0, "--desktop-start", "--session", session)
            desktop = child.call_args.kwargs["env"]
            self.assertEqual(desktop["HOME"], str(self.state / session / "home"))
            self.assertEqual(desktop["XDG_RUNTIME_DIR"], str(self.state / session / "run"))
            self.assertEqual(desktop["WAYLAND_DISPLAY"], str(display))
            self.assertFalse({"DISPLAY", "XAUTHORITY", "WAYLAND_SOCKET",
                              "EVE_ANDROID_LICENSE_ACCEPTED"} & desktop.keys())
            child.reset_mock()
            os.environ.clear()
            os.environ.update(desktop, STARFLUX_REMOTE_PATH=search, DISPLAY=":99",
                              XAUTHORITY="/foreign", WAYLAND_SOCKET="42",
                              ANDROID_SERIAL="foreign", NIX_CONFIG="foreign")
            invoke(2, "--android", "preview")
            for value in ("", "true", "0"):
                os.environ["EVE_ANDROID_LICENSE_ACCEPTED"] = value
                invoke(2, "--android", "preview")
            os.environ["EVE_ANDROID_LICENSE_ACCEPTED"] = "1"
            invoke(2, "--android", "preview", "extra")
            invoke(2, "--android", "preview")  # actual peer is Python, not STAR/WM
            with patch.dict(os.environ, WAYLAND_DISPLAY=str(self.home / "outer")):
                invoke(2, "--android", "preview")
            child.assert_not_called()
            read, resolve = Path.read_bytes, Path.resolve
            proc = Path("/proc") / str(os.getpid())
            argv = b"starwm\0wayland\0--port\0--\0starport\0--start-starflux-session\0" + session.encode()
            executable = Path(outer["STARWM_BIN"])
            if slot == "a":
                executable = executable.with_name(".starwm-wrapped")
            with (patch.object(Path, "read_bytes", lambda p: argv if p == proc / "cmdline" else read(p)),
                  patch.object(Path, "resolve", lambda p: executable if p == proc / "exe" else resolve(p))):
                saved = display.with_suffix(".saved")
                display.rename(saved)
                display.touch()
                peer.reset_mock()
                invoke(2, "--android", "preview")
                peer.connect.assert_not_called()
                child.assert_not_called()
                saved.replace(display)
                transaction = Path(tree) / "workspace/android-transaction.py"
                code = transaction.read_bytes()
                transaction.write_bytes(b"raise AssertionError('must never execute')")
                invoke(2, "--android", "preview")
                child.assert_not_called()
                transaction.write_bytes(code)
                ready = dict(status="foreground", pid=42, activity="com.mysticaleve.fixture/.MainActivity",
                             serial="emulator-5560" if slot == "a" else "emulator-5562")
                child.return_value.stdout = json.dumps(ready).encode()
                for name in ("artwork.sha256", "check.nix",
                             *(f"app/src/main/res/raw/{f}" for f in self.responses)):
                    resource = Path(tree) / "android" / name
                    original = resource.read_bytes()
                    resource.write_bytes(original + b" ")
                    invoke(2, "--android", "preview")
                    child.assert_not_called()
                    resource.write_bytes(original)
                source = Path(tree) / "android/app/src/main/java/com/mysticaleve/fixture/Decks.kt"
                for filename in ("Decks.kt", "Edition.kt", "Reviews.kt"):
                    kotlin = source.with_name(filename)
                    kotlin.write_bytes(kotlin.read_bytes() + b"\n// edit")
                source.with_name("Added.kt").write_text("// added")
                sibling = Path(rows[1 if slot == "a" else 0][2]) / "android/app/build.gradle.kts"
                before = sibling.read_bytes()
                sibling.write_bytes(b"changed")
                for action in ("update", "unit", "logs"):
                    invoke(2, "--android", action)  # no graphical parent
                child.assert_not_called()
                invoke(0, "--android", "preview")
                sibling.write_bytes(before)
                child.reset_mock()
                for action in ("instrument", "cold"):
                    with patch.dict(os.environ, EVE_ANDROID_LICENSE_ACCEPTED=""):
                        invoke(2, "--android", action)
                    invoke(2, "--android", action, "extra")
                child.assert_not_called()
                for action in ("run", "instrument", "cold"):
                    invoke(0, "--android", action)
                    self.assertEqual(child.call_args.args[0][-1], action)
                child.reset_mock()
                extra = Path(tree) / "workspace/extra.nix"
                extra.touch()
                invoke(2, "--android", "stop")
                extra.unlink()
                extra.symlink_to(Path(tree) / "android")
                invoke(2, "--android", "update")
                extra.unlink()
                with patch.dict(os.environ, EVE_ANDROID_LICENSE_ACCEPTED=""):
                    invoke(2, "--android", "update")
                with patch.dict(os.environ, HOME=str(self.state / ("flux-b" if slot == "a" else "flux-a") / "home")):
                    invoke(2, "--android", "update")
                control = Path(tree) / "android/app/build.gradle.kts"
                saved_control = control.read_bytes()
                control.write_bytes(b"unauthorized")
                for action in ("update", "preview", "run", "unit", "logs", "instrument", "cold"):
                    invoke(2, "--android", action)
                child.assert_not_called()
                control.write_bytes(saved_control)
                for rc, output in ((1, prep.MANIFEST_SHA256 + "\n"), (0, prep.MANIFEST_SHA256),
                                   (0, prep.MANIFEST_SHA256 + "\n\n")):
                    with patch.dict(remote["preview_binding"].__globals__,
                                    run_checker=lambda *a, **kw: SimpleNamespace(returncode=rc, stdout=output.encode())):
                        invoke(2, "--android", "update")
                child.assert_not_called()
                invoke(0, "--android", "preview")
                command, = child.call_args.args
                options = child.call_args.kwargs
                self.assertEqual(command, [sys.executable, "run", "--offline", "--impure",
                    "--no-update-lock-file", "--option", "builders", "", "--option", "max-jobs", "0",
                    f"path:./workspace#android-{slot}", "--", "preview"])
                self.assertEqual(options["cwd"], tree)
                self.assertEqual(options["stdin"], subprocess.DEVNULL)
                env = options["env"]
                peer.connect.assert_called_with(str(display))
                self.assertEqual(env["XDG_RUNTIME_DIR"], desktop["XDG_RUNTIME_DIR"])
                self.assertEqual(env["HOME"], desktop["HOME"])
                self.assertEqual(env["WAYLAND_DISPLAY"], str(display))
                self.assertEqual(env["EVE_ANDROID_LICENSE_ACCEPTED"], "1")
                self.assertFalse({"ANDROID_SERIAL", "DISPLAY", "XAUTHORITY", "WAYLAND_SOCKET"} & env.keys())
                self.assertNotEqual(env["NIX_CONFIG"], "foreign")
                for bad in (b"", b"{}", json.dumps(dict(ready, serial="foreign")).encode()):
                    child.return_value.stdout = bad
                    invoke(2, "--android", "preview")
                child.return_value.stdout = b""
                child.return_value.returncode = 23
                invoke(23, "--android", "preview")
                child.return_value.returncode = 0

                try:
                    self.lifecycle(Path(tree), slot, invoke, child, run, bins)
                finally:
                    child.side_effect = None

    def lifecycle(self, tree, slot, invoke, child, run, bins):
        # Replace Nix evaluation, SDK tools and the device workload only.
        # The dispatcher, shell locks, fork, supervision and stop are real.
        import time
        tools = self.home / ("tools-" + slot)
        tools.mkdir()
        sdk = tools / "fixture/libexec/android-sdk"
        for name in ("platforms/android-35/android.jar",
                     "system-images/android-35/google_apis/x86_64/system.img"):
            file = sdk / name
            file.parent.mkdir(parents=True, exist_ok=True)
            file.touch()
        for file in [tools / name for name in ("java", "gradle", "adb", "emulator")] + [
                sdk / "platform-tools/adb", sdk / "build-tools/35.0.0/aapt2"]:
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text(f"#!{sys.executable} -I\n")
            file.chmod(0o700)
        with (sdk / "build-tools/35.0.0/aapt2").open("a") as aapt:
            aapt.write(r"""
print("package: name=" + chr(39) + "com.mysticaleve.fixture" + chr(39))
print("launchable-activity: name=" + chr(39) + "com.mysticaleve.fixture.MainActivity" + chr(39))
print("application-debuggable")
""")
        with (tools / "gradle").open("a") as gradle:
            gradle.write(f"\nresponses = {self.responses!r}\n")
            gradle.write(r"""
from pathlib import Path
import sys
if sys.argv[-1] in (":app:testDebugUnitTest", ":app:assembleDebug"):
    assert "--offline" in sys.argv
    project = Path(sys.argv[sys.argv.index("-p") + 1])
    import hashlib
    debug = project / "app/src/debug/assets"
    images = list(project.rglob("*.webp"))
    assert len(images) == 215 and all(img.is_relative_to(debug) for img in images)
    assert sum(img.parent.name == "backs" for img in images) == 5
    raw = project / "app/src/main/res/raw"
    assert {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in raw.iterdir()} == responses
    for name in ("Decks.kt", "Edition.kt", "Reviews.kt"):
        assert (project / "app/src/main/java/com/mysticaleve/fixture" / name).read_bytes().endswith(b"\n// edit")
    assert any(f.read_text() == "// added" for f in project.rglob("Added.kt"))
    if Path("fail-build").exists():
        print("Added.kt:7:3: Unresolved reference private")
        sys.exit(17)
    if sys.argv[-1] == ":app:assembleDebug":
        apk = project / "app/build/outputs/apk/debug/app-debug.apk"
        apk.parent.mkdir(parents=True)
        apk.write_bytes(b"fixture")
""")
        driver = tools / "fixture.py"
        driver.write_text(r"""
import json, os, runpy, sys
from pathlib import Path
p = runpy.run_path("workspace/android-transaction.py")
vm = p["Preview"](*sys.argv[1:4])
if sys.argv[4:] in (["update"], ["unit"], ["logs"]):
    # The outer dispatcher already checked the mocked desktop in the parent.
    p["control"](vm, sys.argv[4])
    sys.exit()
if sys.argv[4:] == ["snapshot"]:
    sys.argv = ["workspace/android-transaction.py", *sys.argv[1:]]
    runpy.run_path(sys.argv[0], run_name="__main__")
    sys.exit()
if sys.argv[4:] == ["verify-build"]:
    (vm.root / "verified").touch()
    sys.exit()
assert len(sys.argv) == 4
def execute():
    assert (vm.root / "verified").exists()
    vm.directory = Path(p["tempfile"].mkdtemp(dir=vm.root))
    vm.marker.write_text(str(vm.directory) + "\n")
    for name in ("Xwayland", "adb", "emulator"):
        if name == "emulator" and Path("early").exists():
            raise RuntimeError("before emulator")
        script = ("import ctypes,signal,time,os;"
                  "assert ctypes.CDLL(None).prctl(1,signal.SIGTERM,0,0,0)==0;"
                  "assert os.getppid()==%d;time.sleep(25)" % os.getpid())
        vm.vm = vm.spawn(name, [sys.executable, "-IB", "-c", script])
        with vm.marker.open("a") as out:
            print(vm.vm.pid, file=out)
    if Path("late").exists():
        raise RuntimeError("after emulator")
    print(json.dumps(dict(status="foreground", activity="com.mysticaleve.fixture/.MainActivity",
                          serial=vm.serial, pid=vm.vm.pid)))
def device(end, *args):
    if "pidof" in args:
        return "112"
    if "logcat" in args:
        assert "--pid=112" in args and "--uid=10123" in args and "-d" in args
        return "W/Secret(112): hidden\n" * 70 + "E/EveFixture(112): private\nF/Foreign(113): body"
    return "package:com.mysticaleve.fixture uid:10123"
vm.device = device
vm.target = lambda end: True
# Keep the actual update, build and log filtering code behind simulated peers.
import contextlib
vm.transport = "fixture"
vm.display = os.environ["EVE_DISPLAY"]
vm.update.__globals__.update(binding=lambda slot: vm.display,
                             compositor=lambda display, slot: contextlib.nullcontext())
def install():
    assert vm.vm.poll() is None
    return json.dumps(dict(status="foreground", activity="com.mysticaleve.fixture/.MainActivity",
                           serial=vm.serial, pid=vm.vm.pid))
vm.install = install
vm.execute = execute
p["launch"](vm)
""")
        server, port = ("5041", "5560") if slot == "a" else ("5042", "5562")
        root = tree / "android/.local" / slot
        marker = root / "preview.started"

        results = {}

        def dispatch(command, *, cwd, env, stdin, **kwargs):
            action = command[-1]
            self.assertEqual(command[-3:], [f"path:./workspace#android-{slot}", "--", action])
            self.assertEqual(env["EVE_ANDROID_LICENSE_ACCEPTED"], "1")
            self.assertEqual(stdin, subprocess.DEVNULL)
            offline = action in ("state", "preview", "update", "unit", "logs", "stop")
            self.assertEqual(command[2:-3], (["--offline"] if offline else []) +
                             ["--impure", "--no-update-lock-file"] +
                             (["--option", "builders", "", "--option", "max-jobs", "0"] if offline else []))
            preview = driver if action != "stop" else tree / "workspace/android-transaction.py"
            result = run(["bash", "workspace/android-session.sh", slot, server, port, sdk, action],
                         cwd=cwd, env=dict(PATH=f"{tools}:{bins}", EVE_PREVIEW=str(preview),
                                           EVE_FLUX_HOME=env["HOME"], EVE_DISPLAY=env["WAYLAND_DISPLAY"]),
                         stdin=stdin, capture_output=True, timeout=8)
            results[action] = result
            if result.returncode:
                print(result.stderr.decode(), file=sys.stderr)
            return result

        child.side_effect = dispatch
        for action in ("versions", "provision", "state"):
            invoke(0, "--android", action)
        self.assertTrue((root / "verified").exists())

        def pids():
            return [Path("/proc") / pid for pid in marker.read_text().splitlines()[1:]]

        for mode in ("success", "success", "late", "early"):
            flag = tree / mode
            flag.touch()
            invoke(int(mode != "success"), "--android", "preview")
            processes = pids()
            if mode == "early":
                self.assertEqual(len(processes), 2)
                self.assertFalse(any(p.exists() for p in processes))
                break
            try:
                if mode == "success":
                    inode = marker.stat().st_ino
                    lock = os.open(tree, os.O_RDONLY | os.O_DIRECTORY)
                    try:
                        prep.fcntl.flock(lock, prep.fcntl.LOCK_EX)
                        child.reset_mock()
                        for action in ("unit", "logs", "update", "stop"):
                            invoke(2, "--android", action)
                        child.assert_not_called()
                    finally:
                        os.close(lock)
                    manual_marker = root / "manual.started"
                    manual_marker.touch()
                    invoke(2, "--android", "unit")
                    manual_marker.unlink()
                    child.assert_not_called()
                    for action in ("unit", "logs"):
                        with patch.dict(os.environ, EVE_ANDROID_LICENSE_ACCEPTED=""):
                            invoke(2, "--android", action)
                        invoke(2, "--android", action, "extra")
                        invoke(0, "--android", action)
                    self.assertEqual(json.loads(results["unit"].stdout)["status"], "passed")
                    self.assertEqual(json.loads(results["logs"].stdout)["events"],
                                     [["W", "other"]] * 63 + [["E", "EveFixture"]])
                    for manual in ("instrument", "cold"):
                        invoke(1, "--android", manual)
                        self.assertIn(b"Preview reserved", results[manual].stderr)
                    failure = tree / "fail-build"
                    failure.touch()
                    for action in ("update", "unit"):
                        child.reset_mock()
                        invoke(17, "--android", action)
                        child.assert_called_once()
                        self.assertNotIn("stderr", child.call_args.kwargs)
                        data = json.loads(results[action].stderr)
                        self.assertEqual((data["status"], data["action"], data["exitCode"]),
                                         ("failed", action, 17))
                        self.assertEqual(data["stage"], action + " build")
                        self.assertEqual(Path(data["log"]), Path(data["build"]) / "gradle.log")
                        self.assertTrue(Path(data["log"]).is_file())
                        self.assertTrue(any(json.loads(f.read_bytes()) == data
                                            for f in root.glob(action + ".*/result")))
                        self.assertIn("Added.kt:7:3", data["diagnostics"][0])
                        self.assertNotIn("private", data["diagnostics"][0])
                    failure.unlink()
                    invoke(0, "--android", "update")
                    self.assertEqual(marker.stat().st_ino, inode)
                    self.assertTrue(any(json.loads(result.read_text())["pid"] == int(processes[-1].name)
                                        for result in root.glob("update.*/result")))
                time.sleep(0.2)
                states = [(p / "stat").read_text().rsplit(")", 1)[1].split() for p in processes]
                self.assertEqual(len(states), 3)
                self.assertTrue(all(s[0] not in ("Z", "X") for s in states))
                self.assertEqual(len({s[1] for s in states}), 1)
                self.assertNotEqual(states[0][1], "1")
            finally:
                invalid = tree / "android/app/src/main/java/invalid.txt"
                invalid.touch()
                with patch.dict(os.environ, WAYLAND_DISPLAY="missing"):
                    invoke(0, "--android", "stop")
                invalid.unlink()
            self.assertFalse(marker.exists())
            self.assertFalse(any(p.exists() for p in processes))
            flag.unlink()
        for action in ("update", "unit", "logs"):
            invoke(2, "--android", action)
        stale = marker.read_bytes()
        invoke(1, "--android", "stop")
        self.assertEqual(marker.read_bytes(), stale)

    def test_named_desktop_peer(self):
        wm = self.home / "starwm/bin/starwm"
        proc = Path("/proc") / "123"
        resolve = Path.resolve
        with (patch.object(prep.socket, "socket") as factory,
              patch.object(Path, "resolve", lambda p, **kw: wm if p == proc / "exe" else resolve(p, **kw)),
              patch.object(Path, "read_bytes") as read):
            peer = factory.return_value.__enter__.return_value
            peer.getsockopt.return_value = prep.struct.pack("3i", 123, os.getuid(), 0)
            read.return_value = b"starwm\0wayland\0--port\0--\0starport\0--start-starflux-session\0flux-a\0"
            prep.named_peer("/fake/display", wm, "flux-a")
            with self.assertRaisesRegex(ValueError, "wrong named"):
                prep.named_peer("/fake/display", wm, "flux-b")
            good = read.return_value
            read.return_value = good.replace(b"starport", b"other")
            with self.assertRaisesRegex(ValueError, "wrong named"):
                prep.named_peer("/fake/display", wm, "flux-a")
            read.return_value = good
            peer.getsockopt.return_value = prep.struct.pack("3i", 123, os.getuid() + 1, 0)
            with self.assertRaisesRegex(ValueError, "wrong named"):
                prep.named_peer("/fake/display", wm, "flux-a")

    def test_shared_output_links(self):
        self.a.share = True
        (self.home / ".flux-ssh").mkdir(mode=0o700)
        self.a.trees = self.home / ".flux-preview-trees"
        for count in (1, 2):
            self.invoke()
            roots = list(self.home.glob(".flux-preview-roots-*"))
            self.assertEqual(len(roots), count)
            for root in roots:
                prep.private(root, 0o700)
                for name in ("starport", "starwm", "starscreen"):
                    self.assertEqual((root / name).readlink(), self.home / name)

    def test_resume_edited_pair(self):
        self.invoke()
        self.resume_edited_pair(real=False)

    def resume_edited_pair(self, real):
        a = self.a
        a.workspace = 2
        ui = prep.runpy.run_path(str(prep.ROOT / "scripts/preview-workspace.py"))
        (self.state / ".preview-home").mkdir(mode=0o700)
        marker = self.state / ".preview-started"
        receipt = self.state / ".preview-viewer"
        port = str(self.home / "starport/bin/starport")
        target = self.home / "package/bin/starport"
        target.parent.mkdir(parents=True)
        Path(port).rename(target)
        Path(port).symlink_to(target)
        wrapped = target.with_name(".starport-wrapped")
        wrapped.touch(mode=0o700)
        decoy = Path(port).with_name(".starport-wrapped")
        decoy.touch(mode=0o700)
        self.assertTrue(ui["port_executable"](port, str(target)))
        self.assertFalse(ui["port_executable"](port, str(decoy)))
        boot = Path("/proc/sys/kernel/random/boot_id").read_text().strip()
        record = dict(status="viewer-placed", pid=os.getpid(), monitor=a.main, workspace=2,
                      address="0x12", identity=[boot, "12", str(wrapped)])
        edited = {}
        for slot in "ab":
            ws = a.trees / ("eve-" + slot) / "workspace"
            source = (ws.parent / "android/app/src/main/java/com/mysticaleve/fixture/Reviews.kt"
                      if real else ws / "Main.kt")
            for path in (source, source.with_name("Added.kt")):
                name = path.name
                path.write_text("local " + slot + name)
                edited[path] = (path.stat().st_ino, path.read_bytes())

        with self.assertRaises(ValueError):
            self.invoke()
        marker.write_text("flux-a\n")
        receipt.write_text(json.dumps(record))

        def reconnect():
            return prep.resume(a, self.home, self.tools, str(Path(GIT).parent), ui, {})

        from unittest.mock import Mock
        focus, attach = Mock(), Mock()
        # Exercise the actual focus and attach argv paths against a fake compositor.
        a.launch = True
        progress = []
        a.progress = progress.append
        monitor = dict(id=4, focused=True)
        client = dict(pid=os.getpid(), mapped=True, hidden=False, monitor=4,
                      workspace=dict(id=2), title="STAR/PORT", initialTitle="",
                      initialClass="", **{"class": "starport"})
        dispatch, spawn = Mock(), Mock()
        spawn.return_value.pid = os.getpid()
        spawn.return_value.poll.return_value = None
        focus.side_effect = ui["focus_existing"]
        attach.side_effect = ui["preview"]
        self.enterContext(patch.dict(ui["preview"].__globals__,
            identity=lambda pid: [boot, "12", str(wrapped)], dispatch=dispatch,
            snapshot=lambda *_: (monitor, True, 1, {"0x12": client}),
            available=lambda *_: (monitor, True, {}), launch_environment=lambda paths: {},
            subprocess=SimpleNamespace(Popen=spawn, DEVNULL=subprocess.DEVNULL)))
        self.enterContext(patch.dict(ui["host"], store_binary=lambda *args: None,
            probe=lambda argv: Path(__file__).with_name("starport-current-help.txt").read_bytes(),
            validate=lambda *args, **kw: dict(desktop_preflight_passed=True,
                android_prerequisites_passed=False, checks={}, paths=dict(starport=port))))
        self.enterContext(patch.dict(os.environ, HYPRLAND_INSTANCE_SIGNATURE="fixture"))
        self.enterContext(patch.object(prep, "projects"))
        self.enterContext(patch.object(prep, "companions", return_value={"starwm": "/test/starwm", "starport": port}))
        if real:
            (self.home / ".flux-ssh").mkdir()
            outputs = dict(starwm="/test/starwm", starport=port, starscreen="/test/starscreen")
            a.local_pin = prep.save_local(self.home, json.loads(self.config.read_bytes())["pair"],
                                          outputs, prep.REPLACE)
            self.enterContext(patch.object(prep, "shared_launcher"))
        self.enterContext(patch.object(prep, "publish", side_effect=AssertionError))
        self.enterContext(patch.dict(ui, focus_existing=focus, preview=attach,
                                     available=Mock(return_value=(None, True, {}))))
        marker.write_text("shared flux-a\n")
        with self.assertRaisesRegex(ValueError, "shared reservations"):
            reconnect()
        a.reattach_private = True
        with patch.object(prep, "local_pair", return_value=sum(json.loads(self.config.read_bytes())["pair"], [])), self.assertRaisesRegex(ValueError, "detach"):
            reconnect()
        focus.assert_not_called()
        attach.assert_not_called()
        marker.write_text("flux-a\n")
        with self.assertRaisesRegex(ValueError, "wrong reservation"):
            reconnect()
        a.reattach_private = False
        reconnect()
        self.assertEqual(progress, ["verified"])
        focus.assert_called_once_with(a, {}, record)
        dispatch.assert_called_once_with(a, {}, "focuswindow", "address:0x12")
        spawn.assert_not_called()
        attach.assert_not_called()
        if real:
            self.enterContext(patch.object(prep, "companions", side_effect=AssertionError))
            marker.write_text("shared flux-a\n")
            a.reattach_private = True
        record["pid"] = 2147483647
        receipt.write_text(json.dumps(dict(record, identity=[boot, "12", str(decoy)])))
        with self.assertRaisesRegex(ValueError, "executable"):
            reconnect()
        attach.assert_not_called()
        receipt.write_text(json.dumps(record))
        with self.assertRaises(FileNotFoundError):
            reconnect()
        attach.assert_not_called()
        plans = prep.host_checks()["launcher"]["make_plans"](a, self.state, a.session, {}, "")
        pair = [{k: plan[k] for k in ("host", "session", "project", "cwd", "state")}
                for plan in plans]
        root = self.state / "flux-a"
        root.mkdir()
        for directory in plans[0]["env"].values():
            Path(directory).mkdir()
        display = self.home / "fake-display"
        display.touch()
        binding = root / "desktop.json"
        data = dict(pair=pair, display=str(display), inode=display.stat().st_ino)
        binding.write_text(json.dumps(data))
        with (patch.object(prep.stat, "S_ISSOCK", return_value=True),
              patch.object(prep, "named_peer") as peer, binding.open() as held):
            with self.assertRaisesRegex(ValueError, "no longer running"):
                reconnect()
            prep.fcntl.flock(held, prep.fcntl.LOCK_EX)
            binding.write_text(json.dumps(dict(data, inode=0)))
            with self.assertRaisesRegex(ValueError, "binding mismatch"):
                reconnect()
            binding.write_text(json.dumps(dict(data, pair=pair[::-1])))
            with self.assertRaisesRegex(ValueError, "binding mismatch"):
                reconnect()
            binding.write_text(json.dumps(data))
            peer.assert_not_called()
            with patch.object(os, "uname", return_value=SimpleNamespace(nodename="godvii")):
                reconnect()
            peer.assert_called_once_with(display, "/test/starwm", "flux-a")
            attach.assert_called_once()
            spawn.assert_called_once()
            self.assertEqual(spawn.call_args.args[0], [port, "desktop", "--session", "flux-a", "--attach-only"])
            self.assertTrue(a.attach)
            self.assertEqual(a.session, "flux-a")
            for path in (self.config, a.trees / ".preview-receipt", ws / "flake.lock",
                         a.trees / "eve-a/workspace/flake.nix"):
                original = path.read_bytes()
                path.write_bytes(b"tampered")
                with self.assertRaises(ValueError):
                    reconnect()
                path.write_bytes(original)
            attach.assert_called_once()
        self.assertEqual(marker.read_text(), "shared flux-a\n" if real else "flux-a\n")
        for path, saved in edited.items():
            self.assertEqual((path.stat().st_ino, path.read_bytes()), saved)

    def test_first_and_reuse(self):
        before = self.script.read_bytes()
        result = self.invoke()
        self.assertNotIn("--launch", result["argv"])
        self.assertEqual(result["workspace"], 2)
        mapping = json.loads(self.config.read_bytes())
        self.assertEqual(result["argv"][-6:], sum(mapping["pair"], []))
        prep.private(self.state, 0o700)
        prep.private(self.config, 0o600)
        inode = self.config.stat().st_ino
        self.assertEqual(self.invoke(), result)
        self.assertEqual(inode, self.config.stat().st_ino)
        for _, _, directory in mapping["pair"]:
            tree = Path(directory)
            self.assertFalse((tree / prep.CHECKER).exists())
            self.assertEqual({n: prep.digest((tree / n).read_bytes()) for n in self.expected},
                             self.expected)
        self.assertEqual(before, self.script.read_bytes())
        left, right = [Path(row[2]) / "workspace/flake.nix" for row in mapping["pair"]]
        left.write_text("user edit")
        self.assertEqual(right.read_text(), "{}")
        self.assertEqual((self.ws / "flake.nix").read_text(), "{}")
        with self.assertRaises(ValueError):
            self.invoke()
        self.assertEqual(left.read_text(), "user edit")

    def test_retry(self):
        original = prep.publish
        def interrupt(path, *args):
            if "eve-b" in path.parts:
                raise KeyboardInterrupt
            original(path, *args)
        with patch.object(prep, "publish", interrupt):
            with self.assertRaises(KeyboardInterrupt):
                self.invoke()
        self.assertFalse(self.config.exists())
        self.assertEqual(self.invoke()["status"], "prepared")

    def test_unapproved_manifest(self):
        with patch.object(prep, "MANIFEST_SHA256", "0" * 64), self.assertRaisesRegex(
                ValueError, "unapproved pilot manifest"):
            self.invoke()
        self.assertFalse(self.calls or self.state.exists())

    def test_manifest_contract(self):
        for value in (list(self.expected), {**self.expected, "extra": "0" * 64},
                      {**self.expected, "workspace/file1": "A" * 64},
                      {**self.expected, "workspace/file1": "0" * 64}):
            self.install_checker(f"import sys; print({json.dumps(value)!r} if sys.argv[1] "
                                 f"== '--json' else {chr(10).join(self.expected)!r})")
            raw = (json.dumps(value) + "\n").encode()
            with patch.object(prep, "RAW_SHA256", prep.digest(raw)), self.assertRaises(ValueError):
                self.invoke()
        self.assertFalse(self.calls or self.state.exists())

    def test_raw_pin(self):
        with patch.object(prep, "RAW_SHA256", "0" * 64), self.assertRaisesRegex(ValueError, "raw manifest"):
            self.invoke()

    def test_wrong_base(self):
        with patch.object(prep, "BASE", "0" * 40), self.assertRaises(subprocess.CalledProcessError):
            self.invoke()
        self.assertFalse(self.calls or (self.a.eve / ".git/worktrees").exists())

    def test_linked_target(self):
        self.invoke()
        target = self.a.trees / "eve-a/workspace/flake.lock"
        target.unlink()
        target.symlink_to(self.ws / "flake.lock")
        with self.assertRaises(ValueError):
            self.invoke()
        self.assertTrue(target.is_symlink())

    def test_manifest(self):
        for code in ('print("../escape")', 'print("workspace/flake.lock")', 'raise SystemExit(1)'):
            self.install_checker(code)
            with self.assertRaises((ValueError, subprocess.CalledProcessError)):
                self.invoke()
        self.assertFalse(self.calls or self.state.exists())

    def test_changed(self):
        original = prep.companions
        def change(*args):
            outputs = original(*args)
            (self.ws / "flake.nix").write_text("change")
            return outputs
        with patch.object(prep, "companions", change), self.assertRaises(ValueError):
            self.invoke()
        self.assertFalse(self.state.exists())

    def test_symlink(self):
        self.script.unlink()
        self.script.symlink_to(self.ws / "flake.lock")
        with self.assertRaises(ValueError):
            self.invoke()

    def test_stale_output(self):
        (self.home / "starwm/bin/starwm").rename(self.home / "wm-old")
        with self.assertRaises(ValueError):
            self.invoke()
        self.assertFalse(self.state.exists())

    def test_overlap(self):
        self.a.trees = self.a.eve / "bad"
        with self.assertRaises(ValueError):
            self.invoke()

    def test_existing(self):
        self.state.mkdir()
        (self.state / "flux-a").mkdir()
        with self.assertRaises(ValueError):
            self.invoke()
        self.assertFalse(self.a.trees.exists())

    def test_registration(self):
        self.invoke()
        link = self.a.trees / "eve-b/.git"
        link.write_bytes((self.a.trees / "eve-a/.git").read_bytes())
        with self.assertRaises(ValueError):
            self.invoke()

    def test_sensitive_or_duplicate(self):
        for raw in ('{"a":1,"a":2}', '{"workspace/local.properties":"x"}'):
            with self.assertRaises(ValueError):
                json.loads(raw, object_pairs_hook=prep.reviewed)

    def test_parser(self):
        argv = self.invoke()["argv"]
        preview = prep.runpy.run_path(argv[3])
        def inspect(args, report):
            self.assertFalse(args.launch)
            self.assertEqual(args.main, self.a.main)
            self.assertEqual(args.host, "godvii")
            self.assertEqual(args.session, "flux-a")
            self.assertEqual(args.starwm, str(self.home / "starwm/bin/starwm"))
        with patch.object(sys, "argv", argv[3:]), patch.dict(
                preview["main"].__globals__, preview=inspect), patch("builtins.print"):
            self.assertEqual(preview["main"](), 0)

    def test_previous_manifest_preserves_work_and_mapping(self):
        self.invoke()
        marker = self.a.trees / ".preview-receipt"
        receipt = json.loads(marker.read_bytes())
        receipt[2] = "ac21abee6e8bb58c4eee26c6a348b14de17ed743e02c4ef0a48f2be83be430c0"
        marker.write_text(json.dumps(receipt))
        asset = self.a.trees / "eve-a/workspace/flake.nix"
        asset.write_text("user edit")
        before = [path.read_bytes() for path in (marker, asset, self.config)]
        self.calls.clear()
        with self.assertRaisesRegex(ValueError, "foreign trees"):
            self.invoke()
        self.assertFalse(self.calls)
        self.assertEqual(before, [path.read_bytes() for path in (marker, asset, self.config)])

    def test_mapping(self):
        self.invoke()
        self.config.chmod(0o644)
        with self.assertRaises(ValueError):
            self.invoke()
        self.config.chmod(0o600)
        self.config.write_text("{}")
        with self.assertRaises(ValueError):
            self.invoke()
        self.assertEqual(self.config.read_text(), "{}")


if __name__ == "__main__":
    unittest.main()
