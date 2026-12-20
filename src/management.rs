//! A session's project relationships. No pane handles, prompts or process ownership.
use crate::{project_state, project_sync::Transaction, runtime::Config, session_catalog};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assignment {
    pub manager: String,
    pub review: bool,
}

#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Board {
    pub revision: u64,
    pub assignments: BTreeMap<String, Assignment>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Summary {
    #[serde(skip)]
    pub is_manager: bool,
    pub role: String,
    pub status: String,
}

pub fn label(c: &Config) -> &str {
    c.label.as_deref().unwrap_or(&c.workspace)
}

impl Board {
    pub fn members<'a>(
        &'a self,
        owner: &'a str,
    ) -> impl Iterator<Item = (&'a String, &'a Assignment)> {
        self.assignments
            .iter()
            .filter(move |(_, a)| a.manager == owner)
    }

    /// A team is a sidebar projection. Portfolio assignments stay untouched.
    pub fn team_owner<'a>(&'a self, project: &'a str) -> Option<&'a str> {
        if let Some(a) = self.assignments.get(project) {
            Some(&a.manager)
        } else {
            self.members(project).next().map(|_| project)
        }
    }

    pub fn summary(&self, id: &str, projects: &[Config]) -> Option<Summary> {
        if let Some(a) = self.assignments.get(id) {
            let manager = projects.iter().find(|p| p.workspace == a.manager)?;
            return Some(Summary {
                is_manager: false,
                role: format!("Mgr {}", label(manager)),
                status: if a.review { "Review" } else { "" }.into(),
            });
        }
        let total = self.members(id).count();
        (total > 0).then(|| {
            let ready = self.members(id).filter(|(_, a)| a.review).count();
            Summary {
                is_manager: true,
                role: format!("Managing {total}"),
                status: format!("{ready} ready"),
            }
        })
    }

    fn read(path: &Path, projects: &[Config]) -> Result<Self> {
        let mut board: Self = match fs::read(path) {
            Ok(bytes) => {
                serde_json::from_slice(&bytes).context("Invalid project management file")?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        let known = |id: &str| projects.iter().any(|p| p.workspace == id);
        board
            .assignments
            .retain(|child, a| known(child) && known(&a.manager));
        ensure!(
            board
                .assignments
                .values()
                .all(|a| !board.assignments.contains_key(&a.manager)),
            "A managed project cannot also be a manager"
        );
        Ok(board)
    }

    pub fn load(config: &Config, projects: &[Config]) -> Result<Self> {
        Self::read(
            &session_catalog::management_path(&session_catalog::group(config))?,
            projects,
        )
    }

    fn edit(&mut self, op: &str, owner: &str, ids: &[String], projects: &[Config]) -> Result<()> {
        let known = |id: &str| projects.iter().any(|p| p.workspace == id);
        ensure!(known(owner), "Manager is missing from this session");
        ensure!(
            !self.assignments.contains_key(owner),
            "A managed project cannot manage other projects"
        );
        if op == "end" {
            ensure!(ids.is_empty(), "End takes only a manager ID");
            self.assignments.retain(|_, a| a.manager != owner);
            return Ok(());
        }
        ensure!(!ids.is_empty(), "Choose at least one project");
        for id in ids {
            ensure!(known(id), "Project {id} is missing from this session");
            ensure!(
                id != owner && self.members(id).next().is_none(),
                "Cannot assign a manager to another project or itself"
            );
            let current = self.assignments.get(id);
            ensure!(
                current.is_none_or(|a| a.manager == owner),
                "Project {id} already has another manager"
            );
            match op {
                "add" => {
                    self.assignments
                        .entry(id.clone())
                        .or_insert_with(|| Assignment {
                            manager: owner.to_owned(),
                            review: false,
                        });
                }
                "review" | "active" => {
                    self.assignments
                        .get_mut(id)
                        .context("Project is not assigned")?
                        .review = op == "review";
                }
                "remove" => {
                    self.assignments
                        .remove(id)
                        .context("Project is not assigned")?;
                }
                _ => bail!("Unknown project management command"),
            }
        }
        Ok(())
    }

    fn save_edit(
        path: &Path,
        projects: &[Config],
        expected: Option<u64>,
        op: &str,
        owner: &str,
        ids: &[String],
    ) -> Result<Self> {
        let _lock = Transaction::acquire(path.with_extension("lock"))?;
        let mut board = Self::read(path, projects)?;
        ensure!(
            expected.is_none_or(|r| r == board.revision),
            "Management changed. Reopen the project menu."
        );
        board.edit(op, owner, ids, projects)?;
        board.revision = board
            .revision
            .checked_add(1)
            .context("Management revision overflow")?;
        starcore::fs::write_private(path, &serde_json::to_vec_pretty(&board)?)?;
        Ok(board)
    }

    pub fn update(
        config: &Config,
        expected: Option<u64>,
        op: &str,
        owner: &str,
        ids: &[String],
    ) -> Result<Self> {
        let path = session_catalog::management_path(&session_catalog::group(config))?;
        let projects = project_state::catalog(config);
        let board = Self::save_edit(&path, &projects, expected, op, owner, ids)?;
        project_state::catalog_changed()?;
        Ok(board)
    }
}

pub fn run(args: &[String]) -> Result<()> {
    const HELP: &str = "starflux manage show PROJECT\nstarflux manage add|review|active|remove MANAGER PROJECT...\nstarflux manage end MANAGER\nUse project IDs from projects.list. These commands never send input or stop jobs.";
    if args.is_empty() || matches!(args[0].as_str(), "help" | "--help" | "-h") {
        println!("{HELP}");
        return Ok(());
    }
    let [op, id, members @ ..] = args else {
        bail!("{HELP}")
    };
    let config = session_catalog::projects()
        .into_iter()
        .find(|c| c.workspace == *id)
        .context("Unknown project ID")?;
    let board = if op == "show" {
        ensure!(members.is_empty(), "{HELP}");
        Board::load(&config, &project_state::catalog(&config))?
    } else {
        Board::update(&config, None, op, id, members)?
    };
    let manager = board.assignments.get(id).map_or(id, |a| &a.manager);
    let projects = project_state::catalog(&config);
    let names = |key: &str| projects.iter().find(|p| p.workspace == key).map(label);
    let members = board
        .members(manager)
        .map(|(key, a)| {
            serde_json::json!({
                "id":key, "label":names(key), "review":a.review
            })
        })
        .collect::<Vec<_>>();
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "session":session_catalog::group(&config),"revision":board.revision,
            "manager":if members.is_empty(){None}else{Some(manager)}, "members":members
        }))?
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixtures() -> Vec<Config> {
        ["wm", "fold", "amp", "other"]
            .map(|id| {
                serde_json::from_value(serde_json::json!({
                    "workspace":id, "executable":"starflux", "label":id.to_uppercase()
                }))
                .unwrap()
            })
            .to_vec()
    }

    #[test]
    fn projects_share_a_manager_across_reload_and_rename() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("management.json");
        let mut projects = fixtures();
        let ids = ["fold".into(), "amp".into()];
        Board::save_edit(&path, &projects, Some(0), "add", "wm", &ids).unwrap();
        Board::save_edit(&path, &projects, Some(1), "review", "wm", &ids[..1]).unwrap();
        projects[0].label = Some("STAR/WM".into());
        let board = Board::read(&path, &projects).unwrap();
        assert_eq!(
            board.summary("wm", &projects).unwrap(),
            Summary {
                is_manager: true,
                role: "Managing 2".into(),
                status: "1 ready".into(),
            }
        );
        assert_eq!(
            board.summary("fold", &projects).unwrap(),
            Summary {
                is_manager: false,
                role: "Mgr STAR/WM".into(),
                status: "Review".into(),
            }
        );
        assert_eq!(board.summary("other", &projects), None);
        assert!(Board::save_edit(&path, &projects, Some(1), "end", "wm", &[]).is_err());
        let active = Board::save_edit(&path, &projects, None, "active", "wm", &ids[..1]).unwrap();
        assert!(!active.assignments["fold"].review);
        let left = Board::save_edit(&path, &projects, None, "remove", "wm", &ids[..1]).unwrap();
        assert_eq!(left.assignments.len(), 1);
        assert!(
            Board::save_edit(&path, &projects, None, "end", "wm", &[])
                .unwrap()
                .assignments
                .is_empty()
        );
    }

    #[test]
    fn a_partial_batch_or_conflicting_owner_cannot_change_the_board() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("management.json");
        let projects = fixtures();
        let board = Board::save_edit(&path, &projects, None, "add", "wm", &["amp".into()]).unwrap();
        for (owner, target) in [
            ("wm", "wm"),
            ("amp", "wm"),
            ("other", "wm"),
            ("other", "amp"),
            ("wm", "missing"),
        ] {
            assert!(
                Board::save_edit(
                    &path,
                    &projects,
                    None,
                    "add",
                    owner,
                    &["fold".into(), target.into()]
                )
                .is_err()
            );
            assert_eq!(Board::read(&path, &projects).unwrap(), board);
        }
        assert!(
            Board::read(&path, &projects[1..])
                .unwrap()
                .assignments
                .is_empty()
        );
        fs::write(&path, b"{").unwrap();
        assert!(Board::save_edit(&path, &projects, None, "end", "wm", &[]).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"{");
    }
}
