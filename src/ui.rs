#[path = "attention_ui.rs"]
mod attention_ui;
#[path = "category_ui.rs"]
mod category_ui;
#[path = "cells.rs"]
mod cells;
#[path = "compact_ui.rs"]
mod compact_ui;
#[path = "focus_ui.rs"]
mod focus_ui;
#[path = "font_ui.rs"]
mod font_ui;
#[path = "frontend_ui.rs"]
mod frontend_ui;
#[path = "keyboard_ui.rs"]
mod keyboard_ui;
#[path = "machine_ui.rs"]
mod machine_ui;
#[path = "pane_ui.rs"]
mod pane_ui;
#[path = "plugin_popup_ui.rs"]
mod plugin_popup_ui;
#[path = "plugin_ui.rs"]
mod plugin_ui;
#[path = "pointer_ui.rs"]
mod pointer_ui;
#[path = "session_ui.rs"]
mod session_ui;
#[path = "terminal_link_ui.rs"]
mod terminal_link_ui;
#[path = "worktree_ui.rs"]
mod worktree_ui;
use crate::{
    app_desktop::{Client as AppClient, Request as AppRequest},
    compositor::{Desktop, DesktopCommand, DesktopEvent, Input as DesktopInput, WindowInfo},
    project::{Launch, Settings, WindowLayout},
    project_state::{self, AppTarget, ProjectState, Space},
    runtime::{Config, root},
};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use crossbeam_channel::{Receiver, Sender, bounded};
use serde_json::{Value, json};
use starcore::{
    content_view::ContentView,
    input::TextInput,
    native_surface::{HitRegion, PixelRect},
    terminal_graphics::{
        embedded_input::{EmbeddedKind, KeyPhase},
        live_canvas::{Frame, LiveFrames, PixelFormat, Update},
        protocol::{Component, Input, Rect, Scene, ServerMessage, Viewport},
        session::Controller,
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
#[derive(Debug)]
enum Event {
    MachineSwitch(
        Instant,
        String,
        crate::refresh::MachineSwitch,
        std::result::Result<(), String>,
    ),
    AgentMuxIdentity(Instant, String, std::result::Result<Value, String>),
    Plugins(Instant, String, std::result::Result<Value, String>),
    MachineChecked(
        crate::machines::Machine,
        Instant,
        std::result::Result<Value, String>,
    ),
    MachineAgents(
        Instant,
        usize,
        usize,
        bool,
        Option<machine_ui::AgentScope>,
        std::result::Result<Value, String>,
    ),
    Worktrees(
        Box<Config>,
        Instant,
        std::result::Result<crate::worktrees::Catalog, String>,
        Option<String>,
        Option<Value>,
    ),
    WorktreeOpened(String, Instant, std::result::Result<Box<Config>, String>),
    WorktreeRemoved(Instant, std::result::Result<Value, String>),
    SessionEntries(
        Instant,
        std::result::Result<Vec<crate::session_catalog::Entry>, String>,
    ),
    SessionImported(Instant, std::result::Result<Box<Config>, String>),
    SessionDeleted(std::result::Result<(), String>),
    Ready(Box<Config>, usize),
    PluginPaneOpened(
        u64,
        Box<std::result::Result<crate::plugin_panes::Record, String>>,
    ),
    EnsureFailed(String, usize, String, Arc<AtomicBool>),
    Recovered(Box<Config>, usize),
    Terminated(Box<Config>, usize, Option<String>),
    TerminalHistory(
        String,
        usize,
        Option<String>,
        u64,
        std::result::Result<(Vec<u8>, &'static str), String>,
    ),
    SavedScreen(
        String,
        usize,
        Option<String>,
        u64,
        std::result::Result<crate::cold_start::Screen, String>,
    ),
    Applications(
        String,
        Instant,
        std::result::Result<Vec<crate::applications::Application>, String>,
    ),
    Git(String, Box<crate::git::Status>),
    Activity(
        BTreeMap<String, crate::activity::Activity>,
        crate::notifications::Scan,
    ),
    AttentionInbox(
        Instant,
        std::result::Result<crate::notifications::Inbox, String>,
    ),
    AttentionUpdated(std::result::Result<Value, String>),
    Selected(u64, String),
    Health(String, usize, Value, Arc<AtomicBool>),
    Portfolio(String, crate::portfolio_activity::Views),
    Preview(String),
    Status(String),
    Delivered(String, usize, String),
    AppDelivered(String, u64, String),
    Error(String),
    TransferFailed(String),
}
const AUDIO_SESSION: u64 = 0x535441524d5558;
struct AudioRoute {
    key: String,
    epoch: u64,
    source: crate::app_audio::Source,
    playback: crate::app_audio::Playback,
    sent: u64,
    credits: u64,
}
struct AppHost {
    config: Config,
    client: AppClient,
    windows: Vec<WindowInfo>,
    layout: Vec<WindowLayout>,
    selected: Option<u64>,
    focus_known: bool,
}
#[derive(Clone)]
enum Prompt {
    WorkerNetwork(Box<crate::portfolio_agent::WorkerNetwork>),
    WorkerNix(Box<crate::portfolio_agent::NixReview>),
    Preview(Option<Box<crate::portfolio_activity::Request>>),
    Category(Option<String>, u64, Option<String>),
    LinkPlugin(String),
    PluginLink,
    InstallPlugin(String),
    UpdatePlugin(String, String, String),
    UninstallPlugin(String, String),
    AttentionSearch,
    NotificationRetention(crate::notifications::Settings),
    Machine(Option<crate::machines::Machine>),
    MachineProject(crate::machines::Machine),
    CreateWorktree(Config),
    RemoveWorktree(Config, Value),
    Sessions(bool),
    NewSession,
    RenameSession(String, String),
    DeleteSession(String),
    Deliver,
    Launch,
    Project,
    RunCommand,
    RenameProject(String),
    ProjectLocation(Box<Config>),
    RenameTab(usize),
    RenameAgent(usize),
    RecoverTerminal(String, usize, Option<String>),
    TerminateTerminal(String, usize, Option<String>, (u32, u64, uuid::Uuid)),
}
struct Catalog {
    source: String,
    changed: Instant,
    requested: bool,
    apps: Vec<crate::applications::Application>,
    query: TextInput,
    selected: usize,
    offset: usize,
    focused: bool,
    visible: bool,
    status: String,
}
impl Catalog {
    fn matches(&self) -> Vec<usize> {
        self.apps
            .iter()
            .enumerate()
            .filter(|(_, a)| a.matches(self.query.text()))
            .map(|(i, _)| i)
            .collect()
    }
}
struct Modal {
    kind: Prompt,
    catalog: Option<Catalog>,
    fields: Vec<(String, TextInput)>,
    selected: usize,
    error: String,
    sessions: Option<session_ui::Picker>,
}
struct ProjectDrag {
    id: String,
    start: [u32; 2],
    gap: Option<usize>,
    moved: bool,
    scrolled_at: Instant,
}
/// Linear travel is kept separately from easing so reversing a slide
/// retraces the same path, even on a slow frontend.
#[derive(Clone, Copy)]
struct SidebarSlide {
    started: Instant,
    from: f64,
}
impl SidebarSlide {
    fn travel(self, now: Instant, hidden: bool) -> f64 {
        let elapsed = now.duration_since(self.started).as_secs_f64() / 0.180;
        (self.from + if hidden { -elapsed } else { elapsed }).clamp(0., 1.)
    }
    fn progress(self, now: Instant, hidden: bool) -> Option<f64> {
        let x = self.travel(now, hidden);
        if (hidden && x == 0.) || (!hidden && x == 1.) {
            None
        } else {
            Some(x * x * (3. - 2. * x))
        }
    }
}

pub struct Workspace {
    attention_query: crate::notifications::Query,
    attention_items: Vec<crate::notifications::Item>,
    attention_total: usize,
    attention_token: Option<Instant>,
    attention_loading: bool,
    notification_focused: bool,
    notification_focus: crate::notifications::FocusWriter,
    panel_focus: Option<focus_ui::Panel>,
    panel_keys: BTreeSet<String>,
    screen_writer: crate::cold_start::Writer,
    notification_started_ms: u64,
    notification_error: Option<String>,
    notification_settings: Option<crate::notifications::Settings>,
    category_menu_revision: u64,
    category_cursor: usize,
    category_catalog: crate::categories::Catalog,
    category_projects: Vec<Config>,
    orchestrators: BTreeMap<String, Config>,
    popup: Option<plugin_popup_ui::Popup>,
    plugin_token: Option<Instant>,
    plugin_data: Value,
    plugin_generation: u64,
    plugin_view: String,
    terminal_link: Option<terminal_link_ui::Target>,
    terminal_link_choices: Vec<terminal_link_ui::Target>,
    link_pointer_capture: bool,
    /// Ctrl is held: terminal links are underlined to show what Ctrl+click opens.
    link_hint: bool,
    machine_profile: Option<crate::machines::Machine>,
    machine_checks: BTreeMap<String, Value>,
    machine_agents_token: Option<Instant>,
    machine_switch_token: Option<Instant>,
    local_return_available: bool,
    /// Machines saved on the presenting computer, announced by a remote view.
    local_machines: Vec<machine_ui::LocalMachine>,
    machine_pending: BTreeMap<String, Instant>,
    worktree_token: Option<Instant>,
    worktree_catalog: Option<(Config, crate::worktrees::Catalog)>,
    attention_seen: BTreeSet<String>,
    attention_unread: usize,
    keyboard: crate::keyboard::Keyboard,
    /// Text typed after `/` in the shortcut help; `None` when not filtering.
    help_filter: Option<String>,
    cells: bool,
    require_graphical: bool,
    cell_ui: cells::Ui,
    sidebar_hidden: bool,
    sidebar_preferred: Option<u16>,
    sidebar_slide: Option<SidebarSlide>,
    controller_id: String,
    config: Config,
    state: ProjectState,
    projects: Vec<Config>,
    project_offset: usize,
    project_scroll_drag: Option<(PixelRect, u16, u16)>,
    native_pointers: bool,
    project_page_size: usize,
    /// The list height and row count the sidebar was last laid out for.
    project_view: (u16, usize),
    sort_hover: bool,
    sort_mode_hover: bool,
    project_hover: Option<String>,
    project_drag: Option<ProjectDrag>,
    navigation: crate::navigation::Navigation,
    navigation_scope: String,
    navigation_saved_at: Instant,
    states: BTreeMap<String, ProjectState>,
    workspace_id: String,
    shared_synced_at: Instant,
    catalog_stamp: Option<std::time::SystemTime>,
    appearance: crate::appearance::Appearance,
    scroll_speeds: crate::settings::ScrollSpeeds,
    typography: Option<crate::terminal::FontMetrics>,
    chrome_hits: Vec<HitRegion>,
    window_header: bool,
    graphical_cache: crate::graphical::Cache,
    desktop: Option<Desktop>,
    /// A Ctrl+V that pasted a clipboard image is held: its repeats and
    /// release are not forwarded.
    clipboard_key_held: bool,
    terminals: BTreeMap<(String, usize), crate::terminal::Terminal>,
    frames: LiveFrames,
    rx: Receiver<Event>,
    tx: Sender<Event>,
    health: BTreeMap<(String, usize), Value>,
    agent_mux_identity_request: Option<Instant>,
    registered: BTreeSet<(String, usize)>,
    session_monitors: BTreeMap<(String, usize), Arc<AtomicBool>>,
    session_capture: BTreeMap<(String, usize), Arc<AtomicBool>>,
    session_sources: BTreeMap<(String, usize), String>,
    session_epochs: BTreeMap<(String, usize), Option<String>>,
    launched: BTreeMap<(String, usize), Instant>,
    windows: Vec<WindowInfo>,
    app_hosts: BTreeMap<String, AppHost>,
    app_view_available: bool,
    video_capable: bool,
    video_high_quality: bool,
    video: crate::remote_video::Video,
    video_failed: bool,
    video_source: Option<String>,
    terminal_transport: &'static str,
    audio_capable: bool,
    audio_pcm_v2: bool,
    audio_route: Option<AudioRoute>,
    audio_epoch: u64,
    audio_failed: Option<String>,
    active_app: Option<String>,
    view: Option<ContentView>,
    viewport: Viewport,
    settings: Settings,
    terminal_fps: u32,
    native_terminal_cells: bool,
    native_layout_key: String,
    /// Placeholder last drawn for a visible pane with no attached terminal.
    native_placeholders: BTreeMap<String, String>,
    native_plane_views: BTreeSet<String>,
    fonts: font_ui::Fonts,
    native_font_points: Option<u32>,
    initial_native_font_points: Option<u32>,
    app_keyboard_released: bool,
    app_pointer_modifiers: crate::compositor::PointerModifiers,
    pointer_hiding: bool,
    cursor_policy_sent: Option<bool>,
    status: String,
    history: Vec<String>,
    effects: Vec<ServerMessage>,
    browser: starcore::terminal_graphics::frontend_actions::Requests,
    quit: bool,
    last_inspect: Instant,
    sessions_retry_at: Instant,
    started: Instant,
    receiving: Option<(usize, Vec<u8>)>,
    receiving_remote: bool,
    receiving_image: Option<&'static str>,
    receiving_mime: u64,
    #[cfg(feature = "lossless-canvas")]
    remote_drop: Option<starcore::terminal_graphics::drop_receive::Incoming>,
    drop_stage: Option<tempfile::TempDir>,
    /// Files pasted on the presenting computer, arriving for delivery.
    incoming_paste: Option<crate::pasted_files::Incoming>,
    drop_enabled: bool,
    hover: Option<usize>,
    offered: Vec<String>,
    effects_id: u64,
    transfer: Option<Arc<AtomicBool>>,
    last_frame: Option<(String, Arc<Vec<u8>>)>,
    drop_target: Option<(Config, Option<(String, u64)>)>,
    preview: String,
    modal: Option<Modal>,
    context_menu: Option<crate::shelf::ContextMenu>,
    pane_drag: Option<crate::panes::Divider>,
    text_gesture: crate::selection::Gesture,
    selection_target: Option<(String, usize)>,
    selection_serial: u64,
    activity: BTreeMap<String, crate::activity::Activity>,
    portfolios: crate::portfolio_activity::Views,
    portfolio_at: Option<Instant>,
    activity_pending: bool,
    activity_at: Instant,
    wave_at: Instant,
    wave_phase: u16,
    last_typing: Instant,
    reduced_motion: bool,
    git: BTreeMap<String, (crate::git::Status, Instant)>,
    git_pending: BTreeSet<String>,
    git_open: bool,
    git_scroll: usize,
}
const URI_PATH: &percent_encoding::AsciiSet = &percent_encoding::CONTROLS
    .add(b' ')
    .add(b'#')
    .add(b'?')
    .add(b'%');
fn app_key(config: &Config) -> String {
    format!(
        "{}@{}",
        config.workspace,
        config.host.as_deref().unwrap_or("local")
    )
}
fn app_id(project: &str, pane: usize) -> String {
    format!("starflux-{project}-p{pane}")
}
pub(crate) fn native_terminal_rect(
    pane: PixelRect,
    canvas: PixelRect,
    viewport: Viewport,
) -> (Rect, [u16; 2]) {
    let width = viewport.width.max(1);
    let height = viewport.height.max(1);
    let cols = u32::from(viewport.columns.max(1));
    let rows = u32::from(viewport.rows.max(1));
    let px = u32::from(canvas.x) + u32::from(pane.x);
    let py = u32::from(canvas.y) + u32::from(pane.y);
    let x = (px * cols).div_ceil(width).min(cols.saturating_sub(2));
    let y = (py * rows).div_ceil(height).min(rows.saturating_sub(1));
    let right = ((px + u32::from(pane.width)) * cols / width)
        .max(x + 2)
        .min(cols);
    let bottom = ((py + u32::from(pane.height)) * rows / height)
        .max(y + 1)
        .min(rows);
    (
        Rect {
            x: x as u16,
            y: y as u16,
            width: (right - x).min(512) as u16,
            height: (bottom - y).min(192) as u16,
        },
        [
            (x * width / cols).saturating_sub(px) as u16,
            (y * height / rows).saturating_sub(py) as u16,
        ],
    )
}
impl Workspace {
    pub fn new(config: Config) -> Result<Self> {
        let id = config.workspace.clone();
        Self::new_view(config, id)
    }
    pub fn new_view(config: Config, controller_id: String) -> Result<Self> {
        let workspace_id = config.workspace.clone();
        let selected =
            fs::read(project_state::data_root()?.join(format!("{controller_id}.workspace.json")))
                .ok()
                .and_then(|bytes| serde_json::from_slice::<String>(&bytes).ok());
        let config = selected
            .filter(|id| id != &controller_id)
            .and_then(|id| {
                crate::session_catalog::projects()
                    .into_iter()
                    .find(|c| c.workspace == id)
            })
            .unwrap_or(config);
        let (appearance, scroll_speeds) = crate::settings::Settings::interface()?;
        crate::shelf::set_soft(appearance.soft);
        let state = ProjectState::load_view(&config, &controller_id)?;
        state.save(&config)?;
        let mut projects = project_state::catalog(&config);
        let navigation_scope = format!(
            "{}-{}",
            controller_id,
            crate::session_catalog::group(&config)
        );
        let mut navigation = crate::navigation::Navigation::load_view(
            &config,
            &navigation_scope,
            &[&controller_id, &workspace_id],
        )?;
        navigation.open_project(&config.workspace);
        navigation.filter_open(&mut projects);
        navigation.sort(&mut projects);
        let (controller_tx, rx) = bounded(128);
        let terminal_fps = if std::env::var("STARFLUX_TERMINAL_PACING").as_deref() == Ok("legacy") {
            30
        } else {
            60
        };
        let settings = Settings {
            width: 1200,
            height: 650,
            fps: terminal_fps,
        };
        // Presentation is negotiated before starting any graphical service.
        let desktop = None;
        let mut s = Self {
            attention_query: crate::notifications::load_query(&controller_id).unwrap_or_default(),
            attention_items: Vec::new(),
            attention_total: 0,
            attention_token: None,
            attention_loading: false,
            notification_focused: false,
            notification_focus: crate::notifications::FocusWriter::new(),
            panel_focus: None,
            panel_keys: BTreeSet::new(),
            screen_writer: crate::cold_start::Writer::new(),
            notification_started_ms: crate::notifications::now_ms(),
            notification_error: None,
            notification_settings: None,
            category_menu_revision: 0,
            category_cursor: 0,
            category_catalog: crate::categories::Catalog::default(),
            category_projects: Vec::new(),
            orchestrators: BTreeMap::new(),
            popup: None,
            plugin_token: None,
            plugin_data: json!({}),
            plugin_generation: 0,
            plugin_view: String::new(),
            terminal_link: None,
            terminal_link_choices: Vec::new(),
            link_pointer_capture: false,
            link_hint: false,
            machine_profile: None,
            machine_checks: BTreeMap::new(),
            machine_agents_token: None,
            machine_switch_token: None,
            local_return_available: false,
            local_machines: Vec::new(),
            machine_pending: BTreeMap::new(),
            worktree_token: None,
            worktree_catalog: None,
            attention_seen: BTreeSet::new(),
            attention_unread: 0,
            keyboard: Default::default(),
            help_filter: None,
            cells: false,
            require_graphical: false,
            cell_ui: cells::Ui::default(),
            sidebar_hidden: false,
            // Independent of project order and window size. Other windows
            // must never overwrite a newer preference on detach.
            sidebar_preferred: std::env::var_os("STARFLUX_WINDOW_HEADER").and_then(|_| {
                std::fs::read_to_string(crate::project_state::data_path().join("sidebar-width"))
                    .ok()?
                    .trim()
                    .parse()
                    .ok()
            }),
            sidebar_slide: None,
            controller_id,
            config,
            state,
            projects,
            project_offset: 0,
            project_scroll_drag: None,
            native_pointers: std::env::var_os("STARFLUX_NATIVE_POINTERS").is_some(),
            project_page_size: 0,
            project_view: (0, 0),
            sort_hover: false,
            sort_mode_hover: false,
            project_hover: None,
            project_drag: None,
            navigation,
            navigation_scope,
            navigation_saved_at: Instant::now(),
            states: BTreeMap::new(),
            workspace_id,
            shared_synced_at: Instant::now(),
            catalog_stamp: None,
            appearance,
            scroll_speeds,
            typography: None,
            chrome_hits: vec![],
            window_header: std::env::var("STARFLUX_WINDOW_HEADER").as_deref() == Ok("1"),
            graphical_cache: Default::default(),
            desktop,
            clipboard_key_held: false,
            terminals: BTreeMap::new(),
            frames: LiveFrames::default(),
            rx,
            tx: controller_tx,
            health: BTreeMap::new(),
            agent_mux_identity_request: None,
            registered: BTreeSet::new(),
            session_monitors: BTreeMap::new(),
            session_capture: BTreeMap::new(),
            session_sources: BTreeMap::new(),
            session_epochs: BTreeMap::new(),
            launched: BTreeMap::new(),
            windows: vec![],
            app_hosts: BTreeMap::new(),
            app_view_available: false,
            video_capable: false,
            video_high_quality: false,
            video: Default::default(),
            video_failed: false,
            video_source: None,
            terminal_transport: "negotiating",
            audio_capable: false,
            audio_pcm_v2: false,
            audio_route: None,
            audio_epoch: 0,
            audio_failed: None,
            active_app: None,
            view: None,
            viewport: Viewport::default(),
            settings,
            terminal_fps,
            native_terminal_cells: false,
            native_layout_key: String::new(),
            native_placeholders: BTreeMap::new(),
            native_plane_views: BTreeSet::new(),
            fonts: Default::default(),
            native_font_points: None,
            initial_native_font_points: None,
            app_keyboard_released: true,
            app_pointer_modifiers: Default::default(),
            pointer_hiding: false,
            cursor_policy_sent: None,
            status: "Connecting project sessions…".into(),
            history: vec![],
            effects: vec![],
            browser: Default::default(),
            quit: false,
            last_inspect: Instant::now(),
            sessions_retry_at: Instant::now(),
            started: Instant::now(),
            receiving: None,
            receiving_remote: false,
            receiving_image: None,
            receiving_mime: 1,
            #[cfg(feature = "lossless-canvas")]
            remote_drop: None,
            drop_stage: None,
            incoming_paste: None,
            drop_enabled: false,
            hover: None,
            offered: vec![],
            effects_id: 0,
            transfer: None,
            last_frame: None,
            drop_target: None,
            preview: "eve-convex · godvii · Launch or focus existing".into(),
            modal: None,
            context_menu: None,
            pane_drag: None,
            text_gesture: Default::default(),
            selection_target: None,
            selection_serial: 0,
            activity: BTreeMap::new(),
            portfolios: Default::default(),
            portfolio_at: Some(Instant::now() - Duration::from_secs(1)),
            activity_pending: false,
            activity_at: Instant::now() - Duration::from_secs(3),
            wave_at: Instant::now(),
            wave_phase: 0,
            last_typing: Instant::now(),
            reduced_motion: std::env::var("STARFLUX_REDUCED_MOTION").as_deref() == Ok("1"),
            git: BTreeMap::new(),
            git_pending: BTreeSet::new(),
            git_open: false,
            git_scroll: 0,
        };
        s.reload_categories();
        s.load_keyboard();
        s.ensure_sessions();
        if let Err(e) = crate::plugin_runner::ensure() {
            s.note(format!("Plugin workflows: {e:#}"));
        }
        if let Err(e) = crate::snapshot_service::ensure() {
            s.note(format!("Background snapshots: {e:#}"));
        }
        Ok(s)
    }
    fn require_graphical(&mut self) {
        self.require_graphical = true;
        self.check_presentation();
    }
    fn check_presentation(&mut self) {
        if self.require_graphical && self.cells {
            self.effects.push(ServerMessage::Error {
                message: "Graphical presentation is unavailable; use --cells in this terminal"
                    .into(),
            });
            self.quit = true;
        }
    }
    fn note(&mut self, text: String) {
        self.status = text.clone();
        self.history.push(text);
        if self.history.len() > 8 {
            self.history.remove(0);
        }
    }
    fn publish_notification_focus(&self) {
        self.notification_focus.publish(
            &self.controller_id,
            &self.config,
            self.state.selected(),
            self.state
                .terminal_epochs
                .get(&self.state.selected())
                .cloned(),
            self.notification_focused && self.state.space != Space::Apps,
        );
    }
    fn save(&mut self) {
        self.publish_notification_focus();
        if let Err(error) = crate::session_catalog::remember(&self.config) {
            self.note(format!("Save session: {error:#}"));
        }
        if let Ok(root) = project_state::data_root() {
            let _ = starcore::fs::write_private(
                &root.join(format!("{}.workspace.json", self.controller_id)),
                &serde_json::to_vec(&self.config.workspace).unwrap(),
            );
        }
        if let Err(e) = self
            .state
            .save(&self.config)
            .and_then(|_| self.state.save_view(&self.config, &self.controller_id))
        {
            self.note(format!("Could not save project: {e:#}"));
        }
    }
    fn desktop_send(&self, command: DesktopCommand) {
        if let Some(desktop) = &self.desktop {
            desktop.send(command);
        }
    }
    fn refresh_kitty_fonts(&self) {
        if self.desktop.is_none() {
            return;
        }
        let inherited = self.typography.map(|t| f64::from(t.millipixels) / 1000.);
        let requests = self
            .registered
            .iter()
            .map(|(project, pane)| {
                let size = if project == &self.config.workspace {
                    self.state.terminal_font_size
                } else {
                    self.states
                        .get(project)
                        .map(|s| s.terminal_font_size)
                        .unwrap_or(0)
                };
                (
                    project.clone(),
                    *pane,
                    if size == 0 {
                        inherited
                    } else {
                        Some(f64::from(size))
                    },
                )
            })
            .collect::<Vec<_>>();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            for (project, pane, pixels) in requests {
                let Some(pixels) = pixels else {
                    continue;
                };
                let result = (|| -> Result<()> {
                    let socket = root()?.join(format!("kitty-{project}-{pane}.sock"));
                    if !socket.exists() {
                        return Ok(());
                    }
                    let result = std::process::Command::new(
                        std::env::var("STARFLUX_KITTEN").unwrap_or_else(|_| "kitten".into()),
                    )
                    .args([
                        "@",
                        "--to",
                        &format!("unix:{}", socket.display()),
                        "set-font-size",
                        &(pixels * 0.75).to_string(),
                    ])
                    .output()?;
                    ensure!(
                        result.status.success(),
                        "{}",
                        String::from_utf8_lossy(&result.stderr)
                    );
                    Ok(())
                })();
                if let Err(error) = result {
                    let _ = tx.send(Event::Error(format!("Terminal font: {error:#}")));
                }
            }
        });
    }
    fn font_pixels(&self) -> f64 {
        if self.state.terminal_font_size == 0 {
            self.typography
                .map(|m| f64::from(m.millipixels) / 1000.)
                .unwrap_or(16.)
        } else {
            f64::from(self.state.terminal_font_size)
        }
    }
    fn font_label(&self) -> String {
        let family = self.fonts.family.as_deref().unwrap_or("Monospace");
        let mut label: String = family.chars().take(17).collect();
        if family.chars().count() > 17 {
            label.push('…');
        }
        label
    }
    fn release(&mut self) {
        self.app_keyboard_released = true;
        self.keyboard.cancel();
        self.app_pointer_modifiers.reset();
        self.text_gesture.cancel();
        self.selection_target = None;
        for terminal in self.terminals.values_mut() {
            terminal.release();
        }
        self.desktop_send(DesktopCommand::Input(DesktopInput::Release));
        for host in self.app_hosts.values() {
            let _ = host.client.send(AppRequest::Input {
                input: DesktopInput::Release,
            });
        }
        self.pane_drag = None;
    }
    fn native_owner_recovery_supported(&self, pane: usize) -> bool {
        self.state.native_sources.contains_key(&pane)
            && self
                .health
                .get(&(
                    self.config.workspace.clone(),
                    self.config.canonical_pane(pane),
                ))
                .is_some_and(|health| health["native_owner_recovery_available"] == true)
    }
    fn native_pending_recovery_supported(&self, pane: usize) -> bool {
        self.state
            .native_sources
            .get(&pane)
            .is_some_and(|target| target.binding.source.is_none())
            && self
                .health
                .get(&(
                    self.config.workspace.clone(),
                    self.config.canonical_pane(pane),
                ))
                .is_some_and(|health| health["native_pending_recovery_available"] == true)
    }
    /// Other projects on this project's host, which can receive a native terminal.
    fn move_destinations(&self) -> Vec<(String, String)> {
        self.projects
            .iter()
            .filter(|project| {
                project.workspace != self.config.workspace
                    && project.host == self.config.host
                    && project.ssh_config == self.config.ssh_config
            })
            .map(|project| {
                let label = project
                    .label
                    .clone()
                    .unwrap_or_else(|| project.workspace.clone());
                (project.workspace.clone(), label)
            })
            .collect()
    }
    fn can_close_tab(&self, pane: usize) -> bool {
        !self.config.externally_owned(pane)
            && self.native_retirement_supported(pane)
            && self
                .health
                .get(&(self.config.workspace.clone(), pane))
                .is_some_and(|h| h["alive"] == true)
    }
    fn middle_click_tab(&mut self, hit: &str) -> Result<bool> {
        let Some(pane) = hit
            .strip_prefix("terminal:")
            .and_then(|s| s.parse::<usize>().ok())
        else {
            return Ok(false);
        };
        if self.can_close_tab(pane) {
            self.action(&format!("terminate-terminal:{pane}"))?;
        }
        Ok(true)
    }
    fn native_retirement_supported(&self, pane: usize) -> bool {
        !self.state.native_sources.contains_key(&pane)
            || self
                .health
                .get(&(self.config.workspace.clone(), pane))
                .is_some_and(|health| health["native_retirement_available"] == true)
    }
    fn refresh_activity(&mut self) {
        if self
            .portfolio_at
            .is_some_and(|t| t.elapsed() >= Duration::from_millis(500))
        {
            self.portfolio_at = None;
            let (tx, config, catalog) = (
                self.tx.clone(),
                self.config.clone(),
                self.category_catalog.clone(),
            );
            std::thread::spawn(move || {
                let views = crate::portfolio_activity::scan(&config, &catalog);
                let _ = tx.send(Event::Portfolio(
                    crate::session_catalog::group(&config),
                    views,
                ));
            });
        }
        if !self.activity_pending && self.activity_at.elapsed() >= Duration::from_secs(2) {
            self.activity_pending = true;
            let started_ms = self.notification_started_ms;
            self.publish_notification_focus();
            let mut projects = self.category_projects.clone();
            projects.extend(self.orchestrators.values().cloned());
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                let activity = crate::activity::inspect(&projects);
                let unread = crate::notifications::scan(started_ms);
                let _ = tx.send(Event::Activity(activity, unread));
            });
        }
        if self.last_typing.elapsed() >= Duration::from_millis(150)
            && self.wave_at.elapsed() >= Duration::from_millis(40)
            && self.working_animation()
        {
            self.wave_phase = (self.wave_phase + 1) % crate::shelf::ACTIVITY_TICKS;
            self.wave_at = Instant::now();
        }
    }
    fn project_order_input(&mut self, input: &Input) -> bool {
        let category_rows = self.category_rows();
        if matches!(input, Input::CancelPointer)
            || matches!(input, Input::Key { code, .. } if code == "escape")
        {
            return self.project_drag.take().is_some();
        }
        if self.modal.is_some() || self.context_menu.is_some() || self.git_open {
            self.project_drag = None;
            return false;
        }
        let Input::Pointer {
            action,
            button,
            pixel,
            x,
            y,
            ..
        } = input
        else {
            if self.project_drag.is_some() && matches!(input, Input::Embedded { .. }) {
                // Leaving the sidebar cancels rather than routing the drag into a terminal.
                self.project_drag = None;
                return true;
            }
            return false;
        };
        let point = pixel.unwrap_or([
            u32::from(*x) * self.viewport.width / u32::from(self.viewport.columns.max(1)),
            u32::from(*y) * self.viewport.height / u32::from(self.viewport.rows.max(1)),
        ]);
        if self.project_drag.is_none() {
            if !self.navigation.recent
                && action == "down"
                && *button == 0
                && let Some(id) = self
                    .chrome_hits
                    .iter()
                    .rev()
                    .find(|h| h.rect.contains(point[0] as u16, point[1] as u16))
                    .and_then(|h| {
                        // Only real project rows drag; "project:new" is the add button.
                        if h.rect.x != 0 {
                            return None;
                        }
                        h.action
                            .strip_prefix("project:")
                            .filter(|id| category_rows.iter().any(|r| r.id == *id))
                            .map(str::to_owned)
                            .or_else(|| {
                                h.action
                                    .strip_prefix("categories:orchestrate:")
                                    .filter(|id| *id != crate::categories::UNASSIGNED)
                                    .map(|id| format!("category:{id}"))
                            })
                    })
            {
                self.release();
                self.project_drag = Some(ProjectDrag {
                    id,
                    start: point,
                    gap: None,
                    moved: false,
                    scrolled_at: Instant::now(),
                });
                return true;
            }
            return false;
        }
        if *button != 0 && action == "down" {
            self.project_drag = None;
            return true;
        }
        let width = self.shelf_layout().sidebar.width;
        let drag = self.project_drag.as_mut().unwrap();
        drag.moved |= point[0].abs_diff(drag.start[0]) > 6 || point[1].abs_diff(drag.start[1]) > 6;

        let rows = self.project_page_size.max(1);
        let bottom = u32::from(crate::categories::list_top())
            + category_rows
                .iter()
                .skip(self.project_offset)
                .take(rows)
                .map(|r| u32::from(crate::categories::row_height(&r.id)))
                .sum::<u32>();
        if drag.moved
            && point[0] < u32::from(width)
            && drag.scrolled_at.elapsed() >= Duration::from_millis(120)
            && matches!(
                action.as_str(),
                "drag" | "move" | "scroll_up" | "scroll_down"
            )
        {
            if point[1] < 136 || action == "scroll_up" {
                self.project_offset = self.project_offset.saturating_sub(1);
            } else if point[1] >= bottom.saturating_sub(14) || action == "scroll_down" {
                self.project_offset =
                    (self.project_offset + 1).min(category_rows.len().saturating_sub(rows));
            }
            drag.scrolled_at = Instant::now();
        }
        drag.gap = (point[0] < u32::from(width)
            && point[1] >= 110
            && point[1] < self.viewport.height.saturating_sub(66))
        .then(|| {
            crate::categories::drop_index_sized(
                self.project_offset,
                point[1],
                &category_rows
                    .iter()
                    .map(|r| (r.project.is_none(), crate::categories::row_height(&r.id)))
                    .collect::<Vec<_>>(),
            )
        });
        if action == "up" {
            let drag = self.project_drag.take().unwrap();
            if drag.moved {
                if let Some(gap) = drag.gap
                    && let Err(error) = self.category_drop(&drag.id, gap)
                {
                    self.note(format!("Move project/portfolio: {error:#}"));
                }
            } else if let Err(error) = if let Some(id) = drag.id.strip_prefix("category:") {
                self.category_action(&format!("categories:orchestrate:{id}"))
                    .map(|_| ())
            } else {
                self.switch_project(&drag.id)
            } {
                self.note(format!("{error:#}"));
            }
        }
        true
    }
    /// The furthest the project list scrolls in the graphical sidebar.
    fn project_max_offset(&self) -> usize {
        let rows = self.category_rows();
        if self.cells {
            return rows.len().saturating_sub(self.project_page_size.max(1));
        }
        crate::categories::sidebar_max_offset(
            self.viewport.height as u16,
            &rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        )
    }
    fn sort_projects(&mut self, reset_scroll: bool) {
        let old = self.category_rows();
        let anchor = old.get(self.project_offset).map(|r| r.id.clone());
        self.reload_categories();
        self.navigation.recent = false;
        self.navigation.filter_open(&mut self.projects);
        if self.project_drag.is_some() {
            return;
        }
        self.navigation.sort(&mut self.projects);
        let rows = self.category_rows();
        let page = self.project_page_size.max(1);
        if reset_scroll {
            self.project_offset = 0;
        } else if let Some(i) = anchor.and_then(|id| rows.iter().position(|r| r.id == id)) {
            self.project_offset = i;
        }
        self.project_offset = self.project_offset.min(rows.len().saturating_sub(page));
        self.category_cursor = self.category_cursor.min(rows.len().saturating_sub(1));
    }
    /// Whether the sidebar is animating a working project.
    fn working_animation(&self) -> bool {
        self.sidebar_visible()
            && !self.reduced_motion
            && self.state.space != Space::Apps
            && (self
                .portfolios
                .values()
                .any(|v| v.jobs.iter().any(|j| j.active()))
                || self
                    .projects
                    .iter()
                    .chain(self.orchestrators.values())
                    .any(|p| {
                        let a = self.project_activity(p);
                        a.working > 0 || a.background > 0
                    }))
    }
    fn project_activity(&self, project: &Config) -> crate::activity::Activity {
        let mut result = if self.activity_at.elapsed() < Duration::from_secs(8) {
            self.activity
                .get(&project.workspace)
                .cloned()
                .unwrap_or_default()
        } else {
            Default::default()
        };
        // Current local/native health is newer than the background batch.
        let state = if project.workspace == self.config.workspace {
            Some(&self.state)
        } else {
            self.states.get(&project.workspace)
        };
        if let Some(state) = state {
            let mut native = crate::activity::Activity::default();
            let mut any = false;
            for pane in state.terminal_ids().into_iter().filter(|id| {
                !project
                    .agent_mux
                    .as_ref()
                    .is_some_and(|h| h.panes.contains_key(id))
            }) {
                if let Some(health) = self.health.get(&(project.workspace.clone(), pane)) {
                    any = true;
                    native.available = true;
                    if (health["alive"] == true && health["agent"].as_str().is_some())
                        || matches!(
                            health["state"].as_str(),
                            Some("failed" | "backend_unavailable")
                        )
                    {
                        native.observe(health["state"].as_str().unwrap_or("unknown"));
                    }
                }
            }
            if any && project.agent_mux.is_none() {
                result = native;
            }
        }
        if !crate::portfolio_agent::is_space(&project.workspace)
            && crate::portfolio_agent::locked(&project.workspace)
        {
            result.working = result.working.max(1);
            result.available = true;
        }
        result
    }
    fn agent_label(&self, pane: usize) -> String {
        self.state
            .agent_labels
            .get(&pane)
            .cloned()
            .unwrap_or_else(|| {
                let n = self
                    .state
                    .agent_ids()
                    .iter()
                    .position(|i| *i == pane)
                    .unwrap_or(0);
                format!("Agent {}", n + 1)
            })
    }
    fn remove_exited_terminal(&mut self, project: &str, pane: usize) -> Result<()> {
        let current = self.config.workspace == project;
        let mut config = if current {
            self.config.clone()
        } else {
            self.projects
                .iter()
                .find(|config| config.workspace == project)
                .context("Project not found")?
                .clone()
        };
        let _transaction = crate::project_sync::transaction(&config)?;
        let shared = ProjectState::load(&config)?;
        let expected = self.session_epochs.get(&(project.to_owned(), pane));
        if shared.terminal_ids().contains(&pane)
            && expected.is_some_and(|epoch| epoch != &shared.terminal_epochs.get(&pane).cloned())
        {
            if current {
                self.sync_project()?;
            }
            return Ok(());
        }
        let mut state = if current {
            self.state.clone()
        } else {
            ProjectState::load(&config)?
        };
        if !state.remove_terminal(pane) {
            return Ok(());
        }
        let aliases = config
            .agent_mux
            .as_ref()
            .map(|source| {
                source
                    .panes
                    .keys()
                    .copied()
                    .filter(|id| config.canonical_pane(*id) == pane)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if let Some(source) = &mut config.agent_mux {
            source.panes.retain(|id, _| !aliases.contains(id));
        }
        state.reserved_slots.retain(|id| !aliases.contains(id));
        state.save(&config)?;
        let key = (project.to_owned(), pane);
        if let Some(stopped) = self.session_monitors.remove(&key) {
            stopped.store(true, Ordering::Release);
        }
        self.registered.remove(&key);
        self.launched.remove(&key);
        self.health.remove(&key);
        self.terminals.remove(&key);
        if let Some(saved) = self
            .projects
            .iter_mut()
            .find(|saved| saved.workspace == project)
        {
            *saved = config.clone();
        }
        if current {
            if self.state.visible().contains(&pane) {
                self.release();
            }
            self.config = config;
            self.state = state;
            #[cfg(feature = "lossless-canvas")]
            self.native_layout_key.clear();
            self.layout();
            self.note("Terminal closed".into());
        }
        Ok(())
    }
    fn ensure_sessions(&mut self) {
        let panes: Vec<usize> = self
            .state
            .terminal_ids()
            .into_iter()
            .map(|pane| self.config.canonical_pane(pane))
            .collect();
        for pane in panes {
            let key = (self.config.workspace.clone(), pane);
            if !self.registered.insert(key.clone()) {
                continue;
            }
            let stopped = Arc::new(AtomicBool::new(false));
            let epoch = self.state.terminal_epochs.get(&pane).cloned();
            self.session_epochs.insert(key.clone(), epoch.clone());
            let capture = Arc::new(AtomicBool::new(
                !self.terminals.contains_key(&key) && self.state.save_terminal_screens,
            ));
            self.session_capture.insert(key.clone(), capture.clone());
            self.session_sources.insert(
                key.clone(),
                crate::snapshot_service::endpoint(&self.config).unwrap_or_default(),
            );
            self.session_monitors.insert(key, stopped.clone());
            let config = self.config.clone();
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                let ensured = (|| -> Result<bool> {
                    let _transaction = crate::project_sync::transaction(&config)?;
                    let mut state = ProjectState::load(&config)?;
                    if stopped.load(Ordering::Acquire)
                        || !state.terminal_ids().contains(&pane)
                        || state.terminal_epochs.get(&pane).cloned() != epoch
                    {
                        return Ok(false);
                    }
                    let native = !config.externally_owned(pane)
                        && config.adopted_terminal(pane).is_none()
                        && crate::plugin_panes::owner(&config, pane)?.is_none();
                    if native {
                        // Native intent publication and one-shot command
                        // consumption must be one shared transaction. Otherwise
                        // another view can substitute a shell during discovery.
                        // native_backend::ensure_source selects the pending
                        // command and consumes its launch inside its own
                        // project transaction, so none is passed here.
                        drop(_transaction);
                        match crate::native_backend::restore_after_reboot(
                            &config,
                            pane,
                            epoch.as_deref(),
                            |config| {
                                let _ = tx.send(Event::Recovered(Box::new(config), pane));
                            },
                        ) {
                            Ok(true) => return Ok(false),
                            Ok(false) => {}
                            Err(error) => {
                                // A delayed mount or owner startup can block recovery.
                                // Retry against the durable epoch, never replay a launch.
                                let _ = tx.send(Event::EnsureFailed(
                                    config.workspace.clone(),
                                    pane,
                                    format!("Reboot recovery: {error:#}"),
                                    stopped.clone(),
                                ));
                                return Ok(false);
                            }
                        }
                        config.ensure(pane, None)?;
                        return Ok(true);
                    }
                    let pending = state.terminal_launch_pending.contains(&pane);
                    // Read the command from the same durable model as its
                    // launch permission. A view may have queued this worker
                    // before another view published a pending command.
                    let command = pending
                        .then(|| {
                            state.terminal_commands.get(&pane).cloned().or_else(|| {
                                let agents = state.agent_ids();
                                let agent = agents
                                    .iter()
                                    .find(|id| config.canonical_pane(**id) == pane)?;
                                let command = config.agent.as_ref()?;
                                Some(if agents.first() == Some(agent) {
                                    command.clone()
                                } else {
                                    crate::runtime::fresh_agent_command(command)
                                })
                            })
                        })
                        .flatten();
                    let launch = pending
                        && command.is_some()
                        && crate::cold_start::consume_launch(&config, pane, epoch.as_deref())?;
                    // Saved commands are conversation references, not authority
                    // to restart an agent after its backend or host is gone.
                    if pending {
                        state.terminal_launch_pending.retain(|id| *id != pane);
                        state.save(&config)?;
                    }
                    if state.native_sources.contains_key(&pane) {
                        drop(_transaction);
                    }
                    config.ensure(pane, launch.then_some(command.as_deref()).flatten())?;
                    Ok(true)
                })();
                match ensured {
                    Ok(true) => {
                        let _ = tx.send(Event::Ready(Box::new(config.clone()), pane));
                    }
                    Ok(false) => return,
                    Err(e) => {
                        if matches!(crate::native_backend::reference(&config, pane), Ok(Some(_))) {
                            // A saved native intent can be safely inspected even
                            // when startup cannot reattach it. Keep diagnostics
                            // and explicit recovery available without relaunching.
                            let _ = tx.send(Event::Status(format!(
                                "{} / terminal {}: {e:#}",
                                config.workspace,
                                pane + 1
                            )));
                        } else {
                            let _ = tx.send(Event::EnsureFailed(
                                config.workspace.clone(),
                                pane,
                                format!("{e:#}"),
                                stopped,
                            ));
                            return;
                        }
                    }
                }
                let mut captured_at = Instant::now() - Duration::from_secs(10);
                let mut source_identity: Option<(String, u32, u64)> = None;
                let mut exit_journaled = false;
                while !stopped.load(Ordering::Acquire) {
                    let mut permit = (capture.load(Ordering::Acquire)
                        && captured_at.elapsed() >= Duration::from_secs(5)
                        && ProjectState::load(&config).is_ok_and(|s| {
                            s.save_terminal_screens
                                && s.terminal_ids().contains(&pane)
                                && s.terminal_epochs.get(&pane) == epoch.as_ref()
                        }))
                    .then(crate::backend_snapshot::Permit::acquire)
                    .flatten();
                    let capture_started = crate::runtime::monotonic_ns();
                    let inspected = if permit.is_some() {
                        captured_at = Instant::now();
                        crate::backend_snapshot::inspect(&config, pane).or_else(|e| {
                            drop(permit.take());
                            let mut health = config.call(pane, &config.request(pane, "inspect"))?;
                            health["snapshot_error"] = json!(format!("{e:#}"));
                            Ok::<_, anyhow::Error>(health)
                        })
                    } else {
                        config.call(pane, &config.request(pane, "inspect"))
                    };
                    let mut value = inspected.unwrap_or_else(
                        |e| json!({"state":"disconnected","error":format!("{e:#}")}),
                    );
                    if stopped.load(Ordering::Acquire) {
                        break;
                    }
                    if value["alive"] == true && value["bridge_connected"] == false {
                        let recovered = (|| -> Result<bool> {
                            let _transaction = crate::project_sync::transaction(&config)?;
                            let state = ProjectState::load(&config)?;
                            if !stopped.load(Ordering::Acquire)
                                && state.terminal_ids().contains(&pane)
                                && state.terminal_epochs.get(&pane).cloned() == epoch
                            {
                                config.ensure(pane, None)?;
                                return Ok(true);
                            }
                            Ok(false)
                        })();
                        match recovered {
                            Ok(reconnected) => value["bridge_reconnected"] = json!(reconnected),
                            Err(error) => {
                                value["state"] = json!("disconnected");
                                value["error"] = json!(format!("PTY bridge: {error:#}"));
                            }
                        }
                    }
                    let mut closed = false;
                    if value["exited"] == true && !exit_journaled {
                        // The monitor is the one place that sees every exit of this
                        // generation, before the pane is reaped and removed.
                        exit_journaled = true;
                        let _ = crate::automation::journal::occurred(
                            &format!("panes/{}/{}", config.workspace, pane + 1),
                            "exited",
                            json!({"project": config.workspace, "pane": pane + 1, "epoch": epoch}),
                        );
                    }
                    if value["exited"] == true {
                        // Reap and remove membership under the same model transaction.
                        // Another view cannot reuse this slot before removal is durable.
                        let result = (|| -> Result<bool> {
                            let _transaction = crate::project_sync::transaction(&config)?;
                            let mut state = ProjectState::load(&config)?;
                            if !state.terminal_ids().contains(&pane)
                                || state.terminal_epochs.get(&pane).cloned() != epoch
                            {
                                return Ok(false);
                            }
                            let result = config.call(pane, &config.request(pane, "reap"))?;
                            if result["reaped"] != true {
                                return Ok(false);
                            }
                            state.remove_terminal(pane);
                            state.save(&config)?;
                            Ok(true)
                        })();
                        if matches!(result, Ok(true)) {
                            value["reaped"] = json!(true);
                            closed = true;
                        }
                    }
                    if config.agent_mux.is_some() && value["alive"] == true {
                        if let (Some(id), Some(pid), Some(start)) = (
                            value["terminal_id"].as_str(),
                            value["pid"].as_u64().and_then(|p| u32::try_from(p).ok()),
                            value["pid_start_ticks"].as_u64(),
                        ) {
                            source_identity = Some((id.into(), pid, start));
                        } else if let Some((id, pid, start)) = &source_identity
                            && value["terminal_id"].as_str() == Some(id.as_str())
                            && crate::agent_state::process_start(*pid) == Some(*start)
                        {
                            value["pid"] = json!(pid);
                            value["pid_start_ticks"] = json!(start);
                        }
                    }
                    crate::agent_state::enrich(&config, pane, &mut value);
                    if permit.is_some() {
                        let saved = crate::backend_snapshot::take(
                            &config,
                            pane,
                            epoch.clone(),
                            &mut value,
                            capture_started,
                        )
                        .and_then(|screen| {
                            if let Some(screen) = screen {
                                crate::cold_start::save(&config, &screen)?;
                            }
                            Ok(())
                        });
                        if let Err(e) = saved {
                            value["snapshot_error"] = json!(format!("{e:#}"));
                        }
                    }
                    drop(permit);
                    if let Err(e) =
                        crate::agent_state::observe_resume(&config, pane, epoch.as_deref(), &value)
                    {
                        value["resume_error"] = json!(format!("{e:#}"));
                    }
                    if let Err(e) = crate::agent_state::observe_attention(
                        &config,
                        pane,
                        epoch.as_deref(),
                        &value,
                    ) {
                        value["attention_error"] = json!(format!("{e:#}"));
                    }
                    if tx
                        .send(Event::Health(
                            config.workspace.clone(),
                            pane,
                            value,
                            stopped.clone(),
                        ))
                        .is_err()
                    {
                        break;
                    }
                    if closed {
                        break;
                    }
                    std::thread::sleep(Duration::from_secs(2));
                }
            });
        }
    }
    fn reconnect_saved_apps(&mut self) {
        if !self.app_view_available || self.state.space != Space::Apps {
            return;
        }
        for target in self.state.app_targets.clone() {
            let mut config = self.config.clone();
            config.host = target.host;
            config.directory = Some(target.directory);
            config.desktop_helper = target.helper;
            let _ = self.connect_app(config);
        }
    }
    fn close_audio(&mut self) {
        if let Some(route) = self.audio_route.take() {
            self.effects.push(ServerMessage::Media {
                message: route.playback.close(AUDIO_SESSION, route.epoch),
            });
        }
    }
    fn sync_audio(&mut self) {
        if !self.app_view_available {
            self.close_audio();
            return;
        }
        let desired = self
            .active_app
            .as_ref()
            .and_then(|key| self.app_hosts.get(key).map(|h| (key, h)))
            .filter(|(_, h)| {
                h.config.workspace == self.config.workspace
                    && !h.windows.is_empty()
                    && h.client.connected.load(Ordering::Acquire)
            })
            .and_then(|(key, h)| {
                h.client
                    .pid
                    .lock()
                    .unwrap()
                    .map(|pid| (key.clone(), h.config.clone(), pid))
            });
        let enabled = self.audio_capable && !self.navigation.audio_muted;
        let key = desired.as_ref().map(|v| &v.0);
        if !enabled
            || self
                .audio_route
                .as_ref()
                .is_some_and(|r| Some(&r.key) != key)
        {
            self.close_audio();
        }
        if key.is_none() {
            self.audio_failed = None;
        }
        if enabled
            && self.audio_route.is_none()
            && let Some((key, config, pid)) = desired
            && self.audio_failed.as_ref() != Some(&key)
        {
            match crate::app_audio::Source::start(&config, pid) {
                Ok(source) => {
                    self.audio_epoch = self.audio_epoch.wrapping_add(1);
                    let playback = if self.audio_pcm_v2 {
                        crate::app_audio::Playback::Pcm
                    } else {
                        crate::app_audio::Playback::Legacy
                    };
                    self.effects.push(ServerMessage::Media {
                        message: playback.open(AUDIO_SESSION, self.audio_epoch),
                    });
                    self.audio_route = Some(AudioRoute {
                        key,
                        epoch: self.audio_epoch,
                        source,
                        playback,
                        sent: 0,
                        credits: 0,
                    });
                }
                Err(error) => {
                    self.audio_failed = Some(key);
                    self.note(format!("App audio: {error:#}"));
                }
            }
        }
        let error = self
            .audio_route
            .as_ref()
            .and_then(|r| r.source.errors.try_recv().ok());
        if let Some(error) = error {
            self.audio_failed = self.audio_route.as_ref().map(|r| r.key.clone());
            self.close_audio();
            self.note(error);
        }
    }
    fn connect_app(&mut self, mut config: Config) -> Result<String> {
        ensure!(
            self.app_view_available,
            "App view is unavailable in this presentation"
        );
        config.agent_mux = None;
        let key = app_key(&config);
        if !self.app_hosts.contains_key(&key) {
            let client = AppClient::connect(&config)?;
            client.send(AppRequest::Resize {
                settings: Settings {
                    width: self.settings.width.clamp(2, crate::app_view::MAX_WIDTH),
                    height: self.settings.height.clamp(2, crate::app_view::MAX_HEIGHT),
                    fps: 60,
                },
            })?;
            self.app_hosts.insert(
                key.clone(),
                AppHost {
                    config,
                    client,
                    windows: vec![],
                    layout: vec![],
                    selected: None,
                    focus_known: false,
                },
            );
        }
        self.active_app = Some(key.clone());
        Ok(key)
    }
    fn launch(&mut self, config: Config, pane: usize) {
        self.launch_inner(config, pane, false);
    }
    fn launch_inner(&mut self, config: Config, pane: usize, ensure_shell: bool) {
        if self.desktop.is_none()
            && self.native_terminal_cells
            && (config.workspace != self.config.workspace
                || !self.visible_panes().iter().any(|(id, _)| *id == pane))
        {
            return;
        }
        let attach = if ensure_shell {
            config.attach_argv_with_shell(pane, true)
        } else {
            config.attach_argv(pane)
        };
        if self.desktop.is_none() {
            let key = (config.workspace.clone(), pane);
            if self.terminals.contains_key(&key) {
                return;
            }
            let result = crate::terminal::socket(&config.workspace, pane).and_then(|socket| {
                #[cfg(target_os = "linux")]
                if crate::native_backend::reference(&config, pane)?.is_some() {
                    return crate::terminal::Terminal::spawn_native(&config, pane, socket);
                }
                crate::terminal::Terminal::spawn(&attach, socket)
            });
            match result {
                Ok(mut terminal) => {
                    terminal.set_palette(&self.appearance);
                    self.terminals.insert(key, terminal);
                }
                Err(error) => {
                    self.note(format!("Direct terminal: {error:#}"));
                }
            }
            return;
        }

        let mut argv = vec![
            std::env::var("STARFLUX_KITTY").unwrap_or_else(|_| "kitty".into()),
            "--class".into(),
            app_id(&config.workspace, pane),
            "--title".into(),
            format!("{} / session {}", config.workspace, pane + 1),
        ];
        let socket = root()
            .unwrap()
            .join(format!("kitty-{}-{pane}.sock", config.workspace));
        let _ = fs::remove_file(&socket);
        argv.extend(["--listen-on".into(), format!("unix:{}", socket.display())]);
        for setting in [
            "hide_window_decorations=yes",
            "linux_display_server=wayland",
            "remember_window_size=no",
            "initial_window_width=900",
            "initial_window_height=650",
            "allow_remote_control=socket-only",
            "window_padding_width=12",
            "confirm_os_window_close=0",
            "enable_audio_bell=no",
            // Selection gestures synthesize Shift to bypass an app's mouse
            // capture. Start a new selection in either Kitty mouse mode.
            "mouse_map=shift+left press ungrabbed mouse_selection normal",
        ] {
            argv.extend(["-o".into(), setting.into()]);
        }
        if self.terminal_fps >= 60 {
            // Synchronize once at the presenting terminal, not at both outputs.
            for setting in ["sync_to_monitor=no", "repaint_delay=4", "input_delay=1"] {
                argv.extend(["-o".into(), setting.into()]);
            }
        }
        let font_size = ProjectState::load(&config)
            .map(|s| s.terminal_font_size)
            .unwrap_or(16);
        let pixels = if font_size != 0 {
            Some(f64::from(font_size))
        } else {
            self.typography.map(|t| f64::from(t.millipixels) / 1000.)
        };
        if let Some(pixels) = pixels {
            // The private Wayland output is scale 1 / 96 DPI. Keep the same
            // physical font size as the presenting Kitty, including its zoom.
            argv.extend(["-o".into(), format!("font_size={}", pixels * 0.75)]);
        }
        for setting in self.appearance.kitty_colors() {
            argv.extend(["-o".into(), setting]);
        }
        argv.extend(attach);
        self.desktop_send(DesktopCommand::Launch(Launch {
            name: format!("{}-{pane}", config.workspace),
            command: shell_words::join(argv),
            directory: std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")),
        }));
        self.launched
            .insert((config.workspace, pane), Instant::now());
        self.layout();
    }
    fn visible_panes(&self) -> Vec<(usize, PixelRect)> {
        if !self.cells && (self.viewport.width < 320 || self.viewport.height < 240) {
            return vec![];
        }
        if self.cells {
            return self.cell_visible_panes();
        }
        self.native_pane_geometry()
            .panes
            .into_iter()
            .map(|(id, r)| {
                (
                    self.config.canonical_pane(id),
                    PixelRect::new(r.x, r.y, r.width, r.height),
                )
            })
            .collect()
    }
    fn sidebar_visible(&self) -> bool {
        if self.cells {
            self.cell_sidebar_width() > 0
        } else {
            self.viewport.width >= 600 && !self.sidebar_hidden
        }
    }
    fn shelf_layout(&self) -> crate::shelf::Layout {
        crate::shelf::Layout::with_sidebar(
            self.viewport.width as u16,
            self.viewport.height as u16,
            self.state.space,
            // Slide over the wide terminal. Closing resizes it at the start,
            // opening at the end. Intermediate frames never resize a PTY.
            self.sidebar_hidden || self.sidebar_slide.is_some(),
            self.sidebar_preferred,
        )
    }
    fn layout(&mut self) {
        let panes = self.visible_panes();
        self.desktop_send(DesktopCommand::Restore(
            panes
                .iter()
                .map(|(i, r)| WindowLayout {
                    app_id: app_id(&self.config.workspace, *i),
                    x: i32::from(r.x),
                    y: i32::from(r.y),
                    width: i32::from(r.width),
                    height: i32::from(r.height),
                })
                .collect(),
        ));
        self.desktop_send(DesktopCommand::Visible(
            panes
                .iter()
                .map(|(i, _)| app_id(&self.config.workspace, *i))
                .collect(),
        ));
        if self.state.space != Space::Apps {
            self.desktop_send(DesktopCommand::FocusApp(app_id(
                &self.config.workspace,
                self.config.canonical_pane(self.state.selected()),
            )));
        }
    }
    fn set_space(&mut self, space: Space) {
        if space == Space::Apps && !self.app_view_available {
            return;
        }
        self.release();
        self.state.space = if space == Space::Agent {
            Space::Terminals
        } else {
            space
        };
        if self.config.agent_mux.is_some() {
            self.ensure_sessions();
        }
        if self.state.space == Space::Apps {
            self.reconnect_saved_apps();
        }
        self.hover = None;
        self.layout();
        self.save();
    }
    fn reopen_project(&mut self, config: Config) -> Result<()> {
        self.navigation.load_session_order(&self.config)?;
        ensure!(
            config.collection == self.config.collection,
            "Project belongs to a different collection"
        );
        let id = config.workspace.clone();
        self.navigation.open_project(&id);
        if !self.projects.iter().any(|p| p.workspace == id) {
            self.projects.push(config);
        }
        self.switch_project(&id)?;
        self.sort_projects(false);
        self.navigation.save(&self.navigation_scope)?;
        self.note("Project opened / existing sessions retained".into());
        Ok(())
    }
    fn close_project(&mut self, id: &str) -> Result<()> {
        ensure!(
            self.projects.iter().any(|p| p.workspace == id),
            "Project is not open in this window"
        );
        if self.config.workspace == id {
            if let Some(next) = self
                .projects
                .iter()
                .find(|p| p.workspace != id)
                .map(|p| p.workspace.clone())
            {
                self.switch_project(&next)?;
            } else {
                self.navigation.close_project(id);
                self.navigation.save(&self.navigation_scope)?;
                self.quit = true;
                return Ok(());
            }
        }
        self.navigation.close_project(id);
        self.projects.retain(|p| p.workspace != id);
        self.terminals.retain(|(project, _), _| project != id);
        self.session_monitors.retain(|(project, _), stopped| {
            if project == id {
                stopped.store(true, Ordering::Release);
                false
            } else {
                true
            }
        });
        self.registered.retain(|(project, _)| project != id);
        self.launched.retain(|(project, _), _| project != id);
        self.session_epochs.retain(|(project, _), _| project != id);
        self.health.retain(|(project, _), _| project != id);
        self.sort_projects(false);
        self.navigation.save(&self.navigation_scope)?;
        self.save();
        self.note("Project closed in this window / terminals and agents keep running".into());
        Ok(())
    }
    fn switch_project(&mut self, id: &str) -> Result<()> {
        if id == self.config.workspace {
            return Ok(());
        }
        let config = self
            .projects
            .iter()
            .find(|c| c.workspace == id)
            .context("Project not found")?
            .clone();
        self.switch_space(config)
    }
    fn switch_space(&mut self, config: Config) -> Result<()> {
        if config.workspace == self.config.workspace {
            return Ok(());
        }
        let id = config.workspace.as_str();
        let mut state = self
            .states
            .remove(id)
            .unwrap_or(ProjectState::load_view(&config, &self.controller_id)?);
        state.sync_shared(&config)?;
        let now = crate::navigation::now();
        self.navigation
            .presentation_changed(&self.config.workspace, now);
        self.navigation.presentation_changed(id, now);
        self.release();
        self.save();
        self.states
            .insert(self.config.workspace.clone(), self.state.clone());
        self.active_app = None;
        self.config = config;
        self.state = state;
        if !self.app_view_available && self.state.space == Space::Apps {
            self.state.space = Space::Terminals;
        }
        if let Some(index) = self
            .category_rows()
            .iter()
            .position(|r| r.id == self.config.workspace)
        {
            let size = self.project_page_size.max(1);
            if index < self.project_offset || index >= self.project_offset + size {
                self.project_offset = if index < self.project_offset {
                    index
                } else {
                    index + 1 - size
                };
            }
        }
        self.appearance = crate::settings::Settings::appearance()?;
        crate::shelf::set_soft(self.appearance.soft);
        self.ensure_sessions();
        self.reconnect_saved_apps();
        self.layout();
        self.note(format!(
            "Project {} / sessions retained",
            self.config.workspace
        ));
        Ok(())
    }
    fn apply_theme(&mut self, theme: crate::appearance::Appearance) {
        let reshape = theme.soft != self.appearance.soft;
        self.appearance = theme;
        crate::shelf::set_soft(self.appearance.soft);
        if reshape {
            // Soft themes set the terminal in a card, which changes its size.
            self.layout();
        }
        for terminal in self.terminals.values_mut() {
            terminal.set_palette(&self.appearance);
        }
        let colors = self.appearance.kitty_colors();
        // Claude agents on this theme follow it.
        let _ = crate::claude_theme::install(&self.appearance);
        std::thread::spawn(move || {
            if let Ok(root) = root()
                && let Ok(entries) = fs::read_dir(root)
            {
                for entry in entries.flatten() {
                    let socket = entry.path();
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    if !name.starts_with("kitty-") || !name.ends_with(".sock") {
                        continue;
                    }
                    let _ = std::process::Command::new(
                        std::env::var("STARFLUX_KITTEN").unwrap_or_else(|_| "kitten".into()),
                    )
                    .args([
                        "@",
                        "--to",
                        &format!("unix:{}", socket.display()),
                        "set-colors",
                        "--configured",
                    ])
                    .args(&colors)
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
                }
            }
        });
    }
    fn cycle_theme(&mut self) -> Result<()> {
        let theme = self.appearance.cycle()?;
        let theme = crate::settings::Settings::set_theme(&theme.id)?;
        self.apply_theme(theme);
        Ok(())
    }
    fn osc(&mut self, meta: &str, payload: Option<String>) {
        self.effects_id += 1;
        self.effects.push(ServerMessage::Osc72 {
            id: self.effects_id,
            meta: meta.into(),
            payload,
        });
    }
    fn drop_pane(&self, x: i32, y: i32) -> Option<usize> {
        if x < 0 || y < 0 || self.modal.is_some() || self.context_menu.is_some() || self.git_open {
            return None;
        }
        if self.cells {
            return self.cell_pane_at(x as u16, y as u16);
        }
        let v = self.viewport;
        let point = [
            f64::from(x) * f64::from(v.width) / f64::from(v.columns.max(1)),
            f64::from(y) * f64::from(v.height) / f64::from(v.rows.max(1)),
        ];
        let local = self.view?.to_content(point, false)?;
        if self.state.space == Space::Apps {
            return Some(32);
        }
        self.visible_panes()
            .iter()
            .find(|(_, r)| {
                local[0] >= f64::from(r.x)
                    && local[0] < f64::from(r.x + r.width)
                    && local[1] >= f64::from(r.y)
                    && local[1] < f64::from(r.y + r.height)
            })
            .map(|(id, _)| *id)
    }
    fn drop_message(&mut self, text: &str) -> Result<()> {
        let result = self.drop_message_inner(text);
        if result.is_err() {
            #[cfg(feature = "lossless-canvas")]
            {
                self.remote_drop = None;
            }
            self.receiving = None;
            self.receiving_image = None;
            self.drop_target = None;
            self.drop_stage = None;
            self.hover = None;
            self.osc("t=r:o=0:i=1", None);
        }
        result
    }
    fn drop_message_inner(&mut self, text: &str) -> Result<()> {
        ensure!(text.len() <= 1024 * 1024, "Drop message too large");
        let (header, payload) = text.split_once(';').unwrap_or((text, ""));
        let fields = header
            .split(':')
            .filter_map(|s| s.split_once('='))
            .collect::<std::collections::HashMap<_, _>>();
        let n = |k: &str| {
            fields
                .get(k)
                .and_then(|s| s.parse::<i32>().ok())
                .unwrap_or(-1)
        };
        #[cfg(feature = "lossless-canvas")]
        if self.remote_drop.is_some() && fields.get("t").copied() == Some("r") {
            use starcore::terminal_graphics::drop_receive::Progress;
            match self.remote_drop.as_mut().unwrap().receive(text) {
                Ok(Progress::Chunk) => {}
                Ok(Progress::Next(request)) => self.osc(&request, None),
                Ok(Progress::Complete) => {
                    let incoming = self.remote_drop.take().unwrap();
                    let (stage, paths) = incoming.into_files();
                    let pane = self
                        .receiving
                        .take()
                        .context("Drop destination was lost")?
                        .0;
                    self.drop_stage = Some(stage);
                    self.osc("t=r:o=1:i=1", None);
                    let destination = self.drop_target.take();
                    self.deliver_to(pane, paths, destination);
                }
                Err(error) => {
                    self.remote_drop = None;
                    self.receiving = None;
                    self.drop_target = None;
                    self.osc("t=r:o=0:i=1", None);
                    return Err(error);
                }
            }
            return Ok(());
        }
        match fields.get("t").copied() {
            Some("q") => {
                self.drop_enabled = true;
                self.osc(
                    "t=a:i=1",
                    Some("text/uri-list image/png image/jpeg image/webp image/gif".into()),
                );
                #[cfg(feature = "lossless-canvas")]
                if let Some(identity) =
                    starcore::terminal_graphics::drop_receive::machine_identity()
                {
                    self.osc("t=a:x=1:i=1", Some(identity));
                }
                self.note("Desktop file drops ready · copy to the target session".into());
            }
            Some("m") => {
                if !payload.is_empty() {
                    self.offered = payload.split_whitespace().map(str::to_owned).collect();
                }
                let pane = self.drop_pane(n("x"), n("y"));
                let mime = drop_mime(&self.offered);
                let accepts = mime.is_some() && n("o") & 1 != 0;
                let hover = if accepts { pane } else { None };
                if self.hover != hover {
                    self.hover = hover;
                    self.osc(
                        if hover.is_some() {
                            "t=m:o=1:i=1"
                        } else {
                            "t=m:o=0:i=1"
                        },
                        hover.and_then(|_| mime.map(|(index, _)| self.offered[index].clone())),
                    );
                }
            }
            Some("M") => {
                ensure!(self.transfer.is_none(), "A file transfer is already active");
                if let Some(pane) = self.drop_pane(n("x"), n("y")) {
                    if !payload.is_empty() {
                        self.offered = payload.split_whitespace().map(str::to_owned).collect();
                    }
                    if let Some((index, image)) = drop_mime(&self.offered) {
                        ensure!(
                            self.receiving.is_none(),
                            "A desktop drop is already being received"
                        );
                        self.receiving = Some((pane, vec![]));
                        self.receiving_remote = false;
                        self.receiving_image = image;
                        self.receiving_mime = (index + 1) as u64;
                        self.drop_target = Some((
                            self.config.clone(),
                            self.active_app.as_ref().and_then(|key| {
                                self.app_hosts
                                    .get(key)
                                    .and_then(|h| h.selected.map(|id| (key.clone(), id)))
                            }),
                        ));
                        self.osc(&format!("t=r:x={}:i=1", index + 1), None);
                    } else {
                        self.osc("t=r:o=0:i=1", None);
                    }
                } else {
                    self.osc("t=r:o=0:i=1", None);
                }
                self.hover = None;
            }
            Some("r") | None => {
                if let Some((_, data)) = &mut self.receiving {
                    self.receiving_remote |= n("X") == 1;
                    let chunk = STANDARD.decode(payload).or_else(|_| {
                        base64::engine::general_purpose::STANDARD_NO_PAD.decode(payload)
                    })?;
                    ensure!(
                        data.len() + chunk.len()
                            <= if self.receiving_image.is_some() {
                                32 * 1024 * 1024
                            } else {
                                1024 * 1024
                            },
                        "Drop data exceeds limit"
                    );
                    data.extend(chunk);
                    if payload.is_empty() && n("m") <= 0 {
                        let (pane, data) = self.receiving.take().unwrap();
                        if let Some(extension) = self.receiving_image.take() {
                            let stage = tempfile::Builder::new()
                                .prefix("starflux-image-")
                                .tempdir()?;
                            let path = stage.path().join(format!("dropped-image.{extension}"));
                            fs::write(&path, data)?;
                            self.drop_stage = Some(stage);
                            self.osc("t=r:o=1:i=1", None);
                            let destination = self.drop_target.take();
                            self.deliver_to(pane, vec![path], destination);
                            return Ok(());
                        }
                        let text = String::from_utf8(data)?;
                        // Browser image drags may offer a web URL and image bytes.
                        // Keep file URI lists first so multi-file drops retain every item.
                        if text
                            .lines()
                            .filter(|s| !s.is_empty() && !s.starts_with('#'))
                            .any(|s| !s.starts_with("file://"))
                            && let Some((index, image)) = drop_image_mime(&self.offered)
                        {
                            self.receiving = Some((pane, vec![]));
                            self.receiving_image = image;
                            self.receiving_remote = false;
                            self.receiving_mime = (index + 1) as u64;
                            self.osc(&format!("t=r:x={}:i=1", index + 1), None);
                            return Ok(());
                        }
                        if self.receiving_remote {
                            #[cfg(feature = "lossless-canvas")]
                            {
                                let incoming =
                                    starcore::terminal_graphics::drop_receive::Incoming::new(
                                        &text,
                                        self.receiving_mime,
                                    )?;
                                self.osc(&incoming.request(), None);
                                self.remote_drop = Some(incoming);
                                self.receiving = Some((pane, vec![]));
                                self.note("Receiving dropped files from your computer…".into());
                                return Ok(());
                            }
                            #[cfg(not(feature = "lossless-canvas"))]
                            anyhow::bail!(
                                "Remote file drops require the current STAR/CORE candidate"
                            );
                        }
                        let paths = uri_paths(&text)?;
                        self.osc("t=r:o=1:i=1", None);
                        let destination = self.drop_target.take();
                        self.deliver_to(pane, paths, destination);
                    }
                }
            }
            Some("R") | Some("E") => {
                #[cfg(feature = "lossless-canvas")]
                {
                    self.remote_drop = None;
                }
                self.receiving = None;
                self.drop_target = None;
                self.hover = None;
                self.note(format!("Drop: {payload}"));
            }
            _ => {}
        }
        Ok(())
    }
    fn deliver(&mut self, pane: usize, paths: Vec<PathBuf>) {
        self.deliver_to(pane, paths, None)
    }
    fn deliver_to(
        &mut self,
        pane: usize,
        paths: Vec<PathBuf>,
        destination: Option<(Config, Option<(String, u64)>)>,
    ) {
        if self.transfer.is_some() {
            self.note("A transfer is active; cancel it or wait before dropping again".into());
            return;
        }
        let (frozen_config, frozen_app) = destination.unwrap_or_else(|| {
            (
                self.config.clone(),
                self.active_app.as_ref().and_then(|key| {
                    self.app_hosts
                        .get(key)
                        .and_then(|h| h.selected.map(|id| (key.clone(), id)))
                }),
            )
        });
        let app_target = if pane == 32 {
            frozen_app.and_then(|(key, id)| {
                self.app_hosts
                    .get(&key)
                    .map(|h| (key, h.config.clone(), id))
            })
        } else {
            None
        };
        if pane == 32 && app_target.is_none() {
            self.note("Select an app window before dropping a file".into());
            return;
        }
        let config = app_target
            .as_ref()
            .map(|(_, c, _)| c.clone())
            .unwrap_or(frozen_config);
        if pane != 32 && crate::portfolio_agent::locked(&config.workspace) {
            self.note("Project locked while the portfolio worker runs".into());
            return;
        }
        let dest_pane = if pane == 32 { 1 } else { pane };
        let canceled = Arc::new(AtomicBool::new(false));
        self.transfer = Some(canceled.clone());
        let tx = self.tx.clone();
        self.note(format!(
            "Copying {} file(s) to {}…",
            paths.len(),
            config.host.as_deref().unwrap_or("local")
        ));
        let drop_stage = self.drop_stage.take();
        std::thread::spawn(move || {
            let _drop_stage = drop_stage;
            let result = (|| -> Result<()> {
                let mut references = vec![];
                for path in paths {
                    ensure!(!canceled.load(Ordering::Acquire), "Transfer canceled");
                    let name = path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    let response = config.upload(dest_pane, &path, |count, total| {
                        let _ = tx.try_send(Event::Status(format!(
                            "Copying {name} / {count}/{total} bytes"
                        )));
                        !canceled.load(Ordering::Acquire)
                    })?;
                    references.push(
                        response["path"]
                            .as_str()
                            .context("Host returned no destination")?
                            .to_owned(),
                    );
                }
                ensure!(!canceled.load(Ordering::Acquire), "Transfer canceled");
                if let Some((key, _, window)) = app_target {
                    let uris = references
                        .iter()
                        .map(|p| {
                            format!(
                                "file://{}\r\n",
                                percent_encoding::utf8_percent_encode(p, URI_PATH)
                            )
                        })
                        .collect::<String>();
                    let _ = tx.send(Event::AppDelivered(key, window, uris));
                } else {
                    config.paste(
                        dest_pane,
                        &shell_words::join(references.iter().map(String::as_str)),
                    )?;
                    let _ = tx.send(Event::Delivered(
                        config.workspace,
                        dest_pane,
                        references.join(", "),
                    ));
                }
                Ok(())
            })();
            if let Err(e) = result {
                let _ = tx.send(Event::TransferFailed(format!("File delivery: {e:#}")));
            }
        });
    }
    /// A paste on the presenting computer that named only its own files.
    /// They are delivered like a dropped file when the paste would reach a
    /// pane; otherwise, or when the host has the same paths, the text pasted
    /// goes where any paste goes.
    fn pasted_files(&mut self, rest: &str) -> Result<()> {
        use crate::pasted_files::{Incoming, Message};
        match crate::pasted_files::parse(rest)? {
            Message::Sending => {}
            Message::Busy => {
                self.note("Pasted files are still being sent; paste again when they arrive".into())
            }
            Message::Begin(header) => {
                self.incoming_paste = None;
                let here = header.maybe_here
                    && header
                        .paths
                        .iter()
                        .all(|p| std::path::Path::new(p).is_file());
                if here || !self.paste_reaches_pane() {
                    if !header.text.is_empty() {
                        self.handle_input(Input::Paste { text: header.text });
                    }
                    return Ok(());
                }
                let root = crate::runtime::root()?.join("pasted-files");
                self.incoming_paste = Some(Incoming::begin(&header, &root)?);
                self.note(format!("Receiving {} pasted file(s)…", header.files.len()));
            }
            Message::Data { id, index, bytes } => {
                if let Some(incoming) = self.incoming_paste.as_mut().filter(|i| i.id == id) {
                    incoming.data(index, &bytes)?;
                }
            }
            Message::End(id) => {
                if self.incoming_paste.as_ref().is_some_and(|i| i.id == id) {
                    let (stage, paths) = self.incoming_paste.take().unwrap().finish()?;
                    self.drop_stage = Some(stage);
                    self.deliver(self.state.selected(), paths);
                }
            }
            Message::Failed { id, error } => {
                if self.incoming_paste.as_ref().is_some_and(|i| i.id == id) {
                    self.incoming_paste = None;
                }
                self.note(format!("Pasted files: {error}"));
            }
        }
        Ok(())
    }
    /// A paste now would go to the selected pane, not a dialog, menu or popup.
    fn paste_reaches_pane(&self) -> bool {
        self.popup.is_none()
            && self.modal.is_none()
            && self.context_menu.is_none()
            && !self.git_open
            && self.panel_focus.is_none()
            && (!self.cells || (self.cell_ui.terminal_focus && !self.cells_overlay()))
    }
    fn portfolio_blocks_input(&mut self) -> bool {
        if self.state.space != Space::Apps && crate::portfolio_agent::locked(&self.config.workspace)
        {
            self.note("Project locked while the portfolio worker runs".into());
            return true;
        }
        false
    }
    fn paste(&mut self, text: String) {
        if self.portfolio_blocks_input() {
            return;
        }
        if text.is_empty() {
            return;
        }
        self.navigation
            .touch(&self.config.workspace, crate::navigation::now());
        if self.state.space == Space::Apps {
            self.desktop_input(DesktopInput::Paste {
                text,
                mime: "text/plain;charset=utf-8".into(),
            });
            return;
        }
        if let Some(terminal) = self.terminals.get_mut(&(
            self.config.workspace.clone(),
            self.config.canonical_pane(self.state.selected()),
        )) {
            if let Err(error) = terminal.paste(&text) {
                self.note(format!("Paste: {error:#}"));
            }
            return;
        }
        let config = self.config.clone();
        let pane = self.state.selected();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            if let Err(e) = config.paste(pane, &text) {
                let _ = tx.send(Event::Error(format!("Paste: {e:#}")));
            }
        });
    }
    fn desktop_input(&mut self, input: DesktopInput) {
        if self.state.space == Space::Apps {
            if self.app_keyboard_released
                && matches!(
                    &input,
                    DesktopInput::NamedKey { pressed: true, .. }
                        | DesktopInput::Key { pressed: true, .. }
                        | DesktopInput::Paste { .. }
                )
            {
                let focused = self
                    .active_app
                    .as_ref()
                    .and_then(|k| self.app_hosts.get(k))
                    .and_then(|h| {
                        if h.windows.len() > 1 && !h.focus_known {
                            return Some(Err(anyhow::anyhow!(
                                "Click or select an app window to resume keyboard input"
                            )));
                        }
                        h.selected
                            .map(|window| h.client.send(AppRequest::Focus { window }))
                    });
                match focused {
                    Some(Ok(())) => self.app_keyboard_released = false,
                    Some(Err(e)) => {
                        self.note(format!("App focus: {e:#}"));
                        return;
                    }
                    None => {}
                }
            }
            if !self.app_pointer_modifiers.forward(&input) {
                return;
            }
            if matches!(&input, DesktopInput::Button { pressed: true, .. }) {
                self.app_keyboard_released = false;
                if let Some(host) = self
                    .active_app
                    .as_ref()
                    .and_then(|k| self.app_hosts.get_mut(k))
                {
                    host.focus_known = host.windows.len() == 1;
                }
            }
            if let Some(host) = self.active_app.as_ref().and_then(|k| self.app_hosts.get(k))
                && let Err(e) = host.client.send(AppRequest::Input { input })
            {
                self.note(e.to_string());
            }
        } else {
            self.desktop_send(DesktopCommand::Input(input));
        }
    }
    fn copy_kitty_selection(&self, target: (String, usize)) {
        let serial = self.selection_serial;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            // Wayland pointer delivery is asynchronous to Kitty's control socket.
            std::thread::sleep(Duration::from_millis(25));
            for _ in 0..4 {
                match crate::kitty_selection::read(&target.0, target.1) {
                    Ok(text) if !text.is_empty() => {
                        let _ = tx.send(Event::Selected(serial, text));
                        return;
                    }
                    Ok(_) => std::thread::sleep(Duration::from_millis(20)),
                    Err(_) => return,
                }
            }
        });
    }
    fn embedded(&mut self, kind: EmbeddedKind) {
        if matches!(
            &kind,
            EmbeddedKind::Key {
                phase: KeyPhase::Press | KeyPhase::Repeat,
                ..
            } | EmbeddedKind::Text { .. }
        ) {
            self.navigation
                .touch(&self.config.workspace, crate::navigation::now());
        }
        if let EmbeddedKind::Pointer {
            action,
            button,
            position,
            modifiers,
        } = &kind
            && self.state.space != Space::Apps
            && self.modal.is_none()
        {
            let panes = self.visible_panes();
            let separator = self
                .native_pane_geometry()
                .dividers
                .iter()
                .any(|d| d.rect.contains(*position));
            if self.pane_drag.is_none() && !(action == "down" && separator) {
                if action == "down" && *button == 0 && *modifiers == 0 {
                    self.selection_serial = self.selection_serial.wrapping_add(1);
                    self.selection_target = panes
                        .iter()
                        .find(|(_, r)| {
                            position[0] >= f64::from(r.x)
                                && position[0] < f64::from(r.x + r.width)
                                && position[1] >= f64::from(r.y)
                                && position[1] < f64::from(r.y + r.height)
                        })
                        .map(|(pane, _)| (self.config.workspace.clone(), *pane));
                    if let Some((project, pane)) = &self.selection_target {
                        if self.state.space == Space::Terminals {
                            self.state.select_terminal(*pane);
                        }
                        self.desktop_send(DesktopCommand::FocusApp(app_id(project, *pane)));
                    }
                }
                let (events, copied) = self.text_gesture.route(crate::selection::Pointer {
                    action: action.clone(),
                    button: *button,
                    position: *position,
                    modifiers: *modifiers,
                });
                for event in events {
                    self.embedded_raw(EmbeddedKind::Pointer {
                        action: event.action,
                        button: event.button,
                        position: event.position,
                        modifiers: event.modifiers,
                    });
                }
                if copied
                    && self.desktop.is_some()
                    && let Some(target) = self.selection_target.take()
                {
                    self.copy_kitty_selection(target);
                }
                return;
            }
        }
        self.embedded_raw(kind);
    }
    fn embedded_raw(&mut self, kind: EmbeddedKind) {
        if matches!(&kind, EmbeddedKind::Key { .. } | EmbeddedKind::Text { .. })
            && self.portfolio_blocks_input()
        {
            return;
        }
        if matches!(&kind, EmbeddedKind::Key { .. } | EmbeddedKind::Text { .. }) {
            self.last_typing = Instant::now();
        }
        if self.modal.is_some() {
            if matches!(kind, EmbeddedKind::ReleaseAll) {
                self.release()
            }
            return;
        }
        if self.desktop.is_none() && self.state.space != Space::Apps {
            self.direct_input(kind);
            return;
        }
        // Terminals shown through the desktop get keys from it, not from
        // direct input, so a screenshot paste is taken here first.
        if self.clipboard_image_key(&kind) {
            return;
        }
        match kind {
            EmbeddedKind::Pointer {
                action,
                button,
                position,
                modifiers,
            } => {
                if self.pane_divider_input(&action, button, position, self.native_pane_geometry()) {
                    return;
                }
                if action == "down"
                    && self.state.space != Space::Apps
                    && let Some((pane, _)) = self.visible_panes().into_iter().find(|(_, r)| {
                        position[0] >= f64::from(r.x)
                            && position[0] < f64::from(r.x + r.width)
                            && position[1] >= f64::from(r.y)
                            && position[1] < f64::from(r.y + r.height)
                    })
                {
                    if self.state.space == Space::Terminals {
                        self.state.select_terminal(pane);
                    }
                    self.desktop_send(DesktopCommand::FocusApp(app_id(
                        &self.config.workspace,
                        pane,
                    )));
                }
                self.desktop_input(DesktopInput::Modifiers { modifiers });
                self.desktop_input(DesktopInput::Motion {
                    x: position[0],
                    y: position[1],
                });
                if action == "down" || action == "up" {
                    self.desktop_input(DesktopInput::Button {
                        button: match button {
                            1 => 273,
                            2 => 274,
                            _ => 272,
                        },
                        pressed: action == "down",
                    });
                }
                if action.starts_with("scroll_") {
                    self.desktop_input(DesktopInput::Scroll {
                        x: if action == "scroll_left" {
                            -1.
                        } else if action == "scroll_right" {
                            1.
                        } else {
                            0.
                        },
                        y: if action == "scroll_up" {
                            -1.
                        } else if action == "scroll_down" {
                            1.
                        } else {
                            0.
                        },
                    });
                }
            }
            EmbeddedKind::Key {
                code,
                phase,
                modifiers,
            } => self.desktop_input(DesktopInput::NamedKey {
                code,
                pressed: phase != KeyPhase::Release,
                modifiers,
            }),
            EmbeddedKind::Text { text } => self.paste(text),
            EmbeddedKind::ReleaseAll => self.release(),
        }
    }
    /// Ctrl+V with a screenshot on the clipboard: the pane's program may have
    /// no desktop session (an owner started from a console or an SSH login,
    /// an SSH host), so deliver the image as a staged file, like a dropped
    /// one. Returns whether the key was taken; its repeats and release are
    /// taken too, so no stray Ctrl+V reaches the program.
    fn clipboard_image_key(&mut self, kind: &EmbeddedKind) -> bool {
        let EmbeddedKind::Key {
            code,
            phase,
            modifiers,
        } = kind
        else {
            return false;
        };
        if !code.eq_ignore_ascii_case("char:v") {
            return false;
        }
        // Text terminals report no releases, so a new press always counts.
        if self.clipboard_key_held && *phase != KeyPhase::Press {
            if *phase == KeyPhase::Release {
                self.clipboard_key_held = false;
            }
            return true;
        }
        self.clipboard_key_held = false;
        if *phase != KeyPhase::Press
            || modifiers & 7 != 2
            || self.state.space != Space::Terminals
            || self.transfer.is_some()
        {
            return false;
        }
        let Some((data, extension)) = crate::clipboard_image::read() else {
            return false;
        };
        self.clipboard_key_held = true;
        let pane = self.config.canonical_pane(self.state.selected());
        let staged = tempfile::Builder::new()
            .prefix("starflux-clipboard-")
            .tempdir()
            .and_then(|stage| {
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or_default();
                let path = stage.path().join(format!("clipboard-{stamp}.{extension}"));
                fs::write(&path, data)?;
                Ok((stage, path))
            });
        match staged {
            Ok((stage, path)) => {
                self.drop_stage = Some(stage);
                self.deliver(pane, vec![path]);
            }
            Err(error) => self.note(format!("Clipboard image: {error:#}")),
        }
        true
    }
    fn direct_input(&mut self, kind: EmbeddedKind) {
        if matches!(&kind, EmbeddedKind::Key { .. } | EmbeddedKind::Text { .. })
            && self.portfolio_blocks_input()
        {
            return;
        }
        if self.clipboard_image_key(&kind) {
            return;
        }
        if let EmbeddedKind::Pointer {
            action, position, ..
        } = &kind
        {
            let panes = self.visible_panes();
            let button = if let EmbeddedKind::Pointer { button, .. } = &kind {
                *button
            } else {
                0
            };
            if self.pane_divider_input(action, button, *position, self.native_pane_geometry()) {
                return;
            }
            if action == "down"
                && self.state.space == Space::Terminals
                && let Some((pane, _)) = panes.iter().find(|(_, r)| {
                    position[0] >= f64::from(r.x)
                        && position[0] < f64::from(r.x + r.width)
                        && position[1] >= f64::from(r.y)
                        && position[1] < f64::from(r.y + r.height)
                })
            {
                self.state.select_terminal(*pane);
            }
        }
        let pane = if let EmbeddedKind::Pointer {
            action, position, ..
        } = &kind
            && (action.starts_with("scroll_") || (action == "move" && !self.text_gesture.active()))
        {
            self.visible_panes()
                .into_iter()
                .find(|(_, rect)| {
                    position[0] >= f64::from(rect.x)
                        && position[0] < f64::from(rect.x + rect.width)
                        && position[1] >= f64::from(rect.y)
                        && position[1] < f64::from(rect.y + rect.height)
                })
                .map(|(pane, _)| pane)
                .unwrap_or_else(|| self.config.canonical_pane(self.state.selected()))
        } else {
            self.config.canonical_pane(self.state.selected())
        };
        let rect = self
            .visible_panes()
            .into_iter()
            .find(|(p, _)| *p == pane)
            .map(|(_, r)| r);
        let Some(terminal) = self
            .terminals
            .get_mut(&(self.config.workspace.clone(), pane))
        else {
            return;
        };
        let result = match kind {
            EmbeddedKind::Key {
                code,
                phase,
                modifiers,
            } if phase != KeyPhase::Release => terminal.key(&code, modifiers),
            EmbeddedKind::Text { text } => terminal.paste(&text),
            EmbeddedKind::Pointer {
                action,
                button,
                position,
                modifiers,
            } => {
                if let Some(r) = rect {
                    terminal.pane_pointer(
                        self.scroll_speeds,
                        self.health
                            .get(&(self.config.workspace.clone(), pane))
                            .and_then(|h| h["agent"].as_str()),
                        if action == "drag" { "move" } else { &action },
                        button,
                        [position[0] - f64::from(r.x), position[1] - f64::from(r.y)],
                        modifiers,
                    )
                } else {
                    Ok(())
                }
            }
            EmbeddedKind::ReleaseAll => {
                terminal.release();
                self.pane_drag = None;
                Ok(())
            }
            _ => Ok(()),
        };
        if let Err(error) = result {
            self.note(format!("Terminal input: {error:#}"));
        }
    }
    fn open_prompt(&mut self, kind: Prompt) {
        self.release();
        self.context_menu = None;
        let field = |name: &str, text: String| {
            (
                name.into(),
                TextInput::single().with_max_chars(2048).with_text(text),
            )
        };
        let directory = self.config.directory.clone().unwrap_or_else(|| {
            std::env::current_dir()
                .unwrap_or_default()
                .display()
                .to_string()
        });
        let fields = match &kind {
            Prompt::WorkerNetwork(r) => vec![
                field(
                    "Trusted local Codex project · new workers only",
                    r.directory.clone(),
                ),
                field(
                    "All networks and local sockets, beyond Nix · type trust or revoke",
                    String::new(),
                ),
            ],
            Prompt::WorkerNix(r) if r.package.is_some() => {
                let ([_, source, status, nix, args], _) = r.package.as_ref().unwrap();
                vec![
                    field(
                        &format!("{} · .#starflux · {status}", r.id),
                        r.directory.clone(),
                    ),
                    field("Pinned executable", nix.clone()),
                    field("Fixed arguments", args.clone()),
                    field(
                        "Source SHA-256 · review expires in 5 minutes",
                        source.clone(),
                    ),
                    field("Type build to approve this package once", String::new()),
                ]
            }
            Prompt::WorkerNix(r) => vec![
                field(
                    &format!(
                        "{} · Trust this directory for local Codex workers only",
                        r.id
                    ),
                    r.directory.clone(),
                ),
                field(
                    &format!(
                        "flake.nix {} · lock {} · Type prepare, disable or review",
                        &r.pins[0][..10],
                        &r.pins[1][..10]
                    ),
                    String::new(),
                ),
            ],
            Prompt::Preview(request) => vec![
                field(
                    "Workspace (1–99)",
                    request
                        .as_ref()
                        .and_then(|r| r.workspace())
                        .unwrap_or(2)
                        .to_string(),
                ),
                field(
                    "Main display (blank only for one display)",
                    std::env::var("STARFLUX_PREVIEW_MAIN").unwrap_or_default(),
                ),
            ],
            Prompt::Category(id, _, _) => vec![field(
                "Portfolio name",
                id.as_ref()
                    .and_then(|id| self.category_catalog.groups.iter().find(|g| g.id == *id))
                    .map(|g| g.name.clone())
                    .unwrap_or_default(),
            )],
            Prompt::InstallPlugin(_) => vec![
                field("GitHub owner/repository or Git URL", String::new()),
                field(
                    "Version / tag / branch / commit (blank: HEAD)",
                    String::new(),
                ),
                field(
                    "Package subdirectory (blank: repository root)",
                    String::new(),
                ),
            ],
            Prompt::UpdatePlugin(_, _, reference) => {
                vec![field("Version / tag / branch / commit", reference.clone())]
            }
            Prompt::UninstallPlugin(_, _) => vec![field(
                "Type UNINSTALL to remove managed versions; logs/settings remain",
                String::new(),
            )],
            Prompt::PluginLink => vec![field("URL to open with a plugin", String::new())],
            Prompt::LinkPlugin(_) => {
                vec![field("Plugin directory on this controller", String::new())]
            }
            Prompt::AttentionSearch => vec![field(
                "Search project, session, host, source or conversation",
                self.attention_query.search.clone(),
            )],
            Prompt::NotificationRetention(s) => vec![
                field(
                    "Retention days (0: no age expiry)",
                    s.retention_days.to_string(),
                ),
                field(
                    "Maximum items per project (10–50000)",
                    s.max_items_per_project.to_string(),
                ),
            ],
            Prompt::Machine(machine) => vec![
                field(
                    "Machine label",
                    machine
                        .as_ref()
                        .map(|m| m.label.clone())
                        .unwrap_or_default(),
                ),
                field(
                    "SSH target / alias",
                    machine
                        .as_ref()
                        .map(|m| m.target.clone())
                        .or_else(|| self.config.host.clone())
                        .unwrap_or_default(),
                ),
                field(
                    "OpenSSH config file (blank: default)",
                    machine
                        .as_ref()
                        .map(|m| m.ssh_config.clone())
                        .unwrap_or_else(|| self.config.ssh_config.clone())
                        .map(|p| p.display().to_string())
                        .unwrap_or_default(),
                ),
                field(
                    "Remote STAR/FLUX executable",
                    machine
                        .as_ref()
                        .map(|m| m.remote_executable.clone())
                        .unwrap_or_else(crate::runtime::default_desktop_helper),
                ),
                field(
                    "Remote workspace (blank: remote default)",
                    machine
                        .as_ref()
                        .and_then(|m| m.workspace.clone())
                        .unwrap_or_default(),
                ),
            ],
            Prompt::MachineProject(_) => vec![
                field("New project identity", String::new()),
                field("Directory on SSH host", "~".into()),
            ],
            Prompt::CreateWorktree(_) => vec![
                field("New branch", String::new()),
                field(
                    "Worktree path on project host (blank: sibling directory)",
                    String::new(),
                ),
                field("Base commit / branch", "HEAD".into()),
            ],
            Prompt::RemoveWorktree(_, target) => vec![field(
                &format!(
                    "Clean / no running programs. Type REMOVE: {}",
                    target["path"].as_str().unwrap_or("")
                ),
                String::new(),
            )],
            Prompt::Sessions(_) => vec![field("Search sessions", String::new())],
            Prompt::NewSession => vec![
                field("Session name", String::new()),
                field("First project directory", directory.clone()),
            ],
            Prompt::RenameSession(_, name) => vec![field("Session name", name.clone())],
            Prompt::DeleteSession(_) => vec![field(
                "Stops owned terminals/apps; preserves tmux/agent-multiplexer sources. Type DELETE",
                String::new(),
            )],
            Prompt::RecoverTerminal(_, pane, _) => vec![field(
                if self.native_owner_recovery_supported(*pane) {
                    "Owner ended; tree retirement verified. Type RECOVER to open a fresh shell"
                } else if self.native_pending_recovery_supported(*pane) {
                    "Cancels the unstarted launch. Type RECOVER to open a fresh shell"
                } else {
                    "Stops this pane's program. Type RECOVER to return to a shell"
                },
                String::new(),
            )],
            Prompt::TerminateTerminal(_, pane, _, _) => vec![field(
                &format!("Pane {} · {}", pane + 1, self.terminal_label(*pane)),
                String::new(),
            )],
            Prompt::Deliver => vec![field("File path on this workspace host", String::new())],
            Prompt::ProjectLocation(project) => vec![field(
                if project.host.is_some() {
                    "Directory on SSH host · new sessions only"
                } else {
                    "Project directory · new sessions only"
                },
                project.directory.clone().unwrap_or_default(),
            )],
            Prompt::RenameProject(id) => vec![field(
                "Project display name",
                self.projects
                    .iter()
                    .find(|p| &p.workspace == id)
                    .map(|p| p.label.as_deref().unwrap_or(&p.workspace))
                    .unwrap_or(id)
                    .to_owned(),
            )],
            Prompt::RenameTab(id) => vec![field("Terminal tab name", self.terminal_label(*id))],
            Prompt::RenameAgent(id) => vec![field("Agent name", self.agent_label(*id))],
            Prompt::Launch => vec![
                field("Application command and arguments", String::new()),
                field("Working directory on the app host", directory),
                field(
                    "App host / local or an SSH alias",
                    self.config.host.clone().unwrap_or("local".into()),
                ),
                field(
                    "S T A R / F L U X helper on SSH host",
                    self.config.desktop_helper.clone(),
                ),
            ],
            Prompt::RunCommand => vec![
                field("Project app command", self.state.app_command.clone()),
                field("Project directory", directory),
            ],
            Prompt::Project => vec![
                field("Project name (new or saved)", String::new()),
                field("Project host / local or an SSH alias", "local".into()),
                field("Project directory on that host", directory),
                field(
                    "Portfolio / an existing or new name; empty leaves it Unassigned",
                    String::new(),
                ),
            ],
        };
        let catalog = matches!(kind, Prompt::Launch).then(|| Catalog {
            source: String::new(),
            changed: Instant::now(),
            requested: false,
            apps: vec![],
            query: TextInput::single().with_max_chars(256),
            selected: 0,
            offset: 0,
            focused: true,
            visible: true,
            status: "Loading system apps…".into(),
        });
        let sessions = if let Prompt::Sessions(external) = &kind {
            Some(*external)
        } else {
            None
        };
        self.modal = Some(Modal {
            selected: usize::from(matches!(kind, Prompt::WorkerNetwork(_))),
            kind,
            catalog,
            fields,
            error: String::new(),
            sessions: None,
        });
        if let Some(external) = sessions {
            self.load_session_entries(external);
        }
    }
    fn refresh_applications(&mut self) {
        let Some(modal) = self.modal.as_mut() else {
            return;
        };
        let Some(catalog) = modal.catalog.as_mut() else {
            return;
        };
        let host = modal.fields[2].1.text().trim().to_owned();
        let helper = modal.fields[3].1.text().trim().to_owned();
        let source = format!("{host}\n{helper}");
        if source != catalog.source {
            if catalog
                .apps
                .iter()
                .any(|a| a.command == modal.fields[0].1.text())
            {
                modal.fields[0].1 = TextInput::single().with_max_chars(2048);
            }
            catalog.source = source.clone();
            catalog.changed = Instant::now();
            catalog.requested = false;
            catalog.apps.clear();
            catalog.selected = 0;
            catalog.offset = 0;
            catalog.status = format!("Loading apps / {host}…");
        }
        if catalog.requested || catalog.changed.elapsed() < Duration::from_millis(350) {
            return;
        }
        catalog.requested = true;
        let token = catalog.changed;
        let mut config = self.config.clone();
        config.host = if host.is_empty() || host == "local" {
            None
        } else {
            Some(host)
        };
        config.desktop_helper = helper;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = config
                .validate()
                .and_then(|_| crate::applications::on_host(&config))
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(Event::Applications(source, token, result));
        });
    }
    fn choose_application(&mut self, index: usize) {
        let Some(modal) = self.modal.as_mut() else {
            return;
        };
        let Some(catalog) = modal.catalog.as_mut() else {
            return;
        };
        let matches = catalog.matches();
        catalog.selected = index.min(matches.len().saturating_sub(1));
        if let Some(app) = matches
            .get(catalog.selected)
            .and_then(|i| catalog.apps.get(*i))
        {
            modal.fields[0].1 = TextInput::single()
                .with_max_chars(2048)
                .with_text(app.command.clone());
        } else {
            modal.fields[0].1 = TextInput::single().with_max_chars(2048);
        }
        let rows = crate::shelf::application_rows(self.viewport.height as u16);
        if catalog.selected < catalog.offset {
            catalog.offset = catalog.selected;
        }
        if catalog.selected >= catalog.offset + rows {
            catalog.offset = catalog.selected + 1 - rows;
        }
    }
    fn launch_app(&mut self, config: Config, command: String, directory: String) -> Result<()> {
        ensure!(
            self.app_view_available,
            "App view is unavailable in this presentation"
        );
        ensure!(!command.trim().is_empty(), "Enter an application command");
        let args = shell_words::split(&command)?;
        ensure!(!args.is_empty(), "Enter an application command");
        let base = crate::saved(&config.workspace).unwrap_or_else(|_| config.clone());
        crate::worktrees::mark_app_launch(&base)?;
        let key = self.connect_app(config.clone())?;
        self.app_hosts[&key].client.send(AppRequest::Launch {
            launch: Launch {
                name: args[0].clone(),
                command,
                directory: PathBuf::from(&directory),
            },
        })?;
        if !self.state.app_targets.iter().any(|t| t.host == config.host) {
            self.state.app_targets.push(AppTarget {
                host: config.host.clone(),
                directory,
                helper: config.desktop_helper.clone(),
            });
        }
        self.active_app = Some(key);
        self.set_space(Space::Apps);
        self.note(format!(
            "Starting app on {}…",
            config.host.as_deref().unwrap_or("local")
        ));
        Ok(())
    }
    fn accept_prompt(&mut self) -> Result<()> {
        self.submit_prompt(false)
    }
    fn submit_prompt(&mut self, end_terminal: bool) -> Result<()> {
        if end_terminal
            && !matches!(
                self.modal.as_ref().map(|m| &m.kind),
                Some(Prompt::TerminateTerminal(..))
            )
        {
            return Ok(());
        }
        if self.modal.as_ref().is_some_and(|m| m.sessions.is_some()) {
            self.session_action("sessions:choose")?;
            return Ok(());
        }
        let modal = self.modal.take().context("No dialog is open")?;
        let values: Vec<String> = modal
            .fields
            .iter()
            .map(|(_, f)| f.text().trim().to_owned())
            .collect();
        let mut created = None;
        let result = (|| -> Result<()> {
            match &modal.kind {
                Prompt::WorkerNetwork(review) => {
                    ensure!(values[0] == review.directory, "Project path changed");
                    review.set_network(&crate::project_state::data_root()?, &values[1])?;
                    self.note(format!("{} · worker network choice saved", review.id));
                }
                Prompt::WorkerNix(review) => {
                    ensure!(values[0] == review.directory, "Project path changed");
                    if review.package.is_none() && values[1] == "review" {
                        self.open_prompt(Prompt::WorkerNix(Box::new(review.package_review()?)));
                        return Ok(());
                    }
                    let build = review.package.is_some();
                    if let Some(([_, source, _, nix, args], _)) = &review.package {
                        ensure!(
                            &values[1] == nix && &values[2] == args && &values[3] == source,
                            "Review changed. Reopen Nix workers"
                        );
                    }
                    let mut cmd = review.command(values.last().unwrap())?;
                    let id = review.id.clone();
                    let disable = values[1] == "disable";
                    let tx = self.tx.clone();
                    std::thread::Builder::new().spawn(move || {
                        let result = match cmd.status() {
                            Ok(status) if status.success() && build => ".#starflux succeeded",
                            _ if build => ".#starflux failed or review changed",
                            Ok(status) if status.success() && disable => "disabled",
                            Ok(status) if status.success() => "ready for new delegations",
                            _ => "failed · check project lock, pins, desktop Nix daemon and build logs",
                        };
                        let _ = tx.send(Event::Status(format!("{id} · Nix workers {result}")));
                    })?;
                    self.note("Updating Nix workers…".into());
                }
                Prompt::Preview(request) => {
                    ensure!(
                        request.is_some()
                            || crate::portfolio_agent::is_space(&self.config.workspace),
                        "Open a portfolio first"
                    );
                    ensure!(
                        !self.preview.starts_with("Pending"),
                        "Preview already pending"
                    );
                    let workspace = preview_placement(&values[0], &values[1])?;
                    let monitor = values[1].clone();
                    let mut command = preview_command(workspace, &monitor)?;
                    let tx = self.tx.clone();
                    let dispatch = move || -> Result<()> {
                        std::thread::Builder::new().spawn(move || {
                            let result = command
                                .output()
                                .map_err(|_| "Check host launcher availability".to_owned())
                                .and_then(|output| preview_result(output, workspace, &monitor));
                            let _ = tx.send(Event::Preview(
                                result.unwrap_or_else(|e| format!("Failed · {e}")),
                            ));
                        })?;
                        Ok(())
                    };
                    if let Some(r) = request {
                        r.decide(&self.config, Some(dispatch))?;
                    } else {
                        dispatch()?;
                    }
                    self.preview = format!(
                        "Pending · checking viewer placement · workspace {}",
                        values[0]
                    );
                }
                Prompt::Category(id, revision, project) => {
                    let name = values[0].clone();
                    self.category_catalog =
                        crate::categories::Catalog::edit(&self.config, *revision, |c| {
                            c.name(id.as_deref(), &name)?;
                            if let Some(project) = project {
                                let id = c.groups.last().context("Missing portfolio")?.id.clone();
                                c.assign(project, &id)?;
                            }
                            Ok(())
                        })?;
                    self.reload_categories();
                }
                Prompt::InstallPlugin(revision) => {
                    let repository = values[0].clone();
                    let reference = values[1].clone();
                    let directory = values[2].clone();
                    let revision = revision.clone();
                    self.plugin_request("list".into(), move || {
                        crate::plugin_packages::install(
                            &repository,
                            &reference,
                            &directory,
                            &revision,
                        )
                    });
                    self.plugin_loading("Fetching and inspecting Git source / installed disabled…");
                }
                Prompt::UpdatePlugin(plugin, revision, _) => {
                    let plugin = plugin.clone();
                    let reference = values[0].clone();
                    let revision = revision.clone();
                    let tx = self.tx.clone();
                    self.plugin_request(format!("plugin:{plugin}"), move || {
                        let result =
                            crate::plugin_packages::update(&plugin, Some(&reference), &revision)?;
                        if result["unchanged"] == true {
                            let _ = tx.send(Event::Status(format!(
                                "{plugin} is already up to date; it stays as it was"
                            )));
                        }
                        Ok(result)
                    });
                    self.plugin_loading("Fetching version / existing jobs keep their files…");
                }
                Prompt::UninstallPlugin(plugin, revision) => {
                    ensure!(
                        values[0] == "UNINSTALL",
                        "Type UNINSTALL to remove this managed package"
                    );
                    let plugin = plugin.clone();
                    let revision = revision.clone();
                    self.plugin_request("list".into(), move || {
                        crate::plugin_packages::uninstall(&plugin, &revision)
                    });
                }
                Prompt::PluginLink => {
                    let url = values[0].clone();
                    let project = crate::plugins::project(&self.config);
                    self.plugin_request("links".into(), move || {
                        let mut result = crate::plugin_links::resolve(&url, 0, 16)?;
                        result["project"] = json!(project);
                        Ok(result)
                    });
                }
                Prompt::LinkPlugin(revision) => {
                    let path = values[0].clone();
                    let revision = revision.clone();
                    self.plugin_request("list".into(), move || {
                        crate::plugins::link(&path, &revision).map(|_| json!({}))
                    });
                }
                Prompt::AttentionSearch => {
                    self.attention_query.search = values[0].clone();
                    self.attention_query.offset = 0;
                    self.attention_load(false)?;
                }
                Prompt::NotificationRetention(settings) => {
                    let mut s = settings.clone();
                    s.retention_days = values[0]
                        .parse()
                        .context("Enter retention days as a whole number")?;
                    s.max_items_per_project = values[1]
                        .parse()
                        .context("Enter an item limit as a whole number")?;
                    crate::notifications::save(s, &settings.revision)?;
                    self.attention_action("attention:settings")?;
                }
                Prompt::Machine(old) => {
                    let machine = crate::machines::save(crate::machines::Save {
                        id: old.as_ref().map(|m| m.id.clone()),
                        expected_revision: old.as_ref().map(|m| m.revision.clone()),
                        label: values[0].clone(),
                        target: values[1].clone(),
                        ssh_config: (!values[2].is_empty()).then(|| PathBuf::from(&values[2])),
                        remote_executable: values[3].clone(),
                        workspace: (!values[4].is_empty()).then(|| values[4].clone()),
                        enabled: old.as_ref().is_none_or(|m| m.enabled),
                    })?;
                    self.machine_details(machine);
                    self.note("Machine saved / choose Test connection to verify SSH setup".into());
                }
                Prompt::MachineProject(machine) => {
                    let config = crate::machines::create_project(
                        machine,
                        &values[0],
                        &values[1],
                        self.config.collection.clone(),
                        &self.config.theme,
                    )?;
                    self.reopen_project(config)?;
                }
                Prompt::CreateWorktree(config) => self.create_worktree(
                    config.clone(),
                    values[0].clone(),
                    values[1].clone(),
                    values[2].clone(),
                ),
                Prompt::RemoveWorktree(config, target) => {
                    ensure!(
                        values[0] == "REMOVE",
                        "Type REMOVE to remove the clean worktree"
                    );
                    self.remove_worktree(config.clone(), target.clone());
                }
                Prompt::Sessions(_) => anyhow::bail!("Choose a session from the list"),
                Prompt::NewSession => {
                    let config =
                        crate::session_catalog::create(&values[0], &values[1], &self.config.theme)?;
                    self.open_session(config)?;
                }
                Prompt::RenameSession(id, expected) => {
                    crate::session_catalog::rename(id, expected, &values[0])?;
                    self.note("Session renamed".into());
                }
                Prompt::DeleteSession(id) => {
                    ensure!(
                        values[0] == "DELETE",
                        "Type DELETE to stop owned programs and delete this session"
                    );
                    self.delete_session(id)?;
                }
                Prompt::TerminateTerminal(project, pane, epoch, identity) => {
                    ensure!(
                        end_terminal || values[0] == "TERMINATE",
                        "Choose End terminal or press Ctrl+Enter"
                    );
                    ensure!(
                        project == &self.config.workspace
                            && self.state.terminal_epochs.get(pane) == epoch.as_ref(),
                        "Terminal changed; reopen its menu"
                    );
                    let (config, pane, epoch, identity, tx) = (
                        self.config.clone(),
                        *pane,
                        epoch.clone(),
                        *identity,
                        self.tx.clone(),
                    );
                    self.release();
                    self.note("Terminating terminal…".into());
                    std::thread::spawn(move || {
                        let result = config.terminate_terminal(pane, epoch.as_deref(), identity);
                        let _ = tx.send(match result {
                            Ok(config) => Event::Terminated(Box::new(config), pane, epoch),
                            Err(e) => Event::Error(format!("Terminate terminal: {e:#}")),
                        });
                    });
                }
                Prompt::RecoverTerminal(project, pane, epoch) => {
                    ensure!(
                        values[0] == "RECOVER",
                        "Type RECOVER to stop the program in this pane"
                    );
                    ensure!(
                        project == &self.config.workspace,
                        "Project changed; reopen recovery from the tab menu"
                    );
                    ensure!(
                        self.state.terminal_epochs.get(pane) == epoch.as_ref(),
                        "Terminal changed; reopen recovery from the tab menu"
                    );
                    let config = self.config.clone();
                    let pane = *pane;
                    let epoch = epoch.clone();
                    let tx = self.tx.clone();
                    self.release();
                    self.note("Recovering terminal…".into());
                    std::thread::spawn(move || {
                        let result = config.recover(pane, epoch.as_deref());
                        let _ = tx.send(match result {
                            Ok(config) => Event::Recovered(Box::new(config), pane),
                            Err(error) => Event::Error(format!("Recover terminal: {error:#}")),
                        });
                    });
                }
                Prompt::Deliver => {
                    let path = PathBuf::from(&values[0]);
                    ensure!(
                        path.is_file(),
                        "Enter an existing regular file on the workspace host"
                    );
                    self.deliver(self.state.selected(), vec![path]);
                }
                Prompt::ProjectLocation(original) => {
                    let config = project_state::relocate(original, &values[0])?;
                    if let Some(project) = self
                        .projects
                        .iter_mut()
                        .find(|p| p.workspace == config.workspace)
                    {
                        *project = config.clone();
                    }
                    if self.config.workspace == config.workspace {
                        self.config = config;
                        self.refresh_git(true);
                    }
                    self.reload_categories();
                    self.note("Location saved · running terminals kept their directories".into());
                }
                Prompt::RenameProject(id) => {
                    project_state::validate_label(&values[0])?;
                    let mut config = self
                        .projects
                        .iter()
                        .find(|c| &c.workspace == id)
                        .context("Project no longer exists")?
                        .clone();
                    config.label = Some(values[0].clone());
                    let state = if id == &self.config.workspace {
                        self.state.clone()
                    } else {
                        self.states
                            .get(id)
                            .cloned()
                            .unwrap_or(ProjectState::load(&config)?)
                    };
                    state.save(&config)?;
                    starcore::fs::write_private(
                        &crate::runtime::config_path(id)?,
                        &serde_json::to_vec_pretty(&config)?,
                    )?;
                    if id == &self.config.workspace {
                        self.config = config.clone();
                    }
                    if let Some(project) = self.projects.iter_mut().find(|c| &c.workspace == id) {
                        *project = config;
                    }
                    self.note("Project renamed / sessions retained".into());
                }
                Prompt::RenameAgent(id) => {
                    project_state::validate_label(&values[0])?;
                    ensure!(
                        self.state.agent_ids().contains(id),
                        "Agent no longer exists"
                    );
                    let mut state = self.state.clone();
                    state.agent_labels.insert(*id, values[0].clone());
                    state.save(&self.config)?;
                    self.state = state;
                }
                Prompt::RenameTab(id) => {
                    project_state::validate_label(&values[0])?;
                    ensure!(
                        self.state.terminal_ids().contains(id),
                        "Terminal no longer exists"
                    );
                    let mut state = self.state.clone();
                    state.terminal_labels.insert(*id, values[0].clone());
                    state.save(&self.config)?;
                    self.state = state;
                    self.note("Tab renamed / session retained".into());
                }
                Prompt::RunCommand => {
                    ensure!(
                        !values[0].is_empty() && !values[1].is_empty(),
                        "Command and directory are required"
                    );
                    self.state.app_command = values[0].clone();
                    self.config.directory = Some(values[1].clone());
                    self.save();
                    self.launch_app(self.config.clone(), values[0].clone(), values[1].clone())?
                }
                Prompt::Launch => {
                    ensure!(
                        !values[1].is_empty(),
                        "Enter the working directory on the app host"
                    );
                    let mut config = self.config.clone();
                    config.host = if values[2] == "local" || values[2].is_empty() {
                        None
                    } else {
                        Some(values[2].clone())
                    };
                    config.desktop_helper = values[3].clone();
                    config.project_host = true;
                    config.validate()?;
                    ensure!(
                        !config.desktop_helper.is_empty(),
                        "Enter the remote helper executable"
                    );
                    self.launch_app(config, values[0].clone(), values[1].clone())?
                }
                Prompt::Project => {
                    let config_path = crate::runtime::config_path(&values[0])?;
                    if config_path.exists()
                        || project_state::data_root()?
                            .join(format!("{}.json", values[0]))
                            .exists()
                    {
                        self.assign_portfolio(&values[0], &values[3])?;
                        return self.reopen_project(crate::saved(&values[0])?);
                    }
                    let local = values[1] == "local" || values[1].is_empty();
                    ensure!(
                        !self.projects.iter().any(|c| c.workspace == values[0]),
                        "A project with that name already exists"
                    );
                    // A missing local directory is created, with its parents,
                    // so the project's terminal can start in it.
                    let directory = if local {
                        let requested = home_path(&values[2]);
                        if !requested.exists() {
                            ensure!(
                                requested.is_absolute(),
                                "Directory {} does not exist; enter its full path to create it",
                                values[2]
                            );
                            std::fs::create_dir_all(&requested).with_context(|| {
                                format!("Could not create {}", requested.display())
                            })?;
                            created = Some(requested.clone());
                        }
                        let path = std::fs::canonicalize(&requested)?;
                        ensure!(path.is_dir(), "{} is not a directory", values[2]);
                        path.to_string_lossy().into_owned()
                    } else {
                        values[2].clone()
                    };
                    let config = Config {
                        ssh_config: self.config.ssh_config.clone(),
                        workspace: values[0].clone(),
                        label: None,
                        collection: self.config.collection.clone(),
                        agent_mux: None,
                        adopted: Default::default(),
                        native_terminals: false,
                        theme: self.config.theme.clone(),
                        host: if local { None } else { Some(values[1].clone()) },
                        directory: Some(directory),
                        agent: None,
                        executable: crate::plugin_panes::launcher()?.display().to_string(),
                        project_host: true,
                        desktop_helper: "starflux".into(),
                    };
                    project_state::register(&config)?;
                    let id = config.workspace.clone();
                    self.assign_portfolio(&id, &values[3])?;
                    self.navigation.open_project(&id);
                    self.navigation.touch(&id, crate::navigation::now());
                    self.projects.push(config);
                    self.switch_project(&id)?;
                }
            }
            Ok(())
        })();
        if result.is_ok() && matches!(modal.kind, Prompt::Project) {
            self.focus_terminals();
        }
        if let Err(e) = result {
            let mut modal = modal;
            modal.error = format!("{e:#}");
            self.modal = Some(modal);
        } else if let Some(path) = created {
            self.note(format!("Created {}", path.display()));
        }
        Ok(())
    }
    fn preview_request(&self) -> Option<&crate::portfolio_activity::Request> {
        self.portfolios
            .iter()
            .find(|(group, _)| {
                crate::portfolio_agent::space_id(&self.config, group) == self.config.workspace
            })
            .and_then(|(_, view)| view.request.as_ref())
            .filter(|r| r.fresh())
    }

    // Only direct input may decide a Preview. In particular, notices and
    // controller actions also use action(), so never grant consent there.
    fn preview_pointer(&mut self, action: &str, button: u8) -> Result<bool> {
        if !matches!(
            self.modal.as_ref().map(|m| &m.kind),
            Some(Prompt::Preview(_))
        ) || !matches!(action, "preview:launch" | "modal:cancel")
        {
            return Ok(false);
        }
        if button == 0 {
            if action == "preview:launch" {
                self.accept_prompt()?;
            } else {
                self.cancel_preview();
            }
        }
        Ok(true)
    }
    fn cancel_preview(&mut self) {
        if let Some(Prompt::Preview(Some(r))) = self.modal.take().map(|m| m.kind)
            && let Err(e) = r.decide(&self.config, None::<fn() -> Result<()>>)
        {
            self.note(e.to_string());
        }
    }
    fn modal_key(&mut self, code: String, modifiers: u8) -> Result<()> {
        if let Some(Prompt::Preview(request)) = self.modal.as_ref().map(|m| &m.kind) {
            match preview_key(&code, modifiers, request.is_some()) {
                Some("modal:cancel") => {
                    self.cancel_preview();
                    return Ok(());
                }
                Some("modal:accept") => return self.accept_prompt(),
                _ if code == "enter" => return Ok(()),
                _ => {}
            }
        }
        if matches!(
            self.modal.as_ref().map(|m| &m.kind),
            Some(Prompt::TerminateTerminal(..))
        ) {
            if code == "enter" && modifiers == 2 {
                return self.submit_prompt(true);
            }
            if code != "escape" {
                return Ok(());
            }
        }
        if code == "escape" {
            self.modal = None;
            return Ok(());
        }
        if self.modal.as_ref().is_some_and(|m| m.sessions.is_some()) {
            match code.as_str() {
                "home" => {
                    self.choose_session_row(-isize::MAX);
                    return Ok(());
                }
                "end" => {
                    self.choose_session_row(isize::MAX);
                    return Ok(());
                }
                "up" | "pageup" => {
                    self.choose_session_row(if code == "up" { -1 } else { -8 });
                    return Ok(());
                }
                "down" | "pagedown" => {
                    self.choose_session_row(if code == "down" { 1 } else { 8 });
                    return Ok(());
                }
                "enter" => {
                    self.session_action("sessions:choose")?;
                    return Ok(());
                }
                "delete" => {
                    self.session_action("sessions:delete")?;
                    return Ok(());
                }
                "f:2" => {
                    self.session_action("sessions:rename")?;
                    return Ok(());
                }
                "char:d" if modifiers & 2 != 0 => {
                    self.session_action("sessions:default")?;
                    return Ok(());
                }
                "char:n" if modifiers & 2 != 0 => {
                    self.session_action("sessions:new")?;
                    return Ok(());
                }
                "char:i" if modifiers & 2 != 0 => {
                    self.session_action("sessions:import")?;
                    return Ok(());
                }
                _ => {}
            }
        }
        if let Some(catalog) = self
            .modal
            .as_ref()
            .and_then(|m| m.catalog.as_ref())
            .filter(|c| c.visible && c.focused)
        {
            if code == "up" || code == "down" || code == "pageup" || code == "pagedown" {
                let step = if code.starts_with("page") {
                    crate::shelf::application_rows(self.viewport.height as u16)
                } else {
                    1
                };
                let index = if code == "up" || code == "pageup" {
                    catalog.selected.saturating_sub(step)
                } else {
                    catalog.selected + step
                };
                self.choose_application(index);
                return Ok(());
            }
            if code == "enter" {
                return self.accept_prompt();
            }
            if code == "backtab" {
                let modal = self.modal.as_mut().unwrap();
                modal.selected = modal.fields.len() - 1;
                let catalog = modal.catalog.as_mut().unwrap();
                catalog.focused = false;
                if self.viewport.width < 700 {
                    catalog.visible = false;
                }
                return Ok(());
            }
            if code == "tab" {
                let modal = self.modal.as_mut().unwrap();
                modal.selected = if self.viewport.width >= 700 { 1 } else { 0 };
                modal.catalog.as_mut().unwrap().focused = false;
                if self.viewport.width < 700 {
                    modal.catalog.as_mut().unwrap().visible = false;
                }
                return Ok(());
            }
        }
        if code == "enter"
            && (modifiers & 2 != 0
                || self
                    .modal
                    .as_ref()
                    .is_some_and(|m| m.selected + 1 == m.fields.len()))
        {
            return self.accept_prompt();
        }
        let modal = self.modal.as_mut().unwrap();
        if matches!(code.as_str(), "pageup" | "pagedown") {
            modal.selected = modal
                .selected
                .saturating_add_signed(if code == "pageup" { -1 } else { 1 })
                .min(modal.fields.len().saturating_sub(1));
            return Ok(());
        }
        if code == "tab" || code == "enter" {
            if modal.selected + 1 == modal.fields.len()
                && let Some(catalog) = modal.catalog.as_mut()
            {
                catalog.focused = true;
                catalog.visible = true;
                return Ok(());
            }
            modal.selected = (modal.selected + 1) % modal.fields.len();
            return Ok(());
        }
        if code == "backtab" {
            if (modal.selected == 0
                || (modal.selected == 1 && modal.catalog.as_ref().is_some_and(|c| c.visible)))
                && let Some(catalog) = modal.catalog.as_mut()
            {
                catalog.focused = true;
                catalog.visible = true;
                return Ok(());
            }
            modal.selected = (modal.selected + modal.fields.len() - 1) % modal.fields.len();
            return Ok(());
        }
        use starcore::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let (code, modifiers) = word_edit(&code, modifiers);
        let key = match code.as_str() {
            "backspace" => KeyCode::Backspace,
            "delete" => KeyCode::Delete,
            "left" => KeyCode::Left,
            "right" => KeyCode::Right,
            "home" => KeyCode::Home,
            "end" => KeyCode::End,
            _ => {
                if let Some(c) = code.strip_prefix("char:").and_then(|s| s.chars().next()) {
                    KeyCode::Char(c)
                } else {
                    return Ok(());
                }
            }
        };
        let mut mods = KeyModifiers::empty();
        if modifiers & 1 != 0 {
            mods |= KeyModifiers::SHIFT
        }
        if modifiers & 2 != 0 {
            mods |= KeyModifiers::CONTROL
        }
        if modifiers & 4 != 0 {
            mods |= KeyModifiers::ALT
        }
        if let Some(catalog) = modal.catalog.as_mut().filter(|c| c.visible && c.focused) {
            catalog.query.handle(KeyEvent::new(key, mods));
            self.choose_application(0);
        } else {
            modal.fields[modal.selected]
                .1
                .handle(KeyEvent::new(key, mods));
        }
        Ok(())
    }
    fn focused_config(&self) -> Config {
        let pane = self.config.canonical_pane(self.state.selected());
        let mut config = self.config.clone();
        if !config.remote(pane) {
            config.host = None;
        }
        config.directory = self
            .health
            .get(&(config.workspace.clone(), pane))
            .and_then(|health| health["cwd"].as_str())
            .filter(|cwd| !cwd.is_empty())
            .or_else(|| {
                config
                    .agent_mux
                    .as_ref()?
                    .panes
                    .get(&pane)
                    .map(|p| p.cwd.as_str())
            })
            .map(str::to_owned)
            .or(config.directory);
        config
    }
    fn git_location(&self) -> String {
        let config = self.focused_config();
        serde_json::to_string(&(&config.host, &config.ssh_config, &config.directory)).unwrap()
    }
    fn git_status(&self) -> Option<&crate::git::Status> {
        self.git.get(&self.git_location()).map(|(status, _)| status)
    }
    /// Whether someone typed or a terminal produced output within `within`.
    /// Periodic work runs at its interactive rate only while this holds, so an
    /// idle window stays cheap.
    fn recently_active(&self, within: Duration) -> bool {
        self.last_typing.elapsed() < within
            || self
                .terminals
                .values()
                .any(|terminal| terminal.output_at.elapsed() < within)
    }
    fn refresh_git(&mut self, force: bool) {
        let location = self.git_location();
        if self.git_pending.contains(&location) {
            return;
        }
        // Repositories change while someone works in a terminal; an idle window
        // refreshes rarely instead of starting the git helper every 3 seconds.
        let active = self.git_open || self.recently_active(Duration::from_secs(10));
        let interval = Duration::from_secs(if active { 3 } else { 30 });
        if !force
            && self
                .git
                .get(&location)
                .is_some_and(|(_, time)| time.elapsed() < interval)
        {
            return;
        }
        self.git_pending.insert(location.clone());
        let config = self.focused_config();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let status = crate::git::read(&config).unwrap_or_else(|e| crate::git::Status {
                kind: "error".into(),
                error: format!("{e:#}"),
                ..Default::default()
            });
            let _ = tx.send(Event::Git(location, Box::new(status)));
        });
    }
    fn terminal_label(&self, id: usize) -> String {
        self.state
            .terminal_labels
            .get(&id)
            .cloned()
            .or_else(|| self.state.agent_labels.get(&id).cloned())
            .or_else(|| {
                self.config
                    .agent_mux
                    .as_ref()
                    .and_then(|h| h.panes.get(&id))
                    .map(|p| p.label.clone())
            })
            .or_else(|| {
                self.terminals
                    .get(&(self.config.workspace.clone(), id))
                    .and_then(crate::terminal::Terminal::title)
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| {
                let n = self
                    .state
                    .terminal_ids()
                    .iter()
                    .position(|i| *i == id)
                    .unwrap_or(0);
                if n == 0 {
                    "Terminal 1".into()
                } else {
                    format!("Terminal {}", n + 1)
                }
            })
    }
    fn open_context_menu(&mut self, target: Option<&str>, point: [u16; 2]) {
        if target
            .is_some_and(|t| t == "categories:background" || t.starts_with("categories:append:"))
            || (target.is_none() && !self.cells && point[0] < self.shelf_layout().sidebar.width)
        {
            let _ = self.category_action("categories:global");
            if let Some(menu) = &mut self.context_menu {
                menu.position = point;
            }
            return;
        }

        if let Some(id) = target.and_then(|t| {
            t.strip_prefix("categories:orchestrate:")
                .or_else(|| t.strip_prefix("categories:toggle:"))
                .or_else(|| t.strip_prefix("categories:details:"))
        }) {
            let _ = self.category_action(&format!("categories:details:{id}"));
            if let Some(menu) = &mut self.context_menu {
                menu.position = point;
            }
            return;
        }

        use crate::shelf::{ContextMenu, MenuItem};
        let item = |label: &str, hint: &str, action: String| MenuItem {
            label: label.into(),
            hint: hint.into(),
            action,
        };
        let (title, subtitle, items) = if let Some(id) =
            target.and_then(|t| t.strip_prefix("project:"))
        {
            let Some(project) = self.projects.iter().find(|p| p.workspace == id) else {
                return;
            };
            (
                project.label.as_deref().unwrap_or(id).to_owned(),
                format!("PROJECT / {}", project.host.as_deref().unwrap_or("local")),
                vec![
                    item("Rename project…", "", format!("rename-project:{id}")),
                    item(
                        "Edit project location…",
                        "",
                        format!("project-location:{id}"),
                    ),
                    item("Machines…", "", "machines:list".into()),
                    item("Plugins…", "", "plugins:list".into()),
                    item("Git worktrees…", "", format!("worktrees:project:{id}")),
                    item(
                        "Worker network…",
                        if project.host.is_some() {
                            "Local only"
                        } else if crate::project_state::data_path()
                            .join(format!("{id}.worker-network"))
                            .exists()
                        {
                            "Trust saved"
                        } else {
                            "Off"
                        },
                        format!("worker-network:{id}"),
                    ),
                    item("Nix workers…", "Local Codex", format!("worker-nix:{id}")),
                    item(
                        "Open terminals",
                        "",
                        format!("project-space:terminals:{id}"),
                    ),
                    item("Add project…", "+", "project:new".into()),
                    item("Close project", "", format!("close-project:{id}")),
                ],
            )
        } else if let Some(id) = target
            .and_then(|t| t.strip_prefix("terminal:"))
            .and_then(|id| id.parse::<usize>().ok())
        {
            if !self.state.terminal_ids().contains(&id) {
                return;
            }
            (
                self.terminal_label(id),
                "TERMINAL / SESSION RETAINED".into(),
                vec![
                    item("Rename tab…", "", format!("rename-tab:{id}")),
                    item("Focus tab", "", format!("terminal:{id}")),
                    item(
                        "Preview Android fixture…",
                        "Review",
                        android_action(&self.config, &self.state, id),
                    ),
                    item("Agent scroll speed…", "", "agent-scroll:menu".into()),
                    item(
                        "Search terminal history",
                        "",
                        format!("pane-target:{id}:search-history"),
                    ),
                    item(
                        "Select / copy history",
                        "",
                        format!("pane-target:{id}:copy-mode"),
                    ),
                    item(
                        "View saved screen",
                        "Read only",
                        format!("pane-target:{id}:saved-current"),
                    ),
                    item(
                        "View previous process screen",
                        "Read only",
                        format!("pane-target:{id}:saved-previous"),
                    ),
                    item(
                        if self.state.save_terminal_screens {
                            "Pause screen saving and clear previews"
                        } else {
                            "Resume screen saving"
                        },
                        "Project",
                        if self.state.save_terminal_screens {
                            "screen-saving:off"
                        } else {
                            "screen-saving:on"
                        }
                        .into(),
                    ),
                    item("Split right", "", format!("pane-target:{id}:split-right")),
                    item("Split down", "", format!("pane-target:{id}:split-down")),
                    item(
                        if self.state.pane_zoom {
                            "Restore pane layout"
                        } else {
                            "Zoom pane"
                        },
                        "",
                        format!("pane-target:{id}:zoom"),
                    ),
                    item(
                        "Swap with next pane",
                        "",
                        format!("pane-target:{id}:swap-next"),
                    ),
                    item("New terminal tab", "+", "terminal:new".into()),
                    item(
                        "Agent status / conversation",
                        "",
                        format!("agent-status:{id}"),
                    ),
                    item(
                        "Reconnect pane",
                        "Keep program",
                        format!("reconnect-terminal:{id}"),
                    ),
                    item(
                        "Recover to shell…",
                        if self.native_pending_recovery_supported(id)
                            || self.native_owner_recovery_supported(id)
                        {
                            "Start fresh shell"
                        } else {
                            "Stop program"
                        },
                        format!("recover-terminal:{id}"),
                    ),
                ]
                .into_iter()
                .filter(|item| {
                    !item.action.starts_with("android:review:")
                        || (!self.config.remote(id) && android_review(&self.config).is_some())
                })
                .filter(|item| {
                    !item.action.starts_with("recover-terminal:")
                        || self.native_retirement_supported(id)
                        || self.native_pending_recovery_supported(id)
                })
                .filter(|i| {
                    self.desktop.is_none()
                        || !(i.action.ends_with(":search-history")
                            || i.action.ends_with(":copy-mode"))
                            && !i.action.ends_with(":saved-current")
                            && !i.action.ends_with(":saved-previous")
                })
                .chain(
                    self.state
                        .split
                        .then(|| item("Unsplit terminals", "", "terminal:split".into())),
                )
                .chain(self.state.unzoomed_tree().and_then(|tree| {
                    let visible = tree.ids();
                    (self.state.plugin_overlay.is_none()
                        && visible.contains(&id)
                        && self
                            .state
                            .terminal_ids()
                            .iter()
                            .any(|pane| !visible.contains(pane)))
                    .then(|| {
                        item(
                            "Split with existing tab…",
                            "",
                            format!("split-existing:{id}:menu"),
                        )
                    })
                }))
                .chain(
                    (self.state.terminal_ids().len() > 1
                        && (self.state.split || self.state.terminal != id)
                        && self.state.plugin_overlay.is_none())
                    .then(|| item("Move pane to edge…", "", format!("pane-edge:{id}:menu"))),
                )
                .chain(
                    (self.state.native_sources.contains_key(&id)
                        && !self.move_destinations().is_empty())
                    .then(|| item("Move to project…", "", format!("pane-project:{id}:menu"))),
                )
                .chain(
                    (self
                        .state
                        .plugin_overlay
                        .as_ref()
                        .is_some_and(|o| o.pane == id)
                        || self.state.split
                            && self
                                .state
                                .unzoomed_tree()
                                .is_some_and(|t| t.ids().contains(&id)))
                    .then(|| item("Hide split pane (keep tab)", "", format!("close-pane:{id}"))),
                )
                .chain(
                    self.health
                        .get(&(
                            self.config.workspace.clone(),
                            self.config.canonical_pane(id),
                        ))
                        .filter(|v| v["alive"] == false)
                        .filter(|_| {
                            !self
                                .config
                                .agent_mux
                                .as_ref()
                                .is_some_and(|h| h.panes.contains_key(&id))
                        })
                        .map(|_| item("Reopen in a shell", "", format!("restart-terminal:{id}"))),
                )
                .collect(),
            )
        } else {
            self.context_menu = None;
            return;
        };
        self.release();
        let mut items = items;
        if let Some(id) = target
            .and_then(|t| t.strip_prefix("terminal:"))
            .and_then(|id| id.parse::<usize>().ok())
            .filter(|id| self.can_close_tab(*id))
        {
            items.insert(
                1,
                item(
                    "End terminal…",
                    "All windows",
                    format!("terminate-terminal:{id}"),
                ),
            );
        }
        if self.cells {
            let project = target.and_then(|t| t.strip_prefix("project:"));
            if let Some(id) = project {
                items.push(item(
                    "Move project to portfolio…",
                    "",
                    format!("categories:move:{id}"),
                ));
                if self.app_view_available {
                    items.insert(
                        2,
                        item("Open App Space", "", format!("project-space:apps:{id}")),
                    );
                }
            }
            let (items, more) = cells::short_menu(items, &self.keyboard.help());
            self.cell_ui.more = more.map(|more| ContextMenu {
                position: point,
                title: "More".into(),
                subtitle: subtitle.clone(),
                items: more,
                selected: None,
            });
            self.context_menu = Some(ContextMenu {
                position: point,
                title,
                subtitle,
                items,
                selected: None,
            });
            return;
        }
        items.push(item(
            "Move project to portfolio…",
            "",
            format!(
                "categories:move:{}",
                target
                    .and_then(|t| t.strip_prefix("project:"))
                    .unwrap_or(&self.config.workspace)
            ),
        ));
        items.push(item("Portfolios…", "", "categories:manage".into()));
        let help_hint = self
            .keyboard
            .help()
            .into_iter()
            .find(|(_, _, a)| a == "help")
            .map(|(_, hint, _)| hint)
            .unwrap_or_default();
        items.push(item(
            "Keyboard shortcuts",
            &help_hint,
            "keyboard:help".into(),
        ));
        if self.app_view_available
            && let Some(id) = target.and_then(|t| t.strip_prefix("project:"))
        {
            items.insert(
                2,
                item("Open App Space", "", format!("project-space:apps:{id}")),
            );
        }
        self.context_menu = Some(ContextMenu {
            position: point,
            title,
            subtitle,
            items,
            selected: None,
        });
    }
    fn menu_key(&mut self, code: &str) -> Result<()> {
        if let Some(menu) = self
            .context_menu
            .as_ref()
            .filter(|m| m.title == "Attention inbox")
        {
            if code == "char:/" {
                self.open_prompt(Prompt::AttentionSearch);
                return Ok(());
            }
            let page_action = match code {
                "left" => "attention:previous",
                "right" => "attention:next",
                _ => "",
            };
            if menu.items.iter().any(|item| item.action == page_action) {
                return self.action(page_action);
            }
        }
        if self
            .context_menu
            .as_ref()
            .is_some_and(|m| m.title == keyboard_ui::HELP_TITLE)
            && self.help_filter_key(code)
        {
            return Ok(());
        }
        let Some(menu) = &mut self.context_menu else {
            return Ok(());
        };
        let len = menu.items.len();
        if len == 0 {
            if code == "escape" {
                self.context_menu = None;
            }
            return Ok(());
        }
        match code {
            "escape" => self.context_menu = None,
            "down" | "tab" => menu.selected = Some(menu.selected.map_or(0, |i| (i + 1) % len)),
            "up" | "backtab" => {
                menu.selected = Some(menu.selected.map_or(len - 1, |i| (i + len - 1) % len))
            }
            "home" => menu.selected = Some(0),
            "end" => menu.selected = Some(len - 1),
            "pageup" => menu.selected = Some(menu.selected.unwrap_or(0).saturating_sub(8)),
            "pagedown" => menu.selected = Some((menu.selected.unwrap_or(0) + 8).min(len - 1)),
            "enter" => {
                if let Some(i) = menu.selected {
                    self.action(&format!("menu:item:{i}"))?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn refresh_ui(&mut self) -> Result<()> {
        ensure!(
            self.transfer.is_none() && self.receiving.is_none(),
            "Finish or cancel the file transfer before refreshing the UI"
        );
        self.release();
        self.save();
        self.navigation.save(&self.navigation_scope)?;
        let selected = self
            .active_app
            .as_ref()
            .and_then(|key| self.app_hosts.get(key))
            .and_then(|h| h.selected);
        crate::refresh::request(
            &self.controller_id,
            &crate::refresh::View {
                project: self.config.workspace.clone(),
                app: self.active_app.clone(),
                window: selected,
            },
        )?;
        self.effects.push(ServerMessage::Error {
            message: crate::refresh::SIGNAL.into(),
        });
        self.quit = true;
        Ok(())
    }
    fn action(&mut self, action: &str) -> Result<()> {
        if crate::portfolio_agent::is_space(&self.config.workspace)
            && (matches!(
                action,
                "agent:new" | "terminal:new" | "terminal:split" | "view:apps"
            ) || action.starts_with("agent-resume:"))
        {
            self.note("Select a project for terminals, agents and apps".into());
            return Ok(());
        }
        if let Some(id) = action.strip_prefix("popup:close:") {
            self.close_popup(id)?;
            return Ok(());
        }
        if self.popup.is_some() {
            return Err(crate::automation::fault(
                "frontend_busy",
                "Close the plugin popup before changing this window",
            ));
        }

        if self.terminal_link_action(action)? {
            return Ok(());
        }
        let _transaction = if matches!(action, "terminal:new" | "terminal:split" | "agent:new") {
            Some(crate::project_sync::transaction(&self.config)?)
        } else {
            None
        };
        self.sync_project()?;
        self.action_inner(action)
    }
    fn sync_project(&mut self) -> Result<()> {
        if self.state.sync_shared(&self.config)? {
            let valid = self.state.terminal_ids();
            let removed = self
                .registered
                .iter()
                .filter(|(p, id)| {
                    p == &self.config.workspace
                        && (!valid.contains(id)
                            || self.session_epochs.get(&(p.clone(), *id))
                                != Some(&self.state.terminal_epochs.get(id).cloned()))
                })
                .cloned()
                .collect::<Vec<_>>();
            for key in removed {
                if let Some(token) = self.session_monitors.remove(&key) {
                    token.store(true, Ordering::Release)
                }
                self.session_epochs.remove(&key);
                self.registered.remove(&key);
                self.launched.remove(&key);
                self.health.remove(&key);
                self.terminals.remove(&key);
            }
            self.ensure_sessions();
            let selected_app = self.active_app.clone();
            self.reconnect_saved_apps();
            if selected_app.is_some() {
                self.active_app = selected_app;
            }
            self.layout();
        }
        Ok(())
    }
    fn action_inner(&mut self, action: &str) -> Result<()> {
        if matches!(action, "screen-saving:off" | "screen-saving:on") {
            let enabled = action.ends_with(":on");
            let _lock = crate::project_sync::transaction(&self.config)?;
            self.sync_project()?;
            self.state.save_terminal_screens = enabled;
            self.state.save(&self.config)?;
            self.context_menu = None;
            if enabled {
                for ((project, _), terminal) in &mut self.terminals {
                    if project == &self.config.workspace {
                        terminal.snapshot_refresh();
                    }
                }
                self.note("Screen saving enabled for this project".into());
                if let Err(e) = crate::snapshot_service::ensure() {
                    self.note(format!("Background snapshots: {e:#}"));
                }
            } else {
                let config = self.config.clone();
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    let result = (|| -> Result<bool> {
                        let _lock = crate::project_sync::transaction(&config)?;
                        if ProjectState::load(&config)?.save_terminal_screens {
                            return Ok(false);
                        }
                        for pane in 0..32 {
                            crate::cold_start::clear(&config.workspace, pane)?;
                        }
                        Ok(true)
                    })();
                    let _ = tx.send(match result {
                        Ok(true) => Event::Status("Saved previews cleared".into()),
                        Ok(false) => return,
                        Err(e) => Event::Error(format!("Clear saved screens: {e:#}")),
                    });
                });
            }
            return Ok(());
        }
        if self.compact_action(action)? {
            return Ok(());
        }
        if self.category_action(action)? {
            return Ok(());
        }
        if self.plugin_action(action)? {
            return Ok(());
        }
        if self.machine_action(action)? {
            return Ok(());
        }
        if self.font_action(action)? {
            return Ok(());
        }
        if self.worktree_action(action)? {
            return Ok(());
        }
        if let Some(target) = action.strip_prefix("launch-pane:") {
            let (workspace, pane) = target.split_once(':').context("Invalid launch pane")?;
            let (pane, epoch) = pane.split_once(':').context("Missing pane generation")?;
            let id = pane.parse::<usize>()?;
            if self.config.workspace != workspace {
                self.open_session(crate::saved(workspace)?)?;
            }
            ensure!(
                self.state
                    .terminal_epochs
                    .get(&id)
                    .map_or("", String::as_str)
                    == epoch,
                "Requested pane generation changed"
            );
            return self.action(&format!("terminal:{id}"));
        }
        if self.pane_action(action)? {
            return Ok(());
        }
        if self.attention_action(action)? {
            return Ok(());
        }
        if let Some(id) = action.strip_prefix("agent-status:") {
            let pane = id.parse::<usize>()?;
            ensure!(
                self.state.terminal_ids().contains(&pane),
                "Terminal no longer exists"
            );
            let value = self
                .health
                .get(&(
                    self.config.workspace.clone(),
                    self.config.canonical_pane(pane),
                ))
                .cloned()
                .unwrap_or_else(|| json!({}));
            let record =
                serde_json::from_value::<crate::agent_state::Record>(value["agent_record"].clone())
                    .ok();
            let (resume_label, resume_action) = match record.as_ref() {
                Some(record) if record.report.resume_argv.is_some() => (
                    "Resume saved conversation in new tab",
                    format!("agent-resume:{pane}:{}", record.report.run_id),
                ),
                Some(record) if record.report.conversation_id.is_some() => (
                    "Resume unavailable · no command registered",
                    "menu:panel".into(),
                ),
                _ => (
                    "Resume unavailable · no conversation registered",
                    "menu:panel".into(),
                ),
            };
            let mut items = Vec::new();
            for (label, key) in [
                ("Terminal", "terminal"),
                ("Transport", "transport"),
                ("Agent process", "agent_process"),
                ("Agent backend", "agent_backend"),
                ("Lifecycle", "lifecycle"),
                ("Observation", "source"),
                ("Confidence", "confidence"),
            ] {
                items.push(crate::shelf::MenuItem {
                    label: format!(
                        "{label}: {}",
                        value["health"][key].as_str().unwrap_or("unknown")
                    ),
                    hint: String::new(),
                    action: "menu:panel".into(),
                });
            }
            items.insert(
                1,
                crate::shelf::MenuItem {
                    label: resume_label.into(),
                    hint: String::new(),
                    action: resume_action,
                },
            );
            if let Some(record) = record {
                for label in [
                    format!("Integration: {}", record.report.source),
                    format!("Event sequence: {}", record.report.sequence),
                ] {
                    items.push(crate::shelf::MenuItem {
                        label,
                        hint: String::new(),
                        action: "menu:panel".into(),
                    });
                }
                if let Some(id) = record.report.conversation_id {
                    items.push(crate::shelf::MenuItem {
                        label: format!("Conversation: {id}"),
                        hint: String::new(),
                        action: "menu:panel".into(),
                    });
                }
                items.push(crate::shelf::MenuItem {
                    label: format!(
                        "Report: {}",
                        match value["health"]["report_status"].as_str() {
                            Some("archived") => "archived conversation",
                            Some("process_mismatch") => "agent process identity changed",
                            Some("clock_skew") => "timestamp ahead of controller clock",
                            Some("heartbeat_expired") => "heartbeat expired",
                            Some("backend_failure_override") => "backend failure shown by terminal",
                            Some("screen_activity_override") =>
                                "finished, but the terminal shows activity",
                            Some("transport_failure_override") => "terminal transport disconnected",
                            Some("current") => "current",
                            _ => "unknown",
                        }
                    ),
                    hint: String::new(),
                    action: "menu:panel".into(),
                });
            }
            self.agent_mux_identity_request = None;
            let canonical = self.config.canonical_pane(pane);
            if let Some(source) = self
                .config
                .agent_mux
                .as_ref()
                .filter(|s| s.panes.contains_key(&canonical))
            {
                let token = Instant::now();
                self.agent_mux_identity_request = Some(token);
                items.push(crate::shelf::MenuItem {
                    label: "Checking multiplexer process identity…".into(),
                    hint: String::new(),
                    action: "menu:panel".into(),
                });
                let tx = self.tx.clone();
                let source = source.clone();
                let project = self.config.workspace.clone();
                std::thread::spawn(move || {
                    let result = source
                        .inspect_identity(canonical)
                        .map_err(|e| format!("{e:#}"));
                    let _ = tx.send(Event::AgentMuxIdentity(token, project, result));
                });
            }
            self.release();
            self.context_menu = Some(crate::shelf::ContextMenu {
                position: [16, 16],
                title: "Agent status".into(),
                subtitle: "Process health and saved identity".into(),
                items,
                selected: Some(0),
            });
            return Ok(());
        }
        if let Some(target) = action.strip_prefix("agent-resume:") {
            ensure!(
                !crate::portfolio_agent::locked(&self.config.workspace),
                "Project locked by portfolio worker"
            );
            let (pane, run) = target.split_once(':').context("Invalid resume target")?;
            let pane = pane.parse::<usize>()?;
            let _lock = crate::project_sync::transaction(&self.config)?;
            let (argv, cwd) = crate::agent_state::resume_argv(&self.config, pane, run)?;
            // A program that ran somewhere that is gone is not brought back
            // somewhere else.
            if let Some(cwd) = &cwd {
                ensure!(
                    self.config.remote(pane) || std::path::Path::new(cwd).is_dir(),
                    "The directory it ran in no longer exists: {}",
                    cwd.escape_debug()
                );
            }
            self.sync_project()?;
            let mut state = self.state.clone();
            let id = state.add_terminal()?;
            ensure!(
                self.config.remote(pane) == self.config.remote(id),
                "This legacy pane uses a different host; resume its conversation on the original host"
            );
            state.terminal_commands.insert(id, shell_words::join(argv));
            if let Some(cwd) = cwd {
                state.terminal_directories.insert(id, cwd);
            }
            state.terminal_launch_pending.push(id);
            state
                .terminal_labels
                .insert(id, "Resumed conversation".into());
            state.save(&self.config)?;
            self.context_menu = None;
            self.release();
            self.state = state;
            self.ensure_sessions();
            self.layout();
            self.save();
            self.note(
                "Resuming the registered conversation in a new tab / original pane retained".into(),
            );
            return Ok(());
        }
        if let Some(action) = action.strip_prefix("keyboard:") {
            return self.keyboard_action(action);
        }
        if self.session_action(action)? {
            return Ok(());
        }
        if action == "presentation:require-graphical" {
            self.require_graphical();
            return Ok(());
        }
        ensure!(
            self.app_view_available || !crate::features::app_action(action),
            "App view is unavailable in this presentation"
        );
        if action == "ui:refresh" {
            return self.refresh_ui();
        }
        if action == "window:detach" {
            self.release();
            self.quit = true;
            return Ok(());
        }
        if action == "menu:dismiss" {
            self.context_menu = None;
            return Ok(());
        }
        if action == "menu:panel" {
            return Ok(());
        }
        if let Some(index) = action.strip_prefix("menu:item:") {
            let next = self
                .context_menu
                .as_ref()
                .and_then(|m| m.items.get(index.parse::<usize>().ok()?))
                .map(|item| item.action.clone());
            if next.as_deref() == Some("menu:panel") {
                return Ok(());
            }
            if next.as_deref() == Some("menu:more") {
                let position = self.context_menu.as_ref().map(|m| m.position);
                self.context_menu = self.cell_ui.more.take().map(|mut more| {
                    more.position = position.unwrap_or(more.position);
                    more.selected = Some(0);
                    more
                });
                return Ok(());
            }
            if let Some(review) = next.as_deref().filter(|a| a.starts_with("android:review:")) {
                self.context_menu = None;
                let mut command = android_review_command(
                    &self.config,
                    &self.state,
                    review,
                    android_review(&self.config).context("Open the named FLUX desktop")?,
                )?;
                let mut child = command.spawn()?;
                let tx = self.tx.clone();
                std::thread::Builder::new().spawn(move || {
                    if !child.wait().is_ok_and(|status| status.success()) {
                        let _ =
                            tx.send(Event::Status("Android review closed or unavailable".into()));
                    }
                })?;
                self.note("Android license review only · no preview started".into());
                return Ok(());
            }
            // These actions validate the originating menu before replacing it.
            if let Some(next) = next.as_deref().filter(|a| {
                a.starts_with("terminal-link:")
                    || a.starts_with("terminal-links:")
                    || a.starts_with("agent-scroll:")
                    || *a == "plugins:open-browser"
                    || *a == "attention:mark"
            }) {
                return self.action(next);
            }
            self.context_menu = None;
            if let Some(next) = next {
                self.action(&next)?;
            }
            return Ok(());
        }
        if matches!(action, "modal:cancel" | "modal:accept" | "preview:launch")
            && matches!(
                self.modal.as_ref().map(|m| &m.kind),
                Some(Prompt::Preview(_))
            )
        {
            return Ok(());
        }
        if action == "modal:cancel" {
            self.modal = None;
            return Ok(());
        }
        if action == "modal:catalog" {
            if let Some(catalog) = self.modal.as_mut().and_then(|m| m.catalog.as_mut()) {
                catalog.visible = true;
                catalog.focused = true;
            }
            return Ok(());
        }
        if action == "modal:details" {
            if let Some(catalog) = self.modal.as_mut().and_then(|m| m.catalog.as_mut()) {
                catalog.visible = false;
                catalog.focused = false;
            }
            return Ok(());
        }
        if let Some(index) = action
            .strip_prefix("modal:application:")
            .and_then(|s| s.parse::<usize>().ok())
        {
            self.choose_application(index);
            return Ok(());
        }
        if action == "modal:search" {
            if let Some(catalog) = self.modal.as_mut().and_then(|m| m.catalog.as_mut()) {
                catalog.focused = true;
            }
            return Ok(());
        }
        if action == "modal:apps:up" || action == "modal:apps:down" {
            if let Some(catalog) = self
                .modal
                .as_ref()
                .and_then(|m| m.catalog.as_ref())
                .filter(|c| c.visible)
            {
                let index = if action.ends_with(":up") {
                    catalog.selected.saturating_sub(1)
                } else {
                    catalog.selected + 1
                };
                self.choose_application(index);
            }
            return Ok(());
        }
        if action == "modal:end-terminal" {
            return self.submit_prompt(true);
        }
        if action == "modal:accept" {
            if matches!(
                self.modal.as_ref().map(|m| &m.kind),
                Some(Prompt::WorkerNix(_) | Prompt::WorkerNetwork(_))
            ) {
                return Ok(());
            }
            return self.accept_prompt();
        }
        if let Some(index) = action.strip_prefix("modal:field:") {
            if let (Some(modal), Ok(index)) = (&mut self.modal, index.parse::<usize>()) {
                modal.selected = index.min(modal.fields.len() - 1);
                if let Some(catalog) = modal.catalog.as_mut() {
                    catalog.focused = false;
                }
            }
            return Ok(());
        }
        if self.modal.is_some() {
            return Ok(());
        }
        if let Some(id) = action.strip_prefix("close-project:") {
            return self.close_project(id);
        }
        if let Some(id) = action.strip_prefix("worker-network:") {
            let project = self
                .projects
                .iter()
                .find(|p| p.workspace == id)
                .context("Unknown project")?;
            self.open_prompt(Prompt::WorkerNetwork(Box::new(
                crate::portfolio_agent::WorkerNetwork::new(project)?,
            )));
            return Ok(());
        }
        if let Some(id) = action.strip_prefix("worker-nix:") {
            let project = self
                .projects
                .iter()
                .find(|p| p.workspace == id)
                .context("Unknown project")?;
            let review = crate::portfolio_agent::NixReview::new(project)?;
            self.open_prompt(Prompt::WorkerNix(Box::new(review)));
            return Ok(());
        }
        if let Some(id) = action.strip_prefix("project-location:") {
            let project = self
                .projects
                .iter()
                .find(|p| p.workspace == id)
                .context("Unknown project")?
                .clone();
            self.open_prompt(Prompt::ProjectLocation(Box::new(project)));
            return Ok(());
        }
        if let Some(id) = action.strip_prefix("rename-project:") {
            self.open_prompt(Prompt::RenameProject(id.into()));
            return Ok(());
        }
        if let Some(id) = action.strip_prefix("rename-agent:") {
            self.open_prompt(Prompt::RenameAgent(id.parse()?));
            return Ok(());
        }
        if let Some(id) = action.strip_prefix("rename-tab:") {
            self.open_prompt(Prompt::RenameTab(id.parse()?));
            return Ok(());
        }
        if let Some((space, id)) = action
            .strip_prefix("project-space:")
            .and_then(|s| s.split_once(':'))
        {
            self.switch_project(id)?;
            self.set_space(match space {
                "terminals" => Space::Terminals,
                "apps" => Space::Apps,
                _ => Space::Agent,
            });
            return Ok(());
        }
        if let Some(id) = action.strip_prefix("split-tab:") {
            self.action(&format!("terminal:{id}"))?;
            return self.action("terminal:split");
        }
        if let Some(id) = action.strip_prefix("restart-terminal:") {
            self.action(&format!("terminal:{id}"))?;
            return self.action("terminal:restart");
        }
        if let Some(id) = action.strip_prefix("terminate-terminal:") {
            let id = id.parse::<usize>()?;
            ensure!(
                self.state.terminal_ids().contains(&id),
                "Terminal no longer exists"
            );
            ensure!(
                !self.config.externally_owned(id),
                "This terminal remains owned by its source; transfer it first"
            );
            let health = self
                .health
                .get(&(
                    self.config.workspace.clone(),
                    self.config.canonical_pane(id),
                ))
                .context("Wait for terminal health before terminating it")?;
            let identity = self.config.terminal_identity(id, health)?;
            self.open_prompt(Prompt::TerminateTerminal(
                self.config.workspace.clone(),
                id,
                self.state.terminal_epochs.get(&id).cloned(),
                identity,
            ));
            return Ok(());
        }
        if let Some(id) = action.strip_prefix("recover-terminal:") {
            let id = id.parse::<usize>()?;
            ensure!(
                self.state.terminal_ids().contains(&id),
                "Terminal no longer exists"
            );
            self.release();
            self.open_prompt(Prompt::RecoverTerminal(
                self.config.workspace.clone(),
                id,
                self.state.terminal_epochs.get(&id).cloned(),
            ));
            return Ok(());
        }
        if let Some(id) = action.strip_prefix("reconnect-terminal:") {
            let id = id.parse::<usize>()?;
            ensure!(
                self.state.terminal_ids().contains(&id),
                "Terminal no longer exists"
            );
            self.release();
            let config = self.config.clone();
            let epoch = self.state.terminal_epochs.get(&id).cloned();
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                let result = (|| -> Result<()> {
                    let _transaction = crate::project_sync::transaction(&config)?;
                    let state = ProjectState::load(&config)?;
                    ensure!(
                        state.terminal_ids().contains(&id)
                            && state.terminal_epochs.get(&id) == epoch.as_ref(),
                        "Terminal changed; reconnect canceled"
                    );
                    config.ensure(id, None)
                })();
                let _ = tx.send(match result {
                    Ok(()) => Event::Recovered(Box::new(config), id),
                    Err(error) => Event::Error(format!("Reconnect terminal: {error:#}")),
                });
            });
            return Ok(());
        }
        match action {
            "audio:toggle" | "audio:mute" | "audio:unmute" => {
                if !self.audio_capable && action != "audio:mute" {
                    self.note("Audio needs a local player. Install the STAR/CORE Kitty bridge on the listening machine, or launch starflux --ssh HOST --workspace NAME locally. Restarting only the server frontend cannot enable local audio.".into());
                    return Ok(());
                }
                self.navigation.audio_muted = if action == "audio:toggle" {
                    !self.navigation.audio_muted
                } else {
                    action == "audio:mute"
                };
                self.audio_failed = None;
                self.sync_audio();
                self.navigation.save(&self.navigation_scope)?;
                if !self.audio_capable && !self.navigation.audio_muted {
                    self.note("Local audio requires an audio-enabled STAR/CORE frontend. From your listening machine run starflux --ssh HOST --workspace NAME, or use the Kitty STAR/CORE bridge".into());
                }
            }
            "sidebar:sliding" => {}
            "sidebar:toggle" => {
                if self.cells {
                    self.cell_ui.sidebar = Some(self.cell_sidebar_width() == 0);
                } else {
                    let now = Instant::now();
                    let from = self
                        .sidebar_slide
                        .map_or(if self.sidebar_hidden { 0. } else { 1. }, |slide| {
                            slide.travel(now, self.sidebar_hidden)
                        });
                    self.sidebar_slide = (!self.reduced_motion && self.viewport.width >= 600)
                        .then_some(SidebarSlide { started: now, from });
                    self.sidebar_hidden = !self.sidebar_hidden;
                }
                if self.panel_focus == Some(focus_ui::Panel::Projects) {
                    self.panel_focus = Some(focus_ui::Panel::Toolbar);
                }
                self.project_hover = None;
                self.context_menu = None;
                self.layout();
            }
            "projects:sort:mode"
            | "projects:sort:direction"
            | "projects:sort:manual"
            | "projects:sort:activity" => {
                self.category_action("categories:manage")?;
            }
            "preview:open" if crate::portfolio_agent::is_space(&self.config.workspace) => {
                if self.preview.starts_with("Pending") {
                    self.note(self.preview.clone());
                } else {
                    let request = self.preview_request().cloned().map(Box::new);
                    self.open_prompt(Prompt::Preview(request));
                }
            }
            "git:details" => {
                self.release();
                self.context_menu = None;
                self.git_open = true;
                self.git_scroll = 0;
                self.refresh_git(false);
            }
            "git:close" => self.git_open = false,
            "git:panel" => {}
            "git:refresh" => self.refresh_git(true),
            "git:scroll:up" => self.git_scroll = self.git_scroll.saturating_sub(3),
            "git:scroll:down" => {
                let (git_columns, git_rows) = self.cell_git_area();
                let compact = (self.cells && git_rows < 16)
                    || (!self.cells && (self.viewport.width < 600 || self.viewport.height < 400));
                let (rows, count) = if compact {
                    let columns = if self.cells {
                        git_columns.saturating_sub(2)
                    } else {
                        (self.viewport.width as u16).saturating_sub(36) / 7
                    };
                    let rows = if self.cells {
                        usize::from(git_rows.saturating_sub(4))
                    } else {
                        usize::from((self.viewport.height as u16).saturating_sub(88) / 22)
                    }
                    .max(1);
                    (
                        rows,
                        crate::responsive::git_lines(self.git_status(), usize::from(columns)).len(),
                    )
                } else {
                    (
                        if self.cells {
                            usize::from(git_rows.saturating_sub(10))
                        } else {
                            crate::shelf::git_rows(self.viewport.height as u16)
                        },
                        self.git_status().map_or(0, |s| s.files.len()),
                    )
                };
                let max = count.saturating_sub(rows);
                self.git_scroll = (self.git_scroll + 3).min(max);
            }
            "theme:next" => self.cycle_theme()?,
            "view:agent" => self.set_space(Space::Agent),
            "view:terminals" => self.set_space(Space::Terminals),
            "view:apps" => self.set_space(Space::Apps),
            "projects:scroll:up" => {
                self.project_offset = self.project_offset.saturating_sub(3);
            }
            "projects:scroll:down" => {
                self.project_offset = (self.project_offset + 3).min(self.project_max_offset());
            }
            "project:page:left" => {
                self.project_offset = self
                    .project_offset
                    .saturating_sub(self.project_page_size.max(1));
            }
            "project:page:right" => {
                self.project_offset = (self.project_offset + self.project_page_size.max(1))
                    .min(self.project_max_offset());
            }
            "project:new" => self.open_prompt(Prompt::Project),
            "project:close" => self.close_project(&self.config.workspace.clone())?,
            "file:deliver" => self.open_prompt(Prompt::Deliver),
            "terminal:font:increase" | "terminal:font:decrease" | "terminal:font:reset" => {
                ensure!(
                    !self.cells,
                    "Cells mode inherits the parent terminal font; change it in your terminal"
                );
                if self.desktop.is_none() {
                    let current = self.native_font_points.context("Use Kitty's font-size shortcuts, or connect through the updated Kitty bridge for header controls")?;
                    let requested = match action {
                        "terminal:font:increase" => (current + 1000).min(32000),
                        "terminal:font:decrease" => current.saturating_sub(1000).max(6000),
                        _ => 0,
                    };
                    self.native_font_points = if requested == 0 {
                        self.initial_native_font_points
                    } else {
                        Some(requested)
                    };
                    self.effects.push(ServerMessage::TerminalFont {
                        size_millipoints: requested,
                    });
                    return Ok(());
                }
                self.state.terminal_font_size = match action {
                    "terminal:font:increase" => {
                        ((self.font_pixels().round() as u16) + 1).clamp(10, 32)
                    }
                    "terminal:font:decrease" => (self.font_pixels().round() as u16)
                        .saturating_sub(1)
                        .clamp(10, 32),
                    _ => crate::project_state::default_terminal_font_size(),
                };
                self.state.terminal_font_explicit = action != "terminal:font:reset";
                self.save();
                self.refresh_kitty_fonts();
            }
            "agent:new" => {
                ensure!(
                    !crate::portfolio_agent::locked(&self.config.workspace),
                    "Project locked by portfolio worker"
                );
                self.release();
                let mut state = self.state.clone();
                state.add_agent()?;
                state.save(&self.config)?;
                self.state = state;
                self.ensure_sessions();
                self.layout();
                self.note("New agent / fresh session in the project directory".into());
            }
            "agent:previous" | "agent:next" | "terminal:previous" | "terminal:next" => {
                let ids = self.state.terminal_ids();
                if ids.is_empty() {
                    return Ok(());
                }
                let n = ids
                    .iter()
                    .position(|id| *id == self.state.terminal)
                    .unwrap_or(0);
                let next = if action.ends_with(":next") {
                    (n + 1) % ids.len()
                } else {
                    (n + ids.len() - 1) % ids.len()
                };
                self.state.select_terminal(ids[next]);
                self.set_space(Space::Agent);
            }
            "terminal:new" => {
                ensure!(
                    !crate::portfolio_agent::locked(&self.config.workspace),
                    "Project locked by portfolio worker"
                );
                self.release();
                self.state.add_terminal()?;
                self.ensure_sessions();
                self.layout();
                self.save()
            }
            "terminal:split" => {
                ensure!(
                    !crate::portfolio_agent::locked(&self.config.workspace),
                    "Project locked by portfolio worker"
                );
                self.release();
                self.state.toggle_split()?;
                self.ensure_sessions();
                self.layout();
                self.save()
            }
            a if a == "terminal:close-pane" || a.starts_with("close-pane:") => {
                let pane = match a.strip_prefix("close-pane:") {
                    Some(id) => id.parse()?,
                    None => self.state.terminal,
                };
                if !self.close_split_pane_view(pane) {
                    self.note("Terminal is outside the current split layout".into());
                    return Ok(());
                }
                self.note("Pane closed / terminal still available in its tab".into());
            }
            "launch-app" => {
                if self.state.space != Space::Apps {
                    self.set_space(Space::Apps);
                }
                self.open_prompt(Prompt::Launch);
            }
            "run-app" => {
                if self.state.space != Space::Apps {
                    self.set_space(Space::Apps);
                }
                if self.state.app_command.trim().is_empty() {
                    self.open_prompt(Prompt::RunCommand)
                } else {
                    let directory = self.config.directory.clone().unwrap_or_else(|| {
                        std::env::current_dir()
                            .unwrap_or_default()
                            .display()
                            .to_string()
                    });
                    self.launch_app(
                        self.config.clone(),
                        self.state.app_command.clone(),
                        directory,
                    )?;
                }
            }
            "agent:attach" | "terminal:restart" => {
                let pane = self.state.terminal;
                ensure!(
                    !self
                        .config
                        .agent_mux
                        .as_ref()
                        .is_some_and(|h| h.panes.contains_key(&pane)),
                    "Imported terminals remain managed by multiplexer"
                );
                let config = self.config.clone();
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    let result = config.call(pane, &config.request(pane, "restart"));
                    let _ = tx.send(match result {
                        Ok(_) => Event::Status("Terminal reopened in a shell".into()),
                        Err(error) => Event::Error(format!("Terminal: {error:#}")),
                    });
                });
            }
            "apps:reconnect" => {
                self.release();
                let config = self
                    .active_app
                    .as_ref()
                    .and_then(|key| self.app_hosts.remove(key))
                    .map(|h| h.config)
                    .unwrap_or_else(|| self.config.clone());
                let _ = self.connect_app(config)?;
                self.note("Reconnecting to the existing app desktop…".into());
            }
            "apps:tile" | "apps:maximize" | "apps:close" => {
                if let Some(host) = self
                    .active_app
                    .as_ref()
                    .and_then(|key| self.app_hosts.get(key))
                {
                    let request = if action == "apps:tile" {
                        Some(AppRequest::Tile)
                    } else {
                        host.selected.map(|window| {
                            if action == "apps:close" {
                                AppRequest::Close { window }
                            } else {
                                AppRequest::Maximize { window }
                            }
                        })
                    };
                    if let Some(request) = request {
                        host.client.send(request)?;
                    }
                }
            }
            "cancel-transfer" => {
                if let Some(cancel) = &self.transfer {
                    cancel.store(true, Ordering::Release);
                    self.note("Canceling transfer…".into())
                }
            }
            _ => {
                if let Some(id) = action.strip_prefix("project:") {
                    self.navigation.dirty |= self
                        .navigation
                        .collapsed_categories
                        .remove(&self.sidebar_group(id));
                    self.switch_project(id)?
                } else if let Some(id) = action.strip_prefix("agent:") {
                    let id = id.parse::<usize>()?;
                    ensure!(
                        self.state.agent_ids().contains(&id),
                        "Agent is not in this project"
                    );
                    self.state.agent = id;
                    self.state.select_terminal(id);
                    self.set_space(Space::Agent);
                } else if let Some(id) = action.strip_prefix("terminal:") {
                    let id = id.parse::<usize>()?;
                    ensure!(
                        self.state.terminal_ids().contains(&id),
                        "Terminal is not in this project"
                    );
                    self.state.select_terminal(id);
                    self.set_space(Space::Terminals);
                } else if let Some(command) = action.strip_prefix("run:") {
                    let directory = self.config.directory.clone().unwrap_or_else(|| {
                        std::env::current_dir()
                            .unwrap_or_default()
                            .display()
                            .to_string()
                    });
                    self.launch_app(self.config.clone(), command.into(), directory)?;
                } else if let Some((key, id)) =
                    action.strip_prefix("app:").and_then(|s| s.rsplit_once(':'))
                {
                    let id = id.parse::<u64>()?;
                    ensure!(
                        key.starts_with(&format!("{}@", self.config.workspace)),
                        "App belongs to another project"
                    );
                    if let Some(host) = self.app_hosts.get_mut(key) {
                        ensure!(
                            host.windows.iter().any(|w| w.id == id),
                            "App window no longer exists"
                        );
                        host.selected = Some(id);
                        host.focus_known = true;
                        host.client.send(AppRequest::Focus { window: id })?;
                        self.active_app = Some(key.into());
                        self.set_space(Space::Apps);
                    }
                } else {
                    anyhow::bail!("Unknown action: {action}")
                }
            }
        }
        Ok(())
    }
    /// The focused terminal's agent and its state, worded for the frame title.
    fn agent_summary(&self) -> (&str, &str) {
        let health = self.health.get(&(
            self.config.workspace.clone(),
            self.config.canonical_pane(self.state.terminal),
        ));
        let agent_name = health.and_then(|v| v["agent"].as_str()).unwrap_or("");
        let raw_agent_state = health
            .and_then(|v| v["state"].as_str())
            .unwrap_or("connecting");
        let agent_state = if matches!(
            raw_agent_state,
            "unknown" | "blocked" | "waiting" | "waiting_for_input"
        ) {
            if health.is_some_and(|v| v["alive"] == true) {
                "running"
            } else {
                "stopped"
            }
        } else if matches!(
            raw_agent_state,
            "needs_input" | "question_pending" | "waiting_for_answer"
        ) {
            "question pending"
        } else if matches!(
            raw_agent_state,
            "waiting_for_approval" | "needs_approval" | "needs_permission"
        ) {
            "approval requested"
        } else {
            raw_agent_state
        };
        (agent_name, agent_state)
    }
    /// Sidebar rows as both presentations draw them.
    fn project_tabs<'a>(
        &self,
        category_rows: &'a [category_ui::CategoryRow],
    ) -> Vec<crate::shelf::ProjectTab<'a>> {
        category_rows
            .iter()
            .map(|r| {
                let a = r
                    .project
                    .as_ref()
                    .filter(|_| r.worker.is_none())
                    .map(|c| self.project_activity(c))
                    .unwrap_or_default();
                r.tab(a)
            })
            .collect()
    }
    /// Each tab's label and the agent status that marks it.
    fn tab_entries(
        &self,
    ) -> (
        Vec<(usize, String)>,
        std::collections::BTreeMap<usize, String>,
    ) {
        let terminals = self
            .state
            .terminal_ids()
            .iter()
            .map(|id| {
                let label = self.terminal_label(*id);
                let profile = self
                    .health
                    .get(&(
                        self.config.workspace.clone(),
                        self.config.canonical_pane(*id),
                    ))
                    .and_then(|v| v["agent"].as_str());
                (
                    *id,
                    profile.map_or(label.clone(), |p| format!("{label} · {p}")),
                )
            })
            .collect();
        let terminal_status = self
            .state
            .terminal_ids()
            .into_iter()
            .filter_map(|id| {
                self.health
                    .get(&(
                        self.config.workspace.clone(),
                        self.config.canonical_pane(id),
                    ))
                    .filter(|v| v["agent"].as_str().is_some() || v["alive"] == false)
                    .map(|v| {
                        (
                            id,
                            if v["alive"] == false {
                                "stopped"
                            } else {
                                v["state"].as_str().unwrap_or("idle")
                            }
                            .to_owned(),
                        )
                    })
            })
            .collect();
        (terminals, terminal_status)
    }
    fn draw(&mut self, v: Viewport) -> Scene {
        if self.cells {
            return self.draw_cells(v);
        }
        self.viewport = v;
        let slide = self
            .sidebar_slide
            .filter(|_| {
                v.width >= 600 && v.height >= 240 && !self.cells_overlay() && self.popup.is_none()
            })
            .and_then(|motion| motion.progress(Instant::now(), self.sidebar_hidden));
        if slide.is_none() && self.sidebar_slide.take().is_some() && !self.sidebar_hidden {
            self.layout();
        }
        self.choose_session_row(0);
        if v.width < 320 || v.height < 240 {
            self.view = None;
            let surface =
                crate::shelf::minimum_surface(v.width as u16, v.height as u16, &self.appearance);
            self.chrome_hits = surface.hits.clone();
            let buffer = starcore::ratatui::buffer::Buffer::empty(
                starcore::ratatui::layout::Rect::new(0, 0, v.columns, v.rows),
            );
            let mut scene = Scene::from_buffer(&buffer, v, 0);
            scene.spans.clear();
            scene.background = self.appearance.bg.clone();
            scene.components.push(Component::Surface {
                rect: Rect {
                    x: 0,
                    y: 0,
                    width: v.columns,
                    height: v.rows,
                },
                surface,
            });
            return scene;
        }
        let mut layout = self.shelf_layout();
        layout.window_header = self.window_header;
        // Terminal content sits on whole cells, so its edges match the
        // native terminal cells and leave no part-cell gap.
        let content = self.presentation_canvas();
        let direct = self.desktop.is_none() && self.state.space != Space::Apps;
        let width = if self.state.space != Space::Apps {
            u32::from(content.width)
        } else {
            u32::from(content.width).max(2)
        };
        let height = if self.state.space != Space::Apps {
            u32::from(content.height)
        } else {
            u32::from(content.height).max(2)
        };
        let fps = if self.state.space == Space::Apps {
            60
        } else {
            self.terminal_fps
        };
        if self.settings.width != width
            || self.settings.height != height
            || self.settings.fps != fps
        {
            // A static app may reuse its pixel buffer. Its cropped frame still
            // needs resubmitting when this presentation's dimensions change.
            self.last_frame = None;
            self.settings.width = width;
            self.settings.height = height;
            self.settings.fps = fps;
            self.desktop_send(DesktopCommand::Resize(self.settings.clone()));
            self.layout();
            for host in self.app_hosts.values() {
                if self.state.space != Space::Apps {
                    continue;
                }
                let _ = host.client.send(AppRequest::Resize {
                    settings: self.settings.clone(),
                });
            }
        }
        let focused_config = self.focused_config();
        let host = focused_config.host.as_deref().unwrap_or("local");
        let directory = focused_config.directory.clone().unwrap_or_else(|| {
            std::env::current_dir()
                .unwrap_or_default()
                .display()
                .to_string()
        });
        let rows = self.category_rows();
        let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        let capacity = |offset| crate::categories::sidebar_capacity(v.height as u16, offset, &ids);
        self.project_offset = self
            .project_offset
            .min(crate::categories::sidebar_max_offset(v.height as u16, &ids));
        // Rows differ in height, so the page size changes as the list
        // scrolls. Bring the open project into view only when the list or
        // its room changed, or scrolling would keep jumping back to it.
        let view = (v.height as u16, ids.len());
        if view != self.project_view {
            self.project_view = view;
            if let Some(index) = ids.iter().position(|id| *id == self.config.workspace) {
                self.project_offset = self.project_offset.min(index);
                while index >= self.project_offset + capacity(self.project_offset)
                    && self.project_offset < index
                {
                    self.project_offset += 1;
                }
            }
        }
        self.project_page_size = capacity(self.project_offset);
        drop(ids);
        drop(rows);
        let category_rows = self.category_rows();
        let projects = self.project_tabs(&category_rows);
        let (agent_name, agent_state) = self.agent_summary();
        let (terminals, terminal_status) = self.tab_entries();
        let active_app = &self.active_app;
        let apps = self
            .app_hosts
            .iter()
            .filter(|(_, h)| h.config.workspace == self.config.workspace)
            .flat_map(|(key, h)| {
                h.windows.iter().map(move |w| crate::shelf::AppCard {
                    action: format!("app:{key}:{}", w.id),
                    name: &w.name,
                    selected: active_app.as_ref() == Some(key) && h.selected == Some(w.id),
                })
            })
            .collect();
        let modal = self.modal.as_ref().map(|m| crate::shelf::Modal {
            preview_hint: m.kind.preview_hint(),
            end_terminal: matches!(m.kind, Prompt::TerminateTerminal(..)),
            catalog_available: m.catalog.is_some(),
            applications: m.catalog.as_ref().filter(|c| c.visible).map(|c| {
                crate::shelf::ApplicationPicker {
                    query: c.query.text(),
                    cursor: c.query.cursor(),
                    focused: c.focused,
                    status: &c.status,
                    selection_name: c
                        .matches()
                        .get(c.selected)
                        .and_then(|i| c.apps.get(*i))
                        .filter(|a| a.command == m.fields[0].1.text())
                        .map(|a| a.name.as_str()),
                    selected: c.selected,
                    count: c.matches().len(),
                    rows: c
                        .matches()
                        .into_iter()
                        .enumerate()
                        .skip(c.offset)
                        .take(crate::shelf::application_rows(v.height as u16))
                        .map(|(row, index)| {
                            (
                                row,
                                c.apps[index].name.as_str(),
                                c.apps[index].executable.as_str(),
                            )
                        })
                        .collect(),
                }
            }),
            title: match &m.kind {
                Prompt::WorkerNetwork(_) => "Allow network + local sockets beyond Nix?",
                Prompt::WorkerNix(r) if r.package.is_some() => "Approve local .#starflux package",
                Prompt::WorkerNix(_) => "Nix workers · prepare .#default or review .#starflux",
                Prompt::Preview(Some(_)) => "Requested · eve-convex · godvii",
                Prompt::Preview(None) => "eve-convex · godvii",
                Prompt::Category(_, _, _) => "Portfolio",
                Prompt::PluginLink => "Open link with plugin",
                Prompt::LinkPlugin(_) => "Link plugin / initially disabled",
                Prompt::InstallPlugin(_) => "Install plugin / initially disabled",
                Prompt::UpdatePlugin(_, _, _) => "Update plugin / review required",
                Prompt::UninstallPlugin(_, _) => "Uninstall managed plugin",
                Prompt::AttentionSearch => "Search attention inbox",
                Prompt::NotificationRetention(_) => "Notification retention",
                Prompt::Machine(_) => "Saved SSH machine",
                Prompt::MachineProject(_) => "Add project on SSH machine",
                Prompt::CreateWorktree(_) => "Create & open Git worktree",
                Prompt::RemoveWorktree(_, _) => "Remove Git worktree / retain branch",
                Prompt::Sessions(external) => {
                    if *external {
                        "Import an existing session"
                    } else {
                        "Sessions"
                    }
                }
                Prompt::NewSession => "Create session",
                Prompt::RenameSession(_, _) => "Rename session",
                Prompt::DeleteSession(_) => "Delete session and stop owned programs",
                Prompt::Deliver => "Deliver a file",
                Prompt::ProjectLocation(_) => "Edit project location",
                Prompt::RenameProject(_) => "Rename project",
                Prompt::RenameTab(_) => "Rename terminal tab",
                Prompt::RenameAgent(_) => "Rename agent",
                Prompt::RecoverTerminal(_, _, _) => "Recover terminal to a shell",
                Prompt::TerminateTerminal(_, _, _, _) => "End terminal?",
                Prompt::Project => "Add / reopen project",
                Prompt::Launch => "Launch app in this project",
                Prompt::RunCommand => "Set the project app command",
            },
            fields: m
                .fields
                .iter()
                .map(|(label, input)| crate::shelf::ModalField {
                    label,
                    text: input.text(),
                    cursor: input.cursor(),
                })
                .collect(),
            selected: m.selected,
            error: &m.error,
            sessions: self.session_model(),
        });
        let connected = self
            .active_app
            .as_ref()
            .and_then(|key| self.app_hosts.get(key))
            .is_some_and(|h| h.client.connected.load(Ordering::Acquire));
        let keyboard_status = self
            .keyboard
            .pending_hint()
            .or_else(|| self.panel_hint())
            .or_else(|| self.terminal_review_hint());
        let preview = self
            .portfolios
            .iter()
            .find_map(|(group, view)| {
                let launch = view.launch.as_ref()?;
                (crate::portfolio_agent::space_id(&self.config, group) == self.config.workspace)
                    .then_some(launch)
            })
            .map(|launch| {
                if self.preview.starts_with("Pending") {
                    format!("GUI pending · {launch}")
                } else {
                    launch.clone()
                }
            });
        let model = crate::shelf::Model {
            app_view: self.app_view_available,
            project: &self.config.workspace,
            project_label: self
                .config
                .label
                .as_deref()
                .unwrap_or(&self.config.workspace),
            project_offset: self.project_offset,
            project_total: self.projects.len(),
            sort_hover: self.sort_hover,
            sort_mode_hover: self.sort_mode_hover,
            project_hover: self
                .project_hover
                .as_deref()
                .or_else(|| {
                    (self.panel_focus == Some(focus_ui::Panel::Projects))
                        .then(|| {
                            category_rows
                                .get(self.category_cursor)
                                .map(|r| r.id.as_str())
                        })
                        .flatten()
                })
                .filter(|_| self.modal.is_none() && self.context_menu.is_none() && !self.git_open),
            project_manual: !self.navigation.recent,
            project_drag: self
                .project_drag
                .as_ref()
                .filter(|d| d.moved)
                .map(|d| (d.id.as_str(), d.gap)),
            project_sort_high: self.navigation.high_first,
            wave_phase: self.wave_phase,
            // Streaming apps should not compete with decorative sidebar frames
            // for frontend rasterization/presentation on the same connection.
            reduced_motion: self.reduced_motion || self.state.space == Space::Apps,
            directory: &directory,
            host,
            theme: &self.appearance.name,
            audio_label: if !self.audio_capable {
                "Local audio missing"
            } else if self.navigation.audio_muted {
                "Muted"
            } else if self.audio_failed.is_some() {
                "Audio unavailable"
            } else {
                "Audio on"
            },
            space: self.state.space,
            projects,
            closable_terminals: terminals
                .iter()
                .map(|(pane, _)| *pane)
                .filter(|pane| self.can_close_tab(*pane))
                .collect(),
            terminals,
            terminal_status,
            terminal: self.state.terminal,
            terminal_font_size: self.font_label(),
            split: self.state.split,
            plugin_overlay: self.state.plugin_overlay.is_some(),
            agent_name,
            agent_state,
            preview_review: self.preview_request().is_some(),
            preview: preview
                .as_deref()
                .unwrap_or("eve-convex · Launch or focus existing"),
            status: keyboard_status.as_deref().unwrap_or(&self.status),
            apps,
            app_desktop: self
                .active_app
                .as_ref()
                .and_then(|key| self.app_hosts.get(key))
                .map(|h| crate::shelf::DesktopMap {
                    size: h
                        .client
                        .latest
                        .lock()
                        .unwrap()
                        .as_ref()
                        .map_or([self.settings.width, self.settings.height], |f| {
                            [f.width, f.height]
                        }),
                    windows: &h.layout,
                    selected: h.windows.iter().position(|w| Some(w.id) == h.selected),
                }),
            connected,
            desktop_host: self
                .active_app
                .as_ref()
                .and_then(|key| self.app_hosts.get(key))
                .and_then(|h| h.config.host.as_deref())
                .unwrap_or("local"),
            modal,
            context_menu: self.context_menu.as_ref(),
            git: self.git_status(),
            git_open: self.git_open,
            git_scroll: self.git_scroll,
            transferring: self.transfer.is_some(),
            hover: self.hover.is_some(),
        };
        let cache_key = ((direct && self.native_terminal_cells) || self.state.space == Space::Apps)
            .then(|| {
                serde_json::to_vec(&(
                    v,
                    &self.appearance,
                    layout.sidebar.width,
                    slide,
                    &model,
                    self.visible_panes(),
                    self.panel_focus,
                ))
                .expect("Serialize graphical presentation")
            });
        if let Some(scene) = cache_key
            .as_ref()
            .and_then(|key| self.graphical_cache.get(key))
        {
            return scene;
        }
        let (mut chrome, mut foreground) = if let Some(progress) = slide {
            crate::shelf::sliding_surfaces(
                layout,
                &self.appearance,
                &model,
                progress,
                self.sidebar_preferred,
            )
        } else {
            crate::shelf::surfaces(layout, &self.appearance, &model)
        };
        if model
            .modal
            .as_ref()
            .and_then(|m| m.sessions.as_ref())
            .is_some_and(|s| s.rows.is_empty())
        {
            foreground.hits.retain(|h| {
                !matches!(
                    h.action.as_str(),
                    "sessions:choose" | "sessions:delete" | "sessions:rename" | "sessions:default"
                )
            });
        }
        if model.space == Space::Apps
            && (!model.connected
                || model
                    .app_desktop
                    .as_ref()
                    .is_none_or(|d| d.windows.is_empty()))
        {
            chrome.hits.retain(|h| {
                !matches!(
                    h.action.as_str(),
                    "apps:tile" | "apps:maximize" | "apps:close"
                )
            });
        }
        drop(model);
        if let Some(rect) = self.focus_rect() {
            foreground
                .nodes
                .push(starcore::native_surface::Primitive::Border {
                    rect,
                    color: self.appearance.accent.clone(),
                    radius: 0,
                });
        }

        // A dialog owns the entire input plane, including blank pixels.
        if self.cells_overlay() {
            chrome.hits.clear();
        }
        self.chrome_hits = chrome
            .hits
            .iter()
            .chain(&foreground.hits)
            .cloned()
            .collect();
        // Presenter-only affordance. Keep relay pointer routing unchanged.
        if layout.sidebar.width > 0 && !self.cells_overlay() && self.popup.is_none() {
            chrome.hits.push(HitRegion {
                rect: PixelRect::new(layout.sidebar.width - 6, 0, 12, layout.height),
                action: "sidebar:resize".into(),
            });
        }
        let mut scene = Scene::from_buffer(
            &starcore::ratatui::buffer::Buffer::empty(starcore::ratatui::layout::Rect::new(
                0, 0, v.columns, v.rows,
            )),
            v,
            0,
        );
        scene.background = self.appearance.bg.clone();
        // All graphical text lives in surfaces. Empty-buffer spans otherwise
        // repaint the default grid background beneath a cropped live canvas.
        scene.spans.clear();
        let terminal_rects = if direct && self.native_terminal_cells {
            self.visible_panes()
                .iter()
                .map(|(_, pane)| native_terminal_rect(*pane, content, v).0)
                .collect::<Vec<_>>()
        } else if self.state.space == Space::Apps && connected {
            vec![
                native_terminal_rect(
                    PixelRect::new(0, 0, content.width, content.height),
                    content,
                    v,
                )
                .0,
            ]
        } else {
            vec![]
        };
        scene.components.extend(crate::graphical::chrome(
            chrome,
            v,
            &terminal_rects,
            layout.sidebar.width,
        ));
        let source_size = if self.state.space == Space::Apps {
            self.active_app
                .as_ref()
                .and_then(|key| self.app_hosts.get(key))
                .and_then(|host| {
                    host.client
                        .latest
                        .lock()
                        .unwrap()
                        .as_ref()
                        .map(|frame| [frame.width, frame.height])
                })
                .unwrap_or([self.settings.width, self.settings.height])
        } else {
            [self.settings.width, self.settings.height]
        };
        let view = if self.state.space == Space::Apps {
            crate::app_view::view(source_size, content)
        } else {
            ContentView::new(source_size, content).unwrap()
        };
        self.view = Some(view);
        let kitty_frame_matches = self.desktop.as_ref().is_some_and(|d| {
            d.latest
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|f| f.width == width && f.height == height)
        });
        if (self.state.space == Space::Apps && connected)
            || (self.state.space != Space::Apps && (direct || kitty_frame_matches))
        {
            scene.components.push(Component::LiveCanvas {
                rect: Rect {
                    x: (u32::from(content.x) * u32::from(v.columns) / v.width.max(1)) as u16,
                    y: (u32::from(content.y) * u32::from(v.rows) / v.height.max(1)) as u16,
                    width: ((u32::from(content.width) * u32::from(v.columns) / v.width.max(1))
                        as u16)
                        .max(1),
                    height: ((u32::from(content.height) * u32::from(v.rows) / v.height.max(1))
                        as u16)
                        .max(1),
                },
                id: if self.state.space == Space::Apps {
                    "apps"
                } else {
                    "terminals"
                }
                .into(),
                view,
                interactive: self.modal.is_none() && self.context_menu.is_none() && !self.git_open,
            });
        }
        if direct && self.native_terminal_cells {
            for (_, pane) in self.visible_panes() {
                let (rect, _) = native_terminal_rect(pane, content, v);
                scene.components.push(Component::Terminal { rect });
            }
        }
        // Empty transparent overlays still cost a full-window alpha composite
        // in the native frontend. Add the layer only while an overlay exists.
        if !foreground.nodes.is_empty() {
            scene
                .components
                .push(crate::graphical::foreground(foreground, v));
        }
        if let Some(key) = cache_key {
            self.graphical_cache.store(key, &scene);
        }
        scene
    }
}
impl Workspace {
    fn handle_input(&mut self, input: Input) {
        if matches!(&input, Input::Notice { message } if message == "action:window:close-options") {
            use crate::shelf::{ContextMenu, MenuItem};
            // Closing a native window must never implicitly retire a shared PTY.
            if self.modal.is_some() || self.popup.is_some() || self.git_open {
                self.note("Finish or dismiss the open dialog before closing".into());
                return;
            }
            self.release();
            let mut items = vec![
                MenuItem {
                    label: "Cancel".into(),
                    hint: "Esc".into(),
                    action: "menu:dismiss".into(),
                },
                MenuItem {
                    label: "Close window".into(),
                    hint: "Keep programs running".into(),
                    action: "window:detach".into(),
                },
            ];
            let pane = self.state.selected();
            if self.state.space == Space::Terminals && self.can_close_tab(pane) {
                items.push(MenuItem {
                    label: format!("End terminal {}…", pane + 1),
                    hint: "All windows".into(),
                    action: format!("terminate-terminal:{pane}"),
                });
            }
            self.context_menu = Some(ContextMenu {
                position: [
                    (self.viewport.width / 2).saturating_sub(180) as u16,
                    (self.viewport.height / 2).saturating_sub(90) as u16,
                ],
                title: "Close window?".into(),
                subtitle: "Running agents keep their conversation locks".into(),
                items,
                selected: Some(0),
            });
            return;
        }
        if let Input::Notice { message } = &input
            && let Some(value) = message.strip_prefix("starflux-sidebar:")
            && !self.cells
            && self.sidebar_visible()
            && self.sidebar_slide.is_none()
            && !self.cells_overlay()
            && self.popup.is_none()
            && let Some((phase, px)) = value.split_once(':')
            && matches!(phase, "move" | "end")
            && let Ok(px) = px.parse::<u16>()
        {
            let previous = self.shelf_layout().sidebar.width;
            self.sidebar_preferred = Some(px);
            let width = self.shelf_layout().sidebar.width;
            self.sidebar_preferred = Some(width);
            if previous != width {
                self.layout();
            }
            if phase == "end"
                && let Err(error) = crate::project_state::data_root().and_then(|root| {
                    starcore::fs::write_private(
                        &root.join("sidebar-width"),
                        width.to_string().as_bytes(),
                    )?;
                    Ok(())
                })
            {
                self.note(format!("Saving sidebar width: {error}"));
            }
            return;
        }
        if let Input::Notice { message } = &input
            && matches!(message.as_str(), "starflux-header:0" | "starflux-header:1")
        {
            let header = message == "starflux-header:1";
            if header != self.window_header {
                self.window_header = header;
                self.graphical_cache = Default::default();
            }
            return;
        }
        crate::latency_trace::mark("0 ui-input");
        if let Input::Notice { message } = &input
            && let Some(rest) = message.strip_prefix(crate::pasted_files::PREFIX)
        {
            if let Err(error) = self.pasted_files(rest) {
                self.incoming_paste = None;
                self.note(format!("Pasted files: {error:#}"));
            }
            return;
        }
        if self.popup_input(&input) {
            return;
        }
        if self.terminal_link_input(&input) {
            return;
        }
        if self.keyboard_input(&input) {
            return;
        }
        if self.panel_input(&input) {
            return;
        }
        if self.terminal_review_input(&input) {
            return;
        }
        // A canvas may retain capture while an overlay opens. Its keys must
        // navigate the overlay rather than disappear or reach the program.
        let input = if self.modal.is_some() || self.context_menu.is_some() || self.git_open {
            match input {
                Input::Embedded { event, .. } => match event.kind {
                    EmbeddedKind::Key {
                        code,
                        modifiers,
                        phase,
                    } if phase != KeyPhase::Release => Input::Key { code, modifiers },
                    EmbeddedKind::Text { text } => Input::Paste { text },
                    _ => return,
                },
                other => other,
            }
        } else {
            input
        };
        if let Input::Notice { message } = &input {
            if self.font_notice(message) {
                return;
            }
            if matches!(
                message.as_str(),
                "window-focus:lost" | "window-focus:gained" | "focus-canvas:terminals"
            ) {
                self.notification_focused = message != "window-focus:lost";
                if message == "window-focus:lost" {
                    self.release();
                } else if self.state.space == Space::Apps {
                    self.app_keyboard_released = true;
                }
                self.publish_notification_focus();
                if message.starts_with("window-focus:") {
                    return;
                }
            }
            if message == "local-return-available" {
                self.local_return_available = true;
                return;
            }
            if let Some(machines) = message.strip_prefix("local-machines:") {
                self.local_machines = machine_ui::LocalMachine::parse(machines);
                return;
            }
            if message == "require-graphical" {
                self.require_graphical();
                return;
            }
            if message == "terminal-repaint-key" {
                if self.cells && self.cell_ui.terminal_focus && !self.cells_overlay() {
                    self.direct_input(EmbeddedKind::Key {
                        code: "char:l".into(),
                        modifiers: 2,
                        phase: KeyPhase::Press,
                    });
                }
                return;
            }
        }
        match &input {
            Input::Pointer {
                action,
                pixel,
                x,
                y,
                ..
            } if action == "move" && !self.native_pointers => {
                let point = pixel.unwrap_or([
                    u32::from(*x) * self.viewport.width / u32::from(self.viewport.columns.max(1)),
                    u32::from(*y) * self.viewport.height / u32::from(self.viewport.rows.max(1)),
                ]);
                self.sort_mode_hover = self.modal.is_none()
                    && self.context_menu.is_none()
                    && !self.git_open
                    && self.chrome_hits.iter().any(|h| {
                        h.action == "projects:sort:mode"
                            && h.rect.contains(point[0] as u16, point[1] as u16)
                    });
                self.sort_hover = self.modal.is_none()
                    && self.context_menu.is_none()
                    && !self.git_open
                    && self.chrome_hits.iter().any(|h| {
                        h.action == "projects:sort:direction"
                            && h.rect.contains(point[0] as u16, point[1] as u16)
                    });
                self.project_hover = self
                    .chrome_hits
                    .iter()
                    .find(|h| {
                        h.rect.x == 0
                            && h.action.starts_with("project:")
                            && h.rect.contains(point[0] as u16, point[1] as u16)
                    })
                    .and_then(|h| h.action.strip_prefix("project:"))
                    .map(str::to_owned);
            }
            Input::CancelPointer | Input::Embedded { .. } => {
                self.sort_hover = false;
                self.sort_mode_hover = false;
                self.project_hover = None;
            }
            _ => {}
        }
        if self.cells {
            if let Err(error) = self.cells_input(input) {
                self.note(format!("{error:#}"));
            }
            return;
        }
        if self.project_scroll_input(&input) || self.project_order_input(&input) {
            return;
        }
        let result = (|| -> Result<()> {
            // An overlay can also open via an action while a canvas owns keys.
            // Normalize those keys before dispatch, never forwarding them to a PTY.
            let input = match input {
                Input::Embedded { event, .. }
                    if self.git_open || self.context_menu.is_some() || self.modal.is_some() =>
                {
                    match event.kind {
                        EmbeddedKind::Key {
                            code,
                            modifiers,
                            phase,
                        } if phase != KeyPhase::Release => Input::Key { code, modifiers },
                        EmbeddedKind::Text { text } => Input::Paste { text },
                        _ => return Ok(()),
                    }
                }
                input => input,
            };
            if self
                .context_menu
                .as_ref()
                .is_some_and(|m| m.title == "Attention inbox")
                && matches!(&input,Input::Key{code,modifiers:0} if code=="char:/")
            {
                self.open_prompt(Prompt::AttentionSearch);
                return Ok(());
            }
            if self.git_open {
                match input {
                    Input::Key { code, .. } => match code.as_str() {
                        "escape" => self.git_open = false,
                        "down" | "pagedown" => self.action("git:scroll:down")?,
                        "up" | "pageup" => self.action("git:scroll:up")?,
                        "char:r" => self.refresh_git(true),
                        _ => {}
                    },
                    Input::Pointer {
                        action,
                        button,
                        pixel,
                        x,
                        y,
                        ..
                    } => {
                        if action == "scroll_up" || action == "scroll_down" {
                            self.action(if action == "scroll_up" {
                                "git:scroll:up"
                            } else {
                                "git:scroll:down"
                            })?;
                        } else if action == "down" && button == 0 {
                            let point = pixel.unwrap_or([
                                u32::from(x) * self.viewport.width
                                    / u32::from(self.viewport.columns.max(1)),
                                u32::from(y) * self.viewport.height
                                    / u32::from(self.viewport.rows.max(1)),
                            ]);
                            let hit = self
                                .chrome_hits
                                .iter()
                                .rev()
                                .find(|h| h.rect.contains(point[0] as u16, point[1] as u16))
                                .map(|h| h.action.clone());
                            if let Some(hit) = hit.filter(|h| h.starts_with("git:")) {
                                self.action(&hit)?;
                            }
                        }
                    }
                    Input::Notice { message } => {
                        if let Some(action) = message.strip_prefix("action:") {
                            self.action(action)?;
                        }
                    }
                    Input::Osc72 { text } => self.drop_message(&text)?,
                    _ => {}
                }
                return Ok(());
            }
            if self.context_menu.is_some() {
                match &input {
                    Input::Pointer { action, .. }
                        if action == "scroll_up" || action == "scroll_down" =>
                    {
                        self.menu_key(if action == "scroll_up" {
                            "pageup"
                        } else {
                            "pagedown"
                        })?;
                        return Ok(());
                    }
                    Input::Key { code, .. } => {
                        self.menu_key(code)?;
                        return Ok(());
                    }
                    Input::Embedded { .. } | Input::Paste { .. } => return Ok(()),
                    Input::CancelPointer => {
                        self.context_menu = None;
                        self.release();
                        return Ok(());
                    }
                    _ => {}
                }
            }
            // A menu can open over a dialog too: the session dropdown's "…".
            if (self.modal.is_none() || self.context_menu.is_some())
                && let Input::Pointer {
                    action,
                    button,
                    pixel,
                    x,
                    y,
                    ..
                } = &input
                && (self.context_menu.is_some() || (action == "down" && *button == 1))
            {
                let point = pixel.unwrap_or([
                    u32::from(*x) * self.viewport.width / u32::from(self.viewport.columns.max(1)),
                    u32::from(*y) * self.viewport.height / u32::from(self.viewport.rows.max(1)),
                ]);
                let hit = self
                    .chrome_hits
                    .iter()
                    .rev()
                    .find(|h| h.rect.contains(point[0] as u16, point[1] as u16))
                    .map(|h| h.action.clone());
                if self.context_menu.is_some() {
                    if action == "down" {
                        if *button == 0 {
                            if let Some(hit) = hit {
                                self.action(&hit)?;
                            }
                        } else {
                            self.context_menu = None;
                        }
                    } else if action == "move" && !self.native_pointers {
                        let selected = hit
                            .as_deref()
                            .and_then(|h| h.strip_prefix("menu:item:"))
                            .and_then(|i| i.parse().ok());
                        if let Some(menu) = &mut self.context_menu
                            && selected.is_some()
                        {
                            menu.selected = selected;
                        }
                    }
                } else {
                    let tab = hit
                        .as_deref()
                        .and_then(|s| s.strip_prefix("terminate-terminal:"))
                        .map(|id| format!("terminal:{id}"));
                    self.open_context_menu(
                        tab.as_deref().or(hit.as_deref()),
                        [point[0] as u16, point[1] as u16],
                    );
                }
                return Ok(());
            }
            if self.modal.is_some() {
                match input {
                    Input::Key { code, modifiers } => self.modal_key(code, modifiers)?,
                    Input::Paste { text } => {
                        let modal = self.modal.as_mut().unwrap();
                        if let Some(catalog) =
                            modal.catalog.as_mut().filter(|c| c.visible && c.focused)
                        {
                            catalog.query.paste(&text);
                            self.choose_application(0);
                        } else {
                            modal.fields[modal.selected].1.paste(&text)
                        }
                    }
                    Input::Pointer {
                        action,
                        button,
                        pixel,
                        x,
                        y,
                        ..
                    } if action == "down" => {
                        let point = pixel.unwrap_or([
                            u32::from(x) * self.viewport.width
                                / u32::from(self.viewport.columns.max(1)),
                            u32::from(y) * self.viewport.height
                                / u32::from(self.viewport.rows.max(1)),
                        ]);
                        let action = self
                            .chrome_hits
                            .iter()
                            .rev()
                            .find(|h| h.rect.contains(point[0] as u16, point[1] as u16))
                            .map(|h| h.action.clone());
                        if button == 0
                            && action.as_deref() == Some("modal:accept")
                            && matches!(
                                self.modal.as_ref().map(|m| &m.kind),
                                Some(Prompt::WorkerNix(_) | Prompt::WorkerNetwork(_))
                            )
                        {
                            self.accept_prompt()?;
                        } else if let Some(action) = action
                            && !self.preview_pointer(&action, button)?
                        {
                            self.action(&action)?
                        }
                    }
                    Input::Pointer { action, .. }
                        if action == "scroll_up" || action == "scroll_down" =>
                    {
                        if self.modal.as_ref().is_some_and(|m| m.sessions.is_some()) {
                            self.choose_session_row(if action == "scroll_up" { -1 } else { 1 });
                        } else {
                            self.action(if action == "scroll_up" {
                                "modal:apps:up"
                            } else {
                                "modal:apps:down"
                            })?;
                        }
                    }
                    Input::Osc72 { text } => self.drop_message(&text)?,
                    _ => {}
                }
                return Ok(());
            }
            match input {
                Input::Embedded { event, .. } => self.embedded(event.kind),
                Input::Osc72 { text } => self.drop_message(&text)?,
                Input::Paste { text } => self.paste(text),
                Input::Key { code, .. } => match code.as_str() {
                    "char:q" => self.quit = true,
                    "char:t" => self.cycle_theme()?,
                    "char:1" => self.set_space(Space::Agent),
                    "char:2" => self.set_space(Space::Terminals),
                    "char:n" => self.action("terminal:new")?,
                    "char:p" => self.open_prompt(Prompt::Project),
                    "char:[" | "char:]" => {
                        if let Some(index) = self
                            .projects
                            .iter()
                            .position(|c| c.workspace == self.config.workspace)
                        {
                            let next = if code == "char:[" {
                                (index + self.projects.len() - 1) % self.projects.len()
                            } else {
                                (index + 1) % self.projects.len()
                            };
                            let id = self.projects[next].workspace.clone();
                            self.switch_project(&id)?;
                        }
                    }
                    "escape" => self.action("cancel-transfer")?,
                    _ => {}
                },
                Input::Pointer {
                    action,
                    pixel,
                    x,
                    y,
                    ..
                } if matches!(action.as_str(), "scroll_up" | "scroll_down") => {
                    let point = pixel.unwrap_or([
                        u32::from(x) * self.viewport.width
                            / u32::from(self.viewport.columns.max(1)),
                        u32::from(y) * self.viewport.height / u32::from(self.viewport.rows.max(1)),
                    ]);
                    let layout = self.shelf_layout();
                    if point[0] < u32::from(layout.sidebar.width) {
                        self.action(if action == "scroll_up" {
                            "projects:scroll:up"
                        } else {
                            "projects:scroll:down"
                        })?;
                    }
                }
                Input::Pointer {
                    action,
                    button,
                    pixel,
                    x,
                    y,
                    ..
                } if action == "down" => {
                    let point = pixel.unwrap_or([
                        u32::from(x) * self.viewport.width
                            / u32::from(self.viewport.columns.max(1)),
                        u32::from(y) * self.viewport.height / u32::from(self.viewport.rows.max(1)),
                    ]);
                    let action = self
                        .chrome_hits
                        .iter()
                        .rev()
                        .find(|h| h.rect.contains(point[0] as u16, point[1] as u16))
                        .map(|h| h.action.clone());
                    if let Some(action) = action {
                        if button == 2 && self.middle_click_tab(&action)? {
                            return Ok(());
                        }
                        self.action(&action)?;
                    }
                }
                Input::Notice { message } => {
                    if message == "focus-canvas:terminals" && self.state.space != Space::Apps {
                        self.desktop_send(DesktopCommand::FocusApp(app_id(
                            &self.config.workspace,
                            self.config.canonical_pane(self.state.selected()),
                        )));
                    } else if let Some(paths) = message.strip_prefix("drop:") {
                        self.deliver(self.state.selected(), serde_json::from_str(paths)?)
                    } else if let Some(action) = message.strip_prefix("action:") {
                        self.action(action)?
                    } else if let Some(error) = message.strip_prefix("clipboard-image:failed:") {
                        self.note(format!("Clipboard image: {error}"))
                    }
                }
                Input::CancelPointer => self.release(),
                _ => {}
            }
            Ok(())
        })();
        if let Err(e) = result {
            self.receiving = None;
            self.osc("t=r:o=0:i=1", None);
            self.note(format!("{e:#}"));
        }
    }
    /// Typing goes to the terminals when a window opens, after a mouse click
    /// outside them and after adding a project, unless something that takes
    /// keys is open (a dialog, menu or panel). Keyboard navigation (Tab, F6,
    /// Ctrl+Esc) keeps its own focus.
    fn focus_terminals(&mut self) {
        if !self.cells
            && self.state.space != Space::Apps
            && self.modal.is_none()
            && self.context_menu.is_none()
            && !self.git_open
            && self.panel_focus.is_none()
            && self.popup.is_none()
            && self.project_drag.is_none()
        {
            self.effects.push(ServerMessage::FocusCanvas {
                canvas: "terminals".into(),
            });
        }
    }
}
impl Controller for Workspace {
    fn capabilities(
        &mut self,
        capabilities: starcore::terminal_graphics::capabilities::Capabilities,
    ) {
        self.browser.set_available(capabilities.open_urls_v1);
        self.close_audio();
        self.cells = capabilities.cell_presentation.unwrap_or(false);
        self.app_view_available = crate::features::app_view(&capabilities);
        if !self.app_view_available && self.state.space == Space::Apps {
            self.state.space = Space::Terminals;
        }
        self.check_presentation();
        let legacy = !self.cells && !crate::terminal::direct();
        if legacy != self.desktop.is_some() {
            self.release();
            self.desktop = legacy.then(|| Desktop::start(self.settings.clone()));
            self.terminals.clear();
            for stopped in self.session_monitors.values() {
                stopped.store(true, Ordering::Release);
            }
            self.session_monitors.clear();
            self.registered.clear();
            self.launched.clear();
            self.ensure_sessions();
        }
        {
            self.fonts = Default::default();
            self.native_terminal_cells = capabilities.native_terminal_cells;
            self.native_font_points = capabilities.native_font_millipoints;
            self.initial_native_font_points = capabilities.native_font_millipoints;
            self.native_layout_key.clear();
            for terminal in self.terminals.values_mut() {
                terminal.reset_native();
            }
            if self.desktop.is_none() && !self.native_terminal_cells {
                self.note(
                    "Update the local STAR/CORE terminal frontend to enable native Kitty terminals"
                        .into(),
                );
            }
        }
        self.pointer_hiding = capabilities.pointer_hiding;
        self.cursor_policy_sent = None;
        self.audio_capable = capabilities.audio_relay || capabilities.audio_pcm_v2;
        self.audio_pcm_v2 = capabilities.audio_pcm_v2;
        self.video.stop();
        self.video_failed = false;
        self.video_capable = !self.cells
            && self.app_view_available
            && capabilities.canvas_video
            && !capabilities.local_frames
            && capabilities.streamed_frames;
        self.video_high_quality = serde_json::to_value(capabilities)
            .ok()
            .is_some_and(|v| v["canvas_video_high_quality"] == true);
        self.video.set_high_quality(self.video_high_quality);
        self.video.set_pipelined(
            cfg!(feature = "lossless-canvas")
                && serde_json::to_value(capabilities)
                    .ok()
                    .is_some_and(|v| v["canvas_video_pipelined"] == true),
        );
        self.terminal_transport = if self.cells {
            "parent-terminal-cells"
        } else if self.desktop.is_none() {
            "native-kitty-cells"
        } else if capabilities.local_frames {
            "mapped-rgba"
        } else if serde_json::to_value(capabilities)
            .ok()
            .is_some_and(|v| v["lossless_frames"] == true)
        {
            "lossless-png-delta"
        } else {
            "jpeg-compatibility"
        };
        self.audio_failed = None;
        if std::env::var_os("STAR_GRAPHICS_FONT_DEBUG").is_some() {
            eprintln!(
                "Controller font report: {}",
                serde_json::to_value(capabilities).unwrap()
            );
        }
        self.reconnect_saved_apps();
        if let Some(view) = crate::refresh::take_view(&self.controller_id)
            && view.project == self.config.workspace
            && let Some(key) = view.app
            && let Some(host) = self.app_hosts.get_mut(&key)
        {
            host.selected = view.window;
            self.active_app = Some(key);
        }
        self.typography = serde_json::to_value(capabilities)
            .ok()
            .and_then(|v| serde_json::from_value(v["terminal_typography"].clone()).ok())
            .filter(crate::terminal::FontMetrics::valid);
        self.refresh_kitty_fonts();
        // A window opens already focused, so no activation hands the
        // terminals the keyboard: ask for it once the frontend is known.
        self.focus_terminals();
    }
    fn tick(&mut self) {
        crate::latency_trace::mark("t ui-tick");
        let visible = self
            .visible_panes()
            .into_iter()
            .map(|(id, _)| id)
            .collect::<Vec<_>>();
        for ((project, pane), terminal) in &mut self.terminals {
            terminal.visible(project == &self.config.workspace && visible.contains(pane));
        }

        self.popup_tick();
        if self.sessions_retry_at.elapsed() >= Duration::from_secs(3) {
            self.sessions_retry_at = Instant::now();
            self.ensure_sessions();
        }
        self.session_capture
            .retain(|key, _| self.session_monitors.contains_key(key));
        self.session_sources
            .retain(|key, _| self.session_monitors.contains_key(key));
        for (key, capture) in &self.session_capture {
            let enabled = if key.0 == self.config.workspace {
                self.state.save_terminal_screens
            } else {
                self.states
                    .get(&key.0)
                    .is_none_or(|s| s.save_terminal_screens)
            };
            capture.store(
                enabled && !self.terminals.contains_key(key),
                Ordering::Release,
            );
        }
        if let Some(error) = self.screen_writer.error() {
            self.note(error);
        }
        let idle = !self.recently_active(Duration::from_secs(10));
        if self.shared_synced_at.elapsed() >= Duration::from_millis(if idle { 1000 } else { 250 }) {
            if let Err(error) = self.leave_removed_worktree() {
                self.note(format!("Worktree project: {error:#}"));
            }
            if let Err(e) = self.sync_project() {
                self.note(format!("Shared project: {e:#}"));
            }
            self.shared_synced_at = Instant::now();
        }
        self.sync_audio();
        self.refresh_git(false);
        self.refresh_activity();
        for event in self.rx.try_iter().collect::<Vec<_>>() {
            match event {
                Event::AttentionInbox(token, result) => {
                    if self.attention_token == Some(token) {
                        self.attention_loading = false;
                        if self.context_menu.as_ref().is_some_and(|m| {
                            matches!(m.title.as_str(), "Attention inbox" | "Loading attention…")
                        }) {
                            match result {
                                Ok(items) => self.attention_render(items),
                                Err(e) => {
                                    self.note(format!("Attention inbox: {e}"));
                                    self.context_menu = None;
                                }
                            }
                        }
                    }
                }
                Event::AttentionUpdated(result) => {
                    match result {
                        Ok(r) => {
                            let mut message = if let Some(count) = r["updated"].as_u64() {
                                format!("Notifications marked read: {count}")
                            } else {
                                let removed = r["projects"]
                                    .as_array()
                                    .into_iter()
                                    .flatten()
                                    .filter_map(|p| p["removed"].as_u64())
                                    .sum::<u64>();
                                format!("Expired notifications removed: {removed}")
                            };
                            let failures = r["errors"].as_array().map_or(0, Vec::len);
                            if failures > 0 {
                                message.push_str(&format!(" · {failures} project updates failed; refresh the inbox for details"));
                            }
                            self.note(message);
                        }
                        Err(e) => self.note(format!("Notifications: {e}")),
                    }
                    if self.modal.is_none() && self.context_menu.is_none() {
                        let _ = self.attention_load(false);
                    }
                }
                Event::Plugins(token, target, result) => self.plugin_result(token, &target, result),
                Event::PluginPaneOpened(generation, result) => {
                    self.plugin_pane_opened(generation, *result)
                }
                Event::MachineAgents(token, machines, panes, more, machine, result) => {
                    self.machine_agents_result(token, machines, panes, more, machine, result);
                }
                Event::MachineSwitch(token, project, destination, result) => {
                    if self.machine_switch_token != Some(token) {
                        continue;
                    }
                    self.machine_switch_token = None;
                    if self.config.workspace != project
                        || self.modal.is_some()
                        || !self
                            .context_menu
                            .as_ref()
                            .is_some_and(|menu| menu.title == machine_ui::SWITCH_MENU)
                        || self.transfer.is_some()
                        || self.receiving.is_some()
                        || self.popup.is_some()
                    {
                        self.note("Machine switch canceled because this view changed".into());
                        continue;
                    }
                    self.context_menu = None;
                    let result = result.and_then(|()| {
                        self.release();
                        self.save();
                        crate::refresh::request_switch(&self.controller_id, destination)
                            .map_err(|error| format!("{error:#}"))
                    });
                    if let Err(error) = result {
                        self.note(format!("Machine switch: {error}"));
                    } else {
                        self.effects.push(ServerMessage::Error {
                            message: crate::refresh::SWITCH_SIGNAL.into(),
                        });
                        self.quit = true;
                    }
                }
                Event::MachineChecked(machine, token, result) => {
                    if self.machine_pending.get(&machine.id) != Some(&token) {
                        continue;
                    }
                    self.machine_pending.remove(&machine.id);
                    if crate::machines::get(&machine.id)
                        .is_ok_and(|m| m.revision == machine.revision)
                    {
                        let result = match result {
                            Ok(r) => {
                                self.note(format!(
                                    "{}: SSH connected / project terminals {} / workspace API {}",
                                    machine.label,
                                    if r["project_terminals_ready"] == true {
                                        "ready"
                                    } else {
                                        "unavailable"
                                    },
                                    if r["workspace_api_ready"] == true {
                                        "ready"
                                    } else {
                                        "unavailable"
                                    }
                                ));
                                r
                            }
                            Err(error) => {
                                self.note(format!("{}: {error}", machine.label));
                                json!({"machine":machine.id,"revision":machine.revision,"error":error})
                            }
                        };
                        self.machine_checks.insert(machine.id.clone(), result);
                        if self
                            .context_menu
                            .as_ref()
                            .is_some_and(|m| m.title == "SSH machine")
                            && self
                                .machine_profile
                                .as_ref()
                                .is_some_and(|m| m.id == machine.id)
                        {
                            self.machine_details(machine);
                        }
                    }
                }
                Event::Worktrees(config, token, result, lock_error, previous_target) => {
                    if self.worktree_token == Some(token)
                        && self
                            .context_menu
                            .as_ref()
                            .is_some_and(|m| m.title == "Git worktrees")
                    {
                        if let Some(error) = lock_error {
                            self.note(format!("Worktree lock: {error}"));
                        }
                        match result {
                            Ok(catalog) => {
                                self.worktree_menu(*config, catalog, previous_target.as_ref())
                            }
                            Err(error) => {
                                self.note(format!("Worktrees: {error}"));
                                self.context_menu = None;
                            }
                        }
                    }
                }
                Event::WorktreeOpened(origin, token, result) => {
                    if self.worktree_token == Some(token) {
                        match result {
                            Ok(config) => {
                                if self.config.workspace == origin {
                                    if let Err(e) = self.reopen_project(*config) {
                                        self.note(format!("Open worktree: {e:#}"));
                                    }
                                } else {
                                    self.note(format!(
                                        "Worktree project ready: {}",
                                        config.label.as_deref().unwrap_or(&config.workspace)
                                    ));
                                }
                            }
                            Err(error) => self.note(format!("Worktree: {error}")),
                        }
                    }
                }
                Event::WorktreeRemoved(token, result) => {
                    if self.worktree_token == Some(token) {
                        match result {
                            Ok(_) => {
                                self.worktree_catalog = None;
                                self.note("Worktree removed / branch retained".into());
                            }
                            Err(error) => self.note(format!("Worktree: {error}")),
                        }
                    }
                }
                Event::SessionEntries(token, result) => {
                    if let Some(m) = self.modal.as_mut()
                        && let Some(p) = m.sessions.as_mut()
                        && p.token == token
                    {
                        p.loading = false;
                        match result {
                            Ok(entries) => p.items = entries,
                            Err(error) => m.error = error,
                        }
                    }
                }
                Event::SessionImported(token, result) => {
                    if self
                        .modal
                        .as_ref()
                        .and_then(|m| m.sessions.as_ref())
                        .is_some_and(|p| p.token == token)
                    {
                        match result {
                            Ok(config) => {
                                self.modal = None;
                                if let Err(error) = self.open_session(*config) {
                                    self.note(format!("Open imported session: {error:#}"));
                                }
                            }
                            Err(error) => {
                                if let Some(m) = self.modal.as_mut() {
                                    m.error = error;
                                    if let Some(p) = m.sessions.as_mut() {
                                        p.loading = false;
                                    }
                                }
                            }
                        }
                    }
                }
                Event::SessionDeleted(result) => {
                    self.open_prompt(Prompt::Sessions(false));
                    if let Err(error) = result {
                        if let Some(m) = self.modal.as_mut() {
                            m.error = error;
                        }
                    } else {
                        self.note(
                            "Session deleted / external tmux and multiplexer sessions preserved"
                                .into(),
                        );
                    }
                }
                Event::Selected(serial, text) => {
                    if serial == self.selection_serial {
                        self.effects.push(ServerMessage::Clipboard { text });
                    }
                }
                Event::Portfolio(session, views) => {
                    self.portfolio_at = Some(Instant::now());
                    if session == crate::session_catalog::group(&self.config) {
                        crate::portfolio_activity::refresh(&mut self.portfolios, views);
                        if let Some(modal) = &mut self.modal
                            && let Prompt::Preview(Some(r)) = &modal.kind
                            && !r.current(&self.portfolios)
                        {
                            modal.error =
                                "Request expired, changed or handled elsewhere. Close to refresh."
                                    .into();
                        }
                    }
                }
                Event::Activity(activity, scan) => {
                    let count_changed = self.attention_unread != scan.unread.len();
                    self.attention_unread = scan.unread.len();
                    let unread_ids = scan.unread.iter().collect::<BTreeSet<_>>();
                    self.attention_seen.retain(|id| unread_ids.contains(id));
                    let eligible = scan.eligible.iter().collect::<BTreeSet<_>>();
                    let new = scan
                        .unread
                        .iter()
                        .filter(|id| self.attention_seen.insert((*id).clone()))
                        .filter(|id| eligible.contains(id))
                        .count()
                        > 0;
                    if new
                        || (count_changed
                            && !scan.eligible.is_empty()
                            && self.status.starts_with("Attention inbox:"))
                    {
                        let shortcut = self
                            .keyboard
                            .help()
                            .into_iter()
                            .find(|(_, _, action)| action == "attention")
                            .map(|(_, hint, _)| format!(" · {hint}"))
                            .unwrap_or_default();
                        self.note(format!(
                            "Attention inbox: {} unread{shortcut}",
                            self.attention_unread
                        ));
                    }
                    self.notification_error = scan.error;
                    if !self.attention_loading
                        && self
                            .context_menu
                            .as_ref()
                            .is_some_and(|m| m.title == "Attention inbox")
                    {
                        let _ = self.attention_load(true);
                    }
                    self.navigation.observe(&activity, crate::navigation::now());
                    self.activity = activity;
                    self.activity_pending = false;
                    self.activity_at = Instant::now();
                    self.sort_projects(false);
                }
                Event::SavedScreen(project, pane, epoch, token, result) => {
                    if self.session_epochs.get(&(project.clone(), pane)) != Some(&epoch) {
                        continue;
                    }
                    if let Some(terminal) = self.terminals.get_mut(&(project, pane)) {
                        match result {
                            Ok(saved) => {
                                if let Err(e) = terminal.review_saved(token, &saved) {
                                    self.note(format!("Saved screen: {e:#}"));
                                }
                            }
                            Err(error) => terminal.review_loaded(token, Err(error)),
                        }
                    }
                }
                Event::TerminalHistory(project, pane, epoch, token, result) => {
                    if let Some(config) = self
                        .projects
                        .iter()
                        .chain([&self.config])
                        .find(|p| p.workspace == project)
                        && let Ok(state) = ProjectState::load(config)
                        && state.terminal_epochs.get(&pane) == epoch.as_ref()
                        && state.terminal_ids().contains(&pane)
                        && let Some(terminal) =
                            self.terminals.get_mut(&(config.workspace.clone(), pane))
                    {
                        terminal.review_loaded(token, result);
                    }
                }
                Event::Git(location, status) => {
                    self.git_pending.remove(&location);
                    self.git.insert(location, (*status, Instant::now()));
                }
                Event::Applications(source, token, result) => {
                    if let Some(modal) = self.modal.as_mut()
                        && let Some(catalog) = modal.catalog.as_mut()
                        && catalog.source == source
                        && format!(
                            "{}\n{}",
                            modal.fields[2].1.text().trim(),
                            modal.fields[3].1.text().trim()
                        ) == source
                        && catalog.changed == token
                    {
                        match result {
                            Ok(apps) => {
                                catalog.status = format!("{} registered applications", apps.len());
                                catalog.apps = apps;
                            }
                            Err(error) => catalog.status = error,
                        }
                        if modal.fields[0].1.text().is_empty() {
                            self.choose_application(0);
                        }
                    }
                }
                Event::EnsureFailed(project, pane, error, stopped) => {
                    let key = (project.clone(), pane);
                    if stopped.load(Ordering::Acquire)
                        || !self
                            .session_monitors
                            .get(&key)
                            .is_some_and(|current| Arc::ptr_eq(current, &stopped))
                    {
                        continue;
                    }
                    stopped.store(true, Ordering::Release);
                    self.session_monitors.remove(&key);
                    self.registered.remove(&key);
                    if self.health.get(&key).is_none_or(|v| v["error"] != error) {
                        self.note(format!(
                            "{project} / terminal {}: {error} · reconnecting",
                            pane + 1
                        ));
                    }
                    self.health.insert(
                        key,
                        json!({"alive":false,"error":error,"reconnecting":true}),
                    );
                }
                Event::Ready(config, pane) => {
                    let restored = config
                        .adopted
                        .get(&pane)
                        .is_some_and(|t| t.retired(&config, pane));
                    if self.navigation.closed_projects.contains(&config.workspace) {
                        continue;
                    }
                    if config.agent_mux.is_none()
                        || (config.workspace == self.config.workspace
                            && self.visible_panes().iter().any(|(id, _)| *id == pane))
                    {
                        self.launch(*config, pane);
                    }
                    self.note(
                        if restored {
                            "Terminal shell restored after reboot / saved conversations retained"
                        } else {
                            "Project session connected / process retained"
                        }
                        .into(),
                    )
                }
                Event::Recovered(config, pane) => {
                    let key = (config.workspace.clone(), pane);
                    if let Some(project) = self
                        .projects
                        .iter_mut()
                        .find(|p| p.workspace == config.workspace)
                    {
                        project.adopted = config.adopted.clone();
                    }
                    if self.config.workspace == config.workspace {
                        self.config.adopted = config.adopted.clone();
                    }
                    self.terminals.remove(&key);
                    self.launched.remove(&key);
                    self.health.remove(&key);
                    if let Some(stopped) = self.session_monitors.remove(&key) {
                        stopped.store(true, Ordering::Release);
                    }
                    self.registered.remove(&key);
                    self.native_layout_key.clear();
                    if self.config.workspace == config.workspace {
                        if let Err(error) = self.state.sync_shared(&self.config) {
                            self.note(format!("Reload recovered terminal: {error:#}"));
                            continue;
                        }
                        self.ensure_sessions();
                    }
                    self.launch(*config, pane);
                    self.layout();
                    self.note("Terminal reconnected".into());
                }
                Event::Terminated(config, pane, epoch) => {
                    let key = (config.workspace.clone(), pane);
                    if self.session_epochs.get(&key) == Some(&epoch) {
                        if let Some(stopped) = self.session_monitors.remove(&key) {
                            stopped.store(true, Ordering::Release);
                        }
                        self.registered.remove(&key);
                        self.session_epochs.remove(&key);
                        self.terminals.remove(&key);
                        self.health.remove(&key);
                        self.launched.remove(&key);
                    }
                    if let Some(project) = self
                        .projects
                        .iter_mut()
                        .find(|p| p.workspace == config.workspace)
                    {
                        project.adopted = config.adopted.clone();
                    }
                    if self.config.workspace == config.workspace {
                        self.config.adopted = config.adopted.clone();
                        if let Err(e) = self.state.sync_shared(&self.config) {
                            self.note(format!("Reload terminated terminal: {e:#}"));
                        }
                        self.cell_ui.terminal_focus = true;
                        self.layout();
                        self.save();
                    }
                    self.note("Terminal terminated / other sessions retained".into());
                }
                Event::AgentMuxIdentity(token, project, result) => {
                    if self.agent_mux_identity_request == Some(token)
                        && self.config.workspace == project
                        && let Some(menu) = self
                            .context_menu
                            .as_mut()
                            .filter(|m| m.title == "Agent status")
                    {
                        self.agent_mux_identity_request = None;
                        if let Some(item) = menu.items.last_mut() {
                            item.label = match result {
                                Ok(health) if health["pid"].is_number() => format!(
                                    "{} pane {} · shell PID {}",
                                    crate::agent_mux::display_name(),
                                    health["pane_id"].as_str().unwrap_or("unknown"),
                                    health["pid"]
                                ),
                                Ok(health) => health["identity_error"]
                                    .as_str()
                                    .map(String::from)
                                    .unwrap_or_else(|| {
                                        format!(
                                            "{} process identity unavailable",
                                            crate::agent_mux::display_name()
                                        )
                                    }),
                                Err(error) => format!(
                                    "{} process identity unavailable · {error}",
                                    crate::agent_mux::display_name()
                                ),
                            };
                            item.hint = "Read only".into();
                        }
                    }
                }
                Event::Health(project, pane, value, stopped) => {
                    if stopped.load(Ordering::Acquire) {
                        continue;
                    }
                    if value["exited"] == true && value["reaped"] == true {
                        if let Err(error) = self.remove_exited_terminal(&project, pane) {
                            self.note(format!("Close exited terminal: {error:#}"));
                        }
                    } else {
                        self.health.insert((project, pane), value);
                    }
                }
                Event::Preview(status) => {
                    self.preview = status.clone();
                    self.note(status);
                }
                Event::Status(status) => self.status = status,
                Event::Delivered(project, pane, path) => {
                    self.transfer = None;
                    self.note(format!(
                        "Copied to {project} / session {}: {path} / press Enter when ready",
                        pane + 1
                    ));
                }
                Event::AppDelivered(key, window, uris) => {
                    self.transfer = None;
                    if let Some(host) = self.app_hosts.get(&key)
                        && host.windows.iter().any(|w| w.id == window)
                    {
                        let result =
                            host.client
                                .send(AppRequest::Focus { window })
                                .and_then(|_| {
                                    host.client.send(AppRequest::Input {
                                        input: DesktopInput::Paste {
                                            text: uris,
                                            mime: "text/uri-list".into(),
                                        },
                                    })
                                });
                        match result {
                            Ok(()) => self.note(
                                "File copied to app host / URI clipboard offered to selected app"
                                    .into(),
                            ),
                            Err(e) => self.note(format!("App delivery: {e:#}")),
                        }
                    } else {
                        self.note("File staged on app host; original destination app closed before delivery".into())
                    }
                }
                Event::TransferFailed(message) => {
                    self.transfer = None;
                    self.note(message)
                }
                Event::Error(message) => self.note(message),
            }
        }
        // A hidden tmux client retains its initial/default size and can become
        // the latest client when another window creates a tab. Keep attachments
        // only for visible panes; monitors and backend processes stay alive.
        if self.desktop.is_none() && self.native_terminal_cells {
            let visible = self.visible_panes();
            self.terminals.retain(|(project, pane), _| {
                project == &self.config.workspace && visible.iter().any(|(id, _)| id == pane)
            });
            for (pane, _) in visible {
                if self
                    .health
                    .get(&(self.config.workspace.clone(), pane))
                    .is_some_and(|health| health["alive"] == true)
                {
                    self.launch(self.config.clone(), pane);
                }
            }
        }
        for (key, terminal) in &mut self.terminals {
            if let Some(config) = self
                .projects
                .iter()
                .find(|config| config.workspace == key.0)
                .cloned()
                && let Some(token) = terminal.take_history_request()
            {
                let pane = key.1;
                let epoch = self.session_epochs.get(key).cloned().flatten();
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    let result = (|| -> Result<_> {
                        ensure!(
                            ProjectState::load(&config)?.terminal_epochs.get(&pane)
                                == epoch.as_ref(),
                            "Terminal changed before history capture"
                        );
                        let history = config.terminal_history(pane)?;
                        ensure!(
                            ProjectState::load(&config)?.terminal_epochs.get(&pane)
                                == epoch.as_ref(),
                            "Terminal changed during history capture"
                        );
                        Ok(history)
                    })()
                    .map_err(|error| format!("{error:#}"));
                    let _ = tx.send(Event::TerminalHistory(
                        config.workspace,
                        pane,
                        epoch,
                        token,
                        result,
                    ));
                });
            }
            if let Some(text) = terminal.take_clipboard() {
                self.effects.push(ServerMessage::Clipboard { text });
            }
            if let Err(error) = terminal.poll() {
                self.status = format!("Terminal: {error:#}");
            }
            if let Some(notice) = terminal.take_connection_notice() {
                self.status = notice;
            }
            if terminal.snapshot_due()
                && (if key.0 == self.config.workspace {
                    self.state.save_terminal_screens
                } else {
                    self.states
                        .get(&key.0)
                        .is_none_or(|s| s.save_terminal_screens)
                })
                && let Some(config) = self
                    .projects
                    .iter()
                    .chain([&self.config])
                    .find(|c| c.workspace == key.0)
                && let Some(health) = self.health.get(key).filter(|h| h["alive"] == true)
            {
                let epoch = self.session_epochs.get(key).cloned().flatten();
                match terminal.snapshot_capture(config, key.1, epoch, health) {
                    Ok(screen) => terminal
                        .snapshot_attempted(self.screen_writer.submit(config.clone(), screen)),
                    Err(e) => {
                        terminal.snapshot_attempted(false);
                        self.status = format!("Saved screen: {e:#}");
                    }
                }
            }
        }
        let ended_imports = self
            .terminals
            .iter()
            .filter(|((project, pane), terminal)| {
                terminal.exited_successfully
                    && self
                        .projects
                        .iter()
                        .find(|config| &config.workspace == project)
                        .and_then(|config| config.agent_mux.as_ref())
                        .is_some_and(|source| source.panes.contains_key(pane))
            })
            .map(|(key, _)| key.clone())
            .collect::<Vec<_>>();
        for (project, pane) in ended_imports {
            if let Err(error) = self.remove_exited_terminal(&project, pane) {
                self.note(format!("Close exited terminal: {error:#}"));
            }
        }
        let mut plane_commands = Vec::new();
        let mut plane_views = BTreeSet::new();
        let planes_pending = self.effects.iter().any(|effect| {
            matches!(effect, ServerMessage::Osc72 { meta, .. } if meta == crate::graphics_frontend::META)
        });
        if self.popup.is_none()
            && self.desktop.is_none()
            && self.native_terminal_cells
            && self.state.space != Space::Apps
        {
            let panes = self.visible_panes();
            let content = self.presentation_canvas();
            let key = format!(
                "{}:{}:{}:{panes:?}",
                self.config.workspace,
                self.viewport.generation,
                self.state.selected()
            );
            if key != self.native_layout_key {
                for terminal in self.terminals.values_mut() {
                    terminal.reset_native();
                }
                self.native_placeholders.clear();
                self.native_layout_key = key;
            }
            for (pane, area) in panes {
                let stream = app_id(&self.config.workspace, pane);
                // Reliable output may be blocked behind a slow frontend. Keep
                // one unsent delta per pane, and leave the parser dirty until
                // that delta is admitted; dropping/replacing deltas would lose
                // the receiver's baseline.
                let frame_pending = self.effects.iter().any(|effect| {
                    matches!(effect, ServerMessage::TerminalCells { frame } if frame.stream == stream)
                });
                let (rect, padding) = if self.cells {
                    (
                        self.cell_panes()
                            .into_iter()
                            .find(|(id, _)| *id == pane)
                            .unwrap()
                            .1,
                        [0, 0],
                    )
                } else {
                    native_terminal_rect(area, content, self.viewport)
                };
                if self
                    .terminals
                    .contains_key(&(self.config.workspace.clone(), pane))
                {
                    self.native_placeholders.remove(&stream);
                }
                if let Some(terminal) = self
                    .terminals
                    .get_mut(&(self.config.workspace.clone(), pane))
                {
                    terminal.set_metrics(self.typography);
                    match terminal.resize_native(
                        rect,
                        padding,
                        [
                            (self.viewport.width / u32::from(self.viewport.columns.max(1))).max(1)
                                as u16,
                            (self.viewport.height / u32::from(self.viewport.rows.max(1))).max(1)
                                as u16,
                        ],
                    ) {
                        Ok(()) => {
                            let id = app_id(&self.config.workspace, pane);
                            if !self.cells && self.fonts.image_planes && terminal.has_planes() {
                                plane_views.insert(id.clone());
                            }
                            if !planes_pending
                                && let Some(command) = terminal.plane_command(
                                    id,
                                    self.viewport.generation,
                                    rect,
                                    !self.cells && self.fonts.image_planes,
                                )
                            {
                                plane_commands.push(command);
                            }
                            if !frame_pending
                                && let Some(frame) = terminal.native_frame(
                                    stream,
                                    self.viewport.generation,
                                    rect,
                                    &self.appearance,
                                    pane == self.config.canonical_pane(self.state.selected())
                                        && self.modal.is_none()
                                        && self.context_menu.is_none()
                                        && !self.git_open
                                        && (!self.cells || self.cell_ui.terminal_focus)
                                        && self.panel_focus.is_none(),
                                )
                            {
                                self.effects.push(ServerMessage::TerminalCells { frame });
                            }
                        }
                        Err(error) => self.status = format!("Terminal resize: {error:#}"),
                    }
                } else if !frame_pending {
                    // No terminal is attached (starting, or it failed to open).
                    // Draw a blank pane; otherwise the presenter keeps showing
                    // whatever the previous project left in this area.
                    let message = self
                        .health
                        .get(&(self.config.workspace.clone(), pane))
                        .and_then(|h| h["error"].as_str())
                        .map(|e| {
                            format!("Terminal unavailable: {e}. Right-click its tab and choose Recover to shell.")
                        })
                        .unwrap_or_default();
                    let signature = format!("{}:{rect:?}:{message}", self.viewport.generation);
                    if self.native_placeholders.get(&stream) != Some(&signature) {
                        let frame = placeholder_frame(
                            stream.clone(),
                            self.viewport.generation,
                            rect,
                            &message,
                            &self.appearance,
                        );
                        self.native_placeholders.insert(stream, signature);
                        self.effects.push(ServerMessage::TerminalCells { frame });
                    }
                }
            }
        }
        for view in self.native_plane_views.difference(&plane_views) {
            plane_commands.push(json!({"op":"clear","view":view}));
        }
        if plane_views != self.native_plane_views {
            for terminal in self.terminals.values_mut() {
                terminal.reset_planes();
            }
        }
        self.native_plane_views = plane_views;
        for command in plane_commands {
            self.osc(crate::graphics_frontend::META, Some(command.to_string()));
        }
        let desktop_events = self
            .desktop
            .as_ref()
            .map(|d| d.events.try_iter().collect::<Vec<_>>())
            .unwrap_or_default();
        for event in desktop_events {
            match event {
                DesktopEvent::Error(message) => self.note(message),
                DesktopEvent::Windows(windows) => {
                    self.windows = windows;
                    self.layout()
                }
                _ => {}
            }
        }
        self.refresh_applications();
        let mut errors = vec![];
        for host in self.app_hosts.values_mut() {
            for event in host.client.events.try_iter() {
                match event {
                    DesktopEvent::Windows(windows) => {
                        if let Some(focused) = windows.iter().find(|w| w.focused) {
                            host.selected = Some(focused.id);
                            host.focus_known = true;
                        }
                        if !host
                            .selected
                            .is_some_and(|id| windows.iter().any(|w| w.id == id))
                        {
                            host.selected = windows.last().map(|w| w.id);
                            host.focus_known = windows.len() == 1;
                        }
                        if windows.len() == 1 {
                            host.focus_known = true;
                        }
                        host.windows = windows;
                    }
                    DesktopEvent::Layout(layout) => host.layout = layout,
                    DesktopEvent::Error(message) => errors.push(message),
                    _ => {}
                }
            }
        }
        for error in errors {
            self.note(error)
        }
        let missing = self
            .launched
            .iter()
            .filter(|((project, pane), time)| {
                time.elapsed() > Duration::from_secs(5)
                    && !self
                        .windows
                        .iter()
                        .any(|w| w.app_id == app_id(project, *pane))
            })
            .map(|(key, _)| key.clone())
            .collect::<Vec<_>>();
        for (project, pane) in missing {
            if let Some(config) = self
                .projects
                .iter()
                .find(|c| c.workspace == project)
                .cloned()
            {
                self.launch(config, pane);
            }
        }
        let frame = if !self.cells && (self.viewport.width < 320 || self.viewport.height < 240) {
            None
        } else if self.state.space == Space::Apps {
            self.active_app
                .as_ref()
                .and_then(|key| self.app_hosts.get(key))
                .and_then(|host| host.client.latest.lock().unwrap().clone())
        } else {
            self.desktop
                .as_ref()
                .and_then(|d| d.latest.lock().unwrap().clone())
        };
        let source = if self.state.space == Space::Apps {
            self.active_app.clone().unwrap_or_default()
        } else {
            format!("terminals:{}:{:?}", self.config.workspace, self.state.space)
        };
        if let Some(frame) = frame
            && (self.state.space == Space::Apps
                || (frame.width == self.settings.width && frame.height == self.settings.height))
            && !self
                .last_frame
                .as_ref()
                .is_some_and(|(key, pixels)| key == &source && Arc::ptr_eq(pixels, &frame.pixels))
        {
            if self.state.space != Space::Apps
                && std::env::var_os("STARFLUX_RENDER_TIMING").is_some()
            {
                eprintln!(
                    "Terminal submit: at_ns={} age_us={}",
                    crate::runtime::monotonic_ns(),
                    frame.time.elapsed().as_micros()
                );
            }
            self.last_frame = Some((source, frame.pixels.clone()));
            let frame = if self.state.space == Space::Apps {
                crate::app_view::crop(frame, self.presentation_canvas())
            } else {
                frame
            };
            let stream = if self.state.space == Space::Apps {
                "apps"
            } else {
                "terminals"
            };
            if let Err(e) = self.frames.submit(
                stream,
                1,
                Frame {
                    width: frame.width,
                    height: frame.height,
                    stride: frame.width * 4,
                    format: PixelFormat::Bgra8,
                    presentation_ns: self.started.elapsed().as_nanos() as u64,
                    pixels: frame.pixels,
                },
            ) {
                self.note(format!("Desktop frame: {e:#}"))
            }
        }
        if self.navigation.dirty && self.navigation_saved_at.elapsed() >= Duration::from_secs(2) {
            self.sort_projects(false);
            if let Err(error) = self.navigation.save(&self.navigation_scope) {
                self.note(format!("Could not save project order: {error:#}"));
            }
            self.navigation_saved_at = Instant::now();
        }
        // The frontend snapshot is how tools and other windows see this view;
        // keep it fresh even while idle.
        if self.last_inspect.elapsed() > Duration::from_millis(500) {
            self.last_inspect = Instant::now();
            if let Ok(root) = root() {
                let stamp = project_state::data_root()
                    .ok()
                    .and_then(|r| fs::metadata(r.join("catalog-version")).ok())
                    .and_then(|m| m.modified().ok());
                if stamp != self.catalog_stamp {
                    if let Err(error) = self.refresh_session_default() {
                        self.note(format!("Load default session: {error:#}"));
                    }
                    if let Err(error) = self.navigation.load_session_order(&self.config) {
                        self.note(format!("Load project order: {error:#}"));
                    }
                    if let Ok(config) = crate::saved(&self.config.workspace) {
                        self.config = config;
                    }
                    self.projects = project_state::catalog(&self.config);
                    self.navigation.reconcile(&self.projects);
                    self.sort_projects(false);
                    self.catalog_stamp = stamp;
                }
                if let Ok((theme, speeds)) = crate::settings::Settings::interface() {
                    self.scroll_speeds = speeds;
                    if theme != self.appearance {
                        self.apply_theme(theme)
                    }
                }
                let panes = (0..2)
                    .map(|i| {
                        self.health
                            .get(&(self.config.workspace.clone(), i))
                            .cloned()
                            .unwrap_or(json!({"state":"starting"}))
                    })
                    .collect::<Vec<_>>();
                let apps=self.app_hosts.iter().filter(|(_,h)|h.config.workspace==self.config.workspace).map(|(key,h)|json!({"key":key,"host":h.config.host,"connected":h.client.connected.load(Ordering::Acquire),"transport_pid":h.client.transport_pid(),"worker_pid":*h.client.pid.lock().unwrap(),"windows":h.windows,"layout":h.layout,"selected":h.selected,"focus_known":h.focus_known})).collect::<Vec<_>>();
                let sessions=self.state.terminal_ids().into_iter().map(|i| { let health=self.health.get(&(self.config.workspace.clone(),self.config.canonical_pane(i))); json!({"pane":i,"agent":health.is_some_and(|h| h["agent"].as_str().is_some() && h["alive"]==true),"health":health}) }).collect::<Vec<_>>();
                let mut snapshot = json!({"workspace":self.workspace_id,"active_project":self.config.workspace,"project_label":self.config.label,"project_activity":self.projects.iter().map(|p|(&p.workspace,self.project_activity(p))).collect::<BTreeMap<_,_>>(),"wave_phase":self.wave_phase,"reduced_motion":self.reduced_motion,"collection":self.config.collection,"project_order":self.projects.iter().map(|p|&p.workspace).collect::<Vec<_>>(),"project_page":self.project_offset,"project_navigation":{"kind":"sidebar","sort":if self.navigation.recent{"recent"}else{"manual"},"high_first":self.navigation.high_first,"hover":self.sort_hover,"mode_hover":self.sort_mode_hover,"manual_order":self.navigation.manual_order,"dragging":self.project_drag.as_ref().filter(|d|d.moved).map(|d|&d.id),"last_activity":self.projects.iter().map(|p|(&p.workspace,self.navigation.last_activity(&p.workspace))).collect::<BTreeMap<_,_>>(),"scroll":self.project_offset,"visible":self.projects.iter().skip(self.project_offset).take(self.project_page_size).map(|p|&p.workspace).collect::<Vec<_>>(),"sidebar_width":self.shelf_layout().sidebar.width},"agent_mux_read_only":false,"agent_mux_live_attachment":self.config.agent_mux.is_some(),"controller_pid":std::process::id(),"panes":panes,"active":self.state.selected(),"status":self.status,"terminal_presentation":{"fps":self.settings.fps,"transport":self.terminal_transport,"app_video":if self.video_capable && !self.video_failed{"h264-60fps"}else{"frames"},"app_video_packets":self.video.counters().0,"app_video_credits":self.video.counters().1,"app_shared_frames":self.active_app.as_ref().and_then(|k|self.app_hosts.get(k)).is_some_and(|h|h.client.shared_frames.load(Ordering::Acquire)),"burst_fps":if self.settings.fps>=60{125}else{30},"canvas":[self.shelf_layout().canvas.width,self.shelf_layout().canvas.height],"frame":self.desktop.as_ref().and_then(|d|d.latest.lock().unwrap().as_ref().map(|f|[f.width,f.height])),"kitty_configuration":"user"},"audio":{"capable":self.audio_capable,"muted":self.navigation.audio_muted,"active":self.audio_route.as_ref().map(|r|&r.key),"epoch":self.audio_epoch,"blocks_sent":self.audio_route.as_ref().map(|r|r.sent),"credits":self.audio_route.as_ref().map(|r|r.credits),"failed":self.audio_failed},"terminal_typography":self.typography,"terminal_renderer":if self.desktop.is_none(){"native-kitty"}else{"kitty-pixels-legacy"},"direct_terminals":self.terminals.iter().filter(|((p,_),_)|p==&self.config.workspace).map(|((_,pane),t)|json!({"pane":pane,"attachment_pid":t.pid,"exited":t.exited,"reviewing":t.review_status().is_some(),"text":t.text(),"terminal_metadata":t.metadata_diagnostics()})).collect::<Vec<_>>(),"desktop":{"width":self.settings.width,"height":self.settings.height,"windows":self.windows.len(),"project_windows":self.windows.iter().filter(|w|w.app_id.starts_with(&format!("starflux-{}-p",self.config.workspace))).collect::<Vec<_>>()},"sessions":sessions,"project_state":self.state,"apps":apps,"drop_enabled":self.drop_enabled,"history":self.history,"git":self.git_status(),"git_open":self.git_open,"git_scroll":self.git_scroll,"context_menu":self.context_menu.as_ref().map(|m|json!({"title":m.title,"bounds":m.bounds(self.viewport.width as u16,self.viewport.height as u16),"selected":m.selected,"items":m.items.iter().map(|i|json!({"label":i.label,"action":i.action})).collect::<Vec<_>>()})),"modal_open":self.modal.is_some(),"modal_field":self.modal.as_ref().map(|m|m.selected),"application_picker":self.modal.as_ref().and_then(|m|m.catalog.as_ref()).map(|c|json!({"source":c.source,"status":c.status,"query":c.query.text(),"count":c.apps.len(),"selected":c.selected,"matches":c.matches().into_iter().map(|i|&c.apps[i]).collect::<Vec<_>>()})),"appearance":{"treatment":"app-shelf","borders":"single","theme":self.config.theme,"tokens":self.appearance},"viewport":self.viewport});
                for (group, view) in &self.portfolios {
                    for j in &view.jobs {
                        if let Some(project) = snapshot["project_activity"].get_mut(&j.project) {
                            project["worker"] = json!({"portfolio":group,"summary":j.detail(crate::portfolio_activity::now())});
                        }
                    }
                }
                snapshot["appearance"] = json!(self.appearance);
                snapshot["terminal_font"] = json!({"family":self.fonts.family,"millipoints":self.native_font_points,"controls_available":self.fonts.available});
                snapshot["modal_error"] = json!(self.modal.as_ref().map(|m| &m.error));
                snapshot["categories"] = json!({"catalog":self.category_catalog,"collapsed":self.navigation.collapsed_categories,"rows":self.category_rows().iter().map(|r|json!({"id":r.id,"name":r.name,"summary":r.worker.as_ref().unwrap_or(&r.detail)})).collect::<Vec<_>>()});
                snapshot["graphical_render"] = self.graphical_cache.statistics();
                snapshot["terminal_presentation"]["queued_cell_frames"] = json!(
                    self.effects
                        .iter()
                        .filter(|effect| matches!(effect, ServerMessage::TerminalCells { .. }))
                        .count()
                );
                snapshot["terminal_presentation"]["queued_image_planes"] = json!(self.effects.iter().filter(|effect| matches!(effect, ServerMessage::Osc72 { meta, .. } if meta == crate::graphics_frontend::META)).count());
                snapshot["app_video_render"] = self.video.statistics();
                snapshot["audio"]["playback_protocol"] = json!(if self.audio_pcm_v2 {
                    "pcm-v2"
                } else {
                    "legacy-stereo"
                });
                snapshot["presentation"] = json!(if self.cells { "cells" } else { "graphical" });
                snapshot["session_manager"] = json!(self.session_model());
                snapshot["session_id"] = json!(crate::session_catalog::group(&self.config));
                snapshot["app_view_available"] = json!(self.app_view_available);
                snapshot["cell_terminal_focus"] = json!(self.cell_ui.terminal_focus);
                snapshot["panel_focus"] = json!(self.panel_focus);
                snapshot["controller_start_ticks"] =
                    json!(crate::agent_state::process_start(std::process::id()));
                snapshot["controller_boot_id"] =
                    json!(crate::agent_state::boot_id().map(|b| b.to_string()));
                snapshot["controller_observed_ns"] = json!(crate::runtime::monotonic_ns());
                let focused_config = self.focused_config();
                snapshot["focused_location"] =
                    json!({"host": focused_config.host, "directory": focused_config.directory});
                snapshot["snapshot_coverage"]=json!(self.session_monitors.iter().filter(|(_,stopped)|!stopped.load(Ordering::Acquire)).map(|((project,pane),_)|json!({"project":project,"pane":pane,"epoch":self.session_epochs.get(&(project.clone(),*pane)).cloned().flatten(),"endpoint":self.session_sources.get(&(project.clone(),*pane))})).collect::<Vec<_>>());
                if self.cells {
                    let canvas = self.presentation_canvas();
                    snapshot["terminal_renderer"] = json!("parent-terminal");
                    snapshot["terminal_presentation"]["canvas"] =
                        json!([canvas.width, canvas.height]);
                    snapshot["project_navigation"]["sidebar_width"] =
                        json!(self.cell_sidebar_width());
                    snapshot["cells_screen"] = json!(self.cell_ui.screen);
                    snapshot["cells_dialog"] = json!(self.cell_ui.dialog);
                    snapshot["cells_more"] = json!(self.cell_ui.more.is_some());
                    if let Some(bounds) = self.cell_menu_bounds() {
                        snapshot["context_menu"]["bounds"] = json!(bounds);
                    }
                }
                snapshot["ui_refresh"] = json!(true);
                snapshot["plugin_workspace"] = json!({"generation":self.plugin_generation,"view":self.plugin_view,"loading":self.plugin_token.is_some()});
                snapshot["attention_query"] = json!(self.attention_query);
                snapshot["attention_total"] = json!(self.attention_total);
                snapshot["attention_items"] = json!(self.attention_items);
                snapshot["notification_error"] = json!(self.notification_error);
                snapshot["notification_focused"] = json!(self.notification_focused);
                snapshot["attention_unread"] = json!(self.attention_unread);
                snapshot["machine_profile"] = json!(self.machine_profile);
                snapshot["machine_checks"] = json!(self.machine_checks);
                snapshot["worktree_catalog"] = self.worktree_catalog.as_ref().map(|(c,list)|json!({"project":c.workspace,"repository":list.repository,"worktrees":list.worktrees})).unwrap_or(Value::Null);
                snapshot["worktree_project"] = match crate::worktrees::link(&self.config) {
                    Ok(link) => json!(link),
                    Err(e) => json!({"error":format!("{e:#}")}),
                };
                snapshot["modal_error"] = json!(self.modal.as_ref().map(|m| &m.error));
                let geometry = if self.cells {
                    self.cell_pane_geometry()
                } else {
                    self.native_pane_geometry()
                };
                snapshot["terminal_review"] = self
                    .terminals
                    .get(&(
                        self.config.workspace.clone(),
                        self.config.canonical_pane(self.state.selected()),
                    ))
                    .and_then(|t| t.review_status())
                    .map(|s| json!(s))
                    .unwrap_or(serde_json::Value::Null);
                snapshot["pane_layout"] = json!({"units":if self.cells {"cells"} else {"pixels"},"canvas":self.presentation_canvas(),"panes":geometry.panes.iter().map(|(id,rect)|json!({"pane":id,"rect":rect})).collect::<Vec<_>>(),"dividers":geometry.dividers.iter().map(|d|json!({"path":d.path,"axis":d.axis,"rect":d.rect})).collect::<Vec<_>>()});
                snapshot["frontend"] = json!(self.controller_id);
                snapshot["frontend_commands"] = json!(1);
                snapshot["frontend_plugin_panes"] = json!(1);
                snapshot["frontend_split_existing_tab"] = json!(true);
                snapshot["frontend_close_split_pane"] = json!(true);
                snapshot["frontend_move_pane_to_edge"] = json!(true);
                snapshot["frontend_plugin_popups"] =
                    json!(self.desktop.is_none() && self.native_terminal_cells);
                snapshot["plugin_popup"] = self.popup_snapshot();
                snapshot["popup_controls_shortcut"] = json!(self.keyboard.popup_controls_hint());
                snapshot["frontend_command_busy"] = json!(self.frontend_command_busy());
                if self.desktop.is_none() {
                    snapshot["terminal_presentation"]["fps"] = Value::Null;
                    snapshot["terminal_presentation"]["burst_fps"] = Value::Null;
                    snapshot["terminal_presentation"]["native_cells"] = json!(true);
                    snapshot["terminal_presentation"]["renderer_owner"] = json!("host Kitty");
                    snapshot["terminal_presentation"]["terminal_virtual_desktop"] = json!(false);
                }
                let _ = starcore::fs::write_private(
                    &root.join(format!("{}.state.json", self.controller_id)),
                    &serde_json::to_vec_pretty(&snapshot).unwrap(),
                );
                if root.join(format!("{}.close", self.controller_id)).exists() {
                    self.quit = true;
                    let _ = fs::remove_file(root.join(format!("{}.close", self.controller_id)));
                }
                let actions = root.join(format!("{}.actions", self.controller_id));
                if let Ok(entries) = fs::read_dir(actions) {
                    let mut entries = entries
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| p.extension().is_some_and(|e| e == "json"))
                        .collect::<Vec<_>>();
                    entries.sort();
                    for path in entries.into_iter().take(32) {
                        if let Ok(bytes) = fs::read(&path)
                            && bytes.len() <= 8192
                            && let Ok(action) = serde_json::from_slice::<String>(&bytes)
                            && let Err(e) = self.action(&action)
                        {
                            self.note(format!("{e:#}"));
                        }
                        let _ = fs::remove_file(path);
                    }
                }
                let controller = self.controller_id.clone();
                let workspace = self.workspace_id.clone();
                if !self.quit
                    && let Err(error) =
                        crate::frontend_commands::process(&controller, &workspace, |command| {
                            self.frontend_command(command)
                        })
                {
                    self.note(format!("Frontend command: {error:#}"));
                }
            }
        }
    }
    fn scene(&mut self, v: Viewport) -> Scene {
        crate::latency_trace::mark("11 ui-scene");
        let mut scene = self.draw(v);
        self.popup_scene(&mut scene);
        self.terminal_link_regions(&mut scene);
        if self.native_pointers && !self.cells {
            self.pointer_layer(&mut scene);
        }
        scene
    }
    fn input(&mut self, input: Input) {
        let click = matches!(&input, Input::Pointer { action, button: 0, .. } if action == "up");
        self.handle_input(input);
        if click {
            self.focus_terminals();
        }
    }
    fn wake(&mut self) -> Option<crossbeam_channel::Receiver<()>> {
        Some(crate::native_view::output_ready_receiver())
    }
    fn tick_interval(&self) -> Duration {
        if self.sidebar_slide.is_some() {
            return Duration::from_millis(16);
        }
        // Input wakes the session immediately; this tick paces terminal output.
        if self.desktop.is_some() || self.state.space == Space::Apps {
            Duration::from_millis(33)
        } else if self.recently_active(Duration::from_secs(2)) {
            Duration::from_millis(8)
        } else if self.working_animation() {
            // Keep the sidebar's working animation smooth.
            Duration::from_millis(40)
        } else {
            // Idle: STAR/CORE lets a quiet session sleep this long between polls.
            Duration::from_millis(100)
        }
    }
    fn frame_interval(&self) -> Duration {
        if self.sidebar_slide.is_some() {
            return Duration::from_millis(16);
        }
        // Live terminal/app frames have their own 60 Hz transport. Periodic
        // chrome follows SCREEN's cadence; input still requests an immediate scene.
        // The sidebar's working animation needs 25 fps while it is visible.
        if self.working_animation() {
            Duration::from_millis(40)
        } else {
            Duration::from_millis(100)
        }
    }
    #[cfg(feature = "lossless-canvas")]
    fn lossless_canvas(&self, stream: &str) -> bool {
        stream == "terminals"
    }
    fn live_frames(&mut self) -> Vec<Update> {
        let source = if self.state.space == Space::Apps && self.video_capable && !self.video_failed
        {
            self.active_app.clone()
        } else {
            None
        };
        if self.video_source != source {
            self.video.stop();
            self.video_source = source.clone();
        }
        let updates = self.frames.drain();
        if source.is_none() {
            return updates;
        }
        let mut other = vec![];
        for update in updates {
            if matches!(&update, Update::Frame{stream,..}|Update::Close{stream,..} if stream=="apps")
            {
                if let Err(e) = self.video.submit(update) {
                    self.video_failed = true;
                    self.video.stop();
                    self.note(format!("App video: {e:#}"));
                }
            } else {
                other.push(update);
            }
        }
        other
    }
    fn detached(&mut self) {
        self.browser.set_available(false);
        self.notification_focused = false;
        self.publish_notification_focus();
        if self.controller_id != self.workspace_id {
            self.quit = true;
        }
        #[cfg(feature = "lossless-canvas")]
        {
            self.remote_drop = None;
        }
        self.receiving = None;
        self.drop_target = None;
        self.drop_stage = None;
        self.video.stop();
        self.video_capable = false;
        self.close_audio();
        self.audio_capable = false;
    }
    fn media(&mut self, message: starcore::terminal_graphics::media::ToHost) {
        use starcore::terminal_graphics::media::ToHost;
        self.video.receive(&message);
        match message {
            ToHost::AudioCredit {
                session,
                epoch,
                blocks,
            } if session == AUDIO_SESSION => {
                if let Some(route) = self.audio_route.as_mut().filter(|r| r.epoch == epoch) {
                    route.credits = route.credits.saturating_add(blocks as u64);
                    route.source.grant(blocks);
                }
            }
            ToHost::AudioError {
                session,
                epoch,
                message,
            } if session == AUDIO_SESSION
                && self.audio_route.as_ref().is_some_and(|r| r.epoch == epoch) =>
            {
                self.audio_failed = self.audio_route.as_ref().map(|r| r.key.clone());
                self.close_audio();
                self.note(message);
            }
            _ => {}
        }
    }
    fn media_chunks(&mut self) -> Vec<ServerMessage> {
        if let Some(route) = self.audio_route.as_mut()
            && let Ok(samples) = route.source.data.try_recv()
        {
            route.sent += 1;
            return vec![ServerMessage::Media {
                message: route.playback.chunk(AUDIO_SESSION, route.epoch, samples),
            }];
        }
        if let Some(error) = self.video.warning() {
            self.video_failed = true;
            self.note(error);
        }
        match self.video.messages(1) {
            Ok(messages) => messages,
            Err(error) => {
                self.video_failed = true;
                self.video.stop();
                self.note(format!("App video: {error:#}"));
                vec![]
            }
        }
    }
    fn frontend_action(&mut self, message: starcore::terminal_graphics::frontend_actions::ToHost) {
        if let Some(result) = self.browser.receive(message) {
            self.note(match result {
                Ok(()) => "Link sent to the browser on this computer".into(),
                Err(error) => error.to_string(),
            });
        }
    }
    fn effects(&mut self) -> Vec<ServerMessage> {
        let hidden = self.state.space == Space::Apps
            && self.modal.is_none()
            && self.context_menu.is_none()
            && !self.git_open
            && self
                .active_app
                .as_ref()
                .and_then(|key| self.app_hosts.get(key))
                .is_some_and(|host| {
                    host.client.connected.load(Ordering::Acquire)
                        && host.client.cursor_hidden.load(Ordering::Acquire)
                });
        if self.pointer_hiding && self.cursor_policy_sent != Some(hidden) {
            self.effects.push(ServerMessage::PointerPolicy {
                canvas: "apps".into(),
                hidden,
            });
            self.cursor_policy_sent = Some(hidden);
        }
        self.effects.extend(
            self.browser
                .drain()
                .map(|message| ServerMessage::FrontendAction { message }),
        );
        std::mem::take(&mut self.effects)
    }
    fn closed(&self) -> bool {
        self.quit
    }
    fn shutdown(&mut self) {
        self.close_audio();
        let _ = self.navigation.save(&self.navigation_scope);
        // Keep startup preferences when the last window closes; active peers keep theirs.
        if self.controller_id != self.workspace_id
            && crate::frontend::active(&self.workspace_id).is_ok_and(|v| v.len() <= 1)
        {
            let _ = self.navigation.save(&self.workspace_id);
        }
        self.release();
        if let Some(cancel) = &self.transfer {
            cancel.store(true, Ordering::Release)
        }
        self.save();
    }
}
fn drop_image_mime(offered: &[String]) -> Option<(usize, Option<&'static str>)> {
    for (mime, extension) in [
        ("image/png", "png"),
        ("image/jpeg", "jpg"),
        ("image/webp", "webp"),
        ("image/gif", "gif"),
    ] {
        if let Some(index) = offered.iter().position(|s| s == mime) {
            return Some((index, Some(extension)));
        }
    }
    None
}
fn drop_mime(offered: &[String]) -> Option<(usize, Option<&'static str>)> {
    offered
        .iter()
        .position(|s| s == "text/uri-list")
        .map(|i| (i, None))
        .or_else(|| drop_image_mime(offered))
}
pub fn uri_paths(text: &str) -> Result<Vec<PathBuf>> {
    let mut paths = vec![];
    for line in text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let raw = line
            .strip_prefix("file://")
            .context("Only local file URI drops are supported")?;
        let owned;
        let raw = if raw.starts_with('/') {
            raw
        } else {
            owned = format!(
                "/{}",
                raw.strip_prefix("localhost/")
                    .context("File offer is from another machine")?
            );
            &owned
        };
        let decoded = percent_encoding::percent_decode_str(raw).decode_utf8()?;
        let p = PathBuf::from(decoded.as_ref());
        ensure!(p.is_absolute(), "Drop path must be absolute");
        paths.push(p);
        ensure!(paths.len() <= 32, "Drop limit is 32 files");
    }
    ensure!(!paths.is_empty(), "No files in drop");
    Ok(paths)
}
/// Word editing keys a text field knows by their readline names:
/// Ctrl+Left/Right move by word (Alt+B/F) and Ctrl or Alt+Backspace deletes
/// the word before the cursor (Ctrl+W).
fn word_edit(code: &str, modifiers: u8) -> (String, u8) {
    let word = modifiers & 6 != 0;
    match code {
        "left" if modifiers & 2 != 0 => ("char:b".into(), 4),
        "right" if modifiers & 2 != 0 => ("char:f".into(), 4),
        "backspace" if word => ("char:w".into(), 2),
        _ => (code.into(), modifiers),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portfolio_worker_network_selection_is_explicit_and_local() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let projects = tmp.path().join("state");
        let directory = tmp.path().join("checkout");
        std::fs::create_dir(&projects)?;
        std::fs::create_dir(&directory)?;
        let mut config: Config = serde_json::from_value(serde_json::json!({
            "workspace":"demo", "directory":directory, "executable":"starflux"
        }))?;
        let save =
            |c: &Config| std::fs::write(projects.join("demo.json"), serde_json::to_vec(c).unwrap());
        save(&config)?;
        let review = crate::portfolio_agent::WorkerNetwork::new(&config)?;
        let path = review.network_path(&projects);
        for choice in ["", "prepare", "true", "trust extra"] {
            assert!(review.set_network(&projects, choice).is_err());
            assert!(!path.exists());
        }
        review.set_network(&projects, "trust")?;
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path)?)?,
            serde_json::json!(["demo", directory])
        );
        review.set_network(&projects, "revoke")?;
        assert!(!path.exists());
        config.host = Some("remote".into());
        save(&config)?;
        assert!(review.set_network(&projects, "trust").is_err());
        assert!(!path.exists());
        Ok(())
    }

    #[test]
    fn sidebar_slide_reverses_without_jumping_and_finishes_in_180ms() {
        let started = Instant::now();
        let closing = SidebarSlide { started, from: 1. };
        let at = |ms| started + Duration::from_millis(ms);
        assert_eq!(closing.progress(at(0), true), Some(1.));
        assert_eq!(closing.progress(at(90), true), Some(0.5));
        assert_eq!(closing.progress(at(180), true), None);
        let opening = SidebarSlide {
            started: at(60),
            from: closing.travel(at(60), true),
        };
        assert_eq!(
            opening.progress(at(60), false),
            closing.progress(at(60), true)
        );
        assert_eq!(opening.progress(at(120), false), None);
    }

    #[test]
    fn fields_move_and_delete_by_word_with_ctrl_arrows_and_backspace() {
        use starcore::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let press = |field: &mut TextInput, code: &str, modifiers: u8| {
            let (code, modifiers) = word_edit(code, modifiers);
            let key = match code.as_str() {
                "backspace" => KeyCode::Backspace,
                "left" => KeyCode::Left,
                c => KeyCode::Char(c.strip_prefix("char:").unwrap().chars().next().unwrap()),
            };
            let mods = KeyModifiers::from_bits_truncate(
                if modifiers & 2 != 0 { 2 } else { 0 } | if modifiers & 4 != 0 { 4 } else { 0 },
            );
            field.handle(KeyEvent::new(key, mods));
        };
        let mut field = TextInput::single().with_text("one two three");
        press(&mut field, "left", 2);
        assert_eq!(field.cursor(), 8);
        press(&mut field, "left", 2);
        assert_eq!(field.cursor(), 4);
        press(&mut field, "right", 2);
        assert!(field.cursor() > 4);
        field.set_cursor(field.text().len());
        press(&mut field, "backspace", 2);
        assert_eq!(field.text(), "one two ");
        press(&mut field, "backspace", 4);
        assert_eq!(field.text(), "one ");
        press(&mut field, "backspace", 0);
        assert_eq!(field.text(), "one");
        press(&mut field, "left", 0);
        assert_eq!(field.cursor(), 2);
    }
    #[test]
    fn local_uri_names_and_authorities() {
        assert_eq!(
            uri_paths(
                "# offer\nfile:///tmp/screen%20shot.png\r\nfile://localhost/tmp/%CE%BB.txt\r\n"
            )
            .unwrap(),
            vec![
                PathBuf::from("/tmp/screen shot.png"),
                PathBuf::from("/tmp/λ.txt")
            ]
        );
        assert!(uri_paths("file://remote/tmp/a").is_err());
        assert!(uri_paths("https://example.com/a").is_err());
        assert!(uri_paths("").is_err());
    }
}

#[cfg(all(test, feature = "lossless-canvas"))]
mod native_terminal_tests {
    use super::*;
    #[test]
    fn terminal_grid_and_pointer_padding_share_the_real_kitty_cells() {
        let viewport = Viewport {
            columns: 248,
            rows: 85,
            width: 1984,
            height: 1615,
            generation: 1,
        };
        let canvas = PixelRect::new(267, 161, 1702, 1297);
        let (rect, pad) = native_terminal_rect(PixelRect::new(0, 0, 1702, 1297), canvas, viewport);
        assert_eq!(
            (u32::from(rect.x) * 8, u32::from(rect.y) * 19),
            (
                u32::from(canvas.x) + u32::from(pad[0]),
                u32::from(canvas.y) + u32::from(pad[1])
            )
        );
        assert!(u32::from(rect.x + rect.width) * 8 <= u32::from(canvas.x + canvas.width));
        assert!(u32::from(rect.y + rect.height) * 19 <= u32::from(canvas.y + canvas.height));
    }
}

/// A blank terminal frame with an optional one-line message, for a pane whose
/// terminal is not attached.
fn placeholder_frame(
    stream: String,
    generation: u64,
    rect: starcore::terminal_graphics::protocol::Rect,
    message: &str,
    theme: &crate::appearance::Appearance,
) -> starcore::terminal_graphics::terminal_cells::Frame {
    use starcore::terminal_graphics::terminal_cells::{Frame, Row, Run};
    let rgb = |value: &str| -> [u8; 3] {
        std::array::from_fn(|i| {
            u8::from_str_radix(value.get(1 + i * 2..3 + i * 2).unwrap_or("00"), 16).unwrap_or(0)
        })
    };
    let (fg, bg) = (rgb(&theme.muted), rgb(&theme.bg));
    let width = usize::from(rect.width);
    let rows = (0..rect.height)
        .map(|index| {
            let text: String = if index == 1 {
                format!("  {message}").chars().take(width).collect()
            } else {
                String::new()
            };
            let used = text.chars().count();
            Row {
                index,
                runs: vec![Run {
                    text: text + &" ".repeat(width - used),
                    columns: rect.width,
                    foreground: fg,
                    background: bg,
                    attributes: 0,
                }],
            }
        })
        .collect();
    Frame {
        stream,
        generation,
        rect,
        complete: true,
        rows,
        cursor: None,
    }
}

/// `~` and `~/…` as the user's home directory; other paths unchanged.
pub(crate) fn home_path(text: &str) -> std::path::PathBuf {
    let home = || std::env::var_os("HOME").map(std::path::PathBuf::from);
    match text.strip_prefix('~') {
        Some("") => home().unwrap_or_else(|| text.into()),
        Some(rest) if rest.starts_with('/') => home()
            .map(|h| h.join(rest.trim_start_matches('/')))
            .unwrap_or_else(|| text.into()),
        _ => text.into(),
    }
}

#[cfg(test)]
mod home_path_tests {
    #[test]
    fn a_leading_tilde_is_the_home_directory() {
        let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap());
        assert_eq!(super::home_path("~"), home);
        assert_eq!(super::home_path("~/a b/c"), home.join("a b/c"));
        assert_eq!(
            super::home_path("~other/x"),
            std::path::PathBuf::from("~other/x")
        );
        assert_eq!(
            super::home_path("/srv/x"),
            std::path::PathBuf::from("/srv/x")
        );
    }
}

fn android_action(config: &Config, state: &ProjectState, id: usize) -> String {
    format!(
        "android:review:{}:{id}:{:?}",
        config.workspace,
        state.terminal_epochs.get(&id)
    )
}

fn android_review_command(
    config: &Config,
    state: &ProjectState,
    review: &str,
    wrapper: &str,
) -> Result<std::process::Command> {
    ensure!(
        config.host.is_none()
            && state
                .terminal_ids()
                .iter()
                .any(|&id| android_action(config, state, id) == review),
        "Terminal changed. Reopen the tab menu"
    );
    let mut command = crate::host_env::command(wrapper);
    command
        .arg(&config.workspace)
        .env_remove("EVE_ANDROID_LICENSE_ACCEPTED");
    Ok(command)
}

fn android_review(config: &Config) -> Option<&'static str> {
    let home = std::path::PathBuf::from(std::env::var_os("HOME")?);
    if config.host.is_some()
        || !android_session(&home, &config.workspace, config.directory.as_deref()?)
    {
        return None;
    }
    option_env!("STARFLUX_ANDROID_REVIEW")
}

fn android_session(home: &std::path::Path, workspace: &str, directory: &str) -> bool {
    let Some(account) = home.ancestors().nth(3) else {
        return false;
    };
    let Some(slot @ ("a" | "b")) = workspace.strip_prefix("flux-") else {
        return false;
    };
    home.is_absolute()
        && home == account.join(".flux-pair").join(workspace).join("home")
        && std::path::Path::new(directory)
            == account
                .join(".flux-preview-trees")
                .join(format!("eve-{slot}"))
}

impl Prompt {
    fn preview_hint(&self) -> Option<&'static str> {
        match self {
            Self::Preview(Some(_)) => Some("Click required to launch"),
            Self::Preview(None) => Some("Launch or focus existing"),
            _ => None,
        }
    }
}

fn preview_key(code: &str, modifiers: u8, requested: bool) -> Option<&'static str> {
    match (code, modifiers) {
        ("enter", 0 | 2) if !requested => Some("modal:accept"),
        ("escape", _) => Some("modal:cancel"),
        _ => None,
    }
}

fn preview_placement(workspace: &str, monitor: &str) -> Result<u8> {
    ensure!(
        workspace.bytes().all(|b| b.is_ascii_digit()),
        "Choose workspace 1–99"
    );
    let workspace = workspace.parse::<u8>().context("Choose workspace 1–99")?;
    ensure!((1..=99).contains(&workspace), "Choose workspace 1–99");
    ensure!(
        monitor.len() <= 64
            && !monitor.starts_with('-')
            && monitor
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c)),
        "Enter a monitor connector such as DP-1"
    );
    Ok(workspace)
}
fn preview_desktop(runtime: &std::path::Path, display: &str, hyprland: bool) -> bool {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    if !runtime.is_absolute() || display.is_empty() || display.contains('/') {
        return false;
    }
    let control = runtime.join(format!("starwm-{display}.sock"));
    if hyprland {
        return matches!(control.try_exists(), Ok(false));
    }
    let owned = |path: &std::path::Path| {
        path.symlink_metadata()
            .is_ok_and(|m| m.file_type().is_socket() && m.uid() == unsafe { libc::getuid() })
    };
    display
        .strip_prefix("wayland-")
        .is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
        && owned(&runtime.join(display))
        && owned(&control)
}

fn preview_command(workspace: u8, monitor: &str) -> Result<std::process::Command> {
    ensure!(
        std::fs::read_to_string("/proc/sys/kernel/hostname")?.trim() == "godvii"
            && preview_desktop(
                std::path::Path::new(&std::env::var("XDG_RUNTIME_DIR")?),
                &std::env::var("WAYLAND_DISPLAY")?,
                std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some_and(|s| !s.is_empty()),
            ),
        "Open STAR/FLUX on the outer godvii STAR/WM or Hyprland desktop"
    );
    crate::portfolio_activity::pins(std::path::Path::new(crate::portfolio_activity::ROOT))?;
    let nix =
        option_env!("STARFLUX_PREVIEW_NIX").context("Use the Nix-packaged STAR/FLUX host app")?;
    Ok(preview_dispatch(nix, workspace, monitor))
}

fn preview_dispatch(nix: &str, workspace: u8, monitor: &str) -> std::process::Command {
    let mut cmd = std::process::Command::new(nix);
    use crate::portfolio_activity::ROOT;
    cmd.current_dir(ROOT)
        .env("PWD", ROOT)
        .args([
            "run",
            "--no-update-lock-file",
            "--impure",
            ".#preview",
            "--",
            "--launch",
            "--workspace",
        ])
        .arg(workspace.to_string())
        .stdin(std::process::Stdio::null());
    if !monitor.is_empty() {
        cmd.args(["--main", monitor]);
    }
    cmd
}

fn preview_result(
    output: std::process::Output,
    expected_workspace: u8,
    expected_monitor: &str,
) -> std::result::Result<String, String> {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let report: Value = stdout
        .lines()
        .last()
        .and_then(|line| serde_json::from_str(line).ok())
        .unwrap_or_default();
    if output.status.success()
        && report["status"] == "viewer-placed"
        && let Some(monitor) = report["monitor"].as_str()
        && let Some(workspace) = report["workspace"].as_u64()
        && workspace == u64::from(expected_workspace)
        && !monitor.is_empty()
        && (expected_monitor.is_empty() || monitor == expected_monitor)
        && preview_placement(&workspace.to_string(), monitor).is_ok()
        && report["pid"].as_u64().is_some_and(|pid| pid > 0)
        && report["address"]
            .as_str()
            .and_then(|s| s.strip_prefix("0x"))
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Ok(format!(
            "Viewer placement verified · workspace {workspace} · Android unchecked"
        ));
    }
    Err("Placement unverified · check launcher and latest attempt time".into())
}

#[cfg(test)]
mod preview_tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;

    #[test]
    fn android_review_is_bound_to_the_menu_target_and_never_approves() {
        let mut config: Config = serde_json::from_value(json!({
            "workspace":"flux-a", "directory":"/user/.flux-preview-trees/eve-a",
            "executable":"starflux"
        }))
        .unwrap();
        let mut state = ProjectState::default();
        let review = android_action(&config, &state, 0);
        let command =
            |c: &Config, s: &ProjectState| android_review_command(c, s, &review, "/review");
        let cmd = command(&config, &state).unwrap();
        assert_eq!(cmd.get_args().collect::<Vec<_>>(), ["flux-a"]);
        assert!(
            cmd.get_envs()
                .any(|(k, v)| k == "EVE_ANDROID_LICENSE_ACCEPTED" && v.is_none())
        );
        config.host = Some("remote".into());
        assert!(command(&config, &state).is_err());
        config.host = None;
        config.workspace = "flux-b".into();
        assert!(command(&config, &state).is_err());
        config.workspace = "flux-a".into();
        state.terminal_epochs.insert(0, "replacement".into());
        assert!(command(&config, &state).is_err());
        state.terminal_epochs.clear();
        state.terminals.clear();
        assert!(command(&config, &state).is_err());
    }

    #[test]
    fn android_preview_menu_requires_matching_named_tree() {
        for slot in ["a", "b"] {
            let name = format!("flux-{slot}");
            let home = std::path::PathBuf::from(format!("/user/.flux-pair/{name}/home"));
            let tree = format!("/user/.flux-preview-trees/eve-{slot}");
            assert!(android_session(&home, &name, &tree));
            assert!(!android_session(&home, "portfolio", &tree));
            assert!(!android_session(&home, &name, "/other"));
            assert!(!android_session(
                std::path::Path::new("/user"),
                &name,
                &tree
            ));
            assert!(!android_session(
                &home,
                &name,
                &tree.replace("/user", "/other")
            ));
        }
    }

    #[test]
    fn preview_desktop_requires_matching_parent() -> Result<()> {
        use std::os::unix::net::UnixListener;
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let _display = UnixListener::bind(root.join("wayland-0"))?;
        let _nested = UnixListener::bind(root.join("starwm-wayland-1.sock"))?;
        assert!(!preview_desktop(root, "wayland-0", false));
        assert!(preview_desktop(root, "wayland-0", true));
        let _parent = UnixListener::bind(root.join("starwm-wayland-0.sock"))?;
        assert!(preview_desktop(root, "wayland-0", false));
        assert!(!preview_desktop(root, "wayland-0", true));
        assert!(!preview_desktop(root, "../wayland-0", false));
        Ok(())
    }

    #[test]
    fn preview_keyboard_actions() {
        for key in ["tab", "backtab", "2", "space"] {
            assert_eq!(preview_key(key, 0, false), None);
        }
        assert_eq!(preview_key("escape", 0, true), Some("modal:cancel"));
        for modifiers in [0, 2] {
            assert_eq!(preview_key("enter", modifiers, true), None);
            assert_eq!(preview_key("enter", modifiers, false), Some("modal:accept"));
        }
    }

    #[test]
    fn preview_rejects_options_and_invalid_workspaces() {
        assert_eq!(preview_placement("7", "DP-1").unwrap(), 7);
        for (workspace, monitor) in [
            ("+2", ""),
            ("0", ""),
            ("100", ""),
            ("2", "--launch"),
            ("2", "DP-1;cmd"),
        ] {
            assert!(preview_placement(workspace, monitor).is_err());
        }
    }

    #[test]
    fn preview_dispatch_is_fixed_to_the_host_profile() {
        let cmd = preview_dispatch("/test/nix", 7, "DP-1");
        assert_eq!(
            cmd.get_current_dir().unwrap().to_str(),
            Some("/home/bstar/projects/star/starflux")
        );
        assert_eq!(
            cmd.get_args().collect::<Vec<_>>(),
            [
                "run",
                "--no-update-lock-file",
                "--impure",
                ".#preview",
                "--",
                "--launch",
                "--workspace",
                "7",
                "--main",
                "DP-1"
            ]
        );
        assert_eq!(
            preview_dispatch("/test/nix", 2, "")
                .get_args()
                .last()
                .unwrap(),
            "2"
        );
    }

    #[test]
    fn preview_requires_verified_placement() {
        let result = |code, text: &str| {
            preview_result(
                std::process::Output {
                    status: std::process::ExitStatus::from_raw(code),
                    stdout: text.as_bytes().to_vec(),
                    stderr: vec![],
                },
                4,
                "DP-1",
            )
        };
        let placed =
            r#"{"status":"viewer-placed","pid":42,"address":"0x1","monitor":"DP-1","workspace":4}"#;
        assert!(result(0, placed).unwrap().contains("workspace 4"));
        assert!(result(256, placed).is_err());
        assert!(result(0, &placed.replace("DP-1", "DP-2")).is_err());
        assert!(result(0, &placed.replace(":4}", ":5}")).is_err());
        assert!(result(0, r#"{"status":"started-unverified"}"#).is_err());
        assert_eq!(
            result(256, r#"{"reason":"occupied"}"#).unwrap_err(),
            "Placement unverified · check launcher and latest attempt time"
        );
    }
}
