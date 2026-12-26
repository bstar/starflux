use super::*;
use crate::categories::{Catalog, UNASSIGNED};
#[derive(Clone)]
pub(super) struct CategoryRow {
    pub portfolio_index: usize,
    pub id: String,
    pub name: String,
    pub detail: String,
    pub worker: Option<String>,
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
        if target.is_some_and(|r| r.id == source) {
            return Ok(());
        }
        let target_category = target
            .or_else(|| rows.last())
            .map(|r| {
                r.id.strip_prefix("category:")
                    .or_else(|| r.id.strip_prefix("category-end:"))
                    .or_else(|| {
                        r.id.strip_prefix("orchestrator:")
                            .and_then(|s| s.split(':').next())
                    })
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
        // Observe retained planners even when another window opened them.
        self.orchestrators = self
            .category_catalog
            .all()
            .into_iter()
            .filter_map(|group| {
                let id = crate::portfolio_agent::space_id(&self.config, &group.id);
                let space = crate::saved(&id).ok()?;
                Some((group.id, space))
            })
            .collect();
    }
    pub(super) fn sidebar_group(&self, project: &str) -> String {
        project
            .strip_prefix("orchestrator:")
            .and_then(|s| s.split(':').next())
            .unwrap_or_else(|| self.category_catalog.category(project))
            .to_owned()
    }

    pub(super) fn category_rows(&self) -> Vec<CategoryRow> {
        let mut rows = Vec::new();
        for (portfolio_index, group) in self.category_catalog.all().into_iter().enumerate() {
            let belongs = |id: &str| self.category_catalog.category(id) == group.id;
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
            let view = self.portfolios.get(&group.id);
            let workers = view.map_or(0, |v| v.jobs.iter().filter(|j| j.active()).count());
            let detail = if workers > 0 {
                format!("Workers · {workers} active · {working} terminals")
            } else if projects.is_empty() {
                "No projects".into()
            } else if working == 0 && attention == 0 && unknown == 0 {
                "Terminals idle".into()
            } else {
                format!("Terminals · {working} working · {attention} attention · {unknown} unknown")
            };
            let selected = if crate::portfolio_agent::is_space(&self.config.workspace) {
                crate::portfolio_agent::space_id(&self.config, &group.id) == self.config.workspace
            } else {
                belongs(&self.config.workspace)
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
                    if selected { " ●" } else { "" }
                ),
                detail,
                worker: None,
                attention,
                working: working + workers,
                project: None,
            });
            // A planner is a status row, never a project or a drag source.
            // Keep it visible across a collapse without changing member counts.
            let planner = self
                .orchestrators
                .get(&group.id)
                .map(|p| self.project_activity(p));

            let member_name = |id: &str| {
                projects
                    .iter()
                    .find(|p| p.workspace == id)
                    .map(|p| p.label.as_deref().unwrap_or(id).to_owned())
            };
            let time = crate::portfolio_activity::now();
            rows.extend(activity_rows(
                portfolio_index,
                &group.id,
                view,
                member_name,
                |id| !collapsed && self.projects.iter().any(|p| p.workspace == id),
                time,
            ));
            let jobs = view.map_or(&[][..], |v| v.jobs.as_slice());
            if planner.is_some_and(|a| a.working > 0) {
                rows.push(CategoryRow {
                    portfolio_index,
                    id: format!("orchestrator:{}", group.id),
                    name: "Orchestrator".into(),
                    detail: "Terminal active".into(),
                    worker: None,
                    attention: 0,
                    working: 1,
                    project: None,
                });
            }
            if !collapsed {
                for p in &self.projects {
                    if belongs(&p.workspace) {
                        let job = jobs.iter().find(|j| j.project == p.workspace);
                        rows.push(CategoryRow {
                            portfolio_index,
                            id: p.workspace.clone(),
                            name: p.label.clone().unwrap_or(p.workspace.clone()),
                            detail: p.host.clone().unwrap_or("local".into()),
                            worker: job.map(|j| j.detail(time)),
                            attention: usize::from(job.is_some_and(|j| j.error())),
                            working: usize::from(job.is_some_and(|j| j.active())),
                            project: Some(p.clone()),
                        });
                    }
                }
            }
            rows.push(CategoryRow {
                portfolio_index,
                id: format!("category-end:{}", group.id),
                name: String::new(),
                worker: None,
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
    /// Launch the portfolio planner independently of the current project.
    fn open_portfolio_agent(&mut self, cli: crate::portfolio_agent::Cli, id: &str) -> Result<()> {
        self.reload_categories();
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
        let (space, upgraded) = crate::portfolio_agent::open(&self.config, cli, id, &name)?;
        self.orchestrators.insert(id.to_owned(), space.clone());
        self.switch_space(space)?;
        self.sync_project()?;
        if let Some(pane) = upgraded {
            self.state.select_terminal(pane);
            self.save();
        }
        self.ensure_sessions();
        self.panel_focus = None;
        self.cell_ui.terminal_focus = true;
        self.context_menu = None;
        if crate::portfolio_agent::upgrade_warning(&self.config) {
            self.planner_tools(true);
        } else {
            self.note(format!("{name} · Portfolio orchestrator"));
        }
        Ok(())
    }
    fn planner_tools(&mut self, previous: bool) {
        // Cell menus clip each row and omit subtitles that don't fit.
        // Leave room for the frame even at the 32-column minimum.
        let status = match (self.cells, previous) {
            (true, true) => "Server predates update",
            (true, false) => "Loaded tools unknown",
            (false, true) => "Server predates update · tools may be stale",
            (false, false) => "Loaded tools unknown · check in the client",
        };
        let lines: &[&str] = if self.cells {
            &[
                "Esc to close · Read only",
                "Wait for jobs and turns",
                "to finish. Save drafts.",
                "Record the conversation ID.",
                "Stay in this chat.",
                "If the client offers it,",
                "reconnect only portfolio.",
                "Otherwise leave it running.",
                "Resume only after exit,",
                "with the same ID and",
                "original restrictions.",
                "Look for get_status and",
                "request_preview.",
                "Test only get_status.",
                "Do not change approvals.",
            ]
        } else {
            &[
                "Wait for jobs and turns to finish. Save drafts.",
                "Record the conversation ID. Stay in this chat.",
                "If offered, reconnect only portfolio in the client.",
                "Otherwise leave it running. Do not start a new chat.",
                "Resume only after exit, with the same ID and",
                "original restricted launch options. Never run twice.",
                "Check for get_status and request_preview.",
                "Verify get_status succeeds without changing access.",
                "Tool access may be filtered. Do not change approvals.",
                "Esc to close",
            ]
        };
        self.release();
        self.context_menu = Some(crate::shelf::ContextMenu {
            position: [12, 12],
            title: "Planner tools".into(),
            subtitle: status.into(),
            items: lines.iter().map(|&line| item(line, "menu:panel")).collect(),
            selected: None,
        });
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
        if command == "tools" && crate::portfolio_agent::is_space(&self.config.workspace) {
            self.planner_tools(crate::portfolio_agent::upgrade_warning(&self.config));
            return Ok(true);
        }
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
                    .extend(self.category_catalog.all().into_iter().map(|g| g.id));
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
        if let Some((group, tail)) = command
            .strip_prefix("orchestrator:")
            .and_then(|s| s.split_once(':'))
        {
            if let Some(id) = tail.strip_prefix("preview:") {
                ensure!(
                    self.modal.is_none() && !self.preview.starts_with("Pending"),
                    "Preview busy"
                );
                let request = self
                    .portfolios
                    .get(group)
                    .and_then(|v| v.request.as_ref())
                    .filter(|r| r.id() == id && r.fresh())
                    .context("Preview unavailable")?
                    .clone();
                self.context_menu = None;
                self.open_prompt(Prompt::Preview(Some(Box::new(request))));
                return Ok(true);
            }
            if tail.starts_with("job:") {
                return self.category_action(&format!("categories:details:{group}"));
            }
        }
        if let Some(id) = command.strip_prefix("details:") {
            let mut items = vec![
                item(
                    "Open portfolio orchestrator",
                    format!("categories:orchestrate:{id}"),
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
            if let Some(view) = self.portfolios.get(id) {
                if let Some(r) = view.request.as_ref().filter(|r| r.fresh()) {
                    items.push(item(
                        format!("Review preview · {}", r.project()),
                        format!("categories:orchestrator:{id}:preview:{}", r.id()),
                    ));
                }
                for j in &view.jobs {
                    if let Some(p) = self.category_projects.iter().find(|p| {
                        p.workspace == j.project
                            && self.category_catalog.category(&p.workspace) == id
                    }) {
                        items.push(item(
                            format!(
                                "{} · Worker {}",
                                p.label.as_deref().unwrap_or(&p.workspace),
                                j.detail(crate::portfolio_activity::now())
                            ),
                            format!("categories:reveal:{}", p.workspace),
                        ));
                    }
                }
            }
            for p in &self.category_projects {
                if self.category_catalog.category(&p.workspace) == id {
                    let a = self.project_activity(p);
                    items.push(item(
                        format!(
                            "{} · Terminals · {} working · {} waiting · {} failed{}",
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
        if let Some(id) = command
            .strip_prefix("orchestrate:")
            .or_else(|| command.strip_prefix("orchestrator:"))
        {
            let cli = crate::settings::Settings::default_harness()?;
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

fn activity_rows(
    portfolio_index: usize,
    group: &str,
    view: Option<&crate::portfolio_activity::View>,
    member_name: impl Fn(&str) -> Option<String>,
    visible: impl Fn(&str) -> bool,
    time: u64,
) -> Vec<CategoryRow> {
    let mut rows = Vec::new();
    if let Some(request) = view.and_then(|v| v.request.as_ref()).filter(|r| r.fresh())
        && let Some(name) = member_name(request.project())
    {
        rows.push(CategoryRow {
            portfolio_index,
            id: format!("orchestrator:{}:preview:{}", group, request.id()),
            name: format!("Preview · {name}"),
            detail: "Requested · Review".into(),
            worker: None,
            attention: 1,
            working: 0,
            project: None,
        });
    }
    let jobs = view.map_or(&[][..], |v| v.jobs.as_slice());

    for job in jobs {
        if !visible(&job.project)
            && let Some(name) = member_name(&job.project)
        {
            let detail = job.detail(time);
            rows.push(CategoryRow {
                portfolio_index,
                id: format!("orchestrator:{}:job:{}", group, job.id),
                name,
                worker: Some(detail.clone()),
                detail,
                attention: usize::from(job.error()),
                working: usize::from(job.active()),
                project: None,
            });
        }
    }

    rows
}

impl CategoryRow {
    pub(super) fn tab(&self, mut a: crate::activity::Activity) -> crate::shelf::ProjectTab<'_> {
        if self.project.is_none() || self.worker.is_some() {
            a = Default::default();
            a.failed = self.attention;
            a.working = self.working;
        }
        crate::shelf::ProjectTab {
            portfolio_index: self.portfolio_index,
            failed: a.failed,
            id: &self.id,
            name: &self.name,
            host: &self.detail,
            worker: self.worker.as_deref(),
            portfolio_locked: self.project.is_some() && crate::portfolio_agent::locked(&self.id),
            working: a.working,
            waiting: a.waiting,
            running: a.running,
            questions: a.questions,
            background: a.background,
        }
    }
}

#[cfg(test)]
#[test]
fn portfolio_collapsed_render() {
    use starcore::terminal_graphics::renderer::{Backend, SceneRenderer};
    let view = crate::portfolio_activity::tests::sample_view();
    let mut rows = vec![CategoryRow {
        portfolio_index: 0,
        id: "category:demo".into(),
        name: "▸ Demo (1)".into(),
        detail: "1 active worker".into(),
        worker: None,
        working: 1,
        attention: 0,
        project: None,
    }];
    rows.extend(activity_rows(
        0,
        "demo",
        Some(&view),
        |id| (id == "eve").then(|| "Example".into()),
        |_| false,
        crate::portfolio_activity::now(),
    ));
    let tabs = rows
        .iter()
        .map(|r| {
            r.tab(crate::activity::Activity {
                failed: 3,
                ..Default::default()
            })
        })
        .collect::<Vec<_>>();
    assert_eq!(tabs.len(), 3);
    assert_eq!(tabs[1].name, "Preview · Example");
    assert_eq!(
        crate::categories::row_action(tabs[1].id),
        format!("categories:orchestrator:demo:preview:{}", "2".repeat(32))
    );
    assert_eq!(tabs[2].name, "Example");
    assert_eq!((tabs[2].working, tabs[2].failed), (1, 0));
    assert!(tabs[2].worker.unwrap().starts_with("running · 1:"));
    let viewport = Viewport {
        columns: 120,
        rows: 32,
        width: 960,
        height: 576,
        generation: 1,
    };
    let scene =
        crate::graphical::tests::sample_rows(viewport, 0, false, false, false, false, Some(tabs));
    let image = SceneRenderer::new(Backend::Cpu)
        .unwrap()
        .render(&scene)
        .unwrap();
    if std::env::var_os("STARFLUX_CAPTURE_PORTFOLIO").is_some_and(|v| v == "1") {
        std::fs::create_dir_all("target/portfolio-proof").unwrap();
        image.save("target/portfolio-proof/activity.png").unwrap();
    }
}
