//! Read-only planner snapshots and the single user-authorized acknowledgement.
use crate::{
    categories::{Catalog, UNASSIGNED},
    portfolio_agent, project_state,
    runtime::Config,
    session_catalog,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File, OpenOptions},
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub const ROOT: &str = "/home/bstar/projects/star/starflux";
pub(crate) fn pins(root: &Path) -> Result<()> {
    let manifest = fs::read(root.join("scripts/preview-source-pins.json"))?;
    // Bind the reviewed manifest itself. Changing a script and regenerating
    // its local digest must not authorize a different launcher.
    ensure!(
        format!("{:x}", Sha256::digest(&manifest))
            == "c13944c069fc8f2fec3795390b834e6ffc90ad34bdf9680c3cace771f2b34207",
        "Unreviewed Preview manifest"
    );
    for (name, hash) in serde_json::from_slice::<BTreeMap<String, String>>(&manifest)? {
        let path = root.join(name);
        ensure!(
            path.canonicalize()? == path
                && format!("{:x}", Sha256::digest(fs::read(path)?)) == hash,
            "Stale Preview source"
        );
    }
    Ok(())
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn key(s: &str, max: usize) -> bool {
    (1..=max).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    version: u8,
    session: String,
    portfolio: String,
    jobs: Vec<Job>,
    previews: Vec<Preview>,
}
// Nullable fields are mandatory in v1.
fn nullable<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    Option::deserialize(d)
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub id: String,
    pub project: String,
    status: String,
    owner_pid: u32,
    owner_birth: String,
    #[serde(deserialize_with = "nullable")]
    worker_pid: Option<u32>,
    submitted_at: u64,
    #[serde(deserialize_with = "nullable")]
    started_at: Option<u64>,
    #[serde(deserialize_with = "nullable")]
    finished_at: Option<u64>,
}
impl Job {
    pub fn active(&self) -> bool {
        matches!(self.status.as_str(), "submitted" | "running")
    }
    pub fn error(&self) -> bool {
        matches!(self.status.as_str(), "failed" | "abandoned")
    }
    pub fn detail(&self, time: u64) -> String {
        let ms = self
            .finished_at
            .unwrap_or(time)
            .saturating_sub(self.submitted_at);
        let elapsed = if ms < 1000 {
            format!("{ms}ms")
        } else {
            format!("{}:{:02}", ms / 60000, ms / 1000 % 60)
        };
        format!("{} · {elapsed}", self.status)
    }
    fn alive(&self) -> Option<bool> {
        let stat = fs::read(format!("/proc/{}/stat", self.owner_pid)).ok()?;
        let fields = std::str::from_utf8(stat.rsplit(|b| *b == b')').next()?)
            .ok()?
            .split_whitespace()
            .collect::<Vec<_>>();
        let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
        Some(
            !matches!(*fields.first()?, "Z" | "X")
                && self.owner_birth == format!("{}:{}", boot.trim(), fields.get(19)?),
        )
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Preview {
    id: String,
    project: String,
    target: String,
    #[serde(deserialize_with = "nullable")]
    workspace: Option<u8>,
    status: String,
    created_at: u64,
    updated_at: u64,
    expires_at: u64,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    scope: Scope,
    row: Preview,
    directory: String,
}
impl Request {
    pub fn id(&self) -> &str {
        &self.row.id
    }
    pub fn project(&self) -> &str {
        &self.row.project
    }
    pub fn workspace(&self) -> Option<u8> {
        self.row.workspace
    }
    pub fn current(&self, views: &Views) -> bool {
        self.fresh()
            && views
                .get(&self.scope.group)
                .and_then(|v| v.request.as_ref())
                == Some(self)
    }
    pub fn fresh(&self) -> bool {
        (self.row.created_at..self.row.expires_at).contains(&now())
    }
    pub fn decide(
        &self,
        config: &Config,
        launch: Option<impl FnOnce() -> Result<()>>,
    ) -> Result<()> {
        ensure!(
            self.scope == Scope::new(config, &self.scope.group)?,
            "Portfolio changed"
        );
        self.transition(Path::new(ROOT), launch)
    }
    fn transition(&self, source: &Path, launch: Option<impl FnOnce() -> Result<()>>) -> Result<()> {
        self.commit(launch.is_some(), source)?;
        if let Some(dispatch) = launch {
            dispatch()?;
        }
        Ok(())
    }
    fn commit(&self, accept: bool, source: &Path) -> Result<()> {
        let dir = self.scope.directory()?;
        let lock = private(&dir.join("state.lock"), true)?;
        with_state_lock(lock, |held| self.commit_locked(accept, source, &dir, held))
    }
    fn commit_locked(&self, accept: bool, source: &Path, dir: &Path, lock: &File) -> Result<()> {
        // The planner never replaces its lock. Refuse a directory or lock
        // substitution while this client was waiting.
        let held = lock.metadata()?;
        let current = private(&self.scope.directory()?.join("state.lock"), false)?.metadata()?;
        ensure!(
            (held.dev(), held.ino()) == (current.dev(), current.ino()),
            "Activity lock changed"
        );
        let mut state = self.scope.read(dir)?;
        let row = state
            .previews
            .iter_mut()
            .find(|p| **p == self.row && p.status == "pending")
            .context("Preview changed or already handled")?;
        if accept {
            pins(source)?;
        }
        let member = self.scope.member(&self.scope.catalog()?, &row.project)?;
        ensure!(
            member.local_directory()? == self.directory,
            "Project changed"
        );
        let time = now();
        ensure!(
            (row.created_at..row.expires_at).contains(&time),
            "Preview expired"
        );
        row.status = if accept { "accepted" } else { "dismissed" }.into();
        row.updated_at = time;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut tmp, &state)?;
        tmp.as_file().sync_all()?;
        tmp.persist(dir.join("state.json"))?;
        File::open(dir)?.sync_all()?;
        Ok(())
    }
}
fn with_state_lock(lock: File, commit: impl FnOnce(&File) -> Result<()>) -> Result<()> {
    for attempt in 0..=50 {
        match lock.try_lock() {
            Ok(()) => break,
            Err(std::fs::TryLockError::WouldBlock) if attempt < 50 => {
                std::thread::sleep(Duration::from_millis(10))
            }
            Err(e) => return Err(e.into()),
        }
    }
    // A concurrent fork can retain this open file description until exec.
    // Unlock even on commit errors, and never dispatch if unlocking fails.
    let result = commit(&lock);
    let released = lock.unlock();
    result?;
    released?;
    Ok(())
}

fn private(path: &Path, lock: bool) -> Result<File> {
    let f = OpenOptions::new()
        .read(true)
        .write(lock)
        .create(lock)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let m = f.metadata()?;
    ensure!(
        m.is_file()
            && m.nlink() == 1
            && m.uid() == unsafe { libc::getuid() }
            && m.mode() & 0o7777 == 0o600,
        "Unsafe activity file"
    );
    Ok(f)
}
#[derive(Debug, Clone, PartialEq)]
struct Scope {
    root: PathBuf,
    session: String,
    group: String,
}
#[derive(Deserialize)]
struct Member {
    workspace: String,
    collection: Option<String>,
    directory: Option<String>,
    host: Option<String>,
    ssh_config: Option<String>,
}
impl Member {
    fn local_directory(&self) -> Result<&str> {
        let dir = self
            .directory
            .as_deref()
            .context("Missing project directory")?;
        let target = "projects/EVE/eve-convex";
        ensure!(
            self.host.is_none()
                && self.ssh_config.is_none()
                && (dir == format!("~/{target}")
                    || dir == format!("{}/{target}", std::env::var("HOME")?)),
            "Expected registered local eve-convex"
        );
        Ok(dir)
    }
}
impl Scope {
    fn new(config: &Config, group: &str) -> Result<Self> {
        Ok(Self {
            root: project_state::data_root()?,
            session: session_catalog::group(config),
            group: group.into(),
        })
    }
    fn directory(&self) -> Result<PathBuf> {
        ensure!(
            key(&self.session, 64) && key(&self.group, 64),
            "Invalid scope"
        );
        let mut dir = self.root.clone();
        for part in ["portfolio-agents", &self.session, &self.group, "activity"] {
            dir.push(part);
            let m = dir.symlink_metadata()?;
            ensure!(
                m.is_dir()
                    && m.uid() == unsafe { libc::getuid() }
                    && m.mode() & 0o022 == 0
                    && (part != "activity" || m.mode() & 0o7777 == 0o700),
                "Unsafe activity directory"
            );
        }
        Ok(dir)
    }
    fn catalog(&self) -> Result<Catalog> {
        #[derive(Deserialize)]
        struct Order {
            #[serde(default)]
            categories: Catalog,
        }
        let path = self
            .root
            .parent()
            .context("No sessions")?
            .join("sessions")
            .join(format!("{}.order.json", self.session));
        let c = match path.symlink_metadata() {
            Ok(meta) => {
                ensure!(meta.is_file(), "Unsafe session catalog");
                serde_json::from_slice::<Order>(&fs::read(path)?)?.categories
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Catalog::default(),
            Err(e) => return Err(e.into()),
        };
        ensure!(
            self.group == UNASSIGNED || c.groups.iter().filter(|g| g.id == self.group).count() == 1,
            "Portfolio removed"
        );
        Ok(c)
    }
    fn member(&self, c: &Catalog, id: &str) -> Result<Member> {
        ensure!(
            key(id, 32)
                && !portfolio_agent::is_space(id)
                && c.assignments.get(id).map_or(UNASSIGNED, String::as_str) == self.group,
            "Project moved"
        );
        let path = self.root.join(format!("{id}.json"));
        ensure!(path.symlink_metadata()?.is_file(), "Invalid project");
        let m: Member = serde_json::from_slice(&fs::read(path)?)?;
        ensure!(
            m.workspace == id
                && m.collection
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("default")
                    == self.session,
            "Wrong member"
        );
        Ok(m)
    }
    fn read(&self, dir: &Path) -> Result<Snapshot> {
        let f = private(&dir.join("state.json"), false)?;
        ensure!(f.metadata()?.len() <= 262144, "Oversize snapshot");
        let mut bytes = Vec::new();
        f.take(262145).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= 262144, "Oversize snapshot");
        // Serde also decodes positional arrays as structs. The wire contract
        // requires objects, and the typed pass rejects duplicate/unknown keys.
        let shape: serde_json::Value = serde_json::from_slice(&bytes)?;
        ensure!(
            shape.is_object()
                && ["jobs", "previews"]
                    .iter()
                    .all(|field| shape[*field]
                        .as_array()
                        .is_some_and(|rows| rows.len() <= 128
                            && rows.iter().all(serde_json::Value::is_object))),
            "Invalid activity object"
        );
        let s: Snapshot = serde_json::from_slice(&bytes)?;
        ensure!(
            s.version == 1 && s.session == self.session && s.portfolio == self.group,
            "Invalid snapshot"
        );
        let mut ids = HashSet::new();
        for (id, p) in s
            .jobs
            .iter()
            .map(|j| (&j.id, &j.project))
            .chain(s.previews.iter().map(|r| (&r.id, &r.project)))
        {
            ensure!(
                id.len() == 32
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
                    && ids.insert(id)
                    && key(p, 32),
                "Invalid activity ID"
            );
        }
        for j in &s.jobs {
            let (boot, ticks) = j.owner_birth.split_once(':').context("Invalid owner")?;
            ensure!(
                uuid::Uuid::parse_str(boot)?.to_string() == boot
                    && ticks.parse::<u64>()?.to_string() == ticks
                    && j.owner_pid > 0
                    && j.worker_pid != Some(0)
                    && j.started_at.is_some() == j.worker_pid.is_some()
                    && j.started_at.is_none_or(|t| t >= j.submitted_at)
                    && j.finished_at
                        .is_none_or(|t| t >= j.started_at.unwrap_or(j.submitted_at))
                    && j.active() == j.finished_at.is_none()
                    && match j.status.as_str() {
                        "submitted" => j.started_at.is_none(),
                        "running" | "completed" => j.started_at.is_some(),
                        "failed" | "abandoned" | "canceled" => true,
                        _ => false,
                    },
                "Invalid job"
            );
        }
        let time = now();
        let mut live = false;
        for p in &s.previews {
            ensure!(
                p.target == "eve-convex"
                    && p.workspace.is_none_or(|w| (1..=99).contains(&w))
                    && p.created_at.checked_add(300000) == Some(p.expires_at)
                    && p.updated_at >= p.created_at
                    && p.updated_at <= time
                    && match p.status.as_str() {
                        "pending" => p.updated_at == p.created_at,
                        "accepted" | "dismissed" => p.updated_at < p.expires_at,
                        "expired" => p.updated_at >= p.expires_at,
                        _ => false,
                    },
                "Invalid preview"
            );
            if matches!(p.status.as_str(), "pending" | "accepted") && p.expires_at > time {
                ensure!(!live, "Duplicate preview");
                live = true;
            }
        }
        Ok(s)
    }
    fn has_local_preview(&self) -> Result<bool> {
        let catalog = self.catalog()?;
        Ok(fs::read_dir(&self.root)?.flatten().any(|entry| {
            let path = entry.path();
            path.extension().is_some_and(|e| e == "json")
                && path
                    .file_stem()
                    .and_then(|id| id.to_str())
                    .and_then(|id| self.member(&catalog, id).ok())
                    .is_some_and(|m| m.local_directory().is_ok())
        }))
    }
    fn view(self) -> Result<View> {
        let dir = self.directory()?;
        let lock = dir.join("state.lock");
        if lock.symlink_metadata().is_ok() {
            private(&lock, false)?;
        }
        let s = self.read(&dir)?;
        let catalog = self.catalog()?;
        let request = s
            .previews
            .into_iter()
            .find(|p| p.status == "pending" && p.expires_at > now())
            .and_then(|row| {
                let directory = self
                    .member(&catalog, &row.project)
                    .ok()?
                    .local_directory()
                    .ok()?
                    .to_owned();
                Some(Request {
                    scope: self.clone(),
                    row,
                    directory,
                })
            });
        let mut seen = HashSet::new();
        let mut jobs = vec![];
        for mut j in s.jobs.into_iter().rev() {
            if !seen.insert(j.project.clone()) || self.member(&catalog, &j.project).is_err() {
                continue;
            }
            if j.active() && j.alive() != Some(true) {
                j.status = "abandoned".into();
            }
            jobs.push(j);
        }
        jobs.sort_by_key(|j| !j.active());
        Ok(View {
            jobs,
            request,
            launch: None,
        })
    }
}
#[derive(Debug, Default)]
pub struct View {
    pub jobs: Vec<Job>,
    pub launch: Option<String>,
    pub request: Option<Request>,
}
pub type Views = BTreeMap<String, View>;

/// Keep the first observed loss time until the planner supplies a durable
/// terminal row. Do not rewrite the shared job from the frontend.
pub fn refresh(current: &mut Views, mut incoming: Views) {
    for (group, view) in &mut incoming {
        for job in &mut view.jobs {
            if job.status == "abandoned" && job.finished_at.is_none() {
                job.finished_at = current
                    .get(group)
                    .and_then(|v| {
                        v.jobs
                            .iter()
                            .find(|j| j.id == job.id && j.status == "abandoned")
                    })
                    .and_then(|j| j.finished_at)
                    .or_else(|| Some(now()));
            }
        }
    }
    *current = incoming;
}
// Match portfolio-planner.py's bounded wire format. No diagnostic text,
// monitor name or process identity crosses into the portfolio.
fn launch_status(home: &Path) -> Result<String> {
    let root = home.join(".starflux-preview");
    let meta = root.symlink_metadata()?;
    ensure!(
        meta.is_dir() && meta.uid() == unsafe { libc::getuid() } && meta.mode() & 0o7777 == 0o700
    );
    let file = private(&root.join("latest"), false)?;
    let mut line = String::new();
    (&file).take(129).read_to_string(&mut line)?;
    ensure!(line.len() <= 128);
    let fields = line
        .strip_suffix('\n')
        .context("Incomplete receipt")?
        .split(' ')
        .collect::<Vec<_>>();
    let [stamp, workspace, stage, outcome, ref extra @ ..] = fields[..] else {
        anyhow::bail!("Invalid receipt")
    };
    let detail = match extra {
        [] => String::new(),
        [value] if outcome == "failed" => {
            let parts = value.split(':').collect::<Vec<_>>();
            let [backend, code, total, target, pinned, panels, slot] = parts[..] else {
                anyhow::bail!("Invalid diagnostic")
            };
            ensure!(
                matches!(backend, "wm" | "hypr")
                    && matches!(
                        code,
                        "occupied"
                            | "pinned"
                            | "viewer"
                            | "slots"
                            | "dock"
                            | "count"
                            | "peer"
                            | "inventory"
                    )
                    && [total, target, pinned, panels].iter().all(
                        |v| (1..=5).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_digit())
                    )
                    && (slot == "-"
                        || (slot.len() == 1 && slot.as_bytes()[0].is_ascii_uppercase()))
            );
            format!(
                " · {backend} {code} · windows {total} target {target} pinned {pinned} panels {panels} slot {slot}"
            )
        }
        _ => anyhow::bail!("Invalid receipt"),
    };
    let ms = stamp.parse::<u64>()?;
    let ws = workspace.parse::<u8>()?;
    ensure!(
        stamp.len() == 13
            && ms.to_string() == stamp
            && (1..=99).contains(&ws)
            && ws.to_string() == workspace
    );
    let age = now().checked_sub(ms).context("Future receipt")?;
    let hint = match stage {
        "flux-build" => "Check the Nix dependency build in the terminal",
        "flux-tests-codex-writer" => {
            "Failed test agent_state::tests::codex_resume_checks_live_writer_and_allows_released_files"
        }
        "flux-tests" => "Check failed Cargo tests in the terminal",
        "preparation" => "Check reviewed inputs and builds",
        "preflight" => "Check display, workspace and host readiness",
        "spawn" => "Check viewer executable and reservation",
        "placement" => "Inspect viewer and workspace before retry",
        "recovery" => "Inspect existing viewer and desktop binding",
        "attach-spawn" => "Check attach support and desktop binding",
        "attach-placement" => "Inspect attached viewer before retry",
        _ => anyhow::bail!("Invalid stage"),
    };
    let (outcome, reason) = match outcome {
        "running" => match file.try_lock_shared() {
            Ok(()) => {
                file.unlock()?;
                ("interrupted", hint)
            }
            Err(std::fs::TryLockError::WouldBlock) => ("running", "Await placement checks"),
            Err(e) => return Err(e.into()),
        },
        "verified" if matches!(stage, "placement" | "attach-placement" | "recovery") => {
            ("verified", "Viewer placement checked only")
        }
        "failed" | "interrupted" => (outcome, hint),
        _ => anyhow::bail!("Invalid outcome"),
    };
    let freshness = if age < 900_000 { "Latest" } else { "Stale" };
    let sec = ms / 1000;
    Ok(format!(
        "{freshness} · {:02}:{:02}:{:02} UTC · WS {ws} · {stage} {outcome} · {reason}{detail}",
        sec / 3600 % 24,
        sec / 60 % 60,
        sec % 60
    ))
}

pub fn scan(config: &Config, catalog: &Catalog) -> Views {
    catalog
        .all()
        .into_iter()
        .filter_map(|g| {
            let scope = Scope::new(config, &g.id).ok()?;
            // CLI launches do not require a planner or an activity file.
            let eligible = portfolio_agent::space_id(config, &g.id) == config.workspace
                && scope.has_local_preview().unwrap_or(false);
            let mut view = match scope.view() {
                Ok(view) => view,
                Err(_) if eligible => View::default(),
                Err(_) => return None,
            };
            if eligible {
                view.launch = Some(
                    std::env::var_os("HOME")
                        .and_then(|home| launch_status(Path::new(&home)).ok())
                        .unwrap_or_else(|| "Latest launch unknown".into()),
                );
            }
            Some((g.id.clone(), view))
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::{
        os::unix::fs::PermissionsExt,
        sync::{
            Barrier,
            atomic::{AtomicUsize, Ordering},
        },
    };

    struct Fixture {
        _tmp: tempfile::TempDir,
        scope: Scope,
        file: PathBuf,
        state: Value,
    }
    impl Fixture {
        fn new() -> Self {
            let tmp = tempfile::tempdir().unwrap();
            let scope = Scope {
                root: tmp.path().join("projects"),
                session: "default".into(),
                group: "demo".into(),
            };
            let dir = scope.root.join("portfolio-agents/default/demo/activity");
            fs::create_dir_all(&dir).unwrap();
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
            fs::create_dir(tmp.path().join("sessions")).unwrap();
            fs::write(tmp.path().join("sessions/default.order.json"),json!({"categories":{"groups":[{"id":"demo","name":"Demo"}],"assignments":{"eve":"demo"}}}).to_string()).unwrap();
            fs::write(scope.root.join("eve.json"),json!({"workspace":"eve","directory":"~/projects/EVE/eve-convex","host":null,"ssh_config":null}).to_string()).unwrap();
            let t = now() - 1000;
            let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap();
            let stat = fs::read_to_string("/proc/self/stat").unwrap();
            let ticks = stat
                .rsplit_once(')')
                .unwrap()
                .1
                .split_whitespace()
                .nth(19)
                .unwrap();
            let state = json!({"version":1,"session":"default","portfolio":"demo",
                "jobs":[{"id":"1".repeat(32),"project":"eve","owner_pid":std::process::id(),"owner_birth":format!("{}:{ticks}",boot.trim()),"worker_pid":null,"submitted_at":t,"started_at":null,"finished_at":null,"status":"submitted"}],
                "previews":[{"id":"2".repeat(32),"project":"eve","status":"pending","created_at":t,"updated_at":t,"expires_at":t+300000,"target":"eve-convex","workspace":7}]});
            let f = Self {
                _tmp: tmp,
                scope,
                file: dir.join("state.json"),
                state,
            };
            f.save();
            f
        }
        fn save(&self) {
            fs::write(&self.file, self.state.to_string()).unwrap();
            fs::set_permissions(&self.file, fs::Permissions::from_mode(0o600)).unwrap();
        }
        fn view(&self) -> View {
            self.scope.clone().view().unwrap()
        }
        fn request(&self) -> Request {
            self.view().request.unwrap()
        }
    }
    pub(crate) fn sample_view() -> View {
        let mut f = Fixture::new();
        let t = now() - 62000;
        let job = &mut f.state["jobs"][0];
        job["status"] = json!("running");
        job["submitted_at"] = json!(t);
        job["started_at"] = json!(t + 2);
        job["worker_pid"] = json!(123);
        f.save();
        f.view()
    }
    fn source() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR"))
    }
    #[test]
    fn portfolio_launch_is_private_and_independent_of_requests() -> Result<()> {
        let f = Fixture::new();
        fs::remove_file(&f.file)?;
        assert!(f.scope.has_local_preview()?);
        let home = f._tmp.path();
        let root = home.join(".starflux-preview");
        fs::create_dir(&root)?;
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
        let path = root.join("latest");
        let stamp = now();
        fs::write(&path, format!("{stamp} 2 placement running\n"))?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        let writer = File::open(&path)?;
        writer.lock()?;
        assert!(launch_status(home)?.contains("WS 2 · placement running"));
        writer.unlock()?;
        drop(writer);
        assert!(launch_status(home)?.contains("interrupted"));
        fs::write(&path, format!("{} 2 recovery verified\n", stamp - 900_001))?;
        assert!(launch_status(home)?.starts_with("Stale"));
        fs::write(&path, format!("{stamp} 2 flux-tests-codex-writer failed\n"))?;
        assert!(launch_status(home)?.contains(
            "agent_state::tests::codex_resume_checks_live_writer_and_allows_released_files"
        ));
        fs::write(
            &path,
            format!("{stamp} 2 preflight failed wm:pinned:8:0:8:7:I\n"),
        )?;
        assert!(launch_status(home)?.contains("wm pinned · windows 8"));
        for bad in [
            "preflight failed wm:secret:8:0:8:7:I",
            "spawn verified",
            "placement /secret",
            "placement verified\nTOKEN",
        ] {
            fs::write(&path, format!("{stamp} 2 {bad}\n"))?;
            assert!(launch_status(home).is_err());
        }
        fs::write(&path, format!("{stamp} 2 placement verified\n"))?;
        assert!(launch_status(home)?.contains("placement verified"));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;
        assert!(launch_status(home).is_err());
        fs::write(
            f.scope.root.join("eve.json"),
            json!({"workspace":"eve",
            "directory":"~/projects/EVE/eve-convex", "host":"remote"})
            .to_string(),
        )?;
        assert!(!f.scope.has_local_preview()?);
        Ok(())
    }
    #[test]
    fn packaged_preview_sources_match_reviewed_manifest() -> Result<()> {
        pins(source())
    }
    #[test]
    fn portfolio_planner_mcp_round_trip() -> Result<()> {
        use std::io::{BufRead, BufReader, Write};
        use std::process::{Command, Stdio};
        use std::sync::mpsc;

        let f = Fixture::new();
        fs::remove_file(&f.file)?;
        let home = f._tmp.path();
        let cwd = home.join("projects/EVE/eve-convex");
        fs::create_dir_all(&cwd)?;
        fs::create_dir_all(home.join("projects/star/starflux"))?;
        fs::write(
            f.scope.root.join("flux.json"),
            json!({"workspace":"flux","directory":"~/projects/star/starflux"}).to_string(),
        )?;
        let order = home.join("sessions/default.order.json");
        let mut catalog: Value = serde_json::from_slice(&fs::read(&order)?)?;
        catalog["categories"]["assignments"]["flux"] = json!("demo");
        fs::write(order, catalog.to_string())?;
        let dir = f.file.parent().unwrap().parent().unwrap();
        fs::write(
            dir.join("planner.py"),
            include_bytes!("../scripts/portfolio-planner.py"),
        )?;
        fs::write(
            dir.join("portfolio.json"),
            json!({
                "projects": f.scope.root, "session":"default", "id":"demo",
                "order":home.join("sessions/default.order.json")
            })
            .to_string(),
        )?;
        let python = Command::new("python3")
            .args(["-I", "-c", "import sys; print(sys.executable)"])
            .output()?;
        let python = String::from_utf8(python.stdout)?;
        let fake = home.join("codex");
        fs::write(
            &fake,
            format!("#!{} -I\n", python.trim())
                + r#"
import sys, time
from pathlib import Path
prompt = sys.stdin.read()
if Path.cwd() == Path.home() / 'projects/star/starflux':
    assert sys.argv[sys.argv.index('--sandbox')+1] == 'workspace-write'
    assert prompt.endswith('Reply only STARFLUX_PREVIEW_REVIEW_V1.')
    # Exercise a stricter worker boundary. Landlock denies even project writes.
    import ctypes, os
    libc = ctypes.CDLL(None, use_errno=True)
    rights = ctypes.c_uint64(2 | sum(1 << i for i in range(4, 13)))
    fd = libc.syscall(444, ctypes.byref(rights), 8, 0)
    assert fd >= 0, ctypes.get_errno()
    assert libc.prctl(38, 1, 0, 0, 0) == 0
    assert libc.syscall(446, fd, 0) == 0
    os.close(fd)
    try:
        (Path.home() / 'projects/portfolio-agents/default/demo/activity/probe').touch()
    except PermissionError:
        pass
    else:
        sys.exit(1)
    print('STARFLUX_PREVIEW_REVIEW_V1')
    sys.exit(0)
Path('ready').touch()
for _ in range(1000):
    if Path('release').exists():
        print('done')
        break
    time.sleep(.01)
else:
    sys.exit(1)
"#,
        )?;
        fs::set_permissions(fake, fs::Permissions::from_mode(0o700))?;
        let mut planner = Command::new(python.trim())
            .args(["-IB", "planner.py", "codex"])
            .current_dir(dir)
            .env_clear()
            .env("HOME", home)
            .env("PATH", home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut input = planner.stdin.take().unwrap();
        let output = planner.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let receive = |id: u32| -> Result<Value> {
            let reply: Value = serde_json::from_str(&rx.recv_timeout(Duration::from_secs(3))??)?;
            ensure!(
                reply["id"] == id && reply["result"]["isError"] != true,
                "{reply}"
            );
            Ok(reply["result"].clone())
        };
        writeln!(
            input,
            "{}",
            json!({"jsonrpc":"2.0","id":0,"method":"tools/list"})
        )?;
        let tools = receive(0)?;
        for name in ["get_status", "request_preview"] {
            assert!(
                tools["tools"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|t| t["name"] == name)
            );
        }
        let mut send = |id: u32, name: &str, args: Value| {
            writeln!(
                input,
                "{}",
                json!({
                    "jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":args}
                })
            )
        };
        send(1, "delegate", json!({"project":"eve","task":"wait"}))?;
        for _ in 0..300 {
            if cwd.join("ready").exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(cwd.join("ready").exists());
        let mut call = |id, name: &str, args| -> Result<Value> {
            send(id, name, args)?;
            Ok(serde_json::from_str(
                receive(id)?["content"][0]["text"].as_str().unwrap(),
            )?)
        };
        assert_eq!(call(2, "list_projects", json!({}))?["eve"], "eve");
        assert_eq!(
            call(3, "get_status", json!({}))?["jobs"][0]["status"],
            "running"
        );
        assert_eq!(f.view().jobs[0].status, "running");
        let args = json!({"project":"eve","workspace":7});
        let task = json!({"project":"flux","task":"Request desktop review of eve-convex on workspace 2 on the main monitor. Reply only STARFLUX_PREVIEW_REVIEW_V1."});
        let first = call(4, "delegate", task.clone())?["preview"].clone();
        assert_eq!(first["status"], "pending");
        assert_eq!(first["workspace"], 2);
        assert_eq!(call(11, "delegate", task)?["preview"], first);
        assert_eq!(f.request().workspace(), Some(2));
        let dismissed = f.request();
        assert_eq!(first["id"], dismissed.id());
        dismissed.transition(source(), None::<fn() -> Result<()>>)?;
        assert!(f.view().request.is_none());
        assert_eq!(
            call(5, "get_status", json!({}))?["previews"][0]["status"],
            "dismissed"
        );
        let next = call(6, "request_preview", args.clone())?;
        assert_eq!(call(7, "request_preview", args.clone())?, next);
        let request = f.request();
        assert_eq!(next["id"], request.id());
        assert_eq!(request.workspace(), Some(7));
        let calls = AtomicUsize::new(0);
        let dispatch = || {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(())
        };
        request.transition(source(), Some(dispatch))?;
        assert!(request.transition(source(), Some(dispatch)).is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(f.view().request.is_none());
        let receipts = home.join(".starflux-preview");
        fs::create_dir(&receipts)?;
        fs::set_permissions(&receipts, fs::Permissions::from_mode(0o700))?;
        let latest = receipts.join("latest");
        fs::write(&latest, format!("{} 2 spawn failed\n", now()))?;
        fs::set_permissions(&latest, fs::Permissions::from_mode(0o600))?;
        let status = call(8, "get_status", json!({}))?;
        assert_eq!(status["launch"]["workspace"], 2);
        assert_eq!(status["launch"]["outcome"], "failed");
        assert_eq!(status["launch"]["placement_verified"], false);
        assert!(launch_status(home)?.contains("WS 2 · spawn failed"));
        assert_eq!(status["previews"][1]["status"], "accepted");
        assert_eq!(call(9, "request_preview", args)?, status["previews"][1]);
        fs::write(cwd.join("release"), "")?;
        assert_eq!(receive(1)?["content"][0]["text"], "done");
        assert_eq!(
            call(10, "get_status", json!({}))?["jobs"][0]["status"],
            "completed"
        );
        assert_eq!(f.view().jobs[0].status, "completed");
        drop(input);
        assert!(planner.wait()?.success());
        Ok(())
    }

    #[test]
    fn portfolio_worker_timing_and_fast_terminal_snapshots() {
        let mut f = Fixture::new();
        let t = f.state["jobs"][0]["submitted_at"].as_u64().unwrap();
        assert_eq!(f.view().jobs[0].detail(t + 123), "submitted · 123ms");
        f.state["jobs"][0]["worker_pid"] = json!(123);
        f.state["jobs"][0]["started_at"] = json!(t + 2);
        f.state["jobs"][0]["status"] = json!("running");
        f.save();
        assert_eq!(f.view().jobs[0].detail(t + 62000), "running · 1:02");
        f.state["jobs"][0]["owner_pid"] = json!(u32::MAX);
        f.save();
        assert_eq!(f.view().jobs[0].status, "abandoned");
        let mut views = Views::new();
        refresh(&mut views, Views::from([("demo".into(), f.view())]));
        views.get_mut("demo").unwrap().jobs[0].finished_at = Some(t + 200);
        refresh(&mut views, Views::from([("demo".into(), f.view())]));
        assert_eq!(views["demo"].jobs[0].detail(t + 5000), "abandoned · 200ms");
        for status in ["completed", "failed", "canceled", "abandoned"] {
            f.state["jobs"][0]["status"] = json!(status);
            f.state["jobs"][0]["finished_at"] = json!(t + 9);
            f.save();
            let j = f.view().jobs.remove(0);
            assert!(!j.active());
            assert_eq!(j.detail(t + 120000), format!("{status} · 9ms"));
        }
        f.state["jobs"][0]["status"] = json!("failed");
        f.state["jobs"][0]["worker_pid"] = Value::Null;
        f.state["jobs"][0]["started_at"] = Value::Null;
        f.save();
        assert!(f.view().jobs[0].error());
    }
    #[test]
    fn portfolio_two_clients_commit_once_before_inert_dispatch() {
        let f = Fixture::new();
        let barrier = Barrier::new(2);
        let calls = AtomicUsize::new(0);
        let client = || {
            let r = f.request();
            assert_eq!(r.workspace(), Some(7));
            barrier.wait();
            r.transition(
                source(),
                Some(|| {
                    let state: Value = serde_json::from_slice(&fs::read(&f.file)?)?;
                    assert_eq!(state["previews"][0]["status"], "accepted");
                    assert_eq!(state["jobs"], f.state["jobs"]);

                    calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }),
            )
        };
        std::thread::scope(|s| {
            let a = s.spawn(client);
            let b = s.spawn(client);
            let results = [a.join().unwrap(), b.join().unwrap()];
            assert_eq!(
                results.iter().filter(|r| r.is_ok()).count(),
                1,
                "{results:?}"
            );
        });
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(f.view().request.is_none());
    }
    #[test]
    fn portfolio_state_lock_releases_with_inherited_descriptor() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("state.lock");
        for fail in [false, true] {
            let lock = private(&path, true)?;
            // Like fork, try_clone keeps the same open file description alive.
            let inherited = lock.try_clone()?;
            let contender = private(&path, true)?;
            let result = with_state_lock(lock, |_| {
                assert!(matches!(
                    contender.try_lock(),
                    Err(std::fs::TryLockError::WouldBlock)
                ));
                ensure!(!fail, "commit failed");
                Ok(())
            });
            assert_eq!(result.is_err(), fail);
            contender.try_lock()?;
            contender.unlock()?;
            drop(inherited);
        }
        Ok(())
    }
    #[test]
    fn portfolio_failed_dispatch_is_terminal_and_unlocked() {
        let f = Fixture::new();
        let r = f.request();
        let result = r.transition(
            source(),
            Some(|| {
                let probe = private(&f.file.with_file_name("state.lock"), false)?;
                probe.try_lock()?;
                probe.unlock()?;
                anyhow::bail!("inert failure")
            }),
        );
        assert_eq!(result.unwrap_err().to_string(), "inert failure");
        assert!(f.view().request.is_none());
        assert!(r.transition(source(), Some(|| panic!())).is_err());
    }
    #[test]
    fn portfolio_cancel_expiry_and_stale_consent() {
        let mut f = Fixture::new();
        let r = f.request();
        r.transition(source(), None::<fn() -> Result<()>>).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&f.file).unwrap()).unwrap()["previews"][0]["status"],
            "dismissed"
        );
        assert!(f.view().request.is_none());
        assert!(r.transition(source(), Some(|| panic!())).is_err());
        f.state["previews"][0]["workspace"] = json!(8);
        f.save();
        assert!(r.transition(source(), Some(|| panic!())).is_err());
        let t = now() - 300000;
        let p = &mut f.state["previews"][0];
        p["created_at"] = json!(t);
        p["updated_at"] = json!(t);
        p["expires_at"] = json!(t + 300000);
        f.save();
        assert!(f.view().request.is_none());
        assert!(r.transition(source(), Some(|| panic!())).is_err());
    }
    #[test]
    fn portfolio_rejects_untrusted_rows_and_storage() {
        let mut f = Fixture::new();
        let r = f.request();
        let original = f.state.clone();
        for (k, v) in [
            ("workspace", json!(0)),
            ("workspace", json!(true)),
            ("workspace", json!(100)),
            ("command", json!("echo")),
            ("project", json!("../eve")),
            ("target", json!("/tmp/x")),
            ("status", json!("ready")),
        ] {
            f.state = original.clone();
            f.state["previews"][0][k] = v;
            f.save();
            assert!(f.scope.clone().view().is_err(), "{k}");
            assert!(r.transition(source(), Some(|| panic!())).is_err());
        }
        f.state = original.clone();
        f.state["previews"]
            .as_array_mut()
            .unwrap()
            .push(original["previews"][0].clone());
        f.state["previews"][1]["id"] = json!("3".repeat(32));
        f.save();
        assert!(f.scope.clone().view().is_err());
        f.state = original.clone();
        f.state["previews"][0]
            .as_object_mut()
            .unwrap()
            .remove("workspace");
        f.save();
        assert!(f.scope.clone().view().is_err());
        f.state = original.clone();
        f.state["previews"][0] = json!([]);
        f.save();
        assert!(f.scope.clone().view().is_err());
        f.state = original.clone();
        f.state["session"] = json!("elsewhere");
        f.save();
        assert!(f.scope.clone().view().is_err());
        f.state = original;
        f.save();
        fs::hard_link(&f.file, f.file.with_file_name("alias")).unwrap();
        assert!(f.scope.clone().view().is_err());
        fs::remove_file(&f.file).unwrap();
        std::os::unix::fs::symlink("alias", &f.file).unwrap();
        assert!(f.scope.clone().view().is_err());
    }
    #[test]
    fn portfolio_rechecks_pins_registration_and_group() {
        let f = Fixture::new();
        let r = f.request();
        assert!(r.transition(&f.scope.root, Some(|| panic!())).is_err());
        for (key, v) in [
            ("host", "remote"),
            ("ssh_config", "config"),
            ("directory", "/tmp/eve-convex"),
            ("collection", "other"),
            ("workspace", "alias"),
        ] {
            let mut member = json!({"workspace":"eve","directory":"~/projects/EVE/eve-convex"});
            member[key] = json!(v);
            fs::write(f.scope.root.join("eve.json"), member.to_string()).unwrap();
            assert!(f.view().request.is_none());
            assert!(r.transition(source(), Some(|| panic!())).is_err());
        }
        let f = Fixture::new();
        let r = f.request();
        fs::write(f._tmp.path().join("sessions/default.order.json"), "{}").unwrap();
        assert!(r.transition(source(), Some(|| panic!())).is_err());
    }
}
