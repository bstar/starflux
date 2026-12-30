//! Dashboard actions use the same revision and epoch checks as the task
//! queue. Layout (HTML or cells) never grants a capability.
use super::document_ui::page;
use super::*;
use crate::plan::view::{
    dashboard::{Dashboard, TABS},
    reader::{Edition, Paper},
};

fn switch(provider: &mut ChatKind) {
    *provider = if *provider == ChatKind::Claude {
        ChatKind::Codex
    } else {
        ChatKind::Claude
    };
}

impl Workspace {
    pub(super) fn dashboard_command(
        &mut self,
        config: &Config,
        b: &mut Board,
        fields: &mut Fields,
        v: &View,
        command: &str,
    ) -> Result<bool> {
        let state = self.plan_state(&b.folder).context("Folder closed")?;
        let Mode::Documents(desk) = &mut b.mode else {
            unreachable!()
        };
        let field = fields[0].1.text().trim();
        let library = &desk.library;
        match &mut desk.page {
            Page::Analyze(id, provider) => {
                if command == "provider" {
                    switch(provider);
                } else if command == "confirm" {
                    let mut copy = library.clone();
                    self.launch_folder_chats(config, |state| {
                        copy.prepare(config, state, *provider, field, Some(*id), true)?;
                        copy.commit(config)
                    })?;
                    return Ok(true);
                } else if command == "choose" {
                    b.notice = "Choose Start analysis or press Ctrl+Enter".into();
                }
            }
            Page::Assign(request) => {
                if command == "provider" {
                    switch(&mut request.provider);
                } else if command == "confirm" {
                    let mut request = request.clone();
                    request.focus = field.into();
                    let _lock = crate::project_sync::transaction(config)?;
                    ensure!(
                        !library.changed(config)?,
                        "Plan changed. Go back and review again"
                    );
                    self.launch_plan(config, &b.plan, &request)?;
                    return Ok(true);
                } else if command == "choose" {
                    b.expanded = !b.expanded;
                    b.offset = 0;
                }
            }
            Page::Approve(id) if command == "confirm" => {
                let id = *id;
                let mut copy = library.clone();
                let e = copy.get_mut(id)?;
                e.analysis
                    .accept(e.current.as_ref().context("Missing plan")?)?;
                e.author = None;
                copy.commit(config)?;
                desk.library = copy;
                desk.history.clear();
                desk.page = Page::Dashboard(Dashboard::new(id));
                b.cursor = 0;
                b.offset = 0;
                b.notice = "Analysis approved. Choose tasks to create.".into();
            }
            Page::Publish { id, preview, added } if command == "confirm" => {
                let _lock = crate::project_sync::transaction(config)?;
                ensure!(
                    !library.changed(config)?,
                    "Plan changed. Review the updated analysis"
                );
                let id = *id;
                let mut plan = (**preview).clone();
                plan.commit(config)?;
                b.notice = format!(
                    "Created {}. No agents started.",
                    plan::view::quantity(added.len(), "task")
                );
                b.plan = plan;
                desk.history.clear();
                desk.page = Page::Dashboard(Dashboard {
                    tab: 1,
                    ..Dashboard::new(id)
                });
                b.cursor = 0;
                b.offset = 0;
                b.expanded = false;
            }
            Page::Dashboard(d) => {
                let id = d.id;
                let e = library.get(id)?;
                let doc = e.current.as_ref().context("Missing plan")?;
                let row = || {
                    v.row()
                        .and_then(|row| row.id)
                        .context("Select a created task")
                };
                let report = || d.report(e).context("Request an analysis first");
                let summary = v.dashboard.as_ref().context("Dashboard unavailable")?;
                let accepted = || -> Result<&plan::analysis::Report> {
                    ensure!(
                        !summary.proposal && !summary.stale,
                        "Approve the latest analysis first"
                    );
                    report()
                };
                let at = v.selected;
                if command.starts_with("filter:")
                    || command.starts_with("status:")
                    || matches!(command, "next" | "prev" | "all-tasks")
                {
                    let len = TABS.len();
                    let status = command
                        .strip_prefix("status:")
                        .map(str::parse::<usize>)
                        .transpose()?;
                    ensure!(
                        status.is_none_or(|i| i <= Status::ALL.len()),
                        "Invalid status"
                    );
                    d.tab = match command {
                        "next" => (d.tab + 1) % len,
                        "prev" => (d.tab + len - 1) % len,
                        "all-tasks" => 1,
                        _ if status.is_some() => 1,
                        _ => {
                            let n = command[7..].parse()?;
                            ensure!(n < len, "Invalid dashboard tab");
                            n
                        }
                    };
                    d.group = None;
                    d.status = status;
                    b.cursor = 0;
                    b.offset = 0;
                    b.expanded = false;
                    return Ok(false);
                }
                if let Some((kind, raw)) = command.split_once(':')
                    && matches!(kind, "proposal" | "gap" | "outline" | "advice" | "related")
                {
                    let n = if kind == "related" {
                        let target = raw.parse()?;
                        let link = b
                            .plan
                            .task(target)?
                            .plan
                            .as_ref()
                            .filter(|l| l.id == id)
                            .context("Task changed")?;
                        report()?
                            .tasks
                            .iter()
                            .position(|t| t.key == link.key)
                            .context("Check earlier work in Tasks")?
                    } else {
                        raw.parse::<usize>()?
                    };
                    let (tab, len) = match kind {
                        "related" | "proposal" => (1, report()?.tasks.len()),
                        "gap" => (2, report()?.gaps.len()),
                        "advice" => (3, report()?.recommendations.len()),
                        _ => (5, doc.outline().parts.len()),
                    };
                    ensure!(n < len, "Reference unavailable");
                    d.tab = tab;
                    d.group = None;
                    d.status = None;
                    b.cursor = n;
                    b.offset = 0;
                    b.expanded = false;
                    return Ok(false);
                }
                match command {
                    "analyze" => {
                        ensure!(
                            e.author.is_none(),
                            "Review or discard the existing proposal first"
                        );
                        *fields = vec![input("Focus", "")];
                        page(b, Page::Analyze(id, ChatKind::Codex));
                    }
                    "approve" => {
                        ensure!(
                            summary.proposal && !summary.stale && report()?.complete,
                            "Wait for a complete analysis of the current plan"
                        );
                        page(b, Page::Approve(id))
                    }
                    "discard" if e.analysis.analyzing => page(b, Page::Discard(id)),
                    "chat" => {
                        let chat = e.active(state).context("Analysis chat has ended")?.clone();
                        self.open_plan_chat(config, &chat)?;
                        return Ok(true);
                    }
                    "compare" if e.analysis.draft.is_some() && e.analysis.accepted.is_some() => {
                        *d = Dashboard {
                            published: !d.published,
                            ..Dashboard::new(id)
                        };
                        b.cursor = 0;
                        b.offset = 0;
                        b.expanded = false;
                    }
                    "read" | "source" => {
                        let line = if command == "read" {
                            1
                        } else if d.tab == 5 {
                            doc.outline()
                                .parts
                                .get(at)
                                .context("Select a section")?
                                .line
                        } else {
                            ensure!(!summary.stale, "This reference is from an older document");
                            let r = report()?;
                            match d.tab {
                                1 => v
                                    .row()
                                    .and_then(|row| r.tasks.get(row.proposal?))
                                    .map(|t| t.line),
                                2 => r.gaps.get(at).map(|g| g.line),
                                _ => None,
                            }
                            .context("No line reference")?
                        };
                        let mut paper = Paper::new(doc.clone(), Edition::Current(id));
                        let cursor = if command == "source" {
                            paper.cite(line)
                        } else {
                            0
                        };
                        page(b, Page::Read(Box::new(paper)));
                        b.cursor = cursor;
                        b.expanded = v.layout.narrow();
                        if command == "source" {
                            b.notice = format!("Plan source · line {line}");
                        }
                    }
                    "choose" if d.tab == 0 && !v.rows.is_empty() => {
                        d.group = Some(v.row().context("Choose a milestone")?.title.clone());
                        d.tab = 1;
                        b.cursor = 0;
                        b.offset = 0;
                        b.expanded = false;
                    }
                    "choose" if d.tab == 4 => {
                        let chat = b
                            .plan
                            .tasks
                            .iter()
                            .filter(|t| t.plan.as_ref().is_some_and(|l| l.id == id))
                            .flat_map(|t| t.live(state))
                            .nth(at)
                            .context("Agent no longer available")?
                            .clone();
                        self.open_plan_chat(config, &chat)?;
                        return Ok(true);
                    }
                    "choose" => {
                        b.expanded = !b.expanded;
                        b.offset = 0;
                    }
                    "resolve" if d.tab == 2 => {
                        ensure!(at < accepted()?.gaps.len(), "Choose a gap");
                        let mut copy = library.clone();
                        let resolved = &mut copy.get_mut(id)?.analysis.resolved;
                        if !resolved.remove(&at) {
                            resolved.insert(at);
                        }
                        copy.commit(config)?;
                        desk.library = copy;
                    }
                    "clear" => d.marked.clear(),
                    action if d.tab == 1 && (action == "check" || action.starts_with("check:")) => {
                        let n = action
                            .strip_prefix("check:")
                            .map(str::parse)
                            .transpose()?
                            .unwrap_or(at);
                        let i = n
                            .checked_sub(v.start)
                            .and_then(|p| v.rows.get(p))
                            .and_then(|r| r.proposal)
                            .context("Choose a visible task")?;
                        let key = accepted()?
                            .tasks
                            .get(i)
                            .context("Choose a proposed task")?
                            .key
                            .clone();
                        ensure!(
                            !b.plan.tasks.iter().any(|t| t
                                .plan
                                .as_ref()
                                .is_some_and(|l| l.id == id && l.key == key)),
                            "This task is already in the queue"
                        );
                        if !d.marked.remove(&key) {
                            d.marked.insert(key);
                        }
                        b.cursor = n;
                        b.offset = 0;
                    }
                    "create-tasks" => {
                        let r = accepted()?;
                        let mut queue = b.plan.clone();
                        let select = (!d.marked.is_empty()).then_some(&d.marked);
                        let added = r.add_to(&mut queue, id, select)?;
                        ensure!(!added.is_empty(), "All selected work is already in Tasks");
                        page(
                            b,
                            Page::Publish {
                                id,
                                preview: Box::new(queue),
                                added,
                            },
                        );
                    }
                    action if action.starts_with("jump:") => {
                        let n = action[5..].parse()?;
                        let current = b.plan.task(row()?)?;
                        let target = b.plan.task(n)?;
                        ensure!(
                            current.needs.contains(&n) || target.needs.contains(&current.id),
                            "Task dependency changed"
                        );
                        *b = Board::new(config, Some(n), true)?;
                        *fields = vec![input("Search tasks", "")];
                    }
                    "task" => {
                        let n = row()?;
                        ensure!(
                            b.plan.task(n)?.plan.as_ref().is_some_and(|l| l.id == id),
                            "Task changed"
                        );
                        *b = Board::new(config, Some(n), true)?;
                        *fields = vec![input("Search tasks", "")];
                    }
                    "done" | "review" if d.tab == 1 => {
                        let n = row()?;
                        ensure!(
                            b.plan.task(n)?.plan.as_ref().is_some_and(|l| l.id == id),
                            "Task changed"
                        );
                        change_task(b, config, state, n, command)?;
                    }
                    "launch" | "suggest" => {
                        let r = accepted()?;
                        let tasks = if command == "suggest" {
                            summary.suggested.clone()
                        } else {
                            vec![row()?]
                        };
                        ensure!(
                            !tasks.is_empty() && tasks.len() <= BATCH,
                            "No ready tasks in this plan"
                        );
                        ensure!(
                            state.free_terminal_slots().count() >= tasks.len(),
                            "Not enough free chat slots"
                        );
                        let ranks = b.plan.ranks(state)?;
                        for &n in &tasks {
                            let actual = b.plan.task(n)?;
                            ensure!(
                                actual.plan.as_ref().is_some_and(
                                    |l| l.id == id && r.tasks.iter().any(|t| t.key == l.key)
                                ),
                                "Review work from the earlier breakdown in Tasks"
                            );
                            ensure!(
                                !matches!(ranks[&n].status, Status::Blocked | Status::Done),
                                "Resolve blockers or reopen this task first"
                            );
                        }
                        *fields = vec![input("Agent focus", "")];
                        page(
                            b,
                            Page::Assign(Launch {
                                tasks,
                                provider: ChatKind::Codex,
                                focus: String::new(),
                            }),
                        );
                        b.expanded = v.layout.narrow();
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(false)
    }
}
