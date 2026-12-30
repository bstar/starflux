"""Render STAR/FLUX's bundled dashboard in a private Chromium process.

Wire format: the first JSON line is the trusted HTML shell. Every subsequent
line contains a viewport and plain data. Stdout returns one frame and a list
of widget rectangles. No web server, URLs, user profile or external assets.
"""
import json
import os
import select
import subprocess
import sys
import tempfile
import time


class Page:
    def __init__(self, executable, profile, *, test_loopback=False):
        self.buffer = bytearray()
        self.request_id = 0
        self.session = None
        self.size = None
        read_command, self.send = os.pipe()
        self.receive, send_response = os.pipe()
        # Reserve descriptors 3 and 4 only in the browser process. Use dup()
        # so neither inherited source can be overwritten by the first dup2.
        rd, wr = os.dup(read_command), os.dup(send_response)
        os.close(read_command)
        os.close(send_response)
        runner = ("import os,sys; os.dup2(int(sys.argv[1]),3); os.dup2(int(sys.argv[2]),4);"
                  "os.close(int(sys.argv[1])); os.close(int(sys.argv[2]));"
                  "os.execv(sys.argv[3],sys.argv[3:])")
        env = {key: os.environ[key] for key in (
            "PATH", "LANG", "LC_ALL", "TZ", "FONTCONFIG_FILE", "FONTCONFIG_PATH",
            "XDG_DATA_DIRS", "NIX_SSL_CERT_FILE"
        ) if key in os.environ}
        env.update(HOME=profile, XDG_CACHE_HOME=profile, XDG_CONFIG_HOME=profile)
        try:
            self.browser = subprocess.Popen([
                sys.executable, "-IB", "-c", runner, str(rd), str(wr), executable,
                "--headless", "--remote-debugging-pipe", "--user-data-dir=" + profile + "/view",
                "--disable-background-networking", "--disable-breakpad", "--disable-sync",
                "--disable-cloud-import", "--disable-component-update", "--disable-extensions",
                "--disable-default-apps", "--disable-gpu", "--no-first-run",
                "--no-default-browser-check", "--disable-features=Translate,MediaRouter",
                "--host-resolver-rules=MAP * ~NOTFOUND" + (",EXCLUDE 127.0.0.1" if test_loopback else ""),
                "--password-store=basic",
                "--no-proxy-server", "about:blank"
            ], pass_fds=(rd, wr), cwd=profile, env=env, stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        finally:
            os.close(rd)
            os.close(wr)
        os.set_blocking(self.send, False)

    def call(self, method, **params):
        self.request_id += 1
        request = dict(id=self.request_id, method=method, params=params)
        if self.session is not None:
            request["sessionId"] = self.session
        remaining = memoryview(json.dumps(request, separators=(",", ":")).encode() + b"\0")
        end = time.monotonic() + 8
        while remaining:
            if not select.select([], [self.send], [], max(0, end-time.monotonic()))[1]:
                raise TimeoutError(method)
            remaining = remaining[os.write(self.send, remaining):]
        while True:
            while b"\0" not in self.buffer:
                if not select.select([self.receive], [], [], max(0, end-time.monotonic()))[0]:
                    raise TimeoutError(method)
                block = os.read(self.receive, 65536)
                if not block or len(self.buffer) + len(block) > 12_100_000:
                    raise RuntimeError("Plan renderer unavailable")
                self.buffer.extend(block)
            n = self.buffer.index(0)
            reply = json.loads(self.buffer[:n])
            del self.buffer[:n+1]
            if reply.get("id") == self.request_id:
                if "error" in reply or "exceptionDetails" in reply["result"]:
                    raise RuntimeError("Plan renderer failed at " + method)
                return reply["result"]

    def load(self, html):
        pages = self.call("Target.getTargets")["targetInfos"]
        target = next((p["targetId"] for p in pages if p["type"] == "page"), None)
        if target is None:
            target = self.call("Target.createTarget", url="about:blank")["targetId"]
        self.session = self.call("Target.attachToTarget", targetId=target, flatten=True)["sessionId"]
        self.call("Network.enable")
        self.call("Network.setBlockedURLs", urls=["*"])
        frame = self.call("Page.getFrameTree")["frameTree"]["frame"]["id"]
        self.call("Page.setDocumentContent", frameId=frame, html=html)
        self.window = self.call("Runtime.evaluate", expression="window")["result"]["objectId"]

    def draw(self, width, height, view):
        if (width, height) != self.size:
            self.call("Emulation.setDeviceMetricsOverride", width=width, height=height,
                      deviceScaleFactor=1, mobile=False)
            self.size = (width, height)
        # Arguments travel as protocol data, never concatenated into JavaScript.
        value = self.call("Runtime.callFunctionOn", objectId=self.window, returnByValue=True,
                          functionDeclaration="function(data){return this.paint(data)}",
                          arguments=[{"value":view}])["result"]["value"]
        frame = self.call("Page.captureScreenshot", format="png", fromSurface=True,
                          captureBeyondViewport=False)
        return dict(png=frame["data"], hits=value)

    def close(self):
        os.close(self.send)
        os.close(self.receive)
        try:
            self.browser.wait(timeout=2)
        except subprocess.TimeoutExpired:
            self.browser.terminate()
            try:
                self.browser.wait(timeout=2)
            except subprocess.TimeoutExpired:
                self.browser.kill()
                self.browser.wait()


def main():
    with tempfile.TemporaryDirectory(prefix="starflux-plan-") as profile:
        page = Page(sys.argv[1], profile)
        try:
            page.load(json.loads(sys.stdin.readline()))
            for line in sys.stdin:
                output = page.draw(**json.loads(line))
                print(json.dumps(output, separators=(",", ":")), flush=True)
        finally:
            page.close()


if __name__ == "__main__":
    main()
