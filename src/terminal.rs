//! PTY-backed terminals drawn as STAR/CORE text surfaces, without a display server.
use crate::settings::ScrollSpeeds;
use anyhow::{Context, Result, ensure};
use crossbeam_channel::{Receiver, Sender, bounded};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use starcore::native_surface::{PixelRect as R, Primitive, Surface};
use std::{
    fs,
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize)]
pub struct FontMetrics {
    pub millipixels: u32,
    pub cell: [u16; 2],
    pub sizes: [[u16; 2]; 23],
}
impl FontMetrics {
    pub fn valid(&self) -> bool {
        (4000..=96000).contains(&self.millipixels)
            && std::iter::once(&self.cell)
                .chain(&self.sizes)
                .all(|s| s.iter().all(|n| (1..=256).contains(n)))
    }
}
const PAD: u16 = 12;
const PASTE_LIMIT: usize = 1024 * 1024;

pub fn direct() -> bool {
    std::env::var("STAR_TERMINAL_RENDERER").as_deref() != Ok("kitty-pixels")
}

pub fn socket(project: &str, pane: usize) -> Result<PathBuf> {
    Ok(crate::runtime::root()?.join(format!(
        "t-{}-{}",
        std::process::id(),
        socket_suffix(project, pane)
    )))
}
pub(crate) fn socket_suffix(project: &str, pane: usize) -> String {
    use sha2::{Digest, Sha256};
    // Project names and temporary runtime roots can together exceed sun_path.
    // Keep the process discriminator while bounding the project contribution.
    let digest = Sha256::digest(project.as_bytes());
    let key = digest[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    format!("{key}-{pane}.sock")
}

#[derive(Clone)]
struct Writer {
    tx: Sender<Vec<u8>>,
    bracketed: Arc<AtomicBool>,
    queued: Arc<AtomicUsize>,
    #[cfg(target_os = "linux")]
    native: Arc<std::sync::Mutex<Option<crate::native_view::InputSink>>>,
}
impl Writer {
    fn send(&self, bytes: Vec<u8>) -> Result<()> {
        #[cfg(target_os = "linux")]
        if let Some(native) = self.native.lock().unwrap().as_ref() {
            return native.raw(bytes);
        }
        ensure!(
            bytes.len() <= PASTE_LIMIT + 12,
            "Terminal input exceeds 1 MiB"
        );
        let size = bytes.len();
        self.queued
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
                count
                    .checked_add(size)
                    .filter(|total| *total <= 16 * PASTE_LIMIT)
            })
            .map_err(|_| anyhow::anyhow!("Terminal input is busy"))?;
        if let Err(error) = self.tx.try_send(bytes) {
            self.queued.fetch_sub(size, Ordering::Relaxed);
            return Err(error).context("Terminal input is busy or disconnected");
        }
        Ok(())
    }
    fn paste(&self, text: &str) -> Result<()> {
        #[cfg(target_os = "linux")]
        if let Some(native) = self.native.lock().unwrap().as_ref() {
            return native.paste(text);
        }
        ensure!(text.len() <= PASTE_LIMIT, "Paste exceeds 1 MiB");
        let text = text.replace('\x1b', "");
        self.send(if self.bracketed.load(Ordering::Acquire) {
            format!("\x1b[200~{text}\x1b[201~").into_bytes()
        } else {
            text.into_bytes()
        })
    }
}

pub fn paste(path: &Path, text: &str) -> Result<()> {
    ensure!(text.len() <= PASTE_LIMIT, "Paste exceeds 1 MiB");
    let mut stream = UnixStream::connect(path).context("Direct terminal is disconnected")?;
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    stream.write_all(&(text.len() as u32).to_be_bytes())?;
    stream.write_all(text.as_bytes())?;
    let mut reply = [0];
    stream.read_exact(&mut reply)?;
    ensure!(
        reply[0] == 1,
        "Direct terminal rejected paste; retry after it drains input"
    );
    Ok(())
}

#[derive(Default)]
struct Replies {
    bytes: Vec<u8>,
    clipboard: Option<String>,
    palette: Option<[String; 2]>,
}
impl vt100::Callbacks for Replies {
    fn copy_to_clipboard(&mut self, _: &mut vt100::Screen, _: &[u8], data: &[u8]) {
        use base64::Engine;
        if data.len() <= 87384
            && let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(data)
        {
            self.clipboard = String::from_utf8(bytes).ok();
        }
    }

    fn unhandled_csi(
        &mut self,
        screen: &mut vt100::Screen,
        i: Option<u8>,
        j: Option<u8>,
        params: &[&[u16]],
        c: char,
    ) {
        let p = params.first().and_then(|v| v.first()).copied().unwrap_or(0);
        let reply = match (i, j, c, p) {
            (None, None, 'n', 5) => "\x1b[0n".into(),
            (None, None, 'n', 6) => {
                let (r, c) = screen.cursor_position();
                format!("\x1b[{};{}R", r + 1, c + 1)
            }
            (None, None, 'c', _) => "\x1b[?1;2c".into(),
            (Some(b'>'), None, 'c', _) => "\x1b[>0;1;0c".into(),
            // Explicitly report unsupported private modes instead of enabling protocols we cannot implement.
            (Some(b'?'), Some(b'$'), 'p', _) => format!("\x1b[?{p};0$y"),
            _ => String::new(),
        };
        if self.bytes.len() + reply.len() <= 8192 {
            self.bytes.extend_from_slice(reply.as_bytes());
        }
    }
    fn unhandled_osc(&mut self, _: &mut vt100::Screen, params: &[&[u8]]) {
        if params.get(1) == Some(&b"?".as_slice()) {
            let color = match params.first().copied() {
                Some(b"10") => self
                    .palette
                    .as_ref()
                    .map(|p| p[0].as_str())
                    .unwrap_or("#dcd7ba"),
                Some(b"11") => self
                    .palette
                    .as_ref()
                    .map(|p| p[1].as_str())
                    .unwrap_or("#1f1f28"),
                _ => return,
            };
            let components = (1..7)
                .step_by(2)
                .map(|i| color[i..i + 2].repeat(2))
                .collect::<Vec<_>>()
                .join("/");
            let reply = format!(
                "\x1b]{};rgb:{components}\x1b\\",
                String::from_utf8_lossy(params[0])
            );
            if self.bytes.len() + reply.len() <= 8192 {
                self.bytes.extend_from_slice(reply.as_bytes());
            }
        }
    }
}

fn listen(path: &Path, writer: &Writer, stopped: &Arc<AtomicBool>) -> Result<()> {
    let _ = fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    listener.set_nonblocking(true)?;
    let done = stopped.clone();
    let input = writer.clone();
    std::thread::spawn(move || {
        while !done.load(Ordering::Acquire) {
            if let Ok((mut stream, _)) = listener.accept() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                let accepted = (|| -> Result<()> {
                    let mut size = [0; 4];
                    stream.read_exact(&mut size)?;
                    let size = u32::from_be_bytes(size) as usize;
                    ensure!(size <= PASTE_LIMIT, "Paste too large");
                    let mut bytes = vec![0; size];
                    stream.read_exact(&mut bytes)?;
                    input.paste(std::str::from_utf8(&bytes)?)
                })();
                let _ = stream.write_all(&[u8::from(accepted.is_ok())]);
            } else {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    });
    Ok(())
}
struct AttachmentChild(Box<dyn Child + Send + Sync>);
impl Drop for AttachmentChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
// Only a transcript opened by a wheel gesture may close automatically.
struct CodexWheel {
    opening: Option<std::time::Instant>,
    down: Option<std::time::Instant>,
}

pub struct Terminal {
    metadata: crate::graphics_owner::metadata::Metadata,
    clipboard_seen: u64,
    parser: vt100::Parser<Replies>,
    master: Option<Box<dyn MasterPty + Send>>,
    child: Option<AttachmentChild>,
    #[cfg(target_os = "linux")]
    native: Option<crate::native_view::View>,
    #[cfg(target_os = "linux")]
    native_memory: Option<Arc<crate::graphics_resources::Lease>>,
    #[cfg(target_os = "linux")]
    native_planes: Option<Arc<crate::native_view::ImagePlanes>>,
    /// Images archived with the saved screen shown in review, if any.
    review_images: Option<crate::cold_start::Images>,
    plane_previous: Option<String>,
    #[cfg(target_os = "linux")]
    native_review_memory: Option<Arc<crate::graphics_resources::Lease>>,
    #[cfg(target_os = "linux")]
    native_retry: std::time::Instant,
    writer: Writer,
    output: Receiver<Vec<u8>>,
    path: PathBuf,
    stopped: Arc<AtomicBool>,
    pub exited: bool,
    pub exited_successfully: bool,
    pub pid: Option<u32>,
    font_size: u16,
    metrics: Option<FontMetrics>,
    selection: Option<((u16, u16), (u16, u16))>,
    /// Underline visible links, while Ctrl is held.
    show_links: bool,
    /// The last left press, to tell a double-click from two clicks.
    last_press: Option<(std::time::Instant, (u16, u16))>,
    /// The word a double-click selected; dragging after it extends the
    /// selection a whole word at a time.
    word_anchor: Option<((u16, u16), (u16, u16))>,
    review: Option<crate::terminal_history::History>,
    review_token: u64,
    // The review was opened by the wheel, so wheeling past its live end
    // closes it again.
    wheel_review: bool,
    codex_wheel: Option<CodexWheel>,
    history_request: Option<u64>,
    mouse_button: Option<u8>,
    clipboard: Option<String>,
    connection_notice: Option<String>,
    padding: [u16; 2],
    native_previous: Option<starcore::terminal_graphics::terminal_cells::Frame>,
    native_dirty: bool,
    /// When this terminal last produced output; the controller polls quickly
    /// only while terminals are active.
    pub output_at: std::time::Instant,
    links: Vec<crate::terminal_links::Link>,
    link_wraps: Vec<bool>,
    link_revision: u64,
    native_cell: Option<[u16; 2]>,
    snapshot_dirty: bool,
    snapshot_at: std::time::Instant,
}
impl Terminal {
    pub fn spawn(argv: &[String], path: PathBuf) -> Result<Self> {
        ensure!(!argv.is_empty(), "Empty terminal attachment command");
        let pair = native_pty_system().openpty(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 800,
            pixel_height: 528,
        })?;
        let mut command = CommandBuilder::new(&argv[0]);
        command.args(&argv[1..]);
        // Attachment helpers choose the project's directory themselves. Match
        // ordinary subprocesses here instead of portable-pty's implicit HOME,
        // which need not exist in a service or isolated package builder.
        command.cwd(std::env::current_dir()?);
        crate::host_env::apply_pty(&mut command);
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        for name in [
            "KITTY_WINDOW_ID",
            "KITTY_PID",
            "KITTY_LISTEN_ON",
            "TERM_PROGRAM",
            "TERM_PROGRAM_VERSION",
            "TMUX",
            "TMUX_PANE",
            "WINDOWID",
            "DISPLAY",
            "WAYLAND_DISPLAY",
        ] {
            command.env_remove(name);
        }
        let child = AttachmentChild(pair.slave.spawn_command(command)?);
        drop(pair.slave);
        let pid = child.0.process_id();
        let mut reader = pair.master.try_clone_reader()?;
        let mut output_writer = pair.master.take_writer()?;
        // Keystrokes must survive a normal input burst before the writer is
        // scheduled. Keep the old 16 MiB byte budget independently of message count.
        let (input_tx, input_rx) = bounded::<Vec<u8>>(1024);
        let queued = Arc::new(AtomicUsize::new(0));
        let writer_queued = queued.clone();
        std::thread::spawn(move || {
            for bytes in input_rx {
                let size = bytes.len();
                let result = output_writer
                    .write_all(&bytes)
                    .and_then(|_| output_writer.flush());
                writer_queued.fetch_sub(size, Ordering::Relaxed);
                if result.is_err() {
                    break;
                }
            }
        });
        let (tx, output) = bounded(32);
        std::thread::spawn(move || {
            let mut buffer = [0; 8192];
            while let Ok(n) = reader.read(&mut buffer) {
                if n == 0 || tx.send(buffer[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        let writer = Writer {
            tx: input_tx,
            bracketed: Arc::new(AtomicBool::new(false)),
            queued,
            #[cfg(target_os = "linux")]
            native: Arc::new(std::sync::Mutex::new(None)),
        };
        let stopped = Arc::new(AtomicBool::new(false));
        listen(&path, &writer, &stopped)?;
        Ok(Self {
            parser: vt100::Parser::new_with_callbacks(24, 80, 1000, Replies::default()),
            master: Some(pair.master),
            child: Some(child),
            #[cfg(target_os = "linux")]
            native: None,
            #[cfg(target_os = "linux")]
            native_memory: None,
            #[cfg(target_os = "linux")]
            native_planes: None,
            review_images: None,
            plane_previous: None,
            #[cfg(target_os = "linux")]
            native_review_memory: None,
            #[cfg(target_os = "linux")]
            native_retry: std::time::Instant::now(),
            writer,
            output,
            path,
            stopped,
            exited: false,
            exited_successfully: false,
            pid,
            font_size: crate::project_state::default_terminal_font_size(),
            metrics: None,
            selection: None,
            show_links: false,
            last_press: None,
            word_anchor: None,
            review: None,
            review_token: 0,
            wheel_review: false,
            codex_wheel: None,
            history_request: None,
            mouse_button: None,
            clipboard: None,
            metadata: crate::graphics_owner::metadata::Metadata::default(),
            clipboard_seen: 0,
            connection_notice: None,
            padding: [PAD; 2],
            native_previous: None,
            native_dirty: true,
            output_at: std::time::Instant::now(),
            links: Vec::new(),
            link_wraps: Vec::new(),
            link_revision: 0,
            snapshot_dirty: false,
            snapshot_at: std::time::Instant::now() - Duration::from_secs(10),
            native_cell: None,
        })
    }
    #[cfg(target_os = "linux")]
    pub fn spawn_native(
        config: &crate::runtime::Config,
        pane: usize,
        path: PathBuf,
    ) -> Result<Self> {
        let target = crate::native_backend::reference(config, pane)?
            .context("Native source reference unavailable")?;
        let native = crate::native_view::View::spawn(config, pane, target)?;
        let (input_tx, _) = bounded(1);
        let (_, output) = bounded(1);
        let writer = Writer {
            tx: input_tx,
            bracketed: Arc::new(AtomicBool::new(false)),
            queued: Arc::new(AtomicUsize::new(0)),
            native: Arc::new(std::sync::Mutex::new(Some(native.input()))),
        };
        let stopped = Arc::new(AtomicBool::new(false));
        listen(&path, &writer, &stopped)?;
        Ok(Self {
            parser: vt100::Parser::new_with_callbacks(24, 80, 1000, Replies::default()),
            master: None,
            child: None,
            #[cfg(target_os = "linux")]
            native: Some(native),
            native_memory: None,
            #[cfg(target_os = "linux")]
            native_planes: None,
            review_images: None,
            plane_previous: None,
            #[cfg(target_os = "linux")]
            native_review_memory: None,
            #[cfg(target_os = "linux")]
            native_retry: std::time::Instant::now(),
            writer,
            output,
            path,
            stopped,
            exited: false,
            exited_successfully: false,
            pid: None,
            font_size: crate::project_state::default_terminal_font_size(),
            metrics: None,
            selection: None,
            show_links: false,
            last_press: None,
            word_anchor: None,
            review: None,
            review_token: 0,
            wheel_review: false,
            codex_wheel: None,
            history_request: None,
            mouse_button: None,
            clipboard: None,
            metadata: crate::graphics_owner::metadata::Metadata::default(),
            clipboard_seen: 0,
            connection_notice: None,
            padding: [PAD; 2],
            native_previous: None,
            native_dirty: true,
            output_at: std::time::Instant::now(),
            links: Vec::new(),
            link_wraps: Vec::new(),
            link_revision: 0,
            snapshot_dirty: false,
            snapshot_at: std::time::Instant::now() - Duration::from_secs(10),
            native_cell: None,
        })
    }
    pub fn visible(&mut self, visible: bool) {
        #[cfg(target_os = "linux")]
        if let Some(native) = &self.native {
            native.visible(visible);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = visible;
    }
    pub fn set_metrics(&mut self, metrics: Option<FontMetrics>) {
        self.metrics = metrics.filter(FontMetrics::valid);
    }
    fn font_millipixels(&self) -> u32 {
        if self.font_size == 0 {
            self.metrics.map(|m| m.millipixels).unwrap_or(16000)
        } else {
            u32::from(self.font_size) * 1000
        }
    }
    fn cell_size(&self) -> [u16; 2] {
        if let Some(cell) = self.native_cell {
            return cell;
        }
        if let Some(m) = self.metrics {
            if self.font_size == 0 {
                m.cell
            } else {
                m.sizes[usize::from(self.font_size.clamp(10, 32) - 10)]
            }
        } else {
            // Compatibility for old frontends which cannot report font measurements.
            let size = if self.font_size == 0 {
                16
            } else {
                self.font_size
            };
            [(size * 10 + 8) / 16, (size * 22 + 8) / 16]
        }
    }
    fn surface(&self, width: u16, height: u16, background: &str) -> Surface {
        let mut surface = Surface::new(width, height, background.into()).with_physical_text();
        surface.cell_size = Some(self.cell_size());
        // Additive wire hint: the pinned older CORE ignores it; the installed
        // candidate keeps fractional font sizes and shapes complete terminal runs.
        let mut value = serde_json::to_value(&surface).expect("native surface serialization");
        value["terminal_font_millipixels"] = serde_json::json!(self.font_millipixels());
        serde_json::from_value(value).expect("native terminal surface")
    }
    pub fn set_font_size(&mut self, font_size: u16) {
        self.font_size = if font_size == 0 {
            0
        } else {
            font_size.clamp(10, 32)
        };
    }
    pub fn set_palette(&mut self, theme: &crate::appearance::Appearance) {
        self.native_dirty = true;
        self.parser.callbacks_mut().palette = Some([theme.term_fg.clone(), theme.term_bg.clone()]);
        #[cfg(target_os = "linux")]
        if let Some(native) = &self.native {
            native.set_palette(theme);
        }
    }
    fn poll_output(&mut self) -> Result<()> {
        #[cfg(target_os = "linux")]
        if self.native.as_ref().is_some_and(|view| view.disconnected())
            && std::time::Instant::now() >= self.native_retry
        {
            self.native_retry = std::time::Instant::now() + Duration::from_secs(3);
            let replacement = self.native.as_ref().unwrap().reconnect()?;
            if self.native.as_ref().unwrap().input_uncertain() {
                self.connection_notice = Some(
                    "Terminal reconnected; queued input was not replayed. Check your draft.".into(),
                );
            }
            *self.writer.native.lock().unwrap() = Some(replacement.input());
            self.native = Some(replacement);
        }
        #[cfg(target_os = "linux")]
        if let Some(native) = &self.native {
            let snapshot = native.take();
            let changed = snapshot.is_some();
            if let Some(snapshot) = snapshot {
                if let Some(text) = snapshot
                    .metadata
                    .clipboard_after(&mut self.clipboard_seen, snapshot.clipboard_floor)
                {
                    self.clipboard = Some(text.to_owned());
                }
                self.metadata = snapshot.metadata;
                *self.parser.screen_mut() = snapshot.screen;
                self.native_memory = Some(snapshot.memory);
                if let Some(pixels) = snapshot.pixels {
                    self.native_planes = Some(pixels);
                }
                self.exited = snapshot.exited;
                self.native_dirty = true;
                self.snapshot_dirty = true;
                self.output_at = std::time::Instant::now();
            }
            self.writer
                .bracketed
                .store(self.parser.screen().bracketed_paste(), Ordering::Release);
            if let Some(error) = native.error() {
                anyhow::bail!("{error}");
            }
            if changed {
                self.update_codex_wheel()?;
            }
            return Ok(());
        }
        for bytes in self.output.try_iter().take(32) {
            self.parser.process(&bytes);
            self.native_dirty = true;
            self.snapshot_dirty = true;
            self.output_at = std::time::Instant::now();
        }
        self.writer
            .bracketed
            .store(self.parser.screen().bracketed_paste(), Ordering::Release);
        let reply = std::mem::take(&mut self.parser.callbacks_mut().bytes);
        if !reply.is_empty() {
            self.writer.send(reply)?;
        }
        if let Some(text) = self.parser.callbacks_mut().clipboard.take() {
            self.clipboard = Some(text);
        }
        Ok(())
    }
    pub fn poll(&mut self) -> Result<()> {
        self.poll_output()?;
        if let Some(child) = self.child.as_mut()
            && let Some(status) = child.0.try_wait()?
        {
            self.exited = true;
            self.exited_successfully = status.success();
        }
        Ok(())
    }
    /// Observe a transient supervisor without reaping it first. A zombie still
    /// reserves its PID, so its verified group can be cleaned before PID reuse.
    pub fn poll_transient(&mut self, birth: u64) -> Result<()> {
        self.poll_output()?;
        if self.exited {
            return Ok(());
        }
        let pid = self.pid.context("Popup process identity unavailable")?;
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let result = unsafe {
            libc::waitid(
                libc::P_PID,
                pid,
                &mut info,
                libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
            )
        };
        ensure!(
            result == 0,
            "Cannot observe popup supervisor: {}",
            std::io::Error::last_os_error()
        );
        if unsafe { info.si_pid() } == pid as i32 {
            self.stop_transient_group(birth);
            if let Some(child) = self.child.as_mut()
                && let Some(status) = child.0.try_wait()?
            {
                self.exited = true;
                self.exited_successfully = status.success();
            }
        }
        Ok(())
    }
    pub fn stop_transient_group(&mut self, birth: u64) {
        if let Some(pid) = self.pid
            && crate::agent_state::process_start(pid) == Some(birth)
            && unsafe { libc::getpgid(pid as i32) } == pid as i32
        {
            unsafe {
                libc::kill(-(pid as i32), libc::SIGKILL);
            }
        }
    }
    pub fn resize(&mut self, width: u16, height: u16) -> Result<()> {
        let cols = (width.saturating_sub(PAD * 2) / self.cell_size()[0]).clamp(2, 512);
        let rows = (height.saturating_sub(PAD * 2) / self.cell_size()[1]).clamp(1, 192);
        #[cfg(target_os = "linux")]
        if let Some(native) = &self.native {
            native.configure(rows, cols, self.cell_size(), None);
        }
        if self.parser.screen().size() != (rows, cols) {
            self.review = None;
            #[cfg(target_os = "linux")]
            {
                self.native_review_memory = None;
            }
            self.native_dirty = true;
            self.selection = None;
            self.parser.screen_mut().set_size(rows, cols);
            if let Some(master) = &self.master {
                master.resize(PtySize {
                    rows,
                    cols,
                    pixel_width: width,
                    pixel_height: height,
                })?;
            }
        }
        Ok(())
    }
    pub fn has_planes(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            self.selection.is_none()
                && if self.review.is_some() {
                    self.review_images.is_some()
                } else {
                    self.native_planes.is_some()
                }
        }
        #[cfg(not(target_os = "linux"))]
        {
            false
        }
    }
    pub fn reset_planes(&mut self) {
        self.plane_previous = None;
    }
    pub fn plane_command(
        &mut self,
        view: String,
        generation: u64,
        rect: starcore::terminal_graphics::protocol::Rect,
        enabled: bool,
    ) -> Option<serde_json::Value> {
        #[cfg(target_os = "linux")]
        if let Some(native) = &self.native {
            native.pixels(enabled);
        }
        if enabled
            && self.selection.is_none()
            && self.review.is_some()
            && let Some(images) = &self.review_images
        {
            // A saved screen shows the images archived with it, at the cell
            // size they were captured with; the presenter scales them.
            let cell = images.cell;
            let cols = images.planes.width / u32::from(cell[0]);
            let rows = images.planes.height / u32::from(cell[1]);
            if cols == 0
                || rows == 0
                || cols * u32::from(cell[0]) != images.planes.width
                || rows * u32::from(cell[1]) != images.planes.height
                || cols > u32::from(rect.width)
                || rows > u32::from(rect.height)
            {
                return self
                    .plane_previous
                    .take()
                    .map(|_| serde_json::json!({"op":"clear","view":view}));
            }
            let key = format!("saved:{}:{generation}:{rect:?}:{cell:?}", images.planes.id);
            if self.plane_previous.as_ref() == Some(&key) {
                return None;
            }
            self.plane_previous = Some(key);
            return Some(
                serde_json::json!({"op":"planes","view":view,"generation":generation,"rect":[u32::from(rect.x),u32::from(rect.y),cols,rows],"cell":cell,"planes":images.planes}),
            );
        }
        if !enabled || self.review.is_some() || self.selection.is_some() {
            return self
                .plane_previous
                .take()
                .map(|_| serde_json::json!({"op":"clear","view":view}));
        }
        #[cfg(target_os = "linux")]
        if let Some(planes) = &self.native_planes {
            let cell = self.cell_size();
            let wire = &planes.wire;
            let cols = wire.width / u32::from(cell[0]);
            let rows = wire.height / u32::from(cell[1]);
            if cols == 0
                || rows == 0
                || cols > u32::from(rect.width)
                || rows > u32::from(rect.height)
            {
                return self
                    .plane_previous
                    .take()
                    .map(|_| serde_json::json!({"op":"clear","view":view}));
            }
            let key = format!("{}:{generation}:{rect:?}:{cell:?}", wire.id);
            if self.plane_previous.as_ref() == Some(&key) {
                return None;
            }
            self.plane_previous = Some(key);
            return Some(
                serde_json::json!({"op":"planes","view":view,"generation":generation,"rect":[u32::from(rect.x),u32::from(rect.y),cols,rows],"cell":cell,"planes":wire}),
            );
        }
        let _ = (view, generation, rect);
        None
    }
    pub fn reset_native(&mut self) {
        self.native_previous = None;
        self.native_dirty = true;
    }
    pub fn resize_native(
        &mut self,
        rect: starcore::terminal_graphics::protocol::Rect,
        padding: [u16; 2],
        cell: [u16; 2],
    ) -> Result<()> {
        self.padding = padding;
        self.native_cell = Some(cell);
        self.font_size = 0; // The parent terminal owns the font and cell metrics.
        let rows = rect.height.clamp(1, 192);
        let cols = rect.width.clamp(2, 512);
        #[cfg(target_os = "linux")]
        if let Some(native) = &self.native {
            native.configure(rows, cols, cell, None);
        }
        if self.parser.screen().size() != (rows, cols) {
            self.review = None;
            #[cfg(target_os = "linux")]
            {
                self.native_review_memory = None;
            }
            self.parser.screen_mut().set_size(rows, cols);
            if let Some(master) = &self.master {
                master.resize(PtySize {
                    rows,
                    cols,
                    pixel_width: cols * self.cell_size()[0],
                    pixel_height: rows * self.cell_size()[1],
                })?;
            }
            self.native_previous = None;
            self.native_dirty = true;
            self.selection = None;
        }
        Ok(())
    }
    pub fn native_frame(
        &mut self,
        stream: String,
        generation: u64,
        rect: starcore::terminal_graphics::protocol::Rect,
        theme: &crate::appearance::Appearance,
        focused: bool,
    ) -> Option<starcore::terminal_graphics::terminal_cells::Frame> {
        use starcore::terminal_graphics::terminal_cells::{Frame, Row, Run};
        let screen = self.display_screen();
        let (row, col) = screen.cursor_position();
        let cursor = (focused
            && self.review.is_none()
            && !screen.hide_cursor()
            && screen.scrollback() == 0
            && row < rect.height
            && col < rect.width)
            .then_some([col, row]);
        if !self.native_dirty
            && let Some(old) = self.native_previous.as_mut().filter(|old| {
                old.stream == stream && old.generation == generation && old.rect == rect
            })
        {
            if old.cursor == cursor {
                return None;
            }
            old.cursor = cursor;
            return Some(Frame {
                stream,
                generation,
                rect,
                complete: false,
                rows: vec![],
                cursor,
            });
        }
        self.native_dirty = false;
        let rgb = |value: String| -> [u8; 3] {
            std::array::from_fn(|i| {
                u8::from_str_radix(value.get(1 + i * 2..3 + i * 2).unwrap_or("00"), 16).unwrap_or(0)
            })
        };
        let screen = self.display_screen();
        let links = self.link_cells();
        let mut rows = Vec::with_capacity(usize::from(rect.height));
        for row in 0..rect.height {
            let mut runs: Vec<Run> = vec![];
            let mut previous_style = None;
            for col in 0..rect.width {
                let cell = screen.cell(row, col)?;
                if cell.is_wide_continuation()
                    && col > 0
                    && screen.cell(row, col - 1).is_some_and(vt100::Cell::is_wide)
                {
                    continue;
                }
                let columns = (if cell.is_wide() { 2 } else { 1 }).min(rect.width - col);
                let selected = self.selected(row, col);
                let attributes = u8::from(cell.bold())
                    | (u8::from(cell.dim()) << 1)
                    | (u8::from(cell.italic()) << 2)
                    | (u8::from(cell.underline() || links.iter().any(|r| r.contains(col, row)))
                        << 3)
                    | (u8::from(cell.inverse() && !selected) << 4);
                let style = (cell.fgcolor(), cell.bgcolor(), attributes, selected);
                let text = crate::graphics_paint::cell_text(cell, columns);
                if previous_style == Some(style) {
                    let run = runs.last_mut().unwrap();
                    run.columns += columns;
                    run.text.push_str(&text);
                } else {
                    let fg = rgb(color(cell.fgcolor(), &theme.term_fg, theme));
                    let bg = rgb(if selected {
                        theme.term_selection.clone()
                    } else {
                        color(cell.bgcolor(), &theme.term_bg, theme)
                    });
                    runs.push(Run {
                        text: text.into_owned(),
                        columns,
                        foreground: fg,
                        background: bg,
                        attributes,
                    });
                    previous_style = Some(style);
                }
            }
            rows.push(Row { index: row, runs });
        }
        let (row, col) = screen.cursor_position();
        let cursor = (focused
            && self.review.is_none()
            && !screen.hide_cursor()
            && screen.scrollback() == 0
            && row < rect.height
            && col < rect.width)
            .then_some([col, row]);
        let complete = self.native_previous.as_ref().is_none_or(|old| {
            old.stream != stream || old.generation != generation || old.rect != rect
        });
        let changed = if complete {
            rows.clone()
        } else {
            rows.iter()
                .zip(&self.native_previous.as_ref().unwrap().rows)
                .filter(|(a, b)| a != b)
                .map(|(row, _)| row.clone())
                .collect()
        };
        let wraps = (0..rect.height)
            .map(|row| screen.row_wrapped(row))
            .collect::<Vec<_>>();
        let revision = screen.hyperlink_revision();
        if complete
            || !changed.is_empty()
            || wraps != self.link_wraps
            || revision != self.link_revision
        {
            self.links = crate::terminal_links::scan(self.display_screen());
            self.link_wraps = wraps;
            self.link_revision = revision;
        }
        if !complete
            && changed.is_empty()
            && self.native_previous.as_ref().unwrap().cursor == cursor
        {
            return None;
        }
        self.native_previous = Some(Frame {
            stream: stream.clone(),
            generation,
            rect,
            complete: true,
            rows,
            cursor,
        });
        Some(Frame {
            stream,
            generation,
            rect,
            complete,
            rows: changed,
            cursor,
        })
    }
    pub fn title(&self) -> Option<&str> {
        (!self.metadata.title.is_empty()).then_some(self.metadata.title.as_str())
    }
    pub fn metadata_diagnostics(&self) -> serde_json::Value {
        serde_json::json!({"title":self.metadata.title,"icon_name":self.metadata.icon_name,
            "audible":self.metadata.audible,"visual":self.metadata.visual,
            "clipboard_sequence":self.metadata.clipboard_sequence,"rejected":self.metadata.rejected})
    }
    pub fn text(&self) -> String {
        self.parser.screen().contents()
    }
    pub fn application_mouse(&self) -> bool {
        self.review.is_none()
            && self.parser.screen().mouse_protocol_mode() != vt100::MouseProtocolMode::None
    }

    pub fn links(&self) -> &[crate::terminal_links::Link] {
        &self.links
    }
    pub fn show_links(&mut self, on: bool) {
        if self.show_links != on {
            self.show_links = on;
            self.native_dirty = true;
        }
    }
    /// The cells to underline as links: none unless Ctrl is held.
    fn link_cells(&self) -> Vec<starcore::terminal_graphics::protocol::Rect> {
        if !self.show_links {
            return vec![];
        }
        crate::terminal_links::scan(self.display_screen())
            .into_iter()
            .flat_map(|link| link.regions)
            .collect()
    }
    pub fn visible_links(&self) -> Vec<crate::terminal_links::Link> {
        crate::terminal_links::scan(self.display_screen())
    }
    pub fn link_at(
        &self,
        point: [f64; 2],
        links: &[crate::terminal_links::Link],
    ) -> Option<String> {
        if point.iter().any(|v| !v.is_finite())
            || point[0] < f64::from(self.padding[0])
            || point[1] < f64::from(self.padding[1])
        {
            return None;
        }
        let cell = self.cell_size();
        let x = ((point[0] - f64::from(self.padding[0])) / f64::from(cell[0])) as u16;
        let y = ((point[1] - f64::from(self.padding[1])) / f64::from(cell[1])) as u16;
        links
            .iter()
            .find(|link| link.regions.iter().any(|r| r.contains(x, y)))
            .map(|l| l.url.clone())
    }
    pub fn snapshot_due(&self) -> bool {
        self.snapshot_dirty && !self.exited && self.snapshot_at.elapsed() >= Duration::from_secs(5)
    }
    pub fn snapshot_refresh(&mut self) {
        self.snapshot_dirty = true;
        self.snapshot_at = std::time::Instant::now() - Duration::from_secs(5);
    }
    pub fn snapshot_capture(
        &mut self,
        config: &crate::runtime::Config,
        pane: usize,
        epoch: Option<String>,
        health: &serde_json::Value,
    ) -> Result<crate::cold_start::Screen> {
        let offset = self.parser.screen().scrollback();
        self.parser.screen_mut().set_scrollback(0);
        let saved =
            crate::cold_start::Screen::capture(config, pane, epoch, health, self.parser.screen());
        self.parser.screen_mut().set_scrollback(offset);
        let mut saved = saved?;
        #[cfg(target_os = "linux")]
        if let Some(planes) = &self.native_planes {
            saved.images = Some(crate::cold_start::Images {
                cell: self.cell_size(),
                planes: planes.wire.clone(),
            });
        }
        Ok(saved)
    }
    pub fn snapshot_attempted(&mut self, accepted: bool) {
        self.snapshot_dirty = !accepted;
        self.snapshot_at = std::time::Instant::now();
    }
    pub fn review_saved(&mut self, token: u64, saved: &crate::cold_start::Screen) -> Result<()> {
        if self.review_token != token || self.review.is_none() {
            return Ok(());
        }
        let (rows, columns) = self.parser.screen().size();
        let mut screen = saved.parse()?;
        screen.set_size(rows, columns);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis() as u64;
        let age = now.saturating_sub(saved.captured_ms) / 1000;
        let age = if age < 60 {
            format!("{age}s ago")
        } else if age < 3600 {
            format!("{}m ago", age / 60)
        } else if age < 86400 {
            format!("{}h ago", age / 3600)
        } else {
            format!("{}d ago", age / 86400)
        };
        let source = format!(
            "Saved screen / read only / {}×{} / {age}",
            saved.columns, saved.rows
        );
        self.review
            .as_mut()
            .unwrap()
            .replace_snapshot(&screen, &source, Some(saved.cursor));
        self.review_images = saved.images.clone();
        self.plane_previous = None;
        self.native_dirty = true;
        Ok(())
    }
    fn display_screen(&self) -> &vt100::Screen {
        self.review
            .as_ref()
            .map_or_else(|| self.parser.screen(), |h| &h.screen)
    }
    pub fn review(&mut self, search: bool) -> u64 {
        #[cfg(target_os = "linux")]
        let _old_history_memory = self.native_review_memory.clone();
        self.release();
        self.selection = None;
        #[cfg(target_os = "linux")]
        {
            self.native_review_memory = self.native_memory.clone();
        }
        self.review_images = None;
        self.wheel_review = false;
        self.review = Some(crate::terminal_history::History::new(
            self.parser.screen(),
            search,
        ));
        self.native_dirty = true;
        self.review.as_mut().unwrap().loading = true;
        self.review_token = crate::runtime::monotonic_ns();
        self.review_token
    }
    pub fn review_loaded(
        &mut self,
        token: u64,
        result: std::result::Result<(Vec<u8>, &str), String>,
    ) {
        if self.review_token != token {
            return;
        }
        let Some(history) = self.review.as_mut() else {
            return;
        };
        match result {
            Ok((bytes, source)) => {
                let (rows, cols) = history.screen.size();
                #[cfg(target_os = "linux")]
                let _old_history_memory = self.native_review_memory.clone();
                #[cfg(target_os = "linux")]
                if self.native.is_some() {
                    match crate::native_view::history_memory(rows, cols, &bytes) {
                        Ok(memory) => self.native_review_memory = Some(memory),
                        Err(error) => {
                            history.loading = false;
                            history.source = format!("Attached screen only: {error:#}");
                            self.native_dirty = true;
                            return;
                        }
                    }
                }
                let mut parser = vt100::Parser::new(rows, cols, 4000);
                let text = String::from_utf8_lossy(&bytes);
                let text = text.strip_suffix('\n').unwrap_or(&text);
                for (n, line) in text.split('\n').enumerate() {
                    if n > 0 {
                        parser.process(b"\r\n");
                    }
                    parser.process(line.as_bytes());
                }
                history.replace_snapshot(parser.screen(), source, None);
                // With no older rows, an invisible review would swallow
                // ordinary terminal input, including Ctrl+D at a shell.
                if self.wheel_review && history.at_live_end() {
                    self.scroll_page(0);
                }
            }
            Err(error) => {
                history.loading = false;
                history.source = format!("Attached screen only: {error}");
            }
        }
        self.native_dirty = true;
    }
    pub fn take_history_request(&mut self) -> Option<u64> {
        self.history_request.take()
    }
    pub fn review_status(&self) -> Option<crate::terminal_history::Status<'_>> {
        self.review.as_ref().map(|h| h.status())
    }
    pub fn review_hint(&self) -> Option<String> {
        self.review.as_ref().map(|h| h.hint())
    }
    pub fn review_key(&mut self, code: &str, modifiers: u8) -> bool {
        let Some(history) = self.review.as_mut() else {
            return false;
        };
        match history.key(code, modifiers) {
            crate::terminal_history::Outcome::Stay => {}
            crate::terminal_history::Outcome::Exit => {
                self.review = None;
                #[cfg(target_os = "linux")]
                {
                    self.native_review_memory = None;
                }
                self.mouse_button = None;
            }
            crate::terminal_history::Outcome::Copy(text) => {
                self.clipboard = Some(text);
                self.review = None;
                #[cfg(target_os = "linux")]
                {
                    self.native_review_memory = None;
                }
                self.mouse_button = None;
            }
        }
        self.native_dirty = true;
        true
    }
    pub fn review_text(&mut self, text: &str) -> bool {
        let Some(history) = self.review.as_mut() else {
            return false;
        };
        history.text_input(text);
        self.native_dirty = true;
        true
    }
    pub fn release(&mut self) {
        let screen = self.parser.screen();
        if let Some(button) = self.mouse_button.take()
            && !matches!(
                screen.mouse_protocol_mode(),
                vt100::MouseProtocolMode::None | vt100::MouseProtocolMode::Press
            )
        {
            let _ = self.writer.send(mouse_report(
                screen.mouse_protocol_encoding(),
                mouse_button_code(button),
                1,
                1,
                true,
            ));
        }
    }
    pub fn take_connection_notice(&mut self) -> Option<String> {
        self.connection_notice.take()
    }
    pub fn take_clipboard(&mut self) -> Option<String> {
        self.clipboard.take()
    }
    pub fn scroll_page(&mut self, direction: i8) {
        if direction == 0 {
            self.review = None;
            #[cfg(target_os = "linux")]
            {
                self.native_review_memory = None;
            }
        } else if self.review.is_some() {
            self.review_key(if direction < 0 { "pageup" } else { "pagedown" }, 0);
            return;
        }
        let screen = self.parser.screen();
        let offset = screen.scrollback();
        let page = usize::from(screen.size().0.saturating_sub(1).max(1));
        self.parser.screen_mut().set_scrollback(match direction {
            -1 => offset.saturating_add(page),
            1 => offset.saturating_sub(page),
            _ => 0,
        });
        self.selection = None;
        self.native_dirty = true;
    }
    /// Forget this view's scrollback and leave history review, then ask the
    /// program in front to clear or redraw its screen (Ctrl+L).
    pub fn clear_history(&mut self) -> Result<()> {
        self.scroll_page(0);
        self.parser.screen_mut().clear_scrollback();
        self.selection = None;
        self.native_dirty = true;
        self.writer.send(key_bytes("char:l", 2, false))
    }
    pub fn key_raw(&mut self, code: &str, modifiers: u8) -> Result<()> {
        self.codex_wheel = None;
        self.selection = None;
        self.parser.screen_mut().set_scrollback(0);
        self.native_dirty = true;
        self.writer.send(key_bytes(
            code,
            modifiers,
            self.parser.screen().application_cursor(),
        ))
    }
    pub fn paste_raw(&mut self, text: &str) -> Result<()> {
        self.writer.paste(text)
    }
    pub fn key(&mut self, code: &str, modifiers: u8) -> Result<()> {
        self.codex_wheel = None;
        if self.review_key(code, modifiers) {
            return Ok(());
        }
        self.native_dirty = true;
        if modifiers & 3 == 3 && code.eq_ignore_ascii_case("char:c") {
            self.copy_selection();
            return Ok(());
        }
        self.selection = None;
        self.parser.screen_mut().set_scrollback(0);
        self.writer.send(key_bytes(
            code,
            modifiers,
            self.parser.screen().application_cursor(),
        ))
    }
    pub fn paste(&mut self, text: &str) -> Result<()> {
        if self.review_text(text) {
            return Ok(());
        }
        self.writer.paste(text)
    }
    fn route_codex_wheel(
        &mut self,
        legacy: bool,
        down: bool,
        x: u16,
        y: u16,
        speed: usize,
    ) -> Result<bool> {
        let screen = self.parser.screen();
        // A current owner can scroll locally. Only check for an explicitly
        // opened transcript, which hides the cursor.
        if !legacy && !screen.hide_cursor() {
            return Ok(false);
        }
        let view = codex_screen(screen);
        let opening = self
            .codex_wheel
            .as_ref()
            .and_then(|w| w.opening)
            .is_some_and(|t| t.elapsed() < Duration::from_secs(1));
        let start = legacy && view == CodexScreen::Prompt && !down && !opening;
        if start
            || (opening && view == CodexScreen::Prompt)
            || matches!(view, CodexScreen::Latest | CodexScreen::Scrolled)
        {
            if down && view == CodexScreen::Latest && self.codex_wheel.take().is_some() {
                self.writer.send(vec![0x14])?;
                return Ok(true);
            }
            let mut bytes = mouse_report(
                vt100::MouseProtocolEncoding::Sgr,
                if down { 65 } else { 64 },
                x,
                y,
                false,
            )
            .repeat(speed);
            if start {
                // Repeat the wheel reports, never the transcript toggle.
                bytes.insert(0, 0x14);
            }
            self.writer.send(bytes)?;
            if start {
                self.codex_wheel = Some(CodexWheel {
                    opening: Some(std::time::Instant::now()),
                    down: None,
                });
            } else if let Some(wheel) = &mut self.codex_wheel {
                wheel.down = down.then(std::time::Instant::now);
            }
            return Ok(true);
        }
        Ok(false)
    }
    fn update_codex_wheel(&mut self) -> Result<()> {
        let Some(wheel) = &mut self.codex_wheel else {
            return Ok(());
        };
        if self.exited || self.review.is_some() {
            self.codex_wheel = None;
            return Ok(());
        }
        match codex_screen(self.parser.screen()) {
            CodexScreen::Latest
                if wheel
                    .down
                    .is_some_and(|t| t.elapsed() < Duration::from_secs(2)) =>
            {
                self.codex_wheel = None;
                self.writer.send(vec![0x14])?;
            }
            CodexScreen::Latest | CodexScreen::Scrolled => wheel.opening = None,
            CodexScreen::Prompt
                if wheel
                    .opening
                    .is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) =>
            {
                self.codex_wheel = None
            }
            // A redraw can arrive in pieces, with the old footer erased
            // before the new one arrives. Only act on a recognized screen.
            CodexScreen::Other | CodexScreen::Prompt => {}
        }
        Ok(())
    }
    pub fn pointer(
        &mut self,
        action: &str,
        button: u8,
        point: [f64; 2],
        modifiers: u8,
    ) -> Result<()> {
        self.pane_pointer(ScrollSpeeds::NORMAL, None, action, button, point, modifiers)
    }
    pub fn pane_pointer(
        &mut self,
        speeds: ScrollSpeeds,
        agent: Option<&str>,
        action: &str,
        button: u8,
        point: [f64; 2],
        modifiers: u8,
    ) -> Result<()> {
        if action != "move" || self.selection.is_some() {
            self.native_dirty = true;
        }
        let x = ((point[0] - f64::from(self.padding[0])).max(0.) / f64::from(self.cell_size()[0]))
            as u16
            + 1;
        let y = ((point[1] - f64::from(self.padding[1])).max(0.) / f64::from(self.cell_size()[1]))
            as u16
            + 1;
        let speed = if matches!(action, "scroll_up" | "scroll_down") {
            speeds.multiplier(agent)
        } else {
            1
        };
        let wheel_rows = 3 * speed;
        // Codex accepts SGR wheel reports in the transcript without enabling
        // mouse tracking. Send the toggle and first tick in one ordered write.
        if matches!(action, "scroll_up" | "scroll_down")
            && modifiers == 0
            && agent == Some("codex")
            && !self.exited
            && self.review.is_none()
        {
            #[cfg(target_os = "linux")]
            let legacy = self.native.as_ref().is_some_and(|v| v.legacy_scrollback());
            #[cfg(not(target_os = "linux"))]
            let legacy = false;
            if self.route_codex_wheel(legacy, action == "scroll_down", x, y, speed)? {
                return Ok(());
            }
        }
        #[cfg(target_os = "linux")]
        if self.native.is_some()
            && self.review.is_none()
            && action == "scroll_up"
            && (self.parser.screen().mouse_protocol_mode() == vt100::MouseProtocolMode::None
                || modifiers & 1 != 0)
        {
            self.history_request = Some(self.review(false));
            self.wheel_review = true;
        }
        let screen = self.parser.screen();
        if self.wheel_review
            && action == "scroll_down"
            && self.review.as_ref().is_some_and(|h| h.at_live_end())
        {
            self.review = None;
            #[cfg(target_os = "linux")]
            {
                self.native_review_memory = None;
            }
            self.mouse_button = None;
            return Ok(());
        }
        if let Some(history) = self.review.as_mut() {
            if action == "down" && button == 0 {
                self.mouse_button = Some(0);
            }
            if action != "move" || self.mouse_button.is_some() {
                if let Some(text) = history.pointer(
                    action,
                    button,
                    y.saturating_sub(1),
                    x.saturating_sub(1),
                    wheel_rows,
                ) {
                    self.clipboard = Some(text);
                }
                self.native_dirty = true;
            }
            if action == "up" {
                self.mouse_button = None;
            }
            return Ok(());
        }
        if screen.mouse_protocol_mode() == vt100::MouseProtocolMode::None || modifiers & 1 != 0 {
            if action.starts_with("scroll_") {
                self.selection = None;
                let offset = screen.scrollback();
                self.parser
                    .screen_mut()
                    .set_scrollback(if action == "scroll_up" {
                        offset.saturating_add(wheel_rows)
                    } else {
                        offset.saturating_sub(wheel_rows)
                    });
            } else {
                let (rows, cols) = screen.size();
                let cell = (
                    y.saturating_sub(1).min(rows - 1),
                    x.saturating_sub(1).min(cols - 1),
                );
                match action {
                    "down" if button == 0 => {
                        let now = std::time::Instant::now();
                        let double = self.last_press.take().is_some_and(|(at, from)| {
                            from == cell && now.duration_since(at) < DOUBLE_CLICK
                        });
                        self.mouse_button = Some(0);
                        if double && let Some(word) = word_at(screen, cell) {
                            self.selection = Some(word);
                            self.word_anchor = Some(word);
                        } else {
                            self.selection = Some((cell, cell));
                            self.word_anchor = None;
                            self.last_press = Some((now, cell));
                        }
                    }
                    "move" | "up" if self.mouse_button.is_some() || action == "up" => {
                        let extended = self.word_anchor.map(|anchor| {
                            let word = word_at(screen, cell).unwrap_or((cell, cell));
                            if word.0 < anchor.0 {
                                (anchor.1, word.0)
                            } else {
                                (anchor.0, word.1.max(anchor.1))
                            }
                        });
                        if let Some(selection) = &mut self.selection {
                            match extended {
                                Some(extended) => *selection = extended,
                                None => selection.1 = cell,
                            }
                        }
                        if action == "up" {
                            self.mouse_button = None;
                            self.copy_selection();
                        }
                    }
                    _ => {}
                }
            }
            return Ok(());
        }
        if action == "down" {
            self.mouse_button = Some(button);
        }
        if action == "move"
            && screen.mouse_protocol_mode() != vt100::MouseProtocolMode::AnyMotion
            && !(screen.mouse_protocol_mode() == vt100::MouseProtocolMode::ButtonMotion
                && self.mouse_button.is_some())
        {
            return Ok(());
        }
        if action == "up" {
            self.mouse_button = None;
            if screen.mouse_protocol_mode() == vt100::MouseProtocolMode::Press {
                return Ok(());
            }
        }
        let mut b = match action {
            "scroll_up" => 64,
            "scroll_down" => 65,
            "move" => 32 + self.mouse_button.map(mouse_button_code).unwrap_or(3),
            _ => mouse_button_code(button),
        };
        if modifiers & 1 != 0 {
            b += 4;
        }
        if modifiers & 4 != 0 {
            b += 8;
        }
        if modifiers & 2 != 0 {
            b += 16;
        }
        let report = mouse_report(screen.mouse_protocol_encoding(), b, x, y, action == "up");
        self.writer.send(if speed == 1 {
            report
        } else {
            report.repeat(speed)
        })
    }
    fn copy_selection(&mut self) {
        if let Some((a, b)) = self.selection.filter(|(a, b)| a == b)
            && self.word_anchor.is_some()
        {
            self.clipboard = Some(
                self.parser
                    .screen()
                    .contents_between(a.0, a.1, b.0, b.1 + 1),
            );
            return;
        }
        if let Some((a, b)) = self.selection.filter(|(a, b)| a != b) {
            let (a, b) = if a <= b { (a, b) } else { (b, a) };
            let text = self
                .parser
                .screen()
                .contents_between(a.0, a.1, b.0, b.1 + 1);
            self.clipboard = Some(text.chars().take(65536).collect());
        }
    }
    fn selected(&self, row: u16, col: u16) -> bool {
        if let Some(history) = &self.review {
            return history.selected(row, col);
        }
        self.selection.is_some_and(|(a, b)| {
            let (a, b) = if a <= b { (a, b) } else { (b, a) };
            (a != b || self.word_anchor.is_some()) && (row, col) >= a && (row, col) <= b
        })
    }
    /// Cell-only composition for popup overlays; never rasterize terminal text.
    pub fn paint_cells(
        &self,
        buffer: &mut starcore::ratatui::buffer::Buffer,
        rect: starcore::terminal_graphics::protocol::Rect,
        theme: &crate::appearance::Appearance,
    ) {
        use starcore::ratatui::style::{Color, Modifier, Style};
        let screen = self.display_screen();
        let links = self.link_cells();
        let linked = |row: u16, col: u16| links.iter().any(|r| r.contains(col, row));
        let (rows, cols) = screen.size();
        for row in 0..rows.min(rect.height) {
            for col in 0..cols.min(rect.width) {
                let Some(cell) = screen.cell(row, col) else {
                    continue;
                };
                if cell.is_wide_continuation() {
                    continue;
                }
                let selected = self.selected(row, col);
                let fg = color(cell.fgcolor(), &theme.term_fg, theme)
                    .parse::<Color>()
                    .unwrap_or(Color::Reset);
                let bg = if selected {
                    theme.term_selection.clone()
                } else {
                    color(cell.bgcolor(), &theme.term_bg, theme)
                }
                .parse::<Color>()
                .unwrap_or(Color::Reset);
                let mut style = Style::default().fg(fg).bg(bg);
                for (enabled, modifier) in [
                    (cell.bold(), Modifier::BOLD),
                    (cell.dim(), Modifier::DIM),
                    (cell.italic(), Modifier::ITALIC),
                    (cell.underline() || linked(row, col), Modifier::UNDERLINED),
                    (cell.inverse() && !selected, Modifier::REVERSED),
                ] {
                    if enabled {
                        style = style.add_modifier(modifier);
                    }
                }
                let x = rect.x + col;
                let y = rect.y + row;
                if x < buffer.area.width && y < buffer.area.height {
                    buffer.set_stringn(
                        x,
                        y,
                        if cell.has_contents() {
                            cell.contents()
                        } else {
                            " "
                        },
                        usize::from((rect.width - col).min(buffer.area.width - x)),
                        style,
                    );
                }
            }
        }
    }
    pub fn paint(
        &self,
        rect: R,
        theme: &crate::appearance::Appearance,
        surfaces: &mut Vec<Surface>,
    ) {
        let screen = self.display_screen();
        let links = self.link_cells();
        let linked = |row: u16, col: u16| links.iter().any(|r| r.contains(col, row));
        let (rows, cols) = screen.size();
        let mut surface = self.surface(rect.width, rect.height, &theme.term_bg);
        for row in 0..rows {
            let mut col = 0;
            while col < cols {
                let cell = screen.cell(row, col).unwrap();
                let start = col;
                let mut text = String::new();
                let style = (
                    cell.fgcolor(),
                    cell.bgcolor(),
                    cell.bold(),
                    cell.inverse(),
                    cell.underline() || linked(row, col),
                    self.selected(row, col),
                );
                while col < cols {
                    let c = screen.cell(row, col).unwrap();
                    if (
                        c.fgcolor(),
                        c.bgcolor(),
                        c.bold(),
                        c.inverse(),
                        c.underline() || linked(row, col),
                        self.selected(row, col),
                    ) != style
                    {
                        break;
                    }
                    if !c.is_wide_continuation() {
                        text.push_str(if c.has_contents() { c.contents() } else { " " });
                    }
                    col += 1;
                }
                let x = self.padding[0] + start * self.cell_size()[0];
                let y = self.padding[1] + row * self.cell_size()[1];
                let r = R::new(
                    x,
                    y,
                    ((col - start) * self.cell_size()[0]).min(rect.width.saturating_sub(x)),
                    self.cell_size()[1].min(rect.height.saturating_sub(y)),
                );
                if r.width == 0 || r.height == 0 {
                    continue;
                }
                let mut fg = color(style.0, &theme.term_fg, theme);
                let mut bg = color(style.1, &theme.term_bg, theme);
                if style.3 {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if style.5 {
                    bg = theme.term_selection.clone();
                    fg = theme.term_fg.clone();
                }
                if bg != theme.term_bg {
                    surface.fill(r, &bg, 0);
                }
                if !text.trim().is_empty() {
                    surface.nodes.push(Primitive::Text {
                        rect: r,
                        text,
                        color: fg.clone(),
                        size: (self.font_millipixels() as f32 / 1000.).round() as u16,
                        bold: style.2,
                        mono: true,
                    });
                }
                if style.4 {
                    surface.fill(
                        R::new(r.x, r.y + r.height.saturating_sub(2), r.width, 1),
                        &fg,
                        0,
                    );
                }
            }
            // Bound each native surface even for adversarial alternating cell styles.
            if surface.nodes.len() > 2500 {
                surfaces.push(surface);
                surface = self.surface(rect.width, rect.height, "transparent");
            }
        }
        if self.review.is_none() && !screen.hide_cursor() && screen.scrollback() == 0 {
            let (row, col) = screen.cursor_position();
            let x = self.padding[0] + col * self.cell_size()[0];
            let y = self.padding[1] + row * self.cell_size()[1];
            if x + self.cell_size()[0] <= rect.width && y + self.cell_size()[1] <= rect.height {
                surface.nodes.push(Primitive::Border {
                    rect: R::new(x, y, self.cell_size()[0], self.cell_size()[1]),
                    color: theme.term_cursor.clone(),
                    radius: 0,
                });
            }
        }
        surfaces.push(surface);
    }
}
impl Drop for Terminal {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        let _ = fs::remove_file(&self.path);
    }
}
fn color(value: vt100::Color, default: &str, theme: &crate::appearance::Appearance) -> String {
    match value {
        vt100::Color::Default => default.into(),
        vt100::Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        vt100::Color::Idx(i) if i < 16 => theme.ansi[i as usize].clone(),
        vt100::Color::Idx(i) if i >= 232 => {
            let n = 8 + (i - 232) * 10;
            format!("#{n:02x}{n:02x}{n:02x}")
        }
        vt100::Color::Idx(i) => {
            let n = i - 16;
            let level = |v: u8| if v == 0 { 0 } else { 55 + 40 * v };
            format!(
                "#{:02x}{:02x}{:02x}",
                level(n / 36),
                level(n / 6 % 6),
                level(n % 6)
            )
        }
    }
}
fn mouse_button_code(button: u8) -> u8 {
    match button {
        1 => 2,
        2 => 1,
        _ => 0,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CodexScreen {
    Prompt,
    Latest,
    Scrolled,
    Other,
}

fn codex_screen(screen: &vt100::Screen) -> CodexScreen {
    if screen.scrollback() != 0 || screen.mouse_protocol_mode() != vt100::MouseProtocolMode::None {
        return CodexScreen::Other;
    }
    let (rows, cols) = screen.size();
    if !screen.hide_cursor() {
        // The composer keeps the cursor on or below its leading chevron.
        // Typing a draft hides the shortcut hint but leaves the status line.
        let (row, _) = screen.cursor_position();
        let prompt = screen.contents_between(row.saturating_sub(8), 0, row, cols);
        let status = screen.contents_between(rows.saturating_sub(2), 0, rows - 1, cols);
        return if row < rows.saturating_sub(1)
            && row >= rows.saturating_sub(12)
            && prompt.lines().any(|line| line.starts_with("› "))
            && (status.contains("? for shortcuts")
                || (status.contains("GPT-") && status.contains('·')))
        {
            CodexScreen::Prompt
        } else {
            CodexScreen::Other
        };
    }
    let footer = screen.contents_between(rows.saturating_sub(4), 0, rows - 1, cols);
    // Paginated transcripts prefix this shortcut with a status message
    // such as "Earlier messages available." or a loading notice.
    let mut words = footer.split_whitespace().rev();
    if words.next() == Some("latest") && words.next() == Some("end") {
        CodexScreen::Scrolled
    } else if footer.contains("↑/↓ to scroll")
        && footer.contains("pgup/pgdn")
        && footer.contains("q close")
    {
        CodexScreen::Latest
    } else {
        CodexScreen::Other
    }
}

fn mouse_report(
    encoding: vt100::MouseProtocolEncoding,
    button: u8,
    x: u16,
    y: u16,
    released: bool,
) -> Vec<u8> {
    use vt100::MouseProtocolEncoding;
    if encoding == MouseProtocolEncoding::Sgr {
        let suffix = if released { 'm' } else { 'M' };
        return format!("\x1b[<{button};{x};{y}{suffix}").into_bytes();
    }
    let button = u16::from(if released { 3 } else { button }) + 32;
    let mut bytes = b"\x1b[M".to_vec();
    if encoding == MouseProtocolEncoding::Utf8 {
        for value in [button, x.min(2015) + 32, y.min(2015) + 32] {
            let mut encoded = [0; 4];
            bytes.extend_from_slice(
                char::from_u32(u32::from(value))
                    .unwrap()
                    .encode_utf8(&mut encoded)
                    .as_bytes(),
            );
        }
    } else {
        bytes.extend([
            button as u8,
            (x.min(223) + 32) as u8,
            (y.min(223) + 32) as u8,
        ]);
    }
    bytes
}

/// How soon a second press on the same cell counts as a double-click.
const DOUBLE_CLICK: std::time::Duration = std::time::Duration::from_millis(400);
/// Whether a cell's text belongs to a word: letters, digits and the
/// punctuation found inside paths, URLs and identifiers.
fn word_char(text: &str) -> bool {
    text.chars()
        .next()
        .is_some_and(|c| c.is_alphanumeric() || "_-./~:@%+#=?&$".contains(c) || !c.is_ascii())
        && !text.chars().all(char::is_whitespace)
}
/// The first and last cell of the word at `cell` on its row; `None` when the
/// cell is not part of a word.
fn word_at(screen: &vt100::Screen, (row, col): (u16, u16)) -> Option<((u16, u16), (u16, u16))> {
    let cols = screen.size().1;
    let is_word = |col: u16| {
        screen.cell(row, col).is_some_and(|cell| {
            word_char(cell.contents())
                || (cell.is_wide_continuation()
                    && col > 0
                    && screen
                        .cell(row, col - 1)
                        .is_some_and(|wide| word_char(wide.contents())))
        })
    };
    if !is_word(col) {
        return None;
    }
    let mut start = col;
    while start > 0 && is_word(start - 1) {
        start -= 1;
    }
    let mut end = col;
    while end + 1 < cols && is_word(end + 1) {
        end += 1;
    }
    Some(((row, start), (row, end)))
}
pub(super) fn key_bytes(code: &str, modifiers: u8, application: bool) -> Vec<u8> {
    let shift = modifiers & 1 != 0;
    let alt = modifiers & 4 != 0;
    let control = modifiers & 2 != 0;
    let m = 1 + u8::from(shift) + 2 * u8::from(alt) + 4 * u8::from(control);
    if let Some(c) = code.strip_prefix("char:").and_then(|s| s.chars().next()) {
        let c = if shift {
            r#"`1234567890-=[]\;',./"#
                .chars()
                .zip(r##"~!@#$%^&*()_+{}|:"<>?"##.chars())
                .find_map(|(base, shifted)| (base == c).then_some(shifted))
                .unwrap_or_else(|| c.to_ascii_uppercase())
        } else {
            c
        };
        let mut out = vec![];
        if alt {
            out.push(27);
        }
        if control && (c.is_ascii_alphabetic() || " @[_\\]^?".contains(c)) {
            out.push(if c == '?' {
                127
            } else {
                (c.to_ascii_uppercase() as u8) & 31
            });
        } else {
            out.extend_from_slice(c.to_string().as_bytes());
        }
        return out;
    }
    let suffix = match code {
        "up" => Some('A'),
        "down" => Some('B'),
        "right" => Some('C'),
        "left" => Some('D'),
        "home" => Some('H'),
        "end" => Some('F'),
        _ => None,
    };
    if let Some(s) = suffix {
        return if m > 1 {
            format!("\x1b[1;{m}{s}")
        } else {
            format!("\x1b{}{s}", if application { 'O' } else { '[' })
        }
        .into_bytes();
    }
    let num = match code {
        "insert" => Some(2),
        "delete" => Some(3),
        "pageup" => Some(5),
        "pagedown" => Some(6),
        _ => code
            .strip_prefix("f:")
            .and_then(|n| n.parse::<usize>().ok())
            .and_then(|n| {
                [0, 0, 0, 0, 0, 15, 17, 18, 19, 20, 21, 23, 24]
                    .get(n)
                    .copied()
            })
            .filter(|n| *n != 0),
    };
    if let Some(n) = num {
        return if m > 1 {
            format!("\x1b[{n};{m}~")
        } else {
            format!("\x1b[{n}~")
        }
        .into_bytes();
    }
    if let Some(n) = code
        .strip_prefix("f:")
        .and_then(|n| n.parse::<u8>().ok())
        .filter(|n| (1..=4).contains(n))
    {
        let s = (b'P' + n - 1) as char;
        return if m > 1 {
            format!("\x1b[1;{m}{s}")
        } else {
            format!("\x1bO{s}")
        }
        .into_bytes();
    }
    let bytes = match code {
        "enter" => b"\r".as_slice(),
        "tab" if shift => b"\x1b[Z",
        "tab" => b"\t",
        "backtab" => b"\x1b[Z",
        "backspace" => b"\x7f",
        "escape" => b"\x1b",
        _ => b"",
    };
    let mut out = vec![];
    if alt && !bytes.is_empty() {
        out.push(27);
    }
    out.extend_from_slice(bytes);
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn mouse_reports_respect_the_requested_encoding() {
        use super::mouse_report;
        use vt100::MouseProtocolEncoding::{Default, Sgr, Utf8};
        assert_eq!(
            mouse_report(Utf8, 0, 224, 96, false),
            b"\x1b[M \xc4\x80\xc2\x80"
        );
        assert_eq!(mouse_report(Utf8, 2, 3000, 1, true), b"\x1b[M#\xdf\xbf!");
        assert_eq!(mouse_report(Default, 2, 224, 1, true), b"\x1b[M#\xff!");
        assert_eq!(mouse_report(Sgr, 2, 224, 1, true), b"\x1b[<2;224;1m");
    }
    use super::*;
    #[test]
    fn native_frames_accept_emoji_presentation_and_clipped_wide_cells() {
        let temp = tempfile::tempdir().unwrap();
        let mut terminal = Terminal::spawn(
            &["sleep".into(), "5".into()],
            temp.path().join("unicode.sock"),
        )
        .unwrap();
        let theme = crate::appearance::Appearance::load("kanagawa").unwrap();
        let mut rect = starcore::terminal_graphics::protocol::Rect {
            x: 0,
            y: 0,
            width: 8,
            height: 2,
        };
        terminal.resize_native(rect, [0, 0], [8, 16]).unwrap();
        terminal.parser.process("❤️⚠️1️⃣".as_bytes());
        let frame = terminal
            .native_frame("unicode".into(), 1, rect, &theme, true)
            .unwrap();
        frame.validate().unwrap();
        assert!(frame.rows[0].runs[0].text.starts_with("❤⚠1\u{20e3}"));
        assert!(terminal.parser.screen().contents().contains("❤️⚠️1️⃣"));
        terminal.parser.process("\x1b[2J\x1b[Hab界".as_bytes());
        terminal.native_dirty = true;
        rect.width = 3;
        let frame = terminal
            .native_frame("unicode".into(), 2, rect, &theme, true)
            .unwrap();
        frame.validate().unwrap();
        assert_eq!(frame.rows[0].runs[0].text, "ab ");
    }
    #[test]
    fn native_pty_frames_preserve_unicode_styles_and_only_changed_rows() {
        let temp = tempfile::tempdir().unwrap();
        let mut terminal =
            Terminal::spawn(&["cat".into()], temp.path().join("native.sock")).unwrap();
        let rect = starcore::terminal_graphics::protocol::Rect {
            x: 5,
            y: 7,
            width: 20,
            height: 4,
        };
        terminal.resize_native(rect, [12, 12], [8, 19]).unwrap();
        terminal
            .parser
            .process("\x1b[1;31mHi世界\x1b[0m\r\nline2".as_bytes());
        let theme = crate::appearance::Appearance::load("kanagawa").unwrap();
        let first = terminal
            .native_frame("native".into(), 1, rect, &theme, true)
            .unwrap();
        first.validate().unwrap();
        let mut backdrop = starcore::ratatui::buffer::Buffer::empty(
            starcore::ratatui::layout::Rect::new(0, 0, 25, 12),
        );
        terminal.paint_cells(&mut backdrop, rect, &theme);
        assert_eq!(backdrop[(5, 7)].symbol(), "H");
        assert_eq!(backdrop[(7, 7)].symbol(), "世");
        assert_eq!(backdrop[(9, 7)].symbol(), "界");
        assert!(
            backdrop[(5, 7)]
                .modifier
                .contains(starcore::ratatui::style::Modifier::BOLD)
        );
        assert_eq!(
            backdrop[(5, 7)].fg,
            starcore::ratatui::style::Color::Rgb(
                first.rows[0].runs[0].foreground[0],
                first.rows[0].runs[0].foreground[1],
                first.rows[0].runs[0].foreground[2]
            )
        );
        assert!(first.complete);
        assert_eq!(first.rows.len(), 4);
        assert!(
            first.rows[0]
                .runs
                .iter()
                .any(|run| run.text.contains("Hi世界") && run.attributes & 1 != 0)
        );
        assert!(
            terminal
                .native_frame("native".into(), 1, rect, &theme, true)
                .is_none()
        );
        let unfocused = terminal
            .native_frame("native".into(), 1, rect, &theme, false)
            .unwrap();
        assert!(unfocused.rows.is_empty());
        assert_eq!(unfocused.cursor, None);
        let focused = terminal
            .native_frame("native".into(), 1, rect, &theme, true)
            .unwrap();
        assert!(focused.rows.is_empty());
        assert!(focused.cursor.is_some());
        terminal.parser.process(b"\x1b[2;1HChanged");
        terminal.native_dirty = true;
        let next = terminal
            .native_frame("native".into(), 1, rect, &theme, true)
            .unwrap();
        next.validate().unwrap();
        assert!(!next.complete);
        assert_eq!(next.rows.len(), 1);
        assert_eq!(next.rows[0].index, 1);
        terminal.reset_native();
        assert!(
            terminal
                .native_frame("native".into(), 1, rect, &theme, true)
                .unwrap()
                .complete
        );
    }
    #[test]
    fn utf8_mouse_press_and_release_reach_the_pty() {
        let dir = tempfile::tempdir().unwrap();
        let program = r#"
import os, sys, tty
tty.setraw(0)
os.write(1, b'\x1b[?1000h\x1b[?1005hREADY\r\n')
report = sys.stdin.buffer.read(14)
os.write(1, report.hex().encode() + b'\r\n')
"#;
        let mut terminal = Terminal::spawn(
            &["python3".into(), "-c".into(), program.into()],
            dir.path().join("mouse.sock"),
        )
        .unwrap();
        terminal
            .resize_native(
                starcore::terminal_graphics::protocol::Rect {
                    x: 0,
                    y: 0,
                    width: 240,
                    height: 100,
                },
                [0, 0],
                [8, 16],
            )
            .unwrap();
        let end = std::time::Instant::now() + Duration::from_secs(5);
        while !terminal.text().contains("READY") {
            terminal.poll().unwrap();
            assert!(
                std::time::Instant::now() < end,
                "mouse fixture never became ready"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(terminal.application_mouse());
        terminal
            .pointer("down", 1, [223. * 8., 95. * 16.], 0)
            .unwrap();
        terminal.release();
        while !terminal.text().contains("1b5b4d22c480c2801b5b4d232121") {
            terminal.poll().unwrap();
            assert!(
                std::time::Instant::now() < end,
                "unexpected PTY output: {}",
                terminal.text()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    #[test]
    fn pty_resize_paste_and_native_surface_contract() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("paste");
        let program = "import os,sys,tty,time;tty.setraw(0);os.write(1,b'\\x1b[?2004hREADY\\r\\n\\x1b[31mUnicode: caf\\xc3\\xa9 \\xe4\\xb8\\x96\\xe7\\x95\\x8c');data=os.read(0,4096);open(sys.argv[1],'wb').write(data);time.sleep(5)";
        let mut terminal = Terminal::spawn(
            &[
                "python3".into(),
                "-c".into(),
                program.into(),
                path.display().to_string(),
            ],
            dir.path().join("input.sock"),
        )
        .unwrap();
        let end = std::time::Instant::now() + Duration::from_secs(5);
        while !terminal.text().contains("READY") {
            terminal.poll().unwrap();
            assert!(std::time::Instant::now() < end);
            std::thread::sleep(Duration::from_millis(10));
        }
        paste(&terminal.path, "café 世界").unwrap();
        while !path.exists() {
            assert!(std::time::Instant::now() < end);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            fs::read(path).unwrap(),
            "\x1b[200~café 世界\x1b[201~".as_bytes()
        );
        terminal.pointer("down", 0, [13., 13.], 0).unwrap();
        terminal.pointer("move", 0, [53., 13.], 0).unwrap();
        terminal.pointer("up", 0, [53., 13.], 0).unwrap();
        assert_eq!(terminal.take_clipboard().as_deref(), Some("READY"));
        let theme = crate::appearance::Appearance::load("kanagawa").unwrap();
        for (width, height, font_size) in [
            (200, 100, 10),
            (1000, 700, 16),
            (1000, 700, 24),
            (8000, 4000, 32),
        ] {
            terminal.set_font_size(font_size);
            terminal.resize(width, height).unwrap();
            let mut surfaces = vec![];
            terminal.paint(R::new(0, 0, width, height), &theme, &mut surfaces);
            for surface in surfaces {
                surface.validate().unwrap();
            }
        }
    }
    #[test]
    fn menu_keys_and_modified_arrows_use_terminal_sequences() {
        assert_eq!(key_bytes("down", 0, false), b"\x1b[B");
        assert_eq!(key_bytes("up", 0, true), b"\x1bOA");
        assert_eq!(key_bytes("left", 2, false), b"\x1b[1;5D");
        assert_eq!(key_bytes("char:c", 2, false), [3]);
        assert_eq!(key_bytes("char:é", 4, false), "\x1bé".as_bytes());
        assert_eq!(key_bytes("char:A", 0, false), b"A");
        assert_eq!(key_bytes("char:!", 1, false), b"!");
        assert_eq!(key_bytes("char:1", 1, false), b"!");
        assert_eq!(key_bytes("char:a", 1, false), b"A");
        assert_eq!(key_bytes("char:a", 2, false), [1]);
    }
    #[test]
    fn fragmented_queries_and_alternate_screen_preserve_state() {
        let mut p = vt100::Parser::new_with_callbacks(24, 80, 20, Replies::default());
        for part in [
            b"hello\x1b[".as_slice(),
            b"6n\x1b[?1049h\x1b[31mMENU",
            b"\x1b[?1049l",
        ] {
            p.process(part);
        }
        assert_eq!(p.callbacks().bytes, b"\x1b[1;6R");
        assert!(p.screen().contents().contains("hello"));
        assert!(!p.screen().contents().contains("MENU"));
    }
    #[test]
    fn inline_output_above_a_fixed_prompt_enters_scrollback() {
        let mut parser = vt100::Parser::new(5, 20, 100);
        // Codex writes at the bottom of a top-anchored scrolling region
        // and resets the margins before repainting its prompt.
        parser.process(b"first\r\nsecond\r\nthird\r\nprompt\r\nstatus");
        parser.process(b"\x1b[1;3r\x1b[3;1H\r\nfourth\x1b[r");
        assert_eq!(
            parser.screen().contents(),
            "second\nthird\nfourth\nprompt\nstatus"
        );
        parser.screen_mut().set_scrollback(100);
        assert_eq!(parser.screen().scrollback(), 1);
        assert_eq!(
            parser.screen().contents(),
            "first\nsecond\nthird\nfourth\nprompt"
        );
        parser.screen_mut().set_scrollback(0);
        // A nested subregion and an alternate screen must not leak into history.
        parser.process(b"\x1b[2;3r\x1b[3;1H\r\n\x1b[r");
        parser.process(b"\x1b[?1049h\x1b[1;3r\x1b[3;1H\r\n\x1b[?1049l");
        parser.screen_mut().set_scrollback(100);
        assert_eq!(parser.screen().scrollback(), 1);
        assert!(parser.screen().contents().starts_with("first\n"));
    }
    #[test]
    fn erase_scrollback_keeps_the_visible_screen() {
        let mut parser = vt100::Parser::new(4, 40, 100);
        for n in 0..20 {
            parser.process(format!("line {n}\r\n").as_bytes());
        }
        parser.screen_mut().set_scrollback(100);
        assert!(parser.screen().scrollback() > 0);
        parser.screen_mut().set_scrollback(0);
        parser.process(b"\x1b[3J");
        parser.screen_mut().set_scrollback(100);
        assert_eq!(parser.screen().scrollback(), 0);
        assert!(parser.screen().contents().contains("line 19"));
        for n in 20..30 {
            parser.process(format!("line {n}\r\n").as_bytes());
        }
        parser.screen_mut().clear_scrollback();
        parser.screen_mut().set_scrollback(100);
        assert_eq!(parser.screen().scrollback(), 0);
        assert!(parser.screen().contents().contains("line 29"));
    }
    #[test]
    fn links_are_underlined_only_while_ctrl_is_held() {
        let temp = tempfile::tempdir().unwrap();
        let mut terminal =
            Terminal::spawn(&["cat".into()], temp.path().join("links.sock")).unwrap();
        let rect = starcore::terminal_graphics::protocol::Rect {
            x: 0,
            y: 0,
            width: 40,
            height: 2,
        };
        terminal.resize_native(rect, [12, 12], [8, 19]).unwrap();
        assert!(!terminal.application_mouse());
        terminal.parser.process(b"see https://example.com/docs now");
        let theme = crate::appearance::Appearance::load("kanagawa").unwrap();
        let underlined = |terminal: &mut Terminal| {
            let frame = terminal
                .native_frame("links".into(), 1, rect, &theme, false)
                .unwrap();
            let mut col = 0;
            let mut cols = vec![];
            for run in &frame.rows[0].runs {
                if run.attributes & 8 != 0 {
                    cols.push((col, run.text.clone()));
                }
                col += run.columns;
            }
            cols
        };
        assert!(underlined(&mut terminal).is_empty());
        terminal.show_links(true);
        assert_eq!(
            underlined(&mut terminal),
            vec![(4, "https://example.com/docs".into())]
        );
        let mut backdrop = starcore::ratatui::buffer::Buffer::empty(
            starcore::ratatui::layout::Rect::new(0, 0, 40, 2),
        );
        terminal.paint_cells(&mut backdrop, rect, &theme);
        let underline = starcore::ratatui::style::Modifier::UNDERLINED;
        assert!(backdrop[(4, 0)].modifier.contains(underline));
        assert!(!backdrop[(0, 0)].modifier.contains(underline));
        terminal.show_links(false);
        assert!(underlined(&mut terminal).is_empty());
    }
    #[test]
    fn double_click_selects_a_word_and_dragging_extends_by_words() {
        let temp = tempfile::tempdir().unwrap();
        let mut terminal =
            Terminal::spawn(&["cat".into()], temp.path().join("words.sock")).unwrap();
        terminal.parser = vt100::Parser::new_with_callbacks(4, 60, 100, Replies::default());
        terminal.parser.process(b"cargo test ~/src/main.rs (ok) a");
        let [w, h] = terminal.cell_size();
        let [px, py] = terminal.padding;
        let at = |col: u16| {
            [
                f64::from(px) + (f64::from(col) + 0.5) * f64::from(w),
                f64::from(py) + 0.5 * f64::from(h),
            ]
        };
        let (test, path, ok, cargo) = (at(7), at(14), at(27), at(2));
        let click = |t: &mut Terminal, point| {
            t.pointer("down", 0, point, 0).unwrap();
            t.pointer("up", 0, point, 0).unwrap();
        };
        click(&mut terminal, path);
        assert_eq!(terminal.take_clipboard(), None);
        click(&mut terminal, path);
        assert_eq!(terminal.take_clipboard().as_deref(), Some("~/src/main.rs"));
        click(&mut terminal, ok);
        terminal.pointer("down", 0, ok, 0).unwrap();
        terminal.pointer("up", 0, ok, 0).unwrap();
        assert_eq!(terminal.take_clipboard().as_deref(), Some("ok"));
        click(&mut terminal, test);
        terminal.pointer("down", 0, test, 0).unwrap();
        terminal.pointer("move", 0, path, 0).unwrap();
        terminal.pointer("up", 0, path, 0).unwrap();
        assert_eq!(
            terminal.take_clipboard().as_deref(),
            Some("test ~/src/main.rs")
        );
        click(&mut terminal, test);
        terminal.pointer("down", 0, test, 0).unwrap();
        terminal.pointer("up", 0, cargo, 0).unwrap();
        assert_eq!(terminal.take_clipboard().as_deref(), Some("cargo test"));
        click(&mut terminal, at(30));
        click(&mut terminal, at(30));
        assert_eq!(terminal.take_clipboard().as_deref(), Some("a"));
        click(&mut terminal, at(40));
        click(&mut terminal, at(40));
        assert_eq!(terminal.take_clipboard(), None);
    }
    #[test]
    fn keyboard_history_pages_preserve_live_output() {
        let temp = tempfile::tempdir().unwrap();
        let mut terminal =
            Terminal::spawn(&["cat".into()], temp.path().join("history.sock")).unwrap();
        terminal.parser = vt100::Parser::new_with_callbacks(4, 40, 100, Replies::default());
        for n in 0..20 {
            terminal
                .parser
                .process(format!("history {n}\r\n").as_bytes());
        }
        assert!(terminal.parser.screen().contents().contains("history 19"));
        terminal.scroll_page(-1);
        assert_eq!(terminal.parser.screen().scrollback(), 3);
        assert!(!terminal.parser.screen().contents().contains("history 19"));
        terminal.scroll_page(-1);
        assert_eq!(terminal.parser.screen().scrollback(), 6);
        terminal.scroll_page(1);
        assert_eq!(terminal.parser.screen().scrollback(), 3);
        terminal.scroll_page(0);
        assert_eq!(terminal.parser.screen().scrollback(), 0);
        assert!(terminal.parser.screen().contents().contains("history 19"));
    }
    #[test]
    fn agent_wheel_speed_scales_history_and_reports_but_never_clicks() {
        let speeds = serde_json::from_str::<crate::settings::Settings>(
            r#"{"codex_scroll_speed":3,"claude_scroll_speed":2}"#,
        )
        .unwrap()
        .scroll_speeds();
        let temp = tempfile::tempdir().unwrap();
        let mut t = Terminal::spawn(&["cat".into()], temp.path().join("speed.sock")).unwrap();
        let (tx, input) = bounded(8);
        t.writer.tx = tx;
        let pointer = |t: &mut Terminal, agent, action| {
            t.pane_pointer(speeds, agent, action, 0, [0., 0.], 0)
                .unwrap();
        };
        t.parser.process(b"\x1b[?1000h\x1b[?1006h");
        pointer(&mut t, Some("claude"), "scroll_up");
        assert_eq!(input.try_recv().unwrap(), b"\x1b[<64;1;1M".repeat(2));
        pointer(&mut t, Some("claude"), "down");
        assert_eq!(input.try_recv().unwrap(), b"\x1b[<0;1;1M");
        pointer(&mut t, None, "scroll_down");
        assert_eq!(input.try_recv().unwrap(), b"\x1b[<65;1;1M");
        assert!(input.is_empty());
        t.parser.process(b"\x1b[?1000l");
        let token = t.review(false);
        t.wheel_review = true;
        pointer(&mut t, Some("codex"), "scroll_up");
        t.review_loaded(token, Ok((b"row\n".repeat(100), "native")));
        assert_eq!(t.review_status().unwrap().offset, 9);
        pointer(&mut t, Some("codex"), "scroll_up");
        assert_eq!(t.review_status().unwrap().offset, 18);
        pointer(&mut t, Some("codex"), "scroll_down");
        assert_eq!(t.review_status().unwrap().offset, 9);
    }
    #[test]
    fn only_legacy_owners_need_automatic_codex_transcript_scrolling() {
        let temp = tempfile::tempdir().unwrap();
        let mut t = Terminal::spawn(&["cat".into()], temp.path().join("auto.sock")).unwrap();
        let (tx, input) = bounded(8);
        t.writer.tx = tx;
        let wheel = |t: &mut Terminal, action: &str| {
            t.route_codex_wheel(true, action == "scroll_down", 1, 1, 3)
                .unwrap();
        };
        t.parser
            .process("\x1b[21;1H› draft\x1b[23;1H GPT-6 · project\x1b[21;8H".as_bytes());
        t.pane_pointer(ScrollSpeeds::NORMAL, None, "scroll_up", 0, [0., 0.], 0)
            .unwrap();
        t.pane_pointer(
            ScrollSpeeds::NORMAL,
            Some("codex"),
            "scroll_up",
            0,
            [0., 0.],
            1,
        )
        .unwrap();
        // New owners retain inline output. The wheel stays local to this
        // window and does not toggle a shared Codex transcript.
        assert!(!t.route_codex_wheel(false, false, 1, 1, 3).unwrap());
        assert!(t.codex_wheel.is_none());
        wheel(&mut t, "scroll_down");
        assert!(input.is_empty());
        wheel(&mut t, "scroll_up");
        wheel(&mut t, "scroll_up");
        let up = b"\x1b[<64;1;1M".repeat(3);
        assert_eq!(
            input.try_recv().unwrap(),
            [b"\x14".as_slice(), &up].concat()
        );
        assert_eq!(input.try_recv().unwrap(), up);
        t.parser.process(b"\x1b[?25l\x1b[21;1H\x1b[J");
        t.update_codex_wheel().unwrap();
        t.parser.process(b"end latest");
        t.update_codex_wheel().unwrap();
        wheel(&mut t, "scroll_down");
        assert_eq!(input.try_recv().unwrap(), b"\x1b[<65;1;1M".repeat(3));
        t.update_codex_wheel().unwrap();
        assert!(input.is_empty());
        t.parser
            .process("\x1b[21;1H\x1b[J↑/↓ to scroll · pgup/pgdn\r\nq close".as_bytes());
        t.update_codex_wheel().unwrap();
        t.update_codex_wheel().unwrap();
        assert_eq!(input.try_recv().unwrap(), b"\x14");
        assert!(input.is_empty());
    }
    #[test]
    fn reattached_paginated_codex_transcript_scrolls_in_both_directions() {
        let temp = tempfile::tempdir().unwrap();
        let mut t = Terminal::spawn(&["cat".into()], temp.path().join("paginated.sock")).unwrap();
        let (tx, input) = bounded(8);
        t.writer.tx = tx;
        // A resumed conversation may already be scrolled when the view
        // attaches, without any preceding prompt or transcript toggle.
        t.parser
            .process(b"\x1b[?25l\x1b[21;1HEarlier messages available.  end latest");
        for action in ["scroll_up", "scroll_up", "scroll_down"] {
            t.pane_pointer(ScrollSpeeds::NORMAL, Some("codex"), action, 0, [0., 0.], 0)
                .unwrap();
        }
        assert_eq!(input.try_recv().unwrap(), b"\x1b[<64;1;1M");
        assert_eq!(input.try_recv().unwrap(), b"\x1b[<64;1;1M");
        assert_eq!(input.try_recv().unwrap(), b"\x1b[<65;1;1M");
        assert!(t.codex_wheel.is_none());
        assert!(input.is_empty());
        t.parser.process(b"\x1b[21;1H\x1b[Jsend latest");
        t.pane_pointer(
            ScrollSpeeds::NORMAL,
            Some("codex"),
            "scroll_up",
            0,
            [0., 0.],
            0,
        )
        .unwrap();
        assert!(input.is_empty());
    }
    #[test]
    fn manually_opened_codex_transcript_receives_only_wheel_reports() {
        let temp = tempfile::tempdir().unwrap();
        let mut terminal =
            Terminal::spawn(&["cat".into()], temp.path().join("transcript.sock")).unwrap();
        let (tx, input) = bounded(8);
        terminal.writer.tx = tx;
        let wheel = |t: &mut Terminal, agent, action: &str, modifiers| {
            t.pane_pointer(ScrollSpeeds::NORMAL, agent, action, 0, [0., 0.], modifiers)
                .unwrap();
        };
        let codex = Some("codex");
        terminal.parser.process(
            "\x1b[?25l\x1b[22;1H ↑/↓ to scroll · pgup/pgdn to page\r\n q close · f3 find · esc browse prompts".as_bytes(),
        );
        wheel(&mut terminal, None, "scroll_up", 0);
        wheel(&mut terminal, codex, "scroll_up", 1);
        assert!(input.is_empty());
        wheel(&mut terminal, codex, "scroll_up", 0);
        terminal.parser.process(b"\x1b[21;1H\x1b[Jend latest");
        wheel(&mut terminal, codex, "scroll_down", 0);
        assert_eq!(input.try_recv().unwrap(), b"\x1b[<64;1;1M");
        assert_eq!(input.try_recv().unwrap(), b"\x1b[<65;1;1M");
        terminal.parser.process(b"\x1b[?25h");
        wheel(&mut terminal, codex, "scroll_up", 0);
        terminal
            .parser
            .process(b"\x1b[?25l\x1b[2J\x1b[24;1H? for shortcuts");
        wheel(&mut terminal, codex, "scroll_down", 0);
        assert!(input.is_empty());
    }
    #[test]
    fn wheel_moves_on_first_tick_and_does_not_trap_an_empty_pane() {
        let temp = tempfile::tempdir().unwrap();
        let mut terminal =
            Terminal::spawn(&["cat".into()], temp.path().join("review.sock")).unwrap();
        let token = terminal.review(false);
        terminal.wheel_review = true;
        terminal.pointer("scroll_up", 0, [0., 0.], 0).unwrap();
        terminal.review_loaded(token, Ok((b"row\n".repeat(100), "native")));
        assert_eq!(terminal.review_status().unwrap().offset, 3);
        let token = terminal.review(false);
        terminal.wheel_review = true;
        terminal.pointer("scroll_up", 0, [0., 0.], 0).unwrap();
        terminal.review_loaded(token, Ok((b"shell prompt".to_vec(), "native")));
        assert!(terminal.review_status().is_none());
        assert!(!terminal.review_key("char:d", 2));
    }
    #[test]
    fn history_capture_preserves_query_and_ignores_canceled_or_stale_requests() {
        let temp = tempfile::tempdir().unwrap();
        let mut terminal =
            Terminal::spawn(&["cat".into()], temp.path().join("review.sock")).unwrap();
        let old = terminal.review(true);
        terminal.review_text("old");
        terminal.review_key("enter", 0);
        terminal.review_key("escape", 0);
        terminal.review_loaded(old, Ok((b"old\n".to_vec(), "tmux")));
        assert!(
            terminal.review_status().is_none(),
            "late capture resurrected canceled review"
        );
        let new = terminal.review(true);
        terminal.review_text("NEW");
        terminal.review_key("enter", 0);
        terminal.review_loaded(old, Ok((b"old\n".to_vec(), "tmux")));
        assert!(terminal.review_status().unwrap().loading);
        terminal.review_loaded(new, Ok((b"old\nNEW\n".to_vec(), "tmux")));
        let status = terminal.review_status().unwrap();
        assert!(!status.loading);
        assert_eq!(status.matches, 1);
        assert_eq!(status.query, "NEW");
        terminal.review_key("enter", 0);
        assert_eq!(terminal.take_clipboard().as_deref(), Some("NEW"));
        let new = terminal.review(false);
        terminal.resize(200, 100).unwrap();
        terminal.review_loaded(new, Ok((b"NEW\n".to_vec(), "tmux")));
        assert!(
            terminal.review_status().is_none(),
            "resized view accepted old geometry"
        );
    }
}

#[cfg(test)]
mod osc8_cache_tests {
    use super::*;
    #[test]
    fn frozen_history_retains_its_hidden_target_during_live_updates() {
        let directory = tempfile::tempdir().unwrap();
        let mut terminal = Terminal::spawn(
            &["sleep".into(), "5".into()],
            directory.path().join("history"),
        )
        .unwrap();
        terminal.resize(400, 200).unwrap();
        let old = b"\x1b]8;;sf-issue:frozen\x1b\\label\x1b]8;;\x1b\\";
        terminal.parser.process(old);
        let token = terminal.review(false);
        terminal
            .parser
            .process(b"\x1b[H\x1b]8;;sf-issue:live\x1b\\label\x1b]8;;\x1b\\");
        assert_eq!(terminal.visible_links()[0].url, "sf-issue:frozen");
        terminal.review_loaded(token, Ok((old.to_vec(), "tmux")));
        assert_eq!(terminal.visible_links()[0].url, "sf-issue:frozen");
        terminal.review_key("escape", 0);
        assert_eq!(terminal.visible_links()[0].url, "sf-issue:live");
    }
    #[test]
    fn hyperlink_only_repaint_refreshes_regions_without_resending_text() {
        let directory = tempfile::tempdir().unwrap();
        let mut terminal =
            Terminal::spawn(&["sleep".into(), "5".into()], directory.path().join("pty")).unwrap();
        let rect = starcore::terminal_graphics::protocol::Rect {
            x: 0,
            y: 0,
            width: 20,
            height: 3,
        };
        terminal.resize_native(rect, [0, 0], [10, 20]).unwrap();
        let theme = crate::appearance::Appearance::load("kanagawa").unwrap();
        for uri in ["sf-issue:first", "sf-issue:second"] {
            terminal
                .parser
                .process(format!("\x1b[H\x1b]8;;{uri}\x1b\\label\x1b]8;;\x1b\\").as_bytes());
            terminal.native_dirty = true;
            let frame = terminal.native_frame("test".into(), 1, rect, &theme, true);
            if uri.ends_with("second") {
                assert!(frame.is_none());
            }
            assert_eq!(terminal.links()[0].url, uri);
        }
        // A label can lose its destination between a button press and release.
        let point = [5., 10.];
        assert_eq!(
            terminal.link_at(point, terminal.links()).as_deref(),
            Some("sf-issue:second")
        );
        terminal.parser.process(b"\x1b[Hlabel");
        assert_eq!(terminal.link_at(point, &terminal.visible_links()), None);
        terminal.native_dirty = true;
        assert!(
            terminal
                .native_frame("test".into(), 1, rect, &theme, true)
                .is_none()
        );
        assert!(terminal.links().is_empty());
    }
}
