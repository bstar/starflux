//! Native presentation of the production workspace. FLUX owns all chrome,
//! navigation and PTYs. A fresh frontend ID never takes over a dock connection.
use crate::hover::{Hover, Map};
use crate::{production_input::Controls, production_paint::Paint};
use anyhow::{Context, Result, anyhow, ensure};
use starcore::terminal_graphics::{
    Component, Scene, assets,
    capabilities::{Capabilities, TerminalTypography},
    frontend_actions::ToHost,
    protocol::{
        ClientMessage as SendMsg, Input, ServerMessage as Msg, VERSION, Viewport, read_message,
        write_message,
    },
};
use std::{
    io::BufReader,
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        mpsc::{self, Receiver},
    },
    thread,
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy},
    platform::wayland::WindowAttributesExtWayland,
    window::{Icon, Window, WindowId},
};

// FLUX's zoom protocol uses millipoints. STAR/PORT uses egui logical pixels.
const BASE: u32 = (crate::production_paint::FONT_SIZE * 750.) as u32;
fn grid(size: PhysicalSize<u32>, cell: [u16; 2], generation: u64) -> Result<Viewport> {
    let [mut w, mut h] = cell.map(u32::from);
    let width = size.width.min(8192);
    let height = size.height.min(8192).min(32_000_000 / width.max(1));
    while (width / w) * (height / h) > starcore::terminal_graphics::protocol::MAX_CELLS as u32 {
        w += 1;
        h += 2;
    }
    let columns = width / w;
    let rows = height / h;
    Ok(Viewport {
        // Terminal rows and columns use whole cells. Chrome fills every pixel.
        width,
        height,
        columns: columns as u16,
        rows: rows as u16,
        generation,
    }
    .validate()?)
}
fn capabilities(typography: TerminalTypography, open_urls: bool) -> Result<Capabilities> {
    let mut caps: Capabilities = serde_json::from_value(serde_json::json!({
        "image_transport":"none","pixel_geometry":"measured","pointer_precision":"cells",
        "pixel_mouse":true,"keyboard":true,"paste":true,"presentation_ack":true,
        "native_surfaces":true,"physical_text":true,"native_paths":true,"native_gradients":true,
        "pixel_layout":true,"cell_presentation":false,"native_terminal_cells":true,
        "canvas_focus_v1":true,"native_font_millipoints":BASE
    }))?;
    caps.terminal_typography = Some(typography);
    caps.open_urls_v1 = open_urls;
    Ok(caps)
}
pub(super) enum Wake {
    Browser(ToHost),
    Relay,
    Header(bool),
}

struct Relay {
    child: Child,
    rx: Receiver<Result<Msg>>,
    view: String,
    expected_session: String,
    sequence: u64,
    ready: bool,
}
impl Relay {
    fn start(
        workspace: &str,
        proxy: EventLoopProxy<Wake>,
        dock: bool,
        peer: Option<&str>,
    ) -> Result<Self> {
        let view = format!("v-{}", &uuid::Uuid::new_v4().simple().to_string()[..24]);
        let mut cmd = Command::new(
            std::env::var_os("STARFLUX_NATIVE_CONTROLLER").unwrap_or_else(|| "starflux".into()),
        );
        let (route, expected_session) = match peer {
            Some(id) => (format!("peer:{id}"), workspace.to_owned()),
            None => (format!("{workspace}@{view}"), view.clone()),
        };
        cmd.args(["--graphical-relay", &route])
            .env("STARFLUX_NATIVE_POINTERS", "1")
            .env("STARFLUX_WINDOW_HEADER", if dock { "0" } else { "1" })
            .env_remove("KITTY_WINDOW_ID")
            .env_remove("KITTY_LISTEN_ON")
            .env_remove("STAR_TERMINAL_RENDERER")
            .env("STARFLUX_NATIVE_IMAGES", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        if std::env::args().any(|arg| arg == "--reduced-motion") {
            cmd.env("STARFLUX_REDUCED_MOTION", "1");
        }
        let mut child = cmd
            .spawn()
            .context("Start STAR/FLUX workspace controller")?;
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        // Bound undisplayed deltas without dropping rows or cursor updates.
        let (tx, rx) = mpsc::sync_channel(12);
        thread::spawn(move || {
            loop {
                let msg = match read_message::<Msg>(&mut reader) {
                    Ok(Some(msg)) => Ok(msg),
                    Ok(None) => Err(anyhow!("STAR/FLUX controller disconnected")),
                    Err(e) => Err(e.into()),
                };
                let end = matches!(msg, Err(_) | Ok(Msg::Closed));
                if tx.send(msg).is_err() || proxy.send_event(Wake::Relay).is_err() || end {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            rx,
            view,
            expected_session,
            sequence: 0,
            ready: false,
        })
    }
    fn send(&mut self, msg: SendMsg) -> Result<()> {
        write_message(&msg, self.child.stdin.as_mut().unwrap()).context("Write STAR/FLUX input")
    }
    fn input(&mut self, target: (u64, u64), input: Input) -> Result<()> {
        self.sequence += 1;
        self.send(SendMsg::Input {
            id: self.sequence,
            revision: target.0,
            generation: target.1,
            input,
        })
    }
}
impl Drop for Relay {
    fn drop(&mut self) {
        // EOF detaches only this private controller. Keep the PTY owners alive.
        drop(self.child.stdin.take());
        for _ in 0..40 {
            if self.child.try_wait().ok().flatten().is_some() {
                return;
            }
            thread::sleep(std::time::Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
// STAR/CORE sends static previews on its reliable control channel. The
// replaceable scene stream carries only their IDs, including on a redraw.
// Retain one cache per connection and never present controls over a blank plan.
#[derive(Default)]
struct PreviewImages {
    pngs: std::collections::HashMap<String, String>,
    waiting: Option<Scene>,
}

impl PreviewImages {
    fn resolve(&mut self, message: Msg) -> Result<Option<Msg>> {
        let mut scene = match message {
            Msg::Asset { id, png } if !id.starts_with("skin/") => {
                assets::validate_png(&png)?;
                // Mirror STAR/CORE's preview cache reset before its tenth asset.
                if self.pngs.len() > 8 {
                    self.pngs.clear();
                }
                self.pngs.insert(id, png);
                let Some(scene) = self.waiting.take() else {
                    return Ok(None);
                };
                scene
            }
            Msg::Scene { scene } => {
                self.waiting = None;
                scene
            }
            other => return Ok(Some(other)),
        };
        for component in &mut scene.components {
            if let Component::Image { id, png, .. } = component
                && png.is_none()
            {
                *png = self.pngs.get(id).cloned();
                if png.is_none() && id.starts_with("plan-") {
                    self.waiting = Some(scene);
                    return Ok(None);
                }
            }
        }
        Ok(Some(Msg::Scene { scene }))
    }
}

struct Presenter {
    browser: crate::browser::Browser,
    proxy: EventLoopProxy<Wake>,
    images: PreviewImages,
    window: Option<Arc<Window>>,
    buffer: Option<softbuffer::Surface<Arc<Window>, Arc<Window>>>,
    relay: Relay,
    controls: Controls,
    hover: Hover,
    pending_map: Map,
    paint: Paint,
    sidebar: crate::sidebar::Sidebar,
    requested: Option<Viewport>,
    pending: Option<u64>,
    presented: (u64, u64),
    project: Option<String>,
    points: u32,
    initial: [u32; 2],
    app_id: &'static str,
    pending_header: Option<bool>,
    clipboard: Option<arboard::Clipboard>,
    error: Option<anyhow::Error>,
}
pub fn run(
    workspace: &str,
    project: &str,
    size: Option<[u32; 2]>,
    dock: bool,
    peer: Option<&str>,
) -> Result<()> {
    let events = EventLoop::<Wake>::with_user_event().build()?;
    let mut app = Presenter {
        browser: crate::browser::Browser::new(peer.is_none()),
        proxy: events.create_proxy(),
        images: PreviewImages::default(),
        window: None,
        buffer: None,
        controls: Controls::default(),
        hover: Hover::default(),
        pending_map: Map::default(),
        paint: Paint::new()?,
        sidebar: Default::default(),
        relay: Relay::start(workspace, events.create_proxy(), dock, peer)?,
        requested: None,
        pending: None,
        presented: (0, 0),
        project: (workspace != project).then(|| project.to_owned()),
        points: BASE,
        initial: size.unwrap_or([1343, 960]),
        // STAR/WM matches the Wayland app ID on the first configure.
        pending_header: None,
        app_id: if dock {
            "starwm.dock.starflux"
        } else {
            "starflux"
        },
        clipboard: None,
        error: None,
    };
    crate::frame::watch(events.create_proxy(), !dock);
    events.run_app(&mut app)?;
    app.error.map_or(Ok(()), Err)
}
impl Presenter {
    fn start(&mut self, events: &ActiveEventLoop) -> Result<()> {
        if self.window.is_some() {
            return Ok(());
        }
        let icon = Icon::from_rgba(crate::chrome::logo().as_raw().clone(), 32, 32)?;
        let win = Arc::new(
            events.create_window(
                Window::default_attributes()
                    .with_name(self.app_id, "starflux")
                    .with_title("STAR/FLUX")
                    .with_window_icon(Some(icon))
                    .with_inner_size(PhysicalSize::new(self.initial[0], self.initial[1]))
                    .with_min_inner_size(PhysicalSize::new(440, 440)),
            )?,
        );
        let ctx = softbuffer::Context::new(win.clone()).map_err(|e| anyhow!("{e}"))?;
        self.buffer =
            Some(softbuffer::Surface::new(&ctx, win.clone()).map_err(|e| anyhow!("{e}"))?);
        win.set_ime_allowed(true);
        self.window = Some(win);
        self.resize()
    }
    fn resize(&mut self) -> Result<()> {
        let size = self.window.as_ref().unwrap().inner_size();
        if size.width < 32 || size.height < 64 {
            return Ok(());
        }
        let scale = self.window.as_ref().unwrap().scale_factor();
        let millipixels = (f64::from(self.points) * scale * 4. / 3.)
            .round()
            .clamp(4000., 96000.) as u32;
        let (cell, sizes) = self.paint.metrics(millipixels as f32 / 1000.);
        self.paint.terminal_font(millipixels);
        let mut viewport = grid(size, cell, self.requested.map_or(1, |v| v.generation))?;
        if self.requested == Some(viewport) {
            self.window.as_ref().unwrap().request_redraw();
            return Ok(());
        }
        if self.requested.is_some() {
            viewport.generation += 1;
            self.relay
                .input(self.presented, Input::Resize { viewport })?;
        } else {
            self.relay.send(SendMsg::Hello {
                version: VERSION,
                viewport,
                client: self.relay.view.clone(),
                capabilities: Some(capabilities(
                    TerminalTypography {
                        millipixels,
                        cell,
                        sizes,
                    },
                    self.browser.available(),
                )?),
            })?;
        }
        self.sidebar = Default::default();
        self.requested = Some(viewport);
        self.pending = None;
        Ok(())
    }
    fn font(&mut self, size: u32) -> Result<()> {
        self.points = if size == 0 {
            BASE
        } else {
            size.clamp(6000, 32000)
        };
        self.resize()?;
        let report =
            serde_json::json!({"family":self.paint.family,"millipoints":self.points,"families":[]});
        self.relay.input(
            self.presented,
            Input::Notice {
                message: format!("starflux-font-v1:{report}"),
            },
        )
    }
    fn update_header(&mut self) -> Result<()> {
        if self.relay.ready
            && let Some(header) = self.pending_header.take()
        {
            self.sidebar = Default::default();
            self.relay.input(
                self.presented,
                Input::Notice {
                    message: format!("starflux-header:{}", u8::from(header)),
                },
            )?;
        }
        Ok(())
    }
    fn receive(&mut self, events: &ActiveEventLoop) -> Result<()> {
        for _ in 0..12 {
            let Ok(msg) = self.relay.rx.try_recv() else {
                break;
            };
            let msg = msg?;
            let msg = if self.relay.ready {
                let Some(msg) = self.images.resolve(msg)? else {
                    continue;
                };
                msg
            } else {
                msg
            };
            match msg {
                Msg::Hello {
                    session, version, ..
                } => {
                    ensure!(
                        !self.relay.ready
                            && session == self.relay.expected_session
                            && version == VERSION,
                        "Wrong STAR/FLUX presentation session"
                    );
                    self.relay.ready = true;
                    self.update_header()?;
                    if let Some(id) = self.project.take() {
                        self.relay.input(
                            self.presented,
                            Input::Notice {
                                message: format!("action:project:{id}"),
                            },
                        )?;
                    }
                    self.font(BASE)?;
                }
                Msg::Error { message } => anyhow::bail!("STAR/FLUX controller: {message}"),
                Msg::Closed => {
                    events.exit();
                    break;
                }
                _ if !self.relay.ready => anyhow::bail!("Expected STAR/FLUX handshake"),
                Msg::Scene { mut scene } if Some(scene.viewport) == self.requested => {
                    self.pending_map = Map::take(&mut scene);
                    self.sidebar
                        .scene(&mut scene, self.paint.output(), std::time::Instant::now());
                    self.pending = Some(scene.revision);
                    self.paint.scene(scene)?;
                    if self.sidebar.active() {
                        // Prepare controller changes between display callbacks.
                        self.paint.draw()?;
                    }
                    self.window.as_ref().unwrap().request_redraw();
                }
                Msg::TerminalCells { frame }
                    if self
                        .requested
                        .is_some_and(|v| v.generation == frame.generation) =>
                {
                    self.paint.cells(frame)?;
                    self.window.as_ref().unwrap().request_redraw();
                }
                Msg::FocusCanvas { canvas } => {
                    for input in self.controls.focus(&canvas) {
                        self.relay.input(self.presented, input)?;
                    }
                }
                Msg::FrontendAction { message } if self.relay.ready => {
                    let proxy = self.proxy.clone();
                    if let Some(message) = self.browser.receive(message, move |result| {
                        let _ = proxy.send_event(Wake::Browser(result));
                    }) {
                        self.relay.send(SendMsg::FrontendAction { message })?;
                    }
                }
                Msg::Clipboard { text } => {
                    if self.clipboard.is_none() {
                        self.clipboard = arboard::Clipboard::new().ok();
                    }
                    if let Some(c) = &mut self.clipboard {
                        let _ = c.set_text(text);
                    }
                }
                Msg::TerminalFont { size_millipoints } => self.font(size_millipoints)?,
                Msg::Osc72 { id, meta, payload } => {
                    if id != 0 {
                        self.relay.send(SendMsg::EffectAck { id })?;
                    }
                    if meta == "starflux-font-v1"
                        && let Some(data) = payload
                        && let Ok(req) = serde_json::from_str::<serde_json::Value>(&data)
                    {
                        if req["op"] == "size" {
                            self.font(req["delta"].as_i64().map_or(BASE, |n| {
                                (self.points as i64 + n).clamp(6000, 32000) as u32
                            }))?;
                        } else if req["op"] == "probe" {
                            self.font(self.points)?;
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
    fn draw(&mut self) -> Result<()> {
        let Some(v) = self.requested else {
            return Ok(());
        };
        if self.pending.is_none() && self.presented.1 != v.generation {
            return Ok(());
        }
        let win = self.window.as_ref().unwrap();
        let size = win.inner_size();
        if size.width < v.width || size.height < v.height {
            return Ok(());
        }
        let inputs = if self.pending.is_some() {
            self.controls.map = std::mem::take(&mut self.pending_map);
            self.controls
                .scene(self.paint.current().context("Missing presented scene")?)
        } else {
            vec![]
        };
        let image = self.paint.draw()?;
        ensure!(
            image.dimensions() == (v.width, v.height),
            "Unexpected FLUX scene dimensions"
        );
        let surface = self.buffer.as_mut().unwrap();
        surface
            .resize(size.width.try_into()?, size.height.try_into()?)
            .map_err(|e| anyhow!("{e}"))?;
        let mut buf = surface.buffer_mut().map_err(|e| anyhow!("{e}"))?;
        for (i, dst) in buf.chunks_exact_mut(size.width as usize).enumerate() {
            if i >= v.height as usize {
                dst.fill(0x16181a);
                continue;
            }
            let src = &image.as_raw()[i * v.width as usize * 4..][..v.width as usize * 4];
            for (p, c) in dst.iter_mut().zip(src.as_chunks::<4>().0) {
                *p = u32::from_le_bytes([c[2], c[1], c[0], 0]);
            }
            dst[v.width as usize..].fill(0x16181a);
        }
        let animating =
            self.sidebar
                .compose(&mut buf, size.width as usize, std::time::Instant::now());
        self.controls
            .hover()
            .paint(&mut buf, size.width as usize, self.controls.map.accent);
        win.pre_present_notify();
        buf.present().map_err(|e| anyhow!("{e}"))?;
        if animating {
            win.request_redraw();
        }
        if let Some(revision) = self.pending.take() {
            self.presented = (revision, v.generation);
            self.relay.send(SendMsg::Presented {
                revision,
                generation: v.generation,
            })?;
            for input in inputs {
                self.relay.input(self.presented, input)?;
            }
        }
        Ok(())
    }
    fn handle(&mut self, events: &ActiveEventLoop, event: WindowEvent) -> Result<()> {
        let drawing = matches!(event, WindowEvent::RedrawRequested);
        match event {
            WindowEvent::CloseRequested if self.relay.ready && self.presented.0 != 0 => {
                self.relay.input(
                    self.presented,
                    Input::Notice {
                        message: "action:window:close-options".into(),
                    },
                )?;
            }
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => self.resize()?,
            WindowEvent::RedrawRequested => {
                if let Some(input) = self.controls.resize_frame() {
                    self.relay.input(self.presented, input)?;
                }
                self.draw()?;
            }
            _ => {
                if let Some(v) = self.requested
                    && (self.presented.1 == v.generation
                        || matches!(
                            event,
                            WindowEvent::Focused(_) | WindowEvent::ModifiersChanged(_)
                        ))
                {
                    for input in self.controls.event(&event, v) {
                        self.relay.input(self.presented, input)?;
                    }
                }
            }
        }
        if let Some(win) = &self.window {
            let next = if self
                .requested
                .is_some_and(|v| self.presented.1 == v.generation)
            {
                self.controls.hover()
            } else {
                Hover::default()
            };
            if next.icon != self.hover.icon {
                win.set_cursor(next.icon);
            }
            let repaint = next.changes_pixels(self.hover);
            self.hover = next;
            if (!drawing && repaint) || self.controls.resize_pending() {
                win.request_redraw();
            }
        }
        Ok(())
    }
    fn check(&mut self, events: &ActiveEventLoop, result: Result<()>) {
        if let Err(e) = result {
            self.error = Some(e);
            events.exit();
        }
    }
}
impl ApplicationHandler<Wake> for Presenter {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        let r = self.start(events);
        self.check(events, r);
    }
    fn user_event(&mut self, events: &ActiveEventLoop, event: Wake) {
        let r = match event {
            Wake::Relay => self.receive(events),
            Wake::Browser(message) => self.relay.send(SendMsg::FrontendAction { message }),
            Wake::Header(header) => {
                self.pending_header = Some(header);
                self.update_header()
            }
        };
        self.check(events, r);
    }
    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let r = self.handle(events, event);
        self.check(events, r);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plan_assets_survive_repaint_and_follow_the_latest_scene() {
        use starcore::{
            image::{Rgba, RgbaImage},
            ratatui::{buffer::Buffer, layout},
            terminal_graphics::{Rect, protocol::ImageScale},
        };
        let mut images = PreviewImages::default();
        let viewport = grid(PhysicalSize::new(32, 32), [8, 16], 1).unwrap();
        let color = Rgba([124, 67, 191, 255]);
        let png = assets::encode_png(&RgbaImage::from_pixel(32, 32, color)).unwrap();
        let asset = |n| Msg::Asset {
            id: format!("plan-{n}"),
            png: png.clone(),
        };
        let frame = |n| {
            let mut scene =
                Scene::from_buffer(&Buffer::empty(layout::Rect::new(0, 0, 4, 2)), viewport, 0);
            scene.components.push(Component::Image {
                rect: Rect {
                    x: 0,
                    y: 0,
                    width: 4,
                    height: 2,
                },
                id: format!("plan-{n}"),
                png: None,
                scale: ImageScale::One,
                zoom: 100,
            });
            Msg::Scene { scene }
        };
        assert!(images.resolve(asset(1)).unwrap().is_none());
        let mut paint = Paint::new().unwrap();
        for _ in 0..2 {
            let Some(Msg::Scene { scene }) = images.resolve(frame(1)).unwrap() else {
                panic!("Missing dashboard scene");
            };
            paint.scene(scene).unwrap();
            assert_eq!(paint.draw().unwrap().get_pixel(16, 16), &color);
        }
        assert!(images.resolve(frame(2)).unwrap().is_none());
        assert!(images.resolve(frame(3)).unwrap().is_none());
        assert!(images.resolve(asset(2)).unwrap().is_none());
        assert!(matches!(
            images.resolve(asset(3)).unwrap(),
            Some(Msg::Scene { .. })
        ));
        for i in 4..=10 {
            assert!(images.resolve(asset(i)).unwrap().is_none());
        }
        assert_eq!(images.pngs.len(), 1);
        assert!(images.resolve(frame(1)).unwrap().is_none());
        assert!(images.resolve(frame(10)).unwrap().is_some());
        assert!(images.resolve(asset(1)).unwrap().is_none());
        assert!(
            images
                .resolve(Msg::Asset {
                    id: "plan-bad".into(),
                    png: "bad".into()
                })
                .is_err()
        );
    }
    #[test]
    fn uses_starport_metrics_for_viewport_and_controller() {
        let mut paint = Paint::new().unwrap();
        let (cell, sizes) = paint.metrics(crate::production_paint::FONT_SIZE);
        assert_eq!(cell, sizes[4]);
        let v = grid(PhysicalSize::new(1343, 2084), cell, 1).unwrap();
        assert_eq!((v.width, v.height), (1343, 2084));
        assert_eq!(u32::from(v.columns), v.width / u32::from(cell[0]));
        assert_eq!(u32::from(v.rows), v.height / u32::from(cell[1]));
        let c = capabilities(
            TerminalTypography {
                millipixels: BASE * 4 / 3,
                cell,
                sizes,
            },
            true,
        )
        .unwrap();
        assert!(c.open_urls_v1);
        assert_eq!(c.terminal_typography.unwrap().millipixels, 14000);
        assert!(
            c.native_terminal_cells && c.native_surfaces && c.pixel_mouse && c.presentation_ack
        );
        assert!(!c.streamed_frames && !c.local_frames);
    }
}
