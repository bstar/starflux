//! Full-window plan overlay. Use the shelf's native theme and hit regions,
//! including the compact viewer where the inspector replaces the queue.
use super::*;
use crate::plan::{
    Status,
    view::{Button, Tone, View, filter_label},
};

fn status_color(t: &Appearance, status: Status) -> &str {
    match status {
        Status::Ready => &t.accent,
        Status::Active => &t.fg,
        Status::Blocked => &t.warning,
        Status::Review => &t.accent,
        Status::Done => &t.success,
    }
}

fn meter(p: &mut Pen, t: &Appearance, r: R, (done, total): (usize, usize)) {
    p.rounded(r, &t.border, None, 2);
    if done > 0 && total > 0 {
        let width = (usize::from(r.width) * done / total).max(1) as u16;
        p.rounded(R { width, ..r }, &t.success, None, 2);
    }
}

fn button(p: &mut Pen, t: &Appearance, r: R, b: &Button, primary: bool) {
    let action = format!("plan:{}", b.action);
    if primary {
        p.primary(r, &b.label, action, t);
    } else {
        p.button(r, &b.label, action, t, false);
    }
}

fn welcome(p: &mut Pen, t: &Appearance, area: R, v: &View) {
    let width = (area.width - 24).min(900);
    let left = area.x + (area.width - width) / 2;
    let top = area.y + (area.height - 268) / 2;
    let card = (width - 20) / 2;
    p.centered_text(R::new(left, top, width, 40), &v.subtitle, &t.fg, 22, true);
    p.centered_text(
        R::new(left, top + 43, width, 26),
        "Start with a conversation or bring in a document.",
        &t.muted,
        13,
        false,
    );
    for (i, (title, line, description, action)) in [
        (
            "Create with agent",
            "Discuss your goals with Codex or Claude.",
            "Review the proposal before accepting it.",
            "agent",
        ),
        (
            "Import plan",
            "Open a Markdown or text file, or paste a plan.",
            "Preview its sections and save a copy.",
            "import",
        ),
    ]
    .iter()
    .enumerate()
    {
        let x = left + i as u16 * (card + 20);
        let y = top + 89;
        let r = R::new(x, y, card, 168);
        let ink = if i == 0 { &t.accent } else { &t.fg };
        let fill = if i == 0 {
            Appearance::blend(&t.panel, &t.accent, 0.06)
        } else {
            t.panel.clone()
        };
        p.rounded(
            r,
            &fill,
            Some(if i == 0 { &t.accent } else { &t.border }),
            12,
        );
        let u = x + 22;
        let j = y + 22;
        if i == 0 {
            p.rounded(R::new(u + 9, j + 7, 22, 15), &fill, Some(ink), 4);
            p.rounded(R::new(u, j, 23, 16), &fill, Some(ink), 4);
            for x in [u + 5, u + 10, u + 15] {
                p.rounded(R::new(x, j + 7, 3, 3), ink, None, 1);
            }
            p.fill(R::new(u + 5, j + 15, 3, 4), ink);
        } else {
            p.rounded(R::new(u, j, 20, 24), &fill, Some(ink), 3);
            for k in 0..3 {
                p.fill(
                    R::new(u + 4, j + 6 + k * 5, if k == 2 { 7 } else { 12 }, 1),
                    ink,
                );
            }
        }
        p.text(R::new(u, y + 56, card - 60, 28), *title, &t.fg, 16, true);
        p.text(R::new(x + card - 40, y + 56, 30, 28), "→", ink, 16, true);
        for (k, label) in [line, description].iter().enumerate() {
            p.text(
                R::new(u, y + 94 + k as u16 * 23, card - 35, 22),
                **label,
                &t.muted,
                12,
                false,
            );
        }
        p.hit(r, format!("plan:{action}"));
    }
}

pub(super) fn draw(p: &mut Pen, l: Layout, t: &Appearance, v: &View) {
    let layout = v.layout;
    let (w, h) = (layout.width.min(l.width), layout.height.min(l.height));
    let r = R::new((l.width - w) / 2, (l.height - h) / 2, w, h);
    let (x, y) = (r.x, r.y);
    p.hit(R::new(0, 0, l.width, l.height), "plan:back");
    p.hit(r, "plan:noop");
    p.boxed(r, &t.bg, &t.border);
    if w < 240 || h < 178 {
        p.text(r, "Resize to see the plan", &t.fg, 12, false);
        return;
    }
    let short = layout.top < 100;
    let slim = w < 660;
    let pad = if slim { 10 } else { 20 };
    let left = x + pad;
    let right = x + w - pad;
    let content = right - left;
    let top = y + layout.top;
    let edge = y + h - layout.bottom;
    let head = y + if short { 6 } else { 12 };
    p.button(
        R::new(right - 28, head, 28, 28),
        "×",
        "plan:close",
        t,
        false,
    );
    let mut end = right - 36;
    for b in v.tools.iter().rev() {
        let width = b.width(false);
        button(
            p,
            t,
            R::new(end - width, head, width, 28),
            b,
            matches!(b.action.as_str(), "new" | "agent"),
        );
        end -= width + 7;
    }
    p.text(
        R::new(left, head, end.saturating_sub(left), 28),
        if end - left >= 360 {
            format!("{}    /    {}", v.title, v.folder)
        } else {
            v.title.into()
        },
        &t.fg,
        if slim { 15 } else { 18 },
        true,
    );
    if v.welcome && content >= 804 && h >= 416 {
        let floor = y + h - 52;
        welcome(p, t, R::new(left, head + 48, content, floor - head - 48), v);
        p.fill(R::new(left, floor, content, 1), &t.border);
        let (label, color) = if v.message.is_empty() {
            (&v.hint, &t.muted)
        } else {
            (&v.message, &t.error)
        };
        p.centered_text(
            R::new(left, floor + 8, content, 28),
            label,
            color,
            11,
            false,
        );
        return;
    }
    if let Some(heading) = &v.heading {
        if !short {
            p.text(
                R::new(left, y + 45, content, 23),
                heading,
                &t.accent,
                12,
                true,
            );
        }
    } else if !short {
        let progress = format!("{} of {} done", v.progress.0, v.progress.1);
        let n = progress.len() as u16 * 7 + 10;
        p.text(R::new(left, y + 43, n, 22), progress, &t.muted, 11, false);
        let track = if slim { 76 } else { 140 };
        meter(p, t, R::new(left + n, y + 52, track, 5), v.progress);
        let info = left + n + track + 16;
        p.text(
            R::new(info, y + 43, right.saturating_sub(info), 22),
            if v.counts.is_empty() && v.input.is_none() {
                if end - left >= 360 { "" } else { &v.folder }
            } else {
                &v.subtitle
            },
            &t.accent,
            12,
            true,
        );
    }
    let tabs = top - 36;
    if let Some(text) = &v.input {
        let field = R::new(left, tabs, content, 28);
        p.boxed(field, &t.panel, &t.accent);
        p.text(
            R::new(left + 8, tabs, content - 16, 28),
            text,
            &t.fg,
            12,
            false,
        );
    } else if !v.counts.is_empty() {
        let tab_width = (content / v.counts.len() as u16).min(if v.organizing { 142 } else { 118 });
        for (index, count) in v.counts.iter().enumerate() {
            let selected = index == v.filter;
            let label = filter_label(
                v,
                index,
                *count,
                usize::from(tab_width.saturating_sub(8) / 8),
            );
            let tab = R::new(left + index as u16 * tab_width, tabs, tab_width - 3, 28);
            if selected {
                p.pad(tab, &t.selection);
            }
            p.centered_text(
                tab,
                label,
                if selected { &t.accent } else { &t.muted },
                12,
                selected,
            );
            p.hit(tab, format!("plan:filter:{index}"));
        }
        if content > 860 && v.filtered {
            p.button(
                R::new(right - 112, tabs, 112, 28),
                "Clear filters",
                "plan:reset",
                t,
                false,
            );
        }
    } else {
        p.text(
            R::new(left, tabs, content, 27),
            &v.subtitle,
            if v.heading.is_some() { &t.fg } else { &t.muted },
            if v.heading.is_some() { 14 } else { 12 },
            v.heading.is_some(),
        );
    }
    p.fill(R::new(left, top - 2, content, 1), &t.border);
    let split = x + layout.split;
    let list_end = if layout.split == w {
        right
    } else {
        split.saturating_sub(10)
    };
    if layout.split > 0 {
        draw_rows(
            p,
            t,
            v,
            R::new(left, top, list_end.saturating_sub(left), edge - top),
        );
    }
    if layout.split < w {
        let panel_left = if layout.split == 0 { left } else { split };
        let panel = R::new(panel_left, top, right - panel_left, edge - top);
        p.pad(panel, &t.panel);
        for (i, line) in v.detail.iter().enumerate() {
            let rect = R::new(
                panel_left + 14,
                top + 8 + i as u16 * 21,
                panel.width.saturating_sub(28),
                21,
            );
            let (color, size, bold) = match line.tone {
                Tone::Title => (&t.fg, 15, true),
                Tone::Normal => (&t.fg, 13, false),
                Tone::Accent => (&t.accent, 12, true),
                Tone::Muted => (&t.muted, 12, false),
                Tone::Warning => (&t.warning, 12, true),
                Tone::Success => (&t.success, 12, true),
            };
            p.text(rect, &line.text, color, size, bold);
            if let Some(action) = &line.action {
                p.hit(rect, format!("plan:{action}"));
            }
        }
    }
    p.fill(R::new(left, edge, content, 1), &t.border);
    let mut nav = left;
    if layout.split > 0 && v.total > 0 {
        let n = if v.total > v.rows.len() {
            format!("{}–{} of {}", v.start + 1, v.start + v.rows.len(), v.total)
        } else {
            format!("{} / {}", v.selected + 1, v.total)
        };
        let width = n.chars().count() as u16 * 7 + 8;
        p.text(R::new(nav, edge + 3, width, 24), n, &t.muted, 11, false);
        nav += width;
        if v.start > 0 {
            p.button(R::new(nav, edge + 3, 28, 24), "‹", "plan:pageup", t, false);
            nav += 33;
        }
        if v.start + v.rows.len() < v.total {
            p.button(
                R::new(nav, edge + 3, 28, 24),
                "›",
                "plan:pagedown",
                t,
                false,
            );
            nav += 33;
        }
    }
    let mut last = right;
    if v.length > v.detail.len() {
        if v.offset + v.detail.len() < v.length {
            p.button(
                R::new(last - 30, edge + 3, 30, 24),
                "↓",
                "plan:more",
                t,
                false,
            );
            last -= 35;
        }
        if v.offset > 0 {
            p.button(
                R::new(last - 30, edge + 3, 30, 24),
                "↑",
                "plan:less",
                t,
                false,
            );
            last -= 35;
        }
    }
    if v.expanded && !v.rows.is_empty() {
        p.button(
            R::new(last - 80, edge + 3, 80, 24),
            "‹ List",
            "plan:details",
            t,
            false,
        );
        last -= 88;
    }
    let (hint, tone) = if v.message.is_empty() {
        (&v.hint, &t.muted)
    } else {
        (&v.message, if v.error { &t.error } else { &t.warning })
    };
    if !short || !v.message.is_empty() {
        p.text(
            R::new(nav + 10, edge + 3, last.saturating_sub(nav + 10), 24),
            hint,
            tone,
            11,
            false,
        );
    }
    let mut bx = left;
    let by = y + h - if short { 36 } else { 54 };
    for (index, b) in v.buttons.iter().enumerate() {
        let width = b.width(false);
        // Keep confirmation away from the control that opens the preview.
        let x = if b.confirms() {
            right - width
        } else {
            let x = bx;
            bx += width + 8;
            x
        };
        button(
            p,
            t,
            R::new(x, by, width, if short { 28 } else { 34 }),
            b,
            b.confirms() || index == 0 && !v.buttons.iter().any(|item| item.confirms()),
        );
    }
}

fn draw_rows(p: &mut Pen, t: &Appearance, v: &View, area: R) {
    if v.rows.is_empty() {
        p.text(
            R::new(area.x + 6, area.y + 10, area.width - 12, 24),
            &v.empty,
            &t.muted,
            13,
            false,
        );
        return;
    }
    let step = v.layout.step;
    let compact = step < 50;
    for (index, row) in v.rows.iter().enumerate() {
        let n = v.start + index;
        let selected = n == v.selected;
        let r = R::new(
            area.x,
            area.y + index as u16 * step + 2,
            area.width,
            step - 4,
        );
        let right = r.x + r.width - 10;
        let mut x = r.x + 10;
        if selected {
            p.marked(r, &t.selection, R::new(r.x, r.y, 3, r.height), &t.accent);
        } else {
            p.fill(R::new(x, r.y + r.height, area.width - 20, 1), &t.border);
        }
        p.hit(r, format!("plan:row:{n}"));
        let center = r.y + r.height / 2;
        if row.id.is_some() || row.checked.is_some() {
            if let Some(checked) = row.checked {
                let mark = R::new(x, center - 7, 14, 14);
                p.boxed(
                    mark,
                    if checked { &t.accent } else { &t.bg },
                    if checked { &t.accent } else { &t.muted },
                );
                if checked {
                    p.centered_text(mark, "✓", &t.bg, 11, true);
                }
                p.hit(
                    R::new(x - 5, center - 12, 24, 24),
                    row.id
                        .map_or_else(|| format!("plan:check:{n}"), |id| format!("plan:mark:{id}")),
                );
            } else if let Some(status) = row.status {
                let c = status_color(t, status);
                p.rounded(R::new(x + 3, center - 4, 8, 8), c, None, 4);
            }
            x += 24;
        }
        if let Some(prio) = row.priority {
            p.text(
                R::new(x, center - 11, 26, 22),
                format!("P{prio}"),
                if prio == 0 { &t.warning } else { &t.muted },
                11,
                true,
            );
            x += 29;
        }
        let mut end = right;
        if let Some(status) = row.status {
            let color = status_color(t, status);
            let pill = R::new(right - 73, center - 11, 73, 22);
            let shade = Appearance::blend(if selected { &t.selection } else { &t.bg }, color, 0.10);
            p.rounded(pill, &shade, None, 11);
            p.centered_text(pill, status.name(), color, 11, true);
            end = pill.x - 7;
        }
        if let Some(progress) = row.progress {
            let n = format!("{} / {}", progress.0, progress.1);
            p.text(
                R::new(right - 74, center - 11, 74, 22),
                n,
                &t.accent,
                12,
                true,
            );
            end = right - 82;
            if r.width > 370 {
                meter(p, t, R::new(end - 80, center - 2, 72, 4), progress);
                end -= 90;
            }
        }
        let meta = !row.meta.is_empty() && !compact;
        p.text(
            R::new(
                x,
                center - if meta { 21 } else { 11 },
                end.saturating_sub(x),
                22,
            ),
            &row.title,
            &t.fg,
            13,
            selected,
        );
        if meta {
            p.text(
                R::new(x, center + 1, end.saturating_sub(x), 20),
                &row.meta,
                &t.muted,
                11,
                false,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{
        Assignment, Plan, Stage,
        dispatch::Launch,
        view::{Board, Layout as PlanLayout, Mode},
    };
    use crate::project_state::ProjectState;
    use starcore::terminal_graphics::protocol::{Component, Rect, Scene, Viewport};

    fn sample() -> (Board, ProjectState) {
        let mut plan = Plan::default();
        let mut state = ProjectState::new_owned();
        for (title, goal, project, priority) in [
            (
                "Verify the live image on a clean install",
                "Desktop preview",
                "playtronics-os",
                1,
            ),
            (
                "Test persistent terminal recovery",
                "Agent workspace",
                "starflux",
                1,
            ),
            (
                "Build the updated ISO",
                "Desktop preview",
                "playtronics-os",
                0,
            ),
            (
                "Polish the project sidebar",
                "Agent workspace",
                "starflux",
                2,
            ),
            (
                "Check startup on both displays",
                "Desktop preview",
                "starwm",
                1,
            ),
            (
                "Review the installation guide",
                "Desktop preview",
                "playtronics-os",
                2,
            ),
            (
                "Publish the release notes",
                "Desktop preview",
                "playtronics-os",
                1,
            ),
            (
                "Test reconnect after a reboot",
                "Agent workspace",
                "starflux",
                2,
            ),
            (
                "Capture first-login evidence",
                "Desktop preview",
                "playtronics-os",
                2,
            ),
        ] {
            let task = plan.add().unwrap();
            task.title = title.into();
            task.goal = goal.into();
            task.project = project.into();
            task.priority = priority;
        }
        plan.task_mut(1).unwrap().needs = vec![3];
        plan.task_mut(3).unwrap().brief="Rebuild the preview with the pinned window manager. Record the image digest and confirm the updated packages are in the image.".into();
        plan.task_mut(3).unwrap().needs = vec![5];
        plan.task_mut(5).unwrap().stage = Stage::Done;
        plan.task_mut(6).unwrap().stage = Stage::Review;
        plan.task_mut(7).unwrap().needs = vec![1, 6];
        plan.task_mut(8).unwrap().stage = Stage::Done;
        plan.task_mut(9).unwrap().needs = vec![3];
        let slot = state.add_terminal().unwrap();
        state.terminal_labels.insert(slot, "Sidebar layout".into());
        plan.task_mut(4).unwrap().sessions.push(Assignment {
            pane: slot,
            epoch: state.terminal_epochs[&slot].clone(),
            provider: "Codex".into(),
            focus: "".into(),
            report: None,
        });
        let board = Board {
            folder: "test".into(),
            name: "Playtronics".into(),
            plan,
            mode: Mode::Tasks,
            goal: None,
            filter: 0,
            query: String::new(),
            searching: false,
            selected: None,
            marked: Default::default(),
            cursor: 0,
            offset: 0,
            expanded: false,
            actions_page: 0,
            notice: String::new(),
        };
        (board, state)
    }

    #[test]
    fn compact_actions_can_all_be_reached() {
        let (mut board, state) = sample();
        for (w, h, cells) in [(320, 240, false), (32, 10, true), (80, 25, true)] {
            let layout = PlanLayout::new(w, h, cells, false);
            let mut seen = std::collections::BTreeSet::new();
            for page in 0..16 {
                board.actions_page = page;
                let v = board
                    .view(&state, layout, ("", 0), "", |_| "Idle".into())
                    .unwrap();
                let total: u16 = v.buttons.iter().map(|b| b.width(cells)).sum();
                let gaps = (v.buttons.len() as u16 - 1) * if cells { 1 } else { 8 };
                assert!(total + gaps <= layout.width - if cells { 1 } else { 20 });
                seen.extend(v.tools.iter().chain(&v.buttons).map(|b| b.action.clone()));
            }
            for action in [
                "details", "goals", "search", "import", "new", "launch", "chats", "edit",
                "priority", "done", "review", "remove", "suggest",
            ] {
                assert!(seen.contains(action), "Missing {action} at {w}");
            }
        }
    }

    #[test]
    fn plan_resizes_keep_actions_and_selection_in_bounds() {
        use crate::plan::{
            documents::{Document, Library},
            view::reader::{Desk, Edition, Page, Paper},
        };
        let (mut board, state) = sample();
        let mut library = Library::default();
        let crossing=Document::new("# Desktop continuity\n## Goal\nMove a project between displays without losing the live session.\n\nKeep the same terminal processes and the same draft when a display disconnects.\n## What we know\nSessions can outlive an individual window.\n## Milestones\n- Recover the window layout.\n- Verify reconnection under load.\n## Open decisions\nHow should a missing display be handled?\n## Evidence\nCapture a full disconnect and reconnect without sending input.","docs/desktop.md",None).unwrap();
        library
            .import(
                Document::new(
                    "# Creator onboarding\nA first session with a trusted project.",
                    "ROADMAP.md",
                    None,
                )
                .unwrap(),
            )
            .unwrap();
        let item = library.import(crossing.clone()).unwrap();
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("docs/plans")).unwrap();
        for (name, text) in [
            ("docs/desktop.md", crossing.markdown.as_str()),
            ("docs/release-plan.md", "# Rollout gates"),
            ("docs/onboarding.md", "# New user walkthrough"),
            ("plans.md", "# Desktop proposals"),
        ] {
            std::fs::write(root.path().join(name), text).unwrap();
        }
        let files = crate::plan::organizer::Browser::open(root.path(), "docs").unwrap();
        let organizer = crate::plan::organizer::Organizer::collect(
            root.path(),
            &library,
            vec!["docs/release-plan.md".into(), "plans.md".into()],
            0,
        );
        let docs = |page| {
            Mode::Documents(Box::new(Desk {
                page,
                ..Desk::new(library.clone())
            }))
        };
        for (mode, label) in [
            (
                Mode::Documents(Box::new(Desk::new(Library::default()))),
                "welcome",
            ),
            (docs(Page::Library), "library"),
            (docs(Page::Browse(files)), "browse"),
            (docs(Page::Organize(Box::new(organizer))), "organizer"),
            (
                docs(Page::Analyze(item, crate::categories::ChatKind::Codex)),
                "analysis",
            ),
            (
                docs(Page::Agent(None, crate::categories::ChatKind::Codex)),
                "planning",
            ),
            (
                docs(Page::Read(Box::new(Paper::new(
                    crossing.clone(),
                    Edition::Current(item),
                )))),
                "reading",
            ),
            (
                docs(Page::Read(Box::new(Paper::new(crossing, Edition::Import)))),
                "preview",
            ),
            (Mode::Tasks, "tasks"),
            (Mode::Goals, "goals"),
            (
                Mode::Launch(Launch {
                    tasks: vec![3, 2],
                    provider: crate::categories::ChatKind::Codex,
                    focus: String::new(),
                }),
                "launch",
            ),
        ] {
            board.mode = mode;
            for (w, h) in [
                (320, 240),
                (600, 400),
                (820, 520),
                (1200, 800),
                (1720, 1000),
            ] {
                let t = Appearance::load("playtronics").unwrap();
                let mut p = Pen::new(w, h, &t.term_bg).themed(&t);
                let v = board
                    .view(
                        &state,
                        board.layout(w, h, false),
                        ("Preserve live chats when moving between displays", 48),
                        "",
                        |_| "Working".into(),
                    )
                    .unwrap();
                assert!(v.rows.len() <= v.layout.capacity);
                assert!(v.detail.len() <= v.layout.lines);
                draw(&mut p, Layout::new(w, h, Space::Terminals), &t, &v);
                p.surface.validate().unwrap();
                let hit = |action: &str| p.surface.hits.iter().any(|h| h.action == action);
                assert!(hit("plan:close"));
                if v.total > 0 {
                    assert!(hit("plan:row:0"));
                }
                if label == "welcome" && w >= 600 {
                    assert!(hit("plan:agent") && hit("plan:import") && hit("plan:tasks"));
                }
                if label == "planning" && w >= 600 {
                    assert!(hit("plan:provider") && hit("plan:confirm"));
                }
                if w >= 820 && label == "tasks" {
                    assert!(hit("plan:launch") && hit("plan:mark:3") && hit("plan:jump:5"));
                }
                if let Some(dir) = std::env::var_os("STARFLUX_PLAN_IMAGES") {
                    let viewport = Viewport {
                        columns: w / 8,
                        rows: h / 16,
                        width: w.into(),
                        height: h.into(),
                        generation: 1,
                    };
                    let b = starcore::ratatui::buffer::Buffer::empty(
                        starcore::ratatui::layout::Rect::new(0, 0, viewport.columns, viewport.rows),
                    );
                    let mut scene = Scene::from_buffer(&b, viewport, 0);
                    scene.spans.clear();
                    scene.components.push(Component::Surface {
                        rect: Rect {
                            x: 0,
                            y: 0,
                            width: viewport.columns,
                            height: viewport.rows,
                        },
                        surface: p.surface,
                    });
                    let path = std::path::PathBuf::from(dir).join(format!("{label}-{w}.png"));
                    starcore::terminal_graphics::renderer::render_reference(&scene)
                        .unwrap()
                        .save(path)
                        .unwrap();
                }
            }
        }
    }

    #[test]
    fn dashboard_model_is_shared_across_presentations() {
        use crate::plan::{
            analysis::{self, Gap, Link, Proposal, Report, Severity},
            documents::{Document, Library},
            view::{
                dashboard::Dashboard,
                reader::{Desk, Page},
            },
        };
        let (mut board, state) = sample();
        let mut library = Library::default();
        let doc=Document::new("# Desktop release readiness\nKeep active projects connected across displays, updates and reboots.\n## Baseline\nRecord the reference installation.\n## Workspace\nVerify chat continuity.\n## Delivery\nPublish the new image.", "docs/release-plan.md",None).unwrap();
        let id = library.import(doc.clone()).unwrap();
        let hash = analysis::fingerprint(&doc);
        let tasks=board.plan.tasks.iter_mut().enumerate().map(|(n,t)|{
            t.goal=["Installation checks","Workspace continuity","Build and package","Workspace continuity","Display handoff","Guides and evidence","Release","Workspace continuity","Guides and evidence"][n].into();
            let key=format!("T{}",t.id);
            t.plan=Some(Link{id,key:key.clone(),line:3,document:hash.clone()});
            if t.brief.is_empty(){t.brief="Keep both terminal processes and the active selection. Acceptance criteria: A second view can attach after the window reopens.".into();}
            Proposal {key,milestone:t.goal.clone(),title:t.title.clone(),priority:t.priority,project:t.project.clone(),brief:t.brief.clone(),acceptance:"Verify in a clean profile and record the result.".into(),line:3,needs:t.needs.iter().map(|n|format!("T{n}")).collect(),hold:String::new()}
        }).collect();
        let report=Report{document:hash,complete:true,summary:"Ship a tested Playtronics desktop image. Preserve live sessions through display changes and make rollback predictable.".into(),
            recommendations:vec!["Verify the release image before expanding hardware coverage.".into(),"Run workspace and installation checks in parallel.".into(),"Capture evidence for each rollback test.".into()],
            gaps:vec![Gap{severity:Severity::High,finding:"Recovery after an interrupted update is unspecified".into(),recommendation:"Define a rollback target, interrupt a disposable upgrade and confirm both terminals can reattach.".into(),line:3},
                Gap{severity:Severity::Medium,finding:"No secondary display test owner".into(),recommendation:"Assign a second reviewer to validate monitor handoff.".into(),line:4}],
            tasks};
        library.get_mut(id).unwrap().analysis.accepted = Some(report);
        let queue = board.plan.clone();
        let mut web = crate::plan::web::Renderer::default();
        let t = Appearance::load("playtronics").unwrap();
        for (w, h, cells) in [
            (320, 240, false),
            (32, 12, true),
            (100, 40, true),
            (820, 540, false),
            (1200, 800, false),
            (1260, 2070, false),
            (1720, 1000, false),
        ] {
            for tab in 0..8 {
                let mut desk = Desk::new(library.clone());
                if tab >= 6 {
                    let e = desk.library.get_mut(id).unwrap();
                    let report = e.analysis.accepted.take();
                    if tab == 7 {
                        e.analysis.analyzing = true;
                        e.analysis.draft = report;
                    }
                    board.plan.tasks.clear();
                } else if board.plan.tasks.is_empty() {
                    board.plan = queue.clone();
                }
                desk.page = Page::Dashboard(Dashboard {
                    tab: if tab < 6 { tab } else { 0 },
                    ..Dashboard::new(id)
                });
                board.mode = Mode::Documents(Box::new(desk));
                board.cursor = usize::from(tab < 2);
                let v = board
                    .view(&state, board.layout(w, h, cells), ("", 0), "", |_| {
                        "Working".into()
                    })
                    .unwrap();
                if tab == 6 {
                    assert_eq!(v.counts, [0, 0, 0, 0, 0, 4]);
                    assert_eq!(v.dashboard.as_ref().unwrap().phase, "Awaiting analysis");
                } else if tab == 7 {
                    assert_eq!(v.progress, (0, 9));
                    assert_eq!(v.dashboard.as_ref().unwrap().phase, "Review analysis");
                    assert!(v.dashboard.as_ref().unwrap().suggested.is_empty());
                } else {
                    assert_eq!(v.counts, [6, 9, 2, 3, 1, 4]);
                    assert_eq!(v.progress, (2, 9));
                    assert_eq!(
                        v.dashboard.as_ref().unwrap().statuses.iter().sum::<usize>(),
                        9
                    );
                }
                if cells {
                    continue;
                }
                let mut p = Pen::new(w, h, &t.bg).themed(&t);
                draw(&mut p, Layout::new(w, h, Space::Terminals), &t, &v);
                p.surface.validate().unwrap();
                if std::env::var_os("STARFLUX_TEST_PLAN_HTML").is_some() && w >= 820 {
                    let viewport = Viewport {
                        columns: w / 8,
                        rows: h / 16,
                        width: w.into(),
                        height: h.into(),
                        generation: 1,
                    };
                    let mut hits = Vec::new();
                    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
                    let scene = loop {
                        let next = web.scene(&v, viewport, &t, &mut hits);
                        if let Some(s) = next
                            && web.status() == "html"
                        {
                            break s;
                        }
                        assert!(
                            web.status() == "rendering" && std::time::Instant::now() < end,
                            "{w}x{h} tab {tab}: {}",
                            web.status()
                        );
                        assert!(
                            hits.iter().all(|h| h.action == "plan:noop"),
                            "Obsolete controls during a dashboard change"
                        );
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    };
                    assert!(hits.iter().any(|h| h.action == "plan:filter:5"));
                    if tab == 1 || w == 1200 {
                        let image = starcore::terminal_graphics::renderer::render_reference(&scene)
                            .unwrap();
                        assert_eq!(image.dimensions(), (w.into(), h.into()));
                        let first = image.get_pixel(0, 0);
                        assert!(
                            image.pixels().filter(|p| *p != first).count() > usize::from(w) * 10,
                            "Empty dashboard"
                        );
                        if let Some(dir) = std::env::var_os("STARFLUX_PLAN_IMAGES") {
                            image
                                .save(
                                    std::path::PathBuf::from(dir)
                                        .join(format!("desktop-{w}-{tab}.png")),
                                )
                                .unwrap();
                        }
                    }
                }
                if let Some(dir) = std::env::var_os("STARFLUX_PLAN_IMAGES")
                    && w >= 820
                {
                    let path = std::path::PathBuf::from(dir).join(format!("board-{w}-{tab}.json"));
                    let bytes =
                        serde_json::to_vec(&serde_json::json!({"width":w,"height":h,"view":[v,t]}))
                            .unwrap();
                    std::fs::write(path, bytes).unwrap();
                }
            }
        }
    }
}
