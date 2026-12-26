# STAR/FLUX documentation

Start with the [project README](../README.md) for installation and a quick start.

## User guide

The basics:

- [Using the workspace](workspace.md): projects, tabs, the sidebar, input, themes and windows
- [Cells and graphical presentations](cells.md): running in an ordinary terminal or in Kitty
- [Keyboard controls](keyboard.md): the Ctrl+B prefix, panel navigation and custom keymaps
- [Pane layouts](panes.md): splits, zoom, rearranging and closing panes
- [History search and copy mode](terminal-history.md): finding and copying old output
- [Small windows](compact.md): narrow and short layouts

Organizing work:

- [Portfolios](categories.md): grouping projects, progress summaries and portfolio agents
- [Portfolio planning](project-management.md) delegates work to project agents
- [Attention inbox and notifications](attention.md): everything waiting on you, in one place
- [Git worktrees](worktrees.md): creating, opening and removing worktrees
- [Saved machines](machines.md): SSH connection profiles

Agents and apps:

- [Agent instructions](../AGENTS.md) require pinned Nix tooling for every project handoff
- [starflux-agents](agent-skill.md) covers pane supervision and skill installation via `starflux agent skill`
- [Agent identity, health and recovery](agent-lifecycle.md): agent status, hooks and resuming conversations
- [App Shelf and App Space](app-shelf.md): graphical apps, audio, file delivery and multiple windows
- [Plugins](plugins.md): local and Git plugins, popups, link handlers and hooks
- [Omarchy bar widget](omarchy.md): running agents in the Omarchy bar

Keeping work safe:

- [Native terminals](native-sources.md): how terminals persist, limits, and migrating from tmux
- [Cold-start recovery](cold-start.md): saved previews and safe restarts

## Reference

- [Automation API](automation.md): JSON Lines control, waits, event streams and presentation commands
- [Release notes](releases/): one page per release, with downloads and upgrade notes
- [Local Kitty frontend](../terminal-client/README.md): the presentation-only client for another machine

## Development

- [Building and verification](../CONTRIBUTING.md): builds, the release gate and acceptance tests
- [Architecture and plan](development/plan.md): design, what is built and what is left
- [Tasks and acceptance criteria](../TASKS.md)
- [Development demo](development/demo.md), including the [GPU candidate](development/demo.md#gpu-candidate)
- [Development baseline](development/baseline.md)
- [Inline terminal graphics](development/inline-graphics.md)
- [Render performance](development/render-performance.md)
- [Visual treatments and theme gallery](../design/treatments.html)
- History: [implementation log](development/history/implementation-log.md), [native terminal development](development/history/native-terminals-development.md), [2026-11-14 handoff](development/history/handoff-2026-11-14.md)
