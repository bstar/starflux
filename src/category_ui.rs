use super::*;
use crate::categories::{Catalog, UNASSIGNED};
#[derive(Clone)]
pub(super) struct CategoryRow {
    pub portfolio_index: usize,
    pub id: String,
    pub name: String,
    pub detail: String,
    pub attention: usize,
    pub working: usize,
    pub project: Option<Config>,
}
fn item(label: impl Into<String>, action: impl Into<String>) -> crate::shelf::MenuItem {
    crate::shelf::MenuItem {
        label: label.into(),
        hint: String::new(),
        action: action.into(),
    }
}
impl Workspace {
    /// Put a project being added or reopened into the portfolio the user
    /// named, creating it if needed. Empty leaves its portfolio as it is:
    /// Unassigned for a new project.
    pub(super) fn assign_portfolio(&mut self, project: &str, name: &str) -> Result<()> {
        if name.trim().is_empty() {
            return Ok(());
        }
        self.category_catalog = Catalog::edit(&self.config, self.category_catalog.revision, |c| {
            c.assign_named(project, name)
        })?;
        self.reload_categories();
        Ok(())
    }
    pub(super) fn category_drop(&mut self, source: &str, gap: usize) -> Result<()> {
        let rows = self.category_rows();
        let target = rows.get(gap);
        // Dropping on a temporary team must never edit its underlying portfolios.
        let team_row = |id: &str| {
            id.starts_with("category:team-")
                || id.starts_with("category-end:team-")
                || self.management.team_owner(id).is_some()
        };
        if team_row(source) || target.is_some_and(|r| team_row(&r.id)) {
            self.note("Use Manage projects to change this team".into());
            return Ok(());
        }
        if target.is_some_and(|r| r.id == source) {
            return Ok(());
        }
        let target_category = target
            .or_else(|| rows.last())
            .map(|r| {
                r.id.strip_prefix("category:")
                    .or_else(|| r.id.strip_prefix("category-end:"))
                    .unwrap_or_else(|| self.category_catalog.category(&r.id))
            })
            .unwrap_or(UNASSIGNED)
            .to_owned();
        if let Some(id) = source.strip_prefix("category:") {
            if id == target_category {
                return Ok(());
            }
            self.category_catalog =
                Catalog::edit(&self.config, self.category_catalog.revision, |c| {
                    let from = c
                        .groups
                        .iter()
                        .position(|g| g.id == id)
                        .context("Portfolio disappeared")?;
                    let group = c.groups.remove(from);
                    let to = c
                        .groups
                        .iter()
                        .position(|g| g.id == target_category)
                        .unwrap_or(c.groups.len());
                    c.groups.insert(to, group);
                    Ok(())
                })?;
        } else {
            self.category_catalog = Catalog::move_project(
                &self.config,
                self.category_catalog.revision,
                source,
                &target_category,
                target
                    .filter(|r| r.project.is_some())
                    .map(|r| r.id.as_str()),
            )?;
        }
        self.reload_categories();
        self.navigation.load_session_order(&self.config)?;
        self.navigation.sort(&mut self.projects);
        Ok(())
    }
    pub(super) fn reload_categories(&mut self) {
        if let Ok(c) = Catalog::load(&self.config) {
            self.category_catalog = c;
        }
        self.category_projects = crate::project_state::catalog(&self.config);
        self.management = crate::management::Board::load(&self.config, &self.category_projects)
            .unwrap_or_else(|error| {
                self.note(format!("Project management: {error:#}"));
                Default::default()
            });
    }
    pub(super) fn sidebar_group(&self, project: &str) -> String {
        self.management.team_owner(project).map_or_else(
            || self.category_catalog.category(project).to_owned(),
            |owner| format!("team-{owner}"),
        )
    }

    fn sidebar_groups(&self) -> Vec<crate::categories::Group> {
        let mut groups = Vec::new();
        if !self.management.assignments.is_empty() {
            for p in &self.category_projects {
                if self.management.members(&p.workspace).next().is_some() {
                    groups.push(crate::categories::Group {
                        id: format!("team-{}", p.workspace),
                        name: format!("{} team", crate::management::label(p)),
                    });
                }
            }
        }
        groups.extend(self.category_catalog.all());
        groups
    }

    pub(super) fn category_rows(&self) -> Vec<CategoryRow> {
        let mut rows = Vec::new();
        let groups = self.sidebar_groups();
        let teams = groups.len() - self.category_catalog.groups.len() - 1;
        for (index, group) in groups.into_iter().enumerate() {
            let owner = group.id.strip_prefix("team-");
            let portfolio_index = if owner.is_some() {
                self.category_catalog.groups.len() + 1 + index
            } else {
                index - teams
            };
            let belongs = |id: &str| match self.management.team_owner(id) {
                Some(manager) => owner == Some(manager),
                None => self.category_catalog.category(id) == group.id,
            };
            let projects = self
                .category_projects
                .iter()
                .filter(|p| belongs(&p.workspace))
                .collect::<Vec<_>>();
            let hidden = projects
                .iter()
                .filter(|p| self.navigation.closed_projects.contains(&p.workspace))
                .count();
            let mut working = 0;
            let mut attention = 0;
            let mut unknown = 0;
            for p in &projects {
                let a = self.project_activity(p);
                working += usize::from(a.working > 0);
                attention += usize::from(a.waiting > 0 || a.failed > 0);
                unknown += usize::from(
                    !a.available
                        || a.unknown > 0
                        || self.activity_at.elapsed() > Duration::from_secs(8),
                );
            }
            let detail = if projects.is_empty() {
                "No projects".into()
            } else {
                if working == 0 && attention == 0 && unknown == 0 {
                    "Idle".into()
                } else {
                    format!("{working} working · {attention} attention · {unknown} unknown")
                }
            };
            let collapsed = self.navigation.collapsed_categories.contains(&group.id);
            rows.push(CategoryRow {
                portfolio_index,
                id: format!("category:{}", group.id),
                name: format!(
                    "{} {} ({}{}){}",
                    if collapsed { "▸" } else { "▾" },
                    group.name,
                    projects.len(),
                    if hidden > 0 {
                        format!(" · {hidden} hidden")
                    } else {
                        String::new()
                    },
                    if belongs(&self.config.workspace) {
                        " ●"
                    } else {
                        ""
                    }
                ),
                detail,
                attention,
                working,
                project: None,
            });
            if !collapsed {
                let leader = owner.and_then(|id| self.projects.iter().find(|p| p.workspace == id));
                for p in leader.into_iter().chain(
                    self.projects
                        .iter()
                        .filter(|p| Some(p.workspace.as_str()) != owner),
                ) {
                    if belongs(&p.workspace) {
                        rows.push(CategoryRow {
                            portfolio_index,
                            id: p.workspace.clone(),
                            name: p.label.clone().unwrap_or(p.workspace.clone()),
                            detail: p.host.clone().unwrap_or("local".into()),
                            attention: 0,
                            working: 0,
                            project: Some(p.clone()),
                        });
                    }
                }
            }
            rows.push(CategoryRow {
                portfolio_index,
                id: format!("category-end:{}", group.id),
                name: String::new(),
                detail: String::new(),
                attention: 0,
                working: 0,
                project: None,
            });
        }
        rows
    }
    fn category_menu(&mut self, title: &str, items: Vec<crate::shelf::MenuItem>) {
        self.release();
        self.category_menu_revision = self.category_catalog.revision;
        self.context_menu = Some(crate::shelf::ContextMenu {
            position: [12, 12],
            title: title.into(),
            subtitle: "Session portfolios · manual order".into(),
            items,
            selected: Some(0),
        });
    }
    /// Opens a Claude Code or Codex terminal tab in the open project that
    /// can work in every project of the portfolio.
    fn open_portfolio_agent(&mut self, cli: crate::portfolio_agent::Cli, id: &str) -> Result<()> {
        let name = self
            .category_catalog
            .all()
            .into_iter()
            .find(|g| g.id == id)
            .map(|g| g.name)
            .context("Portfolio is unavailable")?;
        let members: Vec<_> = crate::project_state::catalog(&self.config)
            .into_iter()
            .filter(|p| self.category_catalog.category(&p.workspace) == id)
            .collect();
        ensure!(!members.is_empty(), "{name} has no projects yet");
        let argv = crate::portfolio_agent::prepare(cli, id, &name, &members)?;
        let _lock = crate::project_sync::transaction(&self.config)?;
        self.sync_project()?;
        let mut state = self.state.clone();
        let tab = state.add_terminal()?;
        ensure!(
            !self.config.remote(tab),
            "The portfolio agent runs on this computer; open a local project first"
        );
        state.terminal_commands.insert(tab, shell_words::join(argv));
        state.terminal_launch_pending.push(tab);
        state.terminal_labels.insert(tab, format!("{name} agent"));
        state.save(&self.config)?;
        drop(_lock);
        self.context_menu = None;
        self.release();
        self.state = state;
        self.ensure_sessions();
        self.layout();
        self.save();
        self.note(format!(
            "{name} portfolio agent ({}) opened in a new tab",
            cli.name()
        ));
        Ok(())
    }
    pub(super) fn category_action(&mut self, action: &str) -> Result<bool> {
        let Some(command) = action.strip_prefix("categories:") else {
            return Ok(false);
        };
        let expected = if self.context_menu.as_ref().is_some_and(|m| {
            matches!(
                m.title.as_str(),
                "Portfolios" | "Portfolio projects" | "Move project to portfolio"
            )
        }) {
            self.category_menu_revision
        } else {
            self.category_catalog.revision
        };
        if command == "global" {
            self.category_menu(
                "Sidebar options",
                vec![
                    item("Create portfolio…", "categories:new"),
                    item("Add project…", "project:new"),
                    item("Manage portfolios…", "categories:manage"),
                    item("Expand all portfolios", "categories:expand-all"),
                    item("Collapse all portfolios", "categories:collapse-all"),
                ],
            );
            return Ok(true);
        }
        if matches!(command, "expand-all" | "collapse-all") {
            if command == "expand-all" {
                self.navigation.collapsed_categories.clear();
            } else {
                self.navigation
                    .collapsed_categories
                    .extend(self.sidebar_groups().into_iter().map(|g| g.id));
            }
            self.navigation
                .save_portfolios(&self.config, &self.navigation_scope)?;
            self.context_menu = None;
            self.project_offset = 0;
            return Ok(true);
        }
        if command == "background" {
            return Ok(true);
        }
        if command.starts_with("append:") {
            return Ok(true);
        }
        if command == "new" {
            self.open_prompt(Prompt::Category(None, expected, None));
            return Ok(true);
        }
        if command == "manage" {
            let mut items = vec![item("Add portfolio…", "categories:new")];
            for g in self.category_catalog.all() {
                items.push(item(g.name, format!("categories:details:{}", g.id)));
            }
            self.category_menu("Portfolios", items);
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
        if let Some(project) = command.strip_prefix("new-for:") {
            self.open_prompt(Prompt::Category(None, expected, Some(project.into())));
            return Ok(true);
        }
        if let Some(project) = command.strip_prefix("move:") {
            let mut items = self
                .category_catalog
                .all()
                .iter()
                .map(|g| item(&g.name, format!("categories:assign:{project}:{}", g.id)))
                .collect::<Vec<_>>();
            items.push(item(
                "Create portfolio and move project…",
                format!("categories:new-for:{project}"),
            ));
            self.category_menu("Move project to portfolio", items);
            return Ok(true);
        }
        if let Some(owner) = command.strip_prefix("details:team-") {
            self.management_action(&format!("group:{owner}"))?;
            return Ok(true);
        }
        if let Some(id) = command.strip_prefix("details:") {
            let mut items = vec![
                item(
                    "Open portfolio agent · Claude Code",
                    format!("categories:agent-claude:{id}"),
                ),
                item(
                    "Open portfolio agent · Codex",
                    format!("categories:agent-codex:{id}"),
                ),
                item("Expand / collapse", format!("categories:toggle:{id}")),
            ];
            if id != UNASSIGNED {
                items.extend([
                    item("Rename…", format!("categories:rename:{id}")),
                    item("Move up", format!("categories:up:{id}")),
                    item("Move down", format!("categories:down:{id}")),
                    item(
                        "Delete portfolio / move projects to Unassigned",
                        format!("categories:delete:{id}"),
                    ),
                ]);
            }
            for p in &self.category_projects {
                if self.category_catalog.category(&p.workspace) == id {
                    let a = self.project_activity(p);
                    items.push(item(
                        format!(
                            "{} · {} working · {} waiting · {} failed{}",
                            p.label.as_deref().unwrap_or(&p.workspace),
                            a.working,
                            a.waiting,
                            a.failed,
                            if self.navigation.closed_projects.contains(&p.workspace) {
                                " · hidden"
                            } else {
                                ""
                            }
                        ),
                        format!("categories:reveal:{}", p.workspace),
                    ));
                }
            }
            self.category_menu("Portfolio projects", items);
            return Ok(true);
        }
        if let Some(id) = command.strip_prefix("rename:") {
            self.open_prompt(Prompt::Category(Some(id.into()), expected, None));
            return Ok(true);
        }
        if let Some(project) = command.strip_prefix("reveal:") {
            let config = crate::saved(project)?;
            self.navigation.open_project(project);
            self.navigation
                .collapsed_categories
                .remove(&self.sidebar_group(project));
            self.context_menu = None;
            self.reopen_project(config)?;
            return Ok(true);
        }
        if let Some((cli, id)) = command
            .strip_prefix("agent-claude:")
            .map(|id| (crate::portfolio_agent::Cli::Claude, id))
            .or_else(|| {
                command
                    .strip_prefix("agent-codex:")
                    .map(|id| (crate::portfolio_agent::Cli::Codex, id))
            })
        {
            self.open_portfolio_agent(cli, id)?;
            return Ok(true);
        }
        if let Some(tail) = command.strip_prefix("assign:") {
            let (project, category) = tail.split_once(':').context("Missing portfolio")?;
            self.category_catalog =
                Catalog::move_project(&self.config, expected, project, category, None)?;
            self.navigation.load_session_order(&self.config)?;
            self.navigation.sort(&mut self.projects);
            self.reload_categories();
            self.context_menu = None;
            return Ok(true);
        }
        let (kind, id) = command
            .split_once(':')
            .context("Unknown portfolio action")?;
        self.category_catalog = Catalog::edit(&self.config, expected, |c| {
            match kind {
                "delete" => c.remove(id)?,
                "assign" => {
                    let (project, category) = id.split_once(':').context("Missing portfolio")?;
                    c.assign(project, category)?;
                }
                "up" | "down" => {
                    let i = c
                        .groups
                        .iter()
                        .position(|g| g.id == id)
                        .context("Portfolio disappeared")?;
                    let next = if kind == "up" {
                        i.saturating_sub(1)
                    } else {
                        (i + 1).min(c.groups.len() - 1)
                    };
                    c.groups.swap(i, next);
                }
                _ => anyhow::bail!("Unknown portfolio action"),
            }
            Ok(())
        })?;
        self.reload_categories();
        self.context_menu = None;
        Ok(true)
    }
}
