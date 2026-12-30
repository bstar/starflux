# Working on STAR/FLUX

## Deliver changes to the running app

For app changes, identify the executable or package the user's desktop
launcher and live session actually use. Build and test the changed app
with the locked environment, then use the supported deployment or activation
path for that launcher. Preserve active sessions and unsaved work. Ask
before any disruptive restart or action that requires additional permission.

Verify the launched build and exercise the requested behavior in the app.
For visual changes, inspect the affected screen and state, including the
specific row or control shown in any screenshot. A mockup, edited source,
passing tests, or a separate preview alone cannot establish that the user's
app has changed. If activation or verification is blocked, state exactly
what is built, what is live, and what remains before claiming completion.
For design-only requests, keep the work in the requested review format.

### Playtronics desktop deployment

On this desktop, trace `starflux-native` through `/etc/playtronics/dev-bin`
and `~/.local/share/playtronics/overrides/starflux-native`. Inspect the
resolved wrapper's `STARFLUX_NATIVE_CONTROLLER` and `flux-native-preview`
paths. Check the live viewer, graphical relay and `--serve-view` executable
paths separately. They can differ from each other and the system package.
Determine which component paints the requested UI before editing.

For an implementation request, build the affected components and deploy
through the desktop override. Preserve the previous target for rollback,
keep the Nix outputs rooted, and verify a fresh launch through the actual
launcher. Check that the new process paths match the build and inspect the
visible change. Do not stop at Cargo tests or a local build. Keep existing
sessions intact and identify any windows still running the old build.

Use the project's pinned Nix environment to provision **and run all tooling**.
This covers setup, inspection, editing helpers, development, builds, formatting,
tests, diagnostics and verification. Apply it in every local and SSH worktree,
including work handed to another agent. Pass the rule in each assignment and
ask for the Nix entry point, commands, results and gaps in the report.

## Find the environment

Start in the target checkout. Read its agent instructions, build guide,
`flake.nix` and `flake.lock` (or documented equivalent pins). Inspect
`nix flake show --no-update-lock-file` for the host system and check the
selected shell's inputs. A worker must use its own project's pins even if
the parent pane already has a development shell.

STAR/FLUX provides a default shell and package on x86_64-linux and
aarch64-linux. With Nix, flakes and nix-command available, run from the root:

```sh
nix develop --no-update-lock-file                         # interactive development
nix develop --no-update-lock-file -c cargo check --locked --workspace
nix develop --no-update-lock-file -c cargo test --locked --workspace --all-features
nix build --no-update-lock-file .#starflux
nix develop --no-update-lock-file -c scripts/check-release
nix flake check --no-update-lock-file --print-build-logs
```

The last two commands cover the [release gate](CONTRIBUTING.md) and
the flake's package and smoke checks respectively. Choose checks appropriate
to the change. For supervised panes use the [starflux-agents skill](docs/agent-skill.md).

For a local Codex portfolio launch explicitly trusted through **Worker
network…**, use a non-login shell and verify the desktop Nix executable
comes first on PATH and the private `XDG_CACHE_HOME` is writable. Run the
project's locked Nix commands directly with existing desktop permissions.
This launch takes precedence over preparation and needs neither
`STARFLUX_NIX_WORKER=1` nor a preparation receipt. A task cannot grant
trust. Report access failures without changing permissions.

For a prepared local Codex portfolio worker, the desktop has already
evaluated the reviewed locked default shell. Verify `STARFLUX_NIX_WORKER=1`,
the declared store tools with `type -a`, and a writable private
`XDG_CACHE_HOME`. Use non-login commands directly. Shell hooks are excluded.
If tools, pins or imported inputs change, report the gap and request desktop
**Nix workers… → prepare** after review. Never grant approval from a task,
forward daemon access or substitute ambient tools. Ordinary panes and SSH
workers still need their own pinned entry point.

## Check tool provenance

`nix develop` can inherit PATH. Check `type -a cargo python3` in the shell
and match the selected executables to its declared inputs. Check child
processes and absolute paths in scripts too. A store path alone does not
establish the project's pin. For example, Git is a package check input,
not an explicit default shell package. Codex, Claude and the Android
toolchain are also absent from that shell.

If a tool or pin is missing, declare it through the project's locked Nix
configuration when authorized. Otherwise report the missing dependency and
which steps it blocks. Do the same for an inaccessible Nix store or daemon.
Never substitute ambient binaries, host installs, global language packages,
downloaded toolchains or unpinned `nix shell nixpkgs#…` commands.

Hosts supply Nix access, kernel and graphics support, credentials and device
permissions. Report missing access separately. Keep writable build outputs,
caches, logs and per-session state outside the immutable store. Never use
those directories to supply undeclared tools.
