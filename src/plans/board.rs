//! Owner refinements belong to a plan and source revision. Keeping them apart
//! from the analysis and queue lets an owner size proposals before approval.
//! The browser derives defaults. Only explicitly reviewed edits are stored.
use super::{model::Model, *};
use std::collections::{BTreeMap, BTreeSet};

const MAX_BOARD: usize = 4 * 1024 * 1024;
const SIZES: [u8; 7] = [1, 2, 3, 5, 8, 13, 21];

#[derive(Clone, Default, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Fields {
    pub epic: Option<String>,
    pub feature: Option<String>,
    pub story: Option<String>,
    pub sprint: Option<String>,
    pub kind: Option<String>,
    pub risk: Option<String>,
    pub points: Option<u8>,
}

impl Fields {
    // Missing means keep. An explicit blank or zero restores the suggestion.
    pub fn changes(&self) -> Result<Vec<(&'static str, String)>> {
        let mut out = Vec::new();
        for (label, value, max) in [
            ("Epic", &self.epic, 120),
            ("Feature", &self.feature, 120),
            ("Story", &self.story, 160),
            ("Sprint", &self.sprint, 60),
            ("Type", &self.kind, 12),
            ("Risk", &self.risk, 12),
        ] {
            let Some(v) = value else { continue };
            ensure!(
                v.trim() == v && !v.chars().any(char::is_control) && v.chars().count() <= max,
                "Use a single line of up to {max} characters for {label}"
            );
            if !v.is_empty() {
                out.push((label, v.clone()));
            } else {
                out.push((
                    label,
                    if label == "Sprint" {
                        "Return to backlog"
                    } else {
                        "Use suggestion"
                    }
                    .to_owned(),
                ));
            }
        }
        ensure!(
            matches!(
                self.kind.as_deref(),
                None | Some("" | "Task" | "Chore" | "Testing")
            ),
            "Unknown ticket type"
        );
        ensure!(
            matches!(
                self.risk.as_deref(),
                None | Some("" | "Low" | "Medium" | "High" | "Critical")
            ),
            "Unknown risk level"
        );
        if let Some(n) = self.points {
            ensure!(
                n == 0 || SIZES.contains(&n),
                "Choose a supported story point value"
            );
            out.push((
                "Estimate",
                if n == 0 {
                    "Use suggestion".into()
                } else {
                    format!("{n} pt")
                },
            ));
        }
        ensure!(!out.is_empty(), "Select a ticket field to change");
        Ok(out)
    }

    fn apply(&mut self, edit: &Self) {
        for (field, change) in [
            (&mut self.epic, &edit.epic),
            (&mut self.feature, &edit.feature),
            (&mut self.story, &edit.story),
            (&mut self.sprint, &edit.sprint),
            (&mut self.kind, &edit.kind),
            (&mut self.risk, &edit.risk),
        ] {
            if let Some(v) = change {
                *field = (!v.is_empty()).then(|| v.clone());
            }
        }
        if let Some(n) = edit.points {
            self.points = (n != 0).then_some(n);
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Board {
    pub revision: u64,
    tickets: BTreeMap<String, Fields>,
}

impl Board {
    fn path(f: &Folder, id: Id, document: &str) -> Result<PathBuf> {
        // document is computed from the current document, never a client path.
        Ok(f.path()?
            .join("boards")
            .join(format!("{id}-{document}.json")))
    }

    pub fn load(f: &Folder, m: &Model, id: Id) -> Result<Self> {
        let Some(doc) = &m.library.get(id)?.current else {
            return Ok(Self::default());
        };
        let path = Self::path(f, id, &plan::analysis::fingerprint(doc))?;
        let Some(bytes) = runtime::read_regular_file(&path, MAX_BOARD)? else {
            return Ok(Self::default());
        };
        let board: Board =
            serde_json::from_slice(&bytes).context("Cannot read saved ticket details")?;
        for fields in board.tickets.values() {
            fields.changes().context("Invalid saved ticket details")?;
        }
        Ok(board)
    }

    pub fn edit(
        &mut self,
        m: &Model,
        id: Id,
        keys: &[String],
        patch: &Fields,
    ) -> Result<Vec<String>> {
        let entry = m.library.get(id)?;
        let doc = entry
            .current
            .as_ref()
            .context("Accept the plan document first")?;
        let hash = plan::analysis::fingerprint(doc);
        let mut names = BTreeMap::new();
        for report in [&entry.analysis.accepted, &entry.analysis.draft]
            .into_iter()
            .flatten()
        {
            if report.document == hash {
                for ticket in &report.tasks {
                    names.insert(&ticket.key, &ticket.title);
                }
            }
        }
        // A linked queue entry takes precedence over a recycled proposal key.
        for t in &m.plan.tasks {
            if let Some(link) = &t.plan
                && link.id == id
            {
                if link.document == hash {
                    names.insert(&link.key, &t.title);
                } else {
                    names.remove(&link.key);
                }
            }
        }
        ensure!(
            !keys.is_empty()
                && keys.len() <= plan::LIMIT
                && keys.iter().collect::<BTreeSet<_>>().len() == keys.len(),
            "Choose up to {} distinct tickets",
            plan::LIMIT
        );
        let mut changed = Vec::new();
        for key in keys {
            let name = names
                .get(key)
                .context("Unknown ticket or earlier source revision")?;
            let old = self.tickets.get(key).cloned().unwrap_or_default();
            let mut next = old.clone();
            next.apply(patch);
            if next != old {
                changed.push(format!("{key} · {name}"));
                if next == Fields::default() {
                    self.tickets.remove(key);
                } else {
                    self.tickets.insert(key.clone(), next);
                }
            }
        }
        ensure!(!changed.is_empty(), "No ticket values changed");
        self.revision = self
            .revision
            .checked_add(1)
            .context("Board revision exhausted")?;
        ensure!(
            serde_json::to_vec(self)?.len() <= MAX_BOARD,
            "Saved ticket data is full"
        );
        Ok(changed)
    }

    pub fn save(&self, f: &Folder, m: &Model, id: Id) -> Result<()> {
        let doc = m
            .library
            .get(id)?
            .current
            .as_ref()
            .context("Missing plan document")?;
        let path = Self::path(f, id, &plan::analysis::fingerprint(doc))?;
        runtime::private_directory(f.path()?.join("boards"))?;
        crate::automation::persist(&path, &serde_json::to_vec(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn planning_updates_are_sparse_and_can_restore_suggestions() -> Result<()> {
        let mut t = Fields::default();
        let patch: Fields = serde_json::from_value(
            json!({"kind":"Testing","points":5,"sprint":"Pilot 1","risk":"High"}),
        )?;
        assert_eq!(patch.changes()?.len(), 4);
        t.apply(&patch);
        t.apply(&serde_json::from_value(json!({"points":0,"sprint":""}))?);
        assert_eq!(t.points, None);
        assert_eq!(t.sprint, None);
        assert_eq!(t.risk.as_deref(), Some("High"));
        assert_eq!(t.kind.as_deref(), Some("Testing"));
        for value in [
            json!({}),
            json!({"points":4}),
            json!({"sprint":"one\nmore"}),
            json!({"feature":"x".repeat(121)}),
            json!({"risk":"urgent"}),
            json!({"kind":"Done"}),
        ] {
            assert!(serde_json::from_value::<Fields>(value)?.changes().is_err());
        }
        assert!(serde_json::from_value::<Fields>(json!({"stage":"done"})).is_err());
        Ok(())
    }
}
