//! Agent briefs and the bounded, assignment-scoped progress callback.
use super::*;
use crate::categories::ChatKind;
use serde_json::{Value, json};

pub const BATCH: usize = 8;

impl Plan {
    pub fn brief(&self, id: Id, focus: &str, state: &ProjectState) -> Result<String> {
        use std::fmt::Write;
        let task = self.task(id)?;
        let mut text = format!(
            "Work on STAR/FLUX task #{} · {}\nGoal: {}\nScope: {}\n",
            id,
            task.title,
            task.goal,
            task.scope()
        );
        if !task.brief.is_empty() {
            writeln!(text, "Brief: {}", task.brief)?;
        }
        if let Some(link) = &task.plan {
            writeln!(
                text,
                "Plan #{} · {} · line {}. Consult read_plan with this plan id. Confirm scope if its revision has changed since {}.",
                link.id,
                link.key,
                link.line,
                &link.document[..12]
            )?;
        }
        if let Some(origin) = &task.source {
            writeln!(
                text,
                "Checklist reference: {} line {} (imported snapshot)",
                origin.file, origin.line
            )?;
        }
        if !focus.is_empty() {
            writeln!(text, "Your part only: {focus}")?;
        }
        if !task.needs.is_empty() {
            writeln!(text, "Prerequisites: {}", ids(&task.needs))?;
        }
        for s in task.live(state) {
            writeln!(
                text,
                "Already assigned to chat {}: {}",
                s.pane + 1,
                if s.focus.is_empty() {
                    "original task"
                } else {
                    &s.focus
                }
            )?;
        }
        text.push_str("Read project instructions and use each checkout's pinned tools. Other sessions share this folder. Check project_plan for parallel work, coordinate overlapping changes and preserve existing edits. Verify your work. Use report_progress to flag blockers or request review with evidence. The owner decides completion.");
        ensure!(
            text.len() <= 4096,
            "Brief exceeds the terminal limit. Shorten the task or agent focus"
        );
        Ok(text)
    }

    /// Validate the entire selection before publishing any of the named
    /// chats. Both models here are private copies, discarded on error.
    pub fn prepare(
        &mut self,
        state: &mut ProjectState,
        folder: &str,
        root: &Path,
        executable: &Path,
        request: &Launch,
    ) -> Result<()> {
        let Launch {
            tasks,
            provider,
            focus,
        } = request;
        ensure!(
            !tasks.is_empty() && tasks.len() <= BATCH,
            "Choose up to {BATCH} tasks"
        );
        ensure!(
            state.free_terminal_slots().count() >= tasks.len(),
            "Not enough free terminal slots for this assignment"
        );
        ensure!(plain(focus, 256), "Keep the agent focus to 256 characters");
        let ranks = self.ranks(state)?;
        let mut seen = BTreeSet::new();
        for &id in tasks {
            ensure!(seen.insert(id), "Duplicate task #{id}");
            let t = self.task(id)?;
            match ranks[&id].status {
                Status::Ready => {}
                Status::Active | Status::Review if tasks.len() == 1 => {
                    ensure!(
                        !focus.trim().is_empty(),
                        "Describe this agent's part to avoid duplicate work"
                    );
                    ensure!(
                        !t.live(state).any(|s| s.focus.eq_ignore_ascii_case(focus)),
                        "That part is already assigned"
                    );
                }
                _ => anyhow::bail!("Task #{id} is not ready to start"),
            }
        }
        for &id in tasks {
            let prompt = self.brief(id, focus, state)?;
            let task = self.task_mut(id)?;
            let slot = state.add_terminal()?;
            let epoch = state.terminal_epochs[&slot].clone();
            let label = if focus.is_empty() { &task.title } else { focus };
            let title: String = format!("#{id} · {label}").chars().take(64).collect();
            let session = format!("{folder}:{id}:{epoch}");
            let command =
                folders::plan_command(provider.id(), root, executable, &session, &prompt)?;
            state.terminal_labels.insert(slot, title);
            state.terminal_commands.insert(slot, command);
            state.terminal_launch_pending.push(slot);
            task.stage = Stage::Open;
            task.sessions.push(Assignment {
                pane: slot,
                epoch,
                focus: focus.to_owned(),
                provider: provider.label().into(),
                report: None,
            });
        }
        state.validate()?;
        Ok(())
    }
}

#[derive(Clone)]
pub struct Launch {
    pub tasks: Vec<Id>,
    pub provider: ChatKind,
    pub focus: String,
}

pub fn ids(values: &[Id]) -> String {
    values
        .iter()
        .map(|n| format!("#{n}"))
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn snapshot(config: &Config) -> Result<Value> {
    let _lock = crate::project_sync::transaction(config)?;
    let plan = Plan::load(config)?;
    let state = if folders::has_saved_model(config) {
        ProjectState::load(config)?
    } else {
        ProjectState::default()
    };
    let ranks = plan.ranks(&state)?;
    let queue = plan.sorted(&ranks);
    let suggested = plan.suggest(&state, &ranks, &queue);
    let tasks = queue
        .into_iter()
        .map(|task| {
            let rank = &ranks[&task.id];
            let chats = task.live(&state).map(|s| json!({
            "pane":s.pane+1,"label":state.terminal_labels.get(&s.pane),"provider":s.provider,
            "focus":s.focus,"report":s.report
        })).collect::<Vec<_>>();
            json!({"id":task.id,"goal":task.goal,"project":task.project,"title":task.title,
            "priority":task.priority,"effective_priority":rank.priority,"status":rank.status,
            "needs":task.needs,"waiting":rank.waiting,"unlocks":rank.unlocks,
            "brief":task.brief,"hold":task.hold,"source":task.source,"plan":task.plan,"chats":chats})
        })
        .collect::<Vec<_>>();
    let library = documents::Library::load(config)?.index(&state);
    Ok(json!({"revision":plan.revision,"tasks":tasks,"suggested":suggested, "library":library}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    state: Progress,
    note: String,
}

pub fn report(root: &Path, session: &str, value: Value) -> Result<Value> {
    let update: Report = serde_json::from_value(value)?;
    ensure!(
        !update.note.trim().is_empty() && plain(&update.note, 500),
        "Provide a short single-line progress note (500 characters maximum)"
    );
    let (workspace, suffix) = session.split_once(':').context("Missing assignment")?;
    let (task, epoch) = suffix.split_once(':').context("Missing chat identity")?;
    let config = crate::saved(workspace)?;
    ensure!(
        config.workspace == workspace && folders::root(&config).as_deref() == Some(root),
        "Folder changed"
    );
    let _lock = crate::project_sync::transaction(&config)?;
    let mut plan = Plan::load(&config)?;
    ensure!(folders::has_saved_model(&config), "Assignment has ended");
    let state = ProjectState::load(&config)?;
    let t = plan.task_mut(task.parse()?)?;
    ensure!(t.stage != Stage::Done, "Task is already complete");
    let link = t
        .sessions
        .iter_mut()
        .find(|s| s.epoch == epoch && s.current(&state))
        .context("Assignment has ended")?;
    let report = Some((update.state, update.note.clone()));
    if link.report != report {
        link.report = report;
        plan.commit(&config)?;
        crate::plans::progress(
            &config,
            plan.task(task.parse()?)?,
            epoch,
            update.state,
            &update.note,
        );
    }
    Ok(json!({"recorded":true,"revision":plan.revision}))
}
