//! Dialogs over the workspace: Sessions, prompts and the Git view, each a
//! centred panel in a square accent frame with its title on the top edge.
use super::*;

/// A dialog's frame: `width` by `height` at most, centred, leaving the
/// screen edge visible around it.
pub(super) fn dialog_rect(v: Viewport, width: u16, height: u16) -> Rect {
    let width = width.min(v.columns.saturating_sub(4)).max(1);
    let height = height.min(v.rows.saturating_sub(2)).max(1);
    Rect {
        x: (v.columns - width) / 2,
        y: (v.rows - height) / 2,
        width,
        height,
    }
}
fn inner(r: Rect) -> Rect {
    Rect {
        x: r.x + 1,
        y: r.y + 1,
        width: r.width.saturating_sub(2),
        height: r.height.saturating_sub(2),
    }
}
fn prompt_title(kind: &Prompt) -> &'static str {
    match kind {
        Prompt::Preview => "eve-convex · godvii",
        Prompt::PluginLink => "Open link with plugin",
        Prompt::LinkPlugin(_) => "Link plugin / initially disabled",
        Prompt::InstallPlugin(_) => "Install plugin / initially disabled",
        Prompt::UpdatePlugin(_, _, _) => "Update plugin / review required",
        Prompt::UninstallPlugin(_, _) => "Uninstall managed plugin",
        Prompt::AttentionSearch => "Search attention inbox",
        Prompt::NotificationRetention(_) => "Notification retention",
        Prompt::CreateWorktree(_) => "Create & open Git worktree",
        Prompt::RemoveWorktree(_, _) => "Remove Git worktree / retain branch",
        Prompt::Sessions(_) => "Sessions",
        Prompt::Projects(_) => "Projects",
        Prompt::Plan(board) => board.mode.title(),
        Prompt::NewChat { .. } => "New chat",
        Prompt::NewSession => "Create session",
        Prompt::RenameSession(_, _) => "Rename session",
        Prompt::DeleteSession(_) => {
            "Delete session (external tmux/agent-multiplexer sessions are preserved)"
        }
        Prompt::Deliver => "Deliver a file (path on workspace host)",
        Prompt::Project => "Open project folder",
        Prompt::ProjectLocation(_) => "Edit project location",
        Prompt::RenameProject(_) => "Rename project",
        Prompt::RenameTab(tab) => tab.title(),
        Prompt::RecoverTerminal(_, _, _) => "Recover terminal to a shell",
        Prompt::TerminateTerminal(_, _, _, _) => "End terminal?",
        Prompt::RenameAgent(_) => "Rename agent",
        Prompt::Launch | Prompt::RunCommand => "App view unavailable",
    }
}
impl Workspace {
    /// The Sessions dialog's frame.
    fn cell_sessions_rect(&self) -> Rect {
        dialog_rect(self.viewport, 100, 30)
    }
    /// The rows and columns inside the Sessions dialog, which size its list.
    pub(in crate::ui) fn cell_session_area(&self) -> (u16, u16) {
        let r = inner(self.cell_sessions_rect());
        (r.width, r.height)
    }
    /// The rows inside the Git dialog, which size its scrolling.
    pub(in crate::ui) fn cell_git_area(&self) -> (u16, u16) {
        let r = inner(dialog_rect(self.viewport, 100, 40));
        (r.width, r.height)
    }
    /// The furthest the Git dialog scrolls. A short dialog scrolls its
    /// wrapped summary and file lines; a full one scrolls only the files.
    pub(in crate::ui) fn cell_git_max_scroll(&self) -> usize {
        let (columns, rows) = self.cell_git_area();
        if rows < 16 {
            let lines = crate::responsive::git_lines(
                self.git_status(),
                usize::from(columns.saturating_sub(2)),
            );
            lines
                .len()
                .saturating_sub(usize::from(rows.saturating_sub(4)).max(1))
        } else {
            self.git_status()
                .map_or(0, |g| g.files.len().saturating_sub(1))
        }
    }
    pub(super) fn draw_cell_overlay(&mut self, b: &mut Buffer, base: Style) {
        self.cell_ui.controls.clear();
        let sessions = self.session_model();
        let projects = self.project_grid();
        let plan = self.plan_view();
        if sessions.is_none() && self.modal.is_none() && self.context_menu.is_some() {
            self.draw_menu(b);
            return;
        }
        let (rect, title) = if let Some(v) = &plan {
            (
                dialog_rect(self.viewport, v.layout.width + 2, v.layout.height + 2),
                v.title,
            )
        } else if let Some(grid) = &projects {
            (
                dialog_rect(self.viewport, grid.width, grid.height),
                "Projects",
            )
        } else if let Some(model) = &sessions {
            (
                self.cell_sessions_rect(),
                if model.external {
                    "Import a session"
                } else {
                    "Sessions"
                },
            )
        } else if let Some(modal) = &self.modal {
            (
                dialog_rect(
                    self.viewport,
                    80,
                    (modal.fields.len() as u16).saturating_mul(3) + 9,
                ),
                prompt_title(&modal.kind),
            )
        } else if self.git_open {
            (dialog_rect(self.viewport, 100, 40), "Working tree")
        } else {
            return;
        };
        // Dim what is behind the dialog.
        let muted = color(&self.appearance.muted);
        for cell in &mut b.content {
            cell.set_fg(muted);
        }
        let area = inner(rect);
        let panel = base.bg(color(&self.appearance.panel));
        let mut sub = Buffer::empty(CellRect::new(0, 0, area.width, area.height));
        sub.set_style(sub.area, panel);
        let hover = self.cell_ui.hover;
        self.cell_ui.hover = hover
            .filter(|[x, y]| contains(area, *x, *y))
            .map(|[x, y]| [x - area.x, y - area.y]);
        let accent = panel
            .fg(color(&self.appearance.accent))
            .add_modifier(Modifier::BOLD);
        if let Some(v) = &plan {
            self.draw_cell_plan(&mut sub, panel, accent, v);
        } else if let Some(grid) = &projects {
            self.draw_cell_projects(&mut sub, panel, accent, grid);
        } else if let Some(model) = &sessions {
            if area.width < 60 || area.height < 16 {
                self.draw_compact_cell_sessions(&mut sub, panel, accent, model);
            } else {
                self.draw_cell_sessions(&mut sub, panel, accent, model);
            }
        } else if self.modal.is_some() {
            self.draw_cell_modal(&mut sub, panel, accent);
        } else {
            self.draw_cell_git(&mut sub, panel, accent);
        }
        self.cell_ui.hover = hover;
        for control in &mut self.cell_ui.controls {
            control.rect.x += area.x;
            control.rect.y += area.y;
        }
        for y in 0..area.height {
            for x in 0..area.width {
                if let (Some(to), Some(from)) =
                    (b.cell_mut((area.x + x, area.y + y)), sub.cell((x, y)))
                {
                    *to = from.clone();
                }
            }
        }
        menu::frame(b, rect, panel.fg(color(&self.appearance.accent)), title);
        self.cell_ui.dialog = Some(rect);
        // A menu opened from a dialog sits over it.
        if self.context_menu.is_some() {
            self.draw_menu(b);
        }
    }
    fn draw_cell_projects(
        &mut self,
        b: &mut Buffer,
        base: Style,
        accent: Style,
        grid: &crate::categories::ProjectGrid,
    ) {
        let w = b.area.width;
        let h = b.area.height;
        put(b, 1, 0, w.saturating_sub(10), &grid.folder, accent);
        self.chip(b, w.saturating_sub(8), 0, "Close", "modal:cancel", false);
        let query = crate::responsive::edit_window(
            &grid.query,
            grid.cursor,
            usize::from(w.saturating_sub(10)),
        );
        put(
            b,
            1,
            1,
            w.saturating_sub(2),
            &format!("Filter  {query}"),
            base,
        );
        let col = w.saturating_sub(2) / grid.columns as u16;
        for (index, name) in grid.items.iter().enumerate() {
            let x = 1 + (index % grid.columns) as u16 * col;
            let y = grid.top + (index / grid.columns) as u16 * grid.step;
            let selected = grid.start + index == grid.selected;
            let text = format!("{} {name}", if selected { "▸" } else { " " });
            self.cell_button(
                b,
                Rect {
                    x,
                    y,
                    width: col,
                    height: 1,
                },
                &text,
                format!("modal:project:item:{}", grid.start + index),
                selected,
            );
        }
        if grid.items.is_empty() {
            put(b, 1, grid.top, w.saturating_sub(2), &grid.range(), base);
        }
        let y = h.saturating_sub(1);
        put(
            b,
            1,
            y.saturating_sub(1),
            w.saturating_sub(2),
            &grid.path_hint(usize::from(w.saturating_sub(2))),
            base,
        );
        if !grid.items.is_empty() {
            put(b, 1, y, w.saturating_sub(10), &grid.range(), accent);
        }
        if w >= 66 {
            put(
                b,
                22,
                y,
                w.saturating_sub(32),
                "Arrows to browse  ·  Esc to close",
                base,
            );
        }
        if grid.start > 0 {
            self.chip(
                b,
                w.saturating_sub(8),
                y,
                "‹",
                "modal:project:pageup",
                false,
            );
        }
        if grid.start + grid.items.len() < grid.matches {
            self.chip(
                b,
                w.saturating_sub(4),
                y,
                "›",
                "modal:project:pagedown",
                false,
            );
        }
    }

    fn draw_cell_sessions(
        &mut self,
        b: &mut Buffer,
        base: Style,
        accent: Style,
        model: &crate::shelf::SessionPicker,
    ) {
        let area = b.area;
        let mut right = area.width.saturating_sub(1);
        right -= width("Close") + 2;
        self.chip(b, right, 0, "Close", "modal:cancel", false);
        if !model.external {
            let label = if model.selected_default {
                "Clear default"
            } else {
                "Make default"
            };
            right -= width(label) + 3;
            self.chip(b, right, 0, label, "sessions:default", false);
        }
        put(
            b,
            1,
            2,
            area.width.saturating_sub(2),
            &format!(
                "Search: {}",
                crate::responsive::edit_window(
                    &model.query,
                    model.cursor,
                    usize::from(area.width.saturating_sub(12))
                )
            ),
            accent,
        );
        let rows = usize::from(area.height.saturating_sub(9) / 2);
        for (position, (index, name, detail)) in
            model.rows.iter().enumerate().skip(model.offset).take(rows)
        {
            let y = 4 + (position - model.offset) as u16 * 2;
            self.cell_button(
                b,
                Rect {
                    x: 1,
                    y,
                    width: area.width.saturating_sub(2),
                    height: 1,
                },
                name,
                format!("sessions:row:{index}"),
                position == model.selected,
            );
            put(
                b,
                3,
                y + 1,
                area.width.saturating_sub(4),
                detail,
                base.fg(color(&self.appearance.muted)),
            );
        }
        let y = area.height.saturating_sub(4);
        let mut x = 1;
        let mut buttons = vec![(
            if model.external { "Saved" } else { "Import…" },
            if model.external {
                "sessions:open"
            } else {
                "sessions:import"
            },
        )];
        buttons.insert(0, ("New session", "sessions:new"));
        if !model.external {
            buttons.push(("Delete…", "sessions:delete"));
            buttons.push(("Rename…", "sessions:rename"));
        }
        let open = if model.external { "Import" } else { "Open" };
        let open_x = area.width.saturating_sub(width(open) + 3);
        for (label, action) in buttons {
            if x + width(label) + 2 >= open_x {
                break;
            }
            x += self.chip(b, x, y, label, action, false) + 1;
        }
        self.chip(b, open_x, y, open, "sessions:choose", true);
        put(
            b,
            1,
            area.height.saturating_sub(2),
            area.width.saturating_sub(2),
            &model.status,
            accent,
        );
        put(
            b,
            1,
            area.height.saturating_sub(1),
            area.width.saturating_sub(2),
            "↑/↓ select · Enter open · F2 rename · Del delete · Esc close",
            base.fg(color(&self.appearance.muted)),
        );
    }
    fn draw_cell_modal(&mut self, b: &mut Buffer, base: Style, accent: Style) {
        let Some(modal) = &self.modal else {
            return;
        };
        let area = b.area;
        let hint = modal.kind.preview_hint();
        let preview = hint.is_some();
        let chat_provider = modal.kind.chat_provider();
        // At 32×10 the framed dialog has just six interior lines.
        let compact_chat = chat_provider.is_some() && area.height < 9;
        if matches!(modal.kind, Prompt::TerminateTerminal(..)) {
            let w = area.width.saturating_sub(2);
            for (row, text) in [
                modal.fields[0].0.as_str(),
                "Stops programs in all windows.",
                "Unsaved work may be lost.",
                "Releases Codex locks.",
                "Ctrl+Enter ends · Esc cancels",
                &modal.error,
            ]
            .into_iter()
            .enumerate()
            {
                put(b, 1, 2 + row as u16, w, text, base);
            }
            let y = area.height.saturating_sub(2);
            self.chip(b, 1, y, "Cancel", "modal:cancel", true);
            self.chip(
                b,
                area.width.saturating_sub(16),
                y,
                "End terminal",
                "modal:end-terminal",
                false,
            );
            return;
        }
        let capacity = usize::from(area.height.saturating_sub(7) / 3).max(1);
        let range = crate::responsive::field_range(modal.fields.len(), modal.selected, capacity);
        let fields = modal
            .fields
            .iter()
            .enumerate()
            .skip(range.start)
            .take(range.len())
            .map(|(i, (label, field))| (i, label.clone(), field.text().to_owned(), field.cursor()))
            .collect::<Vec<_>>();
        let selected = modal.selected;
        let error = modal.error.clone();
        if range.len() < modal.fields.len() {
            put(
                b,
                1,
                1,
                area.width.saturating_sub(2),
                &format!("Field {} / {} · Tab next", selected + 1, modal.fields.len()),
                accent,
            );
        }
        let field_style = base.bg(color(&self.appearance.bg));
        for (row, (i, label, text, cursor)) in fields.into_iter().enumerate() {
            let y = if compact_chat { 1 } else { 3 + row as u16 * 3 };
            put(b, 1, y - 1, area.width.saturating_sub(2), &label, base);
            let value = if i == selected {
                crate::responsive::edit_window(
                    &text,
                    cursor,
                    usize::from(area.width.saturating_sub(4)),
                )
            } else {
                text
            };
            let r = Rect {
                x: 1,
                y,
                width: area.width.saturating_sub(2),
                height: 1,
            };
            let hot = self.control(r, format!("modal:field:{i}"));
            let style = if i == selected {
                field_style.fg(color(&self.appearance.fg))
            } else if hot {
                field_style.bg(color(&self.appearance.selection))
            } else {
                field_style.fg(color(&self.appearance.muted))
            };
            fill(b, r, style);
            put(b, 2, y, r.width.saturating_sub(2), &value, style);
            if i == selected {
                put(b, 0, y, 1, "▌", base.fg(color(&self.appearance.accent)));
            }
        }
        if let Some(selected) = chat_provider {
            let mut x = 1;
            let gap = u16::from(area.width >= 29);
            for provider in crate::categories::ChatKind::ALL {
                x += self.chip(
                    b,
                    x,
                    if compact_chat { 2 } else { 4 },
                    provider.label(),
                    format!("modal:provider:{}", provider.id()),
                    selected == provider,
                ) + gap;
            }
        }
        put(
            b,
            1,
            if compact_chat {
                3
            } else if preview && area.height < 8 {
                0
            } else {
                area.height.saturating_sub(4)
            },
            area.width.saturating_sub(2),
            if error.is_empty() {
                hint.unwrap_or_default()
            } else {
                &error
            },
            base.fg(color(if error.is_empty() {
                &self.appearance.muted
            } else {
                &self.appearance.error
            })),
        );
        let y = area.height.saturating_sub(2);
        let mut x = area.width.saturating_sub(1);
        let accept = if preview {
            "Launch preview"
        } else if chat_provider.is_some() {
            "Start chat"
        } else {
            "Accept"
        };
        x = x.saturating_sub(width(accept) + 2);
        self.chip(
            b,
            x,
            y,
            accept,
            if preview {
                "preview:launch"
            } else {
                "modal:accept"
            },
            true,
        );
        x = x.saturating_sub(width("Cancel") + 3);
        self.chip(b, x, y, "Cancel", "modal:cancel", false);
        put(
            b,
            1,
            y,
            x.saturating_sub(2),
            if preview {
                "Tab next · Esc cancels"
            } else if chat_provider.is_some() {
                if x >= 32 {
                    "Tab to switch · Enter to start"
                } else if x >= 12 {
                    "Tab cycles"
                } else {
                    ""
                }
            } else {
                "Tab next · Ctrl+Enter accept · Esc"
            },
            base.fg(color(&self.appearance.muted)),
        );
    }
    fn draw_cell_git(&mut self, b: &mut Buffer, base: Style, accent: Style) {
        let area = b.area;
        let muted = base.fg(color(&self.appearance.muted));
        let y = area.height.saturating_sub(2);
        let mut x = area.width.saturating_sub(1);
        x -= width("Close") + 2;
        self.chip(b, x, y, "Close", "git:close", false);
        x -= width("Refresh") + 3;
        self.chip(b, x, y, "Refresh", "git:refresh", false);
        put(
            b,
            1,
            y,
            x.saturating_sub(2),
            "↑↓ PgUp PgDn scroll · r refresh · Esc",
            muted,
        );
        if area.height < 16 {
            let lines = crate::responsive::git_lines(
                self.git_status(),
                usize::from(area.width.saturating_sub(2)),
            );
            let rows = usize::from(area.height.saturating_sub(4)).max(1);
            for (i, line) in lines
                .iter()
                .skip(self.git_scroll.min(lines.len().saturating_sub(rows)))
                .take(rows)
                .enumerate()
            {
                put(b, 1, 1 + i as u16, area.width.saturating_sub(2), line, base);
            }
            return;
        }
        if let Some(git) = self.git_status() {
            let tone = match crate::shelf::git_tone(Some(git)) {
                crate::shelf::Tone::Warning => &self.appearance.warning,
                crate::shelf::Tone::Accent => &self.appearance.accent,
                crate::shelf::Tone::Muted => &self.appearance.muted,
            };
            put(
                b,
                1,
                1,
                area.width.saturating_sub(2),
                &git.summary(),
                accent.fg(color(tone)),
            );
            let lines = [
                format!("Root      {}", git.root),
                format!("Upstream  {}   Stashes {}", git.upstream, git.stash),
                format!("Last      {}", git.last_commit),
            ];
            for (i, line) in lines.iter().enumerate() {
                put(
                    b,
                    1,
                    2 + i as u16,
                    area.width.saturating_sub(2),
                    line,
                    muted,
                );
            }
            put(
                b,
                1,
                5,
                area.width.saturating_sub(2),
                &git.error,
                base.fg(color(&self.appearance.error)),
            );
            put(
                b,
                1,
                6,
                area.width.saturating_sub(2),
                &"─".repeat(usize::from(area.width.saturating_sub(2))),
                base.fg(color(&self.appearance.border)),
            );
            for (i, file) in git
                .files
                .iter()
                .skip(self.git_scroll)
                .take(usize::from(area.height.saturating_sub(10)))
                .enumerate()
            {
                let tone = if file.conflict {
                    &self.appearance.error
                } else if !matches!(file.index.as_str(), " " | "?" | "." | "") {
                    &self.appearance.success
                } else {
                    &self.appearance.warning
                };
                put(
                    b,
                    1,
                    7 + i as u16,
                    2,
                    &format!("{}{}", file.index, file.worktree),
                    base.fg(color(tone)),
                );
                put(
                    b,
                    4,
                    7 + i as u16,
                    area.width.saturating_sub(5),
                    &format!(
                        "{}{}",
                        if file.conflict { "CONFLICT " } else { "" },
                        file.path
                    ),
                    base,
                );
            }
        }
    }
    fn draw_compact_cell_sessions(
        &mut self,
        b: &mut Buffer,
        base: Style,
        accent: Style,
        m: &crate::shelf::SessionPicker,
    ) {
        let a = b.area;
        self.chip(
            b,
            a.width.saturating_sub(8),
            0,
            "Close",
            "modal:cancel",
            false,
        );
        put(
            b,
            1,
            1,
            a.width.saturating_sub(2),
            &format!(
                "Search: {}",
                crate::responsive::edit_window(
                    &m.query,
                    m.cursor,
                    usize::from(a.width.saturating_sub(10))
                )
            ),
            accent,
        );
        for (position, (index, name, _)) in m
            .rows
            .iter()
            .enumerate()
            .skip(m.offset)
            .take(crate::responsive::session_rows(a.width, a.height, true))
        {
            self.cell_button(
                b,
                Rect {
                    x: 1,
                    y: 3 + (position - m.offset) as u16,
                    width: a.width.saturating_sub(2),
                    height: 1,
                },
                name,
                format!("sessions:row:{index}"),
                position == m.selected,
            );
        }
        let actions = [
            ("+", "sessions:new"),
            (
                if m.external { "Sav" } else { "Imp" },
                if m.external {
                    "sessions:open"
                } else {
                    "sessions:import"
                },
            ),
            ("Del", "sessions:delete"),
            ("Def", "sessions:default"),
            ("Ren", "sessions:rename"),
        ];
        let open = if m.external { "Imp" } else { "Open" };
        let open_x = a.width.saturating_sub(width(open) + 3);
        let y = a.height.saturating_sub(3);
        let mut x = 1;
        for (label, action) in actions {
            if m.external
                && matches!(
                    action,
                    "sessions:delete" | "sessions:default" | "sessions:rename"
                )
            {
                continue;
            }
            if x + width(label) + 2 >= open_x {
                break;
            }
            x += self.chip(
                b,
                x,
                y,
                label,
                action,
                action == "sessions:default" && m.selected_default,
            ) + 1;
        }
        self.chip(b, open_x, y, open, "sessions:choose", true);
        put(
            b,
            1,
            a.height.saturating_sub(2),
            a.width.saturating_sub(2),
            &m.status,
            base,
        );
        put(
            b,
            1,
            a.height.saturating_sub(1),
            a.width.saturating_sub(2),
            "↑↓ Enter · Ctrl+N/I/D · Del · Esc",
            base.fg(color(&self.appearance.muted)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dialogs_are_centred_with_the_edge_showing() {
        let v = Viewport {
            columns: 120,
            rows: 40,
            ..Viewport::default()
        };
        let r = dialog_rect(v, 100, 30);
        assert_eq!((r.x, r.y, r.width, r.height), (10, 5, 100, 30));
        let small = dialog_rect(
            Viewport {
                columns: 50,
                rows: 20,
                ..Viewport::default()
            },
            100,
            30,
        );
        assert_eq!(
            (small.x, small.y, small.width, small.height),
            (2, 1, 46, 18)
        );
    }
}
