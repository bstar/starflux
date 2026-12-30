//! Typed two-phase owner operations. Preview and confirm run the same
//! validation over private copies. Only confirm crosses a durable intent.
use super::*;
use super::{access::Session, history::Event, model::Model};
use crate::{
    categories::ChatKind,
    plan::{Stage, Status, dispatch::Launch},
};
use std::collections::BTreeSet;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    folder: String,
    plan: Id,
    expected: String,
    action: Intent,
}
#[derive(Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Intent {
    AcceptDocument,
    ApproveAnalysis,
    DiscardAnalysis,
    DecideGap {
        index: usize,
        resolved: bool,
        note: String,
    },
    PlanTickets {
        keys: Vec<String>,
        patch: board::Fields,
    },
    SetHold {
        task: Id,
        note: String,
    },
    SetPrerequisites {
        task: Id,
        needs: Vec<Id>,
    },
    CreateTasks {
        keys: Vec<String>,
    },
    ReleaseHold {
        task: Id,
        note: String,
    },
    AcceptResult {
        task: Id,
        evidence: Vec<String>,
    },
    Analyze {
        focus: String,
    },
    Assign {
        tasks: Vec<Id>,
        provider: String,
        focus: String,
    },
    Message {
        run: String,
        target: String,
        text: String,
        revise: bool,
    },
    Withdraw {
        run: String,
        target: String,
        operation: String,
    },
    Stop {
        run: String,
        target: String,
    },
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Confirm {
    confirmation_id: String,
    display_digest: String,
    operation_id: String,
}
pub(super) struct Preview {
    request: Request,
    hash: String,
    at: Instant,
}
struct Prepared {
    display: Value,
    mutation: Mutation,
    event: Event,
}
enum Mutation {
    Planning(board::Board),
    Library,
    Queue,
    Launch {
        analysis: bool,
        rows: Vec<bridge::Launch>,
    },
    Signal(Box<bridge::Signal>),
}
fn item(label: &str, body: &str) -> Value {
    json!({"label":label,"body":body})
}
fn detail(title: &str, text: &str, items: Vec<Value>) -> Value {
    json!({"title":title,"detail":text,"items":items})
}
fn note(text: &str) -> Result<()> {
    ensure!(
        !text.trim().is_empty()
            && text.chars().count() <= 500
            && !text.chars().any(char::is_control),
        "Provide a decision in 1–500 characters on one line"
    );
    Ok(())
}
fn plain(
    id: Id,
    task: Option<Id>,
    title: &str,
    body: &str,
    items: Vec<Value>,
    mutation: Mutation,
) -> Prepared {
    Prepared {
        display: detail(title, body, items),
        mutation,
        event: Event::new(id, task, None, "decision", title, body),
    }
}
fn current(m: &Model, id: Id) -> Result<&plan::analysis::Report> {
    let e = m.library.get(id)?;
    let doc = e.current.as_ref().context("Accept the document first")?;
    let report = e
        .analysis
        .accepted
        .as_ref()
        .context("Approve the analysis first")?;
    ensure!(
        report.complete && report.matches(doc),
        "The approved breakdown belongs to an earlier document"
    );
    Ok(report)
}
fn prepare(r: &Request, f: &Folder, m: &mut Model) -> Result<Prepared> {
    let id = r.plan;
    let mut planning = board::Board::load(f, m, id)?;
    ensure!(
        r.expected == m.version(id, &planning)?,
        "The plan, board, queue or assignment changed. Refresh and review again"
    );
    let e = m.library.get(id)?;
    ensure!(
        !e.filing.archived,
        "Restore this archived plan in STAR/FLUX first"
    );
    use Intent::*;
    Ok(match &r.action {
        AcceptDocument => {
            let draft = e
                .draft
                .as_ref()
                .context("Document proposal no longer available")?;
            let title = draft.title.clone();
            let lines = draft.outline().lines;
            m.library.accept(id)?;
            plain(
                id,
                None,
                "Accept document",
                &format!("{title} · {lines} lines. Earlier tasks are preserved."),
                vec![],
                Mutation::Library,
            )
        }
        ApproveAnalysis => {
            let entry = m.library.get_mut(id)?;
            let doc = entry.current.as_ref().context("Missing plan")?;
            ensure!(entry.draft.is_none(), "Review the document revision first");
            entry.analysis.accept(doc)?;
            entry.author = None;
            let report = entry.analysis.accepted.as_ref().unwrap();
            let uncovered = doc.outline().parts.len() - doc.outline().coverage(Some(report)).len();
            let message = format!(
                "{} proposals · {} gaps · {} holds · {uncovered} unmapped sections. This replaces the approved breakdown and resets gap decisions. The queue and open chats stay as they are.",
                report.tasks.len(),
                report.gaps.len(),
                report.tasks.iter().filter(|p| !p.hold.is_empty()).count()
            );
            plain(
                id,
                None,
                "Approve analysis",
                &message,
                vec![item("Assessment", &report.summary)],
                Mutation::Library,
            )
        }
        DiscardAnalysis => {
            ensure!(e.analysis.analyzing, "No analysis is pending");
            m.library.discard(id, false)?;
            plain(
                id,
                None,
                "Discard proposed analysis",
                "Keep the approved breakdown and existing tasks. The analyst loses submission access.",
                vec![],
                Mutation::Library,
            )
        }
        DecideGap {
            index,
            resolved,
            note: reason,
        } => {
            note(reason)?;
            let gap = current(m, id)?
                .gaps
                .get(*index)
                .context("Finding changed")?
                .clone();
            let decisions = &mut m.library.get_mut(id)?.analysis.resolved;
            ensure!(
                if *resolved {
                    decisions.insert(*index)
                } else {
                    decisions.remove(index)
                },
                "Decision already recorded"
            );
            plain(
                id,
                None,
                if *resolved {
                    "Resolve finding"
                } else {
                    "Reopen finding"
                },
                &format!("Finding {} · {reason}", index + 1),
                vec![item(&format!("Line {}", gap.line), &gap.finding)],
                Mutation::Library,
            )
        }
        PlanTickets { keys, patch } => {
            let mut items = patch
                .changes()?
                .into_iter()
                .map(|(k, v)| item(k, &v))
                .collect::<Vec<_>>();
            let changed = planning.edit(m, id, keys, patch)?;
            items.push(item("Tickets", &changed.join("\n")));
            plain(
                id,
                None,
                "Update ticket planning",
                &format!(
                    "Update {} ticket(s). The proposal, queue and assignments stay unchanged.",
                    changed.len()
                ),
                items,
                Mutation::Planning(planning),
            )
        }
        SetHold { task, note: reason } => {
            note(reason)?;
            let t = m.task(id, *task)?;
            ensure!(
                reason.chars().count() <= 256 && !reason.chars().any(char::is_control),
                "Use up to 256 characters for a blocker"
            );
            ensure!(
                t.hold.is_empty() && t.stage != Stage::Done,
                "Select an unfinished task without an existing hold"
            );
            let items = vec![item(&t.title, reason)];
            m.plan.task_mut(*task)?.hold = reason.to_owned();
            m.plan.ranks(&m.state)?;
            plain(
                id,
                Some(*task),
                "Place owner hold",
                &format!("Block new starts on task #{task}. Running agents continue. {reason}"),
                items,
                Mutation::Queue,
            )
        }
        SetPrerequisites { task, needs } => {
            let t = m.task(id, *task)?;
            ensure!(
                t.stage == Stage::Open && t.live(&m.state).next().is_none(),
                "Only unassigned open tasks can change prerequisites"
            );
            ensure!(needs.len() <= 64, "Use at most 64 prerequisites");
            let mut links = Vec::new();
            for key in needs {
                let prior = m.task(id, *key)?;
                links.push(format!("#{} · {}", prior.id, prior.title));
            }
            // Only replace links inside this plan. Retain prerequisites from
            // other plans, including hidden queue entries.
            let mut revised = needs.clone();
            let mut removed = Vec::new();
            for key in &t.needs {
                let prior = m.plan.task(*key)?;
                if prior.plan.as_ref().is_none_or(|link| link.id != id) {
                    revised.push(*key);
                    links.push(format!(
                        "#{} · {} (external, retained)",
                        prior.id, prior.title
                    ));
                } else if !needs.contains(key) {
                    removed.push(format!("#{} · {}", prior.id, prior.title));
                }
            }
            ensure!(
                t.needs.iter().copied().collect::<BTreeSet<_>>()
                    != revised.iter().copied().collect::<BTreeSet<_>>(),
                "No prerequisites changed"
            );
            if links.is_empty() {
                links.push("No prerequisites".into());
            }
            let mut items = vec![item(&format!("#{} · {}", t.id, t.title), &links.join("\n"))];
            if !removed.is_empty() {
                items.push(item("Remove", &removed.join("\n")));
            }
            m.plan.task_mut(*task)?.needs = revised;
            m.plan.ranks(&m.state)?;
            plain(
                id,
                Some(*task),
                "Update prerequisites",
                &format!(
                    "Recalculate readiness and inherited priority for task #{task} and its dependencies. No agents will start."
                ),
                items,
                Mutation::Queue,
            )
        }
        CreateTasks { keys } => {
            let report = current(m, id)?.clone();
            ensure!(
                !keys.is_empty() && keys.len() <= plan::LIMIT,
                "Choose proposals to create"
            );
            let selection: BTreeSet<_> = keys.iter().cloned().collect();
            ensure!(
                selection.len() == keys.len()
                    && selection
                        .iter()
                        .all(|k| report.tasks.iter().any(|t| &t.key == k)),
                "Unknown or repeated proposal"
            );
            let added = report.add_to(&mut m.plan, id, Some(&selection))?;
            ensure!(!added.is_empty(), "These tasks are already in the queue");
            let mut items = Vec::new();
            for &task in &added {
                let t = m.plan.task(task)?;
                let key = &t.plan.as_ref().unwrap().key;
                let via = if selection.contains(key) {
                    "selected"
                } else {
                    "prerequisite"
                };
                let held = if t.hold.is_empty() {
                    String::new()
                } else {
                    format!("\nHold · {}", t.hold)
                };
                items.push(item(
                    &format!("#{task} · {key} · {via}"),
                    &format!("{} · P{} · {}{held}", t.title, t.priority, t.scope()),
                ));
            }
            plain(
                id,
                None,
                "Create tasks",
                &format!(
                    "Add {} queue entries including missing prerequisites. Existing task IDs, edits and assignments remain unchanged. No agent will start.",
                    added.len()
                ),
                items,
                Mutation::Queue,
            )
        }
        ReleaseHold { task, note: reason } => {
            note(reason)?;
            let t = m.task(id, *task)?;
            ensure!(
                !t.hold.is_empty() && t.stage != Stage::Done,
                "No active owner hold"
            );
            let items = vec![item(&t.title, &t.hold)];
            m.plan.task_mut(*task)?.hold.clear();
            plain(
                id,
                Some(*task),
                "Release hold",
                &format!("Task #{task} · {reason}"),
                items,
                Mutation::Queue,
            )
        }
        AcceptResult { task, evidence } => {
            let t = m.task(id, *task)?;
            ensure!(
                m.plan.ranks(&m.state)?[task].status == Status::Review,
                "This result is not ready for review"
            );
            let live: BTreeSet<_> = t
                .live(&m.state)
                .map(|a| history::run_id(&a.epoch))
                .collect();
            let events = history::read(f)?;
            let selected: Vec<_> = events
                .iter()
                .filter(|b| {
                    b.plan == id
                        && b.task == Some(*task)
                        && b.proof.is_some()
                        && b.run.as_ref().is_some_and(|k| live.contains(k))
                })
                .collect();
            ensure!(
                !selected.is_empty() && evidence.iter().eq(selected.iter().map(|e| &e.id)),
                "Review all current evidence again"
            );
            let mut items = vec![item(&t.title, &t.brief)];
            for run in &live {
                if let Some(issue) = history::review_issue(run, events.iter()) {
                    bail!("{issue}");
                }
                ensure!(
                    !bridge::channel(f, run)?
                        .is_some_and(|c| c.pending.is_some() || (c.live() && c.phase != "idle")),
                    "Wait for the agent to finish its turn"
                );
            }
            for ev in selected {
                let p = ev.proof.as_ref().unwrap();
                items.push(item(
                    &format!("{} · {} · {}", p.name, p.outcome, p.revision),
                    &format!("{}\n{}", p.procedure, p.detail),
                ));
            }
            m.plan.task_mut(*task)?.stage = Stage::Done;
            plain(
                id,
                Some(*task),
                "Accept result",
                &format!(
                    "Mark task #{task} done and release eligible dependents. Leave the chat open."
                ),
                items,
                Mutation::Queue,
            )
        }
        Analyze { focus } => launch(id, m, None, ChatKind::Codex, focus)?,
        Assign {
            tasks,
            provider,
            focus,
        } => {
            let kind = match provider.as_str() {
                "codex" => ChatKind::Codex,
                "claude" => ChatKind::Claude,
                _ => bail!("Unsupported provider"),
            };
            launch(id, m, Some(tasks), kind, focus)?
        }
        Message {
            run,
            target,
            text,
            revise,
        } => signal(
            f,
            m,
            id,
            run,
            target,
            bridge::Delivery::Message {
                text: text.clone(),
                revise: *revise,
            },
        )?,
        Withdraw {
            run,
            target,
            operation,
        } => signal(
            f,
            m,
            id,
            run,
            target,
            bridge::Delivery::Withdraw {
                operation: operation.clone(),
            },
        )?,
        Stop { run, target } => signal(f, m, id, run, target, bridge::Delivery::Stop)?,
    })
}
fn signal(
    f: &Folder,
    m: &Model,
    id: Id,
    run: &str,
    target: &str,
    delivery: bridge::Delivery,
) -> Result<Prepared> {
    let signal = bridge::prepare(f, m, id, run, target, delivery)?;
    let text = signal.description();
    let items = signal
        .message()
        .map(|msg| vec![item("Exact message", msg)])
        .unwrap_or_default();
    let title = signal.title();
    Ok(Prepared {
        display: detail(title, &text, items),
        event: Event::new(id, signal.task, Some(run), "delivery", title, &text),
        mutation: Mutation::Signal(Box::new(signal)),
    })
}
fn launch(
    id: Id,
    m: &mut Model,
    tasks: Option<&Vec<Id>>,
    provider: ChatKind,
    focus: &str,
) -> Result<Prepared> {
    ensure!(
        folders::has_saved_model(&m.config),
        "Open this folder in STAR/FLUX first"
    );
    ensure!(
        m.config.host.is_none() && m.config.agent_mux.is_none(),
        "This folder lacks local terminal ownership"
    );
    let provider_bin = provider.id();
    ensure!(
        std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths)
            .filter(|p| p.is_absolute())
            .any(|dir| dir
                .join(provider_bin)
                .metadata()
                .is_ok_and(|m| m.is_file() && m.mode() & 0o111 != 0))),
        "{} is unavailable on the service PATH. Install it and restart Plans before assigning work",
        provider.label()
    );
    let base = m.state.clone();
    let capacity = base.free_terminal_slots().count();
    let root = folders::root(&m.config).context("Missing folder")?;
    let executable = crate::plugin_panes::launcher()?;
    let mut rows = Vec::new();
    let mut items = Vec::new();
    let analysis = tasks.is_none();
    let title = if analysis {
        "Start analysis"
    } else {
        "Assign work"
    };
    if let Some(tasks) = tasks {
        let approved = current(m, id)?;
        ensure!(
            !tasks.is_empty() && tasks.len() <= plan::dispatch::BATCH,
            "Select one to eight tasks"
        );
        let mut chosen = Vec::new();
        for task in tasks {
            let t = m.task(id, *task)?;
            if t.plan.as_ref().is_some_and(|link| {
                link.document != approved.document
                    || !approved.tasks.iter().any(|p| p.key == link.key)
            }) {
                items.push(item(&format!("Task #{task} · Earlier breakdown"),"This assignment uses the saved queue entry. Compare it with the current source before starting."));
            }
            if let Some(other) = m.plan.tasks.iter().find(|other| {
                other.id != t.id
                    && other.stage != Stage::Done
                    && (other.live(&base).next().is_some() || chosen.contains(&other.id))
                    && other.overlaps(t)
            }) {
                bail!("Task #{} overlaps #{} · {}", t.id, other.id, other.scope())
            }
            chosen.push(*task);
        }
        m.plan.prepare(
            &mut m.state,
            &m.config.workspace,
            &root,
            &executable,
            &Launch {
                tasks: tasks.clone(),
                provider,
                focus: focus.into(),
            },
        )?;
        for task in tasks {
            let t = m.task(id, *task)?;
            let a = t.sessions.last().context("Missing assignment")?;
            let mut prompt = m.plan.brief(*task, focus, &base)?;
            if provider == ChatKind::Codex {
                prompt.push_str(" Use report_evidence for each check or artifact, with the exact procedure, result and revision. Omit secrets and raw logs.");
            }
            rows.push(bridge::Launch::new(&m.config, id, Some(*task), a, prompt)?);
        }
    } else {
        m.library
            .prepare(&m.config, &mut m.state, provider, focus, Some(id), true)?;
        let a = m
            .library
            .get(id)?
            .author
            .as_ref()
            .context("Missing analyst")?;
        rows.push(bridge::Launch::new(
            &m.config,
            id,
            None,
            a,
            plan::analysis::brief(id, focus),
        )?);
    }
    // Add tabs to the shared model without changing anyone's split or selection.
    m.state.space = base.space;
    m.state.terminal = base.terminal;
    m.state.pane_tree = base.pane_tree;
    m.state.pane_zoom = base.pane_zoom;
    m.state.split_panes = base.split_panes;
    m.state.split = base.split;
    m.state.split_ratio = base.split_ratio;
    m.state.plugin_overlay = base.plugin_overlay;
    for row in &rows {
        ensure!(
            !m.config.externally_owned(row.pane)
                && m.config.adopted_terminal(row.pane).is_none()
                && !m.config.remote(row.pane),
            "A terminal is externally owned"
        );
        if provider == ChatKind::Codex {
            m.state
                .terminal_commands
                .insert(row.pane, row.command(&executable)?);
        }
        items.push(item(
            &format!(
                "{} · Chat {} · {}",
                provider.label(),
                row.pane + 1,
                row.task
                    .map_or_else(|| "Analysis".to_owned(), |n| format!("Task #{n}"))
            ),
            &row.prompt,
        ));
    }
    m.state.validate()?;
    let policy = match provider {
        ChatKind::Claude => "Native Claude permissions. Follow-up in the native chat.",
        _ if analysis => "Codex read-only sandbox. Approvals stay in the native chat.",
        _ => "Codex workspace-write sandbox. Approvals stay in the native chat.",
    };
    let text = format!(
        "{} · {} of {} free slots. {policy} Shared checkout. Provider usage may incur charges.",
        root.display(),
        rows.len(),
        capacity
    );
    let mut p = plain(
        id,
        None,
        title,
        &text,
        items,
        Mutation::Launch { analysis, rows },
    );
    p.event.note = format!(
        "{} · {} new chats",
        provider.label(),
        tasks.map_or(1, Vec::len)
    );
    Ok(p)
}

fn display_hash(request: &Request, display: &Value) -> Result<String> {
    Ok(digest(&serde_json::to_vec(&(request, display))?))
}
pub(super) fn preview(session: &Session, r: Request) -> Result<Value> {
    ensure!(session.owner, "Read-only browser");
    let f = session.folder(&r.folder)?;
    let c = f.writable()?;
    let _lock = crate::project_sync::transaction(&c)?;
    let mut m = Model::load(f)?;
    let proposed = prepare(&r, f, &mut m)?;
    let hash = display_hash(&r, &proposed.display)?;
    let confirmation = token();
    let payload = json!({"confirmation_id":confirmation,"display_digest":hash,"display":proposed.display,"seconds":120});
    let mut previews = session.previews.lock().unwrap();
    previews.retain(|_, v| v.at.elapsed() < Duration::from_secs(120));
    while previews.len() >= 12 {
        previews.pop_first();
    }
    previews.insert(
        confirmation,
        Preview {
            request: r,
            hash,
            at: Instant::now(),
        },
    );
    Ok(payload)
}
fn operation(id: &str) -> Result<PathBuf> {
    let uuid = uuid::Uuid::parse_str(id)?;
    ensure!(
        uuid.to_string() == id && uuid.get_version_num() == 4,
        "Use a unique operation ID"
    );
    Ok(runtime::private_directory(store()?.join("operations"))?.join(format!("{uuid}.json")))
}
fn persist(path: &Path, receipt: &Value) -> Result<()> {
    crate::automation::persist(path, &serde_json::to_vec(receipt)?)
}
fn load_receipt(session: &Session, path: &Path) -> Result<Value> {
    ensure!(session.owner, "Insufficient access");
    let data: Value = serde_json::from_slice(&fs::read(path).context("Unknown operation")?)?;
    let f = session.folder(data["folder"].as_str().unwrap_or(""))?;
    f.config()?;
    ensure!(
        data["scope"] == serde_json::to_value(f)?,
        "Operation belongs to another folder"
    );
    Ok(data)
}
fn public(mut record: Value) -> Value {
    for k in ["scope", "request", "actor"] {
        record.as_object_mut().unwrap().remove(k);
    }
    record
}
fn receipt_ids(f: &Folder, plan: Id) -> Result<Vec<String>> {
    let path = f.path()?.join(format!("recent-{plan}.json"));
    if !path.is_file() {
        return Ok(Vec::new());
    }
    ensure!(path.metadata()?.len() <= 8192, "Invalid receipt index");
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
fn index_receipt(f: &Folder, plan: Id, id: &str) -> Result<()> {
    let mut ids = receipt_ids(f, plan)?;
    ids.insert(0, id.into());
    ids.truncate(50);
    persist(&f.path()?.join(format!("recent-{plan}.json")), &json!(ids))
}
pub(super) fn recent(session: &Session, key: &str, plan: Id) -> Result<Value> {
    ensure!(session.owner, "Owner access required");
    let f = session.folder(key)?;
    f.config()?;
    let mut records = Vec::new();
    for id in receipt_ids(f, plan)? {
        if let Ok(r) = receipt(session, &id)
            && r["folder"] == key
            && r["plan"] == plan
        {
            records.push(r);
        }
    }
    Ok(json!({"receipts":records}))
}

// A read never replays an intent. When a writer exited between a durable
// change and its final receipt, report only facts that survived the crash.
pub(super) fn receipt(session: &Session, id: &str) -> Result<Value> {
    let path = operation(id)?;
    let mut data = load_receipt(session, &path)?;
    if !matches!(
        data["status"].as_str(),
        Some("unknown" | "queued" | "claimed")
    ) {
        return Ok(public(data));
    }
    let Some(_guard) = crate::project_sync::Transaction::try_acquire(path.with_extension("lock"))?
    else {
        return Ok(public(data));
    };
    let f = session.folder(data["folder"].as_str().context("Unknown folder")?)?;
    let _lock = crate::project_sync::transaction(&f.config()?)?;
    data = load_receipt(session, &path)?;
    if let Some(run) = data["run"].as_str() {
        let channel = bridge::channel(f, run)?;
        if matches!(data["status"].as_str(), Some("queued" | "claimed"))
            && !channel.is_some_and(|c| c.live())
        {
            data["status"] = json!("unknown");
            data["summary"] = json!(
                "Chat disconnected before acknowledgment. Inspect the conversation before retrying."
            );
        }
    } else if data["status"] == "unknown" {
        if let Some(rows) = data["rows"].as_array_mut() {
            let mut count = 0;
            for row in rows.iter_mut() {
                if row["status"] == "started" {
                    count += 1;
                } else if let Some(run) = row["run"].as_str()
                    && bridge::channel(f, run)?.is_some()
                {
                    row["status"] = json!("observed");
                    count += 1;
                } else {
                    row["status"] = json!("unverified");
                }
            }
            let total = rows.len();
            if count > 0 {
                data["status"] = json!(if count == total { "applied" } else { "partial" });
                data["summary"] = json!(format!(
                    "{count} of {total} starts confirmed from saved records. Inspect each chat. No launch was replayed."
                ));
            }
        } else if history::read(f)?.iter().any(|e| e.id == id) {
            data["status"] = json!("applied");
            data["summary"] = json!("The saved plan history confirms this decision.");
        }
    }
    Ok(public(data))
}
pub(super) fn delivery(id: &str, status: &str, summary: &str) -> Result<()> {
    let path = operation(id)?;
    let mut record: Value = serde_json::from_slice(&fs::read(&path)?)?;
    let from = record["status"].as_str().unwrap_or("");
    ensure!(
        matches!(
            (from, status),
            (
                "unknown" | "queued",
                "claimed" | "expired" | "withdrawn" | "rejected"
            ) | ("claimed", "acknowledged" | "rejected" | "unknown")
        ),
        "Message is no longer pending"
    );
    record["status"] = json!(status);
    record["summary"] = json!(summary);
    record["updated"] = json!(now());
    persist(&path, &record)
}

fn backup(f: &Folder, c: &Config) -> Result<()> {
    let dir = f.path()?.join("before-browser");
    if dir.join("manifest.json").is_file() {
        return Ok(());
    }
    let dir = runtime::private_directory(dir)?;
    let root = project_state::data_root()?;
    let mut files = Vec::new();
    for name in [
        format!("{}.plan.json", f.key),
        format!("{}.plan.documents.json", f.key),
        format!("{}.model.json", c.workspace),
        format!("{}.json", c.workspace),
        format!("{}.layout.json", c.workspace),
    ] {
        if root.join(&name).is_file() {
            let contents = fs::read(root.join(&name))?;
            let dest = dir.join(&name);
            crate::automation::persist(&dest, &contents)?;
            ensure!(
                contents == fs::read(&dest)?,
                "Could not verify the recovery copy"
            );
            files.push(json!({"file":name,"digest":digest(&contents)}));
        }
    }
    persist(
        &dir.join("manifest.json"),
        &json!({"folder":f,"time":now(),"files":files}),
    )
}
fn archive(f: &Folder, m: &Model, id: Id) -> Result<()> {
    let entry = m.library.get(id)?;
    let dir = runtime::private_directory(f.path()?.join("revisions"))?;
    let name = format!("plan-{id}-library-{}.json", m.library.revision);
    crate::automation::persist(&dir.join(name), &serde_json::to_vec(entry)?)
}
pub(super) fn commit(session: &Session, confirm: Confirm) -> Result<Value> {
    ensure!(
        session.owner && session.valid(),
        "Read-only or expired session"
    );
    let file = operation(&confirm.operation_id)?;
    let _unique = crate::project_sync::Transaction::acquire(file.with_extension("lock"))?;
    let request_hash = digest(&serde_json::to_vec(&confirm)?);
    if file.exists() {
        let old = load_receipt(session, &file)?;
        ensure!(
            old["request"] == request_hash,
            "Operation ID already used for another request"
        );
        return receipt(session, &confirm.operation_id);
    }
    let preview = session
        .previews
        .lock()
        .unwrap()
        .remove(&confirm.confirmation_id)
        .context("Expired or already used confirmation. Review again")?;
    ensure!(
        preview.at.elapsed() < Duration::from_secs(120) && preview.hash == confirm.display_digest,
        "Confirmation changed or expired"
    );
    let r = preview.request;
    let f = session.folder(&r.folder)?;
    let config = f.writable()?;
    let start = matches!(r.action, Intent::Analyze { .. } | Intent::Assign { .. });
    let _worktree = if start {
        crate::worktrees::ensure_allowed(&config)?
    } else {
        None
    };
    let guard = crate::project_sync::transaction(&config)?;
    f.writable()?;
    let mut m = Model::load(f)?;
    let prior = if start {
        Some((m.plan.clone(), m.library.clone()))
    } else {
        None
    };
    let mut prepared = prepare(&r, f, &mut m)?;
    ensure!(
        preview.hash == display_hash(&r, &prepared.display)?,
        "The proposed action changed. Review it again"
    );
    ensure!(
        session.valid() && preview.at.elapsed() < Duration::from_secs(120),
        "Pairing or confirmation expired"
    );
    backup(f, &config)?;
    if matches!(
        r.action,
        Intent::ApproveAnalysis | Intent::DiscardAnalysis | Intent::AcceptDocument
    ) {
        archive(f, &Model::load(f)?, r.plan)?;
    }
    let id = &confirm.operation_id;
    let mut record = json!({"operation_id":id,"actor":session.actor,"scope":f,"folder":r.folder,"plan":r.plan,
        "request":request_hash,"time":now(),"status":"unknown","summary":"Recovery required. Inspect this operation before retrying."});
    prepared.event.id = id.clone();
    record["title"] = json!(prepared.event.title);
    if let Some(run) = &prepared.event.run {
        record["run"] = json!(run);
    }
    let mut rows = Vec::new();
    if let Mutation::Launch { rows: batch, .. } = &prepared.mutation {
        record["rows"] = json!(
            batch
                .iter()
                .map(|l| l.receipt("reserved"))
                .collect::<Vec<_>>()
        );
    }
    index_receipt(f, r.plan, id)?;
    persist(&file, &record)?;
    let mut outcome = "applied";
    let mut summary = prepared.event.title.clone();
    match prepared.mutation {
        Mutation::Planning(planning) => planning.save(f, &m, r.plan)?,
        Mutation::Library => m.library.commit(&config)?,
        Mutation::Queue => m.plan.commit(&config)?,
        Mutation::Signal(signal) => {
            let (status, description) = signal.apply(f, &mut m, &session.actor, id)?;
            outcome = status;
            summary = description;
        }
        Mutation::Launch {
            analysis,
            rows: batch,
        } => {
            crate::folders::refresh(&config)?;
            for launch in &batch {
                launch.arm(f)?;
            }
            if analysis {
                m.library.commit(&config)?
            } else {
                m.plan.commit(&config)?
            }
            if let Err(e) = m.state.save(&config) {
                // A failed save can mean the model rename succeeded but a
                // notification failed. Only undo links if no epoch was published.
                let saved = ProjectState::load(&config)?;
                if batch
                    .iter()
                    .all(|l| saved.terminal_epochs.get(&l.pane) != Some(&l.epoch))
                {
                    let (mut plan, mut library) = prior.unwrap();
                    if analysis {
                        library.revision = m.library.revision;
                        library.commit(&config)?;
                    } else {
                        plan.revision = m.plan.revision;
                        plan.commit(&config)?;
                    }
                    for l in &batch {
                        l.disarm(f)?;
                    }
                    record["status"] = json!("not_applied");
                    record["summary"] = json!("No terminals were published. Review and try again.");
                    persist(&file, &record)?;
                    return Ok(public(record));
                }
                tracing::warn!(error=%e,"A terminal save needs reconciliation");
            }
            rows = batch;
        }
    }
    history::record(f, prepared.event);
    if !rows.is_empty() {
        drop(guard);
        let mut sent = 0;
        for (i, l) in rows.iter().enumerate() {
            // No terminal or provider I/O under the project transaction.
            let status = match l.start(f) {
                Ok(()) => {
                    sent += 1;
                    "started"
                }
                Err(e) => {
                    tracing::warn!(error=%e,"Plan terminal start needs inspection");
                    "unknown"
                }
            };
            record["rows"][i] = l.receipt(status);
            persist(&file, &record)?;
        }
        if sent != rows.len() {
            outcome = if sent == 0 { "unknown" } else { "partial" };
        }
        summary = format!(
            "{sent} of {} terminals started. Check each chat for provider status.",
            rows.len()
        );
    }
    record["status"] = json!(outcome);
    record["summary"] = json!(summary);
    record["updated"] = json!(now());
    persist(&file, &record)?;
    Ok(public(record))
}
