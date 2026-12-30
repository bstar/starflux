"""Run the real controller in isolation. Pass a pinned starportd for the Iroh test."""
import fcntl
import json
import os
from pathlib import Path
import pty
import select
import shutil
import signal
import struct
import subprocess
import sys
import termios
import threading
import time
import tomllib
import uuid


def check(root, flux, service):
    projects = root / "Demo folder"
    for name in ["alpha/.git", "beta", "team/gamma", "node_modules/hidden/.git"]:
        (projects / name).mkdir(parents=True)
    (projects / "beta/manifest.json").write_text("{}")
    (projects / "team/gamma/.git").write_text("gitdir: ../worktrees/gamma")
    (projects / "cycle").symlink_to(projects)
    env = dict(os.environ, HOME=str(root), XDG_RUNTIME_DIR=str(root),
               XDG_DATA_HOME=str(root / "data"), XDG_CONFIG_HOME=str(root / "config"),
               XDG_CACHE_HOME=str(root / "cache"), SHELL=shutil.which("bash"))
    for key in ["KITTY_WINDOW_ID", "WAYLAND_DISPLAY", "DISPLAY", "KITTY_LISTEN_ON",
                "STARFLUX_NATIVE_POINTERS", "STARFLUX_NATIVE_IMAGES",
                "STARFLUX_WORKSPACE", "STARFLUX_FOLDER", "STARFLUX_FOLDER_CONTEXT"]:
        env.pop(key, None)
    # The test viewer has its own capabilities even inside an older FLUX pane.
    if env.get("STARFLUX_TEST_PLAN_HTML"):
        env.update(STARFLUX_NATIVE_POINTERS="1", STARFLUX_NATIVE_IMAGES="1")
    # Never start an installed agent. Each fixture records its working
    # directory, launch choices and the scoped context it actually received.
    fixtures = root / "providers"
    fixtures.mkdir()
    for name in ("codex", "claude"):
        stub = fixtures / name
        stub.write_text("#!" + sys.executable + """
import json, os, sys, time
from pathlib import Path
env = os.environ
provider = Path(sys.argv[0]).name
out = Path.home() / (provider + ".json")
info = dict(args=sys.argv[1:], directory=os.getcwd(), root=env.get("STARFLUX_FOLDER"),
            context=env.get("STARFLUX_FOLDER_CONTEXT"), workspace=env["STARFLUX_WORKSPACE"],
            pane=int(env["STARFLUX_PANE"]), epoch=env["STARFLUX_PANE_EPOCH"], pid=os.getpid())
if "--" in sys.argv:
    out = Path.home() / ("assignment-" + info["epoch"] + ".json")
tmp = out.with_suffix(".tmp")
tmp.write_text(json.dumps(info))
tmp.rename(out)
if "--" in sys.argv:
    time.sleep(90)
    sys.exit(0)
# Both processes must be running before either writes its own change.
for _ in range(600):
    if all((Path.home() / (name + ".json")).is_file() for name in ("codex", "claude")):
        break
    time.sleep(.1)
else:
    raise RuntimeError("Missing concurrent agent")
repo = "alpha" if provider == "codex" else "beta"
(Path(repo) / "change").write_text(provider)
time.sleep(90)
""")
        stub.chmod(0o700)
    env["PATH"] = str(fixtures) + os.pathsep + env["PATH"]
    env["STARFLUX_AGENT_HOOKS"] = "1"
    if service:
        assert service.name == "starportd" and service.is_file()
        env["PATH"] = str(service.parent) + os.pathsep + env["PATH"]
    processes = []

    def run(*args):
        return subprocess.check_output([flux, *args], timeout=30, text=True, env=env)

    def api(method, params=None, operation=None, *, denied=False, starting=False):
        req = dict(version=1, id="folder-test", method=method, params=params or {})
        if operation:
            req["operation_id"] = operation
        result = json.loads(run("--api", json.dumps(req)))
        # The first PTY publishes its epoch asynchronously. During startup
        # only, a guarded read can observe that transition and request a retry.
        if starting and not result["ok"] and result["error"]["code"] == "stale_target":
            return {}
        if denied:
            assert not result["ok"] and result["error"]["code"] == "folder_required", result
            return result["error"]
        assert result["ok"], result
        return result["result"]

    def launch(*args, **environment):
        child = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                 env=dict(env, **environment))
        processes.append(child)
        return child

    def line(child):
        value = child.stdout.readline(16 * 1024 * 1024)
        assert value, child.args
        return value.decode().strip()

    def send(child, command):
        child.stdin.write((command + "\n").encode())
        child.stdin.flush()

    def greet(child, expected, cells=False):
        viewport = dict(columns=100, rows=40, width=1200, height=800, generation=1)
        hello = dict(type="hello", client="folder-test", version=1, viewport=viewport)
        hello["capabilities"] = dict(image_transport="kitty", pixel_geometry="measured",
                                     pointer_precision="cells", cell_presentation=cells,
                                     native_terminal_cells=True, native_surfaces=True,
                                     keyboard=True, paste=True, pixel_layout=not cells)
        send(child, json.dumps(hello))
        hello = json.loads(line(child))
        assert hello["type"] == "hello" and hello["session"] == expected, hello
        while True:
            message = json.loads(line(child))
            assert message["type"] != "error", message
            if message["type"] == "scene":
                # Keep the current revision for real keyboard and paste input.
                scenes = [message["scene"]]
                replies = {}
                changed = threading.Condition()
                def drain():
                    for raw in child.stdout:
                        update = json.loads(raw)
                        if update["type"] == "scene":
                            scenes[0] = update["scene"]
                        elif update["type"] == "ack":
                            with changed:
                                replies[update["id"]] = update["accepted"]
                                changed.notify_all()
                threading.Thread(target=drain, daemon=True).start()
                serial = 0
                def key_input(*, shown=None, **value):
                    nonlocal serial
                    serial += 1
                    scene = shown or scenes[0]
                    position = dict(revision=scene["revision"], generation=scene["viewport"]["generation"])
                    if shown:
                        # STAR/CORE requires presentation of the exact scene a
                        # pointer targets, even for clients without frame pacing.
                        send(child, json.dumps(dict(type="presented", **position)))
                    send(child, json.dumps(dict(type="input", id=serial, input=value, **position)))
                    with changed:
                        assert changed.wait_for(lambda: serial in replies, timeout=5), value
                        accepted = replies.pop(serial)
                    assert accepted or shown, value
                    return accepted
                key_input.scene = lambda: scenes[0]
                return key_input

    def terminal_viewer(key):
        child = None
        master, slave = pty.openpty()
        try:
            fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 110, 0, 0))
            child = subprocess.Popen([flux, "--cells", "--peer", key], stdin=slave, stdout=slave,
                                     stderr=slave, env=dict(env, TERM="xterm-256color"),
                                     start_new_session=True)
            processes.append(child)
            output = bytearray()
            deadline = time.monotonic() + 15
            while time.monotonic() < deadline and child.poll() is None:
                if select.select([master], [], [], .2)[0]:
                    output += os.read(master, 65536)
                    if b"Demo folder" in output:
                        return
            raise AssertionError(bytes(output[-1000:]))
        finally:
            os.close(slave)
            os.close(master)
            if child is not None:
                if child.poll() is None:
                    child.terminate()
                child.wait(timeout=5)

    try:
        context = json.loads(run("--folder-context", projects))
        assert [p["path"] for p in context["projects"]] == ["alpha", "beta", "team/gamma"]
        mcp = launch(flux, "--folder-mcp", projects)
        for method, params in [("initialize", {}), ("tools/list", {}),
                               ("tools/call", {"name": "folder_context"})]:
            send(mcp, json.dumps(dict(jsonrpc="2.0", method=method, id=1, params=params)))
            result = json.loads(line(mcp))["result"]
        assert json.loads(result["content"][0]["text"]) == context
        mcp.stdin.close()
        assert mcp.wait(timeout=5) == 0
        # A transferred terminal can have the same cwd as a future folder.
        # Merely registering a folder must not contact or take over its owner.
        data = root / "data/starflux/projects"
        data.mkdir(mode=0o700, parents=True, exist_ok=True)
        # A live pre-folder workspace and a bookmark with no terminal.
        # Neither can become a second place to create sessions.
        child_dir = projects / "alpha"
        (root / "old checkout").symlink_to(child_dir)
        for saved_id in ["legacy", "unused"]:
            (data / (saved_id + ".json")).write_text(json.dumps(dict(
                workspace=saved_id, executable=str(flux), project_host=True,
                collection=None if saved_id == "legacy" else "team",
                label="Retained shell", directory=str(root / "old checkout"))))
        old = launch(flux, "--graphical-relay", "legacy@v-older")
        greet(old, "v-older")

        def ready(project, pane):
            deadline = time.monotonic() + 12
            row = None
            while time.monotonic() < deadline:
                panes = api("panes.list", dict(project=project))["panes"]
                if not any(p["pane"] == pane for p in panes):
                    time.sleep(.1)
                    continue
                row = api("panes.get", dict(project=project, pane=pane, allow_unavailable=True),
                          starting=True)
                if row.get("target"):
                    return row["target"]
                time.sleep(.1)
            raise AssertionError(row)

        original = ready("legacy", 1)
        api("panes.rename", dict(target=original, label="1"), str(uuid.uuid4()))
        assert Path(f"/proc/{original['pid']}/cwd").resolve() == child_dir
        prior = data / "adopted.json"
        transfer = dict(broker=str(root / "unavailable"), proxy=str(root / "proxy"),
                        key="fixture", server="starflux-fixture", epoch="old", pid=9999999)
        prior.write_text(json.dumps(dict(workspace="adopted", executable=str(flux), collection="team",
                                         directory=str(projects), adopted={"0": transfer})))
        before = prior.read_bytes()
        promoted = api("folders.open", dict(project="adopted", directory=str(projects)), str(uuid.uuid4()))
        assert promoted["id"].startswith("dir_") and prior.read_bytes() == before
        assert not (data / "adopted.folder.json").exists()
        prior.unlink()
        run("--folder", projects, "--png", root / "one.png")
        workspace = run("--sessions").strip()
        assert workspace.startswith("dir_") and "\n" not in workspace
        alias = root / "existing location"
        alias.symlink_to(projects)
        operation = str(uuid.uuid4())
        opened = dict(project=workspace, directory=str(alias))
        assert api("folders.open", opened, operation)["id"] == workspace
        assert api("folders.open", opened, operation)["id"] == workspace
        assert api("folders.context", {"project": workspace}) == context
        for nested in (child_dir, root / "old checkout", projects / "team/gamma"):
            assert api("folders.open", dict(project=workspace, directory=str(nested)),
                       str(uuid.uuid4()))["id"] == workspace
        run("--folder", child_dir, "--png", root / "child.png")
        run("--directory", root / "old checkout", "--png", root / "alias.png")
        rejected = subprocess.run([flux, "--workspace", "forbidden", "--directory", child_dir,
                                   "--png", root / "forbidden.png"], env=env, capture_output=True)
        assert rejected.returncode and b"Start sessions in folder" in rejected.stderr, rejected
        assert not (data / "forbidden.json").exists()
        assert not (root / "starflux/forbidden.json").exists()
        for method, params in [
                ("projects.create", dict(session="team", label="Bypass", directory=str(child_dir))),
                ("sessions.create", dict(name="Bypass", directory=str(child_dir))),
                ("panes.create", dict(project="legacy")),
                ("panes.create", dict(project="unused"))]:
            error = api(method, params, str(uuid.uuid4()), denied=True)
            assert workspace in error["message"]
        assert api("panes.list", dict(project="unused"))["panes"] == []
        run("--workspace", "unused", "--png", root / "unused.png")
        assert not (data / "unused.model.json").exists()
        assert not (data / "legacy.folder.json").exists()
        assert len(list(data.glob("*.folder.json"))) == 1
        assert not api("port.ready")["endpoints"]
        run("--folder", alias, "--png", root / "two.png")
        assert run("--sessions").strip() == workspace
        # A checkout moved into the root after its last saved scan must be
        # visible on reopening, without an explicit rescan or new session.
        late = projects / "later" / ".git"
        late.mkdir(parents=True)
        cache = data / (workspace + ".context.json")
        os.utime(cache, (1, 1))
        local = launch(flux, "--graphical-relay", workspace + "@v-test")
        user_input = greet(local, "v-test")
        assert "later" in [p["path"] for p in json.loads(cache.read_text())["projects"]]
        late.rmdir()
        late.parent.rmdir()

        def wait(predicate, action=None, frontend="v-test"):
            if action:
                run("--workspace", workspace, "--frontend", frontend, "--action", action)
            deadline = time.monotonic() + 12
            while time.monotonic() < deadline:
                data = json.loads(run("--workspace", workspace, "--frontend", frontend, "--inspect"))
                if "categories" in data and predicate(data):
                    return data
                time.sleep(.1)
            raise AssertionError((action, data.get("status"), data.get("modal_open"),
                                  data.get("modal_error"), data.get("project_plan")))

        def chats(view):
            return [r["name"] for r in view["categories"]["rows"] if r["id"].startswith("folder-tab:")]

        def menu_item(action, next_state, opened_by="details"):
            view = wait(lambda v: v.get("context_menu"), f"categories:{opened_by}:{workspace}")
            items = view["context_menu"]["items"]
            index = next(i for i, item in enumerate(items) if item["action"] == action)
            return wait(next_state, f"menu:item:{index}")

        def submit(name):
            user_input(kind="paste", text=name)
            user_input(kind="key", code="enter", modifiers=0)

        initial = wait(lambda view: view["active_project"] == workspace)
        assert [r["id"] for r in initial["categories"]["rows"]] == [
            f"category:{workspace}", f"folder-new:{workspace}", f"category-end:{workspace}"]
        assert "(0)" in initial["categories"]["rows"][0]["name"]
        assert initial["categories"]["rows"][1]["name"] == "+ New chat"
        prompt = "categories:folder-new:" + workspace
        wait(lambda v: v.get("chat_provider") == "codex", prompt)
        rejected = wait(lambda v: v.get("modal_error") == "Enter a name", "modal:accept")
        assert len(rejected["sessions"]) == 1 and not chats(rejected)
        submit("1")
        wait(lambda v: "descriptive" in (v.get("modal_error") or ""))
        cancelled = wait(lambda v: not v["modal_open"], "modal:cancel")
        assert cancelled["project_state"]["terminal_epochs"] == initial["project_state"]["terminal_epochs"]
        assert not (root / "codex.json").exists()
        menu_item(f"categories:folder-rename:{workspace}:0", lambda v: v["modal_open"])
        submit("Plan the rollout")
        wait(lambda v: chats(v) == ["Plan the rollout"])
        wait(lambda v: v.get("chat_provider") == "codex", prompt)
        user_input(kind="key", code="tab", modifiers=0)
        wait(lambda v: v.get("chat_provider") == "claude")
        wait(lambda v: v.get("chat_provider") == "terminal", "modal:provider:terminal")
        submit("Check packaging")
        second = wait(lambda v: len(v["sessions"]) == 2 and v["active"] == 1)
        assert chats(second) == ["Plan the rollout", "Check packaging"]
        assert "(2)" in second["categories"]["rows"][0]["name"]
        assert run("--sessions").strip() == workspace
        wait(lambda v: v["active"] == 0, "categories:folder-tab:" + workspace + ":0")
        epochs = second["project_state"]["terminal_epochs"]
        names = ["alpha", "beta", "team/gamma"]
        opened = menu_item("categories:folder-list:" + workspace, lambda v: v.get("project_browser"))
        browser = opened["project_browser"]
        assert browser["items"] == names and browser["columns"] > 1
        def selected_row(view):
            return [r["id"] for r in view["categories"]["rows"] if r["active"]]
        assert selected_row(opened) == [f"folder-tab:{workspace}:0"]
        assert not any(r["id"].startswith("folder-child:") for r in opened["categories"]["rows"])
        for index, name in enumerate(names):
            inspected = wait(lambda v: v["project_browser"]["path"] == str(projects / name),
                             f"modal:project:item:{index}")
            assert inspected["active_project"] == inspected["active_folder"] == workspace
            assert inspected["project_state"]["terminal_epochs"] == epochs
            assert inspected["active"] == 0
            assert run("--sessions").strip() == workspace
        wait(lambda v: not v.get("project_browser"), "modal:cancel")
        assert all(not (data / (name + ".model.json")).exists() for name in ("unused", "forbidden"))
        rows = inspected["categories"]["rows"]
        saved_tab = f"folder-tab:{workspace}:legacy:0"
        ids = [r["id"] for r in rows]
        assert saved_tab not in ids and "legacy" not in ids and "unused" not in ids, rows
        assert not any(k.startswith(("folder-list:", "folder-child:")) for k in ids)
        assert not any(r["name"] in ("Retained shell", "1", "Terminal 1") for r in rows)
        assert len(list(data.glob("*.model.json"))) == 2
        # An unnamed retained PTY is reachable through the folder menu.
        menu_item(f"categories:folder-terminals:{workspace}",
                  lambda v: (v.get("context_menu") or {}).get("title") == "Other terminals")
        restored = wait(lambda v: v["active_project"] == "legacy", "menu:item:0")
        assert restored["active_folder"] == workspace and restored["session_id"] == "team"
        assert not selected_row(restored)
        menu_item(f"categories:folder-rename:{workspace}:legacy:0", lambda v: v["modal_open"])
        submit("Review the release")
        restored = wait(lambda v: selected_row(v) == [saved_tab])
        assert chats(restored) == ["Plan the rollout", "Check packaging", "Review the release"]
        # Naming a background chat preserves the selected PTY.
        wait(lambda v: v["modal_open"], f"categories:folder-rename:{workspace}:0")
        submit(" today")
        renamed = wait(lambda v: chats(v)[0] == "Plan the rollout today")
        assert selected_row(renamed) == [saved_tab]
        assert json.loads((data / "legacy.json").read_text()).get("collection") is None
        assert ready("legacy", 1) == original
        api("panes.move_project", dict(target=ready(workspace, 1), project="legacy"),
            str(uuid.uuid4()), denied=True)
        # A global shortcut while a retained pane is selected creates a root tab.
        third = wait(lambda v: v["active_project"] == workspace and len(v["sessions"]) == 3,
                     "terminal:new")
        assert all(third["project_state"]["terminal_epochs"][i] == e for i, e in epochs.items())
        new = ready(workspace, 3)
        assert Path(f"/proc/{new['pid']}/cwd").resolve() == projects
        assert ready("legacy", 1) == original
        assert len(api("panes.list", dict(project="legacy"))["panes"]) == 1
        # A pre-existing controller must resolve the same owner.
        run("--workspace", "legacy", "--frontend", "v-older", "--action", "terminal:new")
        fourth = ready(workspace, 4)
        assert Path(f"/proc/{fourth['pid']}/cwd").resolve() == projects
        assert len(api("panes.list", dict(project="legacy"))["panes"]) == 1
        print("Project grid is context only. Saved PTY retained, new sessions use the folder.")
        agents = {}
        for provider in ("codex", "claude"):
            assert Path(shutil.which(provider, path=env["PATH"])) == fixtures / provider
            record = root / (provider + ".json")
            wait(lambda v: v.get("chat_provider") == provider, f"categories:folder-{provider}:{workspace}")
            title = "Improve startup" if provider == "codex" else "Repair the build"
            submit(title)
            wait(lambda v: record.exists() and title in chats(v))
            info = json.loads(record.read_text())
            assert info["directory"] == info["root"] == str(projects), info
            assert info["workspace"] == workspace
            agents[provider] = info, ready(workspace, info["pane"])
            assert json.loads(Path(info["context"]).read_text()) == context
            args = info["args"]
            assert all("bypass" not in arg and "skip-permissions" not in arg for arg in args)
            if provider == "codex":
                settings = tomllib.loads("\n".join(args[1::2]))
                mcp = settings["mcp_servers"]["starflux_folder"]
            else:
                mcp = json.loads(args[args.index("--mcp-config") + 1])["mcpServers"]["starflux_folder"]
                hooks = json.loads(args[args.index("--settings") + 1])["hooks"]
                assert "--folder-mcp" in hooks["SessionStart"][0]["hooks"][0]["command"]
            assert mcp["args"] == ["--folder-mcp", str(projects)]
            assert Path(mcp["command"]).is_file()
        # Both agents stay live when switching, naming and reattaching tabs.
        assert len({i["epoch"] for i, _ in agents.values()}) == 2
        assert len({i["pid"] for i, _ in agents.values()}) == 2
        for provider, repo in (("codex", "alpha"), ("claude", "beta")):
            info, target = agents[provider]
            assert (projects / repo / "change").read_text() == provider
            api("panes.rename", dict(target=target, label=repo + " work"), str(uuid.uuid4()))
            wait(lambda v: v["active"] == info["pane"] - 1 and any(
                row["name"] == repo + " work" for row in v["categories"]["rows"]),
                f"categories:folder-tab:{workspace}:{info['pane'] - 1}")
        # A separate view can select the first task while this view keeps
        # the second. Neither selection restarts or replaces a process.
        other = launch(flux, "--graphical-relay", workspace + "@v-parallel")
        greet(other, "v-parallel")
        run("--workspace", workspace, "--frontend", "v-parallel", "--action",
            f"categories:folder-tab:{workspace}:{agents['codex'][0]['pane'] - 1}")
        def other_has_first(_):
            s = json.loads(run("--workspace", workspace, "--frontend", "v-parallel", "--inspect"))
            first = agents["codex"][0]["pane"] - 1
            return s.get("active") == first and selected_row(s) == [f"folder-tab:{workspace}:{first}"]
        current = wait(other_has_first)
        assert current["active"] == agents["claude"][0]["pane"] - 1
        assert selected_row(current) == [f"folder-tab:{workspace}:{current['active']}"]
        for info, target in agents.values():
            assert ready(workspace, info["pane"]) == target
            assert Path(f"/proc/{info['pid']}").is_dir()
        assert run("--sessions").strip() == workspace
        print("Two concurrent folder agents made independent changes and kept separate views.")
        # Create a real linked checkout *after* scanning. Worktree discovery
        # must not create a separate workspace or auto-start a shell there.
        for args in (["init", "-b", "main"],
                     ["-c", "user.name=Test", "-c", "user.email=fixture@example.invalid",
                      "commit", "--allow-empty", "-m", "Fixture"]):
            subprocess.run(["git", "-C", child_dir, *args], check=True, env=env, capture_output=True)
        worktree = projects / "feature"
        before = api("panes.list", dict(project=workspace))
        target = api("worktrees.create", dict(project="legacy", branch="feature", path=str(worktree)),
                     str(uuid.uuid4()))["target"]
        opened = api("worktrees.open", dict(project="legacy", target=target), str(uuid.uuid4()))
        assert opened["project"] == workspace and opened["directory"] == str(projects)
        assert worktree.is_dir() and not list(data.glob("tree-*.json"))
        assert api("panes.list", dict(project=workspace)) == before
        assert ready("legacy", 1) == original
        assert "feature" in [p["path"] for p in api("folders.context", dict(project=workspace))["projects"]]
        print("Opening a new Git worktree reuses its folder without starting a session.")

        # Opening a parent later folds an earlier named folder into it. A
        # sibling with a common string prefix is still independent.
        archive = root / "Demo folder archive"
        repo = archive / "older"
        (repo / ".git").mkdir(parents=True)
        alternate = root / "prior location"
        alternate.symlink_to(repo)
        for path in (os.path.relpath(repo), alternate):
            run("--workspace", "named", "--directory", path, "--png", root / "named.png")
        assert json.loads((data / "named.folder.json").read_text()) == str(repo)
        assert set(run("--sessions").splitlines()) == {workspace, "named"}
        outer = api("folders.open", dict(project=workspace, directory=str(archive)),
                    str(uuid.uuid4()))["id"]
        assert outer != workspace and outer != "named"
        assert set(run("--sessions").splitlines()) == {workspace, outer}
        assert api("folders.open", dict(project=workspace, directory=str(alternate)),
                   str(uuid.uuid4()))["id"] == outer
        error = api("panes.create", dict(project="named"), str(uuid.uuid4()), denied=True)
        assert outer in error["message"]
        assert len(api("panes.list", dict(project="named"))["panes"]) == 1
        assert api("sessions.list")["sessions"][0]["detail"] == "2 folders"
        run("--workspace", "named", "--stop")
        run("--workspace", outer, "--stop")
        assert run("--sessions").strip() == workspace
        print("Nested registrations keep their sessions in the outer folder.")
        from plan_fixture import check_picker, check_plan
        check_picker(root, flux, workspace, projects, launch, greet, wait)
        check_plan(root, flux, workspace, projects, run, api, launch, greet, wait, user_input)
        if not service:
            return
        host = launch(flux, "--workspace", workspace, "--share-view", "127.0.0.1")
        key = line(host).split()[1]
        client = launch(service, "flux-client", "127.0.0.1", "127.0.0.1", key)
        peer = line(client).split()[1]
        for _ in range(2):
            send(client, "attach")
            assert line(host) == "denied"
            assert line(client) == "disconnected"
            send(host, "allow " + peer)
            assert line(host) == "granted"
            send(client, "attach")
            assert line(client) == "approved"
            remote = launch(flux, "--graphical-relay", "peer:" + key)
            greet(remote, workspace)
            send(host, "revoke")
            assert line(host) == "revoked"
            assert line(client) == "disconnected"
            remote.wait(timeout=5)
        send(host, "allow " + peer)
        assert line(host) == "granted"
        send(client, "attach")
        assert line(client) == "approved"
        assert api("port.ready")["endpoints"] == [key]
        terminal_viewer(key)
        assert line(host) == "detached"
        assert line(client) == "disconnected"
        assert not api("port.ready")["endpoints"]
        send(host, "quit")
        send(client, "quit")
        assert host.wait(timeout=5) == client.wait(timeout=5) == 0
        print("STAR/PORT denial, attach, revocation, reattachment and cells viewer passed")
    finally:
        for child in processes:
            if child.poll() is None:
                child.terminate()
                child.wait(timeout=5)
        if sys.exc_info()[0] is None:
            run("--workspace", "legacy", "--stop")
            for name in run("--sessions").splitlines():
                if name.startswith("dir_"):
                    run("--workspace", name, "--stop")
                    assert not (data / (name + ".folder.json")).exists()
                    assert not (data / (name + ".context.json")).exists()
            # Stopping a terminal workspace keeps the folder's plan. Reopen
            # from the same collection with no live pane identities.
            assert (data / (workspace + ".plan.json")).is_file()
            restored = api("folders.open", dict(project="unused", directory=str(projects)),
                           str(uuid.uuid4()))["id"]
            assert restored == workspace
            snapshot = api("folders.plan", dict(project=restored))
            assert len(snapshot["library"]["plans"]) == 3
            assert api("folders.read_plan", dict(project=restored, id=3))["title"] == "Beta direction"
            tasks = snapshot["tasks"]
            assert len(tasks) == 8 and all(not task["chats"] for task in tasks)
            assert {task["plan"]["key"] for task in tasks if task.get("plan")} == {"scope","review","sync"}
            assert snapshot["library"]["plans"][0]["approved_breakdown"] == 3
            assert {task["id"] for task in tasks if task["status"] == "Done"} == {1, 2}
            run("--workspace", restored, "--stop")
            print("Project plan survived shutdown with no stale assignments.")


if __name__ == "__main__":
    signal.alarm(300)
    # Include our trusted cleanup helper even in an isolated Python interpreter.
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    from proof_directory import ProofDirectory
    with ProofDirectory(prefix="sf-folder-",dir="/tmp") as directory:
        check(Path(directory), Path(sys.argv[1]).absolute(),
              Path(sys.argv[2]).absolute() if len(sys.argv) > 2 else None)
