"""Offline fixtures only. No desktop, companion or SDK processes."""
import json
import os
from pathlib import Path
import runpy
from types import SimpleNamespace
import tempfile
import unittest
from unittest.mock import patch

host = runpy.run_path(str(Path(__file__).with_name("validate-host.py")))
validate = host["validate"]
ROOT = host["ROOT"]


class HostTest(unittest.TestCase):
    def setUp(self):
        home = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        state = home / ".flux-pair"
        state.mkdir(mode=0o700)
        self.file = state / "sessions.json"
        pair = []
        for slot in "ab":
            tree = home / slot
            workspace = tree / "workspace"
            workspace.mkdir(parents=True)
            (workspace / "flake.nix").write_text("{}")
            (workspace / "flake.lock").write_text('{"nodes":{"root":{}},"root":"root"}')
            pair.extend(["flux-" + slot, "secret-label", str(tree)])
        self.file.write_text(json.dumps(dict(host="playtronics", pair=[pair[:3], pair[3:]])))
        self.file.chmod(0o600)
        self.args = SimpleNamespace(host="playtronics", pair=pair, state=state,
                                    **{n: "/nix/store/mock/bin/" + n for n in host["HELP"]})
        self.enterContext(patch("pwd.getpwuid", return_value=SimpleNamespace(pw_dir=str(home))))
        self.enterContext(patch.dict(os.environ, {}, clear=True))

    def test_graphical_argv(self):
        plans = host["launcher"]["make_plans"](self.args, self.args.state, None, {}, "")
        self.assertEqual(len(plans), 2)
        for plan, name, tree in zip(plans, self.args.pair[::3], self.args.pair[2::3]):
            self.assertEqual(plan["argv"], ["starflux", "--graphical", "--workspace",
                                            name, "--directory", tree])

    def test_existing_pair_only_for_local_attach(self):
        (self.args.state / "flux-a").mkdir()
        self.args.session = "flux-a"
        self.args.attach = True
        self.assertFalse(validate(self.args)["checks"]["fresh_disjoint_plans"])
        self.assertTrue(validate(self.args, local=True)["checks"]["existing_disjoint_plans"])

    def test_session_limit(self):
        for size, expected in ((35, True), (36, False)):
            self.args.pair[0] = "a" * size
            self.assertEqual(validate(self.args)["checks"]["fresh_disjoint_plans"], expected)

    def test_missing(self):
        result = validate(self.args)
        self.assertFalse(result["preflight_passed"])
        self.assertTrue(result["checks"]["fresh_disjoint_plans"])
        self.assertNotIn("secret-label", json.dumps(result))
        self.assertNotIn(str(self.args.state), json.dumps(result))
        self.assertFalse(result["checks"]["starport"])

    def test_pair(self):
        self.file.chmod(0o644)
        self.assertFalse(validate(self.args)["checks"]["private_mapping_matches_order"])
        self.file.chmod(0o600)
        pair = self.args.pair
        pair[:] = pair[3:] + pair[:3]
        self.assertFalse(validate(self.args)["checks"]["private_mapping_matches_order"])
        pair[5] = pair[2]
        self.assertFalse(validate(self.args)["checks"]["fresh_disjoint_plans"])
        (Path(pair[2]) / "workspace/flake.lock").unlink()
        self.assertFalse(validate(self.args)["checks"]["workspace_lock_A"])

    @staticmethod
    def device_stat(original):
        return lambda p: (SimpleNamespace(st_mode=0o020600) if str(p) == "/dev/kvm"
                          else original(p))

    def test_fixture(self):
        tools = {n: "/nix/store/mock/bin/" + n for n in host["TOOLS"]}
        os.environ.update(XDG_RUNTIME_DIR="/fixture", WAYLAND_DISPLAY="fixture",
                          STARFLUX_REMOTE_TOOLS=json.dumps(tools),
                          STARFLUX_REMOTE_PATH="/nix/store/mock/bin",
                          STARFLUX_REMOTE_SOURCE="/nix/store/mock")
        outputs = {
            "starport": Path(__file__).with_name("starport-current-help.txt").read_bytes(),
            "starscreen": b"--port NAME --ssh HOST --remote-executable PATH --starflux",
            "starwm": b"wayland --port -- COMMAND",
        }
        commands = {"starport": ["desktop", "--help"], "starscreen": ["--help"],
                    "starwm": ["wayland", "--help"]}

        def probe(argv, search=""):
            if argv[1:] == ["agent", "skill"]:
                return (ROOT / "docs/agent-skill.md").read_bytes()
            name = Path(argv[0]).name
            self.assertEqual(argv[1:], commands[name])
            if outputs[name] is None:
                raise TimeoutError
            return outputs[name]

        def read(path):
            return original(ROOT / path.relative_to("/nix/store/mock")
                            if path.is_relative_to("/nix/store/mock") else path)

        original = Path.read_bytes
        resolve = Path.resolve
        self.enterContext(patch.object(Path, "read_bytes", read))
        self.enterContext(patch.object(Path, "resolve", lambda p, **kw:
                                     p if str(p) == "/nix/store/mock" else resolve(p, **kw)))
        self.enterContext(patch.object(Path, "samefile", lambda p, q:
                                     p.name == "python3" or p == q))
        self.enterContext(patch("shutil.which", lambda n, path: tools[n]))
        self.enterContext(patch.dict(validate.__globals__, probe=probe, store_binary=lambda p, n: p,
                                     kvm_version=lambda: True, render_access=lambda: True,
                                     owned_display=lambda: True))
        self.enterContext(patch("os.access", return_value=True))
        self.enterContext(patch.object(Path, "lstat", self.device_stat(Path.lstat)))
        result = validate(self.args)
        self.assertTrue(result["preflight_passed"], result)
        with patch.dict(outputs, starport=b"desktop --session NAME --starflux",
                        starscreen=b"--port NAME --starflux"):
            self.assertTrue(validate(self.args, local=True)["desktop_preflight_passed"])
            self.assertFalse(validate(self.args)["desktop_preflight_passed"])
        with patch.dict(os.environ, STARFLUX_REMOTE_PATH="/nix/store/mock/bin:/nix/store/stale/bin"):
            self.assertFalse(validate(self.args, local=True)["desktop_preflight_passed"])
        self.assertEqual(result["live_acceptance"], "untested")
        self.assertEqual(list(self.args.state.iterdir()), [self.file])
        self.assertEqual(result["android_sdk"], "untested")
        with patch.dict(os.environ, STARFLUX_REMOTE_TOOLS=json.dumps(
                {k: v for k, v in tools.items() if k != "starflux-android"})):
            result = validate(self.args)
            self.assertTrue(result["desktop_preflight_passed"], result)
            self.assertFalse(result["android_prerequisites_passed"])
            self.assertFalse(result["preflight_passed"])

        for name, output in [
            ("starscreen", b"--session NAME --ssh HOST --starflux --attach-only"),
            ("starwm", b"--nested --starflux --port-name"),
            ("starport", b"--ssh HOST --session NAME --starflux-old"),
            ("starscreen", b"--port NAME --ssh HOST --starflux"),
            ("starport", b"--session NAME --ssh HOST --starflux --remote-executable-old"),
            ("starscreen", None),
        ]:
            with self.subTest(name=name, output=output), patch.dict(outputs, {name: output}):
                result = validate(self.args)
                self.assertFalse(result["desktop_preflight_passed"])
                self.assertFalse(result["checks"][name])
                self.assertTrue(result["android_prerequisites_passed"])
                for other in commands.keys() - {name}:
                    self.assertTrue(result["checks"][other])

        outputs["starport"] += b" secret-output"
        outputs["starport"] = outputs["starport"].replace(b"--ssh", b"--ssh-extra")
        tools["kitty"] += "-wrong"
        (self.args.state / "flux-a").mkdir()
        result = validate(self.args)
        for key in ("starport --ssh", "kitty", "fresh_disjoint_plans"):
            self.assertFalse(result["checks"][key])
        self.assertNotIn("secret-output", json.dumps(result))


if __name__ == "__main__":
    unittest.main()
