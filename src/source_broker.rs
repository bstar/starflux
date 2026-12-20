//! Retained native PTYs behind a private local control socket. A controller's
//! connection owns neither the PTY nor the source parser. Not yet selected by
//! the application's production backend or capability advertisement.
use crate::{
    graphics_decode::{Completion, Pool},
    graphics_owner::Owner,
    graphics_resources::{Budget, Lease, Resources},
    graphics_store::{Generation, Geometry},
    graphics_transfer::Error,
};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
        unix::{
            fs::{MetadataExt, OpenOptionsExt},
            net::{UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
#[path = "source_broker/launch_fence.rs"]
mod launch_fence;
#[path = "source_broker/process.rs"]
pub mod process;
#[path = "source_broker/render.rs"]
mod render;
#[path = "source_broker/retirement.rs"]
pub mod retirement;
#[path = "source_broker/service.rs"]
pub mod service;
#[path = "source_broker/shutdown.rs"]
pub mod shutdown;
#[path = "source_broker/supervision.rs"]
pub mod supervision;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
const INPUT: usize = 1024 * 1024;
const REQUEST: usize = 2 * 1024 * 1024;
const OUTPUT: usize = 4 * 1024 * 1024;
const PTY_QUEUE: usize = 2 * 1024 * 1024;
const SOURCES: usize = 1024;
const CLIENTS: usize = 16;
pub use crate::native_protocol::Reference;
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Size {
    pub rows: u16,
    pub columns: u16,
    pub cell: [u16; 2],
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Palette {
    pub foreground: [u8; 3],
    pub background: [u8; 3],
    pub ansi: [[u8; 3]; 16],
}
impl Palette {
    fn color(&self, color: vt100::Color, foreground: bool) -> [u8; 3] {
        match color {
            vt100::Color::Default => {
                if foreground {
                    self.foreground
                } else {
                    self.background
                }
            }
            vt100::Color::Rgb(r, g, b) => [r, g, b],
            vt100::Color::Idx(i) if i < 16 => self.ansi[usize::from(i)],
            vt100::Color::Idx(i) if i >= 232 => [8 + (i - 232) * 10; 3],
            vt100::Color::Idx(i) => {
                let n = i - 16;
                let level = |v| if v == 0 { 0 } else { 55 + 40 * v };
                [level(n / 36), level(n / 6 % 6), level(n % 6)]
            }
        }
    }
}
impl Size {
    fn geometry(&self) -> Result<Geometry> {
        ensure!(
            (1..=192).contains(&self.rows)
                && (1..=512).contains(&self.columns)
                && self.cell.iter().all(|n| (1..=256).contains(n)),
            "Invalid source geometry"
        );
        ensure!(
            u32::from(self.rows) * u32::from(self.cell[1]) <= u32::from(u16::MAX)
                && u32::from(self.columns) * u32::from(self.cell[0]) <= u32::from(u16::MAX),
            "Source pixel geometry exceeds kernel PTY bounds"
        );
        Ok(Geometry {
            rows: self.rows,
            columns: self.columns,
            cell: self.cell,
        })
    }
    fn pty(&self) -> PtySize {
        PtySize {
            rows: self.rows,
            cols: self.columns,
            pixel_width: self.columns.saturating_mul(self.cell[0]),
            pixel_height: self.rows.saturating_mul(self.cell[1]),
        }
    }
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Launch {
    pub id: String,
    pub epoch: String,
    pub argv: Vec<String>,
    pub directory: PathBuf,
    pub size: Size,
    pub palette: Palette,
}
impl Launch {
    fn validate_shape(&self) -> Result<()> {
        canonical_uuid(&self.id)?;
        canonical_uuid(&self.epoch)?;
        self.size.geometry()?;
        ensure!(
            !self.argv.is_empty()
                && self.argv.len() <= 64
                && self
                    .argv
                    .iter()
                    .all(|a| a.len() <= 4096 && !a.contains('\0'))
                && self.argv.iter().map(String::len).sum::<usize>() <= 32768,
            "Invalid source command"
        );
        ensure!(
            self.directory.is_absolute(),
            "Source directory must be absolute"
        );
        Ok(())
    }
    fn validate(&self) -> Result<()> {
        self.validate_shape()?;
        ensure!(self.directory.is_dir(), "Source directory is unavailable");
        Ok(())
    }
    pub(crate) fn digest(&self) -> Result<String> {
        Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(self)?)))
    }
}
#[derive(Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Hello,
    Open {
        launch: Launch,
    },
    ResolveLaunch {
        id: String,
        epoch: String,
        digest: String,
        #[serde(default)]
        seal: bool,
    },
    Inspect {
        source: Reference,
    },
    List,
    Input {
        source: Reference,
        data: String,
    },
    Paste {
        source: Reference,
        text: String,
    },
    GuardedInput {
        source: Reference,
        data: String,
        agent: Option<process::Agent>,
    },
    Resize {
        source: Reference,
        size: Size,
    },
    ClearHistory {
        source: Reference,
    },
    Cells {
        source: Reference,
        size: Size,
        palette: Palette,
    },
    Watch {
        #[serde(default)]
        pixels: bool,
        source: Reference,
        view: String,
        epoch: u64,
        generation: u64,
        focused: bool,
        size: Size,
        palette: Palette,
    },
    Ack {
        view: String,
        epoch: u64,
        sequence: u64,
    },
    Unwatch {
        view: String,
        epoch: u64,
    },
    Screen {
        source: Reference,
        history: u16,
    },
    Close {
        source: Reference,
    },
    Shutdown {
        instance: String,
    },
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub version: u8,
    pub id: u64,
    pub token: String,
    pub action: Action,
}
fn canonical_uuid(value: &str) -> Result<uuid::Uuid> {
    let id = uuid::Uuid::parse_str(value)?;
    ensure!(id.to_string() == value, "Noncanonical source identity");
    Ok(id)
}
fn start_ticks(pid: u32) -> Result<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"))?;
    stat.rsplit_once(')')
        .context("Process identity unavailable")?
        .1
        .split_whitespace()
        .nth(19)
        .context("Process start unavailable")?
        .parse()
        .map_err(Into::into)
}
/// The start ticks of a process that may own a resume command on the
/// terminal `tty`: alive, this user's, and with that terminal as its own.
fn resume_owner(pid: u32, tty: Option<u64>) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    let tty = tty?;
    if fs::metadata(format!("/proc/{pid}")).ok()?.uid() != unsafe { libc::getuid() } {
        return None;
    }
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let fields = stat
        .rsplit_once(')')?
        .1
        .split_whitespace()
        .collect::<Vec<_>>();
    (fields.get(4)?.parse::<u64>().ok()? == tty).then_some(())?;
    fields.get(19)?.parse().ok()
}
fn nonblocking(fd: RawFd) -> Result<()> {
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    ensure!(flags >= 0, "Cannot inspect descriptor flags");
    ensure!(
        unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } >= 0,
        "Cannot set nonblocking source I/O"
    );
    Ok(())
}
fn source_environment(command: &mut CommandBuilder) {
    crate::host_env::apply_pty(command);
    command.env("TERM", "xterm-256color");
    command.env("COLORTERM", "truecolor");
    for name in [
        "TMUX",
        "TMUX_PANE",
        "KITTY_PID",
        "KITTY_WINDOW_ID",
        "KITTY_LISTEN_ON",
        "TERM_PROGRAM",
        "TERM_PROGRAM_VERSION",
        "WINDOWID",
        "STARFLUX_PLUGIN_JOB_ID",
        "STARFLUX_PLUGIN_PANE_ID",
    ] {
        command.env_remove(name);
    }
    // Match the packaged host helper: application-private media tools and
    // configuration must not shadow the project's host tools.
    if let Some(path) = command
        .get_env("STARFLUX_SYSTEM_PATH")
        .map(std::ffi::OsStr::to_owned)
    {
        command.env("PATH", path);
        for name in [
            "STARFLUX_SYSTEM_PATH",
            "GST_PLUGIN_SYSTEM_PATH_1_0",
            "GST_PLUGIN_SCANNER",
            "GST_REGISTRY",
            "ALSA_CONFIG_DIR",
            "ALSA_CONFIG_PATH",
            "ALSA_PLUGIN_DIR",
        ] {
            command.env_remove(name);
        }
    }
}
struct Source {
    reference: Reference,
    digest: String,
    owner: Owner,
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
    reader: Box<dyn Read + Send>,
    writer: Box<dyn Write + Send>,
    waiting: Option<Vec<u8>>,
    out: VecDeque<PendingWrite>,
    queued: usize,
    io_limits: IoLimits,
    eof: bool,
    input_failed: bool,
    pidfd: OwnedFd,
    stopping_at: Option<Instant>,
    exit: bool,
    tree_retired: bool,
    error: Option<String>,
    size: Size,
    revision: u64,
    /// The foreground process group when the last program status arrived;
    /// the status describes that program only while it stays in front.
    program_group: Option<libc::pid_t>,
    program_seen: u64,
    /// Commands programs gave for bringing them back (OSC 7577), and this
    /// terminal's device, which a report's owner must have as its own.
    resume: crate::program_resume::Records,
    tty: Option<u64>,
}
struct StartingChild(Option<Box<dyn Child + Send + Sync>>);
impl Drop for StartingChild {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            if matches!(child.try_wait(), Ok(None))
                && let Some(pid) = child.process_id()
            {
                let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
                if fd >= 0 {
                    let fd = unsafe { OwnedFd::from_raw_fd(fd as RawFd) };
                    let _ = unsafe {
                        libc::syscall(
                            libc::SYS_pidfd_send_signal,
                            fd.as_raw_fd(),
                            libc::SIGHUP,
                            std::ptr::null::<libc::siginfo_t>(),
                            0,
                        )
                    };
                }
            }
            let _ = child.wait();
        }
    }
}
struct PendingWrite {
    bytes: Vec<u8>,
    offset: usize,
    _memory: Lease,
}
#[derive(Clone)]
struct IoLimits {
    input: Budget,
    replies: Budget,
}
impl Source {
    fn launch(
        spec: &Launch,
        owner: &crate::native_protocol::Identity,
        receipts: &Path,
        resources: Resources,
        io_limits: IoLimits,
    ) -> Result<Self> {
        spec.validate()?;
        let boot = owner.boot.as_str();
        let digest = spec.digest()?;
        // A consumed ID is never replayed after daemon loss, failed spawn or an
        // uncertain response. A new explicit launch needs a fresh source ID.
        let receipt = receipts.join(format!("{}.json", spec.id));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(receipt)
            .context(
                "Source launch already consumed; reconnect or explicitly create a fresh source",
            )?;
        file.write_all(&serde_json::to_vec(&json!({"version":1,"id":spec.id,"epoch":spec.epoch,"digest":digest,"boot":boot,"broker_pid":std::process::id()}))?)?;
        file.sync_all()?;
        fs::File::open(receipts)?.sync_all()?;
        let pair = native_pty_system().openpty(spec.size.pty())?;
        let fd = pair
            .master
            .as_raw_fd()
            .context("Source platform has no native PTY descriptor")?;
        nonblocking(fd)?;
        // A retained owner may outlive replacement/unlinking of its installed
        // path. Launch this loaded image, never a deleted path or newer binary.
        let mut command = CommandBuilder::new("/proc/self/exe");
        command.arg("--native-source-supervisor");
        command.arg("--retirement-v1");
        command.arg(serde_json::to_string(&retirement::Intent::new(
            spec, owner, receipts,
        )?)?);
        command.args(&spec.argv);
        command.cwd(&spec.directory);
        source_environment(&mut command);
        // Each terminal's own token, never one inherited from outside.
        let resume_token = crate::program_resume::token();
        command.env(crate::program_resume::TOKEN_ENV, &resume_token);
        let tty = pair.master.tty_name().and_then(|path| {
            use std::os::unix::fs::MetadataExt;
            let rdev = fs::metadata(path).ok()?.rdev();
            let (major, minor) = (libc::major(rdev), libc::minor(rdev));
            // The encoding /proc/<pid>/stat uses for tty_nr.
            Some(
                u64::from(minor & 0xff)
                    | (u64::from(major) << 8)
                    | (u64::from(minor & !0xff) << 12),
            )
        });
        let mut child = StartingChild(Some(pair.slave.spawn_command(command)?));
        drop(pair.slave);
        let pid = child
            .0
            .as_ref()
            .unwrap()
            .process_id()
            .context("Source PID unavailable")?;
        let pidfd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
        ensure!(pidfd >= 0, "Native source ownership requires pidfd support");
        let pidfd = unsafe { OwnedFd::from_raw_fd(pidfd as RawFd) };
        let reference = Reference {
            id: spec.id.clone(),
            epoch: spec.epoch.clone(),
            boot: boot.into(),
            pid,
            start_ticks: start_ticks(pid)?,
        };
        // Starting the guardian is not proof that the requested program exec'd.
        // The single-threaded guardian records Command::spawn's result before
        // the initializer publishes the source. Lost/missing acknowledgement
        // consumes the launch ID and retires this guardian; it is never replayed.
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut ended = false;
        loop {
            if retirement::started(receipts, owner, &reference, &digest)?.is_some() {
                break;
            }
            ensure!(
                !ended,
                "Supervisor ended before acknowledging terminal startup"
            );
            ensure!(
                Instant::now() < deadline,
                "Supervisor startup acknowledgement timed out"
            );
            ended = child.0.as_mut().unwrap().try_wait()?.is_some();
            if !ended {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        let mut owner = Owner::new(
            Generation {
                host: "local".into(),
                boot: canonical_uuid(boot)?,
                pid,
                start_ticks: reference.start_ticks,
                epoch: canonical_uuid(&spec.epoch)?,
            },
            spec.size.geometry()?,
            resources,
        )
        .map_err(|e| anyhow::anyhow!("Source parser: {e:?}"))?;
        owner.set_palette([spec.palette.foreground, spec.palette.background]);
        owner.set_resume_token(resume_token);
        let reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;
        Ok(Self {
            reference,
            digest,
            owner,
            master: pair.master,
            child: child.0.take().unwrap(),
            reader,
            writer,
            waiting: None,
            out: VecDeque::new(),
            queued: 0,
            io_limits,
            eof: false,
            input_failed: false,
            pidfd,
            stopping_at: None,
            exit: false,
            tree_retired: false,
            error: None,
            size: spec.size.clone(),
            revision: 0,
            program_group: None,
            program_seen: 0,
            resume: Default::default(),
            tty,
        })
    }
    fn guard(&self, reference: &Reference) -> Result<()> {
        ensure!(
            *reference == self.reference,
            "Source incarnation changed; action rejected"
        );
        Ok(())
    }
    /// The program in front that reports its own status, by the family name
    /// it gives (its app name, else `program`).
    fn reported_program(&self) -> Option<String> {
        let (status, _) = self.owner.program_status();
        let status = status?;
        (self.program_group.is_some() && self.program_group == self.master.process_group_leader())
            .then(|| {
                status
                    .app
                    .as_deref()
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_else(|| "program".into())
            })
    }
    fn info(&self) -> Value {
        let (program, _) = self.owner.program_status();
        let program = program.map(|status| {
            let foreground = self.reported_program().is_some();
            json!({"state":status.state,"kind":status.kind,"lifecycle":status.lifecycle(),"app":status.app,"title":status.title,"message":status.msg,"family":self.reported_program(),"foreground":foreground})
        });
        let resume = self.resume.records().collect::<Vec<_>>();
        json!({"program_resume":resume,"program_status":program,"source":self.reference,"launch_digest":self.digest,"alive":!self.exit,"exited":self.exit,"closing":self.stopping_at.is_some(),"process_tree_supervised":true,"retirement_verified":self.tree_retired,"eof":self.eof,"input_available":!self.exit&&!self.eof&&!self.input_failed&&self.stopping_at.is_none(),"input_modes":self.modes(),"error":self.error,"size":self.size,"revision":self.revision,"terminal_metadata":{"title":self.owner.metadata().title,"icon_name":self.owner.metadata().icon_name,"audible":self.owner.metadata().audible,"visual":self.owner.metadata().visual,"clipboard_sequence":self.owner.metadata().clipboard_sequence,"clipboard_bytes":self.owner.metadata().clipboard.as_ref().map_or(0,String::len),"rejected":self.owner.metadata().rejected},"graphics_usage":self.owner.store().usage(),"buffered_output":self.owner.buffered(),"queued_input":self.queued})
    }
    fn modes(&self) -> Value {
        let screen = self.owner.screen();
        json!({"alternate":screen.alternate_screen(),"bracketed_paste":screen.bracketed_paste(),"application_cursor":screen.application_cursor(),"application_keypad":screen.application_keypad(),"mouse":format!("{:?}",screen.mouse_protocol_mode()),"mouse_encoding":format!("{:?}",screen.mouse_protocol_encoding())})
    }
    fn pollfd(&self) -> libc::pollfd {
        libc::pollfd {
            fd: if self.eof && self.out.is_empty() {
                -1
            } else {
                self.master.as_raw_fd().unwrap()
            },
            events: if !self.eof && self.waiting.is_none() {
                libc::POLLIN
            } else {
                0
            } | if !self.out.is_empty() {
                libc::POLLOUT
            } else {
                0
            },
            revents: 0,
        }
    }
    fn step(&mut self, events: i16) -> Result<()> {
        let previous_status = (self.exit, self.eof, self.input_failed);
        self.observe_exit()?;
        // The per-source supervisor owns graceful escalation and must remain
        // alive until all descendants are gone. Killing only it would orphan
        // detached children and make exit/EOF an invalid retirement proof.
        if self.waiting.is_none()
            && !self.eof
            && events & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0
        {
            let mut bytes = [0; 8192];
            match self.reader.read(&mut bytes) {
                Ok(0) => self.eof = true,
                Ok(n) => {
                    crate::latency_trace::mark("5 owner-pty-read");
                    self.waiting = Some(bytes[..n].to_vec())
                }
                Err(e)
                    if e.kind() == io::ErrorKind::WouldBlock
                        || e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) if e.raw_os_error() == Some(libc::EIO) => self.eof = true,
                Err(e) => {
                    self.eof = true;
                    return Err(e.into());
                }
            }
        }
        if let Some(bytes) = &self.waiting {
            match self.owner.ingest(bytes) {
                Ok(true) => self.waiting = None,
                Ok(false) => (),
                Err(e) => {
                    self.error = Some(format!("Source parser unavailable: {e:?}"));
                    self.waiting = None;
                }
            }
        }
        if self.owner.advance_animations(Instant::now()) {
            self.revision = self.revision.saturating_add(1);
        }
        match self.owner.pump(8192, Instant::now()) {
            Ok(n) if n > 0 => self.revision = self.revision.saturating_add(1),
            Ok(_) => (),
            Err(e) => self.error = Some(format!("Source parser unavailable: {e:?}")),
        }
        for outcome in self.owner.take_resume_reports() {
            let tty = self.tty;
            self.resume.apply(outcome, |pid| resume_owner(pid, tty));
        }
        let (_, sequence) = self.owner.program_status();
        if sequence != self.program_seen {
            self.program_seen = sequence;
            self.program_group = self.master.process_group_leader();
        }
        if self.queued + 8192 <= PTY_QUEUE
            && self.out.len() < 256
            && let Some(mut memory) = self.io_limits.replies.reserve(16384)
        {
            let bytes = self.owner.drain_replies(8192);
            if !bytes.is_empty() {
                memory.shrink_to(bytes.capacity());
                self.queued += bytes.len();
                self.out.push_back(PendingWrite {
                    bytes,
                    offset: 0,
                    _memory: memory,
                });
            }
        }
        if events & libc::POLLOUT != 0 && !self.out.is_empty() {
            let message = self.out.front_mut().unwrap();
            let end = (message.offset + 8192).min(message.bytes.len());
            match self.writer.write(&message.bytes[message.offset..end]) {
                Ok(0) => {
                    self.error = Some("Source input closed".into());
                    self.input_failed = true;
                    self.out.clear();
                    self.queued = 0;
                }
                Ok(n) => {
                    crate::latency_trace::mark("4 owner-pty-written");
                    message.offset += n;
                    self.queued -= n;
                    if message.offset == message.bytes.len() {
                        self.out.pop_front();
                    }
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) => {}
                Err(e) => {
                    self.error = Some(format!("Source input unavailable: {e}"));
                    self.out.clear();
                    self.queued = 0;
                    self.input_failed = true;
                }
            }
        }
        if previous_status != (self.exit, self.eof, self.input_failed) {
            self.revision = self.revision.saturating_add(1);
        }
        Ok(())
    }
    fn observe_exit(&mut self) -> Result<()> {
        if !self.exit
            && let Some(status) = self.child.try_wait()?
        {
            self.exit = true;
            self.tree_retired = status.signal().is_none();
            if !self.tree_retired {
                self.error = Some(
                    "Terminal supervisor exited abnormally; descendant retirement is unverified"
                        .into(),
                );
            }
        }
        Ok(())
    }
    fn signal(&self, signal: i32) -> Result<()> {
        let result = unsafe {
            libc::syscall(
                libc::SYS_pidfd_send_signal,
                self.pidfd.as_raw_fd(),
                signal,
                std::ptr::null::<libc::siginfo_t>(),
                0,
            )
        };
        if result < 0 && io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH) {
            return Err(io::Error::last_os_error().into());
        }
        Ok(())
    }
    fn stop(&mut self) -> Result<()> {
        self.observe_exit()?;
        if !self.exit && self.stopping_at.is_none() {
            self.signal(libc::SIGHUP)?;
        }
        self.stopping_at.get_or_insert_with(Instant::now);
        Ok(())
    }
}
struct Peer {
    socket: UnixStream,
    input: Vec<u8>,
    out: VecDeque<render::Packet>,
    closed: bool,
    input_closed: bool,
    last: Instant,
    view_epochs: BTreeMap<String, u64>,
}
struct SocketGuard {
    path: PathBuf,
    device: u64,
    inode: u64,
}
struct Opening {
    digest: String,
    waiters: Vec<(u64, u64)>,
}
struct Opened {
    id: String,
    result: std::result::Result<Source, String>,
}
impl Drop for SocketGuard {
    fn drop(&mut self) {
        if fs::symlink_metadata(&self.path)
            .is_ok_and(|m| m.dev() == self.device && m.ino() == self.inode)
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}
struct Rendering {
    peer: u64,
    source: Reference,
    cancelled: Arc<AtomicBool>,
    target: render::Target,
}
struct Watch {
    clipboard_floor: u64,
    pixels: bool,
    source: Reference,
    epoch: u64,
    generation: u64,
    focused: bool,
    size: Size,
    palette: Palette,
    sequence: u64,
    revision: Option<u64>,
    pending: Option<u64>,
    awaiting: bool,
    base: Option<(u64, Arc<render::Picture>)>,
    sent: Option<Arc<render::Picture>>,
    retry_at: Instant,
    error: Option<String>,
}
pub struct Broker {
    listener: UnixListener,
    _socket: SocketGuard,
    receipts: PathBuf,
    token: String,
    instance: String,
    boot: String,
    resources: Resources,
    io_limits: IoLimits,
    pool: Pool,
    sources: BTreeMap<String, Source>,
    peers: BTreeMap<u64, Peer>,
    next_peer: u64,
    inflight: BTreeMap<u64, String>,
    rotation: usize,
    stopping: bool,
    open_jobs: crossbeam_channel::Sender<Launch>,
    opened: crossbeam_channel::Receiver<Opened>,
    opening: BTreeMap<String, Opening>,
    renderer: render::Renderer,
    renders: BTreeMap<u64, Rendering>,
    watches: BTreeMap<(u64, String), Watch>,
    next_render: u64,
    transport: Budget,
    shutdown: Option<ShutdownSave>,
}
/// Announced shutdowns, and where the agents running at one are recorded.
type SaveAgents = Box<dyn Fn(Vec<(String, shutdown::Saved)>) -> Result<()> + Send>;
struct ShutdownSave {
    notices: crossbeam_channel::Receiver<crossbeam_channel::Sender<()>>,
    save: SaveAgents,
}
impl Broker {
    pub fn bind(socket: &Path, receipts: &Path, token: String) -> Result<Self> {
        ensure!(
            socket.is_absolute() && receipts.is_absolute(),
            "Broker paths must be absolute"
        );
        ensure!(
            token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid broker token"
        );
        starcore::terminal_graphics::session::private_root(
            socket.parent().context("Socket parent unavailable")?,
        )?;
        starcore::terminal_graphics::session::private_root(receipts)?;
        let listener = service::bind_socket(socket)
            .context("Broker socket already exists or cannot be created")?;
        listener.set_nonblocking(true)?;
        let metadata = fs::symlink_metadata(socket)?;
        let resources = Resources::new(128 * 1024 * 1024, 512 * 1024 * 1024);
        let pool = Pool::new(resources.clone());
        let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id")?
            .trim()
            .to_owned();
        let io_limits = IoLimits {
            input: Budget::new(16 * 1024 * 1024),
            replies: Budget::new(16 * 1024 * 1024),
        };
        let instance = uuid::Uuid::new_v4().to_string();
        let owner = crate::native_protocol::Identity {
            instance: instance.clone(),
            boot: boot.clone(),
            pid: std::process::id(),
            start_ticks: start_ticks(std::process::id())?,
        };
        let (open_jobs, jobs) = crossbeam_channel::bounded::<Launch>(2);
        let (finished, opened) = crossbeam_channel::bounded(4);
        for _ in 0..2 {
            let jobs = jobs.clone();
            let finished = finished.clone();
            let owner = owner.clone();
            let receipts = receipts.to_owned();
            let resources = resources.clone();
            let io_limits = io_limits.clone();
            std::thread::spawn(move || {
                for launch in jobs {
                    let result = Source::launch(
                        &launch,
                        &owner,
                        &receipts,
                        resources.clone(),
                        io_limits.clone(),
                    )
                    .map_err(|e| format!("{e:#}"));
                    if finished
                        .send(Opened {
                            id: launch.id,
                            result,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            });
        }
        let transport = Budget::new(64 * 1024 * 1024);
        let renderer = render::Renderer::new(resources.clone(), transport.clone());
        Ok(Self {
            listener,
            _socket: SocketGuard {
                path: socket.into(),
                device: metadata.dev(),
                inode: metadata.ino(),
            },
            receipts: receipts.into(),
            token,
            instance,
            boot,
            resources,
            pool,
            io_limits,
            sources: BTreeMap::new(),
            peers: BTreeMap::new(),
            next_peer: 0,
            inflight: BTreeMap::new(),
            rotation: 0,
            stopping: false,
            open_jobs,
            opened,
            opening: BTreeMap::new(),
            renderer,
            renders: BTreeMap::new(),
            watches: BTreeMap::new(),
            next_render: 0,
            transport,
            shutdown: None,
        })
    }
    /// Record the agents running whenever a shutdown is announced.
    pub fn save_at_shutdown(
        &mut self,
        notices: crossbeam_channel::Receiver<crossbeam_channel::Sender<()>>,
        save: SaveAgents,
    ) {
        self.shutdown = Some(ShutdownSave { notices, save });
    }
    /// The agents in front in each live terminal, with the command each gave
    /// for resuming it.
    fn running_agents(&mut self) -> Vec<(String, shutdown::Saved)> {
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let mut agents = Vec::new();
        for (id, source) in &mut self.sources {
            if source.exit || source.stopping_at.is_some() {
                continue;
            }
            let reported = source.reported_program();
            let Ok(observation) = process::inspect(&source.reference, reported.as_deref()) else {
                continue;
            };
            let Some(agent) = observation.agent else {
                continue;
            };
            source.resume.retain_running(|pid| start_ticks(pid).ok());
            let resume = source
                .resume
                .records()
                .find(|record| record.pid == agent.pid && record.start_ticks == agent.start_ticks)
                .map(|record| record.command.clone());
            agents.push((
                id.clone(),
                shutdown::Saved {
                    version: 1,
                    boot: self.boot.clone(),
                    at,
                    source_epoch: source.reference.epoch.clone(),
                    agent: agent.family,
                    pid: agent.pid,
                    start_ticks: agent.start_ticks,
                    resume,
                },
            ));
        }
        agents
    }
    fn answer_shutdown(&mut self) {
        let Some(done) = self
            .shutdown
            .as_ref()
            .and_then(|shutdown| shutdown.notices.try_recv().ok())
        else {
            return;
        };
        let agents = self.running_agents();
        if let Some(shutdown) = &self.shutdown
            && let Err(error) = (shutdown.save)(agents)
        {
            tracing::warn!("Could not record the agents running at shutdown: {error:#}");
        }
        let _ = done.send(());
    }
    fn authenticated(&self, token: &str) -> bool {
        token.len() == self.token.len()
            && token
                .bytes()
                .zip(self.token.bytes())
                .fold(0_u8, |a, (b, c)| a | (b ^ c))
                == 0
    }
    fn source(&mut self, reference: &Reference) -> Result<&mut Source> {
        let source = self
            .sources
            .get_mut(&reference.id)
            .context("Source is not retained by this broker")?;
        source.guard(reference)?;
        Ok(source)
    }
    fn action(&mut self, action: Action) -> Result<Value> {
        if self.stopping {
            ensure!(
                matches!(
                    &action,
                    Action::Hello
                        | Action::List
                        | Action::Inspect { .. }
                        | Action::Cells { .. }
                        | Action::Shutdown { .. }
                ),
                "Broker is stopping; action rejected"
            );
        }
        match action {
            Action::Hello => Ok(
                json!({"version":1,"instance":self.instance,"boot":self.boot,"broker_pid":std::process::id(),"broker_start_ticks":start_ticks(std::process::id())?,"capabilities":["retained-pty-v1","cells-stream-v1","launch-digest-v1","screen-history-v1","guarded-input-v1","native-paste-v1","view-grid-v1","image-planes-v1","retirement-eof-v1","retirement-tree-v1","osc8-spans-v1","terminal-metadata-v1","launch-fence-v1","retirement-record-v1","supervised-startup-v1","clear-history-v1","top-margin-history-v1"],"sources":self.sources.len(),"opening":self.opening.len(),"renders":self.renders.len(),"watches":self.watches.len(),"presentation_usage":self.resources.presentation.used(),"transport_usage":self.transport.used(),"io_usage":[self.io_limits.input.used(),self.io_limits.replies.used()]}),
            ),
            Action::List => Ok(json!(
                self.sources.values().map(Source::info).collect::<Vec<_>>()
            )),
            Action::Open { .. } => Err(anyhow::anyhow!(
                "Source opening must use the bounded initializer"
            )),
            Action::ResolveLaunch {
                id,
                epoch,
                digest,
                seal,
            } => {
                canonical_uuid(&id)?;
                canonical_uuid(&epoch)?;
                ensure!(
                    digest.len() == 64
                        && digest
                            .bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
                    "Invalid launch digest"
                );
                if let Some(source) = self.sources.get(&id) {
                    ensure!(
                        source.digest == digest && source.reference.epoch == epoch,
                        "Launch identity changed"
                    );
                    return Ok(json!({"status":"ready","info":source.info()}));
                }
                if let Some(opening) = self.opening.get(&id) {
                    ensure!(opening.digest == digest, "Launch identity changed");
                    return Ok(json!({"status":"opening"}));
                }
                ensure!(!self.stopping, "Broker is stopping");
                let owner = crate::native_protocol::Identity {
                    instance: self.instance.clone(),
                    boot: self.boot.clone(),
                    pid: std::process::id(),
                    start_ticks: start_ticks(std::process::id())?,
                };
                let sealed =
                    launch_fence::resolve(&self.receipts, &id, &epoch, &digest, seal, &owner)?;
                let status = if sealed {
                    "sealed"
                } else if self.receipts.join(format!("{id}.json")).try_exists()? {
                    "unknown"
                } else {
                    "not_started"
                };
                Ok(json!({"status":status}))
            }
            Action::Inspect { source } => {
                let source = self.source(&source)?;
                source.resume.retain_running(|pid| start_ticks(pid).ok());
                Ok(source.info())
            }
            Action::Input { source, data } => {
                crate::latency_trace::mark("3 owner-input-received");
                ensure!(
                    data.len() <= INPUT.div_ceil(3) * 4,
                    "Input request exceeds limit"
                );
                let bytes = STANDARD.decode(data)?;
                ensure!(bytes.len() <= INPUT, "Input exceeds limit");
                let source = self.source(&source)?;
                ensure!(
                    !source.exit
                        && !source.eof
                        && !source.input_failed
                        && source.stopping_at.is_none(),
                    "Source terminal input is unavailable"
                );
                ensure!(
                    source.queued + bytes.len() <= PTY_QUEUE - 16384 && source.out.len() < 240,
                    "Source input is busy"
                );
                if !bytes.is_empty() {
                    let memory = source
                        .io_limits
                        .input
                        .reserve(bytes.capacity())
                        .context("Broker input is busy")?;
                    source.queued += bytes.len();
                    source.out.push_back(PendingWrite {
                        bytes,
                        offset: 0,
                        _memory: memory,
                    });
                }
                Ok(json!({"queued":true}))
            }
            Action::Paste { source, text } => {
                ensure!(text.len() <= INPUT, "Paste exceeds 1 MiB");
                let retained = self.source(&source)?;
                let text = text.replace('\x1b', "");
                let bytes = if retained.owner.screen().bracketed_paste() && !text.is_empty() {
                    format!("\x1b[200~{text}\x1b[201~").into_bytes()
                } else {
                    text.into_bytes()
                };
                ensure!(
                    !retained.exit
                        && !retained.eof
                        && !retained.input_failed
                        && retained.stopping_at.is_none(),
                    "Source input unavailable"
                );
                ensure!(
                    retained.queued + bytes.len() <= PTY_QUEUE - 16384 && retained.out.len() < 240,
                    "Source input is busy"
                );
                if !bytes.is_empty() {
                    let memory = retained
                        .io_limits
                        .input
                        .reserve(bytes.capacity())
                        .context("Broker input is busy")?;
                    retained.queued += bytes.len();
                    retained.out.push_back(PendingWrite {
                        bytes,
                        offset: 0,
                        _memory: memory,
                    });
                }
                Ok(json!({"queued":true,"submitted":false}))
            }
            Action::GuardedInput {
                source,
                data,
                agent,
            } => {
                let retained = self.source(&source)?;
                ensure!(
                    !retained.exit && !retained.eof,
                    "Native source input is unavailable"
                );
                let reported = retained.reported_program();
                ensure!(
                    process::inspect(&source, reported.as_deref())?.agent == agent,
                    "Native foreground agent changed; input rejected"
                );
                self.action(Action::Input { source, data })
            }
            Action::Resize { source, size } => {
                let geometry = size.geometry()?;
                let source = self.source(&source)?;
                ensure!(
                    !source.exit && source.stopping_at.is_none(),
                    "Source terminal has exited or is closing"
                );
                if source.size == size {
                    return Ok(source.info());
                }
                ensure!(
                    source
                        .owner
                        .resize_ready(geometry)
                        .map_err(|e| anyhow::anyhow!("Resize: {e:?}"))?,
                    "Source output is busy; retry resize"
                );
                source.master.resize(size.pty())?;
                source.owner.apply_resize(geometry);
                source.size = size;
                source.revision = source.revision.saturating_add(1);
                Ok(source.info())
            }
            Action::ClearHistory { source } => {
                let source = self.source(&source)?;
                ensure!(
                    !source.exit && source.stopping_at.is_none(),
                    "Source terminal has exited or is closing"
                );
                source.owner.clear_history();
                source.revision = source.revision.saturating_add(1);
                Ok(source.info())
            }
            Action::Screen { .. }
            | Action::Cells { .. }
            | Action::Watch { .. }
            | Action::Ack { .. }
            | Action::Unwatch { .. } => Err(anyhow::anyhow!(
                "Presentation must use the bounded renderer"
            )),
            Action::Close { source } => {
                self.source(&source)?.stop()?;
                Ok(json!({"closing":true}))
            }
            Action::Shutdown { instance } => {
                ensure!(instance == self.instance, "Broker incarnation changed");
                for source in self.sources.values_mut() {
                    source.stop()?;
                }
                self.stopping = true;
                Ok(json!({"stopping":true}))
            }
        }
    }
    fn respond(&mut self, peer: u64, request: Request) {
        if request.version != 1 || !self.authenticated(&request.token) {
            self.reply(
                peer,
                request.id,
                Err(anyhow::anyhow!("Invalid broker protocol or authentication")),
            );
            return;
        }
        match request.action {
            Action::Open { launch } => {
                if let Err(error) = self.begin_open(peer, request.id, launch) {
                    self.reply(peer, request.id, Err(error));
                }
            }
            Action::Screen { source, history } => {
                let result = (|| -> Result<()> {
                    ensure!(
                        self.renders.len() < 8
                            && self.renders.values().filter(|r| r.peer == peer).count() < 4,
                        "Native screen queue is busy"
                    );
                    let resources = self.resources.clone();
                    let retained = self.source(&source)?;
                    let snapshot = render::Snapshot::capture_screen(retained, history, &resources)?;
                    self.next_render = self
                        .next_render
                        .checked_add(1)
                        .context("Native render sequence exhausted")?;
                    let tag = self.next_render;
                    let cancelled = Arc::new(AtomicBool::new(false));
                    let target = render::Target::Request {
                        peer,
                        id: request.id,
                    };
                    self.renderer.submit(render::Job {
                        tag,
                        target: target.clone(),
                        snapshot,
                        cancelled: cancelled.clone(),
                        base: None,
                    })?;
                    self.renders.insert(
                        tag,
                        Rendering {
                            peer,
                            source,
                            cancelled,
                            target,
                        },
                    );
                    Ok(())
                })();
                if let Err(e) = result {
                    self.reply(peer, request.id, Err(e));
                }
            }
            Action::Cells {
                source,
                size,
                palette,
            } => {
                let result = self.begin_render(
                    render::Target::Request {
                        peer,
                        id: request.id,
                    },
                    source,
                    size,
                    palette,
                    None,
                );
                if let Err(e) = result {
                    self.reply(peer, request.id, Err(e));
                }
            }
            Action::Watch {
                pixels,
                source,
                view,
                epoch,
                generation,
                focused,
                size,
                palette,
            } => {
                let result = self.watch(
                    peer, source, view, epoch, generation, focused, size, palette, pixels,
                );
                self.reply(peer, request.id, result);
            }
            Action::Ack {
                view,
                epoch,
                sequence,
            } => {
                let sent = self.peers.get(&peer).is_some_and(|p| {
                    !p.out.iter().any(|packet| {
                        packet
                            .watch
                            .as_ref()
                            .is_some_and(|(v, e)| v == &view && *e == epoch)
                    })
                });
                let accepted = self.watches.get_mut(&(peer, view)).is_some_and(|w| {
                    if sent && w.epoch == epoch && w.sequence == sequence && w.awaiting {
                        w.awaiting = false;
                        w.base = w.sent.take().map(|p| {
                            w.clipboard_floor = w.clipboard_floor.max(p.clipboard_sequence);
                            (sequence, p)
                        });
                        true
                    } else {
                        false
                    }
                });
                self.reply(peer, request.id, Ok(json!({"accepted":accepted})));
            }
            Action::Unwatch { view, epoch } => {
                let key = (peer, view);
                let accepted = self.watches.get(&key).is_some_and(|w| w.epoch == epoch);
                if accepted {
                    self.remove_watch(&key);
                }
                self.reply(peer, request.id, Ok(json!({"accepted":accepted})));
            }
            action => {
                let result = self.action(action);
                self.reply(peer, request.id, result);
            }
        }
    }
    fn begin_render(
        &mut self,
        target: render::Target,
        reference: Reference,
        size: Size,
        palette: Palette,
        base: Option<(u64, Arc<render::Picture>)>,
    ) -> Result<u64> {
        let peer = target.peer();
        ensure!(self.peers.contains_key(&peer), "View disconnected");
        ensure!(
            self.renders.len() < 8 && self.renders.values().filter(|r| r.peer == peer).count() < 4,
            "Presentation queue is busy"
        );
        let resources = self.resources.clone();
        let source = self.source(&reference)?;
        ensure!(source.stopping_at.is_none(), "Source is closing");
        let clipboard_floor = match &target {
            render::Target::Watch {
                clipboard_floor, ..
            } => *clipboard_floor,
            render::Target::Request { .. } => source.owner.metadata().clipboard_sequence,
        };
        let snapshot =
            render::Snapshot::capture(source, size, palette, clipboard_floor, &resources)?;
        self.next_render = self
            .next_render
            .checked_add(1)
            .context("Presentation sequence exhausted")?;
        let tag = self.next_render;
        let cancelled = Arc::new(AtomicBool::new(false));
        self.renderer.submit(render::Job {
            tag,
            target: target.clone(),
            snapshot,
            cancelled: cancelled.clone(),
            base,
        })?;
        self.renders.insert(
            tag,
            Rendering {
                peer,
                source: reference,
                cancelled,
                target,
            },
        );
        Ok(tag)
    }
    #[allow(clippy::too_many_arguments)]
    fn watch(
        &mut self,
        peer: u64,
        source: Reference,
        view: String,
        epoch: u64,
        generation: u64,
        focused: bool,
        size: Size,
        palette: Palette,
        pixels: bool,
    ) -> Result<Value> {
        ensure!(!self.stopping, "Broker is stopping");
        canonical_uuid(&view)?;
        ensure!(
            epoch > 0 && generation > 0,
            "Invalid view epoch or generation"
        );
        let geometry = size.geometry()?;
        let retained = self.source(&source)?;
        ensure!(retained.stopping_at.is_none(), "Source is closing");
        ensure!(
            geometry.rows <= retained.size.rows && geometry.columns <= retained.size.columns,
            "View exceeds the retained grid"
        );
        let retained_clipboard_sequence = retained.owner.metadata().clipboard_sequence;
        let clipboard_floor = self
            .watches
            .get(&(peer, view.clone()))
            .filter(|watch| watch.source == source)
            .map_or(retained_clipboard_sequence, |watch| watch.clipboard_floor);
        let p = self.peers.get(&peer).context("View disconnected")?;
        ensure!(
            p.view_epochs.get(&view).is_none_or(|old| epoch > *old),
            "View epoch is stale"
        );
        ensure!(
            p.view_epochs.contains_key(&view) || p.view_epochs.len() < 64,
            "Too many view identities; reconnect transport"
        );
        let key = (peer, view.clone());
        ensure!(
            self.watches.contains_key(&key)
                || (self.watches.len() < 128
                    && self.watches.keys().filter(|(p, _)| *p == peer).count() < 8),
            "Too many watched views"
        );
        self.remove_watch(&key);
        self.peers
            .get_mut(&peer)
            .unwrap()
            .view_epochs
            .insert(view, epoch);
        self.watches.insert(
            key,
            Watch {
                clipboard_floor,
                pixels,
                source,
                epoch,
                generation,
                focused,
                size,
                palette,
                sequence: 0,
                revision: None,
                pending: None,
                awaiting: false,
                base: None,
                sent: None,
                retry_at: Instant::now(),
                error: None,
            },
        );
        Ok(json!({"watching":true,"epoch":epoch}))
    }
    fn remove_watch(&mut self, key: &(u64, String)) {
        if let Some(w) = self.watches.remove(key) {
            if let Some(tag) = w.pending
                && let Some(r) = self.renders.remove(&tag)
            {
                r.cancelled.store(true, Ordering::Release);
            }
            if let Some(p) = self.peers.get_mut(&key.0) {
                // A partially written JSON line must finish. Its old epoch lets
                // the client reject it without corrupting subsequent messages.
                p.out.retain(|packet| {
                    packet.offset > 0
                        || packet
                            .watch
                            .as_ref()
                            .is_none_or(|(view, epoch)| view != &key.1 || *epoch != w.epoch)
                });
            }
        }
    }
    fn notify_view(&mut self, peer: u64, event: Value) {
        let Ok(mut bytes) = serde_json::to_vec(&event) else {
            return;
        };
        if bytes.len() > 16384 {
            return;
        }
        bytes.push(b'\n');
        if let Some(memory) = self.transport.reserve(bytes.capacity()) {
            self.enqueue_packet(
                peer,
                render::Packet {
                    bytes,
                    offset: 0,
                    watch: None,
                    _memory: memory,
                },
            );
        } else if let Some(p) = self.peers.get_mut(&peer) {
            p.closed = true;
        }
    }
    fn close_watch(&mut self, key: &(u64, String)) {
        if let Some(w) = self.watches.get(key) {
            let event = json!({"version":1,"event":"source_closed","view":key.1,"epoch":w.epoch,"source":w.source});
            self.remove_watch(key);
            self.notify_view(key.0, event);
        }
    }
    fn enqueue_packet(&mut self, peer: u64, packet: render::Packet) {
        if let Some(p) = self.peers.get_mut(&peer) {
            let queued: usize = p.out.iter().map(|v| v.bytes.len() - v.offset).sum();
            if queued + packet.bytes.len() > OUTPUT || p.out.len() >= 128 {
                p.closed = true;
            } else {
                p.out.push_back(packet);
            }
        }
    }
    fn collect_rendered(&mut self) {
        while let Some(done) = self.renderer.receive() {
            if self.renders.remove(&done.tag).is_none() {
                continue;
            }
            let valid = self
                .sources
                .get(&done.source.id)
                .is_some_and(|s| s.reference == done.source && s.stopping_at.is_none());
            match done.target {
                render::Target::Request { peer, id } => {
                    if !valid {
                        self.reply(
                            peer,
                            id,
                            Err(anyhow::anyhow!("Source changed before rendering finished")),
                        );
                        continue;
                    }
                    match done.result {
                        Ok(rendered) => self.enqueue_packet(peer, rendered.packet),
                        Err(e) => self.reply(peer, id, Err(anyhow::anyhow!(e))),
                    }
                }
                render::Target::Watch {
                    peer,
                    view,
                    epoch,
                    sequence,
                    ..
                } => {
                    let key = (peer, view);
                    let Some(w) = self.watches.get_mut(&key) else {
                        continue;
                    };
                    if w.epoch != epoch || w.pending != Some(done.tag) {
                        continue;
                    }
                    w.pending = None;
                    if !valid {
                        self.close_watch(&key);
                        continue;
                    }
                    match done.result {
                        Ok(rendered) => {
                            crate::latency_trace::mark("7 owner-frame-queued");
                            w.awaiting = true;
                            w.error = None;
                            w.sent = rendered.picture;
                            self.enqueue_packet(peer, rendered.packet);
                        }
                        Err(error) => self.watch_failed(&key, error),
                    }
                    // Sequence is recorded before dispatch, so stale/duplicate
                    // acknowledgements cannot release credit for another frame.
                    debug_assert!(
                        self.watches
                            .get(&key)
                            .is_none_or(|w| w.sequence == sequence)
                    );
                }
            }
        }
    }
    fn watch_failed(&mut self, key: &(u64, String), error: String) {
        let Some(w) = self.watches.get_mut(key) else {
            return;
        };
        w.revision = None;
        w.retry_at = Instant::now() + Duration::from_millis(250);
        if w.error.as_ref() != Some(&error) {
            w.error = Some(error.clone());
            let event = json!({"version":1,"event":"view_error","view":key.1,"epoch":w.epoch,"source":w.source,"error":error});
            self.notify_view(key.0, event);
        }
    }
    fn schedule_watches(&mut self) {
        let keys = self.watches.keys().cloned().collect::<Vec<_>>();
        for key in keys {
            let w = &self.watches[&key];
            let Some(source) = self
                .sources
                .get(&w.source.id)
                .filter(|s| s.reference == w.source && s.stopping_at.is_none())
            else {
                self.close_watch(&key);
                continue;
            };
            if Instant::now() < w.retry_at
                || w.pending.is_some()
                || w.awaiting
                || w.revision == Some(source.revision)
            {
                continue;
            }
            let revision = source.revision;
            // Another view can shrink the shared grid after this one started
            // watching. Render the part that still exists; the view sees the
            // smaller rect and re-watches at the new size, without an error.
            let mut size = w.size.clone();
            size.rows = size.rows.min(source.size.rows);
            size.columns = size.columns.min(source.size.columns);
            let Some(sequence) = w.sequence.checked_add(1) else {
                self.remove_watch(&key);
                continue;
            };
            let target = render::Target::Watch {
                clipboard_floor: w.clipboard_floor,
                peer: key.0,
                view: key.1.clone(),
                epoch: w.epoch,
                sequence,
                generation: w.generation,
                focused: w.focused,
                pixels: w.pixels,
            };
            let result = self.begin_render(
                target,
                w.source.clone(),
                size,
                w.palette.clone(),
                w.base.clone(),
            );
            match result {
                Ok(tag) => {
                    crate::latency_trace::mark("6 owner-render-started");
                    let w = self.watches.get_mut(&key).unwrap();
                    w.sequence = sequence;
                    w.pending = Some(tag);
                    w.revision = Some(revision);
                }
                Err(error) => self.watch_failed(&key, format!("{error:#}")),
            }
        }
    }
    fn begin_open(&mut self, peer: u64, request: u64, launch: Launch) -> Result<()> {
        ensure!(!self.stopping, "Broker is stopping; action rejected");
        launch.validate_shape()?;
        let digest = launch.digest()?;
        if let Some(source) = self.sources.get(&launch.id) {
            ensure!(
                source.digest == digest,
                "Source ID already belongs to a different launch"
            );
            let info = source.info();
            self.reply(peer, request, Ok(info));
            return Ok(());
        }
        if let Some(opening) = self.opening.get_mut(&launch.id) {
            ensure!(
                opening.digest == digest,
                "Source ID is opening a different launch"
            );
            ensure!(opening.waiters.len() < 64, "Too many source waiters");
            opening.waiters.push((peer, request));
            return Ok(());
        }
        ensure!(
            self.sources.len() + self.opening.len() < SOURCES,
            "Native source capacity reached"
        );
        let id = launch.id.clone();
        self.open_jobs
            .try_send(launch)
            .map_err(|_| anyhow::anyhow!("Source initializer is busy; retry the same source ID"))?;
        self.opening.insert(
            id,
            Opening {
                digest,
                waiters: vec![(peer, request)],
            },
        );
        Ok(())
    }
    fn collect_opened(&mut self) -> Result<()> {
        while let Ok(opened) = self.opened.try_recv() {
            let Some(opening) = self.opening.remove(&opened.id) else {
                continue;
            };
            match opened.result {
                Ok(mut source) => {
                    if self.stopping {
                        source.stop()?;
                    }
                    let info = source.info();
                    self.sources.insert(opened.id, source);
                    for (peer, id) in opening.waiters {
                        self.reply(peer, id, Ok(info.clone()));
                    }
                }
                Err(error) => {
                    for (peer, id) in opening.waiters {
                        self.reply(peer, id, Err(anyhow::anyhow!(error.clone())));
                    }
                }
            }
        }
        Ok(())
    }
    fn reply(&mut self, peer: u64, id: u64, result: Result<Value>) {
        let mut bytes = serde_json::to_vec(&match result {
            Ok(value) => json!({"version":1,"id":id,"ok":true,"result":value}),
            Err(e) => json!({"version":1,"id":id,"ok":false,"error":format!("{e:#}")}),
        })
        .unwrap();
        bytes.push(b'\n');
        if bytes.len() > OUTPUT {
            bytes = serde_json::to_vec(
                &json!({"version":1,"id":id,"ok":false,"error":"Broker response exceeds limit"}),
            )
            .unwrap();
            bytes.push(b'\n');
        }
        if let Some(peer) = self.peers.get_mut(&peer) {
            let queued: usize = peer.out.iter().map(|p| p.bytes.len() - p.offset).sum();
            if queued + bytes.len() > OUTPUT || peer.out.len() >= 128 {
                peer.closed = true;
            } else if let Some(memory) = self.transport.reserve(bytes.capacity()) {
                peer.out.push_back(render::Packet {
                    bytes,
                    offset: 0,
                    watch: None,
                    _memory: memory,
                });
            } else {
                peer.closed = true;
            }
        }
    }
    fn accept(&mut self) -> Result<()> {
        for _ in 0..CLIENTS {
            let (socket, _) = match self.listener.accept() {
                Ok(v) => v,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e.into()),
            };
            if self.peers.len() >= CLIENTS {
                continue;
            }
            let mut credentials: libc::ucred = unsafe { std::mem::zeroed() };
            let mut length = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
            if unsafe {
                libc::getsockopt(
                    socket.as_raw_fd(),
                    libc::SOL_SOCKET,
                    libc::SO_PEERCRED,
                    (&mut credentials as *mut libc::ucred).cast(),
                    &mut length,
                )
            } != 0
                || credentials.uid != unsafe { libc::getuid() }
            {
                continue;
            }
            socket.set_nonblocking(true)?;
            self.next_peer = self
                .next_peer
                .checked_add(1)
                .context("Broker peer sequence exhausted")?;
            self.peers.insert(
                self.next_peer,
                Peer {
                    socket,
                    input: Vec::new(),
                    out: VecDeque::new(),
                    closed: false,
                    input_closed: false,
                    last: Instant::now(),
                    view_epochs: BTreeMap::new(),
                },
            );
        }
        Ok(())
    }
    /// One fair nonblocking service turn. Disconnected or slow clients never
    /// remove their source. The shared pool performs decoding outside this loop.
    pub fn step(&mut self) -> Result<bool> {
        self.answer_shutdown();
        self.accept()?;
        self.collect_opened()?;
        self.collect_rendered();
        self.schedule_watches();
        let peer_ids = self.peers.keys().copied().collect::<Vec<_>>();
        let mut source_ids = self.sources.keys().cloned().collect::<Vec<_>>();
        if !source_ids.is_empty() {
            let n = self.rotation % source_ids.len();
            source_ids.rotate_left(n);
            self.rotation = self.rotation.wrapping_add(1);
        }
        let mut descriptors = vec![libc::pollfd {
            fd: self.listener.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        }];
        for id in &peer_ids {
            let p = &self.peers[id];
            descriptors.push(libc::pollfd {
                fd: p.socket.as_raw_fd(),
                events: if p.input_closed { 0 } else { libc::POLLIN }
                    | if p.out.is_empty() { 0 } else { libc::POLLOUT },
                revents: 0,
            });
        }
        for id in &source_ids {
            descriptors.push(self.sources[id].pollfd());
        }
        descriptors.push(libc::pollfd {
            fd: self.renderer.wake_fd(),
            events: libc::POLLIN,
            revents: 0,
        });
        let ready = self.peers.values().any(|p| p.input.contains(&b'\n'))
            || self
                .sources
                .values()
                .any(|s| s.owner.buffered() > 0 && !s.owner.pending());
        let timeout = if ready {
            0
        } else if self.inflight.is_empty() && self.opening.is_empty() {
            // Finished renders wake the poll through the renderer's pipe.
            16
        } else {
            2
        };
        let result = unsafe {
            libc::poll(
                descriptors.as_mut_ptr(),
                descriptors.len() as libc::nfds_t,
                timeout,
            )
        };
        if result < 0 {
            let e = io::Error::last_os_error();
            if e.kind() != io::ErrorKind::Interrupted {
                return Err(e.into());
            }
        }
        for (index, id) in peer_ids.iter().enumerate() {
            let events = descriptors[index + 1].revents;
            let Some(peer) = self.peers.get_mut(id) else {
                continue;
            };
            if !peer.input_closed && events & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0 {
                let mut buffer = [0; 8192];
                match peer.socket.read(&mut buffer) {
                    Ok(0) => peer.input_closed = true,
                    Ok(n) => {
                        peer.last = Instant::now();
                        if peer.input.len() + n > REQUEST {
                            peer.closed = true;
                        } else {
                            peer.input.extend_from_slice(&buffer[..n]);
                        }
                    }
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                        ) => {}
                    Err(_) => peer.closed = true,
                }
            }
            if events & libc::POLLOUT != 0 && !peer.out.is_empty() {
                let packet = peer.out.front_mut().unwrap();
                let bytes = &packet.bytes[packet.offset..];
                match peer.socket.write(&bytes[..bytes.len().min(65536)]) {
                    Ok(0) => peer.closed = true,
                    Ok(n) => {
                        packet.offset += n;
                        if packet.offset == packet.bytes.len() {
                            peer.out.pop_front();
                        }
                    }
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                        ) => {}
                    Err(_) => peer.closed = true,
                }
            }
            for _ in 0..4 {
                let peer = self.peers.get_mut(id).unwrap();
                if peer.closed {
                    break;
                }
                let Some(end) = peer.input.iter().position(|b| *b == b'\n') else {
                    break;
                };
                let line = peer.input.drain(..=end).collect::<Vec<_>>();
                match serde_json::from_slice(&line) {
                    Ok(request) => self.respond(*id, request),
                    Err(_) => self.peers.get_mut(id).unwrap().closed = true,
                }
            }
        }
        while let Ok(completion) = self.pool.receive(Duration::ZERO) {
            if let Some(id) = self.inflight.remove(&completion.tag)
                && let Some(source) = self.sources.get_mut(&id)
            {
                match source.owner.complete(completion) {
                    Ok(true) => source.revision = source.revision.saturating_add(1),
                    Ok(false) => (),
                    Err(e) => source.error = Some(format!("Source completion: {e:?}")),
                }
            }
        }
        for (index, id) in source_ids.iter().enumerate() {
            let Some(source) = self.sources.get_mut(id) else {
                continue;
            };
            if let Err(e) = source.step(descriptors[1 + peer_ids.len() + index].revents) {
                source.error = Some(format!("Source I/O: {e:#}"));
            }
            if let Some((tag, job)) = source.owner.take_job() {
                if let Err(job) = self.pool.try_submit(tag, job) {
                    source
                        .owner
                        .complete(Completion {
                            tag,
                            job: *job,
                            result: Err(Error::Busy),
                        })
                        .map_err(|e| anyhow::anyhow!("Source admission: {e:?}"))?;
                } else {
                    self.inflight.insert(tag, id.clone());
                }
            }
        }
        // Start rendering output read in this turn now, not after the next poll.
        self.collect_rendered();
        self.schedule_watches();
        let opening = &self.opening;
        let renders = &self.renders;
        self.peers.retain(|id, p| {
            !p.closed
                && (!p.input_closed
                    || !p.out.is_empty()
                    || p.input.contains(&b'\n')
                    || renders.values().any(|r| r.peer == *id)
                    || opening
                        .values()
                        .any(|job| job.waiters.iter().any(|(peer, _)| peer == id)))
                && p.last.elapsed() < Duration::from_secs(300)
        });
        self.sources
            // A reaped shell can still have children holding its PTY. Keep the
            // source observable until EOF, so recovery cannot mistake the
            // missing parent for a fully retired terminal and launch a duplicate.
            .retain(|_, s| s.stopping_at.is_none() || !s.exit || !s.eof || !s.tree_retired);
        let stale = self
            .watches
            .keys()
            .filter(|(p, _)| !self.peers.contains_key(p))
            .cloned()
            .collect::<Vec<_>>();
        for key in stale {
            self.remove_watch(&key);
        }
        let stale = self
            .renders
            .iter()
            .filter(|(_, r)| {
                !self.peers.contains_key(&r.peer)
                    || !self
                        .sources
                        .get(&r.source.id)
                        .is_some_and(|s| s.reference == r.source)
            })
            .map(|(tag, _)| *tag)
            .collect::<Vec<_>>();
        for tag in stale {
            if let Some(r) = self.renders.remove(&tag) {
                r.cancelled.store(true, Ordering::Release);
                if let render::Target::Request { peer, id } = r.target {
                    self.reply(
                        peer,
                        id,
                        Err(anyhow::anyhow!("Source changed before rendering finished")),
                    );
                }
            }
        }
        Ok(!self.stopping
            || !self.sources.is_empty()
            || !self.opening.is_empty()
            || !self.renders.is_empty()
            || self.peers.values().any(|p| !p.out.is_empty()))
    }
    pub fn run(mut self) -> Result<()> {
        while self.step()? {}
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn native_project_commands_restore_host_path_and_do_not_inherit_presenter_protocols() {
        let mut command = CommandBuilder::new("private-fixture");
        command.env("PATH", "/private/bundle/bin");
        command.env("STARFLUX_SYSTEM_PATH", "/host/bin");
        for key in [
            "GST_PLUGIN_SYSTEM_PATH_1_0",
            "GST_PLUGIN_SCANNER",
            "GST_REGISTRY",
            "ALSA_CONFIG_DIR",
            "ALSA_CONFIG_PATH",
            "ALSA_PLUGIN_DIR",
            "KITTY_PID",
            "TMUX",
            "TERM_PROGRAM",
        ] {
            command.env(key, "must-not-leak");
        }
        command.env("NATIVE_TEST_KEEP", "retained");
        source_environment(&mut command);
        assert_eq!(
            command.get_env("PATH"),
            Some(std::ffi::OsStr::new("/host/bin"))
        );
        for key in [
            "STARFLUX_SYSTEM_PATH",
            "GST_PLUGIN_SYSTEM_PATH_1_0",
            "GST_PLUGIN_SCANNER",
            "GST_REGISTRY",
            "ALSA_CONFIG_DIR",
            "ALSA_CONFIG_PATH",
            "ALSA_PLUGIN_DIR",
            "KITTY_PID",
            "TMUX",
            "TERM_PROGRAM",
        ] {
            assert!(command.get_env(key).is_none(), "{key}");
        }
        assert_eq!(
            command.get_env("NATIVE_TEST_KEEP"),
            Some(std::ffi::OsStr::new("retained"))
        );
    }

    use super::*;
    #[test]
    fn an_announced_shutdown_is_answered_after_saving() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let mut broker = Broker::bind(
            &root.path().join("source.sock"),
            &root.path().join("receipts"),
            "a".repeat(64),
        )
        .unwrap();
        let (announce, notices) = crossbeam_channel::bounded(1);
        let (saved, saves) = crossbeam_channel::unbounded();
        broker.save_at_shutdown(
            notices,
            Box::new(move |agents| {
                saved.send(agents.len()).unwrap();
                Ok(())
            }),
        );
        broker.step().unwrap();
        assert!(saves.is_empty());
        let (done, answered) = crossbeam_channel::bounded(1);
        announce.send(done).unwrap();
        broker.step().unwrap();
        assert_eq!(saves.try_recv(), Ok(0));
        assert_eq!(answered.try_recv(), Ok(()));
    }
    #[test]
    fn concurrent_open_waiters_share_one_initializer_and_reject_changed_intent() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let mut broker = Broker::bind(
            &root.path().join("source.sock"),
            &root.path().join("receipts"),
            "a".repeat(64),
        )
        .unwrap();
        // Hold initialization at its queue boundary, without starting a child.
        let (sender, receiver) = crossbeam_channel::bounded(2);
        broker.open_jobs = sender;
        let launch = Launch {
            id: uuid::Uuid::new_v4().to_string(),
            epoch: uuid::Uuid::new_v4().to_string(),
            argv: vec!["/bin/sh".into()],
            directory: root.path().into(),
            size: Size {
                rows: 24,
                columns: 80,
                cell: [8, 16],
            },
            palette: Palette {
                foreground: [255; 3],
                background: [0; 3],
                ansi: [[0; 3]; 16],
            },
        };
        broker.begin_open(1, 1, launch.clone()).unwrap();
        broker.begin_open(2, 1, launch.clone()).unwrap();
        assert_eq!(receiver.len(), 1);
        assert_eq!(broker.opening[&launch.id].waiters.len(), 2);
        assert_eq!(
            broker
                .action(Action::ResolveLaunch {
                    id: launch.id.clone(),
                    epoch: launch.epoch.clone(),
                    digest: launch.digest().unwrap(),
                    seal: true
                })
                .unwrap()["status"],
            "opening"
        );
        let mut changed = launch.clone();
        changed.argv.push("different".into());
        assert!(broker.begin_open(3, 1, changed).is_err());
        assert_eq!(receiver.len(), 1);
        assert!(
            !root
                .path()
                .join("receipts")
                .join(format!("{}.json", launch.id))
                .exists()
        );
    }
    #[test]
    fn fencing_an_unstarted_launch_is_durable_identity_bound_and_never_spawns_it() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let receipts = root.path().join("receipts");
        let mut broker =
            Broker::bind(&root.path().join("source.sock"), &receipts, "a".repeat(64)).unwrap();
        let launch = Launch {
            id: uuid::Uuid::new_v4().to_string(),
            epoch: uuid::Uuid::new_v4().to_string(),
            argv: vec![
                "/usr/bin/touch".into(),
                root.path()
                    .join("MUST_NOT_RUN")
                    .to_string_lossy()
                    .into_owned(),
            ],
            directory: root.path().into(),
            size: Size {
                rows: 24,
                columns: 80,
                cell: [8, 16],
            },
            palette: Palette {
                foreground: [255; 3],
                background: [0; 3],
                ansi: [[0; 3]; 16],
            },
        };
        let action = |seal| Action::ResolveLaunch {
            id: launch.id.clone(),
            epoch: launch.epoch.clone(),
            digest: launch.digest().unwrap(),
            seal,
        };
        assert_eq!(
            broker.action(action(false)).unwrap()["status"],
            "not_started"
        );
        let receipt = receipts.join(format!("{}.json", launch.id));
        assert!(!receipt.exists());
        assert_eq!(broker.action(action(true)).unwrap()["status"], "sealed");
        assert_eq!(broker.action(action(true)).unwrap()["status"], "sealed");
        assert!(
            broker
                .action(Action::ResolveLaunch {
                    id: launch.id.clone(),
                    epoch: uuid::Uuid::new_v4().to_string(),
                    digest: launch.digest().unwrap(),
                    seal: true
                })
                .is_err()
        );
        assert!(
            Source::launch(
                &launch,
                &crate::native_protocol::Identity {
                    instance: broker.instance.clone(),
                    boot: broker.boot.clone(),
                    pid: std::process::id(),
                    start_ticks: start_ticks(std::process::id()).unwrap()
                },
                &receipts,
                broker.resources.clone(),
                broker.io_limits.clone()
            )
            .is_err()
        );
        assert!(!root.path().join("MUST_NOT_RUN").exists());
        fs::write(&receipt, b"partial receipt").unwrap();
        assert_eq!(broker.action(action(true)).unwrap()["status"], "unknown");
        assert_eq!(fs::read(&receipt).unwrap(), b"partial receipt");
        // Invalid receipt types must not block the live owner's event loop.
        fs::remove_file(&receipt).unwrap();
        use std::os::unix::ffi::OsStrExt;
        let path = std::ffi::CString::new(receipt.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
        let owner = crate::native_protocol::Identity {
            instance: broker.instance.clone(),
            boot: broker.boot.clone(),
            pid: std::process::id(),
            start_ticks: start_ticks(std::process::id()).unwrap(),
        };
        let id = launch.id.clone();
        let epoch = launch.epoch.clone();
        let digest = launch.digest().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(launch_fence::resolve(
                &receipts, &id, &epoch, &digest, true, &owner,
            ));
        });
        assert!(
            rx.recv_timeout(Duration::from_secs(1))
                .expect("FIFO receipt blocked metadata control")
                .is_err()
        );
    }
    #[test]
    fn socket_cleanup_cannot_unlink_a_replacement_listener() {
        let root = tempfile::tempdir().unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let path = root.path().join("source.sock");
        let broker = Broker::bind(&path, &root.path().join("receipts"), "a".repeat(64)).unwrap();
        fs::rename(&path, root.path().join("old.sock")).unwrap();
        let replacement = UnixListener::bind(&path).unwrap();
        drop(broker);
        assert!(path.exists());
        assert!(UnixStream::connect(&path).is_ok());
        drop(replacement);
    }
    #[test]
    fn binding_an_existing_socket_preserves_its_owner() {
        let root = tempfile::tempdir().unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let path = root.path().join("source.sock");
        let listener = UnixListener::bind(&path).unwrap();
        assert!(Broker::bind(&path, &root.path().join("receipts"), "a".repeat(64)).is_err());
        assert!(UnixStream::connect(&path).is_ok());
        drop(listener);
    }
    #[test]
    fn palette_keeps_basic_cube_gray_and_true_colors_independent() {
        let palette = Palette {
            foreground: [1, 2, 3],
            background: [4, 5, 6],
            ansi: [[7, 8, 9]; 16],
        };
        assert_eq!(palette.color(vt100::Color::Idx(1), true), [7, 8, 9]);
        assert_eq!(palette.color(vt100::Color::Idx(196), true), [255, 0, 0]);
        assert_eq!(palette.color(vt100::Color::Idx(255), false), [238; 3]);
        assert_eq!(
            palette.color(vt100::Color::Rgb(20, 30, 40), false),
            [20, 30, 40]
        );
        assert_eq!(palette.color(vt100::Color::Default, true), [1, 2, 3]);
        assert_eq!(palette.color(vt100::Color::Default, false), [4, 5, 6]);
    }
}
