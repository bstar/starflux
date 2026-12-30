mod activity;
mod adoption;
mod agent_cli;
mod agent_hooks;
mod agent_mux;
mod agent_state;
mod app_audio;
mod app_desktop;
mod app_view;
mod appearance;
mod applications;
mod automation;
mod backend_snapshot;
#[cfg(test)]
mod blueprint;
mod bridge_handoff;
mod categories;
mod claude_theme;
mod clipboard_image;
mod cold_start;
mod compositor;
mod features;
mod fixture;
mod fold_picker;
mod folders;
mod font_frontend;
mod frontend;
mod frontend_commands;
mod git;
mod graphical;
mod graphics_decode;
mod graphics_delivery;
mod graphics_frontend;
mod graphics_owner;
mod graphics_paint;
mod graphics_placeholders;
mod graphics_planes;
mod graphics_reply;
mod graphics_requests;
mod graphics_resources;
mod graphics_store;
mod graphics_stream;
mod graphics_transfer;
mod host_env;
#[cfg(test)]
mod inline_graphics_tests;
mod keyboard;
mod kitty_selection;
mod latency_trace;
mod layout_snapshots;

mod native_backend;
mod native_links;
mod native_protocol;
#[cfg(target_os = "linux")]
mod native_view;
mod navigation;
mod notifications;
#[cfg(test)]
mod osc8_tests;
mod pane_transfer;
mod panes;
mod pasted_files;
mod plan;
mod plans;
mod plugin_cli;
mod plugin_links;
mod plugin_packages;
mod plugin_panes;
mod plugin_popup;
mod plugin_runner;
mod plugin_store;
mod plugins;
mod port;
mod portfolio_agent;
mod presentation;
mod preview_pins;
mod program_resume;
mod program_status;
mod project;
mod project_state;
mod project_sync;
mod read_query;
mod refresh;
mod remote_video;
mod responsive;
mod runtime;
mod selection;
mod session_catalog;
mod session_import;
mod settings;
mod shelf;
mod snapshot_service;
#[cfg(target_os = "linux")]
mod source_broker;
mod terminal;
mod terminal_history;
mod terminal_links;
mod ui;
mod worktrees;
use anyhow::{Context, Result, ensure};
use clap::Parser;
use runtime::{Config, config_path, root};
use starcore::terminal_graphics::{
    client::{self, Launch},
    protocol::Input,
    session,
};
use std::{
    fs,
    os::unix::net::UnixStream,
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};
#[derive(Parser)]
#[command(
    version,
    about = "star/FLUX — persistent project folders and STAR/PORT sessions in cells or graphics",
    after_help = "Run starflux plans --help for the local browser workspace."
)]
struct Args {
    /// Render text cells directly in the launching terminal
    #[arg(long, conflicts_with = "graphical")]
    cells: bool,
    /// Require the graphical presentation
    #[arg(long, conflicts_with = "cells")]
    graphical: bool,
    /// Named workspace to create or reopen; unnamed launches are independent
    #[arg(long, default_value = "demo")]
    workspace: String,
    /// Identity of this presentation; retained across UI refreshes
    #[arg(long, hide = true)]
    frontend: Option<String>,
    /// Focus an existing terminal by its one-based pane number on launch
    #[arg(long, value_parser = clap::value_parser!(u8).range(1..=32), conflicts_with_all = ["action", "refresh", "stop", "close", "capture", "deliver", "api", "api_stdio"])]
    focus_pane: Option<u8>,
    /// Require a specific generation of the terminal selected by --focus-pane
    #[arg(long, requires = "focus_pane")]
    focus_pane_epoch: Option<String>,
    /// List saved workspace names for reattachment
    #[arg(long)]
    sessions: bool,
    /// List the rolling snapshots of the saved layout as JSON, newest first
    #[arg(long)]
    layouts: bool,
    /// Put back the saved layout from a snapshot named by --layouts, with
    /// every window closed; the layout it replaces is snapshotted first
    #[arg(long, value_name = "NAME")]
    restore_layout: Option<String>,
    #[arg(long, hide = true)]
    default_workspace: bool,
    /// Import the default multiplexer session as an isolated interactive collection
    #[arg(long)]
    import_agent_mux: bool,
    /// Transfer live default multiplexer terminals into STAR/FLUX without restarting them
    #[arg(long)]
    migrate_agent_mux: bool,
    /// Prepare and back up a live multiplexer migration without applying it
    #[arg(long)]
    plan_agent_mux_migration: bool,
    /// Application-wide Kitty/chrome theme (see --themes); defaults to system
    #[arg(long)]
    theme: Option<String>,
    /// Open a persistent session at a local project folder
    #[arg(long,conflicts_with_all=["directory","agent","workspace","folder_context","folder_mcp"])]
    folder: Option<PathBuf>,
    /// Print a fresh, read-only folder map as JSON
    #[arg(long, conflicts_with = "folder_mcp")]
    folder_context: Option<PathBuf>,
    /// Serve the read-only folder_context, project_plan and read_plan tools over stdio
    #[arg(long)]
    folder_mcp: Option<PathBuf>,
    /// Allow a planning chat to submit its draft or a task chat to report progress.
    #[arg(long, hide = true, requires = "folder_mcp")]
    plan_session: Option<String>,
    /// List available shared palettes
    #[arg(long)]
    themes: bool,
    /// Chrome shape for every theme: auto (the theme's own), soft or classic
    #[arg(long)]
    shape: Option<String>,
    /// Attach to a one-use STAR/PORT workspace grant
    #[arg(long,conflicts_with_all=["workspace","directory","agent","folder","api","api_stdio","share_view","folder_context","folder_mcp"])]
    peer: Option<String>,
    /// Offer a saved local workspace on a private IPv4 address through STAR/PORT
    #[arg(long,requires="workspace",conflicts_with_all=["api","api_stdio","folder_context","folder_mcp"])]
    share_view: Option<String>,
    /// Working folder for a local session
    #[arg(long)]
    directory: Option<String>,
    /// Accepted for older scripts; every terminal is native
    #[arg(long)]
    native_terminals: bool,
    /// Optional command to start in an initial terminal (compatibility shortcut)
    #[arg(long)]
    agent: Option<String>,
    /// Report live session state as JSON
    #[arg(long)]
    inspect: bool,
    /// Report structured lifecycle/identity JSON for --pane (1-based)
    #[arg(long)]
    agent_report: Option<String>,
    /// Inspect layered agent health and saved conversation references as JSON
    #[arg(long)]
    agent_status: bool,
    /// Limit --agent-status to one terminal and its saved records (1-based)
    #[arg(long, requires = "agent_status", value_parser = clap::value_parser!(u8).range(1..=32))]
    agent_status_pane: Option<u8>,
    /// Execute one versioned JSON automation request
    #[arg(long, conflicts_with = "api_stdio")]
    api: Option<String>,
    /// Serve versioned JSON Lines automation requests on stdin/stdout
    #[arg(long)]
    api_stdio: bool,
    /// Saved command for the application under development
    #[arg(long)]
    app: Option<String>,
    /// Launch argv after -- inside a named app desktop on this host
    #[arg(long, conflicts_with = "app_list")]
    app_launch: Option<String>,
    /// List windows in a named app desktop on this host
    #[arg(long)]
    app_list: Option<String>,
    /// Working directory for --app-launch
    #[arg(long, requires = "app_launch")]
    app_directory: Option<PathBuf>,
    /// Application executable and arguments for --app-launch
    #[arg(last = true, requires = "app_launch")]
    app_argv: Vec<String>,
    /// star/FLUX executable on the app host (default: starflux)
    #[arg(long)]
    desktop_helper: Option<String>,
    /// Send a workspace action (e.g. terminal:new, terminal:split, git:details)
    #[arg(long)]
    action: Option<String>,
    /// Reload the UI from the latest build while keeping sessions and apps running
    #[arg(long)]
    refresh: bool,
    /// Close the workspace while keeping its sessions running
    #[arg(long)]
    close: bool,
    /// Stop this project’s terminal sessions and app desktops
    #[arg(long)]
    stop: bool,
    /// Copy a regular file to the selected pane and paste its destination
    #[arg(long)]
    deliver: Option<PathBuf>,
    #[arg(long,default_value_t=2,value_parser=clap::value_parser!(u8).range(1..=32))]
    pane: u8,
    /// Read the selected terminal screen as text
    #[arg(long)]
    capture: bool,
    #[arg(long)]
    png: Option<PathBuf>,
}
fn terminal_event(event: &starcore::crossterm::event::Event) -> Option<Input> {
    match event {
        starcore::crossterm::event::Event::FocusLost => Some(Input::Notice {
            message: "window-focus:lost".into(),
        }),
        _ => presentation::event(event),
    }
}

fn saved(name: &str) -> Result<Config> {
    let path = config_path(name)?;
    let path = if path.exists() {
        path
    } else {
        project_state::data_root()?.join(format!("{name}.json"))
    };
    let c: Config = serde_json::from_slice(&fs::read(path)?)?;
    c.validate()?;
    Ok(c)
}
fn serve(name: &str) -> Result<()> {
    let config = saved(name)?;
    session::serve_exclusive(&root()?, name, ui::Workspace::new(config)?)
}
fn socket_active(path: &std::path::Path) -> Result<bool> {
    match UnixStream::connect(path) {
        Ok(stream) => {
            drop(stream);
            Ok(true)
        }
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::NotFound
            ) =>
        {
            Ok(false)
        }
        Err(e) => Err(e.into()),
    }
}
fn auto_workspace() -> String {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    format!("session-{}-{stamp:x}", std::process::id())
}
fn relay(route: &str) -> Result<()> {
    if let Some(id) = route.strip_prefix("peer:") {
        return session::relay(&port::socket(id)?);
    }
    let view = frontend::View::parse(route)?;
    let path = view.ensure()?;
    if std::env::var_os("SSH_CONNECTION").is_none() && std::env::var_os("KITTY_WINDOW_ID").is_some()
    {
        font_frontend::relay(&path)
    } else {
        session::relay(&path)
    }
}
fn prepare_pane_launch(view: &frontend::View, pane: u8, expected: Option<&str>) -> Result<()> {
    ensure!(
        (1..=32).contains(&pane),
        "Pane number must be between 1 and 32"
    );
    let pane = usize::from(pane - 1);
    let config = saved(&view.workspace)?;
    let state = project_state::ProjectState::load(&config)?;
    ensure!(
        state.terminal_ids().contains(&pane) && config.canonical_pane(pane) == pane,
        "Requested pane no longer exists"
    );
    let epoch = state.terminal_epochs.get(&pane).map(String::as_str);
    ensure!(
        expected.is_none() || expected == epoch,
        "Requested pane generation changed"
    );
    view.ensure()?;
    let epoch = epoch.unwrap_or("");
    frontend::action(
        view,
        &format!("launch-pane:{}:{pane}:{epoch}", view.workspace),
    )
}

fn main() -> Result<()> {
    unsafe { font_frontend::initialize_starport_font() };
    refresh::finish(run())
}
fn run() -> Result<()> {
    runtime::initialize_environment()?;
    let raw: Vec<String> = std::env::args().collect();
    if raw.get(1).is_some_and(|arg| arg == "--agent-session-hook") {
        use std::os::unix::process::CommandExt;
        let options = &raw[2..];
        let print_config = options
            .iter()
            .take_while(|arg| *arg != "--")
            .any(|arg| arg == "--print-config");
        let mut hook = crate::host_env::command("python3");
        hook.arg("-c")
            .arg(include_str!("../scripts/agent-session-hook.py"));
        if !print_config {
            hook.arg("--starflux").arg(crate::plugin_panes::launcher()?);
        }
        return Err(hook.args(options).exec())
            .context("Could not run the STAR/FLUX provider hook with python3");
    }
    if raw.get(1).is_some_and(|arg| arg == "plans") {
        return plans::run(&raw[1..]);
    }
    if raw.get(1).is_some_and(|arg| arg == "--plans-agent") {
        ensure!(raw.len() == 3, "Expected a plan launch identity");
        return plans::worker(&raw[2]);
    }
    if raw.get(1).is_some_and(|arg| arg == "manage") {
        anyhow::bail!("Project teams have retired. Open a project folder with --folder PATH.");
    }
    if raw.get(1).is_some_and(|arg| arg == "agent") {
        let outcome = agent_cli::run(&raw[2..])?;
        use std::io::Write;
        std::io::stdout().flush()?;
        std::process::exit(outcome.code());
    }
    if raw.get(1).is_some_and(|arg| arg == "plugin") {
        return plugin_cli::run(&raw[2..]);
    }
    if raw.get(1).is_some_and(|arg| arg == "--migrate-terminals") {
        // Move idle terminals off the retired tmux backend; see docs/native-sources.md.
        let dry_run = raw[2..].iter().any(|arg| arg == "--dry-run");
        println!(
            "{}",
            serde_json::to_string_pretty(&native_backend::migrate_all(dry_run)?)?
        );
        return Ok(());
    }
    if raw
        .get(1)
        .is_some_and(|arg| arg == "--receive-clipboard-image")
    {
        ensure!(
            raw.len() == 3,
            "Expected the clipboard image's file extension"
        );
        return clipboard_image::receive(&raw[2]);
    }
    if raw.get(1).is_some_and(|arg| arg == "--prepare-pane-launch") {
        ensure!(
            (5..=6).contains(&raw.len()),
            "Expected workspace, frontend, pane number and optional generation"
        );
        let view = frontend::View::new(&raw[2], Some(&raw[3]))?;
        return prepare_pane_launch(&view, raw[4].parse()?, raw.get(5).map(String::as_str));
    }
    if raw.get(1).is_some_and(|s| s == "--plugin-popup-worker") {
        return plugin_popup::worker(
            raw.get(2).context("Missing popup store")?,
            raw.get(3).context("Missing popup id")?,
        );
    }
    if raw.get(1).is_some_and(|s| s == "--plugin-pane") {
        return plugin_panes::worker(
            raw.get(2).context("Missing plugin pane store")?,
            raw.get(3).context("Missing plugin pane identity")?,
        );
    }
    if raw.get(1).is_some_and(|s| s == "--plugin-service") {
        return plugin_runner::service(raw.get(2).context("Missing plugin store")?);
    }
    if raw.get(1).is_some_and(|s| s == "--plugin-job") {
        return plugin_runner::worker(
            raw.get(2).context("Missing plugin store")?,
            raw.get(3).context("Missing plugin job")?,
        );
    }
    #[cfg(target_os = "linux")]
    if raw
        .get(1)
        .is_some_and(|s| s == "--native-source-supervisor")
    {
        std::process::exit(source_broker::supervision::run(&raw[2..])?);
    }
    #[cfg(target_os = "linux")]
    if raw.get(1).is_some_and(|s| s == "--native-source-service") {
        anyhow::ensure!(raw.len() == 3, "Expected native source data namespace");
        return source_broker::service::run(std::path::Path::new(&raw[2]), || {
            if let Err(error) = layout_snapshots::take("shutdown") {
                tracing::warn!("Could not snapshot the layout at shutdown: {error:#}");
            }
        });
    }
    #[cfg(target_os = "linux")]
    if raw
        .get(1)
        .is_some_and(|s| s == "--native-source-stdio" || s == "--native-source-attach")
    {
        anyhow::ensure!(
            raw.len() == 3 || raw.len() == 4,
            "Expected native source data namespace and optional owner"
        );
        let owner = if raw[1] == "--native-source-attach" {
            Some(serde_json::from_str::<source_broker::service::Identity>(
                raw.get(3).context("Missing native source owner")?,
            )?)
        } else {
            anyhow::ensure!(raw.len() == 3, "Unexpected native source arguments");
            None
        };
        return source_broker::service::stdio(
            std::path::Path::new(&raw[2]),
            std::path::Path::new("/proc/self/exe"),
            owner.as_ref(),
        );
    }
    #[cfg(target_os = "linux")]
    if raw.get(1).is_some_and(|s| s == "--native-source-discover") {
        anyhow::ensure!(raw.len() == 3, "Expected native source data namespace");
        let handle = source_broker::service::ensure(
            std::path::Path::new(&raw[2]),
            std::path::Path::new("/proc/self/exe"),
        )?;
        println!("{}", serde_json::to_string(&handle.owner)?);
        return Ok(());
    }
    if raw.get(1).is_some_and(|s| s == "--native-pane-rpc") {
        return native_backend::run_rpc();
    }
    if raw.get(1).is_some_and(|s| s == "--native-pane-query") {
        return native_backend::run_query(raw.get(2).context("Missing native query")?);
    }
    if raw.get(1).is_some_and(|s| s == "--read-query-worker") {
        return read_query::run();
    }
    if raw.get(1).is_some_and(|s| s == "--snapshot-worker") {
        return snapshot_service::run(
            raw.get(2).context("Missing snapshot runtime")?,
            raw.get(3).context("Missing snapshot namespace")?,
        );
    }
    if raw.get(1).is_some_and(|s| s == "--validate-pty-plan") {
        return adoption::validate_plan(raw.get(2).context("Missing migration plan")?);
    }
    if raw.get(1).is_some_and(|s| s == "--native-pty-import") {
        return adoption::receive(
            raw.get(2).context("Missing migration plan")?,
            raw.get(3).context("Missing handoff socket")?,
            raw.get(4).context("Missing handoff token")?,
        );
    }
    if raw
        .get(1)
        .is_some_and(|s| s == "--graphical-terminal-client")
    {
        let _font_output = font_frontend::LocalOutput::start()?;
        let proxy = font_frontend::Proxy::new(std::path::Path::new(
            raw.get(2).context("Missing terminal socket")?,
        ))?;
        return client::run_terminal_socket_with_events(&proxy.path, terminal_event);
    }
    if raw.get(1).is_some_and(|s| {
        // Panes launched by earlier builds saved the flag under the program's name.
        s == "--agent-mux-view"
            || agent_mux::program().is_some_and(|program| *s == format!("--{program}-view"))
    }) {
        return agent_mux::viewer(
            raw.get(2).context("Missing multiplexer session")?,
            raw.get(3).context("Missing multiplexer pane")?,
        );
    }
    if raw.get(1).is_some_and(|s| s == "--wait-ui-refresh") {
        return refresh::wait(raw.get(2).context("Missing refresh workspace")?);
    }
    if raw.get(1).is_some_and(|s| s == "--system-applications") {
        println!("{}", serde_json::to_string(&applications::installed()?)?);
        return Ok(());
    }
    if raw
        .get(1)
        .is_some_and(|s| s == "--launch-system-application")
    {
        return applications::launch(raw.get(2).context("Missing application ID")?);
    }
    if let Some(mode) = raw.get(1).filter(|s| {
        matches!(
            s.as_str(),
            "--desktop-audio-worker" | "--desktop-audio-relay"
        )
    }) {
        app_audio::environment();
        return app_audio::internal(
            mode,
            raw.get(2).context("Missing desktop session")?,
            raw.get(3).context("Missing desktop owner")?.parse()?,
        );
    }
    if let Some(mode) = raw.get(1).filter(|s| {
        matches!(
            s.as_str(),
            "--desktop-worker" | "--desktop-relay" | "--desktop-stop"
        )
    }) {
        return app_desktop::internal(mode, raw.get(2).context("Missing desktop session")?);
    }
    if raw.get(1).is_some_and(|s| s == "--serve-view") {
        let workspace = raw.get(2).context("Missing workspace")?;
        let id = raw.get(3).context("Missing frontend identity")?;
        return session::serve_exclusive(
            &root()?,
            id,
            ui::Workspace::new_view(saved(workspace)?, id.clone())?,
        );
    }
    if raw.get(1).is_some_and(|s| s == "--fixture") {
        return fixture::run(raw.get(2).context("Missing workspace")?);
    }
    if raw
        .get(1)
        .is_some_and(|s| s == "--serve" || s == "--graphical-relay")
    {
        let name = raw.get(2).context("Missing workspace")?;
        return if raw[1] == "--serve" {
            serve(name)
        } else {
            relay(name)
        };
    }
    if raw.get(1).is_some_and(|s| s == "--automation-worker") {
        return automation::worker();
    }
    let mut a = Args::parse();
    if let Some(path) = &a.folder_context {
        println!(
            "{}",
            serde_json::to_string_pretty(&folders::discover(path)?)?
        );
        return Ok(());
    }
    if let Some(path) = &a.folder_mcp {
        return folders::serve(path, a.plan_session.as_deref());
    }
    if a.api.is_some() || a.api_stdio {
        return automation::run(a.api.as_deref());
    }
    let mode = if a.cells {
        presentation::Mode::Cells
    } else if a.graphical {
        presentation::Mode::Graphical
    } else {
        presentation::Mode::Auto
    };
    if a.migrate_agent_mux || a.plan_agent_mux_migration {
        return adoption::migrate(a.plan_agent_mux_migration);
    }
    if a.default_workspace {
        println!(
            "{}",
            session_catalog::default_project()?.unwrap_or_else(|| "demo".into())
        );
        return Ok(());
    }
    if let Some(ip) = &a.share_view {
        return port::share(&a.workspace, ip);
    }
    if let Some(id) = &a.peer {
        port::socket(id)?;
        return presentation::run(
            Launch {
                executable: std::env::current_exe()?.to_string_lossy().into_owned(),
                host: None,
                ssh_config: None,
                session: format!("peer:{id}"),
                directory: None,
                attach_only: true,
                play: None,
            },
            mode,
        );
    }
    if let Some(name) = a.app_launch.as_ref().or(a.app_list.as_ref()) {
        let launch = if a.app_launch.is_some() {
            ensure!(!a.app_argv.is_empty(), "Provide an application after --");
            Some(crate::project::Launch {
                name: a.app_argv[0].clone(),
                command: shell_words::join(&a.app_argv),
                directory: a.app_directory.unwrap_or(std::env::current_dir()?),
            })
        } else {
            None
        };
        println!(
            "{}",
            serde_json::to_string_pretty(&app_desktop::launch_local(name, launch)?)?
        );
        return Ok(());
    }
    if a.import_agent_mux {
        agent_mux::import("default")?;
        return Ok(());
    }
    if a.themes {
        println!("system\tFollow the desktop palette (Kanagawa fallback)");
        for builtin in appearance::builtins() {
            let theme = appearance::Appearance::load(builtin.id)?;
            println!("{}\t{}", builtin.id, theme.name);
        }
        return Ok(());
    }
    if let Some(shape) = &a.shape {
        settings::Settings::set_shape(shape)?;
        println!("Saved chrome shape '{shape}'. Every open view applies it.");
        return Ok(());
    }
    if let Some(theme) = &a.theme {
        settings::Settings::set_theme(theme)?;
        println!(
            "Saved application theme '{}'. All controllers apply it without restarting agents.",
            theme
        );
        return Ok(());
    }
    if a.layouts {
        println!(
            "{}",
            serde_json::to_string_pretty(&layout_snapshots::list()?)?
        );
        return Ok(());
    }
    if let Some(name) = &a.restore_layout {
        let before = layout_snapshots::restore(name)?;
        println!("Restored the layout from {name}.");
        if let Some(before) = before {
            println!("The layout it replaced was saved as {before}.");
        }
        return Ok(());
    }
    if a.sessions {
        let projects = session_catalog::projects();
        let folders = folders::catalog(&projects);
        for config in &projects {
            if folders.owner(&config.workspace) == config.workspace {
                println!("{}", config.workspace);
            }
        }
        return Ok(());
    }
    let mut explicit_workspace = raw
        .iter()
        .any(|s| s == "--workspace" || s.starts_with("--workspace="));
    let management = a.inspect
        || a.agent_status
        || a.agent_report.is_some()
        || a.close
        || a.stop
        || a.refresh
        || a.capture
        || a.deliver.is_some()
        || a.action.is_some();
    if !explicit_workspace
        && !management
        && a.agent.is_none()
        && a.app.is_none()
        && a.folder.is_none()
    {
        a.folder = a.directory.take().map(PathBuf::from);
    }
    if let Some(path) = &a.folder {
        ensure!(!management, "Use --workspace for session management");
        let canonical = path.canonicalize()?;
        let projects = session_catalog::projects();
        let saved_folder = folders::containing(&projects, &canonical).cloned();
        let base = match saved_folder {
            Some(c) => c,
            None => match session_catalog::default_project()? {
                Some(id) => saved(&id)?,
                None => serde_json::from_value(
                    serde_json::json!({"workspace":"discovery","executable":"starflux"}),
                )?,
            },
        };
        a.workspace = folders::open(&base, path)?.workspace;
        explicit_workspace = true;
    }
    if !explicit_workspace && !management {
        let default = if a.directory.is_none() && a.agent.is_none() && a.app.is_none() {
            session_catalog::default_project()?.or_else(|| {
                folders::containing(&session_catalog::projects(), &std::env::current_dir().ok()?)
                    .map(|f| f.workspace.clone())
            })
        } else {
            None
        };
        if let Some(project) = default {
            a.workspace = project;
            explicit_workspace = true;
        } else {
            a.workspace = auto_workspace();
        }
    }
    if !management {
        adoption::wait(&a.workspace)?;
        if a.frontend.is_none() {
            a.frontend = adoption::resumed_frontend(&a.workspace);
        }
    }
    let mut config = Config {
        workspace: a.workspace.clone(),
        label: None,
        collection: None,
        agent_mux: None,
        adopted: Default::default(),
        native_terminals: a.native_terminals,
        theme: a.theme.clone().unwrap_or_else(appearance::default_theme),
        host: None,
        ssh_config: None,
        directory: a.directory,
        agent: a.agent,
        executable: crate::plugin_panes::launcher()?
            .to_string_lossy()
            .into_owned(),
        project_host: true,
        desktop_helper: a
            .desktop_helper
            .clone()
            .unwrap_or_else(runtime::default_desktop_helper),
    };
    config.validate()?;
    if a.focus_pane.is_some() {
        saved(&a.workspace).context("--focus-pane requires an existing workspace")?;
    }
    let path = config_path(&a.workspace)?;
    if management {
        config = saved(&a.workspace)?;
    }
    if let Some(report) = a.agent_report {
        ensure!(report.len() <= 65536, "Agent report exceeds 64 KiB");
        let record = agent_state::publish(
            &config,
            usize::from(a.pane - 1),
            serde_json::from_str(&report)?,
        )?;
        println!("{}", serde_json::to_string(&record)?);
        return Ok(());
    }
    if a.agent_status {
        let state = project_state::ProjectState::load(&config)?;
        let selected = a.agent_status_pane.map(|pane| usize::from(pane - 1));
        let panes = state
            .terminal_ids()
            .into_iter()
            .filter(|pane| selected.is_none_or(|selected| *pane == selected))
            .map(|pane| {
                let mut health = config.call(pane, &config.request(pane, "inspect")).unwrap_or_else(|error| {
                    serde_json::json!({"state":"disconnected","error":format!("{error:#}")})
                });
                agent_state::enrich(&config, pane, &mut health);
                serde_json::json!({
                    "pane": pane + 1,
                    "epoch": state.terminal_epochs.get(&pane),
                    "status": health,
                })
            })
            .collect::<Vec<_>>();
        let mut records = agent_state::records(&config)?;
        if let Some(pane) = selected {
            records.retain(|record| record.pane == pane);
        }
        println!(
            "{}",
            serde_json::to_string_pretty(
                &serde_json::json!({"workspace":config.workspace,"panes":panes,"records":records})
            )?
        );
        return Ok(());
    }
    if let Some(action) = a
        .action
        .as_deref()
        .or(if a.refresh { Some("ui:refresh") } else { None })
    {
        let views = frontend::active(&a.workspace)?;
        ensure!(
            !views.is_empty(),
            "Workspace is not running; open it before sending actions"
        );
        for view in views
            .iter()
            .filter(|v| a.frontend.as_ref().is_none_or(|id| id == &v.id))
        {
            frontend::action(view, action)?;
            // Model-changing commands execute once; other views observe shared state.
            if !matches!(action, "ui:refresh" | "view:apps" | "view:terminals") {
                break;
            }
        }
        return Ok(());
    }
    if a.inspect {
        let views = frontend::active(&a.workspace)?;
        let snapshot = root()?.join(format!(
            "{}.state.json",
            a.frontend
                .as_deref()
                .or_else(|| views.first().map(|v| v.id.as_str()))
                .unwrap_or(&a.workspace)
        ));
        let mut data: serde_json::Value = if snapshot.exists() {
            serde_json::from_slice(&fs::read(snapshot)?)?
        } else {
            serde_json::json!({})
        };
        if let Some(id) = data["active_project"]
            .as_str()
            .filter(|id| *id != config.workspace)
        {
            config = saved(id)?;
        }
        let health: Vec<_> = (0..2)
            .map(|i| {
                config
                    .call(i, &config.request(i, "inspect"))
                    .unwrap_or_else(|e| serde_json::json!({"error":e.to_string()}))
            })
            .collect();
        data["panes"] = serde_json::json!(health);
        data["controller_running"] = serde_json::json!(!views.is_empty());
        data["frontends"] = serde_json::json!(
            views
                .iter()
                .map(|v| frontend::snapshot(v)
                    .unwrap_or_else(|_| serde_json::json!({"frontend":v.id})))
                .collect::<Vec<_>>()
        );
        println!("{}", serde_json::to_string_pretty(&data)?);
        return Ok(());
    }
    if a.capture {
        let req = config.request((a.pane - 1) as usize, "capture");
        let out = config
            .command((a.pane - 1) as usize, &req, false)
            .output()?;
        ensure!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        print!("{}", String::from_utf8_lossy(&out.stdout));
        return Ok(());
    }
    if a.close || a.stop {
        for view in frontend::active(&a.workspace)? {
            if a.frontend.as_ref().is_some_and(|id| id != &view.id) {
                continue;
            }
            let socket = session::socket_path(&root()?, &view.id)?;
            fs::write(root()?.join(format!("{}.close", view.id)), b"close")?;
            let start = Instant::now();
            while socket_active(&socket)? {
                ensure!(
                    start.elapsed() < Duration::from_secs(10),
                    "Frontend did not close within ten seconds"
                );
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        if a.stop {
            let state = project_state::ProjectState::load(&config)?;
            for i in state
                .agent_ids()
                .into_iter()
                .chain(state.terminals.iter().copied())
            {
                config.call(i, &config.request(i, "stop"))?;
            }
            for target in &state.app_targets {
                let mut app_config = config.clone();
                app_config.host = target.host.clone();
                app_config.desktop_helper = target.helper.clone();
                app_desktop::stop(&app_config)?;
            }
            // A saved project can be open as a child of a folder without
            // having a standalone controller in the current runtime.
            let data = project_state::data_root()?;
            for file in std::iter::once(path).chain(
                [
                    "json",
                    "layout.json",
                    "model.json",
                    "folder.json",
                    "context.json",
                ]
                .map(|suffix| data.join(format!("{}.{suffix}", config.workspace))),
            ) {
                match fs::remove_file(file) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e.into()),
                }
            }
            project_state::catalog_changed()?;
        }
        return Ok(());
    }
    if let Some(file) = a.deliver {
        let pane = (a.pane - 1) as usize;
        let result = config.upload(pane, &file, |_, _| true)?;
        let remote = result["path"].as_str().context("Missing destination")?;
        config.paste(pane, &shell_words::quote(remote))?;
        println!(
            "Copied and pasted into pane {} without submitting: {remote}",
            a.pane
        );
        return Ok(());
    }
    if !path.exists()
        && project_state::data_root()?
            .join(format!("{}.json", a.workspace))
            .exists()
    {
        let existing = saved(&a.workspace)?;
        starcore::fs::write_private(&path, &serde_json::to_vec_pretty(&existing)?)?;
    }
    // Compare saved launch paths by location, so the same folder may be
    // reopened via a relative path or a symlink.
    if let Some(directory) = &config.directory {
        let folder = std::fs::canonicalize(directory).context("Choose an existing folder")?;
        ensure!(folder.is_dir(), "Choose a folder");
        config.directory = Some(folder.to_str().context("Folder path must be UTF-8")?.into());
    }
    if path.exists() {
        let existing = saved(&a.workspace)?;
        ensure!(
            !(config.host.is_some() && config.host != existing.host
                || config.agent.is_some() && config.agent != existing.agent
                || config
                    .directory
                    .as_deref()
                    .is_some_and(|dir| !folders::same_directory(
                        &existing,
                        std::path::Path::new(dir)
                    ))
                || config.ssh_config.is_some() && config.ssh_config != existing.ssh_config),
            "Workspace already has a different launch configuration; choose another --workspace or explicitly --stop the existing one first"
        );
        config = existing;
    } else if config.directory.is_some() {
        folders::register(&config)?;
    } else {
        // A plain launch has no consent to register and scan a whole
        // directory tree (often $HOME). It cannot claim a child directory.
        config.directory = Some(std::env::current_dir()?.display().to_string());
        folders::require_owner(&config)?;
        starcore::fs::write_private(&path, &serde_json::to_vec_pretty(&config)?)?;
    }
    if a.native_terminals {
        config.native_terminals = true;
    }
    if let Some(helper) = &a.desktop_helper {
        config.desktop_helper = helper.clone();
    }
    if let Some(command) = &a.app {
        let mut state = project_state::ProjectState::load(&config)?;
        state.app_command = command.clone();
        state.save(&config)?;
    }
    if a.desktop_helper.is_some() {
        starcore::fs::write_private(&path, &serde_json::to_vec_pretty(&config)?)?;
    }
    if let Some(path) = a.png {
        let mut ui = ui::Workspace::new(config)?;
        let scene = session::Controller::scene(&mut ui, Default::default());
        starcore::terminal_graphics::renderer::render_reference(&scene)?.save(path)?;
        return Ok(());
    }
    if mode != presentation::Mode::Cells {
        let mut handoff = bridge_handoff::Handoff::acquire()?;
        if handoff.is_some() {
            font_frontend::select_terminal_client()?;
        }
        if let Some(bridge) = starcore::terminal_graphics::terminal_bridge::probe()? {
            if let Some(handoff) = &mut handoff {
                handoff.attached();
            }
            let view = frontend::View::new(&config.workspace, a.frontend.as_deref())?;
            if let Some(pane) = a.focus_pane {
                prepare_pane_launch(&view, pane, a.focus_pane_epoch.as_deref())?;
            }
            refresh::register_local(&config.workspace, &view.id, mode)?;
            let socket = view.ensure()?;
            if mode == presentation::Mode::Graphical {
                frontend::action(&view, "presentation:require-graphical")?;
            }
            return bridge.relay_with_presentation(&socket, None, mode.cells());
        }
    }
    if unsafe { libc::isatty(0) } == 0 {
        ensure!(
            mode != presentation::Mode::Cells,
            "Cells mode requires an interactive terminal"
        );
        let mut c =
            Command::new(std::env::var("STARFLUX_KITTY").unwrap_or_else(|_| "kitty".into()));
        c.args([
            "--title",
            "star/FLUX",
            "-o",
            "initial_window_width=1400",
            "-o",
            "initial_window_height=900",
            "-o",
            "background=#101620",
        ]);
        c.arg(std::env::current_exe()?).args(&raw[1..]);
        if !explicit_workspace {
            c.args(["--workspace", &a.workspace]);
        }
        c.spawn()?;
        return Ok(());
    }
    let view = frontend::View::new(&config.workspace, a.frontend.as_deref())?;
    if let Some(pane) = a.focus_pane {
        prepare_pane_launch(&view, pane, a.focus_pane_epoch.as_deref())?;
    }
    refresh::register_local(&config.workspace, &view.id, mode)?;
    presentation::run(
        Launch {
            executable: crate::plugin_panes::launcher()?
                .to_string_lossy()
                .into_owned(),
            host: None,
            ssh_config: None,
            session: view.route(),
            directory: None,
            attach_only: false,
            play: None,
        },
        mode,
    )
}

#[cfg(test)]
mod workspace_tests {
    use super::*;
    #[test]
    fn frontend_ids_are_independent_of_the_shared_workspace() {
        let first = frontend::View::new("shared", None).unwrap();
        let second = frontend::View::new("shared", None).unwrap();
        assert_ne!(first.id, second.id);
        assert_eq!(first.workspace, second.workspace);
        assert_eq!(
            frontend::View::new("shared", Some(&first.id)).unwrap().id,
            first.id
        );
        assert!(frontend::View::new("shared", Some("../outside")).is_err());
    }
    #[test]
    fn generated_workspace_names_fit_the_runtime_contract() {
        let name = auto_workspace();
        let config = Config {
            workspace: name,
            label: None,
            collection: None,
            agent_mux: None,
            adopted: Default::default(),
            native_terminals: false,
            theme: appearance::default_theme(),
            host: None,
            ssh_config: None,
            directory: None,
            agent: None,
            executable: String::new(),
            project_host: true,
            desktop_helper: runtime::default_desktop_helper(),
        };
        config.validate().unwrap();
    }
}
