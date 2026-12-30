//! Folder sidebar with one line per named chat and inline activity icons.
use super::*;

/// Braille spinner frames for projects whose agents are working.
const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
/// Both presentations leave a blank row between project folders.
pub(super) fn row_cells(id: &str) -> u16 {
    if id.starts_with("category-end:") || id.starts_with("folder-") {
        1
    } else {
        2
    }
}
/// How many entries from `offset` fit in `height` rows.
pub(super) fn fit(height: u16, offset: usize, ids: &[&str]) -> usize {
    let mut used = 0;
    let mut count = 0;
    for id in ids.iter().skip(offset) {
        used += row_cells(id);
        if used > height {
            break;
        }
        count += 1;
    }
    count.max(1)
}
/// The first and last sidebar rows of the project list.
pub(super) fn list_rows(rows: u16) -> (u16, u16) {
    (4, rows.saturating_sub(2))
}
fn group_heading(label: &str) -> (&'static str, &str) {
    if let Some(name) = label.strip_prefix("▸ ") {
        (" ⊞", name)
    } else {
        (" ⊟", label.strip_prefix("▾ ").unwrap_or(label))
    }
}

impl Workspace {
    pub(super) fn draw_sidebar(&mut self, b: &mut Buffer, side: Rect) {
        let t = self.appearance.clone();
        let palette = t.sidebar_palette();
        let ground = Style::default()
            .fg(color(&t.fg))
            .bg(color(&palette.background));
        let muted = ground.fg(color(&t.muted));
        let inner = side.width.saturating_sub(1);
        fill(b, side, ground);
        for y in 0..side.height {
            put(
                b,
                inner,
                y,
                1,
                "│",
                ground.fg(color(&t.border)).bg(color(&t.bg)),
            );
        }
        let hover = self.cell_ui.hover;
        let hovered = |r: Rect| hover.is_some_and(|[x, y]| contains(r, x, y));
        // Brand: the name opens the session picker.
        let brand = Rect {
            x: 0,
            y: 0,
            width: inner,
            height: 1,
        };
        let style = if hovered(brand) {
            ground.bg(color(&palette.hover))
        } else {
            ground
        };
        if self.control(brand, "sessions:open") {
            fill(b, brand, style.bg(color(&palette.hover)));
        }
        put(
            b,
            1,
            0,
            inner.saturating_sub(3),
            "STAR/FLUX",
            style.add_modifier(Modifier::BOLD),
        );
        put(
            b,
            inner.saturating_sub(2),
            0,
            1,
            "▾",
            style.fg(color(&t.muted)),
        );
        // Sessions, across the sidebar.
        {
            let (x, w, label, action) = (0, inner, "Sessions", "sessions:open");
            let r = Rect {
                x,
                y: 1,
                width: w,
                height: 1,
            };
            let hot = self.control(r, action);
            let style = if hot {
                ground.bg(color(&palette.hover)).fg(color(&t.fg))
            } else {
                muted
            };
            fill(b, r, style);
            put(b, x + 1, 1, w.saturating_sub(1), label, style);
        }
        put(
            b,
            0,
            2,
            inner,
            &"─".repeat(usize::from(inner)),
            ground.fg(color(&t.border)),
        );
        let rows = self.category_rows();
        let total = self.category_catalog.groups.len();
        put(
            b,
            1,
            3,
            inner.saturating_sub(8),
            "Folders",
            ground.add_modifier(Modifier::BOLD),
        );
        let count = total.to_string();
        put(
            b,
            inner.saturating_sub(5 + width(&count)),
            3,
            width(&count),
            &count,
            muted,
        );
        let more = Rect {
            x: inner.saturating_sub(3),
            y: 3,
            width: 3,
            height: 1,
        };
        let hot = self.control(more, "categories:global");
        put(
            b,
            more.x,
            3,
            3,
            " ⋯ ",
            if hot {
                ground.bg(color(&palette.hover)).fg(color(&t.accent))
            } else {
                muted
            },
        );
        // The project list.
        let (top, bottom) = list_rows(side.height);
        let height = bottom.saturating_sub(top);
        let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        let selected = rows.iter().position(|r| r.active);
        let mut offset = self.project_offset.min(ids.len().saturating_sub(1));
        let view = (height, ids.len(), selected);
        if let Some(index) = selected
            && (self.project_page_size == 0 || view != self.project_view)
        {
            // Follow the active tab on selection or resize. Scrolling alone
            // can change the page size when row heights differ.
            offset = offset.min(index);
            while index >= offset + fit(height, offset, &ids) && offset < index {
                offset += 1;
            }
        }
        let page = fit(height, offset, &ids);
        self.project_offset = offset;
        self.set_sidebar_page(&rows, page);
        self.project_view = view;
        let scrollbar = page < rows.len();
        let content = if scrollbar { inner - 2 } else { inner };
        let mut y = top;

        let projects: Vec<_> = rows.iter().map(|r| r.tab()).collect();
        let reduced = self.reduced_motion;
        for (row, project) in rows.iter().zip(&projects).skip(offset).take(page) {
            let cells = row_cells(&row.id);
            let r = Rect {
                x: 0,
                y,
                width: content,
                height: cells,
            };
            if row.id.starts_with("category-end:") {
                self.control(r, "categories:background");
                y += cells;
                continue;
            }
            if let Some(id) = row.id.strip_prefix("category:") {
                let hot = self.control(r, format!("categories:open:{id}"));
                self.control(Rect { width: 3, ..r }, format!("categories:toggle:{id}"));
                let style = if hot {
                    ground.bg(color(&palette.hover))
                } else {
                    ground
                };
                fill(b, r, style);
                let (mark, name) = group_heading(&row.name);
                let accent = t.portfolio(project.portfolio_index);
                let ink = if project.failed > 0 {
                    &t.warning
                } else {
                    accent.map_or(&t.fg, |c| &c.heading)
                };
                put(
                    b,
                    0,
                    y,
                    2,
                    mark,
                    style.fg(color(accent.map_or(&t.muted, |c| &c.heading))),
                );
                put(
                    b,
                    3,
                    y,
                    content.saturating_sub(7),
                    name,
                    style.fg(color(ink)).add_modifier(Modifier::BOLD),
                );
                put(
                    b,
                    1,
                    y + 1,
                    content.saturating_sub(2),
                    project.host,
                    style.fg(color(&t.muted)),
                );
                let details = Rect {
                    x: content.saturating_sub(3),
                    y,
                    width: 3,
                    height: 1,
                };
                let hot = self.control(details, format!("categories:details:{id}"));
                put(
                    b,
                    details.x,
                    y,
                    3,
                    " ⋯ ",
                    if hot {
                        style.fg(color(&t.accent))
                    } else {
                        style.fg(color(&t.muted))
                    },
                );
                y += cells;
                continue;
            }

            let open = row.active;
            let indent = if self.sidebar_group(&row.id) == crate::categories::UNASSIGNED {
                0
            } else {
                2
            };
            let hot = self.control(r, crate::categories::row_action(&row.id));
            let style = if open {
                ground.bg(color(&t.chat_selection(&palette.background)))
            } else if hot {
                ground.bg(color(&palette.hover))
            } else {
                ground
            };
            fill(b, r, style);
            let working = project.working > 0;
            let phase = crate::shelf::project_phase(project.id, self.wave_phase, reduced) as u16;
            let crest = working
                .then(|| t.working_crest(project.portfolio_index, phase, reduced))
                .flatten();
            let mark = crate::shelf::project_indicator(project, &t)
                .or_else(|| {
                    working.then(|| {
                        (
                            if reduced {
                                "●"
                            } else {
                                SPINNER[usize::from(phase / 2) % SPINNER.len()]
                            },
                            crest.as_deref().unwrap_or(&t.accent),
                        )
                    })
                })
                .or_else(|| {
                    // Half the working spinner's speed, in the muted tone.
                    (project.background > 0).then(|| {
                        (
                            if reduced {
                                "◎"
                            } else {
                                SPINNER[usize::from(phase / 4) % SPINNER.len()]
                            },
                            t.muted.as_str(),
                        )
                    })
                })
                .or_else(|| (project.running > 0).then_some(("○", t.muted.as_str())));
            if let Some((mark, tone)) = mark {
                put(
                    b,
                    2 + indent,
                    y,
                    1,
                    mark,
                    style.fg(color(tone)).add_modifier(Modifier::BOLD),
                );
            }
            let base = if working { &t.accent } else { &t.fg };
            let room = content.saturating_sub(5 + indent);
            let length = project.name.chars().count();
            let mut x = 4 + indent;
            for (i, c) in project.name.chars().enumerate() {
                let text = c.to_string();
                let w = width(&text);
                if x + w > 4 + indent + room {
                    break;
                }
                let tint = if working {
                    t.working_color(
                        &t.fg,
                        crest.as_deref(),
                        crate::shelf::name_wave(i, length, phase, reduced),
                    )
                } else {
                    base.clone()
                };
                let mut s = style.fg(color(&tint));
                if open {
                    s = s.add_modifier(Modifier::BOLD);
                }
                put(b, x, y, w, &text, s);
                x += w;
            }
            if let Some(folder) = row.id.strip_prefix("folder-new:")
                && content >= 21
            {
                self.chip(
                    b,
                    content - 7,
                    y,
                    "Plans",
                    format!("categories:folder-plan:{folder}"),
                    false,
                );
                if content >= 30 + indent {
                    self.chip(
                        b,
                        content - 15,
                        y,
                        "Tasks",
                        format!("categories:folder-tasks:{folder}"),
                        false,
                    );
                }
            }
            if cells == 1 {
                y += cells;
                continue;
            }
            let (detail, tone) = crate::shelf::project_detail(project, |s| width(s) <= room);
            let tone = match tone {
                crate::shelf::Tone::Warning => &t.warning,
                crate::shelf::Tone::Accent => &t.accent,
                crate::shelf::Tone::Muted => &t.muted,
            };
            put(b, 4 + indent, y + 1, room, &detail, style.fg(color(tone)));
            y += cells;
        }
        self.cell_ui.list_end = y;
        if scrollbar && height > 0 {
            let track = usize::from(height);
            let thumb = (track * page / rows.len()).clamp(1, track);
            let start = (track - thumb) * offset / rows.len().saturating_sub(page).max(1);
            for i in 0..track {
                let lit = (start..start + thumb).contains(&i);
                put(
                    b,
                    inner - 1,
                    top + i as u16,
                    1,
                    if lit { "┃" } else { "│" },
                    ground.fg(color(if lit { &t.accent } else { &t.border })),
                );
            }
        }
        let footer = side.height.saturating_sub(2);
        // A full-width button, as graphical draws it.
        let add = Rect {
            x: 1,
            y: footer,
            width: inner.saturating_sub(2),
            height: 1,
        };
        let hot = self.control(add, "project:new");
        let style = if hot {
            ground.bg(color(&t.selection)).fg(color(&t.accent))
        } else {
            ground.bg(color(&t.raised))
        };
        fill(b, add, style);
        let label = "+ Open folder";
        put(
            b,
            add.x + add.width.saturating_sub(width(label)) / 2,
            footer,
            add.width,
            label,
            style,
        );
        if let Some(label) = self.chat_hint() {
            let hint = Rect {
                y: footer + 1,
                ..add
            };
            let hot = self.control(hint, format!("rename-tab:{}", self.state.selected()));
            put(
                b,
                1,
                hint.y,
                hint.width,
                &format!("Ctrl+B, r · {label}"),
                if hot {
                    ground.fg(color(&t.accent))
                } else {
                    muted
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portfolio_marks_keep_the_same_label_column() {
        for (label, mark) in [("▸ WM", " ⊞"), ("▾ WM", " ⊟")] {
            assert_eq!(group_heading(label), (mark, "WM"));
            assert_eq!(width(mark), 2);
        }
    }

    #[test]
    fn named_chats_take_one_row_each() {
        let ids = [
            "category:a",
            "folder-new:a",
            "folder-tab:a:0",
            "folder-tab:a:old:1",
            "category-end:a",
        ];
        assert_eq!(fit(4, 0, &ids), 3);
        assert_eq!(fit(5, 0, &ids), 4);
        assert_eq!(fit(3, 1, &ids), 3);
    }

    #[test]
    fn portfolios_and_projects_take_two_rows() {
        let ids = ["category:a", "p1", "p2", "category-end:a", "p3"];
        // 2 + 2 + 2 + 1 = 7 rows hold the first four entries.
        assert_eq!(fit(5, 0, &ids), 2);
        assert_eq!(fit(6, 0, &ids), 3);
        assert_eq!(fit(7, 0, &ids), 4);
        assert_eq!(fit(9, 0, &ids), 5);
        // A page always holds at least one entry.
        assert_eq!(fit(1, 1, &ids), 1);
    }
}
