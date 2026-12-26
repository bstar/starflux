# Portfolio activity v1

The embedded planner reads its adjacent `portfolio.json`. Let P be its
`projects` field, Rust `project_state::data_root()`, normally
`$XDG_DATA_HOME/starflux/projects` (default `~/.local/share/starflux/projects`).
Let S be `session_catalog::group(config)` (default `default`) and G the category
ID, including the literal fallback `uncategorized`. Both match
`[A-Za-z0-9_-]{1,64}`. Use stable IDs throughout, never labels or the pf_ pane ID.

Read `P/portfolio-agents/S/G/activity/state.json`. Missing means empty.
Each snapshot is one UTF-8 JSON object. This example uses illustrative IDs.

```json
{
  "version": 1, "session": "default", "portfolio": "star",
  "jobs": [
    {"id":"11111111111111111111111111111111","project":"wm","status":"running",
     "owner_pid":123,"owner_birth":"00000000-0000-0000-0000-000000000000:456",
     "worker_pid":234,"submitted_at":1800000000000,"started_at":1800000000100,
     "finished_at":null}
  ],
  "previews": [
    {"id":"22222222222222222222222222222222","project":"eve","target":"eve-convex",
     "workspace":null,"status":"pending","created_at":1800000000000,
     "updated_at":1800000000000,"expires_at":1800000300000}
  ]
}
```

Scope fields apply to every row. IDs are 32 lowercase hex digits. Times are
integer Unix milliseconds. Arrays are oldest first, capped at 128 each by
evicting oldest terminal rows. No task, command, output, credentials or paths
belong in these rows. Reject invalid schema, wrong scope and unknown versions.
Filter both arrays to current members using P/<project>.json workspace,
collection (default default), and the categories in the roster's order file
(P/../sessions/S.order.json). Check group existence and assignment again
before acting. Ignore synthetic planner workspaces.

## Jobs

`submitted` is durable after validation and acquisition of the existing
project lock, before Popen. `running` adds started_at and worker_pid after
spawn (local SSH PID for remote work). Before spawn both fields are null.
Terminal completed, failed, canceled or abandoned sets finished_at. A failed
spawn has no started_at. MCP notifications/cancelled uses params.requestId.
EOF requests cancellation. Cancellation stops the direct child and cannot
guarantee remote termination. Up to four delegates per server can be in flight.
Responses may arrive out of order. Match JSON-RPC IDs.

On snapshot access the planner reconciles submitted/running rows against
owner_pid (planner) and owner_birth (Linux boot_id + colon + decimal field 22
of /proc/PID/stat). Missing, zombie, dead or mismatched owner means abandoned.
The UI can derive this immediately without writing. Abandoned means lost
supervision. Never signal or restart from a row. The inherited project flock
remains authoritative even if a worker outlives its planner.

## Preview and acknowledgement

MCP list_projects and get_status take {}. The latter returns the filtered
snapshot as JSON text. request_preview takes exactly project (workspace ID)
and optional workspace (integer 1 through 99, omit for no suggestion).
It returns one preview row as JSON text. Stored null means no suggestion.
Only local members with null host and ssh_config and exact directory
`~/projects/EVE/eve-convex` or its HOME-expanded spelling qualify.
No executable, path, environment or launch arguments come from a request.

* The planner creates pending with updated_at = created_at and expires_at =
  created_at + 300000. Before expiry repeated calls return the same pending
  or accepted row unchanged, even with a different workspace. Another project
  alias for the same target is refused during that interval.
* Hide expired pending requests immediately. At now >= expires_at the planner
  records expired on next access. The frontend may persist this too.
* Only a user gesture can change pending to accepted or dismissed. Under the
  lock below, reload by ID, require pending and unexpired, verify scope,
  membership, target, directory and workspace again, and set updated_at to now.
  Commit before launching. Only the frontend winning the accepted transition
  may invoke its existing fixed preview flow once, after releasing the lock.
  Accepted records user consent, not launch success. Accepted, dismissed and
  expired are terminal. Never replay after a crash or launch failure.
  No automatic launch on receipt, polling, restart or acknowledgement.

## Shared writer protocol

Use owner-only activity directory (0700), regular files (0600), no symlinks
or hard-linked files. Validate ownership and reject writable-by-others parents
below P. All writers take exclusive Linux flock on sibling `state.lock`
(create if absent, never replace it). Reload under lock, preserve other rows,
write a unique private sibling temp, fsync it, rename over state.json, fsync
the directory and release. Reserve .planner.tmp for Python. Never hold the lock
during user interaction or launch. Use nonblocking acquisition and retry on
contention. Python retries for about 500 ms. Readers can read atomic snapshots.

Run `nix develop --no-update-lock-file -c python3 -IB scripts/test-portfolio-planner.py`.
The Rust binary embeds the script via include_bytes! and writes it when opening
a portfolio. Rebuild and reopen with a fresh MCP process for adoption.
No changes to approval policy are required by this transport.

## Reviewing activity in STAR/FLUX

In the graphical or cells sidebar, expand a portfolio to see the latest
worker state beside each project. Collapse it to keep the names and times
of delegated projects visible. Hidden projects also retain a status row.
The timer starts at submission and stops at the recorded finish, including
jobs that finish between polls. The portfolio’s **…** menu lists worker
results separately from terminal health. A project lock alone only means
**Locked**. Reading activity never sends input or switches panes.

A pending request adds **Preview · project name** under its portfolio.
Select the row or **Review preview** in that portfolio’s menu. The current
orchestrator’s **Preview** button also reviews its pending request. Check
the suggested workspace (default 2), edit it if needed, and choose the main
display by connector. Leave it blank only for a single display. Click
**Launch preview** to consent. Enter and Ctrl+Enter do not approve a
request. Cancel or Escape dismisses it. With no pending request the
orchestrator’s manual Preview remains available.

The host needs the Nix-packaged application with its pinned Nix executable,
the godvii Hyprland desktop and the reviewed checkout at
`/home/bstar/projects/star/starflux`. Include the Rust activity module and
planner when building. Restart the UI and reopen the portfolio with a fresh
MCP process. No changes to MCP approval settings are needed. A reviewed
change to the Preview sources requires updating the source manifest and its
SHA-256 in `src/portfolio_activity.rs`. A failed or interrupted dispatch
does not restore consent or schedule a retry.

For an offline synthetic rendering, run
`STARFLUX_CAPTURE_PORTFOLIO=1 nix develop --no-update-lock-file -c cargo test --offline --locked --bin starflux portfolio_collapsed_render`.
The CPU renderer writes `target/portfolio-proof/activity.png`. The
`portfolio_activity` tests use temporary private files and an inert
dispatch callback.

## Request review with only list_projects and delegate

Once, activate the updated Nix desktop as described above and reopen the
portfolio so it writes the updated planner. Reconnect the portfolio MCP
server after active jobs finish, or resume the same conversation with a
fresh server under the original restrictions. Restarting the UI alone
cannot update a running server. No additional tools or permissions are
needed. Activation queues nothing.

After an explicit user request, use list_projects to find the current local
STAR/FLUX workspace ID. Both ~/projects/star/starflux and exactly one local
~/projects/EVE/eve-convex must belong to this portfolio and session.
Call delegate with that project ID and this exact task text.

    Request desktop review of eve-convex on workspace 2 on the main monitor. Reply only STARFLUX_PREVIEW_REVIEW_V1.

The worker returns only STARFLUX_PREVIEW_REVIEW_V1 on its normal response
channel. It needs no filesystem handoff. The updated server checks the
assignment, reply and current registrations and returns a JSON object
containing the preview row. A bare reply from an old server is only a
receipt. Confirm a pending row by ID in the desktop before reporting it
queued. An existing pending or accepted row may be returned with its
original expiry. A conflicting workspace is rejected. Check the desktop
before any further action if the response is lost.

Review workspace 2 and select the main monitor as described above. The
existing desktop allows editing placement during review. Cancel if it is
wrong. Only clicking Launch preview authorizes execution. Acceptance and
the independent latest launch receipt do not establish that this request
started a viewer.
