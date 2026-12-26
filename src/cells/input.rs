//! Keyboard and pointer input for the cell presentation.
use super::*;

impl Workspace {
    pub(super) fn cell_activate(&mut self, action: &str) -> Result<()> {
        match action {
            "cells:sidebar" => {
                if self.viewport.columns < 60 {
                    self.compact_action("workspace:menu")?;
                } else {
                    self.action("sidebar:toggle")?;
                }
            }
            "cells:tab-menu" => {
                let target = format!("terminal:{}", self.state.terminal);
                let anchor = self
                    .cell_ui
                    .controls
                    .iter()
                    .find(|c| c.action == target)
                    .map_or([0, 4], |c| [c.rect.x, c.rect.y + 1]);
                self.open_context_menu(Some(&target), anchor);
                if let Some(menu) = &mut self.context_menu {
                    menu.selected = Some(0);
                }
            }
            "cells:project-menu" => {
                let target = format!("project:{}", self.config.workspace);
                let anchor = self
                    .cell_ui
                    .controls
                    .iter()
                    .find(|c| c.action == target)
                    .map_or([0, 3], |c| [c.rect.x, c.rect.y + 1]);
                self.open_context_menu(Some(&target), anchor);
                if let Some(menu) = &mut self.context_menu {
                    menu.selected = Some(0);
                }
            }
            "cells:tabs:left" | "cells:tabs:right" => {
                let ids = self.state.terminal_ids();
                let index = ids
                    .iter()
                    .position(|id| *id == self.state.terminal)
                    .unwrap_or(0);
                let next = if action.ends_with("left") {
                    index.saturating_sub(1)
                } else {
                    (index + 1).min(ids.len().saturating_sub(1))
                };
                if let Some(id) = ids.get(next) {
                    self.action(&format!("terminal:{id}"))?;
                }
            }
            "cells:split:left" | "cells:split:right" => {
                let current = self
                    .state
                    .unzoomed_tree()
                    .map(|t| t.root_ratio())
                    .unwrap_or(self.state.split_ratio);
                let ratio = (current
                    + if action.ends_with("left") {
                        -0.05
                    } else {
                        0.05
                    })
                .clamp(0.1, 0.9);
                self.state.resize_pane(&[], (ratio * 10000.) as u16);
                self.save();
            }
            _ => self.action(action)?,
        }
        Ok(())
    }
    fn cell_reorder(&mut self, id: &str, gap: usize) -> Result<()> {
        self.category_drop(id, gap)
    }
    pub(in crate::ui) fn cells_input(&mut self, input: Input) -> Result<()> {
        let input_again = input.clone();
        match input {
            Input::Resize { viewport } => {
                self.viewport = viewport;
                self.cell_ui.hover = None;
                self.native_layout_key.clear();
            }
            Input::Notice { message } => {
                if let Some(action) = message.strip_prefix("action:") {
                    self.cell_activate(action)?;
                } else if message == "focus-canvas:terminals" && !self.cells_overlay() {
                    self.cell_ui.terminal_focus = true;
                } else if let Some(paths) = message.strip_prefix("drop:") {
                    self.deliver(self.state.selected(), serde_json::from_str(paths)?);
                }
            }
            Input::Osc72 { text } => self.drop_message(&text)?,
            Input::Paste { text } => {
                if let Some(modal) = &mut self.modal {
                    modal.fields[modal.selected].1.paste(&text);
                } else if self.cell_ui.terminal_focus && !self.cells_overlay() {
                    self.paste(text);
                }
            }
            Input::Key { code, modifiers } => {
                if self.modal.is_some() {
                    self.modal_key(code, modifiers)?;
                    return Ok(());
                }
                if self.context_menu.is_some() {
                    self.menu_key(&code)?;
                    return Ok(());
                }
                if self.git_open {
                    match code.as_str() {
                        "escape" => self.git_open = false,
                        "up" | "pageup" => {
                            self.git_scroll =
                                self.git_scroll
                                    .saturating_sub(if code == "up" { 1 } else { 10 })
                        }
                        "down" | "pagedown" => {
                            self.git_scroll = (self.git_scroll
                                + if code == "down" { 1 } else { 10 })
                            .min(self.cell_git_max_scroll())
                        }
                        "char:r" => self.refresh_git(true),
                        _ => {}
                    }
                    return Ok(());
                }
                if (code == "escape" && modifiers & 2 != 0)
                    || (matches!(code.as_str(), "f6" | "f:6")
                        && !self.keyboard.direct_disabled(&code, modifiers))
                {
                    self.cell_ui.terminal_focus = if code == "escape" {
                        false
                    } else {
                        !self.cell_ui.terminal_focus
                    };
                    self.release();
                    return Ok(());
                }
                if self.cell_ui.terminal_focus {
                    self.direct_input(EmbeddedKind::Key {
                        code,
                        modifiers,
                        phase: KeyPhase::Press,
                    });
                } else {
                    match code.as_str() {
                        "escape" => self.cell_ui.terminal_focus = true,
                        "tab" | "backtab" => {
                            let count = self.cell_ui.controls.len().max(1);
                            self.cell_ui.focus = if code == "backtab" || modifiers & 1 != 0 {
                                (self.cell_ui.focus + count - 1) % count
                            } else {
                                (self.cell_ui.focus + 1) % count
                            };
                        }
                        "enter" => {
                            if let Some(control) =
                                self.cell_ui.controls.get(self.cell_ui.focus).cloned()
                            {
                                self.cell_activate(&control.action)?;
                            }
                        }
                        "f2" | "f:2" => self.open_prompt(Prompt::RenameTab(self.state.terminal)),
                        "char:q" => self.quit = true,
                        "char:n" => self.action("terminal:new")?,
                        "char:p" | "char:+" => self.action("project:new")?,
                        "char:x" => self.action("project:close")?,
                        "char:g" => self.action("git:details")?,
                        "char:t" => self.cycle_theme()?,
                        "char:f" => self.action("file:deliver")?,
                        "char:[" | "char:]" => {
                            if let Some(i) = self
                                .projects
                                .iter()
                                .position(|p| p.workspace == self.config.workspace)
                            {
                                let next = if code == "char:[" {
                                    (i + self.projects.len() - 1) % self.projects.len()
                                } else {
                                    (i + 1) % self.projects.len()
                                };
                                self.switch_project(&self.projects[next].workspace.clone())?;
                            }
                        }
                        "left" | "right" if modifiers & 2 != 0 => {
                            self.cell_activate(if code == "left" {
                                "cells:split:left"
                            } else {
                                "cells:split:right"
                            })?;
                        }
                        "up" | "down" if modifiers & 2 != 0 => {
                            let id = self
                                .cell_ui
                                .controls
                                .get(self.cell_ui.focus)
                                .and_then(|c| c.action.strip_prefix("project:"))
                                .unwrap_or(&self.config.workspace)
                                .to_owned();
                            if let Some(index) =
                                self.category_rows().iter().position(|r| r.id == id)
                            {
                                self.cell_reorder(
                                    &id,
                                    if code == "up" {
                                        index.saturating_sub(1)
                                    } else {
                                        index + 2
                                    },
                                )?;
                            }
                        }
                        _ => {}
                    }
                }
            }
            Input::Pointer {
                action,
                button,
                x,
                y,
                modifiers,
                ..
            } => {
                let hit = self
                    .cell_ui
                    .controls
                    .iter()
                    .rfind(|c| contains(c.rect, x, y))
                    .cloned();
                self.cell_ui.hover = Some([x, y]);
                if let Some(menu) = &mut self.context_menu {
                    if action == "move" {
                        let selected = hit
                            .as_ref()
                            .and_then(|c| c.action.strip_prefix("menu:item:"))
                            .and_then(|n| n.parse().ok());
                        if selected.is_some() {
                            menu.selected = selected;
                        }
                    } else if action == "down" {
                        let outside = !contains(menu::menu_rect(menu, self.viewport), x, y);
                        if button == 0
                            && let Some(control) =
                                hit.filter(|c| c.action.starts_with("menu:item:"))
                        {
                            self.cell_activate(&control.action)?;
                        } else if outside {
                            self.context_menu = None;
                            // A right-click elsewhere opens that target's menu.
                            if button == 1 && !self.cells_overlay() {
                                self.cell_ui.controls.clear();
                                let _ = self.draw_cells(self.viewport);
                                return self.cells_input(input_again);
                            }
                        }
                    } else if action == "scroll_up" || action == "scroll_down" {
                        self.menu_key(if action == "scroll_up" {
                            "pageup"
                        } else {
                            "pagedown"
                        })?;
                    }
                    return Ok(());
                }
                let sidebar = self.cell_layout().sidebar;
                let (list_top, list_bottom) = sidebar::list_rows(self.viewport.rows);
                if action == "down"
                    && button == 1
                    && hit.is_none()
                    && sidebar.width > 0
                    && x + 1 < sidebar.width
                    && y >= list_top
                    && y < list_bottom
                {
                    self.open_context_menu(Some("categories:background"), [x, y]);
                    return Ok(());
                }
                if action == "down"
                    && let Some(control) = &hit
                {
                    if self.preview_pointer(&control.action, button)? {
                        return Ok(());
                    }
                    if button == 2 && self.middle_click_tab(&control.action)? {
                        return Ok(());
                    }
                    if button == 1 {
                        self.open_context_menu(Some(&control.action), [x, y]);
                    } else {
                        self.cell_ui.focus = self
                            .cell_ui
                            .controls
                            .iter()
                            .position(|c| c.action == control.action)
                            .unwrap_or(0);
                        self.cell_ui.terminal_focus = false;
                        self.cell_ui.drag_origin = Some([x, y]);
                        self.cell_ui.drag_project = control
                            .action
                            .strip_prefix("project:")
                            .map(str::to_owned)
                            .or_else(|| {
                                control
                                    .action
                                    .strip_prefix("categories:orchestrate:")
                                    .filter(|id| *id != crate::categories::UNASSIGNED)
                                    .map(|id| format!("category:{id}"))
                            });
                        if !self
                            .cell_ui
                            .drag_project
                            .as_ref()
                            .is_some_and(|id| id.starts_with("category:"))
                        {
                            self.cell_activate(&control.action)?;
                        }
                    }
                    return Ok(());
                }
                if action == "up"
                    && let Some(id) = self.cell_ui.drag_project.take()
                {
                    let moved =
                        self.cell_ui.drag_origin.take().is_some_and(|start| {
                            start[0].abs_diff(x) > 1 || start[1].abs_diff(y) > 0
                        });
                    if !moved {
                        if let Some(id) = id.strip_prefix("category:") {
                            self.category_action(&format!("categories:orchestrate:{id}"))?;
                        }
                        return Ok(());
                    }
                    if let Some(target) = hit.and_then(|c| {
                        c.action
                            .strip_prefix("project:")
                            .map(str::to_owned)
                            .or_else(|| {
                                c.action
                                    .strip_prefix("categories:orchestrate:")
                                    .map(|id| format!("category:{id}"))
                                    .or_else(|| {
                                        c.action
                                            .strip_prefix("categories:append:")
                                            .map(|id| format!("category-end:{id}"))
                                    })
                            })
                    }) && let Some(index) =
                        self.category_rows().iter().position(|r| r.id == target)
                    {
                        self.cell_reorder(&id, index)?;
                    } else {
                        let rows = self.category_rows();
                        let (_, bottom) = sidebar::list_rows(self.viewport.rows);
                        if x < self.cell_sidebar_width() && y >= self.cell_ui.list_end && y < bottom
                        {
                            self.category_drop(&id, rows.len())?;
                        }
                    }
                    return Ok(());
                }
                if self.cells_overlay() {
                    if self.modal.as_ref().is_some_and(|m| m.sessions.is_some())
                        && action.starts_with("scroll_")
                    {
                        self.choose_session_row(if action == "scroll_up" { -1 } else { 1 });
                    }
                    return Ok(());
                }
                if x < self.cell_sidebar_width() && action.starts_with("scroll_") {
                    self.action(if action == "scroll_up" {
                        "projects:scroll:up"
                    } else {
                        "projects:scroll:down"
                    })?;
                    return Ok(());
                }
                let panes = self.cell_panes();
                let pane = self.cell_pane_at(x, y);
                if self.pane_divider_input(
                    &action,
                    button,
                    [f64::from(x), f64::from(y)],
                    self.cell_pane_geometry(),
                ) {
                    return Ok(());
                }

                if action == "down"
                    && let Some(id) = pane
                {
                    // Shift+right-click reaches programs that read the mouse.
                    if button == 1 && modifiers & 1 == 0 {
                        self.open_context_menu(Some(&format!("terminal:{id}")), [x, y]);
                        return Ok(());
                    }
                    self.state.select_terminal(id);
                    self.cell_ui.pointer_pane = Some(id);
                    self.cell_ui.terminal_focus = true;
                }
                if let Some((id, rect)) = self
                    .cell_ui
                    .pointer_pane
                    .or(pane)
                    .and_then(|id| panes.iter().find(|(p, _)| *p == id))
                    .copied()
                {
                    let cell = [
                        (self.viewport.width / u32::from(self.viewport.columns.max(1))).max(1),
                        (self.viewport.height / u32::from(self.viewport.rows.max(1))).max(1),
                    ];
                    let (events, _) = self.text_gesture.route(crate::selection::Pointer {
                        action: action.clone(),
                        button,
                        position: [
                            f64::from(x.saturating_sub(rect.x) * cell[0] as u16),
                            f64::from(y.saturating_sub(rect.y) * cell[1] as u16),
                        ],
                        modifiers,
                    });
                    if let Some(terminal) =
                        self.terminals.get_mut(&(self.config.workspace.clone(), id))
                    {
                        for event in events {
                            terminal.pane_pointer(
                                self.scroll_speeds,
                                self.health
                                    .get(&(self.config.workspace.clone(), id))
                                    .and_then(|h| h["agent"].as_str()),
                                if event.action == "drag" {
                                    "move"
                                } else {
                                    &event.action
                                },
                                event.button,
                                event.position,
                                event.modifiers,
                            )?;
                        }
                    }
                }
                if action == "up" {
                    self.cell_ui.pointer_pane = None;
                }
            }
            Input::CancelPointer => {
                self.cell_ui.hover = None;
                self.release();
                self.cell_ui.pointer_pane = None;
                self.cell_ui.drag_project = None;
            }
            _ => {}
        }
        Ok(())
    }
}
