"""Exercise both local launchers without opening a window or starting a session."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


class Launch(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory(prefix="flux launch ")))
        self.cwd = self.root / "elsewhere"
        self.cwd.mkdir()
        self.env = dict(PATH=f"{self.root}:{os.environ['PATH']}", WAYLAND_DISPLAY="wayland-1",
                        STARFLUX_NATIVE_CONTROLLER="/stale", HOME=str(self.cwd))
        scripts = self.root / "scripts"
        scripts.mkdir()
        for name, link in (("run-local.sh", "starflux"), ("run-native-preview.sh", "starflux-native")):
            shutil.copy(Path(__file__).with_name(name), scripts)
            (self.root / link).symlink_to(scripts / name)
        for name in ("target/flux-preview/release/flux-native-preview", "target/release/starflux",
                     "package/bin/starflux"):
            path = self.root / name
            path.parent.mkdir(parents=True)
            path.write_text(f"#!{sys.executable} -I\n" + """
import json, os, sys
print(json.dumps([sys.argv, os.getcwd(), os.environ.get("STARFLUX_NATIVE_CONTROLLER")]))
""")
            path.chmod(0o700)
        (self.root / "target/run-env.sh").write_text("export STARFLUX_NATIVE_CONTROLLER=/stale-runtime\n")
        nix = self.root / "nix"
        nix.write_text(f"#!{sys.executable} -I\n" + """
import os, sys
from pathlib import Path
assert Path.cwd() == Path(__file__).parent
assert sys.argv[1:] == ["eval", "--no-update-lock-file", "--impure", "--raw", ".#starflux.outPath"]
assert not os.getenv("FAIL_NIX")
print(Path.cwd() / "package")
""")
        nix.chmod(0o700)

    def launch(self, native, host, args, **env):
        link = self.root / ("starflux-native" if native else "starflux")
        result = subprocess.check_output([link, *args], cwd=self.cwd,
                                         env={**self.env, "FAIL_NIX": "" if host else "1", **env})
        argv, cwd, controller = json.loads(result)
        self.assertEqual(argv[1:], args)
        self.assertEqual(cwd, str(self.cwd))
        if native:
            self.assertEqual(controller, str(self.root / ("package/bin/starflux" if host else "scripts/run-local.sh")))
        else:
            self.assertEqual(argv[0], str(self.root / ("package/bin/starflux" if host else "target/release/starflux")))

    def test_native(self):
        self.launch(True, True, [])
        self.launch(True, True, ["--project", "two words", "--session", "id", "--dock", "--reduced-motion"])
        for args in (["--fixture"], ["--help"], ["--project"], ["--remote", "host"]):
            self.launch(True, False, args)
        for key in ("SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY", "STARFLUX_REMOTE_PATH",
                    "STARFLUX_WORKSPACE", "STARFLUX_PANE"):
            self.launch(True, False, [], **{key: "outer"})
        self.launch(True, False, [], WAYLAND_DISPLAY="")

    def test_host_resolution_failure_stops_before_viewer(self):
        result = subprocess.run([self.root / "starflux-native"], cwd=self.cwd,
                                env={**self.env, "FAIL_NIX": "1"}, capture_output=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(result.stdout)

    def test_local(self):
        self.launch(False, True, [])
        self.launch(False, True, ["--graphical", "--directory", "two words"])
        for args in (["--help"], ["--graphical-relay", "test@v-test"], ["--remote", "host"],
                     ["--serve-view", "test", "v-test"]):
            self.launch(False, False, args)
        self.launch(False, False, ["--graphical"], SSH_CONNECTION="outer")
        self.launch(False, False, ["--graphical"], STARFLUX_WORKSPACE="outer")


if __name__ == "__main__":
    unittest.main()
