//! Browser entry point for the same saved folders, plans and terminal owners
//! as the native controller. No desktop, agent, or browser is started on read.
mod access;
mod actions;
mod board;
mod bridge;
mod desktop;
pub(crate) use desktop::Monitor;
mod history;
mod http;
mod model;

use crate::{
    folders,
    plan::{self, Id, Plan, documents::Library},
    project_state::{self, ProjectState},
    runtime::{self, Config},
};
use anyhow::{Context, Result, bail, ensure};
use clap::{Parser, Subcommand};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::{fs::MetadataExt, net::UnixStream, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub(crate) use bridge::worker;
pub(crate) use history::{analysis_batch, evidence, progress};

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn token() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}
fn digest(input: &[u8]) -> String {
    format!("{:x}", Sha256::digest(input))
}
fn store() -> Result<PathBuf> {
    runtime::private_directory(
        project_state::data_root()?
            .parent()
            .context("No STAR/FLUX data")?
            .join("plans"),
    )
}
fn socket() -> Result<PathBuf> {
    Ok(runtime::root()?.join("plans.sock"))
}

#[derive(Parser)]
#[command(
    name = "starflux plans",
    bin_name = "starflux plans",
    about = "Open and control the local Plans browser workspace"
)]
struct Args {
    #[command(subcommand)]
    command: Action,
}

#[derive(clap::Args, Default)]
struct Selection {
    /// Registered local folder. Defaults to the current folder when unambiguous.
    #[arg(long, conflicts_with = "project")]
    folder: Option<PathBuf>,
    /// Exact STAR/FLUX workspace ID. Use this to distinguish collections.
    #[arg(long)]
    project: Option<String>,
}
#[derive(Subcommand)]
enum Action {
    /// Serve the packaged app on IPv4 loopback until stopped.
    Serve {
        /// Override the saved port (0 selects a new free port).
        #[arg(long)]
        port: Option<u16>,
    },
    /// Start or reuse the service and open a plan in the default web browser.
    Open {
        #[command(flatten)]
        scope: Selection,
        #[arg(long)]
        plan: Option<Id>,
        /// Print the bookmark instead of launching a desktop browser.
        #[arg(long)]
        print: bool,
    },
    /// Approve the matching comparison code shown in one browser tab.
    Pair {
        code: String,
        #[command(flatten)]
        scope: Selection,
        /// Grant all currently registered local folders, including other collections.
        #[arg(long, conflicts_with_all=["project","folder"])]
        all: bool,
        #[arg(long)]
        read_only: bool,
    },
    /// Show the service address and number of paired tabs.
    Status,
    /// Invalidate all pairings and cancel unclaimed follow-ups.
    Revoke,
    /// Stop the browser service. Leave terminal owners running.
    Stop,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Folder {
    key: String,
    project: String,
    device: u64,
    inode: u64,
}
impl Folder {
    fn new(c: &Config) -> Result<Self> {
        let root = folders::root(c).context("Choose a registered local folder")?;
        let real = root.canonicalize()?;
        let meta = real.metadata()?;
        ensure!(
            real == root && meta.is_dir(),
            "The registered directory moved"
        );
        Ok(Self {
            key: folders::identity(
                c.collection.as_deref(),
                real.to_str().context("Invalid folder")?,
            )?,
            project: c.workspace.clone(),
            device: meta.dev(),
            inode: meta.ino(),
        })
    }
    fn config(&self) -> Result<Config> {
        let c = crate::saved(&self.project)?;
        ensure!(
            &Self::new(&c)? == self && !crate::worktrees::removed(&c),
            "Folder changed. Pair this folder again"
        );
        folders::require_owner(&c)?;
        Ok(c)
    }
    fn writable(&self) -> Result<Config> {
        let c = self.config()?;
        ensure!(
            !crate::portfolio_agent::locked(&c.workspace),
            "An older worker owns this folder"
        );
        Ok(c)
    }
    fn path(&self) -> Result<PathBuf> {
        runtime::private_directory(store()?.join(&self.key))
    }
}

fn select(s: &Selection, all: bool) -> Result<Vec<Folder>> {
    let mut choices: Vec<_> = folders::registered()?
        .iter()
        .filter(|c| s.project.as_ref().is_none_or(|id| *id == c.workspace))
        .filter_map(|c| Folder::new(c).ok())
        .filter(|f| f.config().is_ok())
        .collect();
    choices.sort_by_key(|f| f.project.clone());
    if all {
        ensure!(!choices.is_empty(), "No registered local folders");
        return Ok(choices);
    }
    if s.project.is_none() {
        let here = s
            .folder
            .clone()
            .unwrap_or(std::env::current_dir()?)
            .canonicalize()?;
        let inside: Vec<_> = choices
            .iter()
            .filter(|f| {
                f.config()
                    .ok()
                    .and_then(|c| folders::root(&c))
                    .is_some_and(|root| {
                        if s.folder.is_some() {
                            root == here
                        } else {
                            here.starts_with(root)
                        }
                    })
            })
            .cloned()
            .collect();
        if !inside.is_empty() || s.folder.is_some() {
            choices = inside;
        }
    }
    ensure!(
        choices.len() == 1,
        "Choose a registered folder with --folder PATH or --project ID"
    );
    Ok(choices)
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Control {
    Status,
    Stop,
    Revoke,
    Valid {
        actor: String,
    },
    Compare {
        folder: Folder,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<String>,
    },
    Pair {
        code: String,
        folders: Vec<Folder>,
        read_only: bool,
    },
}
fn control(req: Control) -> Result<Value> {
    let mut socket =
        UnixStream::connect(socket()?).context("Plans is offline. Run starflux plans open")?;
    access::check_peer(&socket)?;
    socket.set_read_timeout(Some(Duration::from_secs(4)))?;
    socket.set_write_timeout(Some(Duration::from_secs(4)))?;
    serde_json::to_writer(&socket, &req)?;
    socket.write_all(b"\n")?;
    let answer: Value = serde_json::from_reader(socket.take(65_536))?;
    if let Some(message) = answer["error"].as_str() {
        bail!("{message}")
    }
    Ok(answer)
}

fn discover() -> Result<Value> {
    if let Ok(status) = control(Control::Status) {
        return Ok(status);
    }
    let child = Command::new(crate::plugin_panes::launcher()?)
        .args(["plans", "serve"])
        .current_dir("/")
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let mut child = child;
    for _ in 0..80 {
        if let Ok(status) = control(Control::Status) {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            return Ok(status);
        }
        if child.try_wait()?.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    control(Control::Status)
        .context("Cannot start Plans. Run starflux plans serve to see the reason")
}
fn link(f: &Folder, id: Option<Id>) -> Result<String> {
    let c = f.config()?;
    let lib = Library::load(&c)?;
    if let Some(id) = id {
        lib.get(id)?;
    }
    let status = discover()?;
    ensure!(
        status["build"] == http::build(),
        "An older Plans service is active. Run starflux plans stop and open this plan again. Existing chats stay open."
    );
    let url = status["url"]
        .as_str()
        .context("Missing local service URL")?;
    let plan = id
        .or_else(|| lib.visible().next().map(|p| p.id))
        .unwrap_or(0);
    Ok(format!("{url}plans/{}/{plan}", f.key))
}
fn browse(url: &str) -> Result<()> {
    let mut child = crate::host_env::command("xdg-open")
        .arg(url)
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("Open {url} in your browser"))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
pub fn desktop_open(c: &Config, id: Option<Id>) -> Result<String> {
    let url = link(&Folder::new(c)?, id)?;
    browse(&url)?;
    Ok(url)
}
pub fn comparison(c: &Config, code: Option<String>) -> Result<String> {
    let folder = Folder::new(c)?;
    // A running service can outlive a desktop upgrade. Older services reject
    // unknown fields and can only return a single unambiguous waiting code.
    let targeted = code.is_some() && control(Control::Status)?["compare_code"] == true;
    let response = control(Control::Compare {
        folder,
        code: if targeted { code.clone() } else { None },
    })?;
    let waiting = response["code"]
        .as_str()
        .context("Open the browser first")?;
    ensure!(
        code.as_deref().is_none_or(|pasted| pasted == waiting),
        "Code mismatch. Copy the code from the tab for this folder"
    );
    Ok(waiting.to_owned())
}
pub fn pair_desktop(c: &Config, code: String) -> Result<()> {
    control(Control::Pair {
        code,
        folders: vec![Folder::new(c)?],
        read_only: false,
    })?;
    Ok(())
}

pub fn run(args: &[String]) -> Result<()> {
    match Args::parse_from(args).command {
        Action::Serve { port } => return access::serve(port),
        Action::Open { scope, plan, print } => {
            let folder = select(&scope, false)?.remove(0);
            let url = link(&folder, plan)?;
            println!("{url}");
            if !print {
                browse(&url)?;
            }
            eprintln!(
                "Check the code in your browser. Pair with starflux plans pair CODE --project {}",
                folder.project
            );
        }
        Action::Pair {
            scope,
            code,
            all,
            read_only,
        } => {
            let folders = select(&scope, all)?;
            let count = folders.len();
            control(Control::Pair {
                code,
                folders,
                read_only,
            })?;
            println!(
                "Paired {count} folder(s) for {} access",
                if read_only { "read-only" } else { "owner" }
            );
        }
        Action::Status => {
            let Ok(status) = control(Control::Status) else {
                println!("Plans is offline");
                return Ok(());
            };
            println!(
                "{} · {} paired tab(s) · web build {}{}",
                status["url"].as_str().unwrap_or(""),
                status["sessions"],
                status["build"].as_str().unwrap_or("unknown"),
                if status["build"] == http::build() {
                    ""
                } else {
                    " · different from this launcher"
                }
            );
        }
        Action::Revoke => {
            control(Control::Revoke)?;
            println!("Browser access revoked");
        }
        Action::Stop => {
            control(Control::Stop)?;
            println!("Plans service stopped");
        }
    }
    Ok(())
}
