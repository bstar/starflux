# Plans in a browser

In **Plans** (Shift+G), select a plan and press **W** for **Open in browser**.
Choose **Copy code** in the browser. In the star/FLUX plan list or dashboard,
press **Ctrl+V** or click **Paste code**. Check the eight digits and folder,
then choose **Allow** or press **Ctrl+Enter**. **Esc** cancels. The desktop
grants that tab owner access to the selected folder. Use the command line
for read-only access.

With only one tab waiting for this folder, press **K** for **Pair browser**
to skip copying. If the browser blocks copying, it selects the digits for
**Ctrl+C**. You can also use **Ctrl+Shift+V** or your terminal’s paste
command in Plans. Each code lasts 60 seconds.

## Without a desktop window

From a registered project folder on the same Linux computer, run

```sh
starflux plans open --plan 1
starflux plans pair CODE
```

Replace `CODE` with the digits from this tab within 60 seconds. The
first command starts the local service when needed. Omit `--plan` to use
the first visible plan. Use `--folder PATH` or `--project ID` on both commands
to disambiguate registrations. Add `--print` to `open` to get the URL on a
machine without a default browser.

- `starflux plans pair CODE --read-only` permits viewing the entire selected
  folder, including plan text, activity and reported evidence.
- `starflux plans pair CODE --all` includes **every currently registered local
  folder**. Add `--read-only` to limit access. **Switch plan** lists these folders
  and their plans. New registrations need a new pairing.
- `starflux plans status` prints the address and paired tab count.
- `starflux plans revoke` invalidates all pairings. Workers check authorization
  before claiming a message. Work already handed to a provider can continue.
- `starflux plans stop` stops this user's web service. It leaves terminals running.

The service binds only to IPv4 loopback. It saves a port so the bookmark keeps
working across restarts. Use `starflux plans serve` to run in the foreground.
If that port is occupied, first check `status`, then use `serve --port 0`
to select a free one and update the bookmark. An inactive service needs a local
launcher. To start at login, a user service can run the installed binary
with `plans serve` in the user's normal desktop environment.

Pairing is per tab, held in memory. Reloading, restarting the service, or
30 minutes without interaction requires pairing again. Browser history can
contain folder and plan identifiers and navigation selections. Never forward
the port, proxy this origin or share access with an untrusted browser profile.
All clients and the local provider run under your account. This is a personal
workspace for trusted local users. Remote folders are excluded.

## Plan a sprint

A plan with tickets opens on **Board**. A plan awaiting its first breakdown
opens on **Analysis**. Bookmark `#board/cards` or `#board/hierarchy` on a
plan URL to open that view after pairing.

- **Board** starts with Task, Chore and Testing columns for a proposal.
  Once queue tasks exist, the default is Workflow. Change **Group by** to
  Workflow, Ticket type, Epic, Sprint or Risk. Scroll a column to see its
  remaining tickets. On narrow screens choose a column above the cards.
- **Hierarchy** groups tickets by Epic → Feature → Story. Expand a row
  to inspect its children. Its board icon opens just that branch. Each row
  totals the matching tickets, completed work, points, blockers and risk.
  Pick an Epic in the sidebar to narrow either view.
- Choose **Clear** for open, unassigned work with no known blockers.
  Sort by **Unlocks most** to see tickets with the most downstream work.
  A clear proposal still needs approval and queue creation. **Blocked**
  includes unfinished prerequisites, holds, reported blockers and overlapping
  assignments. Holds and high risk can overlap other counts.
- Open a card to inspect the brief, acceptance tests, owner decisions,
  source line, agent history and direct dependencies. Follow another ticket
  to trace a blocker or use **Map** for the graph. Owners can edit links
  on open unassigned queue tasks. The server retains external links and
  checks for cycles. Placing a hold prevents new starts. Running agents
  continue until explicitly stopped.

### Suggested and reviewed fields

Milestones suggest Epics. Source headings, project scope and acceptance
criteria supply Features and Stories. The leading verb suggests the ticket
type. **≈** on a point value or total means it includes an automatic size.
Relative estimates use scope, brief length, type and dependencies. They
do not predict hours or a delivery date. Risk indicators use signals
such as owner holds, dependency counts, large estimates and open findings
on the same source line. Open a ticket to see its reasons.

Use **Edit ticket** to set or restore fields. Select several tickets and
choose **Edit selected** to apply only the changed fields. Drag a card
between type, risk, sprint or Epic columns to preview a change. Workflow
reflects real queue and agent state. Use task creation, agent assignment,
holds and result review to move work forward.

**Plan sprint** adds or moves checked tickets to a named sprint. The
preview includes existing members, highlights prerequisites outside the
sprint and compares total points to an optional capacity. This capacity
applies only to the current comparison. Read-only tabs can explore the
same calculation with **Preview sprint**.

Only confirmed owner edits persist. Ticket planning stays separate from
approval, task creation and agent assignment. The service saves overrides
by ticket key and source revision under
`plans/<folder-id>/boards/<plan-id>-<document-digest>.json`. A new
source revision gets its own overrides. Existing queue tasks referencing
an older document are marked accordingly.

## Review before starting

1. **Analysis** shows the proposed and approved reports, differences, findings,
   recommendations and section coverage. **Source plan** reads the accepted
   document through the last page. Follow a line link to check the requirement.
   An incomplete report stays provisional. An analyst can send more batches.
2. **Review & approve** accepts a complete report for this revision. A replacement
   resets finding decisions. The previous proposal is archived. Existing tasks
   keep their saved instructions and IDs.
3. On **Board**, choose **Create tasks** for selected proposals or use
   **Create selected** in **Tasks**. Missing
   prerequisites are included and holds carry over. No chat starts here.
   Inspect a held task to record a decision before assigning it.
4. **Assign work** suggests ready tasks. Review effective priorities, occupied
   paths, the exact brief, common focus, provider, free slots and permissions.
   Start at most eight at once. Paths coordinate work across all plans in the
   same checkout. They provide no filesystem isolation. Use separate worktrees
   for work requiring separation. A second assignment on one task requires
   a distinct focus.
5. **Overview** and **Agents** show current work. Select a chat, a mark in
   run history or an event in the activity log. **Review inbox** groups input,
   evidence review and owner holds. Press **/** to find work by name, key,
   project or source heading.

All changes use a preview and a separate confirmation. A preview expires in
two minutes. When another tab or the desktop changes the plan or assignments,
refresh and inspect the new state. A disconnected tab keeps the last snapshot
and lets you draft. Reconnecting never sends a draft automatically.

## Chat and result review

A browser-started Codex chat uses a local `codex app-server` in a named
STAR/FLUX terminal. Install and sign in to Codex on the host first. Analysis
requests a read-only sandbox. Assigned tasks request workspace write access.
Provider usage can incur charges. Approval decisions stay in the native chat.
Inspect the request there and type the displayed approval or decline command.
The browser can answer a single supported, non-secret question. Answer groups
of questions in the terminal. Unsupported provider requests fail closed.
Claude assignments use the native Claude chat and its normal permissions.
For unverified or pre-existing chats, use the native terminal to send input.

- **Review prompt** (Ctrl+Enter in the composer) shows the exact destination
  and text. Confirm to send. A busy chat can wait for one next-turn message.
  Withdraw before claim. Queued requests expire after 15 minutes. A provider
  acknowledgment confirms delivery only.
- **Connection** shows recent owner receipts for this plan. Check here after
  an interruption. An uncertain or partial result calls for inspection of the
  linked chats and queue. Never assume a missing response means the action
  failed. The service does not replay a launch on restart.
- **Timeline** records public messages and summaries of observed commands,
  file changes, tool calls and plan reports. A terminal link alone does not
  establish current progress. Earlier work can lack history. Keep secrets out
  of public notes and evidence.
- The scoped `report_evidence` tool accepts single-line `name`, `procedure`,
  `revision`, `detail` and `outcome` (passed, failed, skipped or artifact).
  The agent requests review with `report_progress`. Compare its claims to the
  acceptance tests and actual changes. STAR/FLUX does not run or independently
  attest those checks. Each active assignment needs current evidence.
  Rerun failed or skipped checks under the same name. **Request changes**
  opens a new review cycle once Codex accepts the prompt.
- **Mark done** can release dependents. It leaves the chat open. Use the
  chat's settings to stop a managed provider separately. Partial file changes
  remain. Use the desktop to retire terminal slots or edit assignments.

## Storage, upgrades and recovery

The browser uses the [existing library, queue and terminal model](project-plan.md).
No import or migration is needed. Register the folder and open it in the
desktop at least once before assigning work. Install matching STAR/FLUX builds
for the CLI, provider workers and desktop. Reopen the desktop to pick up the
browser buttons. Stop the old web service before changing versions.

Under `$XDG_DATA_HOME/starflux` (default `~/.local/share/starflux`), existing
models stay in `projects/`. The `plans/` directory holds the saved port, private
operation receipts, per-folder revision archives, live metadata and recent
public activity. Activity is limited to 2,048 records or 2 MiB per folder
and filtered to 30 days. The browser lists the latest 50 receipts per plan.
Prompt delivery uses the user's private runtime directory, separate from the
activity log. Providers may keep their own chat transcripts.

To return to the native workflow, revoke access and stop the service.
The shared queue stays available. Before the first browser write, STAR/FLUX
saves a verified copy of existing model files under
`plans/<folder-id>/before-browser/`. For manual recovery, first stop all
writers and back up the current data. Check the manifest, folder identity
and digests. Compare the saved and current revisions before restoring selected
files. A file absent from the manifest may have been created later. Avoid
overwriting newer work or resurrecting stale terminal owners. Source changes
and provider activity require separate recovery.

## Local verification

From the STAR/FLUX checkout, the optional Plans shell supplies Chromium,
Prettier and Ruff through the project lock.

```sh
nix build --no-update-lock-file .#starflux
nix develop --no-update-lock-file --impure --expr 'import ./packaging/plans-shell.nix' -c bash -c 'python3 -IB scripts/test-plans-browser.py ./result/bin/starflux --browser "$(command -v chromium)"'
```

The test creates private projects and a local protocol fixture. It uses
no account credentials or model service. Omit `--browser` for the API,
launch, delivery and restart tests alone.
