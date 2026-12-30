//! Bounded public history. The current queue and library remain authoritative.
//! Calls that append an event hold the folder transaction. No terminal buffers,
//! commands, message bodies or provider reasoning go into this file.
use super::*;
use crate::plan::Progress;
use std::collections::VecDeque;
const RETENTION: u64 = 30 * 86_400_000;
const BYTES: usize = 2 * 1024 * 1024;
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Event {
    pub id: String,
    pub time: u64,
    pub plan: Id,
    pub task: Option<Id>,
    pub run: Option<String>,
    pub kind: String,
    pub title: String,
    pub note: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub proof: Option<Evidence>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Evidence {
    pub name: String,
    pub procedure: String,
    pub outcome: String,
    pub detail: String,
    pub revision: String,
}
impl Evidence {
    fn validate(&self) -> Result<()> {
        for (field, limit) in [
            (&self.name, 120),
            (&self.procedure, 400),
            (&self.detail, 800),
            (&self.revision, 160),
        ] {
            ensure!(
                !field.trim().is_empty()
                    && field.chars().count() <= limit
                    && !field.chars().any(char::is_control),
                "Provide bounded single-line evidence"
            );
        }
        ensure!(
            matches!(
                self.outcome.as_str(),
                "passed" | "failed" | "skipped" | "artifact"
            ),
            "Unknown evidence outcome"
        );
        Ok(())
    }
}
pub(super) fn run_id(epoch: &str) -> String {
    digest(epoch.as_bytes())[..24].to_string()
}
fn bounded(s: &str, size: usize) -> String {
    s.chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .take(size)
        .collect()
}
impl Event {
    pub fn new(
        plan: Id,
        task: Option<Id>,
        run: Option<&str>,
        kind: &str,
        title: &str,
        note: &str,
    ) -> Self {
        Self {
            id: token(),
            time: now(),
            plan,
            task,
            run: run.map(str::to_string),
            kind: kind.into(),
            title: bounded(title, 160),
            note: bounded(note, 1600),
            proof: None,
        }
    }
}
pub(super) fn read(f: &Folder) -> Result<VecDeque<Event>> {
    let file = f.path()?.join("events.json");
    if !file.exists() {
        return Ok(VecDeque::new());
    }
    ensure!(
        file.metadata()?.len() <= BYTES as u64,
        "Oversized plan history"
    );
    let mut items: VecDeque<Event> = serde_json::from_slice(&fs::read(file)?)?;
    let cutoff = now().saturating_sub(RETENTION);
    items.retain(|e| e.time >= cutoff);
    Ok(items)
}
pub(super) fn append(f: &Folder, event: Event) -> Result<()> {
    let mut items = read(f)?;
    items.push_back(event);
    while items.len() > 2048 {
        items.pop_front();
    }
    let mut data = serde_json::to_vec(&items)?;
    while data.len() > BYTES {
        items.drain(..items.len().div_ceil(8));
        data = serde_json::to_vec(&items)?;
    }
    starcore::fs::write_private(&f.path()?.join("events.json"), &data)?;
    Ok(())
}
pub(super) fn record(f: &Folder, event: Event) {
    if let Err(err) = append(f, event) {
        tracing::warn!(error=%err,"Could not record plan activity");
    }
}
pub(crate) fn progress(c: &Config, task: &plan::Task, epoch: &str, state: Progress, note: &str) {
    if let Some(link) = task.plan.as_ref()
        && let Ok(f) = Folder::new(c)
    {
        let title = match state {
            Progress::Working => "Progress update",
            Progress::Review => "Review requested",
            Progress::Blocked => "Blocked",
        };
        record(
            &f,
            Event::new(
                link.id,
                Some(task.id),
                Some(&run_id(epoch)),
                "report",
                title,
                note,
            ),
        );
    }
}
pub(crate) fn analysis_batch(c: &Config, id: Id, epoch: &str, counts: &Value, complete: bool) {
    if let Ok(f) = Folder::new(c) {
        let title = if complete {
            "Analysis ready for review"
        } else {
            "Analysis batch received"
        };
        let summary = format!(
            "{} proposals · {} gaps · {} of {} sections unmapped",
            counts["tasks"], counts["gaps"], counts["unmapped"], counts["sections"]
        );
        record(
            &f,
            Event::new(id, None, Some(&run_id(epoch)), "analysis", title, &summary),
        );
    }
}
pub(crate) fn evidence(root: &Path, session: &str, value: Value) -> Result<Value> {
    let proof: Evidence = serde_json::from_value(value)?;
    proof.validate()?;
    let (project, rest) = session.split_once(':').context("Invalid assignment")?;
    let (task, epoch) = rest.split_once(':').context("Invalid assignment")?;
    let c = crate::saved(project)?;
    ensure!(
        c.workspace == project && folders::root(&c).as_deref() == Some(root),
        "Folder changed"
    );
    let _lock = crate::project_sync::transaction(&c)?;
    let f = Folder::new(&c)?;
    let state = ProjectState::load(&c)?;
    let queue = Plan::load(&c)?;
    let task = queue.task(task.parse()?)?;
    ensure!(
        task.stage != plan::Stage::Done && task.live(&state).any(|a| a.epoch == epoch),
        "Assignment has ended"
    );
    let id = task
        .plan
        .as_ref()
        .context("Only plan assignments can post plan evidence")?
        .id;
    let mut event = Event::new(
        id,
        Some(task.id),
        Some(&run_id(epoch)),
        "check",
        &proof.name,
        &proof.detail,
    );
    event.proof = Some(proof);
    let result = json!({"recorded":true,"event":event.id});
    append(&f, event)?;
    Ok(result)
}
/// An artifact cannot silently supersede a failed test. For each named
/// check, use its latest result after the last change or request for revision.
/// A reported revision is an assertion by the agent, never a host attestation.
pub(super) fn review_issue<'a>(
    run: &str,
    events: impl DoubleEndedIterator<Item = &'a Event>,
) -> Option<&'static str> {
    let mut names = std::collections::BTreeSet::new();
    let mut revision = None;
    for ev in events.rev().filter(|e| e.run.as_deref() == Some(run)) {
        if matches!(ev.kind.as_str(), "change" | "revision") {
            break;
        }
        if let Some(p) = &ev.proof
            && names.insert(p.name.trim().to_lowercase())
        {
            if !matches!(p.outcome.as_str(), "passed" | "artifact") {
                return Some("Resolve failed or skipped checks before accepting this result");
            }
            if *revision.get_or_insert(&p.revision) != &p.revision {
                return Some("Rerun the checks against the same revision");
            }
        }
    }
    names
        .is_empty()
        .then_some("Current evidence is required after the last change")
}
#[cfg(test)]
mod tests {
    use super::*;

    fn check(name: &str, outcome: &str, revision: &str) -> Event {
        let mut event = Event::new(1, Some(1), Some("alpha"), "check", name, "evidence");
        event.proof = Some(Evidence {
            name: name.into(),
            outcome: outcome.into(),
            revision: revision.into(),
            procedure: "procedure".into(),
            detail: "detail".into(),
        });
        event
    }
    #[test]
    fn evidence_must_be_current_and_self_consistent() {
        let mut log = vec![
            check("Tests", "failed", "a"),
            check("Report", "artifact", "a"),
        ];
        assert!(review_issue("alpha", log.iter()).is_some());
        log.push(check("tests", "passed", "b"));
        assert!(review_issue("alpha", log.iter()).is_some());
        log.push(check("Report", "artifact", "b"));
        assert!(review_issue("alpha", log.iter()).is_none());
        assert!(review_issue("beta", log.iter()).is_some());
        log.push(Event::new(
            1,
            Some(1),
            Some("alpha"),
            "change",
            "File change",
            "src/lib.rs",
        ));
        assert!(review_issue("alpha", log.iter()).is_some());
        log.push(check("Tests", "skipped", "c"));
        assert!(review_issue("alpha", log.iter()).is_some());
        log.push(check("Tests", "passed", "c"));
        assert!(review_issue("alpha", log.iter()).is_none());
    }
}
