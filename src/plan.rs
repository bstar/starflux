//! A folder's plan lives beside its private model. Only an exact pane epoch
//! owns an assignment. A terminal exit, an idle agent and a finished task are
//! three different things.
pub mod analysis;
pub mod coverage;
pub mod dispatch;
pub mod documents;
pub mod import;
pub mod organizer;
pub mod picker;
pub mod removal;
pub mod view;
pub mod web;

use crate::{
    folders,
    project_state::{self, ProjectState},
    runtime::{Config, read_regular_file as read_file},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    path::{Component, Path, PathBuf},
};

pub type Id = u32;
pub const LIMIT: usize = 512;
const MAX_BYTES: usize = 3 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    #[default]
    Open,
    Review,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Progress {
    Working,
    Blocked,
    Review,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assignment {
    pub pane: usize,
    pub epoch: String,
    pub provider: String,
    pub focus: String,
    pub report: Option<(Progress, String)>,
}

impl Assignment {
    pub fn current(&self, state: &ProjectState) -> bool {
        state.terminal_epochs.get(&self.pane) == Some(&self.epoch)
            && state.terminals.contains(&self.pane)
            && !state.terminal_plugins.contains_key(&self.pane)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin {
    pub file: String,
    pub key: String,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: Id,
    pub title: String,
    pub goal: String,
    pub project: String,
    pub priority: u8,
    pub needs: Vec<Id>,
    pub brief: String,
    pub hold: String,
    pub stage: Stage,
    pub sessions: Vec<Assignment>,
    pub source: Option<Origin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<analysis::Link>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Status {
    Ready,
    Active,
    Blocked,
    Review,
    Done,
}

impl Status {
    pub const ALL: [Self; 5] = [
        Self::Ready,
        Self::Active,
        Self::Review,
        Self::Blocked,
        Self::Done,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Ready => "Ready",
            Self::Active => "Active",
            Self::Review => "Review",
            Self::Blocked => "Blocked",
            Self::Done => "Done",
        }
    }
}

fn plain(s: &str, limit: usize) -> bool {
    s.chars().count() <= limit && !s.chars().any(char::is_control)
}

pub fn relative(path: &str) -> bool {
    Path::new(path)
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
}

impl Task {
    pub fn new(id: Id) -> Self {
        Self {
            id,
            title: String::new(),
            goal: "General".into(),
            project: String::new(),
            priority: 2,
            needs: vec![],
            brief: String::new(),
            hold: String::new(),
            stage: Stage::Open,
            sessions: vec![],
            source: None,
            plan: None,
        }
    }

    pub fn scope(&self) -> &str {
        if self.project.is_empty() {
            "Whole folder"
        } else {
            &self.project
        }
    }

    /// A project is a declared area of work. Whole-folder work overlaps
    /// any subproject. Match path components so "core" and "core-ui" differ.
    pub fn overlaps(&self, other: &Task) -> bool {
        Path::new(&self.project).starts_with(&other.project)
            || Path::new(&other.project).starts_with(&self.project)
    }

    pub fn live<'a>(&'a self, state: &'a ProjectState) -> impl Iterator<Item = &'a Assignment> {
        self.sessions.iter().filter(move |s| s.current(state))
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            !self.title.trim().is_empty() && plain(&self.title, 160),
            "Enter a task name of up to 160 characters"
        );
        ensure!(
            !self.goal.trim().is_empty() && plain(&self.goal, 120),
            "Use a goal of up to 120 characters"
        );
        ensure!(
            plain(&self.project, 256) && relative(&self.project),
            "Use a relative project path inside this folder"
        );
        ensure!(self.priority < 4, "Priority must be 0, 1, 2 or 3");
        ensure!(
            plain(&self.brief, 2048),
            "Keep the brief to 2048 characters on one line"
        );
        ensure!(
            plain(&self.hold, 256),
            "Keep the blocker to 256 characters on one line"
        );
        ensure!(self.needs.len() <= 64, "Use at most 64 prerequisites");
        ensure!(
            self.sessions.len() <= 64,
            "Unlink an old chat before adding more"
        );
        for s in &self.sessions {
            ensure!(
                s.pane < 32
                    && !s.epoch.is_empty()
                    && plain(&s.epoch, 128)
                    && plain(&s.provider, 24)
                    && plain(&s.focus, 256)
                    && s.report.as_ref().is_none_or(|(_, n)| plain(n, 500)),
                "Invalid chat assignment"
            );
        }
        if let Some(source) = &self.source {
            ensure!(
                plain(&source.file, 320) && relative(&source.file) && plain(&source.key, 512),
                "Invalid task source"
            );
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub revision: u64,
    last_id: Id,
    pub tasks: Vec<Task>,
}

#[derive(Debug, Serialize)]
pub struct Rank {
    pub status: Status,
    pub priority: u8,
    pub waiting: Vec<Id>,
    pub unlocks: Vec<Id>,
}

pub type Ranks = BTreeMap<Id, Rank>;

impl Plan {
    pub fn task(&self, id: Id) -> Result<&Task> {
        self.tasks
            .iter()
            .find(|t| t.id == id)
            .context("Task no longer exists")
    }

    pub fn task_mut(&mut self, id: Id) -> Result<&mut Task> {
        self.tasks
            .iter_mut()
            .find(|t| t.id == id)
            .context("Task no longer exists")
    }

    pub fn add(&mut self) -> Result<&mut Task> {
        ensure!(self.tasks.len() < LIMIT, "Plan is full ({LIMIT} tasks)");
        self.last_id = self
            .last_id
            .checked_add(1)
            .context("Task number limit reached")?;
        self.tasks.push(Task::new(self.last_id));
        Ok(self.tasks.last_mut().unwrap())
    }

    pub fn remove(&mut self, id: Id) -> Result<()> {
        self.task(id)?;
        if let Some(other) = self.tasks.iter().find(|t| t.needs.contains(&id)) {
            anyhow::bail!("Remove the dependency from #{} first", other.id);
        }
        self.tasks.retain(|t| t.id != id);
        Ok(())
    }

    /// Check every edge, including edges between completed tasks. A reopened
    /// item must never expose a previously hidden cycle.
    fn order(&self) -> Result<Vec<Id>> {
        ensure!(self.tasks.len() <= LIMIT, "Too many tasks");
        let mut graph = BTreeMap::new();
        let mut assigned = BTreeSet::new();
        let mut linked = BTreeSet::new();
        let mut queue = VecDeque::new();
        for task in &self.tasks {
            task.validate()?;
            if let Some(link) = &task.plan {
                link.validate()?;
                ensure!(
                    linked.insert((link.id, &link.key)),
                    "Duplicate work for plan #{}",
                    link.id
                );
            }
            ensure!(
                task.id > 0
                    && task.id <= self.last_id
                    && graph
                        .insert(task.id, (task.needs.len(), Vec::new()))
                        .is_none(),
                "Invalid task number"
            );
            if task.needs.is_empty() {
                queue.push_back(task.id);
            }
            for s in &task.sessions {
                ensure!(
                    assigned.insert((s.pane, &s.epoch)),
                    "This chat is already linked to a task"
                );
            }
        }
        for task in &self.tasks {
            let mut seen = BTreeSet::new();
            for &id in &task.needs {
                ensure!(seen.insert(id), "Duplicate prerequisite #{id}");
                graph
                    .get_mut(&id)
                    .with_context(|| format!("Unknown prerequisite #{id}"))?
                    .1
                    .push(task.id);
            }
        }
        let mut sorted = Vec::new();
        while let Some(id) = queue.pop_front() {
            sorted.push(id);
            for next in std::mem::take(&mut graph.get_mut(&id).unwrap().1) {
                let count = &mut graph.get_mut(&next).unwrap().0;
                *count -= 1;
                if *count == 0 {
                    queue.push_back(next);
                }
            }
        }
        ensure!(
            sorted.len() == self.tasks.len(),
            "Circular dependency. A task cannot depend on itself, even indirectly"
        );
        Ok(sorted)
    }

    /// Work backwards so a prerequisite of P0 work is itself scheduled as
    /// P0. Never change the priority the owner actually assigned.
    pub fn ranks(&self, state: &ProjectState) -> Result<Ranks> {
        let order = self.order()?;
        let tasks: BTreeMap<_, _> = self.tasks.iter().map(|t| (t.id, t)).collect();
        let mut ranks = Ranks::new();
        for t in &self.tasks {
            let waiting: Vec<_> = t
                .needs
                .iter()
                .copied()
                .filter(|id| tasks[id].stage != Stage::Done)
                .collect();
            let mut live = t.live(state).peekable();
            let status = if t.stage == Stage::Done {
                Status::Done
            } else if !t.hold.is_empty()
                || !waiting.is_empty()
                || t.live(state)
                    .any(|s| matches!(s.report, Some((Progress::Blocked, _))))
            {
                Status::Blocked
            } else if t.stage == Stage::Review {
                Status::Review
            } else if live.peek().is_none() {
                Status::Ready
            } else if live.all(|s| matches!(s.report, Some((Progress::Review, _)))) {
                Status::Review
            } else {
                Status::Active
            };
            ranks.insert(
                t.id,
                Rank {
                    status,
                    priority: t.priority,
                    waiting,
                    unlocks: vec![],
                },
            );
        }
        for id in order.into_iter().rev() {
            if tasks[&id].stage == Stage::Done {
                continue;
            }
            let priority = ranks[&id].priority;
            for parent in &tasks[&id].needs {
                let rank = ranks.get_mut(parent).unwrap();
                rank.unlocks.push(id);
                if rank.status != Status::Done {
                    rank.priority = rank.priority.min(priority);
                }
            }
        }
        for rank in ranks.values_mut() {
            rank.unlocks.sort_unstable();
        }
        Ok(ranks)
    }

    /// Greedy, deterministic selection from the currently ranked and filtered
    /// queue. An active chat in another goal must still reserve its scope.
    pub fn suggest(&self, state: &ProjectState, ranks: &Ranks, queue: &[&Task]) -> Vec<Id> {
        let limit = state.free_terminal_slots().count().min(dispatch::BATCH);
        let mut occupied: Vec<&Task> = self
            .tasks
            .iter()
            .filter(|t| t.stage != Stage::Done && t.live(state).next().is_some())
            .collect();
        let mut picks = Vec::new();
        for &t in queue {
            if picks.len() == limit {
                break;
            }
            if ranks[&t.id].status == Status::Ready
                && !occupied.iter().any(|other| t.overlaps(other))
            {
                picks.push(t.id);
                occupied.push(t);
            }
        }
        picks
    }

    pub fn sorted<'a>(&'a self, ranks: &Ranks) -> Vec<&'a Task> {
        let mut tasks: Vec<_> = self.tasks.iter().collect();
        tasks.sort_by_key(|t| {
            let rank = &ranks[&t.id];
            (
                Status::ALL.iter().position(|s| *s == rank.status),
                rank.priority,
                std::cmp::Reverse(rank.unlocks.len()),
                t.priority,
                t.id,
            )
        });
        tasks
    }

    // A workspace name can be reused for a different directory after --stop.
    // Persist plans by the same canonical folder and collection as folders.open.
    fn path(config: &Config) -> Result<PathBuf> {
        let dir = config.directory.as_deref().context("Choose a folder")?;
        let key = folders::identity(config.collection.as_deref(), dir)?;
        Ok(project_state::data_root()?.join(format!("{key}.plan.json")))
    }

    pub fn load(config: &Config) -> Result<Self> {
        ensure!(
            folders::root(config).is_some(),
            "Open a project folder first"
        );
        let path = Self::path(config)?;
        let Some(bytes) = crate::plan::read_file(&path, MAX_BYTES)? else {
            return Ok(Self::default());
        };
        let plan: Self =
            serde_json::from_slice(&bytes).context("Cannot read saved project plan")?;
        plan.order()?;
        Ok(plan)
    }

    /// Hold the same transaction as pane allocation. The epoch links are
    /// published before one-shot launch permission. An interruption between
    /// writes can leave only inactive links, never untracked running jobs.
    pub fn commit(&mut self, config: &Config) -> Result<()> {
        let _guard = crate::project_sync::transaction(config)?;
        folders::require_owner(config)?;
        self.order()?;
        ensure!(
            Self::load(config)?.revision == self.revision,
            "Plan changed in another session. Go back and review the changes"
        );
        self.revision = self
            .revision
            .checked_add(1)
            .context("Plan revision limit reached")?;
        let bytes = serde_json::to_vec_pretty(self)?;
        ensure!(bytes.len() <= MAX_BYTES, "Plan exceeds 3 MiB");
        starcore::fs::write_private(&Self::path(config)?, &bytes)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::categories::ChatKind;
    use dispatch::Launch;

    fn sample() -> Plan {
        let mut plan = Plan::default();
        for name in ["Test rig", "Preview", "Release", "Polish"] {
            plan.add().unwrap().title = name.into();
        }
        plan.tasks[1].needs = vec![1];
        plan.tasks[2].needs = vec![2];
        plan.tasks[2].priority = 0;
        plan.tasks[3].priority = 1;
        plan
    }

    #[test]
    fn ranks_inherit_urgency_and_reopen_reblocks_dependents() {
        let mut plan = sample();
        let state = ProjectState::default();
        let ranks = plan.ranks(&state).unwrap();
        assert_eq!(ranks[&1].priority, 0);
        assert_eq!(plan.tasks[0].priority, 2);
        assert_eq!(plan.sorted(&ranks)[0].id, 1);
        assert_eq!(ranks[&3].waiting, [2]);
        assert_eq!(ranks[&1].unlocks, [2]);
        plan.tasks[0].stage = Stage::Done;
        assert_eq!(plan.ranks(&state).unwrap()[&2].status, Status::Ready);
        plan.tasks[0].stage = Stage::Review;
        assert_eq!(plan.ranks(&state).unwrap()[&2].status, Status::Blocked);
        plan.tasks[0].hold = "Need hardware".into();
        assert_eq!(plan.ranks(&state).unwrap()[&1].status, Status::Blocked);
    }

    #[test]
    fn suggestions_consider_all_assignments_and_preserve_queue_priority() {
        let mut plan = sample();
        let mut state = ProjectState::new_owned();
        plan.tasks[0].project = "core/ui".into();
        plan.tasks[3].project = "core-ui".into();
        let extra = plan.add().unwrap();
        extra.title = "Build".into();
        extra.project = "core".into();
        let ranks = plan.ranks(&state).unwrap();
        assert_eq!(plan.suggest(&state, &ranks, &plan.sorted(&ranks)), [1, 4]);
        launch(&mut plan, &mut state, &[1], "", ChatKind::Codex).unwrap();
        let ranks = plan.ranks(&state).unwrap();
        assert!(
            plan.suggest(&state, &ranks, &[plan.task(5).unwrap()])
                .is_empty()
        );
        assert_eq!(plan.suggest(&state, &ranks, &plan.sorted(&ranks)), [4]);
        plan.tasks[0].project.clear();
        assert!(
            plan.suggest(&state, &ranks, &plan.sorted(&ranks))
                .is_empty()
        );
        plan.tasks[0].stage = Stage::Done;
        let ranks = plan.ranks(&state).unwrap();
        assert_eq!(plan.suggest(&state, &ranks, &plan.sorted(&ranks)), [2]);
        state.reserved_slots = (2..32).collect();
        assert!(
            plan.suggest(&state, &ranks, &plan.sorted(&ranks))
                .is_empty()
        );
    }

    #[test]
    fn dependency_integrity_includes_done_work() {
        let mut plan = sample();
        assert!(plan.remove(1).is_err());
        plan.tasks[1].stage = Stage::Done;
        for invalid in [vec![1], vec![3], vec![4, 4], vec![99]] {
            plan.tasks[0].needs = invalid;
            assert!(plan.order().is_err());
        }
    }

    fn launch(
        plan: &mut Plan,
        state: &mut ProjectState,
        tasks: &[Id],
        focus: &str,
        provider: ChatKind,
    ) -> Result<()> {
        plan.prepare(
            state,
            "folder",
            Path::new("/tmp/Demo folder"),
            Path::new("/bin/flux"),
            &Launch {
                tasks: tasks.to_vec(),
                provider,
                focus: focus.into(),
            },
        )
    }

    #[test]
    fn batch_and_collaboration_guard_ownership_and_never_infer_completion() {
        let mut plan = sample();
        let mut state = ProjectState::new_owned();
        let first = state.terminal_epochs[&0].clone();
        for selection in [&[1, 2][..], &[1, 1], &[]] {
            assert!(launch(&mut plan, &mut state, selection, "", ChatKind::Codex).is_err());
            assert_eq!(state.terminals, [0]);
        }
        plan.tasks[0].brief = "Don't interpret '$(touch nope)' or ; --skip-permissions".into();
        launch(&mut plan, &mut state, &[1, 4], "", ChatKind::Codex).unwrap();
        assert_eq!(state.terminal_launch_pending, [1, 2]);
        assert_eq!(state.terminal_epochs[&0], first);
        let args = shell_words::split(&state.terminal_commands[&1]).unwrap();
        assert_eq!(args[args.len() - 2], "--");
        assert!(args.last().unwrap().contains(&plan.tasks[0].brief));
        assert_eq!(args.len(), 7);
        assert!(launch(&mut plan, &mut state, &[1], "", ChatKind::Claude).is_err());
        launch(&mut plan, &mut state, &[1], "Test only", ChatKind::Claude).unwrap();
        assert!(launch(&mut plan, &mut state, &[1], "Test only", ChatKind::Codex).is_err());
        let args = shell_words::split(&state.terminal_commands[&3]).unwrap();
        let resumed = folders::resume_folder_mcp(&args[2], "/bin/flux").unwrap();
        assert!(!resumed.contains("--plan-session"));
        assert!(args.last().unwrap().contains("Test only"));
        assert_eq!(plan.tasks[0].live(&state).count(), 2);
        plan.tasks[0].sessions[0].report = Some((Progress::Review, "Ready".into()));
        assert_eq!(plan.ranks(&state).unwrap()[&1].status, Status::Active);
        plan.tasks[0].sessions[1].report = Some((Progress::Blocked, "Waiting".into()));
        assert_eq!(plan.ranks(&state).unwrap()[&1].status, Status::Blocked);
        state.remove_terminal(3);
        assert_eq!(plan.ranks(&state).unwrap()[&1].status, Status::Review);
        state.remove_terminal(1);
        assert_eq!(state.add_terminal().unwrap(), 1);
        assert_eq!(plan.tasks[0].live(&state).count(), 0);
        assert_eq!(plan.ranks(&state).unwrap()[&1].status, Status::Ready);
    }
}
