"""Exercise the real folder controller and two independent plan views.

Called by test-folders.py inside its disposable model and fake-provider PATH.
"""
import json
import os
import sys
import time
import tomllib
from pathlib import Path


def check_picker(root, flux, workspace, projects, launch, greet, wait):
    """Exercise the real native controllers with an isolated STAR/FOLD adapter."""
    config = root / "config/xdg-desktop-portal-termfilechooser/config"
    config.parent.mkdir(parents=True, exist_ok=True)
    adapter = root / "providers/fold-picker"
    adapter.write_text("#!" + sys.executable + """
import sys, time
from pathlib import Path
assert len(sys.argv) == 6
reply = Path(sys.argv[5])
if reply.parent.name.startswith("starflux-folder-"):
    assert sys.argv[1:4] == ["0", "1", "0"]
else:
    assert reply.parent.name.startswith("starflux-plan-")
    assert sys.argv[1:4] == ["0", "0", "0"]
    assert Path(sys.argv[4]) == Path.home() / "Demo folder"
assert reply.is_absolute() and reply.parent.stat().st_mode & 0o777 == 0o700
reply.with_name("ready").write_text(sys.argv[4])
for _ in range(500):
    if reply.exists():
        break
    time.sleep(.025)
else:
    sys.exit(2)
""")
    adapter.chmod(0o700)
    config.write_text(f"[filechooser]\ncmd={adapter}\n")
    source = root / "External plan Ω.md"
    source.write_text("# External draft\n## Direction\nReview me.")
    viewers = []
    inputs = {}

    def page(view, title, action=None, condition=lambda: True):
        return wait(lambda v: (v.get("project_plan") or {}).get("title") == title
                    and condition(), action, view)

    def choose(view, action, *, folder=False):
        pattern = "starflux-folder-*" if folder else "starflux-plan-*"
        previous = set(root.glob(pattern))
        def ready():
            return any((p / "ready").is_file() and (p / "ready").stat().st_size
                       for p in set(root.glob(pattern)) - previous)
        if folder:
            if action == "ctrl+b":
                inputs[view](kind="key", code="char:b", modifiers=2)
                action = None
            wait(lambda v: v["modal_open"] and ready(), action, view)
        else:
            page(view, "Choose a plan", action, ready)
        directory, = set(root.glob(pattern)) - previous
        return directory / "selection"

    first, second = "v-picker-a", "v-picker-b"
    for view in [first, second]:
        child = launch(flux, "--graphical-relay", workspace + "@" + view,
                       WAYLAND_DISPLAY="private-test-display", STARFLUX_NATIVE_POINTERS="1")
        viewers.append(child)
        inputs[view] = greet(child, view)
        page(view, "Plans", "categories:folder-plan:" + workspace)
    one = choose(first, "plan:import")
    page(second, "Organize plans", "plan:organize")
    two = choose(second, "plan:browse")
    two.touch()  # Cancel in STAR/FOLD returns an empty file.
    page(second, "Organize plans", condition=lambda: not two.parent.exists())
    page(first, "Choose a plan")
    one.write_text(str(source) + "\n")
    preview = page(first, "Review import", condition=lambda: not one.parent.exists())
    assert preview["project_plan"]["subtitle"] == "External draft"
    page(first, "Plans", "plan:back")
    page(first, "Import plan", "plan:files")
    pending = choose(first, "plan:browse")
    page(first, "Import plan", "plan:back", lambda: not pending.parent.exists())
    invalid = choose(first, "plan:browse")
    invalid.write_text(str(projects / "beta/manifest.json") + "\n")
    result = page(first, "Import plan", condition=lambda: not invalid.parent.exists())
    assert ".markdown" in result["modal_error"]

    # The same native viewer can now ask for a directory. Cancelling keeps
    # the path field available and retry must launch a fresh selector.
    wait(lambda v: not v.get("project_plan"), "plan:close", first)
    cancelled = choose(first, "project:new", folder=True)
    assert cancelled.with_name("ready").read_text() == str(root)
    wait(lambda v: v["modal_open"], "modal:folder-browse", first)
    assert list(root.glob("starflux-folder-*")) == [cancelled.parent]
    cancelled.touch()
    wait(lambda v: v["modal_open"] and not cancelled.parent.exists(), None, first)
    invalid = choose(first, "modal:folder-browse", folder=True)
    invalid.write_text(str(source) + "\n")
    result = wait(lambda v: v["modal_open"] and not invalid.parent.exists()
                  and v["modal_error"], None, first)
    assert "Select a local directory" in result["modal_error"]
    selected = choose(first, "modal:folder-browse", folder=True)
    selected.write_text(str(projects / "alpha") + "\n")
    wait(lambda v: not v["modal_open"] and v["active_folder"] == workspace
         and not selected.parent.exists(), None, first)
    # Retry from the typed location, then cancel and submit the original path.
    manual = choose(first, "project:new", folder=True)
    manual.touch()
    wait(lambda v: v["modal_open"] and not manual.parent.exists(), None, first)
    inputs[first](kind="paste", text="~/Demo folder/alpha")
    retry = choose(first, "ctrl+b", folder=True)
    assert retry.with_name("ready").read_text() == str(projects / "alpha")
    retry.touch()
    wait(lambda v: v["modal_open"] and not retry.parent.exists(), None, first)
    inputs[first](kind="key", code="enter", modifiers=0)
    wait(lambda v: not v["modal_open"] and v["active_folder"] == workspace, None, first)
    assert len(list((root / "data/starflux/projects").glob("*.folder.json"))) == 1
    page(second, "Organize plans")
    assert not list((root / "data/starflux/projects").glob(workspace + ".plan*.json"))
    for child in viewers:
        child.stdin.close()
        child.wait(timeout=10)
    print("STAR/FOLD passed plan and folder selection, concurrent views, cancellation, retry and invalid input.")


def check_pairing(flux, workspace, run, launch, board, user_input, key):
    """Paste into the plan list through a viewer and redeem only the confirmed tab."""
    import http.client
    from contextlib import closing
    from urllib.parse import urlsplit

    service = launch(flux, "plans", "serve", "--port", "0")
    origin = service.stdout.readline().decode().strip().split()[-1].rstrip("/")
    url = urlsplit(origin)
    assert url.hostname == "127.0.0.1"

    def post(route, **body):
        with closing(http.client.HTTPConnection(url.hostname, url.port, timeout=5)) as conn:
            headers = {"Origin": origin, "Content-Type": "application/json", "X-Starflux-Plans": "1"}
            conn.request("POST", "/plans-api/v1/pair/" + route, json.dumps(body), headers)
            response = conn.getresponse()
            assert response.status == 200
            return json.loads(response.read())

    def paste(tab):
        user_input(kind="paste", text=tab["code"])
        action = "web-confirm:" + tab["code"]
        board(None, lambda v: v["title"] == "Plans" and any(b["action"] == action for b in v["buttons"]))

    try:
        first = post("begin", folder=workspace)
        second = post("begin", folder=workspace)
        paste(first)
        key("escape")
        board(None, lambda v: any(b["action"] == "web-pair" for b in v["buttons"]))
        paste(first)
        paste(second)
        assert post("redeem", ticket=second["ticket"])["pending"]
        key("enter", 2)
        board(None, lambda v: "Browser paired" in v["message"])
        assert post("redeem", ticket=second["ticket"])["owner"]
        assert post("redeem", ticket=first["ticket"])["pending"]
        print("Plans pasted the selected tab code, cancelled, replaced and confirmed it.")
    finally:
        run("plans", "stop")
        assert service.wait(timeout=6) == 0


def check_plan(root, flux, workspace, projects, run, api, launch, greet, wait, user_input):
    file = projects / "alpha/TASKS.md"
    checklist = """# Demo
## Preview
- [x] **T01 Prepare.** Read the project instructions.
- [ ] **T02 Package.** Keep '$(touch wrong)' as text. **Accept:** launch works. **Depends:** T01.
- [ ] **T03 Verify.** Check the image. **Depends:** T02.
## Documentation
- [ ] **T04 Review.** Independent.
"""
    file.write_text(checklist)
    (projects / "beta/PLAN.md").symlink_to(file)
    open_plan = "categories:folder-plan:" + workspace
    open_tasks = "categories:folder-tasks:" + workspace
    storage = root / "data/starflux/projects" / (workspace + ".plan.json")

    def snapshot():
        return api("folders.plan", dict(project=workspace))

    def tasks():
        return {task["id"]: task for task in snapshot()["tasks"]}

    def board(action, predicate=lambda p: True):
        def check(view):
            p = view.get("project_plan")
            return p and predicate(p)
        return wait(check, action)["project_plan"]

    def key(code, modifiers=0):
        user_input(kind="key", code=code, modifiers=modifiers)

    def click(action, button=0):
        deadline = time.monotonic() + 8
        while time.monotonic() < deadline:
            scene = user_input.scene()
            v = scene["viewport"]
            # Graphical chrome can be tiled and the foreground is cropped
            # to whole cells. Its hit regions use component-local pixels.
            hits = {}
            for component in scene["components"]:
                if component["kind"] != "surface":
                    continue
                area = component["rect"]
                dx = area["x"] * v["width"] // v["columns"]
                dy = area["y"] * v["height"] // v["rows"]
                for hit in component["surface"].get("hits", []):
                    r = hit["rect"]
                    hits[hit["action"]] = dict(r, x=r["x"] + dx, y=r["y"] + dy)
            if action in hits and (action != open_plan or
                                   sum(h.startswith("categories:folder-plan:") for h in hits) == 1):
                rect = hits[action]
                x, y = rect["x"] + rect["width"] // 2, rect["y"] + rect["height"] // 2
                covering = [name for name, r in hits.items()
                            if r["x"] <= x < r["x"] + r["width"] and r["y"] <= y < r["y"] + r["height"]]
                assert covering[-1] == action, (action, covering, rect)
                point = dict(kind="pointer", button=button, modifiers=0, shown=scene,
                             x=x*v["columns"]//v["width"], y=y*v["rows"]//v["height"],
                             pixel=[x, y])
                if user_input(action="down", **point):
                    assert user_input(action="up", **point)
                    return point
            time.sleep(.05)
        raise AssertionError((action, list(hits)))

    def other(action=None, predicate=lambda p: True):
        if action:
            run("--workspace", workspace, "--frontend", "v-plan", "--action", action)
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline:
            view = json.loads(run("--workspace", workspace, "--frontend", "v-plan", "--inspect"))
            if view.get("project_plan") and predicate(view["project_plan"]):
                return view
            time.sleep(.15)
        raise AssertionError((action, view.get("status"), view.get("modal_error"), view.get("project_plan")))

    before = api("panes.list", dict(project=workspace))
    # Wait for the recently removed sibling folder to leave the layout
    # before clicking a pixel position from the next published scene.
    wait(lambda v: [r["id"] for r in v["categories"]["rows"]
                    if r["id"].startswith("category:")] == ["category:" + workspace])
    click(open_plan)
    empty = board(None, lambda p: p["title"] == "Plans" and p["welcome"])
    assert empty["counts"] == [] and not storage.exists()
    library = storage.with_suffix(".documents.json")
    assert not library.exists()
    click("plan:agent")
    board(None, lambda p: p["title"] == "Create with agent")
    user_input(kind="paste", text="Talk about product direction")
    key("tab")
    author = board(None, lambda p: "Claude" in p["heading"] and "direction" in p["input"])
    assert author["buttons"][0]["label"] == "Use Codex"
    key("escape")
    board(None, lambda p: p["welcome"])
    assert not library.exists() and api("panes.list", dict(project=workspace)) == before
    # A regular narrative plan has no checkboxes and need not have a special name.
    note = projects / "alpha/docs/direction.md"
    note.parent.mkdir(exist_ok=True)
    prose = "# A calmer desktop\n## Goal\nOne workspace across displays.\n## Success\nThe session reconnects.\n"
    note.write_text(prose)
    click("plan:import")
    choices = board(None, lambda p: p["title"] == "Import plan")
    assert "beta/PLAN.md" not in [r["title"] for r in choices["rows"]]
    user_input(kind="paste", text="alpha/docs/direction.md")
    board(None, lambda p: p["total"] == 1 and p["rows"][0]["title"] == "alpha/docs/direction.md")
    key("enter")
    preview = board(None, lambda p: p["title"] == "Review import" and p["total"] == 2)
    assert [row["title"] for row in preview["rows"]] == ["Goal", "Success"]
    assert not library.exists() and not storage.exists()
    click("plan:row:1")
    board(None, lambda p: p["selected"] == 1 and "reconnects" in str(p["detail"]))
    click("plan:confirm")
    board(None, lambda p: p["title"] == "Plans" and p["total"] == 1)
    assert library.stat().st_mode & 0o077 == 0
    assert snapshot()["library"]["plans"][0]["title"] == "A calmer desktop"
    assert api("folders.read_plan", dict(project=workspace, id=1))["markdown"] == prose
    first = api("folders.read_plan", dict(project=workspace, id=1, limit=20))
    assert first["markdown"] == "# A calmer desktop\n" and first["first_line"] == 1
    rest = api("folders.read_plan", dict(project=workspace, id=1, offset=first["next_offset"]))
    assert rest["first_line"] == 2 and first["sha256"] == rest["sha256"]
    assert first["markdown"] + rest["markdown"] == prose and rest["next_offset"] is None
    assert note.read_text() == prose and not storage.exists() and not tasks()
    if os.getenv("STARFLUX_TEST_PLAN_HTML"):
        saved = library.read_bytes()
        check_pairing(flux, workspace, run, launch, board, user_input, key)
        assert library.read_bytes() == saved and not storage.exists()
    key("char:i")
    board(None, lambda p: p["title"] == "Import plan")
    click("plan:paste")
    board(None, lambda p: p["title"] == "Paste plan")
    user_input(kind="paste", text=checklist)
    board(None, lambda p: p["title"] == "Review import" and p["total"] == 2)
    key("enter", 2)
    board(None, lambda p: p["title"] == "Plans" and p["total"] == 2)
    assert api("folders.read_plan", dict(project=workspace, id=2))["markdown"] == checklist
    assert not storage.exists() and not tasks()
    assert api("panes.list", dict(project=workspace)) == before
    click("plan:tasks")
    board(None, lambda p: p["title"] == "Tasks" and p["total"] == 0)
    click("plan:import")
    sources = board(None, lambda p: p["title"] == "Import checklist")
    assert [row["title"] for row in sources["rows"]] == ["alpha/TASKS.md"]
    board("plan:choose", lambda p: p["title"] == "Review import" and p["total"] == 4)
    assert not storage.exists()
    plan = board("plan:confirm", lambda p: p["title"] == "Tasks" and p["total"] == 4)
    assert plan["counts"] == [4, 2, 0, 0, 1, 1] and plan["progress"] == [1, 4], plan
    assert storage.stat().st_mode & 0o077 == 0
    assert tasks()[3]["waiting"] == [2] and tasks()[2]["source"]["line"] == 4
    board("plan:import", lambda p: p["title"] == "Import checklist")
    board("plan:choose", lambda p: p["title"] == "Review import" and not p["total"])
    board("plan:back", lambda p: p["title"] == "Tasks")
    board("plan:goals", lambda p: p["title"] == "Goals" and p["total"] == 3)
    board("plan:row:1", lambda p: p["selected"] == 1)
    board("plan:choose", lambda p: p["total"] == 1 and p["rows"][0]["id"] == 4)
    board("plan:reset", lambda p: p["total"] == 4)
    board("plan:jump:3", lambda p: p["selected"] == 2)
    board("plan:launch", lambda p: p["error"])
    assert api("panes.list", dict(project=workspace)) == before
    board("plan:blocker", lambda p: p["selected"] == 0)
    key("char:/")
    user_input(kind="paste", text="package")
    key("enter")
    board(None, lambda p: p["total"] == 1 and p["rows"][0]["id"] == 2)
    board("plan:reset", lambda p: p["total"] == 4)
    # Add a real task using the same prompt/key path as the desktop.
    wait(lambda v: v["modal_open"] and not v["project_plan"], "plan:new")
    user_input(kind="paste", text="Follow up Ω")
    key("tab")
    user_input(kind="paste", text="Preview")
    key("enter", 2)
    board(None, lambda p: p["total"] == 5)
    assert tasks()[5]["goal"] == "Preview" and tasks()[5]["title"] == "Follow up Ω"
    board("plan:priority", lambda p: any(t["id"] == 5 and t["priority"] == 3 for t in p["rows"]))
    assert tasks()[5]["priority"] == 3
    chats = board("plan:chats", lambda p: p["title"] == "Task chats")
    assert chats["total"] > 0
    board("plan:link", lambda p: p["title"] == "Tasks" and p["counts"][2] == 1)
    assert len(tasks()[5]["chats"]) == 1
    board("plan:chats", lambda p: p["title"] == "Task chats")
    board("plan:link", lambda p: p["title"] == "Tasks" and p["counts"][2] == 0)
    assert not tasks()[5]["chats"] and api("panes.list", dict(project=workspace)) == before
    # Keep a second controller in cell mode. A stale assignment cannot win.
    cell = launch(flux, "--graphical-relay", workspace + "@v-plan")
    cell_input = greet(cell, "v-plan", cells=True)
    cell_input(kind="key", code="char:b", modifiers=2)
    cell_input(kind="key", code="char:G", modifiers=1)
    plans = other(None, lambda p: p["title"] == "Plans" and p["total"] == 2)
    assert "A calmer desktop" in str(plans["project_plan"])
    cell_input(kind="key", code="char:t", modifiers=0)
    view = other(None, lambda p: p["title"] == "Tasks" and p["total"] == 5)
    screen = "\n".join(view.get("cells_screen") or [])
    assert "Tasks" in screen and "T02 Package" in screen, screen
    other("plan:jump:2", lambda p: p["selected"] == 0)
    other("plan:launch", lambda p: p["title"] == "Review assignment")

    # Same-project work remains available for deliberate co-editing.
    assert snapshot()["suggested"] == [2]
    key("char:m")
    picked = board(None, lambda p: p["rows"][0]["checked"])
    assert [r["id"] for r in picked["rows"] if r["checked"]] == [2]
    click("plan:mark:4")
    board(None, lambda p: p["rows"][1]["checked"])
    review = board("plan:launch", lambda p: p["title"] == "Review assignment" and p["total"] == 2)
    assert "Overlapping" in review["message"] and "#2, #4" in review["message"]
    click("plan:confirm", button=1)
    old_point = click("plan:confirm", button=2)
    key("down")
    board(None, lambda p: p["title"] == "Review assignment" and p["selected"] == 1)
    old_point["button"] = 0
    assert not user_input(action="down", **old_point), "Accepted an obsolete confirmation"
    assert not list(root.glob("assignment-*"))
    click("plan:confirm")
    wait(lambda v: not v["modal_open"] and len(list(root.glob("assignment-*"))) == 2)
    assert not (projects / "wrong").exists()
    stale = other("plan:confirm", lambda p: p["error"])
    assert "changed" in stale["modal_error"].lower() or "ready" in stale["modal_error"]
    other("plan:back", lambda p: p["title"] == "Tasks" and p["counts"][2] == 2)
    assert len(list(root.glob("assignment-*"))) == 2

    def assignment(record, provider, planning=False, analysis=False):
        info = json.loads(record.read_text())
        assert info["directory"] == str(projects) and info["workspace"] == workspace
        args = info["args"]
        method = "submit_analysis" if analysis else "submit_plan" if planning else "Use report_progress"
        assert args[-2] == "--" and method in args[-1]
        if provider == "codex":
            settings = tomllib.loads("\n".join(args[1:-2:2]))
            mcp = settings["mcp_servers"]["starflux_folder"]
        else:
            mcp = json.loads(args[args.index("--mcp-config") + 1])["mcpServers"]["starflux_folder"]
            hooks = json.loads(args[args.index("--settings") + 1])["hooks"]
            resume = hooks["SessionStart"][0]["hooks"][0]["command"]
            assert "--plan-session" not in resume and "--folder-mcp" in resume
        assert mcp["args"][:3] == ["--folder-mcp", str(projects), "--plan-session"]
        assert mcp["args"][-1].endswith(info["epoch"])
        return mcp, args[-1]

    records = set(root.glob("assignment-*"))
    sent = [assignment(path, "codex") for path in records]
    mcp, prompt = next((m, p) for m, p in sent if "T02 Package" in p)
    assert "Keep '$(touch wrong)' as text" in prompt and "Accept: launch works" in prompt
    board(open_tasks, lambda p: p["counts"][2] == 2)
    board("plan:jump:2", lambda p: p["rows"][p["selected"]]["id"] == 2)
    board("plan:launch", lambda p: p["title"] == "Review assignment")
    board("plan:confirm", lambda p: p["error"])
    key("tab")
    user_input(kind="paste", text="Check tests only")
    board(None, lambda p: "Claude" in p["buttons"][0]["label"] and "Check tests" in p["input"])
    key("enter", 2)
    wait(lambda v: not v["modal_open"] and len(list(root.glob("assignment-*"))) == 3)
    extra, prompt = assignment((set(root.glob("assignment-*")) - records).pop(), "claude")
    assert "Your part only: Check tests only" in prompt and "Already assigned" in prompt
    assert len(tasks()[2]["chats"]) == 2

    def call(args, name, values):
        worker = launch(flux, *args)
        request = dict(id=1, jsonrpc="2.0", method="tools/call",
                       params=dict(name=name, arguments=values))
        output, _ = worker.communicate((json.dumps(request) + "\n").encode(), timeout=10)
        return json.loads(output)

    report = dict(state="review", note="Tests passed")
    assert "error" in call(mcp["args"][:2], "report_progress", report)
    assert "content" in call(mcp["args"], "project_plan", {})["result"]
    assert call(mcp["args"], "report_progress", dict(report, state="done"))["result"]["isError"]
    assert "content" in call(mcp["args"], "report_progress", dict(state="blocked", note="Need a device"))["result"]
    assert tasks()[2]["status"] == "Blocked"
    assert "content" in call(mcp["args"], "report_progress", report)["result"]
    assert tasks()[2]["status"] == "Active"
    assert "content" in call(extra["args"], "report_progress", report)["result"]
    assert tasks()[2]["status"] == "Review" and tasks()[3]["status"] == "Blocked"
    other(None, lambda p: p["counts"][3] == 1)
    other("plan:jump:2", lambda p: p["rows"][p["selected"]]["id"] == 2)
    cell_input(kind="key", code="char:d", modifiers=0)
    other(None, lambda p: p["counts"][5] == 2)
    assert tasks()[3]["status"] == "Ready"
    assert call(mcp["args"], "report_progress", report)["result"]["isError"]
    assert file.read_text() == checklist
    board(open_tasks, lambda p: p["counts"][5] == 2)
    board("plan:jump:2", lambda p: p["rows"][p["selected"]]["id"] == 2)
    board("plan:chats", lambda p: p["title"] == "Task chats")
    first = tasks()[2]["chats"][0]
    wait(lambda v: not v["modal_open"] and v["active"] == first["pane"] - 1, "plan:choose")
    assert len(list(root.glob("assignment-*"))) == 3
    print("Project plan import, dependencies, stale view, parallel agents, scoped progress and review passed.")

    # A planning chat has its own proposal capability and never consumes a
    # task number. Both presentations review the identical saved Markdown.
    task_backup = storage.read_bytes()
    records = set(root.glob("assignment-*"))
    board(open_plan, lambda p: p["title"] == "Plans" and p["total"] == 2)
    key("char:a")
    board(None, lambda p: p["title"] == "Create with agent" and "Codex" in p["heading"])
    goal = "Plan a launch for 'beta' $(touch wrong) Ω"
    user_input(kind="paste", text=goal)
    board(None, lambda p: "Plan a launch" in p["input"])
    click("plan:confirm")
    wait(lambda v: not v["modal_open"] and len(list(root.glob("assignment-*"))) == 4)
    writer, message = assignment((set(root.glob("assignment-*")) - records).pop(), "codex", planning=True)
    assert goal in message and "Plan only" in message and not (projects / "wrong").exists()
    assert snapshot()["library"]["plans"][0]["status"] == "Planning"
    assert ":plan-3:" in writer["args"][-1]
    draft = dict(title="Beta direction", markdown="## Goal\nPrivate beta\n## Limits\nTwelve people.")
    assert "error" in call(mcp["args"], "submit_plan", draft)
    assert "error" in call(writer["args"][:2], "submit_plan", draft)
    assert "error" in call(writer["args"], "report_progress", report)
    assert call(writer["args"][:-1]+[writer["args"][-1]+"-expired"], "submit_plan", draft)["result"]["isError"]
    assert call(writer["args"], "submit_plan", dict(draft, tasks=[]))["result"]["isError"]
    pending = board(open_plan, lambda p: p["title"] == "Plans" and p["total"] == 3)
    assert "Planning" in pending["rows"][0]["meta"]
    assert "content" in call(writer["args"], "submit_plan", draft)["result"]
    board(None, lambda p: "Ready for review" in p["rows"][0]["meta"])
    assert call(writer["args"], "read_plan", dict(id=3))["result"]["isError"]
    other("plan:plans", lambda p: p["title"] == "Plans" and p["total"] == 3)
    other("plan:choose", lambda p: p["title"] == "Review draft" and "Private beta" in str(p["detail"]))
    board("plan:choose", lambda p: p["title"] == "Review draft" and "Private beta" in str(p["detail"]))
    draft["markdown"] = "## Goal\nFriends first\n## Limits\nTwelve people."
    assert "content" in call(writer["args"], "submit_plan", draft)["result"]
    old_review = board("plan:confirm", lambda p: p["error"])
    assert "changed" in old_review["message"]
    board("plan:back", lambda p: p["title"] == "Plans")
    board("plan:choose", lambda p: "Friends first" in str(p["detail"]) and p["title"] == "Review draft")
    click("plan:confirm")
    board(None, lambda p: p["title"] == "Plans" and "Current" in p["rows"][0]["meta"])
    assert "changed" in other("plan:confirm", lambda p: p["error"])["modal_error"]
    assert call(writer["args"], "submit_plan", draft)["result"]["isError"]
    published = call(writer["args"][:2], "read_plan", dict(id=3))
    assert json.loads(published["result"]["content"][0]["text"])["markdown"] == draft["markdown"]
    assert api("folders.read_plan", dict(project=workspace, id=3))["markdown"] == draft["markdown"]
    # Reviewers can keep the published version during a new Claude revision.
    records = set(root.glob("assignment-*"))
    board("plan:revise", lambda p: p["title"] == "Revise with agent")
    key("tab")
    board(None, lambda p: "Claude" in p["heading"])
    key("enter", 2)
    wait(lambda v: not v["modal_open"] and len(list(root.glob("assignment-*"))) == 5)
    reviser, message = assignment((set(root.glob("assignment-*"))-records).pop(), "claude", planning=True)
    assert "read_plan with id 3" in message
    assert "content" in call(reviser["args"], "submit_plan", dict(title="Expansion", markdown="Add a later phase."))["result"]
    assert api("folders.read_plan", dict(project=workspace, id=3))["markdown"] == draft["markdown"]
    board(open_plan, lambda p: p["title"] == "Plans" and p["rows"][0]["title"] == "Expansion")
    board("plan:discard", lambda p: p["title"] == "Discard proposal?")
    board("plan:confirm", lambda p: p["title"] == "Plans" and p["rows"][0]["title"] == "Beta direction")
    assert call(reviser["args"], "submit_plan", draft)["result"]["isError"]
    assert storage.read_bytes() == task_backup
    assert file.read_text() == checklist and note.read_text() == prose
    wait(lambda v: not v["modal_open"], "plan:close")
    print("Plans passed file and clipboard import, agent creation, two-window review, revision and task isolation.")

    # Explore nested directories, preserve selection on Back, and never
    # accept a document just because its preview was opened.
    old = projects / "alpha/OLD-PLAN.md"
    soon = projects / "beta/roadmap.md"
    old.write_text("# Old proposal\nRetired.")
    soon.write_text("# Next steps\nUntracked.")
    nested = projects / "alpha/specs/archive/older.md"
    nested.parent.mkdir(parents=True)
    nested.write_text("# Old direction\nInternal.")
    nested.parent.joinpath("alias.md").symlink_to(soon)
    board(open_plan, lambda p: p["title"] == "Plans")
    click("plan:import")
    board(None, lambda p: p["title"] == "Import plan")
    click("plan:browse")
    for part in ("alpha/", "specs/", "archive/"):
        listing = board(None, lambda p: p["title"] == "Browse plans"
                        and part in [r["title"] for r in p["rows"]])
        index = next(i for i,r in enumerate(listing["rows"]) if r["title"] == part)
        click(f"plan:row:{index}")
        board(None, lambda p: p["selected"] == index)
        key("enter")
    listing = board(None, lambda p: "alpha/specs/archive" in p["heading"])
    assert [r["title"] for r in listing["rows"]] == ["older.md"]
    key("enter")
    board(None, lambda p: p["title"] == "Review import" and p["subtitle"] == "Old direction")
    key("escape")
    board(None, lambda p: p["title"] == "Browse plans" and "alpha/specs/archive" in p["heading"])
    key("left")
    board(None, lambda p: p["title"] == "Browse plans" and p["rows"][p["selected"]]["title"] == "archive/")
    click("plan:files")
    board("plan:back", lambda p: p["title"] == "Plans")
    key("char:o")
    org=board(None,lambda p:p["title"]=="Organize plans")
    assert org["counts"]==[5,0,3,3,0], org["rows"]
    click("plan:filter:3")
    files=board(None,lambda p:p["total"]==3 and p["filter"]==3)
    for i, row in enumerate(files["rows"]):
        if row["title"] in (old.name,soon.name):
            click(f"plan:check:{i}")
            board(None,lambda p:p["rows"][i]["checked"])
    flagged=board("plan:flag",lambda p:p["counts"][1]==2)
    assert flagged["counts"][4]==0 and old.is_file() and soon.is_file()
    board("plan:filter:1",lambda p:p["total"]==2)
    board("plan:all",lambda p:"2 selected" in p["heading"])
    board("plan:archive",lambda p:p["counts"][4]==2 and not p["total"])
    assert old.is_file() and soon.is_file()
    board("plan:filter:4",lambda p:p["total"]==2)
    board("plan:all",lambda p:"2 selected" in p["heading"])
    board("plan:restore",lambda p:not p["counts"][4])
    board("plan:filter:1",lambda p:p["total"]==2)
    board("plan:all",lambda p:"2 selected" in p["heading"])
    preview=board("plan:delete",lambda p:p["title"]=="Review deletion")
    assert "2 files" in preview["heading"] and "OLD-PLAN.md" in str(preview["detail"])
    key("escape")
    board(None,lambda p:p["title"]=="Organize plans" and "2 selected" in p["heading"])
    assert old.is_file() and soon.is_file()
    board("plan:delete",lambda p:p["title"]=="Review deletion")
    soon.write_text("# New direction\nChanged after confirmation screen.")
    board("plan:confirm",lambda p:p["error"] and "changed" in p["message"])
    assert old.is_file() and soon.is_file()
    board("plan:back",lambda p:p["title"]=="Organize plans")
    board("plan:refresh",lambda p:not p["error"] and not any(r["checked"] for r in p["rows"]))
    board("plan:all",lambda p:"2 selected" in p["heading"])
    board("plan:delete",lambda p:p["title"]=="Review deletion")
    click("plan:confirm")
    board(None,lambda p:p["title"]=="Deletion complete")
    backup=storage.with_suffix(".recovery")
    assert not old.exists() and not soon.exists()
    assert next(backup.glob("*/files/beta/roadmap.md")).read_text().startswith("# New direction")
    assert (projects/"beta/PLAN.md").is_symlink() and note.read_text()==prose
    assert len(snapshot()["library"]["plans"])==3 and storage.read_bytes()==task_backup
    board("plan:plans",lambda p:p["title"]=="Plans")
    wait(lambda v: not v["modal_open"], "plan:close")
    print("Nested navigation, organizer filters, batch filing, cancel, concurrent edit and recoverable deletion passed.")

    # A separate analyst can read in pages and submit a structured proposal.
    # The proposal may span several calls. Nothing is scheduled on submission.
    records = set(root.glob("assignment-*"))
    board(open_plan, lambda p:p["rows"][0]["title"]=="Beta direction")
    click("plan:analyze")
    analysis = board(None,lambda p:p["title"]=="Analyze plan")
    assert analysis["buttons"][0]["label"] == "Use Claude"
    user_input(kind="paste", text="Prioritize the rollout gates.")
    key("enter",2)
    wait(lambda v:not v["modal_open"] and len(list(root.glob("assignment-*")))==6)
    analyst,prompt = assignment((set(root.glob("assignment-*"))-records).pop(),"codex",analysis=True)
    assert ":analysis-3:" in analyst["args"][-1] and "rollout gates" in prompt
    offset, parts=0,[]
    while offset is not None:
        result=call(analyst["args"],"read_plan",dict(id=3,offset=offset,limit=11))
        chunk=json.loads(result["result"]["content"][0]["text"])
        parts.append(chunk["markdown"])
        offset=chunk["next_offset"]
    assert "".join(parts)==draft["markdown"]
    def spec(key,title,milestone,project,line=1,needs=()):
        return dict(key=key,title=title,milestone=milestone,priority=1,brief="Confirm the beta gate.",
                    acceptance="Reproduce with a clean profile.",project=project,line=line,needs=list(needs))
    t1=spec("scope","Define the first cohort","Preview","alpha",1)
    t2=spec("review","Validate invitations","Rollout","alpha",3,["scope"])
    t3=spec("sync","Synchronize private notes","Rollout","beta",2)
    part=dict(summary="Stage a limited beta.",tasks=[t2],complete=False,
              gaps=[dict(severity="high",finding="No end date",recommendation="Agree an end date.",line=3)],
              recommendations=["Verify the cohort before sending invitations."])
    method="submit_analysis"
    assert "error" in call(mcp["args"],method,part)
    assert "error" in call(writer["args"],method,part)
    assert "error" in call(analyst["args"],"submit_plan",draft)
    assert "error" in call(analyst["args"],"report_progress",report)
    assert call(analyst["args"],method,dict(part,complete=True))["result"]["isError"]
    assert call(analyst["args"],method,dict(part,tasks=[dict(t1,line=999)]))["result"]["isError"]
    assert "content" in call(analyst["args"],method,part)["result"]
    board(open_plan,lambda p:"Analyzing" in p["rows"][0]["meta"])
    board("plan:dashboard",lambda p:p["title"]=="Plan dashboard" and p["counts"][1]==1)
    board("plan:approve",lambda p:p["title"]=="Plan dashboard" and p["error"] and
          "complete analysis" in p["message"])
    end=dict(part,append=True,tasks=[t1,t3],gaps=[],recommendations=[],complete=True)
    assert "content" in call(analyst["args"],method,end)["result"]
    view=board(None,lambda p:p.get("dashboard",{}).get("phase")=="Review analysis")
    assert view["counts"]==[2,3,1,1,0,2] and view["progress"]==[0,3]
    assert "1 open gap" in view["heading"] and "1 open gaps" not in view["heading"]
    assert storage.read_bytes()==task_backup
    if os.getenv("STARFLUX_TEST_PLAN_HTML"):
        deadline=time.monotonic()+10
        while time.monotonic()<deadline:
            scene=user_input.scene()
            if any(c["kind"]=="image" and c["id"].startswith("plan-") for c in scene["components"]) and any(
                    h["action"]=="plan:approve" for c in scene["components"] if c["kind"]=="surface"
                    for h in c["surface"].get("hits",[])):
                break
            time.sleep(.08)
        else:
            observed=wait(lambda v:bool(v.get("project_plan")))
            controls = [h["action"] for c in scene["components"] if c["kind"]=="surface"
                        for h in c["surface"].get("hits",[]) if h["action"].startswith("plan:")]
            raise AssertionError(("No dashboard image", observed.get("plan_renderer"),
                observed["project_plan"]["title"],observed["viewport"],
                scene["viewport"], [c["kind"] for c in scene["components"]],controls))
        click("plan:filter:5")
        board(None,lambda p:p["filter"]==5 and p["dashboard"]["unmapped"]==0)
        click("plan:proposal:1")
        board(None,lambda p:p["filter"]==1 and p["selected"]==1)
    click("plan:filter:2")
    board(None,lambda p:p["filter"]==2 and "No end date" in str(p["detail"]))
    click("plan:source")
    board(None,lambda p:p["title"]=="Plan" and p["selected"]==1 and "Line 3" in str(p["detail"]))
    board("plan:back",lambda p:p["title"]=="Plan dashboard" and p["filter"]==2)
    review = board("plan:approve",lambda p:p["title"]=="Approve analysis?")
    assert review["heading"].split() == ["3", "tasks", "/", "1", "gap", "/", "1", "recommendation"]
    replacement=dict(part,tasks=[t2,t1,t3],summary="Revised beta gates",complete=True)
    assert "content" in call(analyst["args"],method,replacement)["result"]
    assert "changed" in board("plan:confirm",lambda p:p["error"])["message"]
    board("plan:back",lambda p:p["title"]=="Plan dashboard")
    board(None,lambda p:p["dashboard"]["summary"]=="Revised beta gates")
    click("plan:approve")
    board(None,lambda p:p["title"]=="Approve analysis?")
    click("plan:confirm")
    board(None,lambda p:p.get("dashboard",{}).get("phase")=="Approved")
    assert call(analyst["args"],method,replacement)["result"]["isError"]
    assert storage.read_bytes()==task_backup
    board("plan:filter:2",lambda p:p["filter"]==2)
    board("plan:resolve",lambda p:p["dashboard"]["open_gaps"]==0)
    board("plan:filter:0",lambda p:p["filter"]==0)
    board("plan:choose",lambda p:p["filter"]==1 and p["total"]==2)
    click("plan:check:0")
    board(None,lambda p:p["dashboard"]["selected"]==1)
    click("plan:create-tasks")
    preview=board(None,lambda p:p["title"]=="Review new tasks")
    assert [r["title"] for r in preview["rows"]]==[t2["title"],t1["title"]]
    assert storage.read_bytes()==task_backup
    board("plan:confirm",lambda p:p["title"]=="Plan dashboard" and p["dashboard"]["unscheduled"]==1)
    assert len(tasks())==7 and tasks()[6]["needs"]==[7] and tasks()[6]["status"]=="Blocked"
    board("plan:create-tasks",lambda p:p["title"]=="Review new tasks" and p["total"]==1)
    board("plan:confirm",lambda p:p["title"]=="Plan dashboard" and p["dashboard"]["unscheduled"]==0)
    assert len(tasks())==8 and tasks()[8]["plan"]["id"]==3
    board("plan:create-tasks",lambda p:p["error"])
    assert len(tasks())==8
    board("plan:launch",lambda p:p["error"] and "blockers" in p["message"])
    if os.getenv("STARFLUX_TEST_PLAN_HTML"):
        click("plan:status:3")
        board(None,lambda p:p["total"]==1 and p["rows"][0]["id"]==6)
        click("plan:related:7")
        board(None,lambda p:p["total"]==3 and p["selected"]==1)
    else:
        board("plan:row:1",lambda p:p["selected"]==1)
    board("plan:done",lambda p:p["progress"]==[1,3])
    assert tasks()[6]["status"]=="Ready"
    board("plan:done",lambda p:p["progress"]==[0,3])
    records=set(root.glob("assignment-*"))
    click("plan:launch")
    board(None,lambda p:p["title"]=="Review assignment" and p["total"]==1)
    key("enter",2)
    wait(lambda v:not v["modal_open"] and len(list(root.glob("assignment-*")))==7)
    owner,request=assignment((set(root.glob("assignment-*"))-records).pop(),"codex")
    assert "Plan #3" in request and "Acceptance criteria" in request
    assert tasks()[7]["status"]=="Active"
    board(open_plan,lambda p:p["title"]=="Plans")
    key("enter")
    board(None,lambda p:p["title"]=="Plan dashboard" and p["counts"][4]==1)
    click("plan:filter:4")
    board(None,lambda p:p["filter"]==4 and p["total"]==1)
    assert "content" in call(owner["args"],"report_progress",report)["result"]
    board(None,lambda p:"Tests passed" in str(p["detail"]))
    other("plan:back",lambda p:p["title"]=="Plans")
    cell=other("plan:dashboard",lambda p:p["title"]=="Plan dashboard" and p["progress"]==[0,3])
    assert "Preview" in str(cell.get("cells_screen",[])) or "Rollout" in str(cell.get("cells_screen",[]))
    wait(lambda v:not v["modal_open"],"plan:choose")
    assert tasks()[7]["status"]=="Review" and note.read_text()==prose
    print("Chunked analysis, two-phase approval, dependency closure, HTML actions, task provenance and live oversight passed.")
