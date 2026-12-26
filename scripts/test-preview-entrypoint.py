"""Run the packaged diagnostic against two private sockets, never the desktop."""
import json
import os
from pathlib import Path
import select
import shutil
import socket
import subprocess
import sys
import tempfile
import unittest


def fixture():
    # desk/src/lib.rs: Ask::Status, outputs_json, windows_json and docks_json.
    rect = [0, 0, 1920, 1080]
    outputs = [dict(name=name, rect=rect, work=rect, scale=1, refresh_mhz=60000,
                    workspace=ws, desktop="playtronics", mode="float",
                    palette="test", pattern="solid") for name, ws in [("DP-4", 1), ("DP-1", 2)]]
    docks = [dict(label=str(i), app=f"panel-{i}", edge="left", size=200, span=None,
                  shown=i == 0, running=True, pinned=i >= 3, pinned_workspace=None)
             for i in range(7)]
    windows = [dict(slot=slot, title="PRIVATE", app=f"client-{i}", workspace=1,
                    output="DP-4", x=0, y=0, w=200, h=300, focused=False, minimized=i != 0,
                    visible=i == 0, pinned=True, docked=docks[i]["app"], pid=100+i, header=False)
               for i, slot in enumerate("ABCDEFG")]
    windows.append(dict(windows[0], slot="H", app="monitor", output="DP-1", workspace=2,
                        pid=200, docked=None, pinned=False, header=True))
    return dict(desktop="playtronics", outputs=outputs, mode="float", launcher=False,
                drop_preview=None, dock_grip=None, palette="test", workspace=1, workspaces=10,
                scale=1, screen=[3840, 1080], work=rect, focus=None, windows=windows, docks=docks)


class Packaged(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory(dir="/tmp")))
        # The private fixture process must own both sockets and have the expected
        # executable basename. Use the locked interpreter, with no PATH lookup.
        self.peer = self.root / "starwm"
        shutil.copy(sys.executable, self.peer)
        self.entry = Path(os.getenv("PREVIEW_ENTRY", "target/eve-preview")).absolute()

    def check(self, status, reason=None, detail=None, **extra):
        env = dict(XDG_RUNTIME_DIR=str(self.root), WAYLAND_DISPLAY="wayland-77", **extra)
        with subprocess.Popen([self.peer, "-IB", __file__, "--fixture"], cwd=self.root,
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE) as child:
            try:
                child.stdin.write(json.dumps(status).encode() + b"\n")
                child.stdin.flush()
                self.assertTrue(select.select([child.stdout], [], [], 5)[0])
                self.assertEqual(child.stdout.readline(), b"ready\n")
                result = subprocess.run([self.entry, "--diagnose", "--workspace", "2", "--main", "DP-4"],
                                        env=env, capture_output=True, text=True, timeout=10)
                if os.getenv("PREVIEW_TRACE"):
                    print(result.stdout, result.stderr, flush=True)
                self.assertNotIn("PRIVATE", result.stdout + result.stderr)
                if reason:
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn("reason=" + reason, result.stderr)
                    if detail:
                        self.assertIn("classification=" + detail, result.stderr)
                else:
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertEqual(json.loads(result.stdout.splitlines()[-1])["status"], "available")
                self.assertIsNone(child.poll())
            finally:
                child.terminate()
                child.wait()
                for path in self.root.glob("*wayland-77*"):
                    path.unlink()

    def test_native_terminals(self):
        # Stand-ins sleep without opening a display. Only their /proc exe link
        # text is simulated. PID, ownership, start time and argv are real.
        stub = self.root / "starport"
        shim = self.root / "fixture.so"
        subprocess.run(["cc", "-x", "c", "-", "-o", stub], check=True,
                       input=b"#include <unistd.h>\nint main(void){pause();}")
        subprocess.run(["cc", "-shared", "-fPIC", "-x", "c", "-", "-o", shim], check=True,
                       input=rb"""
#define _GNU_SOURCE
#include <unistd.h>
#include <string.h>
#include <stdlib.h>
#include <sys/syscall.h>
ssize_t readlink(const char *path, char *buf, size_t size) {
    if (!strcmp(path, getenv("FIXTURE_I")) || !strcmp(path, getenv("FIXTURE_K"))) {
        const char *exe = !strcmp(path, getenv("FIXTURE_I"))
            ? "/home/bstar/projects/star/starport/target/release/starport (deleted)"
            : getenv("FIXTURE_EXE_K");
        size_t n = strlen(exe) < size ? strlen(exe) : size;
        memcpy(buf, exe, n);
        return n;
    }
    return syscall(SYS_readlinkat, -100, path, buf, size);
}
""")
        def terminal(*args):
            child = self.enterContext(subprocess.Popen([stub, *args]))
            self.addCleanup(child.terminate)
            return child.pid

        status = fixture()
        status["outputs"][1].update(name="HDMI-A-1", workspace=1)
        status["outputs"].reverse()
        windows = status["windows"]
        status["docks"][6]["app"] = "starport"
        windows[6].update(slot="I", app="starport", title="STAR/PORT",
                          docked="starport", pid=terminal("--", "desktop", "PRIVATE"))
        windows[7].update(slot="K", app="starport", title="STAR/PORT",
                          output="DP-4", workspace=1, pid=terminal())
        local = "/home/bstar/projects/star/starport/target/release/starport"

        def check(reason=None, detail=None, exe=local):
            self.check(status, reason, detail, LD_PRELOAD=str(shim), FIXTURE_EXE_K=exe,
                       FIXTURE_I=f"/proc/{windows[6]['pid']}/exe",
                       FIXTURE_K=f"/proc/{windows[7]['pid']}/exe")
        check()
        check(exe="/nix/store/6wqy7jnz7i202mix40hp7i120wyjwwp1-starport-0.1.0/bin/.starport-wrapped")
        check("viewer", "untrusted-executable",
              "/nix/store/00000000000000000000000000000000-starport-0.1.0/bin/.starport-wrapped")
        for row in windows[6:]:
            original = row.copy()
            for change, detail in [(dict(title="STAR/PORT · flux-a"), "app-or-title"),
                                   (dict(title=""), "app-or-title"),
                                   (dict(app="other"), "app-or-title"),
                                   (dict(pid=terminal("desktop", "--session", "flux-a")), "desktop-mode"),
                                   (dict(pid=terminal("--")), "unknown-mode"),
                                   (dict(pid=0), "owner-or-process-unavailable")]:
                row.update(change)
                check("viewer", detail)
                row.update(original)
        self.check(status, "viewer", "untrusted-executable")  # real untrusted executable with matching basename

    def test_hyprland_signature(self):
        signature = "fixture_1234567890_test"
        root = self.root / "hypr" / signature
        root.mkdir(parents=True)
        env = dict(XDG_RUNTIME_DIR=str(self.root), WAYLAND_DISPLAY="wayland-77",
                   HYPRLAND_INSTANCE_SIGNATURE=signature)
        monitor = dict(name="DP-4", id=4, description="test", focused=True,
                       activeWorkspace=dict(id=1), specialWorkspace=dict(id=0))
        client = dict(address="0x1", monitor=4, workspace=dict(id=1), pinned=True,
                      title="PRIVATE", initialTitle="", initialClass="", **{"class": "monitor"})
        with socket.socket(socket.AF_UNIX) as display, socket.socket(socket.AF_UNIX) as control:
            display.bind(str(self.root / "wayland-77"))
            control.bind(str(root / ".socket.sock"))
            control.listen()
            control.settimeout(5)
            with subprocess.Popen([self.entry, "--diagnose", "--workspace", "2", "--main", "DP-4"],
                                  env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True) as child:
                try:
                    for name, reply in [("monitors", [monitor]), ("monitors", [monitor]),
                                        ("workspaces", []), ("clients", [client])]:
                        with control.accept()[0] as peer:
                            peer.settimeout(3)
                            self.assertEqual(peer.recv(1024), b"j/" + name.encode())
                            peer.sendall(json.dumps(reply).encode())
                    out, err = child.communicate(timeout=5)
                    self.assertNotEqual(child.returncode, 0)
                    self.assertNotIn("PRIVATE", out + err)
                    self.assertIn("backend=hypr reason=pinned windows=1 target=0 pinned=1", err)
                finally:
                    if child.poll() is None:
                        child.kill()

    def test_b_requires_owner_terminal(self):
        for mode in ("--fresh-b", "--restart-b"):
            with self.subTest(mode=mode):
                result = subprocess.run([self.entry, mode, "--main", "DP-4"],
                                        env={}, stdin=subprocess.DEVNULL, capture_output=True, timeout=5)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(b"requires an owner terminal", result.stderr)

    def test_interrupted_inspection(self):
        # Redirect file reads for the production account to an isolated pair.
        # The fixture only supplies a socket, a sleeping process and a log.
        shim = self.root / "state.so"
        subprocess.run(["cc", "-shared", "-fPIC", "-x", "c", "-", "-o", shim, "-ldl"], check=True,
                       input=rb"""
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <fcntl.h>
#include <unistd.h>
static const char *redirect(const char *p) {
    static __thread char buf[4096];
    const char *base = "/home/bstar/.flux-pair";
    if (p && !strncmp(p, base, strlen(base))) {
        snprintf(buf, sizeof buf, "%s%s", getenv("PAIR_FIXTURE"), p+strlen(base));
        return buf;
    }
    return p;
}
#define CHECK(fn, type) int fn(const char *p, struct type *s) { \
    return ((__typeof__(&fn))dlsym(RTLD_NEXT,#fn))(redirect(p),s); }
CHECK(stat64, stat64)
CHECK(lstat64, stat64)
CHECK(stat, stat)
CHECK(lstat, stat)
#define OPEN(fn) int fn(const char *p,int flags,...) { \
    return ((__typeof__(&fn))dlsym(RTLD_NEXT,#fn))(redirect(p),flags,0600); }
OPEN(open)
OPEN(open64)
""")
        state = self.root / "pair"
        home = state / ".preview-home"
        state.mkdir(mode=0o700)
        home.mkdir(mode=0o700)
        marker = state / ".preview-started"
        marker.write_text("flux-a\n")
        marker.chmod(0o600)
        log = home / ".local/starscreen/cache/starscreen.log"
        log.parent.mkdir(parents=True)
        log.write_text("PRIVATE Preview transport negotiated\nPRIVATE Permission denied")
        log.chmod(0o600)
        stub = self.root / "starport"
        subprocess.run(["cc", "-x", "c", "-", "-o", stub], check=True,
                       input=b"#include <unistd.h>\nint main(void){pause();}")
        env = dict(XDG_RUNTIME_DIR=str(self.root), WAYLAND_DISPLAY="wayland-77",
                   HOME="/home/bstar/.flux-pair/.preview-home", PRIVATE="PRIVATE")
        child = self.enterContext(subprocess.Popen([stub, "desktop", "--session", "flux-a", "--starflux"],
                                                   start_new_session=True, env=env, cwd="/"))
        self.addCleanup(child.terminate)
        status = fixture()
        status["outputs"][0]["workspace"] = 2
        status["windows"][-1].update(app="starport", title="STAR/PORT · flux-a",
                                    output="DP-4", pid=child.pid, visible=True)
        peer = self.enterContext(subprocess.Popen([self.peer, "-IB", __file__, "--fixture"], cwd=self.root,
                                                 stdin=subprocess.PIPE, stdout=subprocess.PIPE))
        self.addCleanup(peer.terminate)
        peer.stdin.write(json.dumps(status).encode() + b"\n")
        peer.stdin.flush()
        self.assertEqual(peer.stdout.readline(), b"ready\n")
        for action in ("--inspect-placement", "--recover-placement"):
            result = subprocess.run([self.entry, action, "--main", "DP-4"], timeout=10,
                                    env=dict(env, PAIR_FIXTURE=str(state), LD_PRELOAD=str(shim)),
                                    capture_output=True, text=True)
            self.assertNotIn("PRIVATE", result.stderr + result.stdout)
            self.assertEqual(result.returncode, int(action == "--recover-placement"), result.stderr)
            report = json.loads(result.stdout)
            self.assertEqual(report["guard"], "missing-original-spawn-identity", report)
            self.assertEqual(report["placement"], "matched")
            self.assertEqual(report["log_signals"], ["permission"])
            self.assertTrue(report["argv"])
            self.assertIsNone(child.poll())
            self.assertEqual(set(state.iterdir()), {home, marker})

    def test_inventory(self):
        self.check(fixture())
        for change, code in [(dict(output="DP-4"), "occupied"),
                             (dict(output="DP-4", workspace=1, pinned=True), "pinned"),
                             (dict(title="STAR/PORT · PRIVATE"), "viewer"),
                             (dict(app="starport"), "viewer")]:
            status = fixture()
            status["windows"][-1].update(change)
            self.check(status, code)
        status = fixture()
        status["docks"][0]["running"] = False
        self.check(status, "dock")
        status = fixture()
        status["windows"][0]["docked"] = None
        self.check(status, "pinned")
        status = fixture()
        status["windows"][1]["docked"] = status["windows"][0]["docked"]
        self.check(status, "dock")
        status = fixture()
        status["docks"].append(dict(status["docks"][0]))
        self.check(status, "inventory")


def serve():
    status = sys.stdin.buffer.readline()
    with socket.socket(socket.AF_UNIX) as display, socket.socket(socket.AF_UNIX) as control:
        display.bind("wayland-77")
        control.bind("starwm-wayland-77.sock")
        display.listen()
        control.listen()
        print("ready", flush=True)
        while True:
            with display.accept()[0], control.accept()[0] as peer:
                if peer.makefile("rb").read() != b"status\x1f--json\n":
                    raise ValueError("expected read-only status")
                peer.sendall(b"+" + status)


if __name__ == "__main__":
    if sys.argv[1:] == ["--fixture"]:
        serve()
    else:
        unittest.main()
