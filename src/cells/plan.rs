//! The cell version uses the same rows, layout decisions and actions as
//! the graphical plan, with a one-line queue on small terminals.
use super::*;
use crate::plan::{
    Status,
    view::{Tone, View, filter_label},
};

impl Workspace {
    pub(super) fn draw_cell_plan(&mut self, b: &mut Buffer, base: Style, accent: Style, v: &View) {
        let t = self.appearance.clone();
        let (w, h) = (b.area.width, b.area.height);
        let muted = base.fg(color(&t.muted));
        let layout = v.layout;
        let compact = layout.top < 4;
        let split = layout.split;
        let mut end = w - 3;
        self.chip(b, end, 0, "×", "plan:close", false);
        for button in v.tools.iter().rev() {
            let n = button.width(true);
            end -= n + 1;
            self.chip(
                b,
                end,
                0,
                &button.label,
                format!("plan:{}", button.action),
                matches!(button.action.as_str(), "new" | "agent"),
            );
        }
        let progress = v.heading.as_ref().map_or_else(
            || format!("{}/{} done", v.progress.0, v.progress.1),
            |heading| format!("{} · {heading}", v.title),
        );
        put(
            b,
            1,
            0,
            end.saturating_sub(2),
            &if v.heading.is_some() {
                progress
            } else {
                format!("{progress} · {}", v.folder)
            },
            accent,
        );
        if !compact {
            put(
                b,
                1,
                1,
                w - 2,
                if v.subtitle.is_empty() {
                    &v.hint
                } else {
                    &v.subtitle
                },
                muted,
            );
        }
        let tabs = layout.top - if compact { 1 } else { 2 };
        if let Some(text) = &v.input {
            put(b, 1, tabs, w - 2, text, accent);
        } else if !v.counts.is_empty() {
            let size = (w / v.counts.len() as u16).min(if v.organizing { 17 } else { 14 });
            for (index, count) in v.counts.iter().enumerate() {
                let text = filter_label(v, index, *count, usize::from(size - 1));
                let rect = Rect {
                    x: index as u16 * size,
                    y: tabs,
                    width: size - 1,
                    height: 1,
                };
                let active = index == v.filter;
                let hot = self.control(rect, format!("plan:filter:{index}"));
                let style = if active || hot {
                    accent.bg(color(&t.selection))
                } else {
                    base
                };
                fill(b, rect, style);
                put(b, rect.x, tabs, size - 1, &text, style);
            }
        } else if compact {
            put(b, 1, tabs, w - 2, &v.subtitle, muted);
        }
        if split > 0 {
            if v.rows.is_empty() {
                put(b, 1, layout.top, split - 1, &v.empty, muted);
            }
            for (index, row) in v.rows.iter().enumerate() {
                let n = v.start + index;
                let y = layout.top + index as u16 * layout.step;
                let r = Rect {
                    x: 0,
                    y,
                    width: split,
                    height: layout.step,
                };
                let hot = self.control(r, format!("plan:row:{n}"));
                let style = if v.selected == n || hot {
                    base.bg(color(&t.selection))
                } else {
                    base
                };
                fill(b, r, style);
                if v.selected == n {
                    put(b, 0, y, 1, "▌", style.fg(color(&t.accent)));
                }
                let mut x = 1;
                let mut right = split - 1;
                if let Some(checked) = row.checked {
                    self.control(
                        Rect {
                            x,
                            y,
                            width: 3,
                            height: 1,
                        },
                        row.id.map_or_else(
                            || format!("plan:check:{n}"),
                            |id| format!("plan:mark:{id}"),
                        ),
                    );
                    put(
                        b,
                        x,
                        y,
                        3,
                        if checked { "[×]" } else { "[ ]" },
                        style.fg(color(&t.accent)),
                    );
                    x += 4;
                } else if row.id.is_some() {
                    x += 4;
                }
                if let Some(prio) = row.priority {
                    put(
                        b,
                        x,
                        y,
                        2,
                        &format!("P{prio}"),
                        style.fg(color(if prio == 0 { &t.warning } else { &t.muted })),
                    );
                    x += 3;
                }
                if let Some(status) = row.status {
                    let ink = match status {
                        Status::Blocked => &t.warning,
                        Status::Done => &t.success,
                        Status::Ready | Status::Review => &t.accent,
                        Status::Active => &t.fg,
                    };
                    right -= 7;
                    put(b, right, y, 7, status.name(), style.fg(color(ink)));
                }
                if let Some((complete, total)) = row.progress {
                    let text = format!("{complete}/{total}");
                    right -= width(&text);
                    put(
                        b,
                        right,
                        y,
                        width(&text),
                        &text,
                        style.fg(color(&t.success)),
                    );
                }
                put(
                    b,
                    x,
                    y,
                    right.saturating_sub(x + 1),
                    &row.title,
                    if v.selected == n {
                        style.add_modifier(Modifier::BOLD)
                    } else {
                        style
                    },
                );
                if layout.step > 1 {
                    put(b, 2, y + 1, split - 3, &row.meta, style.fg(color(&t.muted)));
                }
            }
        }
        for (i, line) in v.detail.iter().enumerate() {
            let y = layout.top + i as u16;
            let mut style = match line.tone {
                Tone::Title => base.add_modifier(Modifier::BOLD),
                Tone::Normal => base,
                Tone::Muted => muted,
                Tone::Accent => accent,
                Tone::Warning => base.fg(color(&t.warning)),
                Tone::Success => base.fg(color(&t.success)),
            };
            if let Some(action) = &line.action
                && self.control(
                    Rect {
                        x: split + 1,
                        y,
                        width: w - split - 1,
                        height: 1,
                    },
                    format!("plan:{action}"),
                )
            {
                style = style.bg(color(&t.selection));
            }
            put(
                b,
                split + 2,
                y,
                w.saturating_sub(split + 3),
                &line.text,
                style,
            );
        }
        let nav = h - layout.bottom;
        let mut x = 1;
        if v.total > 0 && split > 0 {
            let count = format!("{}/{}", v.selected + 1, v.total);
            put(b, 1, nav, width(&count), &count, muted);
            x += width(&count) + 1;
            if v.start > 0 {
                x += self.chip(b, x, nav, "‹", "plan:pageup", false) + 1;
            }
            if v.start + v.rows.len() < v.total {
                x += self.chip(b, x, nav, "›", "plan:pagedown", false) + 1;
            }
        }
        if v.expanded && !v.rows.is_empty() {
            x += self.chip(b, x, nav, "List", "plan:details", false) + 1;
        }
        if v.offset > 0 {
            x += self.chip(b, x, nav, "↑", "plan:less", false) + 1;
        }
        if v.offset + v.detail.len() < v.length {
            x += self.chip(b, x, nav, "↓", "plan:more", false) + 1;
        }
        if !v.message.is_empty() {
            put(
                b,
                x,
                nav,
                w.saturating_sub(x),
                &v.message,
                base.fg(color(if v.error { &t.error } else { &t.warning })),
            );
        } else if !compact {
            put(b, x, nav, w.saturating_sub(x), &v.hint, muted);
        }
        let mut x = 1;
        let y = if compact { h - 1 } else { h - 2 };
        for (index, button) in v.buttons.iter().enumerate() {
            let confirm = button.confirms();
            let left = if confirm { w - button.width(true) } else { x };
            let n = self.chip(
                b,
                left,
                y,
                &button.label,
                format!("plan:{}", button.action),
                confirm || index == 0 && !v.buttons.iter().any(|item| item.confirms()),
            );
            if !confirm {
                x += n + 1;
            }
        }
    }
}
