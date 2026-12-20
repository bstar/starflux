//! Observe retained terminals or start an isolated broker for the fixture.
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use starcore::terminal_graphics::terminal_cells::{Frame, Row};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::{
        fs::{OpenOptionsExt, PermissionsExt},
        net::UnixStream,
        process::CommandExt,
    },
    path::Path,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};
use uuid::Uuid;

mod live;

pub const ANSI: [[u8; 3]; 16] = [
    [24, 25, 28],
    [231, 113, 121],
    [129, 206, 143],
    [237, 198, 114],
    [118, 165, 239],
    [195, 149, 237],
    [107, 204, 211],
    [201, 207, 216],
    [125, 136, 152],
    [255, 148, 155],
    [159, 232, 172],
    [255, 221, 151],
    [148, 193, 255],
    [215, 178, 255],
    [150, 230, 231],
    [248, 248, 248],
];
pub const FG: [u8; 3] = [230, 232, 234];
pub const BG: [u8; 3] = [22, 24, 26];
pub const CW: u16 = 9;
pub const CH: u16 = 20;
pub type Grid = (u16, u16);
fn size((w, h): Grid) -> Value {
    json!({"columns":w,"rows":h,"cell":[CW,CH]})
}
fn palette() -> Value {
    json!({"foreground":FG,"background":BG,"ansi":ANSI})
}
fn id() -> String {
    Uuid::new_v4().to_string()
}
struct Link {
    socket: BufReader<UnixStream>,
    token: String,
    seq: u64,
}
impl Link {
    fn connect(dir: &Path, token: &str) -> Result<Self> {
        Self::new(UnixStream::connect(dir.join("pty"))?, token)
    }
    fn new(s: UnixStream, token: &str) -> Result<Self> {
        s.set_read_timeout(Some(Duration::from_secs(3)))?;
        s.set_write_timeout(Some(Duration::from_secs(3)))?;
        Ok(Self {
            socket: BufReader::new(s),
            token: token.into(),
            seq: 0,
        })
    }
    fn send(&mut self, action: Value) -> Result<()> {
        self.seq = self
            .seq
            .checked_add(1)
            .context("Broker sequence exhausted")?;
        let mut bytes = serde_json::to_vec(
            &json!({"version":1,"id":self.seq,"token":self.token,"action":action}),
        )?;
        ensure!(
            bytes.len() < 2 * 1024 * 1024,
            "Terminal request exceeds limit"
        );
        bytes.push(b'\n');
        self.socket.get_mut().write_all(&bytes)?;
        Ok(())
    }
    fn read(&mut self) -> Result<Value> {
        const MAX_REPLY: usize = 4 * 1024 * 1024;
        let mut line = Vec::new();
        self.socket
            .by_ref()
            .take((MAX_REPLY + 1) as u64)
            .read_until(b'\n', &mut line)?;
        ensure!(
            line.len() <= MAX_REPLY && line.last() == Some(&b'\n'),
            "Terminal broker disconnected or reply exceeds limit"
        );
        Ok(serde_json::from_slice(&line)?)
    }
    fn call(&mut self, action: Value) -> Result<Value> {
        self.send(action)?;
        let r = self.read()?;
        ensure!(
            r["version"] == 1 && r["id"] == self.seq && r["ok"] == true,
            "Terminal broker: {}",
            r["error"].as_str().unwrap_or("invalid reply")
        );
        Ok(r["result"].clone())
    }
}
struct Worker(Child);
impl Drop for Worker {
    fn drop(&mut self) {
        for _ in 0..50 {
            if self.0.try_wait().ok().flatten().is_some() {
                return;
            }
            thread::sleep(Duration::from_millis(10))
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
struct Fixture {
    link: Link,
    instance: Value,
    _worker: Worker,
    dir: tempfile::TempDir,
}
impl Fixture {
    fn new() -> Result<Self> {
        let target = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target")
            .canonicalize()?;
        let dir = tempfile::Builder::new()
            .prefix("flux-")
            .tempdir_in(&target)?;
        let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let path = dir.path();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path.join("key"))?
            .write_all(token.as_bytes())?;
        let mut cmd = Command::new(target.join("release/examples/native-source-broker"));
        cmd.env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env(
                "LD_LIBRARY_PATH",
                std::env::var_os("LD_LIBRARY_PATH").unwrap_or_default(),
            )
            .env("HOME", path)
            .env("LANG", "C.UTF-8");
        for var in [
            "XDG_DATA_HOME",
            "XDG_CONFIG_HOME",
            "XDG_RUNTIME_DIR",
            "TMPDIR",
        ] {
            cmd.env(var, path);
        }
        let mut worker = Worker(
            cmd.current_dir(path)
                .process_group(0)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .arg("--serve")
                .arg(path.join("pty"))
                .arg(path.join("receipts"))
                .arg(path.join("key"))
                .spawn()
                .context("Build the native-source-broker example first")?,
        );
        for _ in 0..200 {
            if let Ok(mut link) = Link::connect(path, &token) {
                let instance = link.call(json!({"op":"hello"}))?["instance"].clone();
                return Ok(Self {
                    link,
                    instance,
                    _worker: worker,
                    dir,
                });
            }
            ensure!(
                worker.0.try_wait()?.is_none(),
                "Private broker failed to start"
            );
            thread::sleep(Duration::from_millis(10));
        }
        anyhow::bail!("Private broker timed out")
    }
    fn open(&mut self, project: &str, agent: &str, grid: Grid) -> Result<Value> {
        let script = include_str!("fixture.py");
        let r=self.link.call(json!({"op":"open","launch":{"id":id(),"epoch":id(),"argv":["python3","-I","-u","-c",script,project,agent],"directory":self.dir.path(),"size":size(grid),"palette":palette()}}))?;
        ensure!(r["source"]["pid"].is_number(), "Missing source");
        Ok(r["source"].clone())
    }
    fn watch(&mut self, source: &Value, grid: Grid) -> Result<Watch> {
        self.link
            .call(json!({"op":"resize","source":source,"size":size(grid)}))?;
        let link = Link::connect(self.dir.path(), &self.link.token)?;
        let source = source.clone();
        Watch::start(grid, false, move |stop| {
            register(stop, &link)?;
            Ok(Subscription {
                link,
                source,
                grid,
                agent_label: None,
            })
        })
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self
            .link
            .call(json!({"op":"shutdown","instance":self.instance}));
    }
}

enum Backend {
    Fixture(Fixture),
    Live(live::Broker),
}

pub struct Broker(Backend);

impl Broker {
    pub fn new() -> Result<Self> {
        Ok(Self(Backend::Fixture(Fixture::new()?)))
    }

    pub fn live() -> Result<Self> {
        Ok(Self(Backend::Live(live::Broker::default())))
    }

    pub fn is_live(&self) -> bool {
        matches!(self.0, Backend::Live(_))
    }

    pub fn open(&mut self, project: &str, agent: &str, grid: Grid) -> Result<Value> {
        match &mut self.0 {
            Backend::Fixture(fixture) => fixture.open(project, agent, grid),
            Backend::Live(_) => anyhow::bail!("Live terminals require a saved source"),
        }
    }

    pub fn input(&mut self, source: &Value, text: &str, paste: bool) -> Result<()> {
        match &mut self.0 {
            Backend::Fixture(fixture) => input(&mut fixture.link, source, text, paste),
            Backend::Live(broker) => broker.input(source, text, paste),
        }
    }

    pub fn history(&mut self, source: &Value, grid: Grid) -> Result<History> {
        let convert = |bytes: Vec<u8>, grid: Grid| {
            let mut parser = vt100::Parser::new(grid.1, grid.0, 1100);
            parser.process(bytes.strip_suffix(b"\r\n").unwrap_or(&bytes));
            parser
        };
        match &mut self.0 {
            Backend::Fixture(fixture) => Ok(History::Ready(Box::new(convert(
                history(&mut fixture.link, source)?,
                grid,
            )))),
            Backend::Live(_) => {
                let reference = live::Reference::parse(source)?;
                let (tx, rx) = mpsc::sync_channel(1);
                thread::Builder::new()
                    .name("flux-history".into())
                    .spawn(move || {
                        let result = reference
                            .history()
                            .map(|(bytes, grid)| convert(bytes, grid));
                        let _ = tx.send(result);
                    })?;
                Ok(History::Pending(rx))
            }
        }
    }

    pub fn watch(&mut self, source: &Value, grid: Grid) -> Result<Watch> {
        match &mut self.0 {
            Backend::Fixture(fixture) => fixture.watch(source, grid),
            Backend::Live(_) => {
                let reference = live::Reference::parse(source)?;
                Watch::start(grid, true, move |stop| reference.watch(stop))
            }
        }
    }
}

fn input(link: &mut Link, source: &Value, text: &str, paste: bool) -> Result<()> {
    ensure!(text.len() <= 1024 * 1024, "Terminal input exceeds 1 MiB");
    if text.is_empty() {
        return Ok(());
    }
    let action = if paste {
        json!({"op":"paste","source":source,"text":text})
    } else {
        json!({"op":"input","source":source,"data":STANDARD.encode(text)})
    };
    link.call(action)?;
    Ok(())
}

fn history(link: &mut Link, source: &Value) -> Result<Vec<u8>> {
    let reply = link.call(json!({"op":"screen","source":source,"history":1000}))?;
    ensure!(
        reply["source"] == *source,
        "Terminal history source changed"
    );
    Ok(STANDARD.decode(
        reply["history_base64"]
            .as_str()
            .context("No terminal history")?,
    )?)
}

pub enum History {
    Ready(Box<vt100::Parser>),
    Pending(mpsc::Receiver<Result<vt100::Parser>>),
}

#[derive(Default)]
struct StreamState {
    stopped: bool,
    socket: Option<UnixStream>,
}

struct Update {
    frame: Frame,
    application_cursor: bool,
    input_available: bool,
    agent_label: Option<&'static str>,
}

struct Subscription {
    link: Link,
    source: Value,
    grid: Grid,
    agent_label: Option<&'static str>,
}

pub struct Watch {
    rx: mpsc::Receiver<Result<Update>>,
    stop: Arc<Mutex<StreamState>>,
    closed: bool,
    application_cursor: bool,
    input_available: bool,
    agent_label: Option<&'static str>,
    pub grid: Grid,
    pub rows: Vec<Option<Row>>,
    pub cursor: Option<[u16; 2]>,
    last_cursor: Option<[u16; 2]>,
}
impl Drop for Watch {
    fn drop(&mut self) {
        let mut state = self.stop.lock().unwrap();
        state.stopped = true;
        if let Some(socket) = state.socket.take() {
            let _ = socket.shutdown(std::net::Shutdown::Both);
        }
    }
}
impl Watch {
    fn start(
        grid: Grid,
        follow_geometry: bool,
        open: impl FnOnce(&Mutex<StreamState>) -> Result<Subscription> + Send + 'static,
    ) -> Result<Self> {
        let stop = Arc::new(Mutex::new(StreamState::default()));
        let worker = stop.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("flux-watch".into())
            .spawn(move || {
                let result = (|| stream(open(&worker)?, follow_geometry, &tx))();
                worker.lock().unwrap().socket.take();
                if let Err(error) = result {
                    let _ = tx.send(Err(error));
                }
            })?;
        Ok(Self {
            rx,
            stop,
            closed: false,
            application_cursor: false,
            input_available: false,
            agent_label: None,
            grid,
            rows: Vec::new(),
            cursor: None,
            last_cursor: None,
        })
    }

    pub fn ready_for_input(&self) -> bool {
        !self.closed && self.input_available
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn application_cursor(&self) -> bool {
        self.application_cursor
    }

    pub fn agent_label(&self) -> Option<&'static str> {
        self.agent_label
    }

    pub fn viewport_cursor(&self) -> Option<[u16; 2]> {
        self.last_cursor
            .filter(|&[x, y]| x < self.grid.0 && y < self.grid.1)
    }

    pub fn poll(&mut self) -> Result<bool> {
        if self.closed {
            return Ok(false);
        }
        match self.rx.try_recv() {
            Ok(Ok(Update {
                frame,
                application_cursor,
                input_available,
                agent_label,
            })) => {
                self.application_cursor = application_cursor;
                self.input_available = input_available;
                self.agent_label = agent_label;
                if frame.complete {
                    self.grid = (frame.rect.width, frame.rect.height);
                    self.rows = vec![None; usize::from(frame.rect.height)];
                }
                self.cursor = frame.cursor;
                self.last_cursor = frame.cursor.or(self.last_cursor);
                for r in frame.rows {
                    let y = r.index as usize;
                    self.rows[y] = Some(r)
                }
                Ok(true)
            }
            Ok(Err(error)) => {
                self.closed = true;
                self.cursor = None;
                Err(error)
            }
            Err(mpsc::TryRecvError::Empty) => Ok(false),
            Err(mpsc::TryRecvError::Disconnected) => {
                self.closed = true;
                self.cursor = None;
                Ok(true)
            }
        }
    }
}

fn register(stop: &Mutex<StreamState>, link: &Link) -> Result<()> {
    let mut state = stop.lock().unwrap();
    ensure!(!state.stopped, "Terminal view detached");
    state.socket = Some(link.socket.get_ref().try_clone()?);
    Ok(())
}

fn subscribe(link: &mut Link, source: &Value, view: &str, epoch: u64, grid: Grid) -> Result<()> {
    let reply = link.call(json!({"op":"watch","source":source,"size":size(grid),"palette":palette(),"view":view,"epoch":epoch,"generation":epoch,"focused":true}))?;
    ensure!(
        reply["watching"] == true && reply["epoch"] == epoch,
        "Terminal watch identity changed"
    );
    link.socket.get_ref().set_read_timeout(None)?;
    Ok(())
}

fn stream(
    Subscription {
        mut link,
        source,
        mut grid,
        agent_label,
    }: Subscription,
    follow_geometry: bool,
    tx: &mpsc::SyncSender<Result<Update>>,
) -> Result<()> {
    let view = id();
    let mut epoch = 1;
    subscribe(&mut link, &source, &view, epoch, grid)?;
    let mut sequence = 0;
    let mut rect = None;
    loop {
        let mut event = link.read()?;
        ensure!(event["version"] == 1, "Unsupported terminal broker version");
        if event["ok"] == true {
            continue; // Acknowledgements have no frame.
        }
        ensure!(
            event["view"] == view && event["epoch"] == epoch && event["source"] == source,
            "Terminal view identity changed"
        );
        match event["event"].as_str() {
            Some("source_closed") => return Ok(()),
            Some("cells") => (),
            _ => anyhow::bail!(
                "Terminal view: {}",
                event["error"]
                    .as_str()
                    .unwrap_or("unexpected broker response")
            ),
        }
        let next = event["sequence"]
            .as_u64()
            .context("Missing terminal frame sequence")?;
        let frame: Frame = serde_json::from_value(event["frame"].take())?;
        frame.validate()?;
        ensure!(
            frame.stream == view
                && frame.generation == epoch
                && frame.rect.x == 0
                && frame.rect.y == 0
                && frame.rect.width <= grid.0
                && frame.rect.height <= grid.1
                && next > sequence
                && (frame.complete
                    || (event["base_sequence"] == sequence && rect == Some(frame.rect))),
            "Terminal frame does not match the watched view"
        );
        let exited = event["exited"] == true;
        if follow_geometry && !exited {
            let [rows, columns]: [u16; 2] = serde_json::from_value(event["source_grid"].take())?;
            ensure!(
                (1..=192).contains(&rows) && (1..=512).contains(&columns),
                "Invalid retained terminal grid"
            );
            if columns > grid.0 || rows > grid.1 {
                grid = (columns, rows);
                epoch = epoch
                    .checked_add(1)
                    .context("Terminal watch epoch exhausted")?;
                link.socket
                    .get_ref()
                    .set_read_timeout(Some(Duration::from_secs(3)))?;
                subscribe(&mut link, &source, &view, epoch, grid)?;
                sequence = 0;
                rect = None;
                continue;
            }
        }
        sequence = next;
        rect = Some(frame.rect);
        let update = Update {
            frame,
            application_cursor: event["input_modes"]["application_cursor"] == true,
            input_available: event["input_available"] == true && !exited,
            agent_label,
        };
        if tx.send(Ok(update)).is_err() || exited {
            return Ok(());
        }
        link.send(json!({"op":"ack","view":view,"epoch":epoch,"sequence":sequence}))?;
    }
}
