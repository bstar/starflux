"""Exercise the packaged browser, private control socket and disposable owner.

Run in the pinned plans shell. No credentials, other project models or real
providers. Pass --browser /path/to/chromium for the optional headless checks.
"""

import argparse
import base64
import hashlib
import http.client
import importlib.util
import json
import os
import re
import shutil
import subprocess
import sys
import time
import uuid
from pathlib import Path
from urllib.parse import urlsplit


def install_fixture(root, env):
    """A stdio protocol peer. No credentials, model, network or real provider."""
    directory = root / "providers"
    directory.mkdir()
    program = directory / "codex"
    program.write_text(
        "#!"
        + sys.executable
        + r"""
import json, os, sys, time
from pathlib import Path

home = Path.home()
pane = os.environ["STARFLUX_PANE"]
epoch = os.environ["STARFLUX_PANE_EPOCH"]
thread = "thread-"+epoch
assert sys.argv[-3:] == ["app-server", "--listen", "stdio://"]
assert Path.cwd() == home/"one"
args = json.loads(next(a.split("=",1)[1] for a in sys.argv if a.startswith("mcp_servers.starflux_folder.args=")))
assert args[0:3] == ["--folder-mcp", str(Path.cwd()), "--plan-session"] and args[3].endswith(":"+epoch)
(home/("session-"+pane)).write_text(args[3])
events = home/("turns-"+pane)
def send(**msg):
    print(json.dumps(msg), flush=True)

def emit(method, **params):
    send(method=method, params=dict(threadId=thread, **params))

def finish():
    emit("turn/completed", turn=dict(id=turn, status="completed"))

count = 0
for line in sys.stdin:
    req = json.loads(line)
    method, ident, params = req.get("method"), req.get("id"), req.get("params",{})
    if method == "initialize":
        send(id=ident, result=dict(userAgent="protocol-fixture"))
    elif method == "thread/start":
        assert params["approvalPolicy"]=="on-request" and params["approvalsReviewer"]=="user"
        policy = "readOnly" if ":analysis-" in args[3] else "workspaceWrite"
        assert params["sandbox"] == ("read-only" if policy=="readOnly" else "workspace-write")
        send(id=ident, result=dict(thread=dict(id=thread),sandbox=dict(type=policy),
                                  approvalPolicy="on-request",approvalsReviewer="user"))
    elif method == "turn/start":
        assert params["threadId"]==thread
        count += 1
        turn = "turn-"+str(count)
        text = params["input"][0]["text"]
        with events.open("a") as out:
            print(json.dumps(text),file=out)
        if text=="Reject this turn":
            send(id=ident,error=dict(code=-32602,message="fixture rejection"))
            continue
        send(id=ident,result=dict(turn=dict(id=turn)))
        emit("item/completed", turnId=turn, item=dict(type="reasoning",text="PRIVATE_FIXTURE"))
        emit("item/completed", turnId=turn, item=dict(type="agentMessage",text="Review <markup> as text"))
        emit("item/completed", turnId=turn, item=dict(type="commandExecution",command="PRIVATE_FIXTURE",
             aggregatedOutput="PRIVATE_FIXTURE",exitCode=0,durationMs=150))
        if count==1:
            for _ in range(450):
                if (home/("finish-"+pane)).exists():
                    break
                time.sleep(.1)
            else:
                raise SystemExit("Test did not release initial turn")
        if text=="Ask me":
            send(id="question", method="item/tool/requestUserInput", params=dict(
                threadId=thread,turnId=turn,questions=[dict(id="choice",question="What should I check?")]))
        elif text=="Permission":
            send(id="permission", method="item/commandExecution/requestApproval", params=dict(
                threadId=thread,turnId=turn,command="PRIVATE_FIXTURE"))
        else:
            finish()
    elif ident == "question":
        assert req["result"]["answers"]==dict(choice=dict(answers=["Evidence"]))
        emit("serverRequest/resolved", requestId=ident)
        finish()
"""
    )
    program.chmod(0o700)
    (directory / "claude").symlink_to(program)
    env["PATH"] = str(directory) + os.pathsep + env["PATH"]
    assert shutil.which("codex", path=env["PATH"]) == str(program)


def fixture(directory, data, flux, project, library=None):
    folder = directory / project
    (folder / "alpha").mkdir(parents=True)
    (folder / "beta").mkdir()
    config = {
        "workspace": project,
        "label": project,
        "collection": None,
        "directory": str(folder),
        "host": None,
        "executable": str(flux),
        "agent": None,
        "native_terminals": True,
        "project_host": True,
    }
    encoded = json.dumps([None, str(folder)], separators=(",", ":")).encode()
    key = "dir_" + hashlib.sha256(encoded).hexdigest()[:24]
    if library is None:
        markdown = (
            "# Trial\nPlain <img src=x onerror=alert(1)> & mixed text\n# End\n" + "Résumé α\n" * 8800
        )
        proposals = []
        for name, scope, needs, hold in (
            ("Root", "alpha", [], ""),
            ("two", "alpha", ["Root"], ""),
            ("gate", "beta", [], "Confirm access"),
            ("last", "alpha/sub", [], ""),
        ):
            proposals.append(
                {
                    "key": name,
                    "milestone": "G0 · Checks",
                    "title": "Review " + name,
                    "priority": 0 if needs else 2,
                    "project": scope,
                    "brief": "Read the supplied fixture",
                    "acceptance": "Check the result",
                    "line": 4 if needs else 2,
                    "needs": needs,
                    "hold": hold,
                }
            )
        draft = {
            "document": hashlib.sha256(markdown.encode()).hexdigest(),
            "complete": True,
            "summary": "Audit <img src=x> and inspect.",
            "recommendations": ["Verify the test profile."],
            "tasks": proposals,
            "gaps": [
                {
                    "severity": "high",
                    "finding": "Missing criteria",
                    "recommendation": "Add criteria",
                    "line": 3,
                }
            ],
        }
        current = {"title": "Fixture plan", "source": "fixture.md", "markdown": markdown}
        author = {
            "pane": 0,
            "epoch": str(uuid.uuid4()),
            "focus": "",
            "provider": "Codex",
            "report": None,
        }
        item = {
            "id": 1,
            "current": current,
            "author": author,
            "draft": None,
            "analysis": {"analyzing": True, "draft": draft},
        }
        library = {"last_id": 1, "revision": 1, "entries": [item]}
    model = {
        "space": "terminals",
        "terminal_first": True,
        "terminal": 0,
        "terminals": [0],
        "terminal_epochs": {"0": str(uuid.uuid4())},
        "agents": [],
        "agent": 1,
        "split": False,
    }
    for name, value in [
        (project, config),
        (project + ".model", model),
        (project + ".folder", str(folder)),
        (key + ".plan.documents", library),
    ]:
        (data / (name + ".json")).write_text(json.dumps(value, ensure_ascii=False))
    return key


class Service:
    def __init__(self, root, flux):
        self.root, self.flux = root, flux
        self.env = {
            "HOME": str(root),
            "PATH": os.environ["PATH"],
            "LANG": "C.UTF-8",
            "XDG_DATA_HOME": str(root / "data"),
            "XDG_CONFIG_HOME": str(root / "config"),
            "XDG_RUNTIME_DIR": str(root),
            "XDG_CACHE_HOME": str(root / "cache"),
            "XDG_STATE_HOME": str(root / "state"),
            "CODEX_HOME": str(root / "codex"),
            "SHELL": shutil.which("bash"),
            "STARFLUX_AGENT_HOOKS": "0",
        }
        for name in ("LD_LIBRARY_PATH", "GST_PLUGIN_SYSTEM_PATH_1_0", "ALSA_PLUGIN_DIR"):
            if name in os.environ:
                self.env[name] = os.environ[name]
        install_fixture(root, self.env)
        self.data = root / "data/starflux/projects"
        self.data.mkdir(parents=True)
        self.key = fixture(root, self.data, flux, "one")
        self.second = fixture(root, self.data, flux, "two")
        self.base = "/plans-api/v1/"
        self.target = "folders/" + self.key + "/plans/1/"
        self.sessions = {}
        self.process = None

    def cli(self, *args, check=True):
        p = subprocess.run(
            [self.flux, "plans", *args],
            check=False,
            env=self.env,
            cwd=self.root,
            capture_output=True,
            timeout=12,
            text=True,
        )
        if check and p.returncode:
            raise AssertionError(p.stderr)
        return p

    def start(self):
        self.process = subprocess.Popen(
            [self.flux, "plans", "serve"],
            env=self.env,
            cwd=self.root,
            stdout=subprocess.PIPE,
            text=True,
        )
        line = self.process.stdout.readline()
        assert "127.0.0.1" in line, line
        self.url = line.strip().split()[-1].rstrip("/")
        self.port = urlsplit(self.url).port

    def stop(self):
        if self.process is not None and self.process.poll() is None:
            self.cli("stop")
            assert self.process.wait(14) == 0

    def call(self, path, payload=None, code=200, headers=None, actor="owner", raw=False):
        h = {"X-Starflux-Plans": "1"}
        if actor in self.sessions:
            creds = self.sessions[actor]
            h["X-Plans-Session"] = creds["session"]
            if payload is not None:
                h["X-Plans-Csrf"] = creds["csrf"]
        if payload is not None:
            h.update({"Origin": self.url, "Content-Type": "application/json"})
        if headers:
            h.update(headers)
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=35)
        try:
            conn.request(
                "GET" if payload is None else "POST",
                path if raw else self.base + path,
                None if payload is None else json.dumps(payload).encode(),
                h,
            )
            res = conn.getresponse()
            body = res.read()
            assert res.status == code, (path, res.status, code, body[:230])
            assert (
                res.headers["X-Frame-Options"] == "DENY"
                and "Access-Control-Allow-Origin" not in res.headers
            )
            if not raw:
                assert res.headers["Cache-Control"] == "no-store"
                return json.loads(body)
            return body
        finally:
            conn.close()

    def pair(self, actor="owner"):
        pair = self.call("pair/begin", {"folder": self.key}, actor=None)
        ticket = {"ticket": pair["ticket"]}
        assert self.call("pair/redeem", ticket, actor=None)["pending"]
        assert self.cli("pair", pair["code"], "--project", "two", check=False).returncode
        self.cli(
            "pair",
            pair["code"],
            "--project",
            "one",
            *(["--read-only"] if actor == "viewer" else []),
        )
        grant = self.call("pair/redeem", ticket, actor=None)
        self.call("pair/redeem", ticket, code=410, actor=None)
        self.sessions[actor] = grant

    def snapshot(self):
        return self.call(self.target + "snapshot")

    def preview(self, action, code=200, revision=None, actor="owner"):
        request = {
            "folder": self.key,
            "plan": 1,
            "expected": revision or self.snapshot()["revision"],
            "action": action,
        }
        return self.call("intents/preview", request, code=code, actor=actor)

    def confirmation(self, preview):
        return {
            "operation_id": str(uuid.uuid4()),
            "confirmation_id": preview["confirmation_id"],
            "display_digest": preview["display_digest"],
        }

    def perform(self, action):
        body = self.confirmation(self.preview(action))
        outcome = self.call("operations", body)
        assert self.call("operations", body)["operation_id"] == outcome["operation_id"]
        assert outcome["status"] in ("applied", "queued", "acknowledged", "claimed"), outcome
        return outcome

    def until(self, predicate, timeout=18):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            if value := predicate():
                return value
            time.sleep(0.15)
        raise AssertionError("Timed out waiting for the fixture")

    def check_ticket_planning(self):
        original = self.snapshot()
        assert original["planning"] == {"revision": 0, "tickets": {}}
        fields = {
            "epic": "Infrastructure",
            "feature": "Worker access",
            "story": "Review <img src=x> & approve",
            "kind": "Testing",
            "risk": "Critical",
            "points": 5,
            "sprint": "Sprint 1",
        }
        edit = {"type": "plan_tickets", "keys": ["Root"], "patch": fields}
        self.preview(edit, actor="viewer", code=403)
        self.preview(dict(edit, keys=["Root", "Root"]), code=422)
        self.preview(dict(edit, keys=["Root", "unknown"]), code=422)
        for bad in ({"kind": "Done"}, {"risk": "Severe"}, {"points": 4}, {"story": "x" * 161}):
            self.preview(dict(edit, patch=bad), code=422)
        race = self.confirmation(self.preview(edit))
        assert self.snapshot()["planning"] == original["planning"]
        self.perform(edit)
        self.call("operations", race, code=409)
        self.preview(edit, code=422)
        self.perform(dict(edit, keys=["Root", "two"], patch={"sprint": "Sprint 2"}))
        after = self.snapshot()
        assert after["planning"]["tickets"]["Root"] == dict(fields, sprint="Sprint 2")
        assert after["planning"]["tickets"]["two"]["points"] is None
        assert after["planning"]["revision"] == 2 and after["revision"] != original["revision"]
        assert after["cursor"] != original["cursor"]
        for key in ("library_revision", "queue_revision", "tasks", "analysis", "runs"):
            assert after[key] == original[key], key
        assert self.call(self.target + "snapshot", actor="viewer")["planning"] == after["planning"]
        print(
            "PASS proposal planning, read-only grants, atomic bulk edits and stale confirmations",
            flush=True,
        )

    def check_ticket_links(self):
        links = {"type": "set_prerequisites", "task": 1, "needs": [4]}
        hold = {"type": "set_hold", "task": 1, "note": "Review with owner"}
        self.preview(links, actor="viewer", code=403)
        self.preview(hold, actor="viewer", code=403)
        self.preview(dict(hold, note=""), code=422)
        self.preview(dict(hold, note="x" * 257), code=422)
        for invalid in ([1], [2], [4, 4], [9999]):
            self.preview(dict(links, needs=invalid), code=422)
        self.perform(links)
        tasks = {t["id"]: t for t in self.snapshot()["tasks"]}
        assert tasks[1]["rank"]["waiting"] == [4] and tasks[4]["rank"]["priority"] == 0
        self.preview(dict(links, task=4, needs=[2]), code=422)
        self.perform(dict(links, needs=[]))
        self.perform(hold)
        self.preview(hold, code=422)
        assert 1 not in self.snapshot()["suggested"]
        self.perform({"type": "release_hold", "task": 1, "note": "Checked"})
        assert self.snapshot()["suggested"] == [1]
        print("PASS cycle checks, inherited priority, readiness and owner blockers", flush=True)

    def check(self):
        index = self.call("/", raw=True).decode()
        assert "Fixture plan" not in index
        src = re.search('src="(/assets/[^"]+/plans.js)"', index)[1]
        assert b"pair/begin" in self.call(src, raw=True)
        self.call("/../../etc/passwd", raw=True, code=400)
        self.call("folders", code=401)
        self.call("folders", headers={"Origin": "https://example.invalid"}, code=403)
        self.call("folders", headers={"Host": "example.invalid"}, code=403)
        self.call("pair/begin", {"folder": self.key}, headers={"Origin": "null"}, code=403)
        self.pair()
        self.pair("viewer")
        self.call("intents/preview", {}, headers={"X-Plans-Csrf": "wrong"}, code=401)
        self.call("folders/" + self.second + "/plans/1/snapshot", code=403)
        assert len(self.call("folders")["folders"]) == 1
        self.preview({"type": "approve_analysis"}, actor="viewer", code=403)
        snap = self.snapshot()
        assert not snap["tasks"] and snap["coverage"]["draft"]["mapped"] == 2
        assert "terminal_commands" not in json.dumps(snap) and "epoch" not in json.dumps(snap)
        page = self.call(self.target + "source/" + snap["document"]["digest"] + "/0")
        assert page["next_offset"]
        end = self.call(
            self.target + "source/" + snap["document"]["digest"] + "/" + str(page["next_offset"])
        )
        assert end["next_offset"] is None and end["first_line"] > 1
        assert (
            hashlib.sha256((page["markdown"] + end["markdown"]).encode()).hexdigest()
            == snap["document"]["digest"]
        )
        self.call(self.target + "source/bad/0", code=409)
        self.preview({"type": "create_tasks", "keys": ["two"]}, code=422)
        self.check_ticket_planning()
        first = self.confirmation(self.preview({"type": "approve_analysis"}))
        other = self.confirmation(self.preview({"type": "approve_analysis"}))
        self.call("operations", first)
        self.call("operations", other, code=409)
        self.call("operations", dict(first, display_digest="changed"), code=409)
        self.call("operations", dict(first, operation_id=str(uuid.uuid4())), code=409)
        assert not self.snapshot()["tasks"]
        assert self.snapshot()["analysis"]["accepted"]["complete"]
        self.perform({"type": "decide_gap", "index": 0, "resolved": True, "note": "Audited"})
        self.perform({"type": "create_tasks", "keys": ["two", "gate", "last"]})
        snap = self.snapshot()
        assert len(snap["tasks"]) == 4
        assert snap["suggested"] == [1]
        assert snap["analysis"]["resolved"] == [0]
        assert snap["tasks"][0]["rank"]["priority"] == 0
        self.check_ticket_links()
        self.preview({"type": "assign", "tasks": [1, 4], "focus": "", "provider": "codex"}, code=422)
        self.preview({"type": "assign", "tasks": [2], "focus": "", "provider": "codex"}, code=422)
        self.preview({"type": "assign", "tasks": [1], "focus": "", "provider": "shell"}, code=422)
        self.perform({"type": "release_hold", "task": 3, "note": "Fixture access confirmed"})
        self.preview(
            {"type": "release_hold", "task": 3, "note": "Still confirmed"},
            code=422,
            revision=snap["revision"],
        )
        assert self.snapshot()["suggested"] == [1, 3]
        print(
            "PASS pairing, isolation, source pages, approval, conflict, holds and inherited rank",
            flush=True,
        )
        self.cli("revoke")
        self.call("folders", code=401)
        self.pair()
        assert self.call("operations/" + first["operation_id"])["status"] == "applied"
        assert len(self.call(self.target + "receipts")["receipts"]) == 10
        self.pair("viewer")
        self.call(self.target + "receipts", code=404, actor="viewer")

    def report(self, pane, name, data, denied=False):
        session = (self.root / ("session-" + str(pane))).read_text()
        req = {
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {"name": name, "arguments": data},
        }
        p = subprocess.run(
            [self.flux, "--folder-mcp", self.root / "one", "--plan-session", session],
            env=self.env,
            cwd=self.root,
            capture_output=True,
            text=True,
            input=json.dumps(req) + "\n",
            check=True,
            timeout=12,
        )
        result = json.loads(p.stdout)["result"]
        assert bool(result.get("isError")) == denied, result
        if not denied:
            return json.loads(result["content"][0]["text"])

    def check_workers(self):
        def run(task, phase=None):
            def match():
                return next(
                    (
                        r
                        for r in self.snapshot()["runs"]
                        if r["task"] == task and (not phase or r["phase"] == phase)
                    ),
                    None,
                )

            return self.until(match)

        def signal(r, kind="message", text=None, **kwargs):
            action = dict(type=kind, run=r["id"], target=r["target"], **kwargs)
            if text is not None:
                action.update(text=text, revise=kwargs.get("revise", False))
            return action

        def receipt(result, status="acknowledged"):
            url = "operations/" + result["operation_id"]
            self.until(lambda: self.call(url)["status"] == status)

        def turns(pane):
            return [json.loads(s) for s in (self.root / f"turns-{pane}").read_text().splitlines()]

        original = json.loads((self.data / "one.model.json").read_text())
        batch = self.perform({"type": "assign", "tasks": [1, 3], "focus": "", "provider": "codex"})
        assert [r["status"] for r in batch["rows"]] == ["started", "started"], batch
        first, other = run(1, "working"), run(3, "working")
        pane, second = first["pane"], other["pane"]
        assert pane != second and first["target"] != other["target"]
        receipt_file = self.data.parent / "plans/operations" / (batch["operation_id"] + ".json")
        uncertain = json.loads(receipt_file.read_text())
        uncertain["status"] = "unknown"
        for row in uncertain["rows"]:
            row["status"] = "reserved"
        receipt_file.write_text(json.dumps(uncertain))
        recovered = self.call("operations/" + batch["operation_id"])
        assert recovered["status"] == "applied" and all(
            r["status"] == "observed" for r in recovered["rows"]
        )
        model = json.loads((self.data / "one.model.json").read_text())
        assert all(model.get(k) == original.get(k) for k in ("space", "terminal", "split"))
        assert len(turns(pane)) == 1 and "task #1" in turns(pane)[0]
        assert len(turns(second)) == 1 and "task #3" in turns(second)[0]
        assert "report_evidence" in turns(pane)[0]
        self.until(lambda: any(ev["kind"] == "command" for ev in self.snapshot()["events"]))
        assert "PRIVATE_FIXTURE" not in json.dumps(self.snapshot())
        self.preview(dict(signal(first, text="Stale"), target=other["target"]), code=422)
        msg = self.perform(signal(first, text="Withdraw this"))
        self.preview(signal(first, text="No second message"), code=422)
        self.perform(signal(first, "withdraw", operation=msg["operation_id"]))
        receipt(msg, "withdrawn")
        canceled = self.perform(signal(first, text="Revoked while busy"))
        self.cli("revoke")
        self.pair()
        receipt(canceled, "rejected")
        self.stop()
        self.start()
        self.pair()
        assert run(1, "working")["target"] == first["target"]
        msg = self.perform(signal(first, text="Ask me"))
        (self.root / f"finish-{pane}").touch()
        receipt(msg)
        question = run(1, "question")
        assert question["question"] == "What should I check?"
        self.preview(signal(first, text="Old question"), code=422)
        receipt(self.perform(signal(question, text="Evidence")))
        idle = run(1, "idle")
        assert turns(pane)[1:] == ["Ask me"] and len(turns(second)) == 1
        print(
            "PASS native terminals with isolated protocol fixtures, withdrawal, restart, targeted follow-up and question",
            flush=True,
        )
        self.report(pane, "report_progress", {"state": "review", "note": "Fixture review"})
        self.preview({"type": "accept_result", "task": 1, "evidence": []}, code=422)
        proof = {
            "name": "One",
            "outcome": "passed",
            "procedure": "Check the fixture",
            "revision": "f1",
            "detail": "Checked",
        }
        first_check = self.report(pane, "report_evidence", proof)["event"]
        self.preview({"type": "accept_result", "task": 1, "evidence": [first_check]})
        receipt(self.perform(signal(idle, text="Reject this turn", revise=True)), "rejected")
        idle = run(1, "idle")
        assert idle["report"][0] == "review"
        receipt(self.perform(signal(idle, text="Please revise", revise=True)))
        idle = run(1, "idle")
        assert idle["report"] is None
        self.report(pane, "report_progress", {"state": "review", "note": "Revised"})
        self.preview({"type": "accept_result", "task": 1, "evidence": [first_check]}, code=422)
        next_check = self.report(pane, "report_evidence", dict(proof, revision="f2"))["event"]
        failed = self.report(
            pane, "report_evidence", dict(proof, revision="f2", name="Two", outcome="failed")
        )["event"]
        log = self.report(
            pane, "report_evidence", dict(proof, revision="f2", name="Log", outcome="artifact")
        )["event"]
        proof_ids = [first_check, next_check, failed, log]
        self.preview({"type": "accept_result", "task": 1, "evidence": proof_ids}, code=422)
        proof_ids.append(
            self.report(pane, "report_evidence", dict(proof, revision="f2", name="Two"))["event"]
        )
        self.perform({"type": "accept_result", "task": 1, "evidence": proof_ids})
        self.report(pane, "report_evidence", proof, denied=True)
        assert 2 in self.snapshot()["suggested"]
        self.preview(signal(idle, text="After acceptance"), code=422)
        (self.root / f"finish-{second}").touch()
        receipt(self.perform(signal(run(3, "idle"), text="Permission")))
        native = run(3, "approval")
        assert "PRIVATE_FIXTURE" not in json.dumps(self.snapshot())
        self.preview(signal(native, text="approve"), code=422)
        for target in (idle, native):
            receipt(self.perform(signal(target, "stop")))
            run(target["task"], "ended")
        print(
            "PASS scoped evidence, request changes, owner acceptance, native-only permissions and stop",
            flush=True,
        )

    def check_analysis(self):
        before = self.snapshot()
        report = before["analysis"]["accepted"]
        row = self.perform({"type": "analyze", "focus": "Exercise two analysis batches"})["rows"][0]

        def analyst(phase):
            return self.until(
                lambda: next(
                    (
                        r
                        for r in self.snapshot()["runs"]
                        if r["id"] == row["run"] and r["phase"] == phase
                    ),
                    None,
                )
            )

        current = analyst("working")
        pane = current["pane"]
        assert current["task"] is None
        request = {
            "summary": "Incomplete draft",
            "recommendations": report["recommendations"],
            "gaps": report["gaps"],
            "tasks": report["tasks"][:1],
            "complete": False,
        }
        assert self.report(pane, "submit_analysis", request)["status"] == "collecting"
        snap = self.snapshot()
        assert not snap["analysis"]["draft"]["complete"] and snap["tasks"] == before["tasks"]
        self.preview({"type": "approve_analysis"}, code=422)
        final = {
            "summary": "Complete draft",
            "append": True,
            "complete": True,
            "recommendations": [],
            "gaps": [],
            "tasks": report["tasks"][1:],
        }
        assert self.report(pane, "submit_analysis", final)["status"] == "awaiting_owner_review"
        (self.root / f"finish-{pane}").touch()
        current = analyst("idle")
        self.perform({"type": "stop", "run": current["id"], "target": current["target"]})
        analyst("ended")
        self.perform({"type": "approve_analysis"})
        snap = self.snapshot()
        assert (
            snap["analysis"]["accepted"]["summary"] == "Complete draft"
            and snap["tasks"] == before["tasks"]
        )
        assert not snap["analysis"]["resolved"]
        assert len([e for e in snap["events"] if e["kind"] == "analysis"]) == 2
        self.report(pane, "submit_analysis", final, denied=True)
        print(
            "PASS read-only analyst, provisional batches, final summary, approval and preserved queue",
            flush=True,
        )


def browser_check(service, executable, library, capture):
    spec = importlib.util.spec_from_file_location(
        "plan_renderer", Path(__file__).with_name("plan_renderer.py")
    )
    renderer = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(renderer)
    folder = "playtronics" if library else "one"
    key = (
        fixture(service.root, service.data, service.flux, folder, json.loads(library.read_text()))
        if library
        else service.key
    )
    profile = service.root / "profile"
    profile.mkdir()
    page = renderer.Page(str(executable), str(profile), test_loopback=True)

    def js(expression):
        return page.call("Runtime.evaluate", expression=expression, returnByValue=True)["result"].get(
            "value"
        )

    def wait(condition):
        return service.until(lambda: js(condition), timeout=8)

    def click(op, key=None):
        selector = '[data-op="' + op + '"]'
        if key is not None:
            selector += '[data-key="' + str(key) + '"]'
        button = "document.querySelector(" + json.dumps(selector) + ")"
        assert js("!!" + button), selector
        js(button + ".click()")

    def fill(name, value, event="change"):
        assert js(f"""(() => {{
            const el = document.getElementById({json.dumps(name)});
            if (!el) return false;
            el.value = {json.dumps(value)};
            el.dispatchEvent(new Event({json.dumps(event)}, {{bubbles:true}}));
            return true;
        }})()"""), name

    def shot(name):
        if capture:
            time.sleep(0.15)
            png = page.call(
                "Page.captureScreenshot",
                format="png",
                fromSurface=True,
                captureBeyondViewport=False,
            )
            (capture / (name + ".png")).write_bytes(base64.b64decode(png["data"]))

    def size(w, h):
        page.call(
            "Emulation.setDeviceMetricsOverride",
            width=w,
            height=h,
            deviceScaleFactor=1,
            mobile=False,
        )

    try:
        target = next(
            t["targetId"] for t in page.call("Target.getTargets")["targetInfos"] if t["type"] == "page"
        )
        page.session = page.call("Target.attachToTarget", targetId=target, flatten=True)["sessionId"]
        page.call("Page.enable")
        page.call(
            "Page.addScriptToEvaluateOnNewDocument",
            source="""
          window.testErrors=[];
          addEventListener('error',e=>testErrors.push(String(e.message)));
          addEventListener('unhandledrejection',e=>testErrors.push(String(e.reason)));
        """,
        )
        size(1440, 960)
        page.call("Page.navigate", url=service.url + "/plans/" + key + "/1")
        code = wait('document.querySelector(".pair-code")?.textContent')
        assert code.isascii() and code.isdigit() and len(code) == 8
        shot("pair")
        # The headless test profile has no display, desktop clipboard or live user session.
        page.call("Page.bringToFront")
        page.call(
            "Runtime.evaluate",
            expression='document.querySelector("[data-op=copy-code]").click()',
            userGesture=True,
        )
        wait('document.querySelector("#copy-status").textContent.includes("Copied")')
        shot("pair-copied")
        page.call("Browser.grantPermissions", origin=service.url, permissions=["clipboardReadWrite"])
        try:
            copied = page.call(
                "Runtime.evaluate",
                expression="navigator.clipboard.readText()",
                awaitPromise=True,
                returnByValue=True,
            )
            assert copied["result"]["value"] == code
        finally:
            page.call("Browser.resetPermissions")
        size(320, 690)
        js("navigator.clipboard.writeText = () => Promise.reject(new Error('Denied'))")
        click("copy-code")
        wait('document.querySelector("#copy-status").textContent.includes("Ctrl+C")')
        assert js("window.getSelection().toString()") == code
        assert js(
            "document.querySelector('.pair-box').scrollWidth <= document.querySelector('.pair-box').clientWidth"
        )
        assert js("document.querySelector('.pair-screen').scrollWidth <= innerWidth")
        shot("pair-manual")
        size(1440, 960)
        assert not js("testErrors")
        print("PASS eight-digit clipboard copy and narrow-screen manual fallback", flush=True)
        service.cli("pair", code, "--project", folder, "--read-only")
        wait('!!document.querySelector(".sb-card")')
        assert js('document.title.startsWith("star/FLUX · ")')
        assert js('document.querySelectorAll(".sb-mark,.sb-card[draggable=true]").length') == 0
        shot("board-readonly")
        click("board-ticket")
        assert js('!document.querySelector("[data-op=board-edit]")')
        click("dismiss")
        click("board-sprint")
        assert js('!document.querySelector("[data-op=board-review-sprint]")')
        click("dismiss")
        click("board-view", "hierarchy")
        page.call("Page.reload", ignoreCache=True)
        code = wait('document.querySelector(".pair-code")?.textContent')
        service.cli("pair", code, "--all")
        wait('!!document.querySelector(".sb-tree")')
        click("board-view", "cards")
        print("PASS read-only board, sprint preview and hierarchy bookmark", flush=True)
        wait('!!document.querySelector(".layout")')
        assert js('document.querySelectorAll("img,script:not([src])").length') == 0
        wait('document.fonts.status==="loaded"')
        assert js("document.fonts.check('500 14px \"IBM Plex Sans\"')")
        assert js('document.querySelector(".brand").textContent') == "star/FLUX"
        assert js('document.querySelector(".workspace strong").textContent') == folder
        assert js('document.querySelector("main").dataset.page') == "board"
        total = js('document.querySelectorAll(".sb-card").length')
        assert total > 0
        shot("board")
        click("board-view", "hierarchy")
        assert js('document.querySelectorAll(".sb-node[data-level]").length') >= 3
        shot("hierarchy")
        click("board-expand")
        assert not js('document.querySelector(".sb-leaf") !== null')
        click("board-expand")
        assert js('document.querySelectorAll(".sb-leaf").length') == total
        click("board-scope")
        assert js('!!document.querySelector(".sb-scope")')
        click("board-path", "[]")
        for group in ("epic", "risk", "sprint", "workflow", "kind"):
            fill("board-by", group)
            assert js('document.querySelector(".sb-deck").dataset.by') == group
            assert js('document.querySelectorAll(".sb-card").length') == total
        fill("board-search", "empty-result-˂-unique", "input")
        assert js('!!document.querySelector(".sb-no-results")')
        click("board-reset")
        click("board-ticket")
        assert js('document.querySelectorAll(".sb-paths button").length') == 3
        shot("ticket")
        click("dismiss")
        if library:
            assert js("document.querySelectorAll('.group-link').length") > 1
            click("page", "analysis")
            shot("summary")
        warnings = []
        for w, h in (
            (1812, 1920),
            (1440, 960),
            (1280, 800),
            (1024, 768),
            (820, 1180),
            (768, 1024),
            (390, 844),
            (320, 690),
        ):
            size(w, h)
            for route in (
                "board",
                "analysis",
                "overview",
                "agents",
                "tasks",
                "map",
                "inbox",
                "plan",
                "log",
            ):
                click("page", route)
                wait('document.querySelector("main").dataset.page===' + json.dumps(route))
                overflow = js("""['body','main','.page-head','.canvas','.bar','.right-rail','.task-list','.run-panel']
                  .filter(s=>{const e=document.querySelector(s);return e&&e.clientWidth&&e.scrollWidth>e.clientWidth+2})""")
                if route == "board":
                    overflow += js("""[...document.querySelectorAll(
                      '.sb-branch,.sb-stat,.sb-card,.sb-cap,.sb-card-bottom,.sb-epic,.sb-id,.sb-title,.sb-controls'
                    )].filter(e=>e.clientWidth&&e.scrollWidth>e.clientWidth+2).map(e=>e.className)""")
                    if w in (390, 320):
                        click("board-lane", "1")
                        assert (
                            js('document.querySelector(".sb-column[data-current=true]").dataset.lane')
                            == "Chore"
                        )
                if overflow:
                    warnings.append((w, route, overflow))
                if (
                    w == 1440 and route in ("board", "overview", "tasks", "map", "analysis", "plan")
                ) or (w in (390, 1812) and route in ("board", "analysis", "overview")):
                    shot(route + "-" + str(w))
        size(1280, 900)
        click("page", "analysis")
        click("tab", "Gaps")
        wait('!!document.querySelector(".gap-row")')
        shot("gaps")
        click("tab", "Coverage")
        click("page", "plan")
        js('document.querySelector(".source-link:last-child").click()')
        assert js('!!document.querySelector(".doc-text")')
        click("theme")
        assert js('document.documentElement.dataset.theme==="light"')
        click("page", "tasks")
        click("search")
        assert js('document.getElementById("matches").childElementCount>0')
        click("dismiss")
        if library:
            click("page", "analysis")
            click("tab", "Summary")
            click("approve")
            wait('!!document.querySelector("[data-op=commit]")')
            shot("approve")
            click("dismiss")
        else:
            click("assign")
            wait('!!document.querySelector("[data-op=assign-preview]")')
            click("assign-preview")
            wait('!!document.querySelector("[data-op=commit]")')
            click("dismiss")
        assert js("window.testErrors") == [], js("window.testErrors")
        print("Browser layout checks", 72, "overflow", warnings, flush=True)
        assert not warnings, warnings
        print(
            "PASS Kaleidoscope workspace, local fonts, task search, navigation and preview",
            flush=True,
        )
        if library:
            click("switcher")
            wait('!!document.querySelector("[data-op=switch]")')
            click("switch", service.key + "/1")
            wait('document.title.includes("Fixture plan")&&!!document.querySelector(".layout")')
        click("theme")
        click("page", "board")
        fill("board-by", "workflow")
        shot("workflow")
        assert js('document.querySelectorAll(".sb-column").length') == 6
        assert js('document.querySelectorAll("img").length') == 0
        click("board-mark", "two")
        click("board-assign")
        wait('!!document.querySelector("[data-assign=two]:checked")')
        click("dismiss")
        click("board-clear")
        fill("board-by", "kind")
        js("""(() => {
          const card=document.querySelector('[data-ticket=two]');
          const lane=document.querySelector('.sb-column[data-lane=Testing]');
          const options={dataTransfer:new DataTransfer(),bubbles:true,cancelable:true};
          card.dispatchEvent(new DragEvent('dragstart',options));
          lane.dispatchEvent(new DragEvent('dragover',options));
          lane.dispatchEvent(new DragEvent('drop',options));
          card.dispatchEvent(new DragEvent('dragend',options));
        })()""")
        wait('!!document.querySelector("[data-op=commit]")')
        assert "Testing" in js('document.querySelector("#dlg").innerText')
        click("dismiss")
        assert service.snapshot()["planning"]["tickets"]["two"]["kind"] is None
        click("board-ticket", "two")
        click("board-deps", "two")
        assert js('document.querySelectorAll("[data-dep] input:checked").length') == 1
        js('document.querySelector("[data-dep] input:checked").click()')
        click("board-review-deps")
        wait('!!document.querySelector("[data-op=commit]")')
        assert "Remove" in js('document.querySelector("#dlg").innerText')
        click("dismiss")
        click("board-ticket", "two")
        click("sethold", "two")
        fill("decision", "Check with project owner", "input")
        click("note-preview")
        wait('!!document.querySelector("[data-op=commit]")')
        click("dismiss")
        click("board-mark", "two")
        click("board-sprint")
        fill("sprint-name", "Sprint 3", "input")
        fill("sprint-capacity", "1", "input")
        assert js('!!document.querySelector(".sb-over")')
        shot("sprint")
        click("board-review-sprint")
        wait('!!document.querySelector("[data-op=commit]")')
        click("commit")
        wait('document.querySelector("[data-ticket=two]")?.innerText.includes("Sprint 3")')
        click("board-ticket", "two")
        click("board-edit", "two")
        for field, value in (
            ("kind", "Testing"),
            ("points", "8"),
            ("risk", "High"),
            ("epic", "Browser"),
            ("feature", "Planning"),
            ("story", "Review <img src=x> + changes"),
        ):
            fill("edit-" + field, value)
        shot("ticket-edit")
        click("board-review")
        wait('!!document.querySelector("[data-op=commit]")')
        click("commit")
        wait('document.querySelector("[data-ticket=two]")?.dataset.kind==="Testing"')
        ticket = service.snapshot()["planning"]["tickets"]["two"]
        assert ticket["sprint"] == "Sprint 3" and ticket["points"] == 8
        assert ticket["feature"] == "Planning" and ticket["risk"] == "High"
        click("board-view", "hierarchy")
        assert js('document.querySelectorAll("img").length') == 0
        click("board-view", "cards")
        fill("board-sprint", "+Sprint 3")
        assert js('document.querySelectorAll(".sb-card").length') == 1
        fill("board-sprint", "")
        print(
            "PASS hierarchy, sprint preview, saved edits, escaping and dependency navigation",
            flush=True,
        )
        click("options")
        wait('document.querySelectorAll(".receipt-row").length>5')
        click("receipt")
        wait('document.querySelector("#dlg-title")?.textContent==="Operation receipt"')
        click("dismiss")
        click("page", "tasks")
        click("task", "two")
        click("assign", "two")
        wait('!!document.querySelector("[data-op=assign-preview]:enabled")')
        click("assign-preview")
        wait('!!document.querySelector("[data-op=commit]:enabled")')
        assert "task #2" in js('document.querySelector("dialog").innerText')
        shot("assignment")
        click("commit")
        wait(
            '!!document.querySelector("#message") && document.querySelector(".target")?.innerText.includes("Next turn")'
        )
        assert len([r for r in service.snapshot()["runs"] if r["task"] == 2]) == 1
        current = next(r for r in service.snapshot()["runs"] if r["task"] == 2)
        pane = current["pane"]
        assert js('document.querySelector("#message").dataset.run') == current["id"]

        def compose(text):
            js(
                """((v)=>{const f=document.getElementById("message");f.focus();f.value=v;
                        f.dispatchEvent(new Event("input",{bubbles:true}))})("""
                + json.dumps(text)
                + ")"
            )

        def send():
            click("prepare")
            wait('!!document.querySelector("[data-op=commit]:enabled")')
            click("commit")

        compose("Ask me")
        service.report(pane, "report_progress", {"state": "working", "note": "Inspecting fixture"})
        wait('document.querySelector("#thread")?.innerText.includes("Inspecting fixture")')
        assert js('document.activeElement.id==="message"&&document.activeElement.value==="Ask me"')
        assert not js('document.querySelector("markup")!==null')
        click("page", "overview")
        click("run", current["id"])
        assert js('document.querySelector("#message").value') == "Ask me"
        shot("agents-active")
        send()
        wait('!!document.querySelector("[data-op=withdraw]")')
        (service.root / f"finish-{pane}").touch()
        wait('document.querySelector(".target")?.innerText.includes("Reply")')
        assert js('document.querySelector("#message").value') == ""
        shot("question")
        compose("Evidence")
        send()
        wait('document.querySelector(".target")?.innerText.includes("New turn")')
        service.report(
            pane,
            "report_evidence",
            {
                "name": "Integration",
                "outcome": "passed",
                "procedure": "Exercise input",
                "revision": "fixture-test",
                "detail": "Correct destination",
            },
        )
        service.report(pane, "report_progress", {"state": "review", "note": "Ready for inspection"})
        wait('!!document.querySelector("[data-op=review]")')
        click("page", "inbox")
        click("attention", current["id"])
        click("review", current["id"])
        shot("review")
        click("result-preview")
        wait('!!document.querySelector("#evidence-ok")')
        assert js('document.querySelector("[data-op=commit]").disabled')
        js('document.querySelector("#evidence-ok").click()')
        click("commit")
        service.until(
            lambda: any(t["id"] == 2 and t["stage"] == "done" for t in service.snapshot()["tasks"])
        )
        click("page", "agents")
        click("run", current["id"])
        wait('!!document.querySelector("[data-op=manage]")')
        click("manage", current["id"])
        click("stop", current["id"])
        wait('!!document.querySelector("[data-op=commit]:enabled")')
        click("commit")
        service.until(
            lambda: any(
                r["id"] == current["id"] and r["phase"] == "ended" for r in service.snapshot()["runs"]
            )
        )
        assert js("window.testErrors") == [], js("window.testErrors")
        print(
            "PASS browser assignment, live draft, next-turn, reply, evidence, result and stop",
            flush=True,
        )
    except Exception:
        shot("failure")
        print(
            "Browser error",
            js("window.testErrors"),
            "heading",
            js('document.querySelector("h1")?.textContent'),
            "toast",
            js('document.getElementById("toast")?.innerText'),
            flush=True,
        )
        raise
    finally:
        page.close()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("flux", type=Path)
    parser.add_argument("--browser", type=Path)
    parser.add_argument("--library", type=Path, help="Optional private copy for browser display checks")
    parser.add_argument("--capture", type=Path, help="Existing private directory for browser captures")
    args = parser.parse_args()
    os.umask(0o077)
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    from proof_directory import ProofDirectory

    with ProofDirectory(prefix="sfplans-", dir="/tmp") as folder:
        service = Service(Path(folder), args.flux.resolve(strict=True))
        try:
            service.start()
            service.check()
            service.stop()
            service.start()
            service.call("folders", code=401)
            service.pair()
            assert len(service.snapshot()["tasks"]) == 4
            assert service.snapshot()["planning"]["tickets"]["Root"]["points"] == 5
            print("PASS restart, revocation, durable queue and saved ticket planning", flush=True)
            service.check_workers()
            service.check_analysis()
            if args.browser:
                browser_check(service, args.browser, args.library, args.capture)
        finally:
            service.stop()


if __name__ == "__main__":
    main()
