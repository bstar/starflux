//! Project-level coordination is independent of terminal focus and agent authority.
use super::*;
use crate::management::{Board, label};
use crate::shelf::{ContextMenu, MenuItem};

fn item(name: impl Into<String>, hint: &str, action: String) -> MenuItem {
    MenuItem {
        label: name.into(),
        hint: hint.into(),
        action,
    }
}

impl Workspace {
    pub(super) fn management_item(&self, id: &str) -> MenuItem {
        let (name, action) = if let Some(link) = self.management.assignments.get(id) {
            ("Managed project…", format!("member:{}:{id}", link.manager))
        } else {
            ("Manage projects…", format!("group:{id}"))
        };
        item(name, "", format!("manage:{action}"))
    }

    fn management_project(&self, id: &str) -> Result<&Config> {
        self.category_projects
            .iter()
            .find(|p| p.workspace == id)
            .context("Project is no longer in this session")
    }

    pub(super) fn management_action(&mut self, action: &str) -> Result<()> {
        let parts: Vec<_> = action.split(':').collect();
        let mut items = Vec::new();
        let (title, subtitle) = match parts.as_slice() {
            ["open", id] => {
                let config = self.management_project(id)?.clone();
                self.navigation
                    .collapsed_categories
                    .remove(&self.sidebar_group(id));
                return self.reopen_project(config);
            }
            ["edit", version, op, manager, projects @ ..] => {
                let ids = projects.iter().map(|s| s.to_string()).collect::<Vec<_>>();
                self.management =
                    Board::update(&self.config, Some(version.parse()?), op, manager, &ids)?;
                if *op == "end"
                    || (*op == "remove" && self.management.members(manager).next().is_none())
                {
                    self.note("Management ended · all projects and jobs retained".into());
                    return Ok(());
                }
                return self.management_action(&format!("group:{manager}"));
            }
            ["group", owner] => {
                let name = label(self.management_project(owner)?);
                ensure!(
                    !self.management.assignments.contains_key(*owner),
                    "Project is already managed"
                );
                let mut ready = 0;
                let mut working = 0;
                for (id, a) in self.management.members(owner) {
                    let child = self.management_project(id)?;
                    let activity = self.project_activity(child);
                    ready += usize::from(a.review);
                    working += usize::from(activity.working > 0);
                    let state = if activity.failed > 0 {
                        "Error"
                    } else if activity.questions > 0 {
                        "Question"
                    } else if activity.waiting > 0 {
                        "Approval"
                    } else if activity.working > 0 {
                        "Working"
                    } else if a.review {
                        "Review"
                    } else if activity.background > 0 {
                        "Background"
                    } else if activity.running > 0 {
                        "Idle"
                    } else {
                        "Assigned"
                    };
                    items.push(item(
                        label(child),
                        state,
                        format!("manage:member:{owner}:{id}"),
                    ));
                }
                let total = items.len();
                items.push(item(
                    "Add managed project…",
                    "+",
                    format!("manage:pick:{owner}"),
                ));
                if total > 0 {
                    items.push(item(
                        "End management…",
                        "",
                        format!("manage:confirm:{owner}"),
                    ));
                }
                (
                    "Project management",
                    format!("{name} · {total} managed · {working} working · {ready} ready"),
                )
            }
            ["pick", owner] => {
                let name = label(self.management_project(owner)?);
                for p in &self.category_projects {
                    let id = &p.workspace;
                    if id == owner
                        || self.management.assignments.contains_key(id)
                        || self.management.members(id).next().is_some()
                    {
                        continue;
                    }
                    items.push(item(
                        label(p),
                        p.host.as_deref().unwrap_or("local"),
                        format!("manage:edit:{}:add:{owner}:{id}", self.management.revision),
                    ));
                }
                items.sort_by_cached_key(|i| i.label.to_lowercase());
                items.insert(0, item("Back", "", format!("manage:group:{owner}")));
                (
                    "Add managed project",
                    format!("Manager · {name}   /   {} available", items.len() - 1),
                )
            }
            ["member", owner, id] => {
                let link = self
                    .management
                    .assignments
                    .get(*id)
                    .filter(|a| a.manager == *owner)
                    .context("Assignment changed")?;
                let name = label(self.management_project(id)?);
                let manager = label(self.management_project(owner)?);
                items.push(item(
                    format!("Open {name}"),
                    "",
                    format!("manage:open:{id}"),
                ));
                items.push(item(
                    format!("Open {manager}"),
                    "Manager",
                    format!("manage:open:{owner}"),
                ));
                let (op, title) = if link.review {
                    ("active", "Return to active")
                } else {
                    ("review", "Mark ready for review")
                };
                items.push(item(
                    title,
                    "",
                    format!("manage:edit:{}:{op}:{owner}:{id}", self.management.revision),
                ));
                items.push(item(
                    "View managed projects",
                    "",
                    format!("manage:group:{owner}"),
                ));
                items.push(item(
                    "Remove from management",
                    "",
                    format!(
                        "manage:edit:{}:remove:{owner}:{id}",
                        self.management.revision
                    ),
                ));
                ("Managed project", format!("{name} · Managed by {manager}"))
            }
            ["confirm", owner] => {
                let name = label(self.management_project(owner)?);
                items.push(item("Keep managing", "", format!("manage:group:{owner}")));
                items.push(item(
                    "End management",
                    "Keep jobs",
                    format!("manage:edit:{}:end:{owner}", self.management.revision),
                ));
                (
                    "End management?",
                    format!("{name} · Projects and agents stay open"),
                )
            }
            _ => anyhow::bail!("Unknown project management action"),
        };
        self.release();
        self.context_menu = Some(ContextMenu {
            position: [12, 12],
            title: title.into(),
            subtitle,
            items,
            selected: Some(0),
        });
        Ok(())
    }
}
