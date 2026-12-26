# Portfolio orchestration

Click the portfolio title to open its orchestrator in the right-hand area of
STAR/FLUX. Click the folder icon to expand or collapse the list independently.
Select a project to return to its existing terminals. Select the title again
to resume the same orchestrator. Its conversation belongs to the portfolio.
Old team records are ignored and the former manager is a regular project.

The orchestrator starts the interactive default harness, Codex, with high
reasoning effort. Its instructions restrict it to planning and delegation.
Codex runs read-only with shell execution disabled. The launcher preapproves
only `list_projects` and `delegate` for the portfolio server. When the original
Codex planner lacks either setting, opening the portfolio selects an updated
planner or starts one in a separate tab. The previous chat stays open.
Use **Add project** and choose the portfolio to register another repository.
The portfolio service
offers `list_projects`, `delegate`, `get_status` and `request_preview`. It checks membership on
every call, including hidden projects. The planner can ask for clarification,
hand off focused tasks, review worker reports and plan follow-up work.

## Inspecting the latest local Preview launch

On godvii, the Orchestrator header and footer show the latest launch for a
portfolio containing the registered local `~/projects/EVE/eve-convex` project.
The planner's existing `get_status` returns a separate `launch` object only
for that membership. A missing field can also mean the planner is running an
older script. **Accepted** records a user's decision. It does not establish
that a launcher ran or a viewer appeared. There is no new planner action.

Both the GUI and `.#preview --launch --workspace 2` use the workstation
launcher. They share one account-wide receipt, including launches on other
workspaces, focus of an existing viewer and private reattachment. Check the
attempt time and workspace before attributing a result to your action.
There is no request ID or per-portfolio launch history.

A project worker on the same account can read the sanitized result from
the STAR/FLUX root over the existing connection. In the pinned shell run
`python3 -IB scripts/portfolio-planner.py --launch-status`. On x86_64 Linux
with the current pinned interpreter already cached, this equivalent command
also works without a Nix daemon, network, MCP reload or display.

```sh
/nix/store/d64q19q1xjdwfhqx6czvrjgrhq0n3lcc-python3-3.14.7/bin/python3 -IB scripts/portfolio-planner.py --launch-status
```

This command reads only the receipt for status. It creates no activity,
approval, session or launch. The timestamp is Unix milliseconds (`attempt_ms`)
and the GUI uses UTC. Each stage has fixed guidance. Preparation covers inputs
and builds, preflight covers the host and workspace, spawn starts the viewer
and placement checks its identity and location. Recovery checks an existing
reservation. Attach stages refer to a replacement viewer for that reservation.
Only the existing placement or re-focus checks can report `verified`.
This says nothing about Android readiness or whether the viewer is still open.

The launcher atomically replaces `~/.starflux-preview/latest` (0600 under
0700) with the attempt time, workspace, stage and outcome. Readers derive
guidance from these fields and reject malformed, future or unsafe data as
`unknown`. A running record whose writer lock has gone is `interrupted`.
At 15 minutes the result becomes `stale` and `placement_verified` is false.
A later admitted attempt supersedes all earlier writers, even at the same
timestamp. After interruption inspect the existing reservation before retrying.

Recording begins after launch argument, workstation and account validation.
Planning, SSH setup, approval, GUI dispatch errors and failures before the
launcher starts (including Nix evaluation or realization) cannot update this
receipt. If storage is unavailable there may be no new evidence. An unchanged
timestamp cannot establish success for a new action.

## Checking planner tools after an upgrade

Open **Planner tools** beside **Preview**. Reopening Orchestrator updates the
private script and reattaches to the existing terminal. It cannot reload Python
in an existing MCP server. STAR/FLUX opens this panel automatically if it saw a
matching server survive a script change. On Linux it checks the Python executable,
exact portfolio script and client arguments, boot ID, PID and process start tick.
The private `planner.previous.json` record contains only process identities.
The check runs on opening the panel. It cannot inspect the client's tool cache.
A replacement that happened before tracking began, inaccessible process data
or a restarted server can all leave loaded tools unknown.

1. Wait for all turns and delegated jobs to finish, save drafts and record the
   conversation ID. Keep this terminal and the project workers intact.
2. In the same conversation, use the client's server controls **only if** they
   offer reconnect for `portfolio` alone. STAR/FLUX has no verified reconnect
   command for these interactive launches. A global reload affects other servers.
3. If unavailable, leave the session open. The [tested resume paths](agent-lifecycle.md)
   use Codex `resume ID` or Claude `--resume ID` with the original launch options.
   A bare resume loses the planner launch restrictions. Only use a recovery
   path that preserves the exact ID, portfolio directory, MCP configuration,
   planning instructions and restrictions after the original writer has exited.
   STAR/FLUX does not provide that relaunch action in this panel.
4. Check the client's portfolio tool list for `get_status` and `request_preview`.
   Confirm a read-only `get_status` succeeds. Do not submit a preview to test.
   Client filters or approval settings can hide or deny tools even on a new
   server. Keep existing permissions. Only the original two handoff tools
   are explicitly preapproved in the Codex launcher.

## Allow network access for a trusted local project

On Linux, right-click the project in the sidebar and choose **Worker network…**.
Check the directory, type `trust` in the second field and choose **Accept**.
**This grants new local Codex portfolio workers broader network and local
socket access, including services other than Nix.** Only enable it for code
and tasks you trust. The desktop saves this choice privately by workspace ID
and canonical directory. The default is off. To turn it off, reopen the same
dialog, type `revoke` and accept. Running jobs keep their original permissions.

After updating STAR/FLUX, reopen **Orchestrator** and reconnect its portfolio
MCP server once active jobs finish. The server reads the choice on each new
delegation, including after planner resume. Workers use ephemeral Codex exec
with workspace-write and the documented
[`sandbox_workspace_write.network_access`](https://developers.openai.com/codex/config-reference/)
setting. The planner stays read-only. SSH, Claude, ordinary panes and approval
policies are unchanged.

Trusted workers get the desktop Nix executable first on PATH and a fresh
private XDG cache. Run `nix develop --no-update-lock-file` or
`nix build --no-update-lock-file --no-link` with the desktop account's normal
daemon permissions. No preparation or package review is required for these
commands. While enabled, this choice takes precedence over a prepared shell
for ordinary delegations. Revoking restores the previous preparation state.
The separate desktop package action still requires its own review.

## Prepare Nix tools for a local Codex worker

Right-click a project and choose **Nix workers…**. This is optional. Before
approving, review the directory, `flake.nix`, `flake.lock`, imports, dependencies
and default shell on the desktop host. Compare the displayed SHA-256 prefixes.
Type `prepare` in the second field and choose **Accept**. Esc cancels without
changing the current choice. Use the same action to refresh, or type `disable`
to restore ordinary delegation. Wait for the desktop result before delegating.

Approval runs a fixed `nix print-dev-env --json --no-update-lock-file
--no-accept-flake-config .#default` with the desktop account's normal Nix
credentials. It can evaluate project code, fetch inputs and build missing
tools. Only approve trusted projects. The Nix package supplies Nix and Python.
Other desktop builds need both on the controller PATH. Use a canonical absolute
local directory outside the private STAR/FLUX state tree. The controller needs
`bwrap` on PATH and a recent Codex supporting shell environment overrides.
Preparation alone grants no daemon access, interactive escalation or host command tool.

After upgrading, reopen the portfolio and reconnect the planner after active
jobs finish. An already running planner still uses its old code. With the
updated server, use **list_projects** and **delegate** as usual. Preparation
belongs to the workspace ID and checkout, independently of Preview approval.
A planner with only those two tools can use a prepared project if its service
can read the private project state and create locks and temporary directories.
The desktop action is the only approval step. No task text grants approval.

The worker uses non-login commands under Codex workspace-write. It gets store
paths for tools, selected library, compiler and package discovery variables,
a directory containing only the controller's sandbox helper, and a fresh
mode-0700 XDG cache under `/tmp`, removed after the job. Shell hooks, arbitrary
exports and shell functions are excluded. This supports a subset of default
shells. Check `STARFLUX_NIX_WORKER=1`, `type -a` and cache writability before
working. Run the pinned tools directly. A shell requiring additional setup
needs a project change or a separately supported environment.

A failed build, moved project, changed flake or lock, invalid receipt or missing
store directory blocks prepared delegation. Check the desktop build logs and
daemon access, then review and refresh. Receipts are private files under
`starflux/projects/worker-nix` in the desktop data directory. They do not keep
store paths alive. Changes to imported files alone are not detected, so refresh
after changing them. SSH, Claude and ordinary panes do not consume this
environment. Disable it before switching an opted-in project to another worker.

## Review a local STAR/FLUX package

On the updated desktop, prepare the canonical local checkout
`/home/bstar/projects/star/starflux` first. Reopen **Nix workers…**, type
`review` and accept. This works with an older running planner. Check the
workspace ID, directory, source digest, pinned Nix executable and arguments.
Review the checkout itself, including untracked files, before typing `build`
and accepting. Esc cancels. Approval expires after five minutes and covers
one attempt. The fixed command runs in a private source copy outside Git.

```sh
nix build --offline --no-update-lock-file --no-accept-flake-config --no-link .#starflux
```

The updated planner also accepts an exact `delegate` task of
`STARFLUX_PACKAGE_REVIEW_V1` for that project. This records a pending request
for ten minutes. Open the same desktop review to see it. A fresh direct
review is available without a pending request. Use `STARFLUX_PACKAGE_STATUS_V1`
to read the target, source SHA-256 and status. Prepared workers receive the
same summary with their next assignment. Changing the source invalidates
the result. No task grants approval or chooses command options.

The build uses the desktop account and needs cached inputs and normal Nix
access. The snapshot includes untracked source modules and scripts. It omits
Git metadata, build outputs and Python caches. Review the fixed flake hashes
in `scripts/portfolio-planner.py` when changing the release pins.

## Worker handoffs

Workers in other repositories do not automatically inherit STAR/FLUX's
[agent instructions](../AGENTS.md). Include this in every project assignment.

> Use this project's pinned Nix environment to provision and run all tools for setup, execution and verification. Never fall back to ambient tools or unpinned sources. Report the Nix entry point, commands, results and any missing pins, tools or permissions.

The planner reviews this evidence without running commands.
Directory selection alone does not activate a shell. Provision Python, SSH
clients and agent CLIs through pinned Nix too. Authentication and remote
access remain host prerequisites.

Each handoff runs a fresh low-effort worker in the selected project's directory.
Ordinary sessions keep their settings. While the worker runs, STAR/FLUX marks
the project **Locked** and counts it as working. Other projects remain available
for ad hoc requests. The lock releases when the worker exits, including after a
failure. Already running processes and editors outside STAR/FLUX can still
change files.

New portfolio spaces use the `default_harness` setting, either `codex` (default)
or `claude`. Python 3 and the authenticated CLI are required. Remote workers
also need noninteractive SSH and the CLI on the remote host. Each project
needs an explicit working directory.
