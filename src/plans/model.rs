//! The web projection is deliberately smaller than ProjectState. In particular,
//! it never serializes executable paths, terminal commands, epochs or argv.
use super::*;
use crate::plan::{Assignment, analysis, documents::Entry};
use std::collections::BTreeSet;

pub(super) struct Model {
    pub config: Config,
    pub state: ProjectState,
    pub library: Library,
    pub plan: Plan,
}
impl Model {
    /// Called under the native project transaction.
    pub fn load(f: &Folder) -> Result<Self> {
        let config = f.config()?;
        let state = if folders::has_saved_model(&config) {
            ProjectState::load(&config)?
        } else {
            ProjectState::default()
        };
        Ok(Self {
            library: Library::load(&config)?,
            plan: Plan::load(&config)?,
            config,
            state,
        })
    }
    pub fn version(&self, id: Id, planning: &board::Board) -> Result<String> {
        let e = self.library.get(id)?;
        let document = e.current.as_ref().map(analysis::fingerprint);
        Ok(digest(&serde_json::to_vec(&(
            self.library.revision,
            self.plan.revision,
            planning.revision,
            id,
            document,
            &self.state.terminal_epochs,
            &self.state.terminals,
            &self.state.reserved_slots,
            &self.state.terminal_plugins,
        ))?))
    }
    pub fn task(&self, id: Id, task: Id) -> Result<&plan::Task> {
        let t = self.plan.task(task)?;
        ensure!(
            t.plan.as_ref().is_some_and(|l| l.id == id),
            "Task belongs to a different plan"
        );
        Ok(t)
    }
    pub fn binding(&self, id: Id, run: &str) -> Result<(Option<Id>, &Assignment)> {
        if let Some(a) = self
            .library
            .get(id)?
            .active(&self.state)
            .filter(|a| history::run_id(&a.epoch) == run)
        {
            return Ok((None, a));
        }
        for t in self
            .plan
            .tasks
            .iter()
            .filter(|t| t.plan.as_ref().is_some_and(|l| l.id == id))
        {
            if let Some(a) = t
                .live(&self.state)
                .find(|a| history::run_id(&a.epoch) == run)
            {
                return Ok((Some(t.id), a));
            }
        }
        bail!("Assignment ended or its terminal was replaced")
    }
}
fn name(c: &Config) -> String {
    c.label
        .clone()
        .filter(|n| !n.trim().is_empty())
        .or_else(|| folders::root(c)?.file_name()?.to_str().map(str::to_owned))
        .unwrap_or_else(|| c.workspace.clone())
}
fn heading(f: &Folder, c: &Config) -> Value {
    json!({"id":f.key,"name":name(c),"collection":c.collection})
}
pub(super) fn catalogue(session: &access::Session) -> Result<Value> {
    let mut list = Vec::new();
    for f in &session.folders {
        let Ok(c) = f.config() else { continue };
        let _lock = crate::project_sync::transaction(&c)?;
        let mut folder = heading(f, &c);
        match Library::load(&f.config()?) {
            Ok(lib)=>folder["plans"]=json!(lib.entries.iter().map(|e|json!({"id":e.id,
                "title":e.current.as_ref().map_or_else(||e.title(),|d|&d.title),"archived":e.filing.archived,
                "review":e.analysis.draft.is_some() || e.draft.is_some()})).collect::<Vec<_>>()),
            Err(_)=>{folder["plans"]=json!([]);folder["error"]=json!("Library unavailable");}
        }
        list.push(folder);
    }
    Ok(json!({"folders":list}))
}
pub(super) fn cursor(f: &Folder, c: &Config) -> Result<String> {
    let root = project_state::data_path();
    let data = f.path()?;
    let mut hash = Sha256::new();
    for file in [
        root.join(format!("{}.plan.json", f.key)),
        root.join(format!("{}.plan.documents.json", f.key)),
        root.join(format!("{}.model.json", c.workspace)),
        root.join(format!("{}.agents.json", c.workspace)),
        root.join(format!("{}.folder.json", c.workspace)),
        root.join(format!("{}.json", c.workspace)),
        data.join("events.json"),
        data.join("boards"),
        data.join("live"),
    ] {
        match fs::symlink_metadata(file) {
            Ok(m) => hash.update(format!(
                "{}-{}-{}-{};",
                m.ino(),
                m.len(),
                m.mtime(),
                m.mtime_nsec()
            )),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => hash.update(b"-"),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(format!("{:x}", hash.finalize())[..24].to_string())
}

fn run(
    f: &Folder,
    m: &Model,
    a: &Assignment,
    task: Option<Id>,
    records: &[crate::agent_state::Record],
    owner: bool,
) -> Result<Value> {
    let key = history::run_id(&a.epoch);
    let active = a.current(&m.state);
    let pending = active && m.state.terminal_launch_pending.contains(&a.pane);
    let native = active
        .then(|| {
            records
                .iter()
                .filter(|r| r.pane == a.pane && r.report.epoch.as_ref() == Some(&a.epoch))
                .max_by_key(|r| r.observed_ms)
        })
        .flatten();
    let channel = if active {
        bridge::channel(f, &key)?
    } else {
        None
    };
    let connected = channel.as_ref().is_some_and(|r| r.live());
    let phase = if !active {
        "ended"
    } else if pending {
        "starting"
    } else if let Some(ch) = &channel {
        if connected || ch.phase == "ended" {
            ch.phase.as_str()
        } else if ch.phase == "starting" && now().saturating_sub(ch.time) < 60_000 {
            "starting"
        } else {
            "offline"
        }
    } else {
        "native"
    };
    Ok(
        json!({"id":key,"task":task,"pane":a.pane+1,"provider":a.provider,"focus":a.focus,
        "active":active,"phase":phase,"report":a.report,
        "native":native.map(|r|json!({"state":r.report.state,"observed":r.observed_ms})),
        "target":channel.as_ref().filter(|_|owner && connected).map(|c|&c.generation),
        "question":channel.as_ref().filter(|_|connected).and_then(|c|c.question.as_ref()),
        "queued":channel.as_ref().and_then(|c|c.pending.as_ref()),
        "updated":channel.as_ref().map(|c|c.time)}),
    )
}

fn totals(e: &Entry) -> Value {
    let summary = |report: Option<&analysis::Report>| {
        let d = e.current.as_ref()?;
        let outline = d.outline();
        let mapped = outline.coverage(report);
        Some(json!({"sections":outline.parts.len(),"mapped":mapped.len(),
            "current":report.is_some_and(|r|r.matches(d))}))
    };
    json!({"draft":summary(e.analysis.draft.as_ref()),"accepted":summary(e.analysis.accepted.as_ref())})
}
pub(super) fn snapshot(f: &Folder, id: Id, owner: bool) -> Result<Value> {
    let config = f.config()?;
    let _lock = crate::project_sync::transaction(&config)?;
    let m = Model::load(f)?;
    let stamp = cursor(f, &m.config)?;
    let planning = board::Board::load(f, &m, id)?;
    let e = m.library.get(id)?;
    let editable =
        owner && !e.filing.archived && !crate::portfolio_agent::locked(&m.config.workspace);
    let mut runs = Vec::new();
    let records = crate::agent_state::records(&m.config).unwrap_or_default();
    let mut author = None;
    if let Some(a) = &e.author {
        let summary = run(f, &m, a, None, &records, editable)?;
        author = Some(summary["id"].clone());
        runs.push(summary);
    }
    let ranks = m.plan.ranks(&m.state)?;
    let belongs = |t: &plan::Task| t.plan.as_ref().is_some_and(|l| l.id == id);
    let queue = m
        .plan
        .sorted(&ranks)
        .into_iter()
        .filter(|t| belongs(t))
        .collect::<Vec<_>>();
    let suggested = m.plan.suggest(&m.state, &ranks, &queue);
    let mut tasks = Vec::new();
    let mut outside = BTreeSet::new();
    for task in queue {
        let rank = &ranks[&task.id];
        for a in &task.sessions {
            runs.push(run(f, &m, a, Some(task.id), &records, editable)?);
        }
        let conflicts = m
            .plan
            .tasks
            .iter()
            .filter(|t| {
                t.id != task.id
                    && t.stage != plan::Stage::Done
                    && t.live(&m.state).next().is_some()
                    && t.overlaps(task)
            })
            .map(|t| t.id)
            .collect::<Vec<_>>();
        outside.extend(task.needs.iter().copied());
        tasks.push(json!({"id":task.id,"title":task.title,"milestone":task.goal,"project":task.project,
            "priority":task.priority,"brief":task.brief,"hold":task.hold,"link":task.plan,"needs":task.needs,
            "stage":task.stage,"rank":rank,"conflicts":conflicts}));
    }
    let external = m
        .plan
        .tasks
        .iter()
        .filter(|t| !belongs(t) && outside.contains(&t.id))
        .map(|t| json!({"id":t.id,"status":ranks[&t.id].status,"title":t.title}))
        .collect::<Vec<_>>();
    let history = history::read(f)?
        .into_iter()
        .filter(|ev| ev.plan == id)
        .collect::<Vec<_>>();
    for run in &mut runs {
        if run["task"].is_number() && run["active"] == true {
            let issue = if !run["queued"].is_null()
                || matches!(
                    run["phase"].as_str(),
                    Some("starting" | "working" | "question" | "approval" | "native_input")
                ) {
                Some("Wait for this chat to finish its turn")
            } else {
                history::review_issue(run["id"].as_str().unwrap(), history.iter())
            };
            run["review_issue"] = json!(issue);
        }
    }
    let document = e.current.as_ref().map(|d| {
        let outline = d.outline();
        json!({"title":d.title,"source":d.source,"digest":outline.digest,"lines":outline.lines,
            "sections":outline.parts.iter().map(|s|(&s.line,&s.title)).collect::<Vec<_>>()})
    });
    Ok(
        json!({"version":1,"time":now(),"folder":heading(f,&m.config),"cursor":stamp,"revision":m.version(id,&planning)?,"planning":planning,
        "queue_revision":m.plan.revision,"library_revision":m.library.revision,"id":id,"title":e.title(),
        "document":document,"draft_document":e.draft,"coverage":totals(e),"analysis":e.analysis,
        "archived":e.filing.archived,"status":e.status(&m.state),"author":author,"editable":editable,
        "tasks":tasks,"external":external,"suggested":suggested,"slots":m.state.free_terminal_slots().count(),
        "runs":runs,"events":history}),
    )
}
pub(super) fn source(f: &Folder, id: Id, hash: &str, at: usize) -> Result<Value> {
    let mut value =
        plan::documents::read(&f.config()?, json!({"id":id,"offset":at,"limit":65536}))?;
    ensure!(
        value["sha256"] == hash,
        "Plan changed while reading. Reload this revision"
    );
    value.as_object_mut().unwrap().remove("earlier_tasks");
    Ok(value)
}
