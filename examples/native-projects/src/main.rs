//! Opt-in native FLUX workspace. Uses only private fixture sources.
mod broker;
mod chrome;
mod terminal;
mod window;
use anyhow::Result;
use broker::{Broker, CH, CW};
use chrome::{Chrome, Layout};
use starcore::terminal_graphics::renderer::SurfaceOverlayRenderer;
use std::{collections::HashMap, time::Instant};
use terminal::Pane;
const PROJECTS: [&str; 8] = [
    "Meridian", "Atlas UI", "Relay", "Tidepool", "Waypoint", "Ember", "Quarry", "Orbit",
];
const TABS: [&str; 3] = ["Codex", "Claude Code", "Shell"];

#[derive(Clone, Copy, PartialEq, Debug)]
struct Project {
    tab: usize,
    peer: usize,
    split: bool,
}
#[derive(Clone, Copy)]
enum Menu {
    Projects,
    Inbox,
    Help,
}
impl Menu {
    fn title(self) -> &'static str {
        match self {
            Self::Projects => "Switch project",
            Self::Inbox => "Attention inbox",
            Self::Help => "Keyboard shortcuts",
        }
    }
    fn entries(self) -> Vec<(String, String)> {
        match self {
            Self::Projects => {
                return PROJECTS
                    .iter()
                    .enumerate()
                    .map(|(i, p)| (p.to_string(), format!("project{i}")))
                    .collect();
            }
            // Trusted fixture metadata only. Opening a notice never writes to a PTY.
            Self::Inbox => vec![
                ("Atlas UI     ·    Question pending", "question"),
                ("Meridian     ·    Approval pending", "approval"),
                ("Relay     ·    Backend disconnected", "project2"),
            ],
            Self::Help => vec![
                ("F6     Capture / release", "capture"),
                ("Ctrl+B   i     Attention inbox", "inbox"),
                ("Ctrl+B   Shift+P     Switch project", "projects"),
                ("Ctrl+B   v     Toggle split", "split"),
                ("Ctrl+B   n     Next agent", "next"),
                ("Ctrl+B   Space     Copy mode", "copy"),
                ("Ctrl+B   /     Find history", "search"),
                ("Ctrl+Shift+C     Copy selection", "yank"),
                ("Ctrl+Shift+V     Paste", "paste"),
                ("Ctrl+Shift+L     Change layout", "layout"),
            ],
        }
        .into_iter()
        .map(|(t, a)| (t.into(), a.into()))
        .collect()
    }
}
struct Slide {
    from: f32,
    to: f32,
    start: Instant,
}
impl Slide {
    fn value(&self) -> f32 {
        let t = (self.start.elapsed().as_secs_f32() / 0.13).min(1.);
        self.to + (self.from - self.to) * (1. - t).powi(3)
    }
}
struct App {
    compact: bool,
    project: usize,
    projects: [Project; 8],
    groups: [bool; 3],
    search: Option<String>,
    capture: bool,
    clipboard: Option<arboard::Clipboard>,
    copy: bool,
    prefix: bool,
    menu: Option<Menu>,
    choice: usize,
    panes: HashMap<(usize, usize), Pane>,
    broker: Broker,
    reduced: bool,
    slide: Option<Slide>,
    chrome: Option<Chrome>,
    paint: SurfaceOverlayRenderer,
    chrome_paint: std::cell::RefCell<SurfaceOverlayRenderer>,
}
impl App {
    fn clipboard(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        self.clipboard.as_mut()
    }
    fn new() -> Result<Self> {
        Ok(Self {
            compact: false,
            project: 0,
            projects: [Project {
                tab: 0,
                peer: 1,
                split: false,
            }; 8],
            groups: [true; 3],
            search: None,
            capture: true,
            clipboard: None,
            copy: false,
            prefix: false,
            menu: None,
            choice: 0,
            panes: HashMap::new(),
            broker: Broker::new()?,
            reduced: std::env::args().any(|arg| arg == "--reduced-motion")
                || std::env::var_os("STARFLUX_REDUCED_MOTION").is_some(),
            slide: None,
            chrome: None,
            chrome_paint: std::cell::RefCell::new(SurfaceOverlayRenderer::new("DejaVu Sans Mono")),
            paint: SurfaceOverlayRenderer::new("DejaVu Sans Mono"),
        })
    }
    fn current(&self) -> Project {
        self.projects[self.project]
    }
    fn key(&self) -> (usize, usize) {
        (self.project, self.current().tab)
    }
    fn focus(&mut self, i: usize) {
        let p = &mut self.projects[self.project];
        if i == p.tab {
            return;
        }
        if !self.reduced {
            self.slide = Some(Slide {
                from: self.slide.as_ref().map_or(p.tab as f32, Slide::value),
                to: i as f32,
                start: Instant::now(),
            })
        }
        if p.peer == i {
            p.peer = p.tab
        }
        p.tab = i;
        self.copy = false
    }
    fn enter(&mut self, j: usize) {
        self.project = j;
        self.capture = j != 2;
        self.copy = false;
        self.slide = None;
    }
    fn action(&mut self, cmd: &str) -> Result<()> {
        self.chrome = None;
        self.menu = None;
        self.choice = 0;
        self.prefix = false;
        let tab = self.current().tab;
        let digit = || {
            cmd.as_bytes()
                .last()
                .copied()
                .unwrap_or(b'0')
                .saturating_sub(b'0') as usize
        };
        match cmd {
            "layout" => {
                self.compact = !self.compact;
                self.slide = None
            }
            "projects" => {
                self.menu = Some(Menu::Projects);
                self.choice = self.project
            }
            "help" => self.menu = Some(Menu::Help),
            "inbox" => self.menu = Some(Menu::Inbox),
            "approval" => {
                self.enter(0);
                self.focus(1)
            }
            "question" => {
                self.enter(1);
                self.focus(0)
            }
            "split" => self.projects[self.project].split = !self.current().split,
            "next" => self.focus((tab + 1) % 3),
            "prev" => self.focus((tab + 2) % 3),
            "cycle" => {
                if self.current().split {
                    self.focus(self.current().peer)
                } else {
                    self.focus((tab + 1) % 3)
                }
            }
            "release" => {
                self.capture = false;
                self.copy = false
            }
            "capture" => {
                self.capture = !self.capture && self.project != 2;
                self.copy = false
            }
            "search" => {
                if self.project != 2 {
                    self.search = Some(String::new());
                    self.copy = true;
                    self.capture = false;
                    self.scroll(1)?
                }
            }
            "copy" => {
                self.copy = true;
                self.capture = false;
                self.scroll(1)?
            }
            "end" => {
                self.copy = false;
                self.capture = self.project != 2;
                let key = self.key();
                if let Some(p) = self.panes.get_mut(&key) {
                    p.live()
                }
            }
            "yank" => {
                if let Some(p) = self.panes.get(&self.key()) {
                    let text = p.selected_text();
                    if !text.is_empty()
                        && let Some(clip) = self.clipboard()
                    {
                        let _ = clip.set_text(text);
                    }
                }
            }
            "paste" => {
                if self.capture
                    && let Some(c) = self.clipboard()
                    && let Ok(s) = c.get_text()
                    && s.len() <= 65536
                {
                    self.input(&s, true)?
                }
            }
            _ if cmd.starts_with("project") && digit() < 8 => self.enter(digit()),
            _ if cmd.starts_with("tab") && digit() < 3 => self.focus(digit()),
            _ if cmd.starts_with("group") && digit() < 3 => {
                self.groups[digit()] = !self.groups[digit()]
            }
            _ => {}
        }
        Ok(())
    }
    fn find(&mut self) {
        let k = self.key();
        if let Some(p) = self.panes.get_mut(&k)
            && let Some(q) = &self.search
        {
            p.find(q)
        }
        self.chrome = None
    }
    fn input(&mut self, s: &str, paste: bool) -> Result<()> {
        let k = self.key();
        if self.capture && self.menu.is_none() && !self.copy && self.project != 2 {
            let Some(p) = self.panes.get_mut(&k) else {
                return Ok(());
            };
            p.live();
            self.broker.input(&p.source, s, paste)?
        }
        Ok(())
    }
    fn scroll(&mut self, n: isize) -> Result<()> {
        let k = self.key();
        if let Some(p) = self.panes.get_mut(&k) {
            p.scroll(&mut self.broker, n)?
        }
        Ok(())
    }
    fn sync(&mut self, l: &Layout) -> Result<()> {
        let project = self.project;
        for (&(j, i), p) in &mut self.panes {
            if j != project || !l.panes.iter().any(|(t, _)| i == *t) {
                p.watch = None;
                p.cache_clear()
            }
        }
        if project != 2 {
            for &(i, r) in &l.panes {
                let grid = ((r.width / CW).clamp(2, 512), (r.height / CH).clamp(1, 192));
                let slot = self.panes.entry((project, i));
                let pane = match slot {
                    std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                    std::collections::hash_map::Entry::Vacant(e) => e.insert(Pane::new(
                        self.broker.open(PROJECTS[project], TABS[i], grid)?,
                    )),
                };
                pane.attach(&mut self.broker, grid)?;
            }
        }
        Ok(())
    }
    fn poll(&mut self) -> Result<bool> {
        let mut dirty = false;
        for p in self.panes.values_mut() {
            if let Some(w) = &mut p.watch {
                dirty |= w.poll()?
            }
        }
        Ok(dirty)
    }
    fn draw(&mut self, w: u16, h: u16, out: &mut [u32]) -> Result<()> {
        let l = Layout::new(self, w, h);
        if self
            .chrome
            .as_ref()
            .is_none_or(|c| c.hits.width != w || c.hits.height != h)
        {
            self.sync(&l)?;
            self.chrome = Some(chrome::paint(
                self,
                &l,
                &mut self.chrome_paint.borrow_mut(),
            )?);
        }
        let c = self.chrome.as_ref().unwrap();
        out.copy_from_slice(&c.pixels);
        let tab = self.current().tab;
        let pos = self.slide.as_ref().map_or(tab as f32, Slide::value);
        if (pos - tab as f32).abs() < 0.001 {
            self.slide = None
        }
        let x = l.tab_x(0) + (pos * l.tab_w as f32).round() as u16;
        for y in l.tab_y + 42..l.tab_y + 44 {
            let start = y as usize * w as usize + x as usize;
            out[start..start + l.tab_w as usize]
                .fill(u32::from_str_radix(&chrome::TAB[tab][1..], 16)?);
        }
        for &(i, r) in &l.panes {
            if let Some(p) = self.panes.get_mut(&(self.project, i)) {
                p.draw(
                    &mut self.paint,
                    out,
                    w as usize,
                    r,
                    i == tab && self.capture && self.menu.is_none(),
                )?
            }
        }
        if let Some((r, img)) = &c.overlay {
            terminal::blit(out, w as usize, img, r.x, r.y)
        }
        Ok(())
    }
}
fn main() -> Result<()> {
    window::run()
}
#[cfg(test)]
mod tests;
