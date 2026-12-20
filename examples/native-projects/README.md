# Native STAR/FLUX viewer

Open a second view of your saved STAR/FLUX workspace on Linux. It reads the
local session catalog, project order, portfolio membership and managed teams.
The session selector replaces Inbox. The viewer starts in the default session
and follows the last active project at launch when its controller is running.
Use `--session ID` and `--project ID` to select another starting point.

## Build and launch

From the repository root, run the following commands.

```sh
./scripts/prepare-runtime
./scripts/dev build --release --locked --manifest-path examples/native-projects/Cargo.toml --target-dir "$PWD/target/flux-preview"
./scripts/run-native-preview.sh
```

For a local shortcut, link `scripts/run-native-preview.sh` to
`~/.local/bin/starflux-native`. The regular `starflux` command remains available.

## Navigation

- Click the session name or press Ctrl+Shift+S to change sessions.
- Click a portfolio heading to expand or collapse it. Scroll the sidebar or
  press Ctrl+Shift+P to find a project. Arrow keys, Page Up, Page Down, Home,
  End and Enter work in the picker.
- Use Ctrl+Shift+L to alternate between the project and compact layouts.
- Press Ctrl+B, release, then press s for sessions, t for terminals, n or p to
  cycle tabs, v for a split using an existing tab, or m to change layout.
- F5 reloads saved metadata and reattaches the selected terminal. F6 toggles
  input capture. Ctrl+Esc releases it. Ctrl+Shift+Q closes this viewer.

The terminal shows live local PTY output, including the application's own
prompt, transcript and ANSI styling. **Typing while captured goes to that
running process.** Closing the viewer detaches its watches. It never creates
a replacement shell for a missing terminal or resizes another view's PTY.
A small window displays a portion of the retained grid around its cursor.
The viewer does not start offline projects, connect to SSH hosts, edit saved
portfolios or implement App Space. Use the full workspace for those actions.

## Verification

The sample workspace requires `--fixture`. Its Python PTYs run under an
isolated broker and never access your saved projects. Build that broker
before running the fixture tests.

```sh
./scripts/dev build --release --locked --example native-source-broker
./scripts/dev test --locked --manifest-path examples/native-projects/Cargo.toml --target-dir "$PWD/target/flux-preview"
(source target/run-env.sh && python3 examples/native-projects/wayland.py)
```

The optional `observe_existing_workspace` test requires a live local terminal
in the default session. It checks project and session round trips, both
layouts, and the source identity without sending terminal input.

```sh
./scripts/dev test --locked --manifest-path examples/native-projects/Cargo.toml --target-dir "$PWD/target/flux-preview" observe_existing_workspace -- --ignored
```
