#!/usr/bin/env python3
"""Exercise the folder sidebar in both private session-manager presentations."""
from pathlib import Path
import subprocess
import sys


def check(client, wait, cells):
    """Called by test-session-manager.py with a real controller and disposable folder."""
    view = client.snapshot()
    folder = view["active_folder"]
    original = view["panes"][0]["pid"]
    first = f"folder-tab:{folder}:0"
    second = f"folder-tab:{folder}:1"
    create = f"folder-new:{folder}"

    def rows():
        return client.snapshot()["categories"]["rows"]

    def titles():
        return [r["name"] for r in rows() if r["id"].startswith("folder-tab:")]

    def click(row_id, label, button=0):
        if cells:
            def position():
                state = client.snapshot()
                width = state["project_navigation"]["sidebar_width"]
                for y, line in enumerate(state.get("cells_screen") or []):
                    x = line[:width].find(label)
                    if x >= 0:
                        return x, y
            x, y = wait(position, "Missing cell row " + label)
            for phase in ("down", "up"):
                client.pointer(phase, x, y, button)
        else:
            def hit():
                return next((h["rect"] for c in client.scene["components"] if c["kind"] == "surface"
                             for h in c["surface"].get("hits", [])
                             if h["action"] == "categories:" + row_id), None)
            rect = wait(hit, "Missing graphical row " + label)
            viewport = client.scene["viewport"]
            x = rect["x"] + rect["width"] // 2
            y = rect["y"] + rect["height"] // 2
            for phase in ("down", "up"):
                client.input(dict(kind="pointer", action=phase, button=button, modifiers=0,
                                  x=x*viewport["columns"]//viewport["width"],
                                  y=y*viewport["rows"]//viewport["height"], pixel=[x, y]))

    def provider(name):
        wait(lambda: client.snapshot().get("chat_provider") == name, "Missing provider " + name)

    # The existing, unnamed live shell and every project are absent.
    assert [r["id"] for r in rows()] == ["category:" + folder, create, "category-end:" + folder]
    assert "(0)" in rows()[0]["name"]
    client.resize(32, 10, 320, 240)
    client.shortcut("char:C", 1)
    provider("codex")
    if cells:
        screen = "\n".join(client.snapshot()["cells_screen"])
        for label in ("Chat name", "Codex", "Claude", "Terminal", "Cancel", "Start chat"):
            assert label in screen, (label, screen)
    else:
        def buttons():
            return {h["action"]: h["rect"] for c in client.scene["components"] if c["kind"] == "surface"
                    for h in c["surface"].get("hits", [])}
        wait(lambda: "modal:provider:terminal" in buttons(), "Missing provider buttons")
        controls = buttons()
        for kind in ("codex", "claude", "terminal"):
            r = controls["modal:provider:" + kind]
            text = controls["modal:field:0"]
            assert text["y"] + text["height"] <= r["y"]
            assert r["y"] + r["height"] <= controls["modal:accept"]["y"]
    client.key("tab")
    provider("claude")
    client.key("backtab", 1)
    provider("codex")
    client.key("escape")
    wait(lambda: not client.snapshot()["modal_open"], "Cancelled chat still open")
    assert client.snapshot()["panes"][0]["pid"] == original and not titles()
    client.shortcut("char:r")
    wait(lambda: client.snapshot()["modal_open"], "Name current chat did not open")
    client.paste("Trace wake")
    client.key("enter")
    wait(lambda: titles() == ["Trace wake"], "Named chat missing")
    client.resize(120, 40, 1200, 800)
    click(create, "+ New chat")
    provider("codex")
    client.key("backtab", 1)
    provider("terminal")
    client.paste("Check build")
    client.key("enter")
    wait(lambda: titles() == ["Trace wake", "Check build"], "Second chat missing")
    assert [r["id"] for r in rows()] == ["category:" + folder, create, first, second, "category-end:" + folder]
    assert "(2)" in rows()[0]["name"]
    assert all(not r["summary"] for r in rows() if r["id"].startswith("folder-tab:"))
    assert client.snapshot()["active"] == 1
    click(first, "Trace wake", 1)
    menu = wait(lambda: client.snapshot().get("context_menu"), "Right click did not open a chat menu")
    assert menu["title"] == "Chat"
    index = next(i for i, item in enumerate(menu["items"]) if item["action"].startswith("categories:folder-rename:"))
    client.action(f"menu:item:{index}")
    wait(lambda: client.snapshot()["modal_open"], "Rename chat did not open")
    client.key("char:e", 2)
    client.key("char:u", 2)
    client.paste("Trace audio")
    client.key("enter")
    wait(lambda: titles() == ["Trace audio", "Check build"], "Background rename failed")
    assert client.snapshot()["active"] == 1
    click(first, "Trace audio")
    wait(lambda: client.snapshot()["active"] == 0 and client.snapshot()["panes"][0].get("pid") == original,
         "Naming and reopening a chat replaced the original shell")
    assert [r["id"] for r in rows() if r["active"]] == [first]
    client.resize(40, 12, 320, 240)
    print("Named chats, provider selection, cancellation, right-click rename and reuse passed.", flush=True)


if __name__ == "__main__":
    for flags in ([], ["--cells"]):
        subprocess.run([sys.executable, Path(__file__).with_name("test-session-manager.py"),
                        "--narrow", *flags], check=True)
