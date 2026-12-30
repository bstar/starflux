use super::*;
use crate::activity::Activity;
use crate::categories::{ChatKind, UNASSIGNED};

/// Only persistent, human-readable titles belong in the chat list. Terminals
/// imported from older workspaces can have a slot number saved as their label.
fn is_chat_name(name: &str) -> bool {
    let name = name.trim();
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    !name.is_empty()
        && !number(name)
        && !name.strip_prefix("Terminal ").is_some_and(number)
        && !matches!(name, "starflux-default" | "Resumed conversation")
        && !name
            .strip_prefix("direct-")
            .is_some_and(|id| id.len() == 8 && id.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn validate_chat_name(name: &str) -> Result<()> {
    project_state::validate_label(name)?;
    ensure!(is_chat_name(name), "Give this chat a descriptive name");
    Ok(())
}

fn chat_name(state: &ProjectState, pane: usize) -> Option<&str> {
    state
        .terminal_labels
        .get(&pane)
        .or_else(|| state.agent_labels.get(&pane))
        .map(|s| s.trim())
        .filter(|s| is_chat_name(s))
}

#[derive(Clone)]
pub(super) struct TabTitle {
    pub(super) original: String,
    pub(super) chat: bool,
    workspace: String,
    pane: usize,
    epoch: Option<String>,
}

impl TabTitle {
    pub(super) fn title(&self) -> &'static str {
        if !self.chat {
            "Rename terminal tab"
        } else if self.original.is_empty() {
            "Name this chat"
        } else {
            "Rename chat"
        }
    }
}

struct FolderTab<'a> {
    config: &'a Config,
    pane: usize,
    name: Option<&'a str>,
    active: bool,
}

impl FolderTab<'_> {
    /// The optional backing workspace is only an address for a retained PTY.
    fn target(&self, folder: &str) -> String {
        let key = &self.config.workspace;
        if key == folder {
            format!("{folder}:{}", self.pane)
        } else {
            format!("{folder}:{key}:{}", self.pane)
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct CategoryRow {
    pub portfolio_index: usize,
    pub id: String,
    pub name: String,
    pub detail: String,
    pub active: bool,
    activity: Activity,
}
fn session_detail(activity: &Activity) -> &'static str {
    if activity.failed > 0 {
        "Agent error"
    } else if activity.questions > 0 {
        "Waiting for input"
    } else if activity.waiting > 0 {
        "Approval requested"
    } else if activity.working > 0 {
        "Working"
    } else if activity.background > 0 {
        "Running in background"
    } else {
        ""
    }
}
fn item(label: impl Into<String>, action: impl Into<String>) -> crate::shelf::MenuItem {
    crate::shelf::MenuItem {
        label: label.into(),
        hint: String::new(),
        action: action.into(),
    }
}
impl Workspace {
    pub(super) fn reload_categories(&mut self) {
        self.category_projects = crate::project_state::catalog(&self.config);
        self.category_catalog = crate::folders::catalog(&self.category_projects);
        self.folder_counts.clear();
        for config in &self.category_projects {
            let id = &config.workspace;
            let owner = self.category_catalog.category(id);
            if owner == UNASSIGNED {
                continue;
            }
            if owner == id
                && let Ok(paths) = crate::folders::children(config)
            {
                self.folder_counts.insert(id.clone(), paths.len());
            }
            if *id != self.config.workspace
                && (owner == id || crate::folders::has_saved_model(config))
                && let Ok(state) = ProjectState::load_view(config, &self.controller_id)
            {
                self.states.insert(id.clone(), state);
            }
        }
    }

    /// Keep original terminal slots available for reconnecting to a live PTY.
    /// A project can never be a target for allocating another slot.
    pub(super) fn select_session_folder(&mut self) -> Result<()> {
        if let Some(folder) = crate::folders::owner(&self.config)
            && folder.workspace != self.config.workspace
        {
            self.reopen_project(folder)?;
        }
        crate::folders::require_owner(&self.config)
    }

    pub(super) fn session_folder(&self) -> &Config {
        let id = self.category_catalog.owner(&self.config.workspace);
        self.category_projects
            .iter()
            .find(|p| p.workspace == id)
            .unwrap_or(&self.config)
    }

    pub(super) fn sidebar_group(&self, project: &str) -> String {
        if project.starts_with("folder-")
            && let Some(id) = project.split(':').nth(1)
        {
            return id.into();
        }
        self.category_catalog.category(project).to_owned()
    }
    fn folder_tabs<'a>(&'a self, id: &'a str) -> impl Iterator<Item = FolderTab<'a>> {
        self.category_projects
            .iter()
            .filter(move |p| p.workspace == id)
            .chain(self.category_projects.iter().filter(move |p| {
                p.workspace != id && self.category_catalog.category(&p.workspace) == id
            }))
            .filter_map(move |config| {
                let current = config.workspace == self.config.workspace;
                let state = if current {
                    &self.state
                } else {
                    self.states.get(&config.workspace)?
                };
                Some((config, state, current))
            })
            .flat_map(|(config, state, current)| {
                // Plugin manifests supply their own labels for the tab strip.
                state
                    .terminal_ids()
                    .into_iter()
                    .filter(move |pane| !state.terminal_plugins.contains_key(pane))
                    .map(move |pane| FolderTab {
                        config,
                        pane,
                        name: chat_name(state, pane),
                        active: current && pane == state.selected(),
                    })
            })
    }

    pub(super) fn category_rows(&self) -> Vec<CategoryRow> {
        let mut rows = Vec::new();
        for (portfolio_index, group) in self.category_catalog.groups.iter().enumerate() {
            let id = &group.id;
            if self.navigation.closed_projects.contains(id) {
                continue;
            }
            let selected = self.category_catalog.category(&self.config.workspace) == id;
            let collapsed = self.navigation.collapsed_categories.contains(id);
            let mut working = 0;
            let mut attention = 0;
            let mut chats = Vec::new();
            for tab in self.folder_tabs(id) {
                let Some(name) = tab.name else { continue };
                let key = (
                    tab.config.workspace.clone(),
                    tab.config.canonical_pane(tab.pane),
                );
                let mut activity = Activity::default();
                if let Some(health) = self.health.get(&key) {
                    activity.observe_terminal(health);
                }
                working += activity.working;
                attention += activity.waiting + activity.failed;
                chats.push(CategoryRow {
                    portfolio_index,
                    id: format!("folder-tab:{}", tab.target(id)),
                    name: name.into(),
                    active: tab.active,
                    detail: session_detail(&activity).into(),
                    activity,
                });
            }
            rows.push(CategoryRow {
                portfolio_index,
                id: format!("category:{id}"),
                name: format!(
                    "{} {} ({}){}",
                    if collapsed { "▸" } else { "▾" },
                    group.name,
                    chats.len(),
                    if selected { " ●" } else { "" }
                ),
                detail: if working + attention > 0 {
                    format!("{working} working · {attention} need attention")
                } else {
                    String::new()
                },
                activity: Activity {
                    failed: attention,
                    working,
                    ..Default::default()
                },
                ..Default::default()
            });
            if !collapsed {
                rows.push(CategoryRow {
                    portfolio_index,
                    id: format!("folder-new:{id}"),
                    name: "+ New chat".into(),
                    ..Default::default()
                });
                rows.append(&mut chats);
            }
            rows.push(CategoryRow {
                portfolio_index,
                id: format!("category-end:{id}"),
                ..Default::default()
            });
        }
        rows
    }

    /// Decide once at layout time. The frame timer should neither rebuild
    /// the list nor animate a hidden terminal.
    pub(super) fn set_sidebar_page(&mut self, rows: &[CategoryRow], page: usize) {
        self.project_page_size = page;
        self.animated_chat_visible = rows.iter().skip(self.project_offset).take(page).any(|row| {
            row.id.starts_with("folder-tab:")
                && (row.activity.working > 0 || row.activity.background > 0)
        });
    }

    pub(super) fn chat_hint(&self) -> Option<&'static str> {
        if self.category_catalog.category(&self.config.workspace) == UNASSIGNED
            || self
                .state
                .terminal_plugins
                .contains_key(&self.state.selected())
        {
            return None;
        }
        Some(if chat_name(&self.state, self.state.selected()).is_some() {
            "Rename chat"
        } else {
            "Name current chat"
        })
    }

    pub(super) fn project_grid(&self) -> Option<crate::categories::ProjectGrid> {
        let modal = self.modal.as_ref()?;
        let Prompt::Projects(browser) = &modal.kind else {
            return None;
        };
        let query = &modal.fields[0].1;
        let (width, height) = if self.cells {
            (self.viewport.columns, self.viewport.rows)
        } else {
            (self.viewport.width as u16, self.viewport.height as u16)
        };
        Some(browser.grid(query.text(), query.cursor(), width, height, self.cells))
    }

    pub(super) fn navigate_projects(&mut self, key: &str) -> bool {
        let Some(grid) = self.project_grid() else {
            return false;
        };
        let Some(next) = grid.navigate(key) else {
            return false;
        };
        if let Some(Prompt::Projects(browser)) = self.modal.as_mut().map(|m| &mut m.kind) {
            browser.selected = next;
        }
        true
    }

    pub(super) fn new_chat(&mut self, id: &str, provider: ChatKind, name: &str) -> Result<()> {
        validate_chat_name(name)?;
        let config = self
            .category_projects
            .iter()
            .find(|p| p.workspace == id)
            .context("Folder no longer available")?
            .clone();
        crate::folders::require_owner(&config)?;
        ensure!(
            !crate::portfolio_agent::locked(id),
            "Folder is still in use by an older worker"
        );
        let root = crate::folders::root(&config).context("Choose a folder")?;
        crate::folders::refresh(&config)?;
        let command = if provider == ChatKind::Terminal {
            None
        } else {
            Some(crate::folders::agent_command(
                provider.id(),
                &root,
                &crate::plugin_panes::launcher()?,
            )?)
        };
        self.reopen_project(config)?;
        ensure!(self.config.workspace == id, "Folder changed");
        let _guard = crate::project_sync::transaction(&self.config)?;
        self.sync_project()?;
        let mut state = self.state.clone();
        let pane = state.add_terminal()?;
        state.terminal_labels.insert(pane, name.into());
        if let Some(command) = command {
            state.terminal_commands.insert(pane, command);
            state.terminal_launch_pending.push(pane);
        }
        self.commit_chats(id, state)
    }

    pub(super) fn commit_chats(&mut self, id: &str, state: ProjectState) -> Result<()> {
        // Commit the names with the slots, before any process can launch.
        state.save(&self.config)?;
        self.release();
        self.state = state;
        if self.navigation.collapsed_categories.remove(id)
            && let Err(err) = self
                .navigation
                .save_portfolios(&self.config, &self.navigation_scope)
        {
            self.note(format!("Could not save folder expansion · {err}"));
        }
        self.ensure_sessions();
        self.layout();
        self.save();
        Ok(())
    }

    pub(super) fn prompt_tab_title(&mut self, key: &str, pane: usize) -> Result<()> {
        let state = if key == self.config.workspace {
            &self.state
        } else {
            self.states
                .get(key)
                .context("Session no longer available")?
        };
        ensure!(state.terminal_ids().contains(&pane), "Session ended");
        let chat = self.category_catalog.category(key) != UNASSIGNED
            && !state.terminal_plugins.contains_key(&pane);
        let original = if chat {
            chat_name(state, pane).unwrap_or_default().to_owned()
        } else {
            self.terminal_label(pane)
        };
        self.open_prompt(Prompt::RenameTab(TabTitle {
            original,
            chat,
            workspace: key.into(),
            pane,
            epoch: state.terminal_epochs.get(&pane).cloned(),
        }));
        Ok(())
    }

    /// A rename may target a background chat. Never switch the active view
    /// or apply a delayed dialog to a newly reused terminal slot.
    pub(super) fn rename_tab(&mut self, tab: &TabTitle, name: &str) -> Result<()> {
        if tab.chat {
            validate_chat_name(name)?;
        } else {
            project_state::validate_label(name)?;
        }
        let config = self
            .category_projects
            .iter()
            .find(|p| p.workspace == tab.workspace)
            .context("Session no longer available")?;
        let _guard = crate::project_sync::transaction(config)?;
        let mut state = ProjectState::load(config)?;
        ensure!(
            state.terminal_ids().contains(&tab.pane)
                && state.terminal_epochs.get(&tab.pane) == tab.epoch.as_ref(),
            "Session changed"
        );
        state.terminal_labels.insert(tab.pane, name.into());
        state.save(config)?;
        if tab.workspace == self.config.workspace {
            self.sync_project()?;
        } else if let Some(view) = self.states.get_mut(&tab.workspace) {
            view.sync_shared(config)?;
        }
        self.note(
            if tab.chat {
                "Chat named"
            } else {
                "Tab renamed / session retained"
            }
            .into(),
        );
        Ok(())
    }

    fn category_menu(&mut self, title: &str, items: Vec<crate::shelf::MenuItem>) {
        self.release();

        self.context_menu = Some(crate::shelf::ContextMenu {
            position: [12, 12],
            title: title.into(),
            subtitle: String::new(),
            items,
            selected: Some(0),
        });
    }
    pub(super) fn category_action(&mut self, action: &str) -> Result<bool> {
        let Some(command) = action.strip_prefix("categories:") else {
            return Ok(false);
        };
        if matches!(command, "manage" | "global") {
            let mut items = vec![
                item("Open folder…", "project:new"),
                item("EVE preview…", "preview:open"),
                item("Expand all", "categories:expand-all"),
                item("Collapse all", "categories:collapse-all"),
            ];
            for g in &self.category_catalog.groups {
                items.push(item(&g.name, format!("categories:details:{}", g.id)))
            }
            for p in &self.category_projects {
                if self.navigation.closed_projects.contains(&p.workspace)
                    && self.category_catalog.owner(&p.workspace) == p.workspace
                {
                    items.push(item(
                        format!("Reopen {}", p.label.as_ref().unwrap_or(&p.workspace)),
                        format!("categories:open:{}", p.workspace),
                    ))
                }
            }
            if self
                .projects
                .iter()
                .any(|p| self.category_catalog.category(&p.workspace) == UNASSIGNED)
            {
                items.push(item("Other sessions…", "workspace:projects"));
            }
            self.category_menu("Folders", items);
            return Ok(true);
        }
        if matches!(command, "expand-all" | "collapse-all") {
            self.navigation.collapsed_categories.clear();
            if command == "collapse-all" {
                self.navigation
                    .collapsed_categories
                    .extend(self.category_catalog.groups.iter().map(|g| g.id.clone()));
            }
            self.navigation
                .save_portfolios(&self.config, &self.navigation_scope)?;
            self.project_offset = 0;
            return Ok(true);
        }
        if let Some(id) = command.strip_prefix("toggle:") {
            if !self.navigation.collapsed_categories.remove(id) {
                self.navigation.collapsed_categories.insert(id.into());
            }
            self.navigation
                .save_portfolios(&self.config, &self.navigation_scope)?;
            self.project_offset = self.project_offset.min(
                self.category_rows()
                    .len()
                    .saturating_sub(self.project_page_size.max(1)),
            );
            return Ok(true);
        }
        if command == "background" {
            return Ok(true);
        }
        let Some((mode, rest)) = command.split_once(':') else {
            return Ok(true);
        };
        let (id, arg) = rest.split_once(':').unwrap_or((rest, ""));
        let config = self
            .category_projects
            .iter()
            .find(|p| p.workspace == id)
            .context("Folder no longer available")?
            .clone();
        if mode == "open" {
            let config = crate::folders::owner(&config).unwrap_or(config);
            self.reopen_project(config)?;
            self.set_space(Space::Agent);
            return Ok(true);
        }
        ensure!(self.category_catalog.category(id) == id, "Choose a folder");
        let root = crate::folders::root(&config).context("Folder unavailable")?;
        match mode {
            "folder-plan" | "folder-tasks" => self.open_plan(&config, mode == "folder-tasks")?,
            "folder-list" | "rescan" => {
                crate::folders::refresh(&config)?;
                let paths = crate::folders::children(&config)?;
                self.folder_counts.insert(id.into(), paths.len());
                let folder = self
                    .category_catalog
                    .groups
                    .iter()
                    .find(|g| g.id == id)
                    .context("Folder unavailable")?
                    .name
                    .clone();
                self.open_prompt(Prompt::Projects(crate::categories::Browser {
                    folder,
                    root,
                    paths,
                    selected: 0,
                }));
            }
            "details" => {
                let mut items = vec![
                    item("New chat…", format!("categories:folder-new:{id}")),
                    item("Plans…", format!("categories:folder-plan:{id}")),
                    item("Tasks…", format!("categories:folder-tasks:{id}")),
                ];
                if let Some(tab) = self.folder_tabs(id).find(|t| t.active) {
                    items.push(item(
                        if tab.name.is_some() {
                            "Rename current chat…"
                        } else {
                            "Name current chat…"
                        },
                        format!("categories:folder-rename:{}", tab.target(id)),
                    ));
                }
                let unnamed = self.folder_tabs(id).filter(|t| t.name.is_none()).count();
                if unnamed > 0 {
                    items.push(item(
                        format!("Other terminals ({unnamed})…"),
                        format!("categories:folder-terminals:{id}"),
                    ));
                }
                let count = self.folder_counts.get(id).copied().unwrap_or_default();
                items.extend([
                    item(
                        format!("Browse projects ({count})…"),
                        format!("categories:folder-list:{id}"),
                    ),
                    item("Resume folder", format!("categories:open:{id}")),
                    item("Hide folder", format!("close-project:{id}")),
                    item("Open folder…", "project:new"),
                ]);
                self.category_menu("Folder chats", items);
                if let Some(menu) = &mut self.context_menu {
                    menu.subtitle = root.display().to_string();
                }
            }
            "folder-terminals" => {
                let items = self
                    .folder_tabs(id)
                    .filter(|t| t.name.is_none())
                    .map(|tab| {
                        let location = tab
                            .config
                            .directory
                            .as_deref()
                            .and_then(|dir| std::path::Path::new(dir).strip_prefix(&root).ok())
                            .and_then(|path| path.to_str())
                            .filter(|s| !s.is_empty())
                            .or(tab.config.label.as_deref())
                            .unwrap_or("Folder");
                        let prefix = if tab.active { "● " } else { "" };
                        item(
                            format!("{prefix}{location} · Terminal {}", tab.pane + 1),
                            format!("categories:folder-tab:{}", tab.target(id)),
                        )
                    })
                    .collect::<Vec<_>>();
                ensure!(!items.is_empty(), "All terminals are named");
                self.category_menu("Other terminals", items);
                if let Some(menu) = &mut self.context_menu {
                    menu.subtitle = "Open a terminal, then Ctrl+B, r to name it".into();
                }
            }
            "folder-new" | "folder-codex" | "folder-claude" => {
                self.open_prompt(Prompt::NewChat {
                    folder: id.into(),
                    provider: if mode == "folder-claude" {
                        ChatKind::Claude
                    } else {
                        ChatKind::Codex
                    },
                });
            }
            "folder-menu" => {
                self.category_menu(
                    "Chat",
                    vec![
                        item("Open chat", format!("categories:folder-tab:{rest}")),
                        item("Rename chat…", format!("categories:folder-rename:{rest}")),
                        item("Browse projects…", format!("categories:folder-list:{id}")),
                    ],
                );
            }
            "folder-tab" | "folder-rename" => {
                let (key, pane) = arg.split_once(':').unwrap_or((id, arg));
                let pane: usize = pane.parse()?;
                ensure!(self.category_catalog.category(key) == id, "Session moved");
                let backing = self
                    .category_projects
                    .iter()
                    .find(|p| p.workspace == key)
                    .context("Session no longer available")?
                    .clone();
                ensure!(
                    key == id || crate::folders::has_saved_model(&backing),
                    "Session ended"
                );
                ensure!(
                    ProjectState::load(&backing)?.terminal_ids().contains(&pane),
                    "Session ended"
                );
                if mode == "folder-rename" {
                    self.prompt_tab_title(key, pane)?;
                } else {
                    self.reopen_project(backing)?;
                    self.action(&format!("terminal:{pane}"))?;
                }
            }
            _ => {}
        }
        Ok(true)
    }
}

impl CategoryRow {
    pub(super) fn tab(&self) -> crate::shelf::ProjectTab<'_> {
        let a = &self.activity;
        crate::shelf::ProjectTab {
            active: self.active,
            portfolio_index: self.portfolio_index,
            failed: a.failed,
            id: &self.id,
            name: &self.name,
            host: &self.detail,
            portfolio_locked: false,
            working: a.working,
            waiting: a.waiting,
            running: a.running,
            questions: a.questions,
            background: a.background,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_persisted_descriptive_names_become_chats() {
        let mut state = ProjectState::default();
        assert_eq!(chat_name(&state, 0), None);
        for placeholder in [
            "",
            "  ",
            "1",
            "Terminal 1",
            "direct-3d0531c2",
            "starflux-default",
            "Resumed conversation",
        ] {
            state.terminal_labels.insert(0, placeholder.to_string());
            assert_eq!(chat_name(&state, 0), None, "{placeholder:?}");
            assert!(validate_chat_name(placeholder).is_err());
        }
        for name in [
            "Native Thread First",
            "Review #1",
            "修复登录",
            "Terminal UI",
            "direct-rendering",
        ] {
            validate_chat_name(name).unwrap();
            state.terminal_labels.insert(0, name.into());
            assert_eq!(chat_name(&state, 0), Some(name));
        }
        state.terminal_labels.clear();
        state.agent_labels.insert(0, "Legacy task".into());
        assert_eq!(chat_name(&state, 0), Some("Legacy task"));
        assert!(validate_chat_name(&"x".repeat(65)).is_err());
        assert!(validate_chat_name("two\nlines").is_err());
    }

    #[test]
    fn each_session_shows_its_own_activity_independent_of_selection() {
        fn session(state: &str, active: bool) -> CategoryRow {
            let mut activity = Activity::default();
            activity.observe_terminal(&json!({"agent":"codex","alive":true,"state":state}));
            CategoryRow {
                id: "folder-tab:team:0".into(),
                detail: session_detail(&activity).into(),
                active,
                activity,
                ..Default::default()
            }
        }
        let first = session("working", false);
        let second = session("waiting_for_approval", true);
        assert_eq!(first.detail, "Working");
        assert_eq!(second.detail, "Approval requested");
        assert!(!first.tab().active && second.tab().active);
        assert_eq!((first.tab().working, first.tab().waiting), (1, 0));
        assert_eq!((second.tab().working, second.tab().waiting), (0, 1));
        assert_eq!(session("needs_input", false).detail, "Waiting for input");
        assert_eq!(session("backend_unavailable", true).detail, "Agent error");
        let mut shell = Activity::default();
        shell.observe_terminal(&json!({"alive":true,"state":"working"}));
        assert_eq!(session_detail(&shell), "");
    }
}
