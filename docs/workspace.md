# Using the workspace

This guide covers the everyday basics: projects, terminals, input, themes and
windows. Each section links to a deeper guide where one exists.

## Folders and terminals

Start with [Open folder](categories.md). Use **+ Tab** for a shell at the
folder root, even if the current terminal has changed directories. The header shows Git status for the active repository.
Right-click a tab to rename or split it. **Refresh** reloads the interface while
keeping sessions running. See [pane layouts](panes.md).

## Sessions survive closing

Closing a window keeps its agents, shells and app workers running. STAR/FLUX owns
every terminal itself, so terminals keep running after STAR/FLUX closes.

```sh
starflux --workspace my-app          # reconnect
starflux --workspace my-app --stop   # end that project's processes
```

Saved layouts and safe restarts after a reboot are covered in
[cold-start recovery](cold-start.md). How terminals are owned and kept is covered
in [native terminals](native-sources.md).

## The sidebar

In the native window or the STAR/WM left panel, drag the sidebar’s right
edge when the horizontal resize cursor appears. This changes only the
sidebar width. New windows remember the last width you chose.
Narrow windows reserve 400 pixels for the workspace and switch to compact
mode below 600 pixels without overwriting your preference.

Click the split-panel icon at the top right of the sidebar to hide it.
Click the icon beside the project title to bring it back. In cells mode,
**☰** toggles the sidebar. You can also press **Ctrl+B**, then **e**, and
choose **Hide sidebar** or **Show sidebar**. The setting applies to this window.
The graphical sidebar slides in and out over 180 ms. Set
`STARFLUX_REDUCED_MOTION=1` for an instant toggle. Cells mode is always instant.

Each [folder](categories.md) shows only its named chats. Choose **+ New chat**
to name a task and start Codex, Claude or a terminal with the entire folder
in scope. **Ctrl+B**, then **r** names or renames the current terminal.
Use the folder’s **⋯** menu for **Other terminals** or **Browse projects**.
The project grid also opens with **Ctrl+B**, then **Shift+P**.

- An animated icon marks a working chat. The active chat has an accent bar.
- A pending question shows an amber **?**, and an approval request shows **!**.

Open [project folders](categories.md), and review everything that needs
you in the [attention inbox](attention.md).

## Input, selection and files

- Click a terminal to type. Returning to the STAR/FLUX window restores input to the
  selected agent or terminal pane, including splits. Open dialogs keep keyboard focus.
- **Ctrl+Esc** releases terminal input to the workspace controls. **F6** toggles focus.
- Drag with the left mouse button to select text in an agent or terminal. Releasing
  copies it to your local clipboard, including in remote sessions. Double-click selects a word, and a
  drag that follows extends the selection by whole words.
- Dragged files are copied to the destination host before a usable reference is
  pasted into the agent.
- Files work the same way when you paste them. Drop a file on the window, or copy it
  in Finder or a file manager and paste it, and STAR/FLUX sends the file itself to the
  workspace host and pastes its path there, so an agent can open it. This works from a
  Mac and through STAR/PORT, for any kind of file, up to 64 files or 1 GiB at a time.
- **Ctrl+V** with a screenshot or other picture on the clipboard pastes it into the
  agent. On a Mac, **Ctrl+V** also pastes a file copied in Finder.
- Text you paste is never changed, and a path that already exists on the workspace
  host is pasted as it is.

All shortcuts are listed in [keyboard controls](keyboard.md). To search old output,
see [history search and copy mode](terminal-history.md).

## Themes

The theme defaults to **System** and follows the desktop palette. It is one
application-wide setting, stored in `$XDG_CONFIG_HOME/starflux/config.json`
(normally `~/.config/starflux/config.json`):

```json
{"theme": "system"}
```

The theme button and `starflux --theme NAME` change this setting for every open
view. Renaming, opening or switching projects never changes the theme. Older
per-project theme fields are ignored and dropped the next time project metadata
is saved.

`starflux --themes` lists the palettes. **Playtronics** keeps a graphite
background and uses lavender, teal, apricot and sky blue for folders,
repeating in sidebar order. The workspace accent marks the selected chat.
Each working chat has its own spinner speed and starting angle. Its
spinner and name cycle through the folder colours together. Reduced motion
keeps both still. Amber marks requests and pink marks errors. These colours
also apply when **System** follows Playtronics.

Harbor and Linen put a dark terminal (navy and
warm charcoal) inside light chrome, so dark-themed agents stay
readable, and Dusk is a navy dark. Their files are in
`themes/`; a theme's `[flux]` table can give the terminal its own background,
text and sixteen colours.

Every palette is drawn soft: pill buttons and tabs, rounded selections and
sans-serif labels. A soft theme also keeps the header and toolbar on the window
colour, shows Git status as pills, puts each project's activity mark before its
name, and sets the terminal in a rounded card with open space around it. The
period palettes (NeXTSTEP, OS/2 Warp, Terminal and Winamp Classic) are soft
too and keep only their colours. A theme file can still choose square outlines
and the monospace face with `shape = "classic"` in its `[flux]` table.
Terminals keep their own font.

To override the theme's shape for every palette, run `starflux --shape soft`
or `starflux --shape classic`; `starflux --shape auto` goes back to each
theme's own. The choice is saved as `"shape"` beside `"theme"` in the same
settings file, and open views apply it straight away.

## Several windows on one workspace

The same named workspace can be open in several windows, locally or through STAR/PORT.
Each window has its own navigation, splits, menus and presentation, while terminal
processes and tabs are shared. Refresh UI affects only its own window. See
[multiple windows](app-shelf.md#multiple-windows-on-one-workspace).

## App Space

App Space runs graphical apps for a project on a persistent virtual desktop. It is
available in supported graphical sessions, including Kitty through STAR/PORT. Use
**App Space** in the terminal header or **Open App Space** in a project's
right-click menu. Cells mode and frontends without app-frame support hide these
controls, and opening terminals alone never starts an app desktop. See the
[App Shelf guide](app-shelf.md).

## How rendering works

Terminals send a PTY cell stream over local or STAR/PORT connections, and the presenting
terminal draws it directly. No virtual desktop, screenshots or video encoding is
involved. The graphical frontend uses Kitty on the presenting machine, including
remote clients; cells mode uses the parent terminal and its font. The virtual desktop
is used only by App Space.

`STAR_TERMINAL_RENDERER=kitty-pixels` selects the older screenshot-based terminal
path for diagnosis. `STAR_GRAPHICS_RENDERER=gpu` selects the optional GPU renderer.
When updating the native cell protocol, refresh both the host executable and the
local STAR/CORE frontend.
