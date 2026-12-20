//! Context menus: a short list for what was clicked, opened at the click
//! and kept on screen, in a square accent frame with the title on its top
//! edge, the highlighted row filled, and key hints right-aligned.
use super::*;
use crate::shelf::{ContextMenu, MenuItem};

/// Menus that hold a whole panel, drawn centred like dialogs.
fn panel(menu: &ContextMenu) -> bool {
    matches!(menu.title.as_str(), "Plugins")
}
pub(super) fn menu_rect(menu: &ContextMenu, v: Viewport) -> Rect {
    if panel(menu) {
        let width = v.columns.saturating_sub(4).clamp(1, 100);
        let height = v.rows.saturating_sub(4).max(1);
        return Rect {
            x: (v.columns - width) / 2,
            y: (v.rows - height) / 2,
            width,
            height,
        };
    }
    let label = menu
        .items
        .iter()
        .map(|i| width(&i.label))
        .max()
        .unwrap_or(0);
    let hint = menu.items.iter().map(|i| width(&i.hint)).max().unwrap_or(0);
    let w = (label + if hint > 0 { hint + 2 } else { 0 } + 4)
        .max(16)
        .max(width(&menu.title) + 6)
        .min(v.columns);
    let h = (menu.items.len() as u16).saturating_add(2).min(v.rows);
    Rect {
        x: menu.position[0].min(v.columns.saturating_sub(w)),
        y: menu.position[1].min(v.rows.saturating_sub(h)),
        width: w,
        height: h,
    }
}
/// The keyboard action a menu item performs, to show its binding.
fn key_action(action: &str) -> Option<&'static str> {
    let pane = action
        .strip_prefix("pane-target:")
        .and_then(|rest| rest.split_once(':'))
        .map(|(_, verb)| verb);
    Some(match pane {
        Some("split-right") => "split-right",
        Some("split-down") => "split-down",
        Some("zoom") => "zoom-pane",
        Some("swap-next") => "swap-pane",
        Some("copy-mode") => "copy-mode",
        Some("search-history") => "search-history",
        Some(_) => return None,
        None => match action {
            "terminal:new" => "new-tab",
            "terminal:split-right" => "split-right",
            "terminal:split-down" => "split-down",
            "terminal:zoom" => "zoom-pane",
            "terminal:close-pane" => "close-pane",
            "workspace:projects" => "project-picker",
            "workspace:tabs" => "tab-picker",
            "workspace:project-menu" => "project-menu",
            "workspace:terminal-menu" => "pane-menu",
            "plugins:list" => "plugins",
            "ui:refresh" => "refresh",
            "keyboard:detach" => "detach",
            "terminal:split" => "split",
            "project:new" => "new-project",
            "git:details" => "git",
            "attention:inbox" => "attention",
            "sessions:open" => "sessions",
            "machines:list" => "machines",
            "keyboard:help" => "help",
            _ if action.starts_with("rename-tab:") => "rename-tab",
            _ if action.starts_with("close-pane:") => "close-pane",
            _ if action.starts_with("split-existing:") => "split-existing",
            _ if action.starts_with("pane-edge:") => "move-pane-to-edge",
            _ if action.starts_with("worktrees:") => "worktrees",
            _ => return None,
        },
    })
}
/// What a terminal menu lists directly; the rest goes under `More…`.
fn primary(action: &str) -> bool {
    action.starts_with("rename-tab:")
        || action.starts_with("close-pane:")
        || action.starts_with("terminate-terminal:")
        || action.starts_with("restart-terminal:")
        || action == "agent-scroll:menu"
        || action == "terminal:new"
        || action.strip_prefix("pane-target:").is_some_and(|rest| {
            rest.ends_with(":split-right")
                || rest.ends_with(":split-down")
                || rest.ends_with(":zoom")
                || rest.ends_with(":swap-next")
                || rest.ends_with(":copy-mode")
        })
}
/// Fills in each item's key hint from the user's bindings.
pub(in crate::ui) fn fill_hints(items: &mut [MenuItem], help: &[(String, String, String)]) {
    for item in items {
        if item.hint.is_empty()
            && let Some(key) = key_action(&item.action)
            && let Some((_, hint, _)) = help.iter().find(|(_, _, a)| a == key)
        {
            item.hint = hint.clone();
        }
    }
}
/// Shortens a menu for cells: fills in key hints and moves a terminal
/// menu's less used items under a final `More…`.
pub(in crate::ui) fn short_menu(
    mut items: Vec<MenuItem>,
    help: &[(String, String, String)],
) -> (Vec<MenuItem>, Option<Vec<MenuItem>>) {
    fill_hints(&mut items, help);
    let terminal = items.iter().any(|i| i.action.starts_with("rename-tab:"));
    if !terminal || items.len() <= 10 {
        return (items, None);
    }
    let (mut main, more): (Vec<_>, Vec<_>) = items.into_iter().partition(|i| primary(&i.action));
    if more.is_empty() {
        return (main, None);
    }
    main.push(MenuItem {
        label: "More…".into(),
        hint: format!("{} more", more.len()),
        action: "menu:more".into(),
    });
    (main, Some(more))
}
impl Workspace {
    pub(super) fn draw_menu(&mut self, b: &mut Buffer) {
        let Some(menu) = self.context_menu.clone() else {
            return;
        };
        let t = self.appearance.clone();
        let r = menu_rect(&menu, self.viewport);
        let ground = Style::default().fg(color(&t.fg)).bg(color(&t.panel));
        fill(b, r, ground);
        frame(b, r, ground.fg(color(&t.accent)), &menu.title);
        if r.width > width(&menu.subtitle) + 6 && !menu.subtitle.is_empty() {
            let subtitle = format!(" {} ", menu.subtitle);
            put(
                b,
                r.x + r.width.saturating_sub(width(&subtitle) + 2),
                r.y + r.height - 1,
                width(&subtitle),
                &subtitle,
                ground.fg(color(&t.muted)),
            );
        }
        let capacity = usize::from(r.height.saturating_sub(2));
        let offset = menu.offset(capacity);
        for (row, (i, item)) in menu
            .items
            .iter()
            .enumerate()
            .skip(offset)
            .take(capacity)
            .enumerate()
        {
            let rect = Rect {
                x: r.x + 1,
                y: r.y + 1 + row as u16,
                width: r.width.saturating_sub(2),
                height: 1,
            };
            let inert = item.action == "menu:panel";
            let lit = menu.selected == Some(i) && !inert;
            let (label, hint) = if lit {
                let s = Style::default()
                    .fg(color(&t.panel))
                    .bg(color(&t.accent))
                    .add_modifier(Modifier::BOLD);
                (s, s)
            } else if inert {
                (ground.fg(color(&t.muted)), ground.fg(color(&t.muted)))
            } else {
                (ground, ground.fg(color(&t.muted)))
            };
            fill(b, rect, label);
            let hint_width = width(&item.hint).min(rect.width / 2);
            let room = rect
                .width
                .saturating_sub(2 + if hint_width > 0 { hint_width + 2 } else { 0 });
            put(b, rect.x + 1, rect.y, room, &item.label, label);
            if hint_width > 0 {
                put(
                    b,
                    rect.x + rect.width - 1 - hint_width,
                    rect.y,
                    hint_width,
                    &item.hint,
                    hint,
                );
            }
            self.cell_ui.controls.push(Control {
                action: format!("menu:item:{i}"),
                rect,
            });
        }
        let arrows = ground.fg(color(&t.accent));
        if offset > 0 {
            put(b, r.x + r.width - 3, r.y, 1, "▲", arrows);
        }
        if offset + capacity < menu.items.len() {
            // Left of the bottom edge, clear of the subtitle on the right.
            put(b, r.x + 2, r.y + r.height - 1, 1, "▼", arrows);
        }
    }
}
/// A square frame with its title set into the top edge.
pub(super) fn frame(b: &mut Buffer, r: Rect, style: Style, title: &str) {
    if r.width < 2 || r.height < 2 {
        return;
    }
    let (x1, y1) = (r.x + r.width - 1, r.y + r.height - 1);
    for x in r.x..=x1 {
        put(b, x, r.y, 1, "─", style);
        put(b, x, y1, 1, "─", style);
    }
    for y in r.y..=y1 {
        put(b, r.x, y, 1, "│", style);
        put(b, x1, y, 1, "│", style);
    }
    put(b, r.x, r.y, 1, "┌", style);
    put(b, x1, r.y, 1, "┐", style);
    put(b, r.x, y1, 1, "└", style);
    put(b, x1, y1, 1, "┘", style);
    if !title.is_empty() && r.width > 6 {
        put(
            b,
            r.x + 2,
            r.y,
            r.width - 4,
            &format!(" {title} "),
            style.add_modifier(Modifier::BOLD),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn menu(position: [u16; 2], items: usize) -> ContextMenu {
        ContextMenu {
            position,
            title: "Terminal".into(),
            subtitle: String::new(),
            items: (0..items)
                .map(|i| MenuItem {
                    label: format!("Item {i}"),
                    hint: if i == 0 {
                        "Ctrl+b %".into()
                    } else {
                        String::new()
                    },
                    action: format!("a:{i}"),
                })
                .collect(),
            selected: None,
        }
    }
    fn v() -> Viewport {
        Viewport {
            columns: 80,
            rows: 24,
            width: 720,
            height: 432,
            generation: 1,
        }
    }
    #[test]
    fn menu_opens_at_the_click() {
        let r = menu_rect(&menu([10, 5], 4), v());
        assert_eq!((r.x, r.y), (10, 5));
        assert_eq!(r.height, 6);
        // Label, two spaces, hint, and a frame and space either side.
        assert_eq!(r.width, 6 + 2 + 8 + 4);
    }
    #[test]
    fn menu_shifts_to_stay_on_screen() {
        let r = menu_rect(&menu([79, 23], 4), v());
        assert_eq!(r.x + r.width, 80);
        assert_eq!(r.y + r.height, 24);
        let tall = menu_rect(&menu([0, 10], 40), v());
        assert_eq!((tall.y, tall.height), (0, 24));
    }
    #[test]
    fn long_terminal_menus_keep_the_common_items() {
        let item = |label: &str, action: &str| MenuItem {
            label: label.into(),
            hint: String::new(),
            action: action.into(),
        };
        let items = vec![
            item("Rename tab…", "rename-tab:1"),
            item("Focus tab", "terminal:1"),
            item("Search terminal history", "pane-target:1:search-history"),
            item("Select / copy history", "pane-target:1:copy-mode"),
            item("View saved screen", "pane-target:1:saved-current"),
            item("Split right", "pane-target:1:split-right"),
            item("Split down", "pane-target:1:split-down"),
            item("Zoom pane", "pane-target:1:zoom"),
            item("Swap with next pane", "pane-target:1:swap-next"),
            item("New terminal tab", "terminal:new"),
            item("Agent status / conversation", "agent-status:1"),
        ];
        let help = vec![(
            "Split pane right".into(),
            "Ctrl+b %".into(),
            "split-right".into(),
        )];
        let (main, more) = short_menu(items, &help);
        let more = more.expect("overflow");
        assert_eq!(main.last().unwrap().action, "menu:more");
        assert_eq!(main.len(), 8);
        assert_eq!(more.len(), 4);
        assert_eq!(main[2].hint, "Ctrl+b %");
        assert!(more.iter().any(|i| i.action == "agent-status:1"));
        // Short menus stay whole.
        let (main, more) = short_menu(main[..3].to_vec(), &help);
        assert_eq!(main.len(), 3);
        assert!(more.is_none());
    }
}
