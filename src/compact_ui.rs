use super::*;
impl Workspace {
    pub(super) fn compact_action(&mut self, action: &str) -> Result<bool> {
        let Some(command) = action.strip_prefix("workspace:") else {
            return Ok(false);
        };
        let item = |label: &str, action: &str| crate::shelf::MenuItem {
            label: label.into(),
            hint: String::new(),
            action: action.into(),
        };
        self.release();
        let (title, items) = match command {
            "projects" => {
                let mut items = self
                    .category_rows()
                    .iter()
                    .filter(|r| !r.id.starts_with("category-end:"))
                    .map(|r| {
                        item(
                            &r.name,
                            &if let Some(id) = r.id.strip_prefix("category:") {
                                format!("categories:details:{id}")
                            } else {
                                crate::categories::row_action(&r.id)
                            },
                        )
                    })
                    .collect::<Vec<_>>();
                // Keep standalone workspaces reachable in the explicit picker.
                // Only folders and named chats appear in the sidebar.
                for project in &self.projects {
                    if self.category_catalog.category(&project.workspace)
                        == crate::categories::UNASSIGNED
                    {
                        items.push(item(
                            project.label.as_ref().unwrap_or(&project.workspace),
                            &format!("project:{}", project.workspace),
                        ));
                    }
                }
                items.push(item("Project folders…", "categories:manage"));
                items.push(item("+ Open folder…", "project:new"));
                ("Projects", items)
            }
            "apps" => {
                ensure!(
                    self.app_view_available,
                    "App Space is unavailable in this presentation"
                );
                let mut items = self
                    .app_hosts
                    .iter()
                    .filter(|(_, h)| h.config.workspace == self.config.workspace)
                    .flat_map(|(key, h)| {
                        h.windows
                            .iter()
                            .map(move |w| item(&w.name, &format!("app:{key}:{}", w.id)))
                    })
                    .collect::<Vec<_>>();
                items.push(item("Launch app…", "launch-app"));
                ("App windows", items)
            }
            "tabs" => {
                let mut items = self
                    .state
                    .terminal_ids()
                    .into_iter()
                    .map(|id| {
                        item(
                            &format!(
                                "{}{}",
                                if id == self.state.selected() {
                                    "● "
                                } else {
                                    ""
                                },
                                self.terminal_label(id)
                            ),
                            &format!("terminal:{id}"),
                        )
                    })
                    .collect::<Vec<_>>();
                items.push(item("+ Terminal tab", "terminal:new"));
                ("Terminal tabs", items)
            }
            "project-menu" => {
                let at = if self.cells {
                    self.cell_menu_anchor()
                } else {
                    [8, 8]
                };
                self.open_context_menu(Some(&format!("project:{}", self.config.workspace)), at);
                return Ok(true);
            }
            "terminal-menu" => {
                let selected = self.state.selected();
                // In cells the menu opens at the focused pane's corner.
                let at = self
                    .cells
                    .then(|| {
                        self.cell_panes()
                            .into_iter()
                            .find(|(id, _)| *id == self.config.canonical_pane(selected))
                            .map(|(_, r)| [r.x, r.y])
                    })
                    .flatten()
                    .unwrap_or([8, 8]);
                self.open_context_menu(Some(&format!("terminal:{selected}")), at);
                return Ok(true);
            }
            "menu" => {
                let mut items = vec![
                    item("Projects…", "workspace:projects"),
                    item("Sessions…", "sessions:open"),
                    item("Attention inbox…", "attention:inbox"),
                    item("STAR/PORT…", "machines:list"),
                    item("Plugins…", "plugins:list"),
                    item("Current project…", "workspace:project-menu"),
                    item("Terminal tabs…", "workspace:tabs"),
                    item("Current terminal / recovery…", "workspace:terminal-menu"),
                    item("New terminal tab", "terminal:new"),
                    item("Split right", "terminal:split-right"),
                    item("Split down", "terminal:split-down"),
                    item("Zoom / restore pane", "terminal:zoom"),
                    item("Close split pane / keep terminal", "terminal:close-pane"),
                    item("Git status…", "git:details"),
                    item("Git worktrees…", "worktrees:list"),
                    item("Deliver a file…", "file:deliver"),
                    item("Project folders…", "categories:manage"),
                    item("Next theme", "theme:next"),
                ];
                if self.category_catalog.category(&self.config.workspace)
                    != crate::categories::UNASSIGNED
                {
                    items.insert(0, item("New chat…", "keyboard:new-chat"));
                }
                let available = if self.cells {
                    self.viewport.columns >= 60
                } else {
                    self.viewport.width >= 600
                };
                if available {
                    items.insert(
                        1,
                        item(
                            if !self.sidebar_visible() {
                                "Show sidebar"
                            } else {
                                "Hide sidebar"
                            },
                            "sidebar:toggle",
                        ),
                    );
                }
                if !self.cells {
                    items.extend([
                        item("Increase terminal font", "terminal:font:increase"),
                        item("Decrease terminal font", "terminal:font:decrease"),
                        item("Reset terminal font", "terminal:font:reset"),
                    ]);
                }
                if self.app_view_available {
                    items.extend([
                        item("App Space", "view:apps"),
                        item("App windows…", "workspace:apps"),
                        item("Terminal Space", "view:terminals"),
                        item("Launch app…", "launch-app"),
                        item("Audio / mute", "audio:toggle"),
                    ]);
                    if self.state.space == Space::Apps {
                        items.extend([
                            item("Tile apps", "apps:tile"),
                            item("Maximize app", "apps:maximize"),
                            item("Close app", "apps:close"),
                            item("Reconnect apps", "apps:reconnect"),
                        ]);
                    }
                }
                items.extend([
                    item("Keyboard shortcuts…", "keyboard:help"),
                    item("Refresh this view", "ui:refresh"),
                    item("Detach / keep sessions", "keyboard:detach"),
                ]);
                ("Workspace menu", items)
            }
            _ => anyhow::bail!("Unknown workspace menu"),
        };
        let mut items = items;
        let position = if self.cells {
            super::cells::fill_hints(&mut items, &self.keyboard.help());
            self.cell_menu_anchor()
        } else {
            [8, 8]
        };
        self.context_menu = Some(crate::shelf::ContextMenu {
            position,
            title: title.into(),
            subtitle: "↑ ↓ / PgUp PgDn · Enter · Esc".into(),
            items,
            selected: Some(0),
        });
        Ok(true)
    }
}
