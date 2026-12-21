# Native STAR/FLUX viewer

The native Linux window displays the same workspace scene as graphical
STAR/FLUX. The production controller supplies the project tree, open and
closed folder marks, activity spinners, tabs, menus, footer and hit regions.
STAR/CORE rasterizes the scene and the viewer composites terminal row updates
beneath its overlays. Each window has a private controller connection and
uses the existing terminal owners. There is no presentation PTY.

## Build and launch

Build the controller and viewer from the same checkout.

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
terminal grid uses the measured Playtronics 9 pt JetBrains Mono metrics.
The scene renderer prefers GPU acceleration and falls back to CPU.
Set `STAR_GRAPHICS_RENDERER=cpu` to test the software path.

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
