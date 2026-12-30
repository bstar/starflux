# S T A R / F L U X

[![CI](https://github.com/bstar/starflux/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/bstar/starflux/actions/workflows/ci.yml)
[![Release builds](https://github.com/bstar/starflux/actions/workflows/release.yml/badge.svg)](https://github.com/bstar/starflux/actions/workflows/release.yml)
[![Arch package](https://github.com/bstar/starflux/actions/workflows/arch.yml/badge.svg)](https://github.com/bstar/starflux/actions/workflows/arch.yml)

STAR/FLUX keeps coding sessions alive across windows. Open a directory of
related projects, start a conversation at the root, and work across repositories.
Return to the same terminal or open another session for independent work.

## Highlights

- **[Project folders](docs/categories.md)** discover Git repositories, worktrees
  and source projects. Choose **+ New chat**, name the task and pick Codex,
  Claude or a terminal. The sidebar lists named chats under each folder.
  Chats share the folder map and keep separate histories. Browse repositories
  from the folder’s **⋯** menu.
- **[Plans](docs/project-plan.md)** let you create a plan with Codex or Claude,
  browse or import Markdown and text, and review proposed revisions by section.
  The [dashboard](docs/project-plan.md#analyze-a-plan) links milestones,
  dependencies, gaps and agent reports to the plan. Approve the breakdown
  and choose which tasks to create before starting work.
  **Open in browser** (W) serves the [Plans workspace](docs/plans-browser.md) locally.
  Review work, follow active chats and send prompts while the desktop is closed.
- **[Tasks](docs/project-plan.md#from-a-goal-to-a-handoff)** group work by goal,
  surface blockers and suggest independent work for named agent chats.
- **Persistent terminals** keep shells, tabs, splits and history together.
  Resume registered conversations after a reboot.
- **[STAR/PORT](docs/machines.md)** connects to a host-owned workspace through
  an explicit, one-use grant. Direct connections are in owner testing.
- **Agent attention** highlights questions, approval requests and failures.
- **Local development tools** include Git, worktrees, plugins, App Space,
  keyboard controls and a versioned automation API.

[Read the documentation](docs/README.md)

## Install

Download a packaged build from [GitHub Releases](https://github.com/bstar/starflux/releases):

- **Linux x86_64 / ARM64:** an AppImage. Make it executable and run it.
- **Arch Linux:** a `.pkg.tar.zst` for `sudo pacman -U`.
- **Apple Silicon:** a presentation-only client for a Linux workspace host.

Each release's notes in [docs/releases](docs/releases/) list its platform
requirements and upgrade notes. To build from source, see
[CONTRIBUTING.md](CONTRIBUTING.md).

## Quick start

```sh
starflux --cells --workspace my-app --directory /path/to/folder    # in any terminal
starflux --folder ~/projects/playtronics                         # a folder of projects
starflux --graphical --workspace my-app                            # graphical, in Kitty
```

Without `--cells` or `--graphical`, STAR/FLUX uses graphical mode where it can and
falls back to cells.

Once it's open:

| Key | Action |
| --- | --- |
| **F1** | Show every command |
| **Ctrl+B**, then a key | Project, session, tab, pane and history commands |
| **Ctrl+Esc** | Release terminal input to the workspace controls |
| **F6** | Toggle focus between terminal and controls |

Closing the window leaves everything running. Run the same command again to
reconnect. Use `--workspace NAME --stop` only to end that workspace’s processes.

Next, read [Using the workspace](docs/workspace.md) and
[Keyboard controls](docs/keyboard.md).

## Documentation

- [User guide](docs/README.md#user-guide): workspace basics, panes, folders,
  the inbox, worktrees, agents, App Space, plugins and the plan dashboard
- [Reference](docs/README.md#reference): the automation API and release notes
- [Development](docs/README.md#development): building, testing, architecture and history

### STAR/PORT preferences

New graphical clients read the font family from `$XDG_CONFIG_HOME/starport/font`
(default `~/.config/starport/font`). An explicit `STAR_GRAPHICS_FONT` takes
priority. Playtronics registers the STAR/PORT font collection with Fontconfig.
Cells mode uses the enclosing terminal's font.

With the Starport package override in `packaging/starport.nix`, new local Bash
panes read the layout and color from the adjacent
`theme` file. They use STAR/PORT's interactive Bash startup, including
`~/.bashrc`, ble.sh and fzf. Choose **Standard shell** in STAR/PORT to restore
login shell startup. Existing sessions, remote shells and explicit commands
keep their original startup behavior.

### Kaleidoscope

Select **System** to follow the STAR/FLEET desktop theme on Playtronics, or run
`starflux --theme kaleidoscope` to pin it. The previous `playtronics` identifier
still works in settings and scripts. Native and cells controllers share
the [Playtronics specification](https://github.com/bstar/starcore/blob/main/docs/playtronics/README.md).
Workspace accents affect focus and the cursor. Terminal ANSI roles and the
graphite background remain stable. Use `starflux --theme system` to resume
desktop theme detection.
