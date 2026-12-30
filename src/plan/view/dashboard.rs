//! A dashboard always refers to a single accepted plan. The HTML and cells
//! presentations share the same rows, selection, actions and status model.
use super::super::{analysis::Report, documents::Entry};
use super::*;

pub const TABS: [&str; 6] = [
    "Milestones",
    "Tasks",
    "Gaps",
    "Next steps",
    "Agents",
    "Coverage",
];

#[derive(Clone, Hash, Default)]
pub struct Dashboard {
    pub id: Id,
    pub tab: usize,
    pub group: Option<String>,
    pub status: Option<usize>,
    pub marked: BTreeSet<String>,
    pub published: bool,
}

#[derive(Serialize)]
pub struct Summary {
    pub id: Id,
    pub title: String,
    pub source: String,
    pub summary: String,
    pub phase: &'static str,
    pub tabs: [&'static str; 6],
    pub unmapped: usize,
    pub statuses: [usize; 5],
    pub selected: usize,
    pub unscheduled: usize,
    pub open_gaps: usize,
    pub group: Option<String>,
    pub status: Option<usize>,
    pub stale: bool,
    pub suggested: Vec<Id>,
    pub proposal: bool,
    pub attention: usize,
    pub next_steps: Vec<String>,
    pub issues: Vec<(usize, String, String)>,
    pub outline: Vec<(usize, String)>,
    pub ready: Vec<(usize, String)>,
}

impl Dashboard {
    pub fn new(id: Id) -> Self {
        Self {
            id,
            ..Default::default()
        }
    }

    pub fn report<'a>(&self, e: &'a Entry) -> Option<&'a Report> {
        if self.published {
            e.analysis.accepted.as_ref()
        } else {
            e.analysis.draft.as_ref().or(e.analysis.accepted.as_ref())
        }
    }

    fn matches_status(&self, status: Option<Status>) -> bool {
        self.status
            .is_none_or(|i| Status::ALL.get(i).copied() == status)
    }

    fn suggested(
        &self,
        plan: &Plan,
        state: &ProjectState,
        ranks: &Ranks,
        keys: &BTreeMap<&str, usize>,
    ) -> Vec<Id> {
        let queue = plan
            .sorted(ranks)
            .into_iter()
            .filter(|t| {
                t.plan
                    .as_ref()
                    .is_some_and(|l| l.id == self.id && keys.contains_key(l.key.as_str()))
            })
            .collect::<Vec<_>>();
        plan.suggest(state, ranks, &queue)
    }

    pub fn draw(
        &self,
        v: &mut View,
        e: &Entry,
        plan: &Plan,
        state: &ProjectState,
        health: &impl Fn(&Assignment) -> String,
    ) -> Result<()> {
        let b = Button::new;
        let doc = e.current.as_ref().context("Accept a plan first")?;
        let proposal = !self.published && e.analysis.draft.is_some();
        let report = self.report(e);
        let stale = report.is_some_and(|r| !r.matches(doc));
        let phase = if stale {
            "Plan changed"
        } else if proposal && report.is_some_and(|r| r.complete) {
            "Review analysis"
        } else if e.analysis.analyzing && !self.published {
            e.status(state)
        } else if report.is_some() {
            "Approved"
        } else {
            "Awaiting analysis"
        };
        let linked: Vec<_> = plan
            .tasks
            .iter()
            .filter(|t| t.plan.as_ref().is_some_and(|l| l.id == self.id))
            .collect();
        let tasks: BTreeMap<_, _> = linked
            .iter()
            .filter_map(|t| t.plan.as_ref().map(|l| (l.key.as_str(), *t)))
            .collect();
        let ranks = plan.ranks(state)?;
        let mut statuses = [0; 5];
        let mut chats = Vec::new();
        let mut attention = 0;
        for t in &linked {
            if let Some(i) = Status::ALL.iter().position(|s| *s == ranks[&t.id].status) {
                statuses[i] += 1;
            }
            for s in t.live(state) {
                let status = health(s);
                if matches!(
                    status.as_str(),
                    "Agent error" | "Needs input" | "Needs approval" | "Stopped"
                ) {
                    attention += 1;
                }
                chats.push((*t, s, status));
            }
        }
        let keys: BTreeMap<_, _> = report
            .into_iter()
            .flat_map(|r| r.tasks.iter().enumerate().map(|(i, t)| (t.key.as_str(), i)))
            .collect();
        let suggested = if proposal || stale {
            Vec::new()
        } else {
            self.suggested(plan, state, &ranks, &keys)
        };
        let outline = doc.outline();
        let coverage = outline.coverage(report);
        let unmapped = outline.parts.len() - coverage.len();
        let mut groups = Vec::new();
        let mut unscheduled = 0;
        if let Some(r) = report {
            for task in &r.tasks {
                if !groups.contains(&&task.milestone) {
                    groups.push(&task.milestone);
                }
                if !tasks.contains_key(task.key.as_str()) {
                    unscheduled += 1;
                }
            }
        }
        let gaps = report.map_or(0, |r| r.gaps.len());
        let open_gaps = gaps.saturating_sub(if proposal {
            0
        } else {
            e.analysis.resolved.len()
        });
        v.filter = self.tab;
        v.counts = vec![
            groups.len(),
            linked.len() + unscheduled,
            gaps,
            report.map_or(0, |r| r.recommendations.len()),
            chats.len(),
            outline.parts.len(),
        ];
        v.progress = (statuses[4], v.counts[1]);
        v.heading = Some(format!(
            "{phase}    /    {} of {} done    /    {}",
            v.progress.0,
            v.progress.1,
            quantity(open_gaps, "open gap")
        ));
        v.subtitle = doc.title.clone();
        v.hint = "Tab change view   ·   Enter open   ·   Space select   ·   Esc back".into();
        v.tools = vec![b("Plans", "back"), b("Read plan", "read")];
        if e.active(state).is_some() {
            v.tools.push(b("Open chat", "chat"));
        }
        if e.author.is_none() && !e.analysis.analyzing {
            v.tools.push(b(
                if report.is_some() {
                    "Analyze again"
                } else {
                    "Analyze plan"
                },
                "analyze",
            ));
        }
        if e.analysis.draft.is_some() && e.analysis.accepted.is_some() {
            v.tools.push(b(
                if self.published {
                    "View proposal"
                } else {
                    "View approved"
                },
                "compare",
            ));
        }
        if proposal && !stale && report.is_some_and(|r| r.complete) {
            v.tools.push(b("Review & approve", "approve"));
        }
        if !proposal && !stale && unscheduled > 0 {
            v.tools.push(Button::new(
                if self.marked.is_empty() {
                    format!("Create tasks ({unscheduled})")
                } else {
                    format!("Create selected ({})", self.marked.len())
                },
                "create-tasks",
            ));
        }
        if !self.marked.is_empty() {
            v.buttons.push(b("Clear selection", "clear"));
        }
        let summary = report.map(|r| r.summary.clone()).unwrap_or_else(|| {
            doc.markdown
                .lines()
                .map(str::trim)
                .find(|s| !s.is_empty() && !s.starts_with('#'))
                .unwrap_or(&doc.title)
                .chars()
                .take(300)
                .collect()
        });
        v.dashboard = Some(Summary {
            id: self.id,
            title: doc.title.clone(),
            source: doc.source.clone(),
            summary: summary.clone(),
            phase,
            tabs: TABS,
            unmapped,
            statuses,
            selected: self.marked.len(),
            unscheduled,
            open_gaps,
            group: self.group.clone().or_else(|| {
                self.status.map(|i| {
                    format!(
                        "{} tasks",
                        Status::ALL.get(i).map_or("Planned", |s| s.name())
                    )
                })
            }),
            status: self.status,
            stale,
            suggested: suggested.clone(),
            proposal,
            attention,
            next_steps: report
                .map(|r| r.recommendations.iter().take(3).cloned().collect())
                .unwrap_or_default(),
            issues: report
                .map(|r| {
                    r.gaps
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| proposal || !e.analysis.resolved.contains(i))
                        .take(3)
                        .map(|(i, g)| (i, format!("{:?}", g.severity), g.finding.clone()))
                        .collect()
                })
                .unwrap_or_default(),
            outline: if report.is_none() {
                outline
                    .parts
                    .iter()
                    .take(12)
                    .map(|s| (s.line, s.title.clone()))
                    .collect()
            } else {
                vec![]
            },
            ready: suggested
                .iter()
                .filter_map(|&id| plan.task(id).ok())
                .filter_map(|t| Some((*keys.get(t.plan.as_ref()?.key.as_str())?, t.title.clone())))
                .collect(),
        });
        v.empty = if report.is_none() {
            if e.analysis.analyzing {
                "Waiting for the analysis chat"
            } else {
                "Analyze this plan to see proposed work"
            }
        } else {
            [
                "No milestones in this batch",
                "No matching tasks",
                "No gaps reported",
                "No recommendations yet",
                "No agents assigned to tasks",
                "No document sections",
            ][self.tab]
        }
        .into();
        if stale {
            v.line(
                Tone::Warning,
                "This breakdown describes an earlier version. Analyze again to review the changes.",
            );
        }
        if self.tab == 5 {
            let empty = crate::plan::coverage::References::default();
            for i in v.window(outline.parts.len()) {
                let s = &outline.parts[i];
                let refs = coverage.get(&i).unwrap_or(&empty);
                let missing = !coverage.contains_key(&i);
                let label = if missing {
                    "No references".to_string()
                } else {
                    format!(
                        "{}  ·  {}",
                        quantity(refs.tasks.len(), "task"),
                        quantity(refs.gaps.len(), "gap")
                    )
                };
                v.rows.push(Row {
                    title: s.title.clone(),
                    meta: format!("Line {}  ·  {label}", s.line),
                    ..Row::default()
                });
                if v.selected == i {
                    v.line(Tone::Accent, format!("Line {}   /   {label}", s.line));
                    v.line(Tone::Title, &s.title);
                    v.line(Tone::Normal, &s.excerpt);
                    if missing && report.is_some() {
                        v.line(Tone::Warning,"No task or gap references this section. Check whether it needs work or is background.");
                    }
                    if let Some(r) = report {
                        for &at in &refs.tasks {
                            let task = &r.tasks[at];
                            v.link(
                                format!("{}  ·  {}", task.key, task.title),
                                format!("proposal:{at}"),
                            );
                        }
                        for &at in &refs.gaps {
                            v.link(
                                format!("Gap  ·  {}", r.gaps[at].finding),
                                format!("gap:{at}"),
                            );
                        }
                    }
                    v.buttons.push(b("Read section", "source"));
                }
            }
        } else if self.tab == 4 {
            for (task, s, signal) in &chats {
                v.rows.push(Row {
                    title: format!("{}  ·  Chat {}", s.provider, s.pane + 1),
                    meta: format!("{signal}  /  #{}  {}", task.id, task.title),
                    id: Some(task.id),
                    status: Some(ranks[&task.id].status),
                    ..Row::default()
                });
            }
            if let Some((task, s, signal)) = chats.get(v.selected) {
                v.line(
                    Tone::Accent,
                    format!("{}   /   Chat {}   /   {signal}", s.provider, s.pane + 1),
                );
                v.line(Tone::Title, &task.title);
                v.line(
                    Tone::Normal,
                    if s.focus.is_empty() {
                        &task.brief
                    } else {
                        &s.focus
                    },
                );
                if let Some((progress, note)) = &s.report {
                    v.line(Tone::Accent, format!("{progress:?}"));
                    v.line(Tone::Normal, note);
                }
                v.buttons.push(b("Open agent", "choose"));
                v.buttons.push(b("Open task", "task"));
            }
        } else if let Some(report) = report {
            match self.tab {
                0 => {
                    for (index, name) in groups.iter().enumerate() {
                        let parts = report
                            .tasks
                            .iter()
                            .filter(|t| &t.milestone == *name)
                            .collect::<Vec<_>>();
                        let count = parts.len();
                        let mut done = 0;
                        let mut blocked = 0;
                        let mut active = 0;
                        for t in &parts {
                            if let Some(real) = tasks.get(t.key.as_str()) {
                                match ranks[&real.id].status {
                                    Status::Done => done += 1,
                                    Status::Blocked => blocked += 1,
                                    Status::Active => active += 1,
                                    _ => {}
                                }
                            }
                        }
                        v.rows.push(Row {
                            title: name.to_string(),
                            meta: format!("{active} active  ·  {blocked} blocked"),
                            progress: Some((done, count)),
                            ..Row::default()
                        });
                        if v.selected == index {
                            v.line(
                                Tone::Accent,
                                format!("Milestone {:02}   /   {done} of {count} done", index + 1),
                            );
                            v.line(Tone::Title, *name);
                            for t in parts {
                                let status = tasks
                                    .get(t.key.as_str())
                                    .map_or(if proposal { "Proposed" } else { "Planned" }, |r| {
                                        ranks[&r.id].status.name()
                                    });
                                v.link(
                                    format!("P{}  ·  {status}  ·  {}", t.priority, t.title),
                                    format!("proposal:{}", keys[t.key.as_str()]),
                                );
                            }
                            v.buttons.push(b("View tasks", "choose"));
                        }
                    }
                }
                1 => {
                    if self.group.is_some() || self.status.is_some() {
                        v.buttons.push(b("All tasks", "all-tasks"));
                    }
                    for (idx, t) in report.tasks.iter().enumerate() {
                        let actual = tasks.get(t.key.as_str()).copied();
                        if self.group.as_ref().is_some_and(|g| g != &t.milestone)
                            || !self.matches_status(actual.map(|t| ranks[&t.id].status))
                        {
                            continue;
                        }
                        let pos = v.rows.len();
                        let mut row = if let Some(actual) = actual {
                            let mut row = Row::for_task(actual, &ranks[&actual.id]);
                            let live = actual
                                .live(state)
                                .map(|a| format!("{} {}", a.provider, a.pane + 1))
                                .collect::<Vec<_>>();
                            row.meta = format!(
                                "#{}  ·  {}  ·  {}",
                                actual.id,
                                if live.is_empty() {
                                    actual.scope().into()
                                } else {
                                    live.join(", ")
                                },
                                t.milestone
                            );
                            row
                        } else {
                            Row {
                                title: t.title.clone(),
                                meta: format!(
                                    "{}  ·  {}  ·  {}",
                                    t.key,
                                    if proposal { "Proposed" } else { "Planned" },
                                    t.milestone
                                ),
                                priority: Some(t.priority),
                                checked: (!proposal && !stale)
                                    .then(|| self.marked.contains(&t.key)),
                                ..Row::default()
                            }
                        };
                        row.proposal = Some(idx);
                        v.rows.push(row);
                        if pos == v.selected {
                            if let Some(real) = actual {
                                v.task(real, plan, &ranks, state, health, false);
                                if proposal
                                    || real
                                        .plan
                                        .as_ref()
                                        .is_some_and(|l| l.document != report.document)
                                {
                                    v.line(Tone::Warning,"Existing task retained. Check the new recommendation before continuing.");
                                    v.line(Tone::Normal, &t.brief);
                                    v.line(Tone::Normal, &t.acceptance);
                                }
                            } else {
                                v.line(
                                    Tone::Accent,
                                    format!(
                                        "{}  ·  P{}  ·  {}",
                                        t.key,
                                        t.priority,
                                        if t.project.is_empty() {
                                            "Whole folder"
                                        } else {
                                            &t.project
                                        }
                                    ),
                                );
                                v.line(Tone::Title, &t.title);
                                v.line(Tone::Normal, &t.brief);
                                v.line(Tone::Accent, "Acceptance criteria");
                                v.line(Tone::Normal, &t.acceptance);
                                if !t.hold.is_empty() {
                                    v.line(Tone::Warning, format!("On hold · {}", t.hold));
                                }
                            }
                            // Navigate the proposed dependency graph even before tasks exist.
                            if actual.is_none() || proposal {
                                for (label, related) in [
                                    (
                                        "Requires",
                                        t.needs
                                            .iter()
                                            .filter_map(|k| keys.get(k.as_str()).copied())
                                            .collect::<Vec<_>>(),
                                    ),
                                    (
                                        "Needed by",
                                        report
                                            .tasks
                                            .iter()
                                            .enumerate()
                                            .filter(|(_, p)| p.needs.contains(&t.key))
                                            .map(|(i, _)| i)
                                            .collect(),
                                    ),
                                ] {
                                    if !related.is_empty() {
                                        v.line(Tone::Muted, label);
                                    }
                                    for i in related {
                                        let p = &report.tasks[i];
                                        v.link(
                                            format!("{}  ·  {}", p.key, p.title),
                                            format!("proposal:{i}"),
                                        );
                                    }
                                }
                            }
                            if !stale {
                                v.buttons.push(b("Source", "source"));
                            }
                        }
                    }
                    // Keep older work visible even when an analyst retires a key.
                    if self.group.is_none() {
                        for t in &linked {
                            if t.plan
                                .as_ref()
                                .is_some_and(|l| !keys.contains_key(l.key.as_str()))
                                && self.matches_status(Some(ranks[&t.id].status))
                            {
                                let mut row = Row::for_task(t, &ranks[&t.id]);
                                row.meta = format!("Earlier breakdown  ·  #{}", t.id);
                                if v.rows.len() == v.selected {
                                    v.task(t, plan, &ranks, state, health, false);
                                }
                                v.rows.push(row);
                            }
                        }
                    }
                    if let Some(id) = v.rows.get(v.selected).and_then(|r| r.id) {
                        let status = ranks[&id].status;
                        if !matches!(status, Status::Blocked | Status::Done)
                            && !stale
                            && !proposal
                            && v.rows[v.selected].proposal.is_some()
                        {
                            v.buttons.push(b(
                                if status == Status::Ready {
                                    "Assign agent"
                                } else {
                                    "Add agent"
                                },
                                "launch",
                            ));
                        }
                        v.buttons.push(b("Open task", "task"));
                        if status != Status::Blocked {
                            v.buttons.push(b(
                                if status == Status::Done {
                                    "Reopen"
                                } else {
                                    "Mark done"
                                },
                                "done",
                            ));
                        }
                        if matches!(status, Status::Ready | Status::Active) {
                            v.buttons.push(b("Review", "review"));
                        }
                    }
                }
                2 => {
                    for (index, gap) in report.gaps.iter().enumerate() {
                        let resolved = !proposal && e.analysis.resolved.contains(&index);
                        v.rows.push(Row {
                            title: gap.finding.clone(),
                            meta: format!(
                                "{:?}  ·  {}",
                                gap.severity,
                                if resolved { "Resolved" } else { "Open" }
                            ),
                            ..Row::default()
                        });
                        if index == v.selected {
                            v.line(
                                if resolved {
                                    Tone::Success
                                } else {
                                    Tone::Warning
                                },
                                format!(
                                    "{:?}   /   {}",
                                    gap.severity,
                                    if resolved {
                                        "Resolved"
                                    } else {
                                        "Open decision"
                                    }
                                ),
                            );
                            v.line(Tone::Title, &gap.finding);
                            v.line(Tone::Accent, "Recommended response");
                            v.line(Tone::Normal, &gap.recommendation);
                            if !proposal && !stale {
                                v.buttons.push(b(
                                    if resolved {
                                        "Reopen gap"
                                    } else {
                                        "Resolve gap"
                                    },
                                    "resolve",
                                ));
                            }
                            if gap.line > 0 && !stale {
                                v.buttons.push(b("Source", "source"));
                            }
                        }
                    }
                }
                3 => {
                    for (index, rec) in report.recommendations.iter().enumerate() {
                        v.rows.push(Row {
                            title: rec.clone(),
                            meta: format!("Recommendation {:02}", index + 1),
                            ..Row::default()
                        });
                        if index == v.selected {
                            v.line(Tone::Accent, format!("Recommendation {:02}", index + 1));
                            v.line(Tone::Title, rec);
                            v.line(Tone::Muted, "Assessment");
                            v.line(Tone::Normal, &summary);
                        }
                    }
                }
                _ => unreachable!(),
            }
        }
        if v.rows.is_empty() {
            v.line(Tone::Title, &doc.title);
            v.line(Tone::Normal, &summary);
            if report.is_none() {
                v.line(Tone::Accent, "Analysis and task breakdown");
                v.line(Tone::Normal,"Review milestones, risks and dependencies before creating tasks or assigning agents.");
            }
        }
        if !suggested.is_empty() && !proposal && !stale && matches!(self.tab, 0 | 3 | 4) {
            v.line(Tone::Accent, "Ready to start");
            for &id in &suggested {
                let task = plan.task(id)?;
                if let Some(i) = task.plan.as_ref().and_then(|l| keys.get(l.key.as_str())) {
                    v.link(format!("#{id}  ·  {}", task.title), format!("proposal:{i}"));
                }
            }
            v.buttons.push(Button::new(
                format!("Assign suggested ({})", suggested.len()),
                "suggest",
            ));
        }
        if e.analysis.analyzing {
            v.buttons.push(b("Discard analysis", "discard"));
        }
        Ok(())
    }
}
