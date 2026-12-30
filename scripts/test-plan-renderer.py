"""Test the bundled HTML, Chromium pipe, bounds and updates with real Rust views.

Pass a pinned Chromium executable and a STARFLUX_PLAN_IMAGES directory after
running cargo test dashboard_model. No account, profile, server or network.
"""
import base64
import json
from pathlib import Path
import statistics
import struct
import subprocess
import sys
import time

root = Path(__file__).resolve().parent.parent
folder = Path(sys.argv[2])
fixtures = sorted(folder.glob("board-*.json"))
assert len(fixtures) >= 32
elapsed = []
with subprocess.Popen([sys.executable, "-IB", root/"scripts/plan_renderer.py", sys.argv[1]],
                      stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as process:
    print(json.dumps((root/"design/plan.html").read_text()), file=process.stdin)
    for path in fixtures:
        payload = json.loads(path.read_bytes())
        v = payload["view"][0]
        width, height = payload["width"], payload["height"]
        start = time.monotonic()
        print(json.dumps(payload), file=process.stdin, flush=True)
        frame = json.loads(process.stdout.readline())
        elapsed.append((time.monotonic()-start)*1000)
        png = base64.b64decode(frame["png"], validate=True)
        assert struct.unpack(">II", png[16:24]) == (width,height)
        path.with_suffix(".png").write_bytes(png)
        hits = frame["hits"]
        nonempty = {a for a,*_ in hits}
        required = {"close", *(b["action"] for b in v["buttons"] + v["tools"]),
                    *("filter:"+str(i) for i in range(len(v["counts"]))),
                    *("row:"+str(i+v["start"]) for i in range(len(v["rows"])))}
        assert required.issubset(nonempty), (path,required-nonempty)
        for action,x,y,w,h in hits:
            assert 0 <= x < x+w <= width and 0 <= y < y+h <= height
            px,py=x+w//2,y+h//2
            top = [a for a,l,t,r,b in hits if l <= px < l+r and t <= py < t+b][-1]
            assert top == action, (path,action,top)
    # Text from a plan is never interpreted as HTML or event markup.
    v["dashboard"]["title"] = '</h1><button data-action="delete">danger</button>'
    v["dashboard"]["source"] = "Ω" * 512
    print(json.dumps(payload), file=process.stdin, flush=True)
    extra = json.loads(process.stdout.readline())
    assert "delete" not in [h[0] for h in extra["hits"]]
    process.stdin.close()
    assert process.wait(timeout=8) == 0
print(f"{len(fixtures)} views verified. Cold {elapsed[0]:.0f}ms. Warm median {statistics.median(elapsed[1:]):.0f}ms.")
