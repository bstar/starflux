# Plans and tasks

Open a [project folder](categories.md) and select **Plans** beside
**+ New chat**, or press **Ctrl+B**, then **Shift+G**. A folder can have
several named plans. Each has its own document, outline and draft.
**Tasks** has a separate queue for execution.
Creating, importing or accepting a plan leaves that queue unchanged.

## Create a plan with an agent

1. Choose **Create with agent** or press **A**. Enter the outcome you want,
   such as *Keep chats available when an external display disconnects*.
   Leave the request blank if you want to discuss the goal first.
2. Use **Tab** or the provider button to select Codex or Claude. Choose
   **Start planning** or press **Ctrl+Enter**. STAR/FLUX opens a named chat
   with the folder as its working directory. Use an installed, signed-in
   provider. The request asks the agent to plan only. The chat retains its
   normal permissions.
3. Discuss the direction in that chat. The agent uses `submit_plan` to send
   its Markdown proposal to the folder. Reopen **Plans** and choose
   **Review draft**. Select a heading to read the section. Choose **Open
   chat** to request changes, or **Accept plan** to save the reviewed draft.
4. To revisit an accepted plan, select it and choose **Revise with agent**.
   The current document stays available through **Read current** during
   review. **Discard proposal** keeps the accepted version. Accepting or
   discarding closes the submission permission and leaves the chat running.

Other open plan lists pick up new drafts. A review stays on the version
you opened. If the draft changes, go back and open the latest version before
accepting. Use **Organize** to review old plans and their source files.

## Import a plan

On the Playtronics desktop, choose **Import plan** or press **I** to open
STAR/FOLD at the project folder. You can also use **Browse in STAR/FOLD**
or **B** in **Organize**.

1. Select one regular UTF-8 `.md`, `.markdown` or `.txt` file up to 2 MiB
   without symbolic links. Choose **Open** or press **Ctrl+Enter**.
2. Review the title and sections in STAR/FLUX. The first top-level heading
   or first line supplies the title. **Escape** cancels the selection.
3. Choose **Import plan** or press **Ctrl+Enter** to save the reviewed
   version. Import leaves the source untouched. Checkboxes and tables
   remain part of the document.

For files inside the project, STAR/FLUX keeps the relative path so you can
review changes in **Organize**. Selecting a changed file again offers
**Update saved plan**. For files elsewhere, such as Downloads, STAR/FLUX
keeps a private copy with the filename. Deleting the copy from Plans leaves
the original in place.

Choose **Project files** or press **F** to search suggested files or type
a project-relative path. **Ctrl+B** opens STAR/FOLD from this list. In a
terminal or without the desktop picker, **Import plan** opens the list and
**Ctrl+B** browses project folders. **Enter** opens a directory or previews
a file, and **Backspace** goes up a directory.

To import from the clipboard, press **P** or paste directly in the plan list.
You can also choose **Paste text** from **Project files**.

## Analyze a plan

Choose **Open in browser** (W) to use the [full Plans workspace](plans-browser.md).
Choose **Copy code** in the browser and **Paste code** (Ctrl+V) in Plans.
Check the folder and code, then confirm with **Ctrl+Enter**. With just one
tab waiting for this folder, **Pair browser** (K) skips the clipboard.
The native plan list and dashboard follow assignments and recent activity in
that folder. The browser service keeps running when you close the desktop.

Select a saved document and choose **Analyze** or press **Y**. Enter any
review questions, choose Codex or Claude with **Tab**, and press
**Ctrl+Enter**. The analyst uses a named chat with the provider’s normal
permissions. Open that chat to ask for changes.

The analyst reads the document in pages and checks the project against it.
Select the plan and press **D** to open the dashboard while work is underway.
Review each batch as it arrives. The approval button appears when the
analyst submits a complete report.

| Dashboard view | What to check |
| --- | --- |
| Milestones | Compare progress and open a milestone’s tasks. |
| Tasks | Inspect scope, priority, dependencies, blockers and acceptance criteria. Click a status count on desktop to filter the list. |
| Gaps | Review severity, open the source and evaluate the suggested response. Resolve a decision or reopen it. |
| Next steps | Check the proposed sequence and review independent work that can start together. |
| Agents | See live assignments and progress reports. Select a chat to open it. |
| Coverage | Follow links between sections, tasks and gaps. A link records a citation. Check whether the work actually covers the requirement. |

Use **Tab** or **Shift+Tab** to switch views, **↑** and **↓** to move between
rows, and **Escape** to return. **Read plan** opens the original text.
**Source** jumps to the cited section. **Expand** gives details the full width.

For the in-window dashboard on Playtronics, STAR/FLUX renders HTML using the
packaged Chromium in a temporary profile. The controller sends a bounded
view through a private pipe, receives pixels and control positions, and
handles navigation and actions itself. Plan content is displayed as text.
The terminal client, small windows and systems without the browser use
native controls. The dashboard needs no local web server.

### Approve, create tasks and assign agents

1. Check the proposal, especially unreferenced sections and high severity
   gaps. Choose **Review & approve**, then **Approve analysis**. This records
   the report. The task queue is still unchanged.
2. In **Tasks** on the dashboard, mark proposals with **Space** or a checkbox.
   Choose **Create selected**. With nothing marked, **Create tasks** previews
   all remaining proposals. The preview includes prerequisites, even outside
   the current milestone. Confirm the list to add the tasks.
3. Open a ready task and choose **Assign agent**, or use **Assign suggested**
   for independent tasks. Review the target, provider and optional focus
   before starting. **Add agent** gives another session its own assignment
   on a task. Use **Open task** for the separate queue and editing controls.

If another session changes a pending approval, return to the dashboard
and review the new version. **Analyze again** keeps the approved report
available under **View approved** while a proposal is pending. Replacing a
report resets gap decisions. Existing tasks keep their IDs, owner edits,
progress and assignments. Matching uses a stable key per plan. Tasks omitted
from a new breakdown stay visible under **Earlier breakdown**. When the saved
document changes, review a fresh analysis before creating or assigning work
from the dashboard.

## Organize and recover plans

Choose **Organize** or press **O** in Plans. The organizer includes likely
plan files that you have yet to import. **Needs review** includes flagged
items, changed or missing files and plans due for a 90-day review.
**Review file** previews a changed document before updating the saved copy.
Choose **Mark current** to record a review, **Archive** to hide a plan or
**Restore** to bring it back.

Use **Space** to mark several items or **Ctrl+A** to select the filtered
list. **Delete…** opens a review. Read the listed paths and the Git comparison
before confirming. For saved plans, **Keep files** lets you remove the private
copies only. Deleting a source removes the file from the working tree. Git
staging and history stay unchanged. An untracked file or a local edit may
have no matching copy in Git. Concurrent edits require another review.

The confirmation displays a private recovery directory under
`$XDG_DATA_HOME/starflux/projects`. Each deletion saves original file bytes
under `files/` at the same relative path, and saves each library entry as
`plan-ID.md` and `plan-ID.json`. To recover, check for newer files first,
copy the original back or import the saved Markdown, and review the recorded
analysis in the JSON. Importing creates a new document identity. Deletion
leaves tasks and their chats alone.

## From a goal to a handoff

Open **Tasks** from the folder menu, press **T** in the plan list or press
**Ctrl+B**, then **Shift+K** from the workspace. Each window keeps its own
selection and filters.

1. Choose **+ Task**. Enter a concrete outcome, a goal such as *Preview release*,
   a relative project path such as `starflux` and a brief that explains what
   to verify. Leave the project blank for work across the whole folder.
   **Ctrl+Enter** saves. Tasks with the same goal appear together in **Goals**.
2. Add a second task, such as testing the release. Put the first task’s number
   in **Requires**. The test now appears under **Blocked**. Select it and
   choose **Show blocker** to jump to the prerequisite.
3. Select a ready task and choose **Start agent…**. Review the initial prompt
   and target, optionally add a focus, and pick Codex or Claude with **Tab**.
   Click **Start** or press **Ctrl+Enter** to create a named chat. Each provider
   needs to be installed and signed in on the host.
4. Reopen **Tasks** and choose **Chats** to visit the assigned conversation.
   Review the evidence and choose **Done**. The test becomes ready when all
   its prerequisites are complete and all other blockers have cleared.

## Read the queue

**Next up** follows the current view. **Goals** shows completion and remaining
work by goal. Pick a goal to narrow the queue, search with **/** and use the
status tabs to find work that needs attention. Progress counts completed tasks.
The inspector links to prerequisites, downstream tasks and current chats.

| Status | Meaning |
| --- | --- |
| Ready | Open work with no outstanding prerequisite, hold or current assignment |
| Active | At least one linked chat still owns a terminal in this folder |
| Review | You requested review or every current assignee reported ready for review |
| Blocked | An unfinished prerequisite, a manual hold or a current agent’s blocker needs attention |
| Done | You marked the task complete or imported a checked item |

A linked chat may be idle, waiting for input or stopped. Its activity is shown
separately. Closing the last linked terminal returns open work to the queue.
The old link and its last note stay on the task until unlinked. Reusing the
same terminal number never transfers an assignment. Marking a task done does
not stop its chats. Reopening a prerequisite blocks its unfinished dependents
again. Use **Edit** to change **Requires** or clear **Hold until**.

The queue puts ready work first, followed by active, review, blocked and done.
Within a status, P0 is urgent, P1 high, P2 normal and P3 later. A prerequisite
inherits the highest urgency of its unfinished downstream tasks, even across
several steps. The inspector keeps your original priority visible. Ties favor
more unfinished direct dependents, then the assigned priority and task number.

## Coordinate several chats

- **Suggest batch** marks up to eight ready tasks in priority order within the
  current view and available terminal capacity. It skips project paths that
  overlap another pick or a live assignment on an unfinished task anywhere in
  the queue. Whole-folder work overlaps every project. A nested path overlaps
  its parent.
- Change marks with the checkboxes or **Space**. **Assign** opens a preview
  with one new chat per marked task. Use arrows to inspect each prompt. The
  provider and optional focus apply to the batch. Only confirmation starts
  chats. Completing a prerequisite never launches another agent automatically.
- For two agents on one task, choose **Add agent…** and describe a distinct
  part, for example *Only test upgrade and rollback*. The preview includes
  existing roles. **Chats → Link chat** associates an existing folder terminal
  without sending it any input. Unlinking leaves the chat running.
- All new chats start at the folder root with the provider’s usual permissions.
  Project paths guide the agents. They do not isolate files. An overlap warning
  helps you decide whether to divide the work or use [worktrees](worktrees.md).
  Review imported instructions before sending them to an agent.

Other windows pick up changes while the queue or goals are open. If the saved
queue changes while you edit or review an assignment, STAR/FLUX rejects the
stale change. Go back and reopen the updated task before trying again.

## Import a task checklist

In **Tasks**, choose **Import**, pick `TASKS.md`, `PLAN.md`, `GOALS.md`, `ROADMAP.md` or
`TODO.md` at the folder root or a discovered project root, and review the
new rows. Click **Import** or press **Ctrl+Enter** to add them.

```markdown
## Preview release
- [x] **T01 Build the candidate.** Record its digest.
- [ ] **T02 Test the upgrade.** Verify user settings survive. **Depends:** T01.
- [ ] **T03 Check the release notes.** Compare the changelog with the build.
```

The last heading becomes the goal. The importer reads single-line Markdown
bullet checkboxes and skips fenced examples. Unique leading IDs such as
`T01` or `APP-42` resolve `Depends:` within that file. Unresolved references
produce a hold for you to inspect. The source path and line are kept for
reference. Files must be regular UTF-8 files up to 512 KiB.

A table with the columns **Gate**, **Deliverable** and **Evidence required
to advance** (or **Evidence**) creates an ordered set of open tasks. Use
leading and trailing pipes on every row. The brief keeps the deliverable
and evidence. Each gate requires the preceding one in that table. Inspect
these links in the preview. Other tables and prose stay in the source.

Import is a snapshot. It never writes back to the checklist. Importing again
adds new items and preserves local edits, completion and assignments. Matching
uses the file and unique leading ID, falling back to the goal, title and
occurrence. Renaming an item without an ID can introduce a new task.

## Keyboard guide

| In Tasks | Action |
| --- | --- |
| ↑ / ↓, Home / End, Page Up / Down | Select a row or scroll expanded details |
| Tab / Shift+Tab, ← / → | Change the status filter |
| G, /, I | Browse goals, search, import |
| N, E, P | Create, edit, cycle assigned priority |
| Enter | Inspect the selection, choose a goal, preview a file or open a chat |
| Shift+Page Up / Down | Scroll the inspector while keeping the selected row |
| Space, M, A | Toggle a mark, suggest a batch, review an assignment |
| S, then L | Open task chats, then link or unlink the selected terminal |
| B, R, D | Find a blocker, request or return from review, complete or reopen |
| Delete | Preview removal. Remove dependent references first. |
| Ctrl+Enter | Save a form or confirm the displayed operation |
| Escape | Back out, clear marks or filters, then close |

Scroll over the inspector to read a long brief without moving the selection.
On small screens, use **Details** and **List** to switch panes and **More** to
reach additional actions.

## Storage and agent access

The folder and collection identify two private files under
`$XDG_DATA_HOME/starflux/projects` (normally `~/.local/share/starflux/projects`).
Both survive `--stop` and reopening the same path in that collection.
A moved folder or another collection has separate data.

- `dir_*.plan.documents.json` holds up to 128 plans and their proposals,
  up to 16 MiB in total, including analysis drafts and approved reports.
- `dir_*.plan.json` holds up to 512 tasks, 64 prerequisites and 64 linked
  chats per task, up to 3 MiB in total.

The read-only [`folders.plan` API](automation.md) and `project_plan` MCP tool
list named plans and the task queue. Use `folders.read_plan` or `read_plan`
with a library ID to read the accepted version. For large plans, request a
byte `limit` from 4 to 65536 and follow `next_offset` until it is null. A
planning chat can send
`title` and `markdown` to `submit_plan` for its own draft.

An analysis chat gets `submit_analysis` for its own document. A report includes
a summary, recommendations, gaps and at most 512 tasks. List prerequisite
keys in `needs` and cite source lines starting at 1. A plan-wide gap uses line
0. For a large report, start with `complete=false` and append batches with
`append=true`. Set `complete=true` on the last batch. The controller checks
references, duplicate keys, missing prerequisites and dependency cycles.

A chat launched from a task also receives `report_progress` for that assignment. It accepts `working`, `blocked` or
`review` with a short single-line note. A blocked agent can report `working`
again once unblocked. These tools cannot complete work or start an agent.
A manually linked or separately resumed conversation has no progress grant.
