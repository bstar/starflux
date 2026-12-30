# Native STAR/FLUX viewer

The native Linux window displays the same workspace scene as graphical
STAR/FLUX. The production controller supplies the project tree, open and
closed folder marks, activity spinners, tabs, menus, footer and hit regions.
STAR/CORE draws the workspace. The native viewer renders changed terminal rows
with STAR/PORT's Ghostty snapshot painter and egui font atlas. The FLUX
broker still parses the original PTY stream and owns scrollback. The viewer
reconstructs each changed row in a one-row Ghostty grid from the broker's
text and style runs. STAR/PORT paints the glyphs and block cursor. The viewer
batches changed rows through egui-wgpu and reads back their pixels for FLUX
to composite with the workspace overlays. Each window has a private controller connection and
uses the existing terminal owners. There is no presentation PTY.

## Build and launch

Build the controller and viewer from the same checkout. For the Playtronics
override, `packaging/starport-viewer.nix` takes the STAR/PORT package set,
its `src/terminal/paint.rs`, the controller, the panel patch and the locked
Playtronics package set. The build uses the painter directly from STAR/PORT.
The Cargo build uses a snapshot in `src/production_paint/starport.rs`.
Keep that file identical when updating the shared painter. Set
`GHOSTTY_VT_LIB_DIR` from the pinned STAR/PORT shell before building with Cargo.

```sh
./scripts/prepare-runtime
./scripts/dev build --release --locked --bin starflux
./scripts/dev build --release --locked --manifest-path examples/native-projects/Cargo.toml --target-dir "$PWD/target/flux-preview"
./scripts/run-native-preview.sh
```

For a shortcut, link `scripts/run-native-preview.sh` to
`~/.local/bin/starflux-native`. In a local STAR/PORT terminal
on Wayland, the development launcher also opens the native window when you type
`starflux` without arguments and the viewer is built. Use `starflux --cells`
for the terminal interface. Other terminals and explicit arguments keep their
usual behavior.
Use `--session ID` and `--project ID` to choose a saved starting point. The
default follows the active project in the default session when available.
A running controller supplies the initial window dimensions. The initial
terminal grid uses STAR/PORT's 14 logical pixels and measures the selected
font's M width and row height at the display scale. The viewer reads the
STAR/PORT font preference at startup. `STAR_GRAPHICS_FONT` overrides it.
Set `STAR_GRAPHICS_FONT_DEBUG=1` to log the adapter and cell dimensions.
If the viewer cannot open a wgpu device it uses software rendering.
`STAR_GRAPHICS_RENDERER=cpu` selects CPU rendering for the workspace chrome.

For a STAR/WM panel, use `starflux-native --dock`. This sets the Wayland
app ID to `starwm.dock.starflux` so the compositor can place it on the first
configure. Ordinary launches remain independent windows. To register a
1344 px left panel with the local launcher, run

```sh
starwm msg dock starflux left --size 1344 --run "$HOME/.local/bin/starflux-native --dock"
```

Changing the saved command takes effect on the next launch. An existing
panel stays open until you close its view.

Click **Sessions** below the brand to switch sessions. Click a portfolio
folder to open or close it. Use the [workspace shortcuts](../../docs/keyboard.md)
and **Ctrl+Esc** to release terminal input. Typing in a terminal goes to its
actual process. Closing the viewer detaches its private frontend. The
workspace controller can start or resize terminals as in graphical FLUX.

In a local window, click a web link in Codex or a shell to open the desktop
browser through `xdg-open`. Drag to select text or right-click for
[copy and plugin options](../../docs/plugins.md). A peer controller cannot
request a browser launch.

The native window advertises terminal cells and graphical surfaces.
Embedded App Space, its audio transport and terminal image planes are
unavailable in this viewer. The controller hides controls that require those
capabilities. Font size adjustment is local to the window. The font family
picker has no alternate families yet.

## Verification

```sh
./scripts/dev build --release --locked --example native-source-broker
./scripts/dev test --release --locked --manifest-path examples/native-projects/Cargo.toml --target-dir "$PWD/target/flux-preview"
python3 examples/native-projects/workspace.py
python3 examples/native-projects/workspace.py --dock
(source target/run-env.sh && python3 examples/native-projects/wayland.py)
```

The production integration test starts a private headless Sway seat, two
sessions, and a disposable echo process. It verifies terminal input,
portfolio collapse and reopen, session switching in both directions, retained
output, resize and detach. Set `FLUX_PROOF_IMAGES` to an existing private
directory to retain screenshots. The Wayland tests use Sway, grim and wtype.

The earlier isolated layout experiment is accessible only with `--fixture`.
The second smoke test covers that fixture. The optional ignored
`observe_existing_workspace` test observes a real local source without
sending terminal input.
