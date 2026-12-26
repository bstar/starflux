# Working on STAR/FLUX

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
