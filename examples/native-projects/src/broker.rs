//! A private instance of the repository's broker fixture. No discovery, saved
//! workspace, user command, shell startup files or connection to a live owner.
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use starcore::terminal_graphics::terminal_cells::{Frame, Row};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::{
        fs::{OpenOptionsExt, PermissionsExt},
        net::UnixStream,
        process::CommandExt,
    },
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::Duration,
};
use uuid::Uuid;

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
        let s = UnixStream::connect(dir.join("pty"))?;
        s.set_read_timeout(Some(Duration::from_secs(3)))?;
        s.set_write_timeout(Some(Duration::from_secs(3)))?;
        Ok(Self {
            socket: BufReader::new(s),
            token: token.into(),
            seq: 0,
        })
    }
    fn send(&mut self, action: Value) -> Result<()> {
        self.seq += 1;
        writeln!(
            self.socket.get_mut(),
            "{}",
            json!({"version":1,"id":self.seq,"token":self.token,"action":action})
        )?;
        Ok(())
    }
    fn read(&mut self) -> Result<Value> {
        let mut line = String::new();
        ensure!(
            self.socket.read_line(&mut line)? > 0,
            "Private broker closed"
        );
        Ok(serde_json::from_str(&line)?)
    }
    fn call(&mut self, action: Value) -> Result<Value> {
        self.send(action)?;
        let r = self.read()?;
        ensure!(
            r["id"] == self.seq && r["ok"] == true,
            "Private broker: {}",
            r["error"]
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
pub struct Broker {
    link: Link,
    instance: Value,
    _worker: Worker,
    dir: tempfile::TempDir,
}
impl Broker {
    pub fn new() -> Result<Self> {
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
    pub fn open(&mut self, project: &str, agent: &str, grid: Grid) -> Result<Value> {
        let script = include_str!("fixture.py");
        let r=self.link.call(json!({"op":"open","launch":{"id":id(),"epoch":id(),"argv":["python3","-I","-u","-c",script,project,agent],"directory":self.dir.path(),"size":size(grid),"palette":palette()}}))?;
        ensure!(r["source"]["pid"].is_number(), "Missing source");
        Ok(r["source"].clone())
    }
    pub fn input(&mut self, s: &Value, text: &str, paste: bool) -> Result<()> {
        let action = if paste {
            json!({"op":"paste","source":s,"text":text})
        } else {
            json!({"op":"input","source":s,"data":STANDARD.encode(text)})
        };
        self.link.call(action)?;
        Ok(())
    }
    pub fn history(&mut self, s: &Value) -> Result<Vec<u8>> {
        let r = self
            .link
            .call(json!({"op":"screen","source":s,"history":1000}))?;
        Ok(STANDARD.decode(r["history_base64"].as_str().context("No history")?)?)
    }
    pub fn watch(&mut self, source: &Value, grid: Grid) -> Result<Watch> {
        self.link
            .call(json!({"op":"resize","source":source,"size":size(grid)}))?;
        let mut link = Link::connect(self.dir.path(), &self.link.token)?;
        let view = id();
        link.call(json!({"op":"watch","source":source,"size":size(grid),"palette":palette(),"view":view,"epoch":1,"generation":1,"focused":true}))?;
        link.socket.get_mut().set_read_timeout(None)?;
        let stop = link.socket.get_ref().try_clone()?;
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        thread::spawn(move || {
            while let Ok(mut event) = link.read() {
                if event["event"] != "cells" {
                    if event["ok"] == true {
                        continue;
                    }
                    break;
                }
                let Ok(frame) = serde_json::from_value::<Frame>(event["frame"].take()) else {
                    break;
                };
                if tx.send(frame).is_err() {
                    break;
                }
                if link
                    .send(json!({"op":"ack","view":view,"epoch":1,"sequence":event["sequence"]}))
                    .is_err()
                {
                    break;
                }
            }
        });
        Ok(Watch {
            rx,
            stop,
            grid,
            rows: vec![None; grid.1 as usize],
            cursor: None,
        })
    }
}
impl Drop for Broker {
    fn drop(&mut self) {
        let _ = self
            .link
            .call(json!({"op":"shutdown","instance":self.instance}));
    }
}
pub struct Watch {
    rx: std::sync::mpsc::Receiver<Frame>,
    stop: UnixStream,
    pub grid: Grid,
    pub rows: Vec<Option<Row>>,
    pub cursor: Option<[u16; 2]>,
}
impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.stop.shutdown(std::net::Shutdown::Both);
    }
}
impl Watch {
    pub fn poll(&mut self) -> Result<bool> {
        match self.rx.try_recv() {
            Ok(frame) => {
                self.cursor = frame.cursor;
                for r in frame.rows {
                    let y = r.index as usize;
                    self.rows[y] = Some(r)
                }
                Ok(true)
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => Ok(false),
            Err(_) => anyhow::bail!("Private terminal view disconnected"),
        }
    }
}
