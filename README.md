# S T A R / F L U X

[![CI](https://github.com/bstar/starflux/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/bstar/starflux/actions/workflows/ci.yml)
[![Release builds](https://github.com/bstar/starflux/actions/workflows/release.yml/badge.svg)](https://github.com/bstar/starflux/actions/workflows/release.yml)
[![Arch package](https://github.com/bstar/starflux/actions/workflows/arch.yml/badge.svg)](https://github.com/bstar/starflux/actions/workflows/arch.yml)

STAR/FLUX is a workspace for coding agents. It keeps each project's agents and
terminals together, locally or over SSH, and keeps them running when you close
the window. It has a graphical interface in Kitty and a full text interface for
any ordinary terminal. Both are built on STAR/CORE.

**[Read the documentation →](docs/README.md)**

## Highlights

- **Persistent terminals.** STAR/FLUX owns every terminal, so agents and shells
  keep running after you close the window. Reconnect from anywhere.
- **Local and SSH projects.** Projects can live on remote hosts. Dragged files are
  copied over, and selections copy to your local clipboard.
- **Agent awareness.** Running agents are tracked automatically. Questions and
  approval requests are flagged in the sidebar and collected in an inbox.
- **Two presentations.** Graphical mode runs in Kitty; cells mode runs in any
  terminal with the same features.
- **Splits, tabs, history search and a configurable keymap.**
- **Portfolios, Git worktrees, plugins, saved machines and an automation API.**
- **App Space** for running a project's graphical apps, with audio, in supported
  graphical sessions.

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
starflux --cells --workspace my-app --directory /path/to/project   # in any terminal
starflux --cells --ssh user@host --workspace my-app                # a project over SSH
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
reconnect, or add `--stop` to end that project's processes.

Next, read [Using the workspace](docs/workspace.md) and
[Keyboard controls](docs/keyboard.md).

## Documentation

- [User guide](docs/README.md#user-guide): workspace basics, panes, portfolios,
  the inbox, worktrees, agents, App Space, plugins and the Omarchy widget
- [Reference](docs/README.md#reference): the automation API and release notes
- [Development](docs/README.md#development): building, testing, architecture and history

### Playtronics

Select **System** to follow an active Omarchy Playtronics theme, or run
`starflux --theme playtronics` to pin it. Native and cells controllers share
the [Playtronics specification](https://github.com/bstar/starcore/blob/main/docs/playtronics/README.md).
Workspace accents affect focus and the cursor. Terminal ANSI roles and the
graphite background remain stable. Use `starflux --theme system` to resume
desktop theme detection.
