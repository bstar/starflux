//! The body around the panes: project header, frame title, tabs, the
//! box-drawn pane frames and the footer.
use super::*;

/// Edges meeting in a frame cell.
const UP: u8 = 1;
const DOWN: u8 = 2;
const LEFT: u8 = 4;
const RIGHT: u8 = 8;
/// The box-drawing character joining the given edges.
pub(super) fn junction(edges: u8) -> &'static str {
    match edges {
        e if e == LEFT | RIGHT || e == LEFT || e == RIGHT => "─",
        e if e == UP | DOWN || e == UP || e == DOWN => "│",
        e if e == DOWN | RIGHT => "┌",
        e if e == DOWN | LEFT => "┐",
        e if e == UP | RIGHT => "└",
        e if e == UP | LEFT => "┘",
        e if e == UP | DOWN | RIGHT => "├",
        e if e == UP | DOWN | LEFT => "┤",
        e if e == DOWN | LEFT | RIGHT => "┬",
        e if e == UP | LEFT | RIGHT => "┴",
        e if e == UP | DOWN | LEFT | RIGHT => "┼",
        _ => " ",
    }
}
/// Every frame cell's edges for panes that sit one cell apart, so shared
/// borders join into tees and crosses.
pub(super) fn frame_edges(panes: &[Rect]) -> BTreeMap<(u16, u16), u8> {
    let mut edges = BTreeMap::new();
    for r in panes {
        let (x0, y0) = (r.x.saturating_sub(1), r.y.saturating_sub(1));
        let (x1, y1) = (r.x + r.width, r.y + r.height);
        for x in x0..=x1 {
            for y in [y0, y1] {
                let e = edges.entry((x, y)).or_insert(0);
                if x > x0 {
                    *e |= LEFT;
                }
                if x < x1 {
                    *e |= RIGHT;
                }
            }
        }
        for y in y0..=y1 {
            for x in [x0, x1] {
                let e = edges.entry((x, y)).or_insert(0);
                if y > y0 {
                    *e |= UP;
                }
                if y < y1 {
                    *e |= DOWN;
                }
            }
        }
    }
    edges
}
fn on_border(r: Rect, x: u16, y: u16) -> bool {
    let (x0, y0) = (r.x.saturating_sub(1), r.y.saturating_sub(1));
    let (x1, y1) = (r.x + r.width, r.y + r.height);
    (x0..=x1).contains(&x) && (y0..=y1).contains(&y) && (x == x0 || x == x1 || y == y0 || y == y1)
}
impl Workspace {
    pub(super) fn draw_header(&mut self, b: &mut Buffer, l: Layout) {
        let t = self.appearance.clone();
        let panel = Style::default().fg(color(&t.fg)).bg(color(&t.panel));
        let muted = panel.fg(color(&t.muted));
        let body = l.body;
        // Header and frame bar share graphical's panel band.
        fill(b, Rect { height: 3, ..body }, panel);
        let mut x = body.x + 1;
        x += if self.viewport.columns < 60 {
            self.chip(b, x, 0, "☰ Menu", "workspace:menu", false)
        } else {
            self.chip(b, x, 0, "☰", "cells:sidebar", false)
        } + 1;
        // Right-hand buttons first, so the label takes what is left.
        let mut right = body.x + body.width - 1;
        let theme = self.appearance.name.clone();
        let mut buttons = vec![("⋯", "workspace:menu"), ("Refresh", "ui:refresh")];
        if body.width >= 70 {
            buttons.push((theme.as_str(), "theme:next"));
        }
        for (label, action) in buttons {
            let w = width(label) + 2;
            if right < x + w + 12 {
                break;
            }
            right -= w;
            self.chip(b, right, 0, label, action, false);
            right -= 1;
        }
        let label = self
            .config
            .label
            .clone()
            .unwrap_or_else(|| self.config.workspace.clone());
        let room = right.saturating_sub(x + 1);
        put(b, x, 0, room, &label, panel.add_modifier(Modifier::BOLD));
        let used = width(&label).min(room) + 2;
        let focused = self.focused_config();
        let directory = focused.directory.unwrap_or_default();
        if room > used + 4 {
            put(b, x + used, 0, room - used, &directory, muted);
        }
        // Row 1: where the project runs and its Git state.
        let host = focused.host.unwrap_or_else(|| "local".into());
        let git = self.git_status();
        let summary = git.map_or_else(|| "Checking Git…".into(), |g| g.summary());
        let tone = match crate::shelf::git_tone(git) {
            crate::shelf::Tone::Warning => &t.warning,
            crate::shelf::Tone::Accent => &t.accent,
            crate::shelf::Tone::Muted => &t.muted,
        };
        let prefix = format!("{host} · ");
        put(
            b,
            body.x + 2,
            1,
            body.width.saturating_sub(3),
            &prefix,
            muted,
        );
        let gx = body.x + 2 + width(&prefix);
        let gw = width(&summary).min((body.x + body.width).saturating_sub(gx + 1));
        if gw > 0 {
            let hot = self.control(
                Rect {
                    x: gx,
                    y: 1,
                    width: gw,
                    height: 1,
                },
                "git:details",
            );
            let mut style = panel.fg(color(tone));
            if hot {
                style = style.add_modifier(Modifier::UNDERLINED);
            }
            put(b, gx, 1, gw, &summary, style);
        }
        if crate::portfolio_agent::is_space(&self.config.workspace) {
            let review = self.preview_request().is_some();
            self.chip(
                b,
                body.x + 1,
                2,
                crate::shelf::preview_label(review),
                "preview:open",
                review,
            );
            self.chip(
                b,
                body.x + 12,
                2,
                "Planner tools",
                "categories:tools",
                false,
            );
            put(
                b,
                body.x + 28,
                2,
                body.width.saturating_sub(29),
                &self.preview,
                muted,
            );
            return;
        }
        // Row 2: the frame title and its buttons, as graphical's frame bar.
        let (agent_name, agent_state) = self.agent_summary();
        let title = crate::shelf::frame_title(agent_name, agent_state, &host);
        let stopped = agent_state == "stopped";
        let mut right = body.x + body.width - 1;
        for (label, action) in [
            (
                if self.state.split { "Unsplit" } else { "Split" },
                "terminal:split",
            ),
            ("+ Tab", "terminal:new"),
        ] {
            let w = width(label) + 2;
            if right < body.x + w + 12 {
                break;
            }
            right -= w;
            self.chip(b, right, 2, label, action, false);
            right -= 1;
        }
        put(
            b,
            body.x + 1,
            2,
            right.saturating_sub(body.x + 2),
            &title,
            panel.fg(color(if stopped { &t.warning } else { &t.fg })),
        );
    }
    pub(super) fn draw_tabs(&mut self, b: &mut Buffer, l: Layout) {
        let t = self.appearance.clone();
        let y = 3;
        let body = l.body;
        if crate::portfolio_agent::is_space(&self.config.workspace) {
            put(
                b,
                body.x + 1,
                y,
                body.width.saturating_sub(2),
                self.config.label.as_deref().unwrap_or("Orchestrator"),
                Style::default().fg(color(&t.accent)),
            );
            return;
        }
        let (entries, status) = self.tab_entries();
        let labels: Vec<(usize, String)> = entries
            .iter()
            .map(|(id, name)| {
                (
                    *id,
                    crate::shelf::tab_label(name, status.get(id).map(String::as_str)),
                )
            })
            .collect();
        let selected = labels
            .iter()
            .position(|(id, _)| *id == self.state.terminal)
            .unwrap_or(0);
        // Leave room on the right for the close button and overflow arrow.
        let closing = self.state.split || self.state.plugin_overlay.is_some();
        let close_label = if self.state.plugin_overlay.is_some() {
            "Close overlay"
        } else {
            "Hide pane"
        };
        let reserved = if closing { width(close_label) + 3 } else { 0 } + 2;
        let room = body.width.saturating_sub(reserved + 3);
        let tab_width = |label: &str| width(label).clamp(6, 28) + 2;
        self.cell_ui.tab_offset = self.cell_ui.tab_offset.min(selected);
        while labels
            .iter()
            .skip(self.cell_ui.tab_offset)
            .take(selected + 1 - self.cell_ui.tab_offset)
            .map(|(_, l)| tab_width(l) + 1)
            .sum::<u16>()
            > room
            && self.cell_ui.tab_offset < selected
        {
            self.cell_ui.tab_offset += 1;
        }
        let mut x = body.x + 1;
        if self.cell_ui.tab_offset > 0 {
            x += self.chip(b, x, y, "‹", "cells:tabs:left", false) + 1;
        }
        let end = body.x + body.width.saturating_sub(reserved);
        let mut overflow = false;
        for (index, (id, label)) in labels.iter().enumerate().skip(self.cell_ui.tab_offset) {
            let w = tab_width(label);
            if x + w > end {
                overflow = index > 0;
                break;
            }
            let rect = Rect {
                x,
                y,
                width: w,
                height: 1,
            };
            let active = *id == self.state.terminal;
            let hot = self.control(rect, format!("terminal:{id}"));
            let style = if active {
                Style::default()
                    .fg(color(&t.bg))
                    .bg(color(&self.appearance.tab_color()))
                    .add_modifier(Modifier::BOLD)
            } else if hot {
                Style::default().fg(color(&t.fg)).bg(color(&t.selection))
            } else {
                Style::default().fg(color(&t.muted)).bg(color(&t.panel))
            };
            fill(b, rect, style);
            put(b, x + 1, y, w - 2, label, style);
            x += w + 1;
        }
        let mut right = body.x + body.width - 1;
        if closing {
            right -= width(close_label) + 2;
            self.chip(b, right, y, close_label, "terminal:close-pane", false);
            right -= 1;
        }
        if overflow {
            self.chip(
                b,
                right.saturating_sub(3),
                y,
                "›",
                "cells:tabs:right",
                false,
            );
        }
    }
    pub(super) fn draw_frames(&mut self, b: &mut Buffer, l: Layout) {
        let t = self.appearance.clone();
        let geometry = self.cell_pane_geometry();
        let rects: Vec<Rect> = if geometry.panes.is_empty() {
            vec![l.canvas]
        } else {
            geometry
                .panes
                .iter()
                .map(|(_, r)| Rect {
                    x: r.x,
                    y: r.y,
                    width: r.width,
                    height: r.height,
                })
                .collect()
        };
        let selected = self.state.selected();
        let focused = geometry
            .panes
            .iter()
            .find(|(id, _)| *id == selected)
            .map(|(_, r)| Rect {
                x: r.x,
                y: r.y,
                width: r.width,
                height: r.height,
            });
        let border = Style::default().fg(color(&t.border)).bg(color(&t.bg));
        let lit = border.fg(color(&t.accent));
        let mut edges = frame_edges(&rects);
        if l.sidebar.width > 0 {
            // The sidebar's border runs on past the frame's corners.
            let x = l.sidebar.width - 1;
            for y in [l.frame.y, l.frame.y + l.frame.height.saturating_sub(1)] {
                if let Some(e) = edges.get_mut(&(x, y)) {
                    *e |= 1 | 2;
                }
            }
        }
        for ((x, y), edges) in edges {
            let style = if focused.is_some_and(|r| on_border(r, x, y)) {
                lit
            } else {
                border
            };
            put(b, x, y, 1, junction(edges), style);
        }
        for (id, r) in &geometry.panes {
            if r.width < 6 {
                continue;
            }
            let title = format!(" {} ", self.terminal_label(*id));
            let style = if *id == selected {
                lit.add_modifier(Modifier::BOLD)
            } else {
                border.fg(color(&t.muted))
            };
            put(
                b,
                r.x + 1,
                r.y - 1,
                r.width.saturating_sub(2),
                &title,
                style,
            );
        }
        if geometry.panes.is_empty() {
            let text = "No terminals open · use + Tab to start a shell";
            let c = l.canvas;
            put(
                b,
                c.x + c.width.saturating_sub(width(text)) / 2,
                c.y + c.height / 2,
                c.width,
                text,
                border.fg(color(&t.muted)),
            );
        }
    }
    pub(super) fn draw_footer(&mut self, b: &mut Buffer, l: Layout) {
        let t = self.appearance.clone();
        let y = self.viewport.rows - 1;
        let panel = Style::default().fg(color(&t.muted)).bg(color(&t.panel));
        let body = l.body;
        fill(
            b,
            Rect {
                y,
                height: 1,
                ..body
            },
            panel,
        );
        let mut right = body.x + body.width - 1;
        if self.transfer.is_some() {
            right -= 8;
            self.chip(b, right, y, "Cancel", "cancel-transfer", false);
        } else {
            let hint = if self.cell_ui.terminal_focus {
                "F6 controls · F1 keys"
            } else {
                "Tab move · Enter press · F6 type"
            };
            if body.width > width(hint) + 24 {
                right -= width(hint);
                put(b, right, y, width(hint), hint, panel);
            }
        }
        let status = self
            .keyboard
            .pending_hint()
            .or_else(|| self.panel_hint())
            .or_else(|| self.terminal_review_hint())
            .unwrap_or_else(|| self.status.clone());
        put(
            b,
            body.x + 1,
            y,
            right.saturating_sub(body.x + 2),
            &status,
            panel.fg(color(&t.fg)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn draw(panes: &[Rect], columns: u16, rows: u16) -> Vec<String> {
        let edges = frame_edges(panes);
        (0..rows)
            .map(|y| {
                (0..columns)
                    .map(|x| edges.get(&(x, y)).map_or(" ", |e| junction(*e)))
                    .collect()
            })
            .collect()
    }
    fn rect(x: u16, y: u16, width: u16, height: u16) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }
    #[test]
    fn side_by_side_panes_share_a_tee_joined_border() {
        let screen = draw(&[rect(1, 1, 3, 2), rect(5, 1, 3, 2)], 9, 4);
        assert_eq!(screen, ["┌───┬───┐", "│   │   │", "│   │   │", "└───┴───┘"]);
    }
    #[test]
    fn three_panes_join_with_a_side_tee() {
        // One pane on the left, two stacked on the right.
        let screen = draw(
            &[rect(1, 1, 3, 3), rect(5, 1, 3, 1), rect(5, 3, 3, 1)],
            9,
            5,
        );
        assert_eq!(
            screen,
            [
                "┌───┬───┐",
                "│   │   │",
                "│   ├───┤",
                "│   │   │",
                "└───┴───┘"
            ]
        );
    }
    #[test]
    fn four_panes_meet_in_a_cross() {
        let screen = draw(
            &[
                rect(1, 1, 2, 1),
                rect(4, 1, 2, 1),
                rect(1, 3, 2, 1),
                rect(4, 3, 2, 1),
            ],
            7,
            5,
        );
        assert_eq!(screen[2], "├──┼──┤");
    }
}
