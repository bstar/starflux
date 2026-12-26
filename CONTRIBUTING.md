# Building and verification

Follow the [agent instructions](AGENTS.md) for all tooling. Run bare commands below inside the locked `nix develop` shell, including setup and acceptance helpers. Check that optional tools and workstation launchers resolve to the pinned environment or its build outputs before use. Report missing pins.

The application and terminal client belong to one Cargo workspace and inherit the same immutable STAR/CORE pin. Never commit a lockfile generated with a path override. `scripts/dev-candidate.py` keeps candidate manifests and locks disposable.

```sh
nix develop --no-update-lock-file -c ./scripts/build-local.sh
nix develop --no-update-lock-file -c scripts/check-release
nix flake check --no-update-lock-file --print-build-logs
```

## Local portfolio rollout

From the trusted checkout at `/home/bstar/projects/star/starflux`, keep the
checkout unchanged between build and launch. Use a host with Nix daemon and
display access. The second command opens a graphical frontend.

```sh
nix build --no-update-lock-file --impure --no-link .#starflux .#preview
nix run --no-update-lock-file --impure .#starflux -- --graphical </dev/null
```

Git flakes omit untracked files. Here the impure evaluation reads only the
named missing planner, activity module and Preview inputs from the matching
checkout. A pure release needs these files in the Git source. Keep the
reviewed Preview manifest and its Rust digest in sync with the flake.

In the new window, open **Orchestrator** from the intended nonempty portfolio.
This refreshes its private planner.py. The same portfolio reuses its terminal
and saved command. An already running MCP server still has the old code.
Wait for delegated jobs to finish and preserve the conversation ID. Use the
client's in-session reconnect for the portfolio MCP server if supported.
Verify that the server lists `get_status` and `request_preview` and that
`get_status` succeeds. If reconnect is unavailable, leave the session intact
until a conversation-preserving resume under the same restricted configuration
is confirmed. Avoid resetting workspaces or terminating shared servers.

Codex explicitly preapproves only `list_projects` and `delegate` with approval
prompts disabled. Check existing client tool filters and authorizations if
the new tools are hidden or denied. A preview request only queues the current
portfolio's local eve-convex project for user confirmation.

## One-time recovery of a failed private B desktop

Use this only on godvii for the original private B viewer that reached
placement but never created its application state. From the owner terminal
on the same outer STAR/WM display, inspect with `target/eve-preview --inspect-b`.
An unavailable viewer does not establish that SCREEN has quit.

With no recording or export active, focus the B viewer, press Ctrl+Esc,
then lowercase q. Allow SCREEN to save and quit. Closing the window alone
can leave its controller running. Once both have exited and workspace 2
is clear, run the following from the checkout on the original connector.

```sh
target/eve-preview --restart-b --main DP-4
target/eve-preview --inspect-b
```

Recovery revalidates the original pair, boot, display, reservation and
viewer records. It reuses the B project home and keeps the original receipts
alongside a single new `.preview-b/.restart` attempt. Placement alone does
not prove a first frame. Check for the visible flux-b terminal. If the
controller remains, evidence conflicts, or the attempt is interrupted,
stop and inspect. Never remove runtime files, reservations or worktrees
to bypass a refusal.

## Interrupted private preview placement

From the outer godvii STAR/WM terminal, use the original connector on workspace 2.

```sh
target/eve-preview --inspect-placement --main DP-4 --save-report
```

This reads the current inventory and process evidence. The optional
`--save-report` replaces only `~/.starflux-preview/inspection` (0600).
The worker can read that file without a screenshot. It contains fixed
classifications, counts, PID and timestamp. It excludes raw logs, environment
values, window titles and command lines. The placement field describes the
current frame. The guard identifies the check blocking receipt recovery.
A helper phase marks the last checkpoint reached, which may still be running.
SCREEN transport alone does not establish that the desktop opened.

Only if the report says `opt-in`, the owner can use
`target/eve-preview --recover-placement --main DP-4` to revalidate the pair,
companion build and live viewer and exclusively create the missing receipt.
Neither command starts a viewer, changes focus or launches the inner desktop.
A legacy marker without the original spawn identity cannot establish which
process was launched. Keep the reservation, session and worktrees intact.

## Release gate

The release gate follows STAR/FOLD: manifest/lock/tag consistency, formatting, strict Clippy across every target and feature (`dead_code` is the one allowed lint), tests of the shipping release profile with all features and without defaults, dependency advisories/licences/source checks, and a release build. Linux builds include the native C PTY handoff helper. Release overflow checks remain enabled.

## Behavior tests

The headless behavior gate uses private fake shells, tmux servers and an SSH daemon. It checks process persistence, multiple frontends, selection and split state, tab exit, sidebar overlays and terminal font commands. `scripts/test-cells.py` and its `--ssh` variant run the actual cells frontend in a private PTY without Kitty or display variables, covering keyboard/mouse routing, clipboard output, file delivery, resize, mixed presentations, refresh and reattachment. It opens no desktop windows and sends no prompts to live agents. `scripts/test-multiwindow.py --ssh --apps` additionally creates a disposable GTK app in a private virtual desktop, checking App Space availability, real frame streaming, input and retained workers over authenticated loopback SSH. Add `--video` to exercise an animated H.264 stream and record delivery rate. This separate acceptance test requires a usable graphics runtime. `scripts/test-agent-mux-adoption.py` additionally checks private agent-multiplexer handoff and rollback when the agent multiplexer is installed. Physical audio, file-manager dragging and sustained app streaming require separate acceptance checks; unit tests do not prove them.

Plugin popup acceptance uses `test-session-manager.py --plugin-popups-ui` in
graphical/cells modes locally and over SSH. `test-cells.py --plugin-popup` and its
SSH variant exercise the actual host executable. These run in private namespaces
and check raw input, resize, transient membership and owned process cleanup.
With a graphics runtime, additionally run
`python3 scripts/test-multiwindow.py --ssh --apps --video --audio --plugin-popup`
to check App Space keyboard capture/restoration and continued animated video and
PCM delivery while a popup is active. This separate check does not play audio
through physical speakers.

## Packaging and releases

The Nix package includes `starflux`, `starflux-terminal-client`, and `starflux-pty-proxy`, plus desktop metadata and the runtime environment. Its smoke check loads each installed executable without opening a window. CI runs the gate and Nix checks on Linux x86_64 and ARM64. Only the local architecture is verified by a workstation run.

Tagged releases (`v*`) run `.github/workflows/release.yml`. It reruns CI, then builds Linux AppImages for x86_64 and ARM64 in a frozen glibc 2.31 environment, an Arch package and an Apple Silicon presentation client, using the scripts in `scripts/dist`. The release is published with `docs/releases/VERSION.md` as its notes, so add that page and bump the version in `Cargo.toml`, `terminal-client/Cargo.toml`, `Cargo.lock`, `manifest.json` and `omarchy/Widget.qml` before tagging; `scripts/check-version.py` checks they agree. A local Nix binary is not a portable AppImage.

## Running a local build

`~/.local/bin/starflux` points to `scripts/run-local.sh` on the development workstation. Preserve this wrapper's runtime environment. Rebuild in release mode, run `scripts/prepare-runtime`, and verify `command -v starflux` and `starflux --version`. Running processes keep their loaded executable until refreshed; terminal backends remain persistent.

`scripts/check-release` builds into `target/release`, which is the executable `run-local.sh` launches. To try a candidate without replacing a running build, set `CARGO_TARGET_DIR` to another directory and point `STARFLUX_TEST_APP` at a launcher for it.

## Terminal parser benchmark

The vendored native parser retains OSC 8 destinations independently of labels.
`python3 scripts/bench-terminal-parser.py` compares plain and styled scrolling
output with the hash-verified original vt100 crate in a disposable offline build.
It requires the original crate download in Cargo's cache. This measures parser
throughput, not end-to-end rendering or SSH latency. Keep ordinary cells compact
and without reference-counted metadata; link retention and formatting tests run
in the release gate.

## Inline graphics and native sources

Inline graphics foundations have separate read-only acceptance executables:
`cargo build --release --locked --examples`, followed by
`python3 scripts/test-graphics-observer.py --owner-executable target/release/examples/graphics-owner-proof --decoder-executable target/release/examples/graphics-stream-proof --flow-control`
and the same command with `--ssh`. These use private PTYs, tmux and authenticated
loopback SSH, checking native decoded pixels, source query reply order,
asynchronous decoding, released reservations and observer flow control. They do
not attach to real panes, open a presenter or prove installed image rendering.
The canonical gate includes both commands. See `docs/development/inline-graphics.md` for
the unfinished production integration and rendering requirements.

The private native-source worker is checked with
`python3 scripts/test-source-broker.py --streams --executable target/release/examples/native-source-broker`
and the same command with `--ssh`. It requires Linux pidfds and private loopback
SSH support. It starts only disposable fake programs, checks retained PTYs and
images without views, source guards, large input, resize, launch receipts and
asynchronous termination, pushed frames, slow-view credits, row deltas and stale
view epochs, then cleans up its own worker. The canonical gate
includes both streamed checks. This helper does not switch the installed session backend.

Managed native-source acceptance additionally uses `test-source-broker.py
--service --streams --executable target/release/examples/native-source-broker
--worker-executable target/release/starflux` locally and with `--ssh`. This runs
the actual application worker/connector in private data/runtime namespaces and
checks durable discovery, concurrent pane intents, read-only uncertain-launch
recovery, runtime loss and loaded-owner upgrades. It does not enable the normal
workspace backend. See `docs/native-sources.md` for the integration boundary.

The staged native backend's two-frontend resume handoff is exercised with
`STARFLUX_TEST_APP=/absolute/path/to/private-launcher python3 scripts/test-session-manager.py --native-launch-race`.
Repeat with `--cells`, `--ssh`, and both together. The private Python helper
blocks one opener before native intent publication while the other view must
execute the exact saved resume vector once. Both views must retain ordinary
terminal input, then attach to the same resumed source. An older build without
the launch-authority fix must fail this regression. The launcher override is
test-only; it does not install a binary or change a normal workspace's backend.
These checks send input through private protocol pipes, never the desktop mouse
or keyboard. They use fake agents and do not establish real provider recovery.
