use winit::platform::wayland::WindowAttributesExtWayland;
// Native event routing. Workspace commands and modal input are consumed
// before considering the focused source. No terminal bytes become actions.
use crate::{App, Layout, chrome};
use anyhow::{Result, anyhow};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{Key, ModifiersState, NamedKey},
    window::{Icon, Window, WindowId},
};

struct WindowState {
    app: App,
    window: Option<Arc<Window>>,
    buffer: Option<softbuffer::Surface<Arc<Window>, Arc<Window>>>,
    mods: ModifiersState,
    mouse: (u16, u16),
    drag: Option<(usize, u16, u16)>,
    error: Option<anyhow::Error>,
}
pub fn run(app: App) -> Result<()> {
    let events = EventLoop::new()?;
    let mut state = WindowState {
        app,
        window: None,
        buffer: None,
        mods: ModifiersState::empty(),
        mouse: (0, 0),
        drag: None,
        error: None,
    };
    events.run_app(&mut state)?;
    if let Some(e) = state.error {
        return Err(e);
    }
    Ok(())
}
impl ApplicationHandler for WindowState {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.window.is_none()
            && let Err(e) = self.start(events)
        {
            self.error = Some(e);
            events.exit()
        }
    }
    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if let Err(e) = self.handle(events, event) {
            self.error = Some(e);
            events.exit()
        }
    }
    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        match self.app.poll() {
            Ok(dirty) => {
                if (dirty || self.app.slide.is_some())
                    && let Some(w) = &self.window
                {
                    w.request_redraw()
                }
            }
            Err(e) => {
                self.error = Some(e);
                events.exit()
            }
        }
        events.set_control_flow(ControlFlow::WaitUntil(
            Instant::now() + Duration::from_millis(16),
        ))
    }
}
impl WindowState {
    fn start(&mut self, events: &ActiveEventLoop) -> Result<()> {
        let icon = Icon::from_rgba(chrome::logo().as_raw().clone(), 32, 32)?;
        let win = Arc::new(
            events.create_window(
                Window::default_attributes()
                    .with_name("starflux", "starflux")
                    .with_title(if self.app.live {
                        "STAR/FLUX · Native"
                    } else {
                        "STAR/FLUX · Private workspace"
                    })
                    .with_window_icon(Some(icon))
                    .with_inner_size(PhysicalSize::new(1240, 800))
                    .with_min_inner_size(PhysicalSize::new(440, 440)),
            )?,
        );
        let context = softbuffer::Context::new(win.clone()).map_err(|e| anyhow!("{e}"))?;
        self.buffer =
            Some(softbuffer::Surface::new(&context, win.clone()).map_err(|e| anyhow!("{e}"))?);
        win.set_ime_allowed(true);
        self.window = Some(win);
        Ok(())
    }
    fn handle(&mut self, events: &ActiveEventLoop, event: WindowEvent) -> Result<()> {
        let Some(win) = self.window.clone() else {
            return Ok(());
        };
        let size = win.inner_size();
        if matches!(event, WindowEvent::CloseRequested) {
            events.exit();
            return Ok(());
        }
        if size.width < 440 || size.height < 440 || size.width > 8192 || size.height > 8192 {
            return Ok(());
        }
        let (w, h) = (size.width as u16, size.height as u16);
        let l = Layout::new(&self.app, w, h);
        let (x, y) = self.mouse;
        let target = l
            .panes
            .iter()
            .find(|(_, r)| r.contains(x, y))
            .map(|(i, _)| *i);
        let a = &mut self.app;
        match event {
            WindowEvent::RedrawRequested => {
                let surface = self.buffer.as_mut().unwrap();
                surface
                    .resize(size.width.try_into()?, size.height.try_into()?)
                    .map_err(|e| anyhow!("{e}"))?;
                let mut buf = surface.buffer_mut().map_err(|e| anyhow!("{e}"))?;
                a.draw(w, h, &mut buf)?;
                win.pre_present_notify();
                buf.present().map_err(|e| anyhow!("{e}"))?;
                return Ok(());
            }
            WindowEvent::Resized(_) => {
                self.drag = None;
                a.chrome = None
            }
            WindowEvent::ModifiersChanged(m) => {
                self.mods = m.state();
                return Ok(());
            }
            WindowEvent::Focused(false) => {
                self.mods = ModifiersState::empty();
                self.drag = None;
                a.prefix = false;
                a.chrome = None
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state == ElementState::Pressed => {
                self.drag = None;
                if self.mods.control_key()
                    && self.mods.shift_key()
                    && event
                        .logical_key
                        .to_text()
                        .is_some_and(|k| k.eq_ignore_ascii_case("q"))
                {
                    events.exit();
                    return Ok(());
                }
                key(a, event, self.mods)?
            }
            WindowEvent::Ime(Ime::Commit(t)) => a.input(&t, false)?,
            WindowEvent::CursorMoved { position, .. } => {
                self.mouse = (position.x as u16, position.y as u16);
                let Some((i, sx, sy)) = self.drag else {
                    return Ok(());
                };
                if let Some(p) = a.panes.get_mut(&(a.project, i))
                    && let Some((_, area)) = l.panes.iter().find(|(id, _)| *id == i)
                    && let Some(end) = p.point(*area, self.mouse.0, self.mouse.1)
                {
                    if p.selection.is_none()
                        && let Some(start) = p.point(*area, sx, sy)
                    {
                        p.select(start, true)
                    }
                    p.select(end, false)
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(cmd) = a
                    .chrome
                    .as_ref()
                    .and_then(|c| c.hits.hit(x, y))
                    .map(|h| h.action.clone())
                {
                    a.action(&cmd)?
                } else if a.menu.is_some() {
                    a.action("close")?
                } else if let Some(i) = target {
                    a.focus(i);
                    a.capture = a.available();
                    a.copy = false;
                    a.search = None;
                    a.chrome = None;
                    if let Some(p) = a.panes.get_mut(&a.key()) {
                        if p.offset == 0 {
                            p.live()
                        } else {
                            p.selection = None
                        }
                    }
                    self.drag = Some((i, x, y))
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                ..
            } => self.drag = None,
            WindowEvent::MouseWheel { delta, .. } => {
                let amount = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y * 3.,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 20.,
                };
                let delta = amount.round() as isize;
                if let Some(menu) = a.menu {
                    a.choice = a
                        .choice
                        .saturating_add_signed(-delta)
                        .min(menu.entries(a).len().saturating_sub(1));
                    a.chrome = None;
                } else if x < l.side {
                    a.sidebar_scroll = a.sidebar_scroll.saturating_add_signed(-delta);
                    a.clamp_sidebar();
                    a.chrome = None;
                } else if let Some(id) = target
                    && let Some(p) = a.panes.get_mut(&(a.project, id))
                    && let Err(e) = p.scroll(&mut a.broker, delta)
                {
                    a.notice = Some(format!("Scroll unavailable · {e}"));
                    a.chrome = None;
                }
            }
            _ => return Ok(()),
        }
        win.request_redraw();
        Ok(())
    }
}
fn key(a: &mut App, e: KeyEvent, m: ModifiersState) -> Result<()> {
    use NamedKey::*;
    let ctrl = m.control_key();
    let shift = m.shift_key();
    let k = e.logical_key.as_ref();
    let text = e.logical_key.to_text().unwrap_or_default();
    if ctrl && k == Key::Named(Escape) {
        return a.action("release");
    }
    if let Some(menu) = a.menu {
        let list = menu.entries(a);
        match k {
            Key::Named(Escape) => a.action("close")?,
            Key::Named(Enter) => a.action(&list[a.choice].1)?,
            Key::Named(ArrowDown | Tab) => a.choice = (a.choice + 1) % list.len(),
            Key::Named(PageDown) => a.choice = (a.choice + 7).min(list.len() - 1),
            Key::Named(PageUp) => a.choice = a.choice.saturating_sub(7),
            Key::Named(Home) => a.choice = 0,
            Key::Named(End) => a.choice = list.len() - 1,
            Key::Named(ArrowUp) => a.choice = (a.choice + list.len() - 1) % list.len(),
            _ => {}
        }
        a.chrome = None;
        return Ok(());
    }
    if k == Key::Named(F5) {
        return a.action("refresh");
    }
    if k == Key::Named(F6) {
        return a.action("capture");
    }
    if let Some(q) = &mut a.search {
        match k {
            Key::Named(Escape) => return a.action("end"),
            Key::Named(Enter) => {
                a.search = None;
                a.chrome = None;
                return Ok(());
            }
            Key::Named(Backspace) => {
                q.pop();
            }
            _ if q.len() < 128 => q.push_str(text),
            _ => {}
        }
        a.find();
        return Ok(());
    }
    if k == Key::Named(F1) {
        return a.action("help");
    }
    if ctrl && shift {
        match text.to_ascii_lowercase().as_str() {
            "l" => return a.action("layout"),
            "s" => return a.action("sessions"),
            "p" => return a.action("projects"),
            "c" => return a.action("yank"),
            "v" => return a.action("paste"),
            _ => {}
        }
    }
    if a.prefix {
        a.prefix = false;
        a.chrome = None;
        match k {
            Key::Named(Escape) => return Ok(()),
            Key::Named(ArrowUp | ArrowDown | ArrowLeft | ArrowRight) => return a.action("cycle"),
            Key::Named(PageUp) => return a.scroll(12),
            Key::Named(PageDown) => return a.scroll(-12),
            Key::Named(End) => return a.action("end"),
            _ => {}
        }
        let cmd = match text {
            "s" => "sessions",
            "t" => "tabs",
            "m" => "layout",
            "P" => "projects",
            "v" | "z" => "split",
            "n" => "next",
            "p" => "prev",
            "o" => "cycle",
            "?" => "help",
            "/" => "search",
            " " => "copy",
            "1" => "tab0",
            "2" => "tab1",
            "3" => "tab2",
            "]" | "[" => {
                let ids: Vec<_> = a
                    .catalog
                    .groups
                    .iter()
                    .flat_map(|g| g.items.iter())
                    .copied()
                    .collect();
                let at = ids.iter().position(|&i| i == a.project).unwrap_or_default();
                let n = ids.len();
                return a.action(&format!(
                    "project{}",
                    ids[(at + if text == "]" { 1 } else { n - 1 }) % n]
                ));
            }
            _ => "",
        };
        if !cmd.is_empty() {
            return a.action(cmd);
        }
        a.input("\x02", false)?;
        if ctrl && text == "b" {
            return Ok(());
        }
    } else if ctrl && text == "b" {
        a.prefix = true;
        a.chrome = None;
        return Ok(());
    }
    if a.copy {
        match k {
            Key::Named(ArrowUp) => return a.scroll(1),
            Key::Named(ArrowDown) => return a.scroll(-1),
            Key::Named(PageUp) => return a.scroll(12),
            Key::Named(PageDown) => return a.scroll(-12),
            Key::Named(Escape | End) => return a.action("end"),
            _ => {}
        }
        if text == "q" {
            return a.action("end");
        }
        return Ok(());
    }
    if !a.capture {
        return Ok(());
    }
    let app_cursor = a
        .panes
        .get(&a.key())
        .and_then(|p| p.watch.as_ref())
        .is_some_and(|w| w.application_cursor());
    let bytes = match k {
        Key::Named(ArrowUp) if app_cursor => "\x1bOA",
        Key::Named(ArrowDown) if app_cursor => "\x1bOB",
        Key::Named(ArrowRight) if app_cursor => "\x1bOC",
        Key::Named(ArrowLeft) if app_cursor => "\x1bOD",
        Key::Named(Enter) => "\r",
        Key::Named(Backspace) => "\x7f",
        Key::Named(Tab) => "\t",
        Key::Named(Escape) => "\x1b",
        Key::Named(ArrowUp) => "\x1b[A",
        Key::Named(ArrowDown) => "\x1b[B",
        Key::Named(ArrowRight) => "\x1b[C",
        Key::Named(ArrowLeft) => "\x1b[D",
        Key::Named(Home) => "\x1b[H",
        Key::Named(End) => "\x1b[F",
        Key::Named(Delete) => "\x1b[3~",
        Key::Named(PageUp) => "\x1b[5~",
        Key::Named(PageDown) => "\x1b[6~",
        _ if ctrl && text.len() == 1 => {
            return a.input(&char::from(text.as_bytes()[0] & 31).to_string(), false);
        }
        _ => e.text.as_deref().unwrap_or(""),
    };
    if bytes.is_empty() {
        return Ok(());
    }
    if m.alt_key() {
        return a.input(&format!("\x1b{bytes}"), false);
    }
    a.input(bytes, false)
}
