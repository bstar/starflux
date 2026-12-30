//! A managed Codex chat belongs to its own native terminal. Only that worker
//! owns the provider pipes. The web service can submit a scoped message, never
//! a terminal key, a command or a permission decision.
mod provider;
use super::*;
use super::{history::Event, model::Model};
use crate::{agent_state, plan::Assignment};

#[derive(Serialize, Deserialize)]
pub(super) struct Launch {
    folder: Folder,
    plan: Id,
    pub task: Option<Id>,
    pub pane: usize,
    pub epoch: String,
    pub prompt: String,
    provider: String,
    ticket: String,
    issued: u64,
}
fn valid_key(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn ticket_path(f: &Folder, key: &str) -> Result<PathBuf> {
    ensure!(valid_key(key, 32), "Invalid launch identity");
    Ok(runtime::private_directory(f.path()?.join("tickets"))?.join(format!("{key}.json")))
}
impl Launch {
    pub fn new(
        c: &Config,
        plan: Id,
        task: Option<Id>,
        a: &Assignment,
        prompt: String,
    ) -> Result<Self> {
        Ok(Self {
            folder: Folder::new(c)?,
            plan,
            task,
            pane: a.pane,
            epoch: a.epoch.clone(),
            provider: a.provider.clone(),
            ticket: token(),
            prompt,
            issued: now(),
        })
    }
    fn run(&self) -> String {
        history::run_id(&self.epoch)
    }
    fn session(&self) -> String {
        format!(
            "{}:{}:{}",
            self.folder.project,
            self.task
                .map_or_else(|| format!("analysis-{}", self.plan), |n| n.to_string()),
            self.epoch
        )
    }
    pub fn command(&self, exe: &Path) -> Result<String> {
        Ok(shell_words::join([
            exe.to_str().context("Invalid launcher")?,
            "--plans-agent",
            self.ticket.as_str(),
        ]))
    }
    pub fn receipt(&self, status: &str) -> Value {
        json!({"pane":self.pane+1,"task":self.task,"run":self.run(),"provider":self.provider,"status":status})
    }
    pub fn arm(&self, f: &Folder) -> Result<()> {
        if self.provider == "Codex" {
            crate::automation::persist(&ticket_path(f, &self.ticket)?, &serde_json::to_vec(self)?)?;
        }
        Ok(())
    }
    pub fn disarm(&self, f: &Folder) -> Result<()> {
        if self.provider == "Codex"
            && let Ok(p) = ticket_path(f, &self.ticket)
            && p.is_file()
        {
            fs::remove_file(p)?;
        }
        Ok(())
    }
    fn check(&self, f: &Folder, m: &Model) -> Result<()> {
        let (task, a) = m.binding(self.plan, &self.run())?;
        ensure!(
            &self.folder == f
                && a.pane == self.pane
                && a.epoch == self.epoch
                && a.provider == self.provider
                && task == self.task,
            "Launch assignment changed"
        );
        Ok(())
    }
    pub fn start(&self, f: &Folder) -> Result<()> {
        let c = f.writable()?;
        {
            let _lock = crate::project_sync::transaction(&c)?;
            self.check(f, &Model::load(f)?)?;
        }
        crate::native_backend::ensure_planned(&c, self.pane, &self.epoch)?;
        let _lock = crate::project_sync::transaction(&c)?;
        history::record(
            f,
            Event::new(
                self.plan,
                self.task,
                Some(&self.run()),
                "start",
                "Terminal opened",
                &format!("{} · Chat {}", self.provider, self.pane + 1),
            ),
        );
        Ok(())
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Channel {
    pub phase: String,
    pub generation: String,
    pub time: u64,
    pub pending: Option<String>,
    pub question: Option<String>,
    thread: String,
    worker: u32,
    start: u64,
    boot: String,
    provider: u32,
    provider_start: u64,
    identity: String,
}
fn live_path(f: &Folder, k: &str) -> Result<PathBuf> {
    ensure!(valid_key(k, 24), "Invalid run");
    Ok(f.path()?.join("live").join(format!("{k}.json")))
}
fn body_path(f: &Folder, k: &str) -> Result<PathBuf> {
    ensure!(valid_key(k, 24), "Invalid run");
    Ok(
        runtime::private_directory(runtime::root()?.join("plan-outbox"))?
            .join(format!("{}-{k}.json", f.key)),
    )
}
pub(super) fn channel(f: &Folder, k: &str) -> Result<Option<Channel>> {
    let path = live_path(f, k)?;
    if !path.exists() {
        return Ok(None);
    }
    Ok(Some(serde_json::from_slice(&fs::read(path)?)?))
}
impl Channel {
    fn new(provider: u32) -> Result<Self> {
        let worker = std::process::id();
        Ok(Self {
            phase: "starting".into(),
            generation: token(),
            time: now(),
            pending: None,
            question: None,
            thread: String::new(),
            worker,
            start: agent_state::process_start(worker).context("Missing chat process")?,
            boot: agent_state::boot_id()
                .context("Missing host identity")?
                .to_string(),
            provider,
            provider_start: agent_state::process_start(provider)
                .context("Missing provider process")?,
            identity: token(),
        })
    }
    pub fn live(&self) -> bool {
        self.phase != "ended"
            && !self.thread.is_empty()
            && agent_state::boot_id().is_some_and(|b| b.to_string() == self.boot)
            && agent_state::process_start(self.worker) == Some(self.start)
            && agent_state::process_start(self.provider) == Some(self.provider_start)
    }
    fn save(&self, f: &Folder, k: &str) -> Result<()> {
        let path = live_path(f, k)?;
        runtime::private_directory(path.parent().unwrap().to_owned())?;
        starcore::fs::write_private(&path, &serde_json::to_vec(self)?)?;
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
pub(super) enum Delivery {
    Message { text: String, revise: bool },
    Withdraw { operation: String },
    Stop,
}
#[derive(Serialize, Deserialize)]
struct Envelope {
    actor: String,
    operation: String,
    expires: u64,
    identity: String,
    thread: String,
    generation: String,
    phase: String,
    delivery: Delivery,
}
pub(super) struct Signal {
    run: String,
    pub task: Option<Id>,
    pane: usize,
    channel: Channel,
    delivery: Delivery,
}
pub(super) fn prepare(
    f: &Folder,
    m: &Model,
    id: Id,
    run: &str,
    target: &str,
    delivery: Delivery,
) -> Result<Signal> {
    let (task, a) = m.binding(id, run)?;
    let ch = channel(f, run)?
        .context("Open this chat in STAR/FLUX. It has no verified browser adapter")?;
    ensure!(
        ch.live() && ch.generation == target,
        "Conversation or question changed. Review the current target"
    );
    match &delivery {
        Delivery::Withdraw { operation } => ensure!(
            ch.pending.as_ref() == Some(operation),
            "Already claimed or withdrawn"
        ),
        Delivery::Message { text, revise } => {
            ensure!(
                !text.trim().is_empty()
                    && text.len() <= 12000
                    && !text
                        .chars()
                        .any(|c| c.is_control() && c != '\n' && c != '\t'),
                "Enter a plain text message up to 12,000 bytes"
            );
            ensure!(
                matches!(ch.phase.as_str(), "idle" | "working" | "question"),
                "Use the native chat for this request"
            );
            ensure!(
                ch.pending.is_none(),
                "A message is already waiting for this run"
            );
            if let Some(task) = task {
                ensure!(
                    m.task(id, task)?.stage != plan::Stage::Done,
                    "This task is complete"
                );
                if *revise {
                    ensure!(
                        ch.phase == "idle",
                        "Wait until the provider is ready for a revision"
                    );
                    ensure!(
                        m.plan.ranks(&m.state)?[&task].status == plan::Status::Review,
                        "Result changed. Review it again"
                    );
                }
            } else {
                ensure!(!revise, "No assigned task");
            }
        }
        Delivery::Stop => ensure!(ch.pending.is_none(), "Withdraw the queued prompt first"),
    }
    Ok(Signal {
        run: run.into(),
        task,
        pane: a.pane,
        channel: ch,
        delivery,
    })
}
impl Signal {
    pub fn title(&self) -> &'static str {
        match self.delivery {
            Delivery::Stop => "Stop this chat",
            Delivery::Withdraw { .. } => "Withdraw queued message",
            Delivery::Message { revise: true, .. } => "Request changes",
            Delivery::Message { .. } => match self.channel.phase.as_str() {
                "working" => "Queue for next turn",
                "question" => "Reply to question",
                _ => "Send prompt",
            },
        }
    }
    pub fn description(&self) -> String {
        let task = self
            .task
            .map_or_else(|| "Analyst".to_owned(), |n| format!("Task #{n}"));
        let mut text = format!(
            "Codex · {task} · Chat {} · Run {} · {}",
            self.pane + 1,
            self.run,
            self.channel.phase
        );
        if matches!(self.delivery, Delivery::Stop) {
            text.push_str(". Stop the provider and close this worker. Partial file changes remain.")
        }
        if let Some(q) = &self.channel.question {
            text.push('\n');
            text.push_str(q);
        }
        text
    }
    pub fn message(&self) -> Option<&str> {
        match &self.delivery {
            Delivery::Message { text, .. } => Some(text),
            _ => None,
        }
    }
    pub fn apply(
        mut self,
        f: &Folder,
        _m: &mut Model,
        actor: &str,
        id: &str,
    ) -> Result<(&'static str, String)> {
        let file = body_path(f, &self.run)?;
        if let Delivery::Withdraw { operation } = self.delivery {
            actions::delivery(&operation, "withdrawn", "The owner withdrew this message")?;
            self.channel.pending = None;
            self.channel.save(f, &self.run)?;
            if file.exists() {
                fs::remove_file(file)?;
            }
            return Ok(("applied", "Queued message withdrawn".into()));
        }
        let ch = &mut self.channel;
        let body = Envelope {
            actor: actor.into(),
            operation: id.into(),
            expires: now() + 900_000,
            identity: ch.identity.clone(),
            thread: ch.thread.clone(),
            generation: ch.generation.clone(),
            phase: ch.phase.clone(),
            delivery: self.delivery,
        };
        starcore::fs::write_private(&file, &serde_json::to_vec(&body)?)?;
        ch.pending = Some(id.into());
        ch.save(f, &self.run)?;
        Ok((
            "queued",
            "Waiting for this conversation to claim the request".into(),
        ))
    }
}
pub(crate) fn worker(ticket: &str) -> Result<()> {
    let workspace = std::env::var("STARFLUX_WORKSPACE")?;
    let config = crate::saved(&workspace)?;
    let f = Folder::new(&config)?;
    let launch: Launch = {
        let _lock = crate::project_sync::transaction(&config)?;
        let path = ticket_path(&f, ticket)?;
        let row: Launch = serde_json::from_slice(
            &fs::read(path).context("Launch already claimed or unavailable")?,
        )?;
        ensure!(
            row.ticket == ticket
                && row.provider == "Codex"
                && now().saturating_sub(row.issued) < 300_000
                && std::env::var("STARFLUX_PANE")? == (row.pane + 1).to_string()
                && std::env::var("STARFLUX_PANE_EPOCH")? == row.epoch,
            "Expired or replaced launch"
        );
        row.check(&f, &Model::load(&f)?)?;
        row.disarm(&f)?;
        row
    };
    provider::serve(launch)
}
