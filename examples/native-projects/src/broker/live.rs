//! Connect to the exact owner and source already saved for a local pane.

#[path = "../../../../src/native_protocol.rs"]
mod protocol;

use super::{Grid, Link, StreamState, Subscription, history, input, register};
use anyhow::{Context, Result, ensure};
use protocol::{Binding, Identity};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    ffi::CString,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{
            fs::{MetadataExt, OpenOptionsExt},
            net::UnixStream,
        },
    },
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

struct Directory(File);

impl Directory {
    fn open(path: &Path) -> Result<Self> {
        ensure!(
            path.is_absolute(),
            "Terminal owner namespace must be absolute"
        );
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(path)?;
        Self::checked(file)
    }

    fn checked(file: File) -> Result<Self> {
        let info = file.metadata()?;
        ensure!(
            info.is_dir() && info.uid() == uid() && info.mode() & 0o077 == 0,
            "Terminal owner directory must be private and owned"
        );
        Ok(Self(file))
    }

    fn at(&self, name: &str, flags: libc::c_int) -> Result<File> {
        let name = CString::new(name)?;
        let fd = unsafe {
            libc::openat(
                self.0.as_raw_fd(),
                name.as_ptr(),
                flags | libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error().into());
        }
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    fn child(&self, name: &str) -> Result<Self> {
        Self::checked(self.at(name, libc::O_DIRECTORY)?)
    }

    fn read<T: DeserializeOwned>(&self, name: &str) -> Result<T> {
        let file = self.at(name, libc::O_NONBLOCK)?;
        let info = file.metadata()?;
        ensure!(
            info.is_file() && info.uid() == uid() && info.mode() & 0o077 == 0 && info.nlink() == 1,
            "Terminal owner metadata must be private and owned"
        );
        const LIMIT: usize = 32 * 1024;
        let mut bytes = Vec::new();
        file.take((LIMIT + 1) as u64).read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() <= LIMIT,
            "Terminal owner metadata exceeds limit"
        );
        Ok(serde_json::from_slice(&bytes)?)
    }

    fn connect(&self, owner: &Identity) -> Result<Link> {
        let descriptor: Descriptor = self.read("owner.json")?;
        ensure!(
            descriptor.version == 1 && descriptor.owner == *owner,
            "Saved terminal owner changed"
        );
        let socket =
            UnixStream::connect(format!("/proc/self/fd/{}/broker.sock", self.0.as_raw_fd()))?;
        verify_peer(&socket, owner)?;
        let token: String = self.read("token.json")?;
        ensure!(
            token.len() == 64 && token.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "Invalid terminal owner token"
        );
        Link::new(socket, &token)
    }
}

fn uid() -> u32 {
    unsafe { libc::geteuid() }
}

fn verify_peer(socket: &UnixStream, owner: &Identity) -> Result<()> {
    let mut credential = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut length = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let result = unsafe {
        libc::getsockopt(
            socket.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut credential as *mut libc::ucred).cast(),
            &mut length,
        )
    };
    ensure!(
        result == 0
            && credential.uid == uid()
            && u32::try_from(credential.pid).ok() == Some(owner.pid),
        "Saved terminal socket owner changed"
    );
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
    let stat = fs::read_to_string(format!("/proc/{}/stat", owner.pid))?;
    let (_, fields) = stat
        .rsplit_once(')')
        .context("Terminal owner process identity unavailable")?;
    let mut fields = fields.split_whitespace();
    ensure!(
        boot.trim() == owner.boot
            && fields.next().is_some_and(|state| state != "Z")
            && fields.nth(18).and_then(|ticks| ticks.parse().ok()) == Some(owner.start_ticks),
        "Saved terminal owner ended"
    );
    Ok(())
}

#[derive(Deserialize)]
struct Descriptor {
    version: u8,
    owner: Identity,
}

#[derive(Deserialize)]
pub(super) struct Reference {
    namespace: PathBuf,
    binding: Binding,
}

struct Inspection {
    grid: Grid,
    agent_label: Option<&'static str>,
}

fn agent_label(status: &Value) -> Option<&'static str> {
    if status["foreground"] != true {
        return None;
    }
    let name = status["family"]
        .as_str()
        .or_else(|| status["app"].as_str())?;
    Some(match name {
        "codex" => "Codex",
        "claude" | "claude-code" => "Claude",
        "gemini" | "gemini-cli" => "Gemini",
        "opencode" => "OpenCode",
        "aider" => "Aider",
        "pi" => "Pi",
        "grok" => "Grok",
        "kiro" | "kiro-cli" => "Kiro",
        "qwen" => "Qwen",
        "agy" | "antigravity" => "Antigravity",
        "hermes" => "Hermes",
        "letta" => "Letta",
        "cline" => "Cline",
        "droid" => "Droid",
        "crush" => "Crush",
        "amp" => "Amp",
        "goose" => "Goose",
        "cursor" | "cursor-agent" => "Cursor",
        "copilot" => "Copilot",
        "kimi" => "Kimi",
        _ => return None,
    })
}

impl Reference {
    pub(super) fn parse(value: &Value) -> Result<Self> {
        let reference: Self =
            serde_json::from_value(value.clone()).context("Invalid saved terminal reference")?;
        let binding = &reference.binding;
        let source = binding
            .source
            .as_ref()
            .context("No retained terminal source")?;
        ensure!(
            binding.version == 1
                && binding.pane < 32
                && !binding.project.is_empty()
                && binding.project.len() <= 32
                && binding
                    .project
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
                && source.id == binding.source_id
                && source.epoch == binding.source_epoch
                && source.boot == binding.owner.boot
                && source.pid > 1
                && source.start_ticks > 0
                && binding.owner.pid > 1
                && binding.owner.start_ticks > 0,
            "Invalid saved terminal identity"
        );
        Ok(reference)
    }

    fn source(&self) -> Value {
        json!(self.binding.source)
    }

    fn directory(&self) -> Result<Directory> {
        let directory = Directory::open(&self.namespace)?.child("native-sources")?;
        let slots = directory.child("panes")?.child(&self.binding.project)?;
        let current: Binding = slots.read(&format!("p{}.json", self.binding.pane))?;
        ensure!(self.binding == current, "Saved terminal slot changed");
        Ok(directory)
    }

    fn connect(&self, directory: &Directory, stop: Option<&Mutex<StreamState>>) -> Result<Link> {
        let mut link = directory.connect(&self.binding.owner)?;
        if let Some(stop) = stop {
            register(stop, &link)?;
        }
        let owner = &self.binding.owner;
        let hello = link.call(json!({"op":"hello"}))?;
        ensure!(
            hello["version"] == 1
                && hello["instance"] == owner.instance
                && hello["boot"] == owner.boot
                && hello["broker_pid"] == owner.pid
                && hello["broker_start_ticks"] == owner.start_ticks,
            "Saved terminal owner changed"
        );
        ensure!(
            hello["capabilities"].as_array().is_some_and(|caps| {
                ["retained-pty-v1", "cells-stream-v1", "launch-digest-v1"]
                    .iter()
                    .all(|required| caps.iter().any(|cap| cap == *required))
            }),
            "Retained terminal protocol is incompatible"
        );
        Ok(link)
    }

    fn inspect(&self, link: &mut Link, source: &Value) -> Result<Inspection> {
        let info = link.call(json!({"op":"inspect","source":source}))?;
        ensure!(
            info["source"] == *source && info["launch_digest"] == self.binding.launch_digest,
            "Saved terminal source changed"
        );
        ensure!(
            info["alive"] == true && info["closing"] != true && info["eof"] != true,
            "Retained terminal has ended"
        );
        let size = &info["size"];
        let columns = size["columns"]
            .as_u64()
            .filter(|columns| (1..=512).contains(columns))
            .context("Invalid retained terminal width")?;
        let rows = size["rows"]
            .as_u64()
            .filter(|rows| (1..=192).contains(rows))
            .context("Invalid retained terminal height")?;
        Ok(Inspection {
            grid: (columns as u16, rows as u16),
            agent_label: agent_label(&info["program_status"]),
        })
    }

    pub(super) fn watch(&self, stop: &Mutex<StreamState>) -> Result<Subscription> {
        let mut link = self.connect(&self.directory()?, Some(stop))?;
        let source = self.source();
        let Inspection { grid, agent_label } = self.inspect(&mut link, &source)?;
        Ok(Subscription {
            link,
            source,
            grid,
            agent_label,
        })
    }

    pub(super) fn history(&self) -> Result<(Vec<u8>, Grid)> {
        let mut link = self.connect(&self.directory()?, None)?;
        let source = self.source();
        let grid = self.inspect(&mut link, &source)?.grid;
        let bytes = history(&mut link, &source)?;
        ensure!(
            self.inspect(&mut link, &source)?.grid == grid,
            "Terminal size changed during history capture"
        );
        Ok((bytes, grid))
    }
}

#[derive(Default)]
pub(super) struct Broker {
    control: Option<(PathBuf, Identity, Link)>,
}

impl Broker {
    pub(super) fn input(&mut self, value: &Value, text: &str, paste: bool) -> Result<()> {
        let reference = Reference::parse(value)?;
        let directory = reference.directory()?;
        let mut link = match self.control.take() {
            Some((namespace, owner, link))
                if namespace == reference.namespace && owner == reference.binding.owner =>
            {
                link
            }
            _ => {
                let link = reference.connect(&directory, None)?;
                link.socket
                    .get_ref()
                    .set_read_timeout(Some(Duration::from_millis(500)))?;
                link.socket
                    .get_ref()
                    .set_write_timeout(Some(Duration::from_millis(500)))?;
                link
            }
        };
        // An indeterminate write is returned to the caller and never replayed.
        input(&mut link, &reference.source(), text, paste)?;
        self.control = Some((reference.namespace, reference.binding.owner, link));
        Ok(())
    }
}
