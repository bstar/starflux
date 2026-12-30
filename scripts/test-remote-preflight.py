"""Offline CLI integration with pinned Python stand-ins for Kitty and FLUX."""
import contextlib
import io
import json
import os
from pathlib import Path
import runpy
import select
import time
import errno
from types import SimpleNamespace
import socket
import sys
import tempfile
import unittest
from unittest.mock import Mock, patch

SCRIPT = Path(__file__).with_name("remote-preflight.py").resolve()


class PairFixture(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.base = Path(tmp.name).resolve()
        self.state = self.base / "state"
        self.a = self.base / "a $(exit 42); '"
        self.b = self.base / "b"
        for directory in (self.state, self.a, self.b):
            directory.mkdir(mode=0o700)
        self.args = ["--host", "playtronics", "--state", str(self.state),
                     "one", "eve", str(self.a), "two", "eve", str(self.b)]
        self.prepare_displays()
        self.log = self.base / "log"
        self.fake("nvim", """import os
print(os.getcwd())
""")
        self.fake("kitty", """import os, sys
assert sys.argv[1:3] == ["-o", "linux_display_server=wayland"]
os.execv(sys.argv[3], sys.argv[3:])
""")
        skill = SCRIPT.parents[1] / "docs/agent-skill.md"
        self.fake("starflux", f"""import json, os, sys
if sys.argv[1:] == ["agent", "skill"]:
    sys.stdout.buffer.write(open({str(skill)!r}, "rb").read())
else:
    import subprocess
    assert subprocess.check_output([os.environ["EDITOR"]], text=True).rstrip() == os.getcwd()
    with open({str(self.log)!r}, "a") as out:
        print(json.dumps([sys.argv[1:], os.getcwd(), dict(os.environ)]), file=out)
""")

    def fake(self, name, code):
        path = self.base / name
        path.write_text(f"#!{sys.executable}\n" + code)
        path.chmod(0o700)

    def invoke(self, *flags, display="one", status=0):
        def which(name, path):
            if name == "claude":
                return None
            return str(self.base / name) if name in ("kitty", "starflux", "nvim", "nix") else sys.executable

        resolve = Path.resolve

        def resolved(path):
            # Only bypass store provenance for the fixture executables.
            if path in (self.base / "kitty", self.base / "starflux", self.base / "nvim", self.base / "nix"):
                return Path(sys.executable)
            return resolve(path)

        out = io.StringIO()
        err = io.StringIO()
        env = dict(EDITOR="secret", VISUAL="secret", API_TOKEN="secret", SSH_AUTH_SOCK="secret", XDG_CONFIG_HOME="secret",
                   STARSCREEN_PORT_PATH="/stale", STARFLUX_REMOTE_PATH=str(Path(sys.executable).parent),
                   XDG_RUNTIME_DIR=str(self.base), WAYLAND_DISPLAY=display)
        with (patch.dict(os.environ, env), patch.object(sys, "argv", [str(SCRIPT), *flags, *self.args]),
              patch("shutil.which", which), patch.object(Path, "resolve", resolved),
              contextlib.redirect_stdout(out), contextlib.redirect_stderr(err)):
            try:
                runpy.run_path(str(SCRIPT))
            except SystemExit as exc:
                self.assertEqual(exc.code or 0, status, err.getvalue())
            else:
                self.assertEqual(status, 0)
        return json.loads(out.getvalue()) if out.getvalue() else None

    def simulate_displays(self):
        displays = {self.base / name for name in ("one", "two")}
        for display in displays:
            display.touch()
        self.enterContext(patch.object(Path, "is_socket", lambda path: path in displays))


class AndroidTest(PairFixture):
    prepare_displays = PairFixture.simulate_displays

    def test_android_help_and_log_contract(self):
        remote = runpy.run_path(str(SCRIPT), run_name="remote")
        out = io.StringIO()
        with (patch.object(sys, "argv", ["remote", "--android", "--help"]),
              contextlib.redirect_stdout(out), self.assertRaises(SystemExit) as exc):
            remote["main"]()
        self.assertEqual(exc.exception.code, 0)
        self.assertIn("unit", out.getvalue())
        self.assertIn("logs", out.getvalue())
        for events in ([], [["F", "other"]], [["W", "body"]], [["I", "other"]],
                       [["E", "other"]] * 65, [["W", "other", "message"]]):
            result = SimpleNamespace(returncode=0, stdout=json.dumps(dict(status="logs", events=events)).encode())
            out = io.StringIO()
            with (patch("subprocess.run", return_value=result), contextlib.redirect_stdout(out),
                  contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit) as exc):
                remote["preview_run"](["logs"], {"cwd": self.a}, {}, "a")
            valid = events in ([], [["F", "other"]])
            self.assertEqual(exc.exception.code, 0 if valid else 2)
            self.assertEqual(bool(out.getvalue()), valid)

    def exercise_setup(self, session, tree, main, child, binding):
        # Run the real parser, guard, review and prompts on a controlling PTY.
        # Only the external binding checker and Nix are stand-ins.
        def operator(lines, status, expected=(), stale=False):
            pid, master = os.forkpty()
            if not pid:
                sys.stdin = os.fdopen(0)
                sys.stdout = os.fdopen(1, "w", buffering=1)
                sys.stderr = os.fdopen(2, "w", buffering=1)
                sys.argv = ["fixture", "--android", "setup"]
                if stale:
                    binding.side_effect = [None] * 4 + [ValueError("stale slot")]
                try:
                    main()
                except SystemExit as result:
                    for call in child.call_args_list:
                        if (call.args[0][1] != "eval" or "--offline" not in call.args[0]
                                or "EVE_ANDROID_LICENSE_ACCEPTED" in call.kwargs["env"]):
                            os._exit(90)
                    os._exit(result.code)
                except BaseException:
                    os._exit(91)
                os._exit(92)
            data = b""
            try:
                os.write(master, ("\n".join(lines) + "\n").encode())
                deadline = time.monotonic() + 5
                while select.select([master], [], [], max(0, deadline - time.monotonic()))[0]:
                    try:
                        block = os.read(master, 4096)
                    except OSError as error:
                        if error.errno != errno.EIO:
                            raise
                        break
                    if not block:
                        break
                    data += block
                else:
                    os.kill(pid, 9)
                    self.fail(data)
            finally:
                os.close(master)
                _, code = os.waitpid(pid, 0)
            self.assertEqual(os.waitstatus_to_exitcode(code), status, data)
            prefix = b"EVE_ANDROID_LICENSE_ACCEPTED=1 starflux-android "
            self.assertEqual([line.split(prefix)[1].decode() for line in data.splitlines()
                              if prefix in line], list(expected), data)
            if expected:
                self.assertLess(data.index(b"fixture terms"), data.index(prefix))

        start = ["private " + session, "fresh"]
        responses = start + ["versions done", "show provision", "provision done", "state done"]
        actions = ["versions", "provision", "state"]
        for index, count in enumerate((0, 0, 1, 1, 2, 3)):
            operator(responses[:index] + [""], 1, actions[:count])
        operator(responses, 0, actions)
        # Simulate the second terminal independently. No environment or
        # dispatcher state from the guide or a previous invocation survives.
        for action in actions:
            for approved in (False, True):
                pid = os.fork()
                if not pid:
                    sys.argv = ["fixture", "--android", action]
                    if approved:
                        os.environ["EVE_ANDROID_LICENSE_ACCEPTED"] = "1"
                    try:
                        main()
                    except SystemExit as result:
                        if not approved and action != "state":
                            os._exit(0 if result.code == 2 and not child.called else 92)
                        if result.code or child.call_count != 1:
                            os._exit(93)
                        command = child.call_args.args[0]
                        env = child.call_args.kwargs["env"]
                        valid = (command[-3:] == [f"path:./workspace#android-{session[-1]}", "--", action]
                                 and ("--offline" in command) == (approved and action == "state")
                                 and env.get("EVE_ANDROID_LICENSE_ACCEPTED") == ("1" if approved else None))
                        os._exit(0 if valid else 94)
                    except BaseException:
                        os._exit(95)
                    os._exit(96)
                self.assertEqual(os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1]), 0)
        operator(start + ["retry versions"] + responses[2:], 0, ["versions", *actions])
        operator(start + ["versions done", "show provision", "retry provision", ""], 1, actions[:2])
        operator(start + ["versions done"], 2, actions[:1], stale=True)
        operator(["shared"], 1)
        operator(["private flux-" + ("a" if session.endswith("b") else "b")], 1)
        marker = self.base / ".flux-pair/.preview-started"
        marker.write_bytes(b"shared flux-a\n")
        marker.chmod(0o600)
        operator(responses, 2)
        marker.unlink()
        child.return_value.stdout = b""
        operator(start, 2)
        child.return_value.stdout = b"fixture terms"
        operator(responses[:-1] + ["retry state", "state done"], 0, [*actions, "state"])
        with patch.dict(os.environ, EVE_ANDROID_LICENSE_ACCEPTED="1"):
            operator([""], 2)
        with patch.dict(os.environ, SSH_CONNECTION="remote"):
            operator([""], 2)
        root = Path(tree) / "android/.local" / session[-1]
        root.mkdir(parents=True)
        for marker in ("manual.started", "preview.started"):
            (root / marker).touch()
            operator([""], 2)
            (root / marker).unlink()
        (root / "manual.started").symlink_to("missing")
        operator(responses, 2)
        (root / "manual.started").unlink()
        (root / "existing").touch()
        operator(start, 2)
        operator([start[0], "ready", "state done"], 0, ["state"])

    def test_b_startup_phase_is_private_and_separate(self):
        self.args = []
        state = self.state.rename(self.base / ".flux-pair")
        home = state / ".preview-b/.preview-home"
        home.mkdir(parents=True, mode=0o700)
        home.parent.chmod(0o700)
        with patch("pwd.getpwuid", return_value=SimpleNamespace(pw_dir=str(self.base))), \
                patch.dict(os.environ, HOME=str(home)):
            self.invoke("--desktop-start", "--session", "flux-b", status=2)
        self.assertEqual((home / ".startup").read_text(), "mapping")
        self.assertFalse((state / ".preview-home").exists())

    def test_preview_startup_phase(self):
        self.args = []
        base = self.state.rename(self.base / ".flux-pair")
        home = base / ".preview-home"
        home.mkdir(mode=0o700)
        self.enterContext(patch("pwd.getpwuid", return_value=SimpleNamespace(pw_dir=str(self.base))))
        self.enterContext(patch.dict(os.environ, HOME=str(home)))
        self.invoke("--desktop-start", "--session", "flux-a", status=2)
        phase = home / ".startup"
        self.assertEqual(phase.read_text(), "mapping")
        self.assertEqual(phase.stat().st_mode & 0o777, 0o600)
        mapping = base / "sessions.json"
        mapping.write_text(json.dumps(dict(host="godvii", pair=[
            ["flux-a", "eve", str(self.a)], ["flux-b", "eve", str(self.b)]])))
        mapping.chmod(0o600)
        with patch.dict(os.environ, STARFLUX_BIN="/wrong"):
            self.invoke("--desktop-start", "--session", "flux-a", status=2)
        self.assertEqual(phase.read_text(), "tool-starflux")
        self.assertFalse((base / "flux-a").exists())
        self.invoke("--desktop-start", "--session", "flux-a")
        self.assertEqual(phase.read_text(), "kitty-closed")
        self.assertTrue((base / "flux-a/desktop.json").is_file())

    def test_android_review(self):
        self.args = []
        base = self.state.rename(self.base / ".flux-pair")
        pair = [[f"flux-{slot}", "eve", str(self.base / ".flux-preview-trees" / f"eve-{slot}")]
                for slot in "ab"]
        mapping = base / "sessions.json"
        mapping.write_text(json.dumps(dict(host="playtronics", pair=pair)))
        mapping.chmod(0o600)
        for _, _, tree in pair:
            workspace = Path(tree) / "workspace"
            workspace.mkdir(parents=True)
            for name in ("flake.nix", "flake.lock", "ANDROID.md"):
                (workspace / name).write_text("fixture guide")
        self.enterContext(patch("pwd.getpwuid", return_value=SimpleNamespace(pw_dir=str(self.base))))
        main = runpy.run_path(str(SCRIPT), run_name="fixture")["main"]
        for i, (session, _, tree) in enumerate(pair):
            display = ("one", "two")[i]
            self.invoke("--desktop-start", "--session", session, display=display)
            argv, cwd, desktop = json.loads(self.log.read_text().splitlines()[-1])
            self.assertEqual(argv, ["--graphical", "--workspace", session, "--directory", tree])
            self.assertEqual(cwd, tree)
            self.assertEqual(desktop["EDITOR"], str(self.base / "nvim"))
            self.assertEqual(desktop["VISUAL"], desktop["EDITOR"])
            self.assertNotIn("EVE_ANDROID_LICENSE_ACCEPTED", desktop)
            output = io.StringIO()
            binding = Mock()

            def invoke(status, *flags):
                with patch.object(sys, "argv", ["fixture", *flags]), self.assertRaises(SystemExit) as exc:
                    main()
                self.assertEqual(exc.exception.code, status)

            with (patch.dict(os.environ, dict(desktop, STARFLUX_REMOTE_PATH=str(Path(sys.executable).parent)), clear=True),
                  patch("shutil.which", return_value=sys.executable),
                  patch.dict(main.__globals__, preview_binding=binding),
                  patch("subprocess.run") as child, contextlib.redirect_stdout(output),
                  contextlib.redirect_stderr(io.StringIO())):
                invoke(2, "--android-review", pair[1-i][0])
                invoke(2, "--android", "review")
                invoke(2, "--android", "preview")
                child.assert_not_called()
                binding.assert_not_called()
                binding.side_effect = ValueError("stale transaction")
                invoke(2, "--android-review", session)
                child.assert_not_called()
                binding.side_effect = None
                child.return_value.returncode = 0
                child.return_value.stdout = b""
                invoke(2, "--android-review", session)
                self.assertNotIn("End of review", output.getvalue())
                child.reset_mock()
                child.return_value.stdout = b"fixture terms"
                invoke(0, "--android-review", session)
                child.assert_called_once()
                self.assertEqual(child.call_args.args[0][1:], ["eval", "--offline", "--no-update-lock-file",
                                 "--raw", "path:./workspace#androidLicense.x86_64-linux"])
                self.assertEqual(child.call_args.kwargs["cwd"], tree)
                self.assertNotIn("EVE_ANDROID_LICENSE_ACCEPTED", child.call_args.kwargs["env"])
                self.assertIn("fixture guide", output.getvalue())
                self.assertIn("fixture terms", output.getvalue())
                self.assertNotIn("EVE_ANDROID_LICENSE_ACCEPTED=1", output.getvalue())
                child.reset_mock()
                invoke(2, "--android", "setup")  # redirected streams
                child.assert_not_called()
                self.exercise_setup(session, tree, main, child, binding)
                child.reset_mock()
                invoke(2, "--android", "preview")  # closing review grants nothing
                child.assert_not_called()
                child.return_value.stdout = json.dumps(dict(status="foreground", pid=42,
                    activity="com.mysticaleve.fixture/.MainActivity", serial=f"emulator-{5560+2*i}")).encode()
                with patch.dict(os.environ, EVE_ANDROID_LICENSE_ACCEPTED="1"):
                    invoke(0, "--android", "preview")
                child.assert_called_once()
                self.assertEqual(child.call_args.args[0][-3:], [f"path:./workspace#android-{session[-1]}", "--", "preview"])
                self.assertEqual(child.call_args.kwargs["env"]["EVE_ANDROID_LICENSE_ACCEPTED"], "1")
                child.reset_mock()
                invoke(2, "--android", "preview")
                saved = self.base / display
                saved.rename(self.base / "stale")
                saved.touch()
                invoke(2, "--android-review", session)
                child.assert_not_called()
                (self.base / "stale").replace(saved)

    def test_android(self):
        fields = self.args[4:]
        self.args = []
        base = self.state.rename(self.base / ".flux-pair")
        mapping = base / "sessions.json"
        pair = [fields[:3], fields[3:]]
        mapping.write_text(json.dumps(dict(host="playtronics", pair=pair)))
        mapping.chmod(0o600)
        log = self.base / "android.log"
        self.fake("nix", f"""import json, os, sys
with open({str(log)!r}, "a") as out:
    print(json.dumps([sys.argv[1:], os.getcwd(), dict(os.environ)]), file=out)
sys.exit(23 if sys.argv[-1] == "unit" or (sys.argv[-1] == "run" and sys.argv[-3].endswith("#android-b")) else 0)
""")
        with patch("pwd.getpwuid", return_value=SimpleNamespace(pw_dir=str(self.base))):
            for slot, (name, _, tree) in zip("ab", pair):
                self.invoke("--desktop-start", "--session", name, display=name)
                root = base / name
                workspace = Path(tree) / "workspace"
                workspace.mkdir()
                (workspace / "flake.nix").touch()
                with patch.dict(os.environ, HOME=str(root / "home"), ANDROID_SERIAL="foreign",
                                DISPLAY=":99", WAYLAND_SOCKET="42", ADB_SERVER_SOCKET="tcp:foreign:5037"):
                    self.invoke("--android", "state", display=name, status=2)
                    (workspace / "flake.lock").touch()
                    for args in [(), ("logs", "extra"), ("unit", "extra"), ("state;id",), ("stop", "two"), ("shell",),
                                 ("run", "--debug"), ("provision-all",), ("provision", "unit")]:
                        self.invoke("--android", *args, display=name, status=2)
                    self.invoke("--android", "stop", display="two" if slot == "a" else "one", status=2)
                    for action in ("versions", "provision", "preview", "stop"):
                        with patch.dict(os.environ, EVE_ANDROID_LICENSE_ACCEPTED=""):
                            self.invoke("--android", action, display=name, status=2)
                    # A generic pair with arbitrary flakes is never an Android target.
                    with patch.dict(os.environ, EVE_ANDROID_LICENSE_ACCEPTED="1"):
                        for action in "state accel unit logs emulator run instrument cold preview update stop".split():
                            self.invoke("--android", action, display=name, status=2)
            mapping.write_text(json.dumps(dict(host="playtronics", pair=pair[::-1])))
            with patch.dict(os.environ, HOME=str(base / "two/home")):
                self.invoke("--android", "stop", display="two", status=2)
        self.assertFalse(log.exists())


class DesktopTest(PairFixture):
    def prepare_displays(self):
        for name in ("one", "two"):
            sock = socket.socket(socket.AF_UNIX)
            self.addCleanup(sock.close)
            try:
                sock.bind(str(self.base / name))
            except PermissionError:
                if name != "one":
                    raise
                # Restricted runners may deny AF_UNIX bind. Keep real files
                # for ownership and inode checks, simulating only socket type.
                self.simulate_displays()
                return

    def test_desktop_start(self):
        pair = self.args[4:]
        self.args = []
        self.state.rename(self.base / ".flux-pair")
        mapping = self.base / ".flux-pair/sessions.json"
        data = dict(host="playtronics", pair=[pair[:3], pair[3:]])
        with patch("pwd.getpwuid", return_value=SimpleNamespace(pw_dir=str(self.base))):
            start = ("--desktop-start", "--session")
            self.invoke(*start, "one", status=2)
            mapping.write_text(json.dumps(data))
            mapping.chmod(0o644)
            self.invoke(*start, "one", status=2)
            mapping.chmod(0o600)
            target = mapping.rename(self.base / "other")
            mapping.symlink_to(target)
            self.invoke(*start, "one", status=2)
            target.replace(mapping)
            mapping.parent.chmod(0o755)
            self.invoke(*start, "one", status=2)
            mapping.parent.chmod(0o700)
            for name in ("../one", "unknown", "one;id", ""):
                self.invoke(*start, name, status=2)
            self.invoke(*start, "one", "--recover", "one", status=2)
            for bad in ("{", json.dumps(dict(data, command="id")),
                        json.dumps(dict(data, pair=[["one", "eve", "/tmp/../"], pair[3:]]))):
                mapping.write_text(bad)
                self.invoke(*start, "one", status=2)
            self.assertFalse(self.log.exists())
            mapping.write_text(json.dumps(data))
            self.invoke(*start, "one")
            self.invoke(*start, "one", status=2)
            self.invoke(*start, "two", status=2)
            self.invoke(*start, "two", display="two")
            rows = list(map(json.loads, self.log.read_text().splitlines()))
            self.assertEqual([r[1] for r in rows], [str(self.a), str(self.b)])
            self.assertEqual(rows[0][2]["HOME"], str(mapping.parent / "one/home"))

    def test_pair(self):
        self.assertTrue(self.invoke("--plan-only")["dry_run"])
        self.assertTrue(self.invoke()["dry_run"])
        self.invoke("--require-claude", status=2)
        for invalid in ("", "starflux", "/missing/starflux"):
            with patch.dict(os.environ, STARFLUX_BIN=invalid):
                self.invoke("--launch", "one", status=2)
        self.assertFalse(list(self.state.iterdir()))
        self.invoke("--launch", "one")
        self.invoke("--launch", "two", status=2)
        self.invoke("--launch", "two", display="two")
        self.invoke("--launch", "one", status=2)
        self.invoke("--reattach", "one", display="two", status=2)
        self.assertEqual(self.invoke("--reattach", "one")["verified"], "one")
        record = self.state / "one/desktop.json"
        binding = json.loads(record.read_text())
        record.write_text(json.dumps(dict(binding, inode=binding["inode"] + 1)))
        self.invoke("--reattach", "one", status=2)
        record.write_text(json.dumps(binding))
        self.args[1] = "another-host"
        self.invoke("--recover", "one", status=2)
        rows = self.log.read_text().splitlines()
        self.assertEqual(len(rows), 2)
        for row, name, tree in zip(rows, ("one", "two"), (self.a, self.b)):
            argv, cwd, env = json.loads(row)
            self.assertEqual(argv, ["--graphical", "--workspace", name, "--directory", str(tree)])
            self.assertEqual(cwd, str(tree))
            self.assertEqual(env["EDITOR"], str(self.base / "nvim"))
            self.assertEqual(env["VISUAL"], str(self.base / "nvim"))
            self.assertEqual(env["WAYLAND_DISPLAY"], str(self.base / name))
            self.assertNotIn("secret", env.values())
            self.assertNotIn("STARSCREEN_PORT_PATH", env)
            for key in ("HOME", "CODEX_HOME", "CARGO_TARGET_DIR", "XDG_RUNTIME_DIR"):
                directory = Path(env[key])
                self.assertEqual(directory.parent, self.state / name)
                self.assertEqual(directory.stat().st_mode & 0o777, 0o700)

    def test_invalid_pair(self):
        self.invoke("--launch", "unknown", status=2)
        self.args[-1] = str(self.a)
        self.invoke("--plan-only", status=2)
        self.assertFalse(list(self.state.iterdir()))

    def test_failure(self):
        self.invoke("--launch", "one", display="missing", status=2)
        self.fake("kitty", "raise SystemExit(17)")
        self.invoke("--launch", "one", status=17)
        self.invoke("--recover", "one", status=17)
        self.assertFalse(self.log.exists())
        (self.state / "one/home").chmod(0o755)
        self.invoke("--recover", "one", status=2)


if __name__ == "__main__":
    unittest.main()
