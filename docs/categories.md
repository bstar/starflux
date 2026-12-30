# Project folders

On the Playtronics desktop, choose **+ Open folder** to open STAR/FOLD.
Navigate into the parent directory of your repositories and click **Select**
or press **Ctrl+Enter**. STAR/FLUX opens the folder immediately. Each terminal
or agent session belongs to the folder. One conversation can span every
repository in it.

To type a path, cancel the picker. You can reopen it with **Browse in STAR/FOLD**
or **Ctrl+B** in the path field. In a terminal or without a desktop picker,
enter the path directly or run `starflux --folder ~/projects/playtronics`.

## Named chats

The **Folders** sidebar lists your folders and their named chats. The number
beside a folder counts its chats, including those running in the background.
Click the folder icon to collapse the list. Click a chat to return to it.

1. Select **+ New chat** in the folder, or use **Ctrl+B**, then **Shift+C**.
2. Enter a task name such as **Improve desktop startup**. Choose **Codex**
   (the default), **Claude** or **Terminal**. Use **Tab** to switch.
3. Press **Enter** to start. Escape cancels without creating a terminal.

Repeat for another task such as **Diagnose audio dropouts**. Each chat starts
at the folder root and has its own terminal and history. Both can work in any
of the folder’s projects. They share files on disk. Use separate Git worktrees
when tasks need independent edits to the same checkout.

To rename a chat, right-click its row and select **Rename chat…**. You can
also use **Ctrl+B**, then **r**, to name or rename the current terminal.
Choose a descriptive name up to 64 characters. A slot number such as **1**
or an automatic title such as **Terminal 1** stays out of the sidebar.

Open [**Plans**](project-plan.md) beside **+ New chat** or press **Ctrl+B**,
then **Shift+G**. Create a plan with an agent, import a document and review
revisions. Open **Tasks** separately with **Ctrl+B**, then **Shift+K**, to
manage dependencies and assignments. Both are in the folder menu.

## Finding existing work

- **+ Tab** opens a plain shell. Give it a name to show it as a chat.
- Open the folder’s **⋯** menu and choose **Other terminals** to find
  unnamed terminals, including ones retained from older project workspaces.
  Select a terminal and use **Name current chat…** or **Ctrl+B**, then **r**.
  Naming keeps the process, working directory and conversation intact.
- The same folder menu offers **Browse projects**. **Ctrl+B**, then
  **Shift+P**, opens it for the current folder. The searchable grid refreshes
  the project map. Type to filter paths, use arrows to highlight a project
  and Page Up or Page Down to change pages. Enter shows its path and Escape
  closes the grid. Your chat and working directory stay in place.
- Opening a child path through **Open folder**, `--folder` or a directory
  alias returns to the containing folder. An outer folder takes precedence
  over earlier nested registrations. New chats always use the folder root.
- To find standalone work outside your folders, right-click the sidebar
  background and select **Other sessions…**. Opening a parent folder groups
  existing terminals by canonical path. Named collections stay separate.

## Discovery

The scanner recognizes Git repositories, linked worktrees, common build files,
browser extension manifests and immediate source directories. Inside a project it also looks for nested Git roots. It lists up to eight
source filenames per project to help locate entry points. It skips symbolic links, hidden directories, dependency trees and
common output directories. It looks up to sixteen levels deep with a budget of 32,768
entries and 512 projects. Check `truncated` and `unreadable` in the JSON output
if something is missing. Open a narrower folder to inspect a large tree.

Discovery reads names and metadata. It never runs repository code, evaluates
flakes, enables discovered MCP servers or merges nested agent instructions.
The folder is a working directory, not an access control boundary. Use the
instructions and pinned environment in each target checkout.

## Agent context

```sh
starflux --folder-context ~/projects/playtronics
starflux --folder-mcp ~/projects/playtronics
```

The first command prints JSON. The second serves read-only MCP tools over
stdio. `folder_context` rescans the folder, `project_plan` lists plans and
the task queue, and `read_plan` returns an accepted document by ID.
Codex and Claude chats started through **+ New chat** include this server.
A chat created through **Plans** can use `submit_plan` to post its draft for
review. A separate analysis chat can use `submit_analysis` to propose a
breakdown, source references, gaps and recommendations for the owner.
A chat assigned through **Tasks** can use `report_progress` for its
own task. New folder terminals receive
`STARFLUX_FOLDER` and `STARFLUX_FOLDER_CONTEXT`. The latter names a private
JSON snapshot outside the source tree. STAR/FLUX refreshes it when starting a
chat, browsing projects or loading a folder whose top-level directory changed.
Existing terminal environments stay intact.

Open folders, shells and conversations keep their own identities. No transcript
is copied into another conversation. See [session recovery](agent-lifecycle.md)
and [STAR/PORT](machines.md).
