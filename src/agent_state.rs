//! Durable, explicit agent identity and lifecycle reports. No transcript scraping.
use crate::{project_state::ProjectState, runtime::Config};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Lifecycle {
    Unknown,
    Idle,
    Working,
    NeedsInput,
    WaitingForApproval,
    Completed,
    Failed,
    Stopped,
    BackendUnavailable,
}
impl Lifecycle {
    fn label(&self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Idle => "idle",
            Self::Working => "working",
            Self::NeedsInput => "needs_input",
            Self::WaitingForApproval => "waiting_for_approval",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Stopped => "stopped",
            Self::BackendUnavailable => "backend_unavailable",
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub run_id: String,
    pub sequence: u64,
    pub epoch: Option<String>,
    pub agent_pid: u32,
    pub agent_start_ticks: u64,
    /// Host boot identity; absent only in records saved by older releases.
    #[serde(default)]
    pub boot_id: Option<String>,
    pub harness: String,
    pub source: String,
    pub state: Lifecycle,
    #[serde(default)]
    pub replaces_run: Option<String>,
    #[serde(default)]
    pub conversation_id: Option<String>,
    #[serde(default)]
    pub resume_argv: Option<Vec<String>>,
    /// The directory the resume command runs in, when it gave one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_cwd: Option<String>,
}
/// The source of records made from a program's own resume report (OSC 7577):
/// a command to bring it back, with no conversation reference or state.
pub const PROGRAM_RESUME: &str = "program-resume";
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Record {
    pub pane: usize,
    pub observed_ms: u64,
    #[serde(flatten)]
    pub report: Report,
}
#[derive(Default, Deserialize, Serialize)]
struct Store {
    #[serde(default)]
    saved_conversations: BTreeMap<usize, SavedConversation>,
    #[serde(default)]
    observed: BTreeMap<usize, String>,
    #[serde(default)]
    attention: Vec<Attention>,
    #[serde(default)]
    active: BTreeMap<usize, String>,
    #[serde(default)]
    runs: BTreeMap<String, Record>,
}
#[derive(Deserialize, Serialize)]
struct SavedConversation {
    epoch: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    previous_epoch: Option<String>,
    run_id: String,
}
impl Store {
    fn conversation(&self, pane: usize, epoch: Option<&str>) -> Option<(&Record, bool)> {
        let record = self.active.get(&pane).and_then(|id| self.runs.get(id))?;
        if record.pane != pane {
            return None;
        }
        if record.report.epoch.as_deref() == epoch {
            return Some((record, true));
        }
        self.saved_conversations
            .get(&pane)
            .filter(|saved| {
                saved.run_id == record.report.run_id
                    && epoch.is_some_and(|epoch| {
                        saved.epoch == epoch || saved.previous_epoch.as_deref() == Some(epoch)
                    })
            })
            .map(|_| (record, false))
    }
    fn preserve_conversation(&mut self, pane: usize, previous: Option<&str>, next: &str) -> bool {
        let Some((record, _)) = self.conversation(pane, previous) else {
            return false;
        };
        if record.report.conversation_id.is_none() && record.report.resume_argv.is_none() {
            return false;
        }
        let run_id = record.report.run_id.clone();
        self.saved_conversations.insert(
            pane,
            SavedConversation {
                epoch: next.into(),
                // Recovery writes this record before publishing the new pane
                // generation. An interrupted save must leave the current
                // generation usable, even after an earlier recovery.
                previous_epoch: previous.map(str::to_owned),
                run_id,
            },
        );
        true
    }
}
/// Called under the project's transaction before publishing a recovered epoch.
/// Only the explicit conversation reference crosses generations, never health.
pub fn preserve_conversation(
    config: &Config,
    pane: usize,
    previous: Option<&str>,
    next: &str,
) -> Result<()> {
    let state = ProjectState::load(config)?;
    ensure!(
        state.terminal_ids().contains(&pane)
            && state.terminal_epochs.get(&pane).map(String::as_str) == previous,
        "Terminal changed before preserving its saved conversation"
    );
    let mut store = load(config)?;
    if store.preserve_conversation(pane, previous, next) {
        starcore::fs::write_private(&path(config)?, &serde_json::to_vec_pretty(&store)?)?;
    }
    Ok(())
}
/// Move a terminal's conversation records with it to another project. The
/// terminal epoch is unchanged by the move, so only this generation's runs,
/// saved conversation and attention items follow. Callers hold both projects'
/// model transactions.
pub fn transfer(from: &Config, pane: usize, to: &Config, target: usize, epoch: &str) -> Result<()> {
    let mut source = load(from)?;
    let mut destination = load(to)?;
    let ours: Vec<String> = source
        .runs
        .iter()
        .filter(|(_, record)| record.pane == pane && record.report.epoch.as_deref() == Some(epoch))
        .map(|(id, _)| id.clone())
        .collect();
    for id in &ours {
        if let Some(mut record) = source.runs.remove(id) {
            record.pane = target;
            destination.runs.insert(id.clone(), record);
        }
    }
    if source.active.get(&pane).is_some_and(|id| ours.contains(id)) {
        let id = source.active.remove(&pane).expect("checked above");
        destination.active.insert(target, id);
    }
    if source
        .saved_conversations
        .get(&pane)
        .is_some_and(|saved| saved.epoch == epoch)
    {
        let saved = source
            .saved_conversations
            .remove(&pane)
            .expect("checked above");
        destination.saved_conversations.insert(target, saved);
    }
    source.observed.remove(&pane);
    let (moving, staying): (Vec<_>, Vec<_>) = std::mem::take(&mut source.attention)
        .into_iter()
        .partition(|item| item.pane == pane && item.epoch.as_deref() == Some(epoch));
    source.attention = staying;
    destination
        .attention
        .extend(moving.into_iter().map(|mut item| {
            item.pane = target;
            item
        }));
    starcore::fs::write_private(&path(to)?, &serde_json::to_vec_pretty(&destination)?)?;
    starcore::fs::write_private(&path(from)?, &serde_json::to_vec_pretty(&source)?)?;
    Ok(())
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Attention {
    #[serde(default)]
    pub source: String,
    pub id: String,
    pub pane: usize,
    pub epoch: Option<String>,
    pub run_id: String,
    pub sequence: u64,
    pub state: Lifecycle,
    pub observed_ms: u64,
    pub dismissed: bool,
}
impl Attention {
    pub fn label(&self) -> &'static str {
        match self.state {
            Lifecycle::NeedsInput => "Question pending",
            Lifecycle::WaitingForApproval => "Approval requested",
            Lifecycle::Completed => "Completed",
            Lifecycle::Failed => "Failed",
            Lifecycle::BackendUnavailable => "Backend unavailable",
            _ => "Agent update",
        }
    }
}
fn attention_state(state: &Lifecycle) -> bool {
    matches!(
        state,
        Lifecycle::NeedsInput
            | Lifecycle::WaitingForApproval
            | Lifecycle::Completed
            | Lifecycle::Failed
            | Lifecycle::BackendUnavailable
    )
}
fn path(config: &Config) -> Result<std::path::PathBuf> {
    config.validate()?;
    Ok(crate::project_state::data_root()?.join(format!("{}.agents.json", config.workspace)))
}
fn load(config: &Config) -> Result<Store> {
    match fs::read(path(config)?) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).context("Read saved agent records")?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Store::default()),
        Err(e) => Err(e.into()),
    }
}
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
pub fn process_start(pid: u32) -> Option<u64> {
    fs::read_to_string(format!("/proc/{pid}/stat"))
        .ok()?
        .rsplit_once(')')?
        .1
        .split_whitespace()
        .nth(19)?
        .parse()
        .ok()
}
pub fn boot_id() -> Option<uuid::Uuid> {
    uuid::Uuid::parse_str(
        fs::read_to_string("/proc/sys/kernel/random/boot_id")
            .ok()?
            .trim(),
    )
    .ok()
}
fn token(text: &str, max: usize) -> bool {
    !text.is_empty() && text.len() <= max && !text.chars().any(char::is_control)
}
impl Report {
    fn validate(&self) -> Result<()> {
        uuid::Uuid::parse_str(&self.run_id).context("run_id must be a UUID")?;
        if let Some(boot) = &self.boot_id {
            uuid::Uuid::parse_str(boot).context("boot_id must be a UUID from --agent-status")?;
        }
        ensure!(self.sequence > 0, "sequence starts at 1");
        ensure!(
            self.agent_pid > 0 && self.agent_start_ticks > 0,
            "Provide the agent process identity from --agent-status"
        );
        for text in [&self.harness, &self.source] {
            ensure!(
                token(text, 80)
                    && text
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"-_:./".contains(&c)),
                "Invalid harness or source identifier"
            );
        }
        ensure!(
            self.conversation_id
                .as_ref()
                .is_none_or(|id| token(id, 512)),
            "Invalid conversation reference"
        );
        if let Some(argv) = &self.resume_argv {
            ensure!(
                !argv.is_empty() && argv.len() <= 64 && argv.iter().all(|s| token(s, 4096)),
                "Invalid resume argv"
            );
            // A program's own report names its session in its own way.
            ensure!(
                self.source == PROGRAM_RESUME
                    || self
                        .conversation_id
                        .as_ref()
                        .is_some_and(|id| argv.iter().any(|arg| arg == id)),
                "Resume argv must contain the exact conversation reference as an argument"
            );
            ensure!(!argv[0].starts_with('-'), "Invalid resume executable");
        }
        ensure!(
            self.resume_cwd.as_ref().is_none_or(|cwd| {
                self.resume_argv.is_some() && cwd.starts_with('/') && token(cwd, 4096)
            }),
            "Resume directory must be absolute and go with a resume command"
        );
        Ok(())
    }
}
fn accept(
    store: &mut Store,
    state: &ProjectState,
    pane: usize,
    health: &Value,
    report: Report,
    now: u64,
) -> Result<Record> {
    report.validate()?;
    ensure!(
        report
            .boot_id
            .as_deref()
            .is_some_and(|boot| health["boot_id"].as_str() == Some(boot)),
        "Host boot identity is missing or changed; refresh --agent-status before reporting"
    );
    ensure!(
        state.terminal_ids().contains(&pane),
        "Terminal no longer exists"
    );
    ensure!(
        state.terminal_epochs.get(&pane).cloned() == report.epoch,
        "Terminal generation changed; report rejected"
    );
    ensure!(
        health["alive"] == true
            && health["agent_pid"].as_u64() == Some(u64::from(report.agent_pid))
            && health["agent_start_ticks"].as_u64() == Some(report.agent_start_ticks),
        "Agent process changed; report rejected"
    );
    ensure!(
        health["agent"].as_str() == Some(report.harness.as_str()),
        "Harness does not match this terminal's foreground agent"
    );
    if let Some(previous) = store.runs.get(&report.run_id) {
        ensure!(
            previous.pane == pane
                && previous.report.epoch == report.epoch
                && previous.report.agent_pid == report.agent_pid
                && previous.report.agent_start_ticks == report.agent_start_ticks
                && previous.report.boot_id == report.boot_id
                && previous.report.harness == report.harness
                && previous.report.source == report.source,
            "Run identity changed"
        );
        ensure!(
            store.active.get(&pane) == Some(&report.run_id),
            "Run is no longer active"
        );
        ensure!(
            report.sequence > previous.report.sequence,
            "Stale or duplicate sequence"
        );
        ensure!(
            previous.report.conversation_id.is_none()
                || previous.report.conversation_id == report.conversation_id,
            "Conversation identity changed; register a new run"
        );
        ensure!(
            previous.report.resume_argv.is_none()
                || previous.report.resume_argv == report.resume_argv,
            "Resume command changed; register a new run"
        );
    } else {
        ensure!(report.sequence == 1, "A new run starts at sequence 1");
        if let Some(replaced) = &report.replaces_run {
            ensure!(
                store.active.get(&pane) == Some(replaced),
                "The run being replaced is no longer active in this pane"
            );
        }
        if let Some(old) = store.active.get(&pane).and_then(|id| store.runs.get(id))
            && old.report.epoch == report.epoch
            && old.report.agent_pid == report.agent_pid
            && old.report.agent_start_ticks == report.agent_start_ticks
            && old.report.boot_id == report.boot_id
        {
            ensure!(
                report.replaces_run.as_ref() == Some(&old.report.run_id),
                "Replacing a run in the same process requires replaces_run to match the current run"
            );
        }
    }
    let changed = store
        .runs
        .get(&report.run_id)
        .is_none_or(|old| old.report.state != report.state);
    if changed && attention_state(&report.state) {
        store.attention.push(Attention {
            source: report.source.clone(),
            id: uuid::Uuid::new_v4().to_string(),
            pane,
            epoch: report.epoch.clone(),
            run_id: report.run_id.clone(),
            sequence: report.sequence,
            state: report.state.clone(),
            observed_ms: now,
            dismissed: false,
        });
    }
    let record = Record {
        pane,
        observed_ms: now,
        report,
    };
    store.active.insert(pane, record.report.run_id.clone());
    store
        .runs
        .insert(record.report.run_id.clone(), record.clone());
    Ok(record)
}
pub fn publish(config: &Config, pane: usize, report: Report) -> Result<Record> {
    let _lock = crate::project_sync::transaction(config)?;
    let state = ProjectState::load(config)?;
    let mut health = config.call(pane, &config.request(pane, "inspect"))?;
    stamp_local(config, pane, &mut health);
    let mut store = load(config)?;
    let event_changed = store
        .runs
        .get(&report.run_id)
        .is_none_or(|old| old.report.state != report.state);
    let record = accept(&mut store, &state, pane, &health, report, now_ms())?;
    let pruned = prune_store(&mut store);
    starcore::fs::write_private(&path(config)?, &serde_json::to_vec_pretty(&store)?)?;
    if event_changed || pruned > 0 {
        crate::automation::journal::agents_saved(
            config,
            store.runs.values(),
            store.attention.iter(),
        )?;
    }
    Ok(record)
}
pub fn records(config: &Config) -> Result<Vec<Record>> {
    Ok(load(config)?.runs.into_values().collect())
}
pub fn attention(config: &Config) -> Result<Vec<Attention>> {
    Ok(load(config)?.attention)
}
pub fn dismiss(config: &Config, id: &str) -> Result<()> {
    let _lock = crate::project_sync::transaction(config)?;
    let mut store = load(config)?;
    store
        .attention
        .iter_mut()
        .find(|a| a.id == id)
        .context("Attention item no longer exists")?
        .dismissed = true;
    starcore::fs::write_private(&path(config)?, &serde_json::to_vec_pretty(&store)?)?;
    crate::automation::journal::agents_saved(config, store.runs.values(), store.attention.iter())?;
    Ok(())
}
fn prune_store(store: &mut Store) -> usize {
    crate::notifications::settings()
        .map(|s| crate::notifications::retain(&mut store.attention, &s, now_ms()))
        .unwrap_or(0)
}
pub fn prune_attention(
    config: &Config,
    settings: &crate::notifications::Settings,
) -> Result<usize> {
    let _lock = crate::project_sync::transaction(config)?;
    let mut store = load(config)?;
    let removed = crate::notifications::retain(&mut store.attention, settings, now_ms());
    if removed > 0 {
        starcore::fs::write_private(&path(config)?, &serde_json::to_vec_pretty(&store)?)?;
        crate::automation::journal::agents_saved(
            config,
            store.runs.values(),
            store.attention.iter(),
        )?;
    }
    Ok(removed)
}
pub fn dismiss_many(config: &Config, ids: &std::collections::BTreeSet<String>) -> Result<usize> {
    let _lock = crate::project_sync::transaction(config)?;
    let mut store = load(config)?;
    ensure!(
        ids.iter()
            .all(|id| store.attention.iter().any(|a| &a.id == id)),
        "Attention items changed; refresh the inbox before marking this batch read"
    );
    let mut updated = 0;
    for event in &mut store.attention {
        if ids.contains(&event.id) && !event.dismissed {
            event.dismissed = true;
            updated += 1;
        }
    }
    if updated > 0 {
        starcore::fs::write_private(&path(config)?, &serde_json::to_vec_pretty(&store)?)?;
        crate::automation::journal::agents_saved(
            config,
            store.runs.values(),
            store.attention.iter(),
        )?;
    }
    Ok(updated)
}
/// Btrfs reports the subvolume device in stat but the superblock device in
/// /proc/locks. Confirm the writer's actual descriptor before accepting a
/// different device number. Inodes alone can repeat across subvolumes.
#[cfg(target_os = "linux")]
fn holds_codex_writer_lock(pid: u32, target: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;

    let Ok(fds) = fs::read_dir(format!("/proc/{pid}/fd")) else {
        return false;
    };
    fds.flatten().any(|fd| {
        if !fs::metadata(fd.path())
            .is_ok_and(|m| m.dev() == target.dev() && m.ino() == target.ino())
        {
            return false;
        }
        let info = std::path::PathBuf::from(format!("/proc/{pid}/fdinfo")).join(fd.file_name());
        fs::read_to_string(info).is_ok_and(|info| {
            info.lines().any(|line| {
                let mut fields = line.split_whitespace();
                fields.next() == Some("lock:")
                    && fields.nth(1) == Some("FLOCK")
                    && fields.nth(1) == Some("WRITE")
            })
        })
    })
}

/// Codex keeps empty lock files after exit. Only an active writer matters.
/// Reading the kernel table avoids taking a lock that could race a real resume.
#[cfg(target_os = "linux")]
fn check_codex_writer(home: &std::path::Path, argv: &[String]) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    let Some(program) = argv.first() else {
        return Ok(());
    };
    if std::path::Path::new(program)
        .file_name()
        .is_none_or(|s| s != "codex")
    {
        return Ok(());
    }
    let Some(id) = argv
        .windows(2)
        .find(|w| w[0] == "resume")
        .and_then(|w| uuid::Uuid::parse_str(&w[1]).ok())
    else {
        return Ok(());
    };
    let path = home.join("thread-writer-locks").join(format!("{id}.lock"));
    let Ok(meta) = fs::symlink_metadata(path) else {
        return Ok(());
    };
    if !meta.is_file() {
        return Ok(());
    }
    let key = format!(
        "{:02x}:{:02x}:{}",
        libc::major(meta.dev()),
        libc::minor(meta.dev()),
        meta.ino()
    );
    // procfs reports size zero. Small successive reads can skip a live
    // writer when unrelated locks disappear between reads. Start with room
    // for a typical lock table, still reading to EOF for larger tables.
    let mut locks = String::with_capacity(64 * 1024);
    if fs::File::open("/proc/locks")
        .and_then(|mut file| std::io::Read::read_to_string(&mut file, &mut locks))
        .is_err()
    {
        return Ok(());
    };
    for line in locks.lines() {
        let mut fields = line.split_whitespace();
        if fields.nth(1) != Some("FLOCK") || fields.nth(1) != Some("WRITE") {
            continue;
        }
        let Some(pid) = fields.next().and_then(|v| v.parse::<u32>().ok()) else {
            continue;
        };
        let Some(device_inode) = fields.next() else {
            continue;
        };
        if device_inode != key
            && !(device_inode
                .rsplit(':')
                .next()
                .and_then(|s| s.parse::<u64>().ok())
                == Some(meta.ino())
                && holds_codex_writer_lock(pid, &meta))
        {
            continue;
        }
        let env = fs::read(format!("/proc/{pid}/environ")).unwrap_or_default();
        let value = |name: &str| {
            env.split(|b| *b == 0)
                .filter_map(|b| std::str::from_utf8(b).ok())
                .find_map(|s| s.strip_prefix(name))
        };
        let owner = match (value("STARFLUX_WORKSPACE="), value("STARFLUX_PANE=")) {
            (Some(project), Some(pane)) => {
                format!("{} · pane {}", project.escape_debug(), pane.escape_debug())
            }
            _ => format!("process {pid}"),
        };
        anyhow::bail!(
            "Codex conversation already open in {owner}. Continue there or use /exit there before resuming."
        );
    }
    Ok(())
}

/// The registered command for resuming `run`, and the directory to run it in.
pub fn resume_argv(
    config: &Config,
    pane: usize,
    run: &str,
) -> Result<(Vec<String>, Option<String>)> {
    let store = load(config)?;
    let state = ProjectState::load(config)?;
    let record = store
        .runs
        .get(run)
        .context("Saved conversation no longer exists")?;
    ensure!(
        store.active.get(&pane).is_some_and(|id| id == run)
            && record.pane == pane
            && state.terminal_ids().contains(&pane)
            && store
                .conversation(pane, state.terminal_epochs.get(&pane).map(String::as_str))
                .is_some_and(|(saved, _)| saved.report.run_id == run),
        "Pane or conversation changed; reopen its menu"
    );
    record.report.validate()?;
    let argv = record
        .report
        .resume_argv
        .clone()
        .context("This integration has not registered a resume command")?;
    #[cfg(target_os = "linux")]
    if !config.remote(pane)
        && let Some(home) = std::env::var_os("CODEX_HOME")
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".codex"))
            })
    {
        check_codex_writer(&home, &argv)?;
    }
    Ok((argv, record.report.resume_cwd.clone()))
}
/// The command saved for resuming the agent process that was running in a
/// pane's given generation, if that agent registered one.
pub fn running_resume(
    config: &Config,
    pane: usize,
    epoch: Option<&str>,
    pid: u32,
    start_ticks: u64,
) -> Result<Option<(Vec<String>, Option<String>)>> {
    let store = load(config)?;
    let Some((record, _)) = store.conversation(pane, epoch) else {
        return Ok(None);
    };
    if record.report.agent_pid != pid || record.report.agent_start_ticks != start_ticks {
        return Ok(None);
    }
    record.report.validate()?;
    Ok(record
        .report
        .resume_argv
        .clone()
        .map(|argv| (argv, record.report.resume_cwd.clone())))
}
fn stamp_local(config: &Config, pane: usize, health: &mut Value) {
    if !config.remote(pane) {
        health["boot_id"] = json!(boot_id().map(|id| id.to_string()));
        if let Some(pid) = health["pid"].as_u64().and_then(|p| u32::try_from(p).ok()) {
            health["pid_start_ticks"] = json!(process_start(pid));
        }
    }
    if !config.remote(pane)
        && let Some(pid) = health["agent_pid"]
            .as_u64()
            .and_then(|p| u32::try_from(p).ok())
    {
        health["agent_start_ticks"] = json!(process_start(pid));
    }
}
pub fn enrich(config: &Config, pane: usize, health: &mut Value) {
    stamp_local(config, pane, health);
    let state = ProjectState::load(config).ok();
    let store = load(config).ok();
    let conversation = store.as_ref().and_then(|store| {
        let state = state.as_ref()?;
        state.terminal_ids().contains(&pane).then_some(())?;
        store.conversation(pane, state.terminal_epochs.get(&pane).map(String::as_str))
    });
    apply_conversation_health(health, conversation, now_ms());
}
fn apply_conversation_health(health: &mut Value, conversation: Option<(&Record, bool)>, now: u64) {
    apply_health(
        health,
        conversation
            .filter(|(_, live)| *live)
            .map(|(record, _)| record),
        now,
    );
    if let Some((saved, false)) = conversation {
        health["agent_record"] = json!(saved);
        health["health"]["report_stale"] = json!(true);
        health["health"]["report_status"] = json!("archived");
    }
}
#[derive(Clone, Copy)]
struct ResumeProcess<'a> {
    pane: usize,
    pid: u32,
    start: u64,
    boot: &'a str,
    epoch: Option<&'a str>,
}
#[derive(Debug, Eq, PartialEq)]
enum ResumeChange {
    /// Save the command, replacing this process's earlier one if any.
    Register(Option<String>),
    /// The program withdrew its command; forget the saved one.
    Withdraw(String),
}
fn resume_change(
    store: &Store,
    process: &ResumeProcess,
    argv: Option<&Vec<String>>,
    cwd: Option<&String>,
) -> Option<ResumeChange> {
    let active = store
        .active
        .get(&process.pane)
        .and_then(|id| store.runs.get(id))
        .filter(|record| {
            record.pane == process.pane
                && record.report.agent_pid == process.pid
                && record.report.agent_start_ticks == process.start
                && record.report.boot_id.as_deref() == Some(process.boot)
                && record.report.epoch.as_deref() == process.epoch
        });
    match (active, argv) {
        (Some(record), _) if record.report.source != PROGRAM_RESUME => None,
        (Some(record), Some(argv))
            if record.report.resume_argv.as_ref() == Some(argv)
                && record.report.resume_cwd.as_ref() == cwd =>
        {
            None
        }
        (Some(record), None) => Some(ResumeChange::Withdraw(record.report.run_id.clone())),
        (active, Some(_)) => Some(ResumeChange::Register(
            active.map(|record| record.report.run_id.clone()),
        )),
        (None, None) => None,
    }
}
/// Keep the pane's saved command in step with what its agent reported for
/// resuming it (OSC 7577). A hook's richer record for the same process wins;
/// a program that withdraws its command loses the saved one.
pub fn observe_resume(
    config: &Config,
    pane: usize,
    expected_epoch: Option<&str>,
    health: &Value,
) -> Result<()> {
    if health["alive"] != true {
        return Ok(());
    }
    let (Some(pid), Some(start), Some(agent), Some(boot)) = (
        health["agent_pid"]
            .as_u64()
            .and_then(|pid| u32::try_from(pid).ok()),
        health["agent_start_ticks"].as_u64(),
        health["agent"].as_str(),
        health["boot_id"].as_str(),
    ) else {
        return Ok(());
    };
    let argv = serde_json::from_value::<Vec<String>>(health["resume_command"]["argv"].clone()).ok();
    let cwd = health["resume_command"]["cwd"].as_str().map(str::to_owned);
    let process = ResumeProcess {
        pane,
        pid,
        start,
        boot,
        epoch: expected_epoch,
    };
    let change = |store: &Store| resume_change(store, &process, argv.as_ref(), cwd.as_ref());
    if change(&load(config)?).is_none() {
        return Ok(());
    }
    let _lock = crate::project_sync::transaction(config)?;
    let state = ProjectState::load(config)?;
    if !state.terminal_ids().contains(&pane)
        || state.terminal_epochs.get(&pane).map(String::as_str) != expected_epoch
    {
        return Ok(());
    }
    let mut store = load(config)?;
    match change(&store) {
        None => return Ok(()),
        Some(ResumeChange::Withdraw(run)) => {
            store.active.remove(&pane);
            store.runs.remove(&run);
            store
                .saved_conversations
                .retain(|_, saved| saved.run_id != run);
        }
        Some(ResumeChange::Register(replaced)) => {
            let report = Report {
                run_id: uuid::Uuid::new_v4().to_string(),
                sequence: 1,
                epoch: expected_epoch.map(str::to_owned),
                agent_pid: pid,
                agent_start_ticks: start,
                boot_id: Some(boot.into()),
                harness: agent.into(),
                source: PROGRAM_RESUME.into(),
                state: Lifecycle::Unknown,
                replaces_run: replaced.clone(),
                conversation_id: None,
                resume_argv: argv,
                resume_cwd: cwd,
            };
            accept(&mut store, &state, pane, health, report, now_ms())?;
            // Only the latest command for a process is worth keeping.
            if let Some(replaced) = replaced {
                store.runs.remove(&replaced);
            }
        }
    }
    starcore::fs::write_private(&path(config)?, &serde_json::to_vec_pretty(&store)?)?;
    crate::automation::journal::agents_saved(config, store.runs.values(), store.attention.iter())?;
    Ok(())
}
pub fn observe_attention(
    config: &Config,
    pane: usize,
    expected_epoch: Option<&str>,
    health: &Value,
) -> Result<()> {
    if !matches!(
        health["health"]["source"].as_str(),
        Some("screen" | "program")
    ) || health["alive"] != true
    {
        return Ok(());
    }
    let (Some(pid), Some(start)) = (
        health["agent_pid"].as_u64(),
        health["agent_start_ticks"].as_u64(),
    ) else {
        return Ok(());
    };
    let lifecycle = match health["state"].as_str().unwrap_or("unknown") {
        "needs_input" => Lifecycle::NeedsInput,
        "waiting_for_approval" => Lifecycle::WaitingForApproval,
        "backend_unavailable" => Lifecycle::BackendUnavailable,
        "failed" => Lifecycle::Failed,
        _ => Lifecycle::Unknown,
    };
    let _lock = crate::project_sync::transaction(config)?;
    let state = ProjectState::load(config)?;
    if !state.terminal_ids().contains(&pane)
        || state.terminal_epochs.get(&pane).map(String::as_str) != expected_epoch
    {
        return Ok(());
    }
    let mut store = load(config)?;
    let epoch = state.terminal_epochs.get(&pane).cloned();
    let signature = format!(
        "{:?}:{}:{pid}:{start}:{}",
        epoch, health["boot_id"], health["state"]
    );
    if store.observed.get(&pane) == Some(&signature) {
        return Ok(());
    }
    store.observed.insert(pane, signature);
    let attention_changed = attention_state(&lifecycle);
    if attention_changed {
        store.attention.push(Attention {
            source: "screen:heuristic".into(),
            id: uuid::Uuid::new_v4().to_string(),
            pane,
            epoch,
            run_id: format!("screen:{pid}:{start}"),
            sequence: 0,
            state: lifecycle,
            observed_ms: now_ms(),
            dismissed: false,
        });
    }
    let pruned = prune_store(&mut store);
    starcore::fs::write_private(&path(config)?, &serde_json::to_vec_pretty(&store)?)?;
    if attention_changed || pruned > 0 {
        crate::automation::journal::agents_saved(
            config,
            store.runs.values(),
            store.attention.iter(),
        )?;
    }
    Ok(())
}
fn apply_health(health: &mut Value, record: Option<&Record>, now: u64) {
    let alive = health["alive"] == true;
    let agent = alive && health["agent_pid"].as_u64().is_some();
    let resume_only = record.is_some_and(|r| r.report.source == PROGRAM_RESUME);
    let current = record.filter(|r| {
        agent
            && health["agent_pid"].as_u64() == Some(u64::from(r.report.agent_pid))
            && health["agent_start_ticks"].as_u64() == Some(r.report.agent_start_ticks)
            && r.report
                .boot_id
                .as_deref()
                .is_some_and(|boot| health["boot_id"].as_str() == Some(boot))
    });
    let fresh = current.is_some_and(|r| now >= r.observed_ms && now - r.observed_ms <= 60_000);
    // Explicit backend failure on the live screen takes precedence over an
    // older integration heartbeat claiming that work is still in progress.
    let backend_failed = agent && health["state"] == "backend_unavailable";
    let disconnected = health["state"] == "disconnected";
    let transport_disconnected = disconnected || health["bridge_connected"] == false;
    // A finished turn's report must not hide what the screen still shows:
    // background shells or sub-agents at work, or a prompt waiting on the user.
    let screen_active = matches!(
        health["state"].as_str(),
        Some("working" | "needs_input" | "waiting_for_approval")
    );
    let report_settled =
        current.is_some_and(|r| matches!(r.report.state, Lifecycle::Idle | Lifecycle::Completed));
    // A program reporting its status to the terminal speaks for this moment;
    // a hook's report is only as recent as its last heartbeat.
    let program = agent && health["program_reported"] == true;
    let use_report = fresh
        && !backend_failed
        && !disconnected
        && !program
        && !resume_only
        && !(agent && screen_active && report_settled);
    let report_status = match (record, current) {
        (None, _) => "unregistered",
        (Some(_), None) => "process_mismatch",
        // A resume command says how to bring the program back, not what
        // it is doing.
        _ if resume_only => "resume_command",
        (_, Some(report)) if now < report.observed_ms => "clock_skew",
        _ if !fresh => "heartbeat_expired",
        _ if disconnected => "transport_failure_override",
        _ if backend_failed => "backend_failure_override",
        _ if program => "program_status_override",
        _ if agent && screen_active && report_settled => "screen_activity_override",
        _ => "current",
    };
    if use_report {
        health["state"] = json!(current.unwrap().report.state.label());
    }
    let source = if disconnected {
        "transport"
    } else if use_report {
        "integration"
    } else if program {
        "program"
    } else if agent {
        "screen"
    } else {
        "process"
    };
    health["agent_record"] = json!(record);
    health["health"] = json!({
        "terminal":if alive {"alive"} else if health["exited"]==true {"exited"} else {"unreachable"},
        "agent_process":if agent {"running"} else if alive && health["agent"].is_null() {"absent"} else {"unknown"},
        "transport":if transport_disconnected {"disconnected"} else if alive {"connected"} else {"unknown"},
        "agent_backend":if backend_failed || health["state"]=="backend_unavailable" {"unavailable"} else {"unknown"},
        "lifecycle":health["state"],"source":source,"confidence":if matches!(source, "integration" | "program") {"reported"} else if source=="screen" {"heuristic"} else {"unknown"},
        "report_stale":record.is_some() && !fresh && !resume_only,"report_process_matches":current.is_some(),
        "report_status":report_status,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovered_conversation_survives_recovery_but_never_restores_health_authority() {
        let (mut state, mut health, report) = fixture();
        let mut store = Store::default();
        accept(&mut store, &state, 0, &health, report.clone(), 1000).unwrap();
        assert!(store.preserve_conversation(0, Some("epoch"), "recovered"));
        state.terminal_epochs.insert(0, "recovered".into());
        // Even identical process observations cannot make an inherited report
        // authoritative for the recovered terminal generation.
        apply_conversation_health(&mut health, store.conversation(0, Some("recovered")), 1001);
        assert_eq!(health["agent_record"]["conversation_id"], "exact-thread");
        assert_eq!(health["health"]["report_process_matches"], false);
        assert_eq!(health["health"]["report_stale"], true);
        assert_eq!(health["health"]["report_status"], "archived");
        assert_eq!(health["health"]["source"], "screen");
        assert_eq!(health["state"], "idle");
        let mut delayed = report.clone();
        delayed.sequence += 1;
        assert!(accept(&mut store, &state, 0, &health, delayed, 1002).is_err());
        assert!(store.preserve_conversation(0, Some("recovered"), "recovered-again"));
        let mut store: Store =
            serde_json::from_slice(&serde_json::to_vec(&store).unwrap()).unwrap();
        let (before_publication, live) = store.conversation(0, Some("recovered")).unwrap();
        assert!(!live);
        assert_eq!(before_publication.report.resume_argv, report.resume_argv);
        assert!(store.preserve_conversation(0, Some("recovered"), "retried-recovery"));
        assert!(store.conversation(0, Some("recovered-again")).is_none());
        assert!(store.preserve_conversation(0, Some("recovered"), "recovered-again"));
        let (saved, live) = store.conversation(0, Some("recovered-again")).unwrap();
        assert!(!live);
        assert_eq!(saved.report.epoch.as_deref(), Some("epoch"));
        assert_eq!(saved.report.resume_argv, report.resume_argv);
        assert!(store.conversation(0, Some("recycled-slot")).is_none());
        assert!(store.conversation(1, Some("recovered-again")).is_none());
        state.terminal_epochs.insert(0, "recovered-again".into());
        let mut replacement = report.clone();
        replacement.epoch = Some("recovered-again".into());
        replacement.run_id = uuid::Uuid::new_v4().to_string();
        replacement.conversation_id = Some("new-exact-thread".into());
        replacement.resume_argv = Some(vec![
            "codex".into(),
            "resume".into(),
            "new-exact-thread".into(),
        ]);
        accept(&mut store, &state, 0, &health, replacement.clone(), 1003).unwrap();
        let (current, live) = store.conversation(0, Some("recovered-again")).unwrap();
        assert!(live);
        assert_eq!(current.report.run_id, replacement.run_id);
        assert_ne!(current.report.run_id, report.run_id);
    }
    #[test]
    fn attention_coalesces_heartbeats_but_preserves_new_transitions() {
        let (state, health, mut report) = fixture();
        let mut store = Store::default();
        report.state = Lifecycle::WaitingForApproval;
        accept(&mut store, &state, 0, &health, report.clone(), 1).unwrap();
        report.sequence = 2;
        accept(&mut store, &state, 0, &health, report.clone(), 2).unwrap();
        assert_eq!(store.attention.len(), 1);
        store.attention[0].dismissed = true;
        report.sequence = 3;
        report.state = Lifecycle::Working;
        accept(&mut store, &state, 0, &health, report.clone(), 3).unwrap();
        report.sequence = 4;
        report.state = Lifecycle::WaitingForApproval;
        accept(&mut store, &state, 0, &health, report, 4).unwrap();
        assert_eq!(store.attention.len(), 2);
        assert!(store.attention[0].dismissed);
        assert!(!store.attention[1].dismissed);
        let saved: Store = serde_json::from_slice(&serde_json::to_vec(&store).unwrap()).unwrap();
        assert_eq!(saved.attention.len(), 2);
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn codex_resume_checks_live_writer_and_allows_released_files() {
        let dir = tempfile::tempdir().unwrap();
        let locks = dir.path().join("thread-writer-locks");
        fs::create_dir(&locks).unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        let mut argv = vec!["/bin/codex".into(), "resume".into(), id.clone()];
        let file = fs::File::create(locks.join(format!("{id}.lock"))).unwrap();
        let meta = file.metadata().unwrap();
        let pid = std::process::id();
        let unrelated = tempfile::tempfile_in(dir.path()).unwrap();
        unrelated.lock().unwrap();
        assert!(!holds_codex_writer_lock(pid, &meta));
        file.lock().unwrap();
        assert!(holds_codex_writer_lock(pid, &meta));
        assert!(check_codex_writer(dir.path(), &argv).is_err());
        argv[0] = "other".into();
        check_codex_writer(dir.path(), &argv).unwrap();
        argv[0] = "codex".into();
        file.unlock().unwrap();
        drop(file);
        check_codex_writer(dir.path(), &argv).unwrap();
    }
    fn fixture() -> (ProjectState, Value, Report) {
        let mut state = ProjectState::default();
        state.terminal_epochs.insert(0, "epoch".into());
        let health = json!({"alive":true,"agent":"codex","agent_pid":123,"agent_start_ticks":456,"boot_id":"7a307521-f2e5-4647-8d7e-b1330366037e","state":"idle"});
        let report = Report {
            run_id: uuid::Uuid::new_v4().to_string(),
            sequence: 1,
            epoch: Some("epoch".into()),
            agent_pid: 123,
            agent_start_ticks: 456,
            boot_id: Some("7a307521-f2e5-4647-8d7e-b1330366037e".into()),
            harness: "codex".into(),
            source: "test:hook".into(),
            state: Lifecycle::Working,
            replaces_run: None,
            conversation_id: Some("exact-thread".into()),
            resume_argv: Some(vec!["codex".into(), "resume".into(), "exact-thread".into()]),
            resume_cwd: None,
        };
        (state, health, report)
    }
    #[test]
    fn a_programs_resume_command_saves_how_to_resume_and_nothing_else() {
        let (state, health, mut report) = fixture();
        report.source = PROGRAM_RESUME.into();
        report.state = Lifecycle::Unknown;
        report.conversation_id = None;
        report.resume_argv = Some(vec!["pi".into(), "--session".into(), "abc".into()]);
        report.resume_cwd = Some("/home/user/project".into());
        let mut store = Store::default();
        let record = accept(&mut store, &state, 0, &health, report.clone(), 1000).unwrap();
        // It does not say what the agent is doing.
        let mut live = health.clone();
        live["state"] = json!("working");
        apply_health(&mut live, Some(&record), 1001);
        assert_eq!(live["state"], "working");
        assert_eq!(live["health"]["source"], "screen");
        assert_eq!(live["health"]["report_status"], "resume_command");
        assert_eq!(live["health"]["report_stale"], false);
        let mut later = health.clone();
        apply_health(&mut later, Some(&record), 120_000);
        assert_eq!(later["health"]["report_stale"], false);
        // Its directory must be absolute and go with a command.
        for (cwd, argv) in [
            (Some("project"), report.resume_argv.clone()),
            (Some("/p\u{1b}"), report.resume_argv.clone()),
            (Some("/p"), None),
        ] {
            let mut bad = report.clone();
            bad.resume_cwd = cwd.map(str::to_owned);
            bad.resume_argv = argv;
            assert!(bad.validate().is_err(), "{cwd:?}");
        }
        // Other integrations still name their conversation in the command.
        let mut hook = report.clone();
        hook.source = "test:hook".into();
        assert!(hook.validate().is_err());
    }
    #[test]
    fn a_saved_resume_command_follows_what_the_program_reports() {
        let (state, health, mut report) = fixture();
        let boot = report.boot_id.clone().unwrap();
        let process = ResumeProcess {
            pane: 0,
            pid: report.agent_pid,
            start: report.agent_start_ticks,
            boot: &boot,
            epoch: report.epoch.as_deref(),
        };
        let argv = vec!["pi".to_owned(), "--session".into(), "abc".into()];
        let cwd = "/home/user/project".to_owned();
        let empty = Store::default();
        assert_eq!(
            resume_change(&empty, &process, Some(&argv), Some(&cwd)),
            Some(ResumeChange::Register(None))
        );
        assert_eq!(resume_change(&empty, &process, None, None), None);
        report.source = PROGRAM_RESUME.into();
        report.state = Lifecycle::Unknown;
        report.conversation_id = None;
        report.resume_argv = Some(argv.clone());
        report.resume_cwd = Some(cwd.clone());
        let mut store = Store::default();
        accept(&mut store, &state, 0, &health, report.clone(), 1000).unwrap();
        let run = report.run_id.clone();
        assert_eq!(
            resume_change(&store, &process, Some(&argv), Some(&cwd)),
            None
        );
        assert_eq!(
            resume_change(&store, &process, Some(&argv), None),
            Some(ResumeChange::Register(Some(run.clone())))
        );
        let other = vec!["pi".to_owned()];
        assert_eq!(
            resume_change(&store, &process, Some(&other), Some(&cwd)),
            Some(ResumeChange::Register(Some(run.clone())))
        );
        assert_eq!(
            resume_change(&store, &process, None, None),
            Some(ResumeChange::Withdraw(run))
        );
        // Another process, or another generation of the pane, starts afresh.
        let stranger = ResumeProcess {
            pid: report.agent_pid + 1,
            ..process
        };
        assert_eq!(resume_change(&store, &stranger, None, None), None);
        let recycled = ResumeProcess {
            epoch: Some("other"),
            ..process
        };
        assert_eq!(
            resume_change(&store, &recycled, Some(&argv), Some(&cwd)),
            Some(ResumeChange::Register(None))
        );
        // A hook's own record for the same process is left alone.
        let (_, _, hook) = fixture();
        let mut hooked = Store::default();
        accept(&mut hooked, &state, 0, &health, hook, 1000).unwrap();
        assert_eq!(resume_change(&hooked, &process, Some(&other), None), None);
        assert_eq!(resume_change(&hooked, &process, None, None), None);
    }
    #[test]
    fn reject_delayed_reports_and_conversation_replacement() {
        let (state, health, report) = fixture();
        let mut store = Store::default();
        accept(&mut store, &state, 0, &health, report.clone(), 1000).unwrap();
        assert!(accept(&mut store, &state, 0, &health, report.clone(), 1001).is_err());
        let mut changed = report.clone();
        changed.sequence = 2;
        changed.conversation_id = Some("other-thread".into());
        changed.resume_argv = None;
        assert!(accept(&mut store, &state, 0, &health, changed, 1001).is_err());
        let mut next = report.clone();
        next.run_id = uuid::Uuid::new_v4().to_string();
        assert!(accept(&mut store, &state, 0, &health, next.clone(), 1002).is_err());
        next.replaces_run = Some(report.run_id.clone());
        accept(&mut store, &state, 0, &health, next, 1003).unwrap();
        let mut delayed = report;
        delayed.sequence = 99;
        assert!(accept(&mut store, &state, 0, &health, delayed, 1004).is_err());
        assert_eq!(
            store.runs.len(),
            2,
            "Old conversation references must remain available"
        );
    }
    #[test]
    fn delayed_replacement_cannot_register_in_an_empty_pane_record() {
        let (state, health, mut report) = fixture();
        let mut store = Store::default();
        report.replaces_run = Some(uuid::Uuid::new_v4().to_string());
        assert!(accept(&mut store, &state, 0, &health, report.clone(), 1000).is_err());
        assert!(store.runs.is_empty());
        report.replaces_run = None;
        assert!(accept(&mut store, &state, 0, &health, report, 1001).is_ok());
    }
    #[test]
    fn replacement_after_process_change_still_requires_the_current_run() {
        let (state, mut health, report) = fixture();
        let mut store = Store::default();
        accept(&mut store, &state, 0, &health, report.clone(), 1000).unwrap();
        let mut next = report.clone();
        next.run_id = uuid::Uuid::new_v4().to_string();
        next.agent_start_ticks += 1;
        health["agent_start_ticks"] = json!(next.agent_start_ticks);
        next.replaces_run = Some(uuid::Uuid::new_v4().to_string());
        assert!(accept(&mut store, &state, 0, &health, next.clone(), 1001).is_err());
        assert_eq!(store.active.get(&0), Some(&report.run_id));
        next.replaces_run = Some(report.run_id);
        assert!(accept(&mut store, &state, 0, &health, next, 1002).is_ok());
    }
    #[test]
    fn reject_recycled_panes_and_processes() {
        let (mut state, mut health, report) = fixture();
        let mut store = Store::default();
        health["agent_start_ticks"] = json!(457);
        assert!(accept(&mut store, &state, 0, &health, report.clone(), 1000).is_err());
        health["agent_start_ticks"] = json!(456);
        state.terminal_epochs.insert(0, "recycled".into());
        assert!(accept(&mut store, &state, 0, &health, report.clone(), 1000).is_err());
        state.terminal_epochs.insert(0, "epoch".into());
        health["agent"] = json!("claude");
        assert!(accept(&mut store, &state, 0, &health, report, 1000).is_err());
    }
    #[test]
    fn reboot_invalidates_process_match_but_keeps_conversation_reference() {
        let (state, mut health, report) = fixture();
        let mut store = Store::default();
        let record = accept(&mut store, &state, 0, &health, report.clone(), 1000).unwrap();
        // PIDs, start ticks and wall-clock freshness all collide across boots.
        health["boot_id"] = json!("088f251c-a7de-43cd-a07c-3032d2c12f71");
        let mut delayed = report.clone();
        delayed.sequence = 2;
        assert!(accept(&mut store, &state, 0, &health, delayed, 1001).is_err());
        let mut reused_run = report.clone();
        reused_run.sequence = 2;
        reused_run.boot_id = health["boot_id"].as_str().map(str::to_owned);
        assert!(accept(&mut store, &state, 0, &health, reused_run.clone(), 1001).is_err());
        reused_run.run_id = uuid::Uuid::new_v4().to_string();
        reused_run.sequence = 1;
        accept(&mut store, &state, 0, &health, reused_run, 1001).unwrap();
        assert_eq!(
            store.runs.len(),
            2,
            "Previous conversation must stay archived"
        );
        apply_health(&mut health, Some(&record), 1001);
        assert_eq!(health["health"]["report_process_matches"], false);
        assert_eq!(health["health"]["source"], "screen");
        assert_eq!(health["agent_record"]["conversation_id"], "exact-thread");
        let mut legacy = serde_json::to_value(&record).unwrap();
        legacy.as_object_mut().unwrap().remove("boot_id");
        let legacy: Record = serde_json::from_value(legacy).unwrap();
        legacy.report.validate().unwrap();
        health["boot_id"] = json!(report.boot_id);
        apply_health(&mut health, Some(&legacy), 1001);
        assert_eq!(health["health"]["report_process_matches"], false);
        assert!(
            accept(
                &mut Store::default(),
                &state,
                0,
                &health,
                legacy.report,
                1002
            )
            .is_err()
        );
    }
    #[test]
    fn health_layers_distinguish_backend_failure_and_stale_reports() {
        let (_, health, report) = fixture();
        let record = Record {
            pane: 0,
            observed_ms: 1000,
            report,
        };
        let mut fresh = health.clone();
        apply_health(&mut fresh, Some(&record), 1001);
        assert_eq!(fresh["state"], "working");
        assert_eq!(fresh["health"]["source"], "integration");
        assert_eq!(fresh["health"]["report_status"], "current");
        let mut disconnected = health.clone();
        disconnected["state"] = json!("disconnected");
        apply_health(&mut disconnected, Some(&record), 1001);
        assert_eq!(disconnected["state"], "disconnected");
        assert_eq!(disconnected["health"]["transport"], "disconnected");
        assert_eq!(disconnected["health"]["agent_process"], "running");
        assert_eq!(disconnected["health"]["source"], "transport");
        assert_eq!(
            disconnected["health"]["report_status"],
            "transport_failure_override"
        );
        let mut bridge = health.clone();
        bridge["bridge_connected"] = json!(false);
        apply_health(&mut bridge, Some(&record), 1001);
        assert_eq!(bridge["health"]["transport"], "disconnected");
        assert_eq!(bridge["state"], "working");
        let mut stale = health.clone();
        apply_health(&mut stale, Some(&record), 61001);
        assert_eq!(stale["state"], "idle");
        assert_eq!(stale["health"]["report_stale"], true);
        assert_eq!(stale["health"]["report_status"], "heartbeat_expired");
        let mut skewed = health.clone();
        apply_health(&mut skewed, Some(&record), 999);
        assert_eq!(skewed["health"]["report_status"], "clock_skew");
        let mut failed = health.clone();
        failed["state"] = json!("backend_unavailable");
        apply_health(&mut failed, Some(&record), 1002);
        assert_eq!(failed["health"]["agent_process"], "running");
        assert_eq!(failed["health"]["agent_backend"], "unavailable");
        assert_eq!(failed["state"], "backend_unavailable");
        assert_eq!(
            failed["health"]["report_status"],
            "backend_failure_override"
        );
        // A program's own status outranks a hook's heartbeat.
        let mut program = health.clone();
        program["state"] = json!("waiting_for_approval");
        program["program_reported"] = json!(true);
        apply_health(&mut program, Some(&record), 1001);
        assert_eq!(program["state"], "waiting_for_approval");
        assert_eq!(program["health"]["source"], "program");
        assert_eq!(program["health"]["confidence"], "reported");
        assert_eq!(
            program["health"]["report_status"],
            "program_status_override"
        );
        // A completed turn still shows background work or a prompt on screen.
        let mut finished = record.clone();
        finished.report.state = Lifecycle::Completed;
        for active in ["working", "needs_input", "waiting_for_approval"] {
            let mut screen = health.clone();
            screen["state"] = json!(active);
            apply_health(&mut screen, Some(&finished), 1002);
            assert_eq!(screen["state"], active);
            assert_eq!(screen["health"]["source"], "screen");
            assert_eq!(
                screen["health"]["report_status"],
                "screen_activity_override"
            );
        }
        let mut quiet = health.clone();
        quiet["state"] = json!("idle");
        apply_health(&mut quiet, Some(&finished), 1002);
        assert_eq!(quiet["state"], "completed");
        assert_eq!(quiet["health"]["report_status"], "current");
        let mut shell = health;
        shell["agent_pid"] = Value::Null;
        shell["agent"] = Value::Null;
        apply_health(&mut shell, Some(&record), 1003);
        assert_eq!(shell["health"]["terminal"], "alive");
        assert_eq!(shell["health"]["agent_process"], "absent");
        assert_eq!(shell["health"]["report_status"], "process_mismatch");
        assert_eq!(shell["agent_record"]["conversation_id"], "exact-thread");
    }
    #[test]
    fn resume_requires_an_explicit_reference() {
        let (_, _, mut report) = fixture();
        report.resume_argv = Some(vec!["codex".into(), "resume".into(), "--last".into()]);
        assert!(report.validate().is_err());
        assert!(process_start(std::process::id()).is_some_and(|s| s > 0));
    }
}
