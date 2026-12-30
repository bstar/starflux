//! Native viewer. Only an explicit fixture run may create disposable PTYs.
mod browser;
mod catalog;
mod frame;
mod hover;
mod presenter;
mod production_input;
mod production_paint;
mod sidebar;
use catalog::Catalog;
mod broker;
mod chrome;
mod terminal;
mod window;
use anyhow::Result;
use broker::{Broker, CH, CW};
use chrome::{Chrome, Layout};
use starcore::terminal_graphics::renderer::{Backend, SceneRenderer, SurfaceOverlayRenderer};
use std::{collections::HashMap, time::Instant};
use terminal::Pane;
#[derive(Clone, Copy, PartialEq, Debug)]
struct Project {
    tab: usize,
    peer: usize,
    split: bool,
}
#[derive(Clone, Copy)]
enum Menu {
    Projects,
    Sessions,
    Tabs,
    Help,
}
impl Menu {
    fn title(self) -> &'static str {
        match self {
            Self::Projects => "Switch project",
            Self::Sessions => "Switch session",
            Self::Tabs => "Switch terminal",
            Self::Help => "Keyboard shortcuts",
        }
    }
    fn entries(self, a: &App) -> Vec<(String, String)> {
        match self {
            Self::Projects => {
                let mut v = vec![(
                    format!("Sessions   ·   {}", a.catalog.session_name),
                    "sessions".into(),
                )];
                for g in &a.catalog.groups {
                    v.extend(g.items.iter().map(|&i| {
                        (
                            format!("{}    ·    {}", a.catalog.projects[i].name, g.name),
                            format!("project{i}"),
                        )
                    }));
                }
                return v;
            }
            Self::Sessions => {
                return a
                    .catalog
                    .sessions
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        (
                            format!("{}    ·    {} projects", s.name, s.count),
                            format!("session{i}"),
                        )
                    })
                    .collect();
            }
            Self::Tabs => {
                return a
                    .item()
                    .tabs
                    .iter()
                    .enumerate()
                    .map(|(i, t)| (t.label.clone(), format!("tab{i}")))
                    .collect();
            }
            Self::Help => vec![
                ("F6     Capture / release", "capture"),
                ("Ctrl+B   s     Switch session", "sessions"),
                ("Ctrl+B   t     Switch terminal", "tabs"),
                ("F5     Refresh workspace", "refresh"),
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
    projects: Vec<Project>,
    groups: Vec<bool>,
    live: bool,
    catalog: Catalog,
    sidebar_scroll: usize,
    notice: Option<String>,
    remembered: HashMap<String, (String, usize)>,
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
    chrome_paint: std::cell::RefCell<SceneRenderer>,
}
impl App {
    fn clipboard(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        self.clipboard.as_mut()
    }
    #[cfg(test)]
    fn new() -> Result<Self> {
        Self::start(Catalog::fixture(), false)
    }
    fn start(catalog: Catalog, live: bool) -> Result<Self> {
        let mut app = Self {
            compact: false,
            project: catalog.active,
            groups: catalog.groups.iter().map(|g| g.expanded).collect(),
            projects: Self::views(&catalog),
            catalog,
            live,
            sidebar_scroll: 0,
            notice: None,
            remembered: HashMap::new(),
            search: None,
            capture: true,
            clipboard: None,
            copy: false,
            prefix: false,
            menu: None,
            choice: 0,
            panes: HashMap::new(),
            broker: if live {
                Broker::live()?
            } else {
                Broker::new()?
            },
            reduced: std::env::args().any(|arg| arg == "--reduced-motion")
                || std::env::var_os("STARFLUX_REDUCED_MOTION").is_some(),
            slide: None,
            chrome: None,
            chrome_paint: std::cell::RefCell::new(SceneRenderer::new(Backend::Cpu)?),
            paint: SurfaceOverlayRenderer::new("DejaVu Sans Mono"),
        };
        app.enter(app.project);
        Ok(app)
    }
    fn views(catalog: &Catalog) -> Vec<Project> {
        catalog
            .projects
            .iter()
            .map(|p| Project {
                tab: p.active,
                peer: usize::from(p.active == 0 && p.tabs.len() > 1),
                split: false,
            })
            .collect()
    }
    fn item(&self) -> &catalog::Item {
        &self.catalog.projects[self.project]
    }
    fn available(&self) -> bool {
        if self.live {
            self.item().tabs[self.current().tab].source.is_some()
        } else {
            self.item().status.is_empty()
        }
    }
    fn switch_session(&mut self, index: usize) {
        if !self.live {
            return;
        }
        let id = &self.catalog.sessions[index].id;
        let next = match Catalog::load(Some(id)) {
            Ok(c) => c,
            Err(e) => {
                self.notice = Some(e.to_string());
                return;
            }
        };
        self.remembered.insert(
            self.catalog.sessions[self.catalog.selected].id.clone(),
            (
                self.item().id.clone(),
                self.item().tabs[self.current().tab].slot,
            ),
        );
        let active = self
            .remembered
            .get(id)
            .and_then(|(key, _)| next.projects.iter().position(|p| &p.id == key))
            .unwrap_or(next.active);
        self.panes.clear();
        self.groups = next.groups.iter().map(|g| g.expanded).collect();
        self.projects = Self::views(&next);
        if let Some((key, slot)) = self.remembered.get(id)
            && next.projects[active].id == *key
            && let Some(tab) = next.projects[active]
                .tabs
                .iter()
                .position(|t| t.slot == *slot)
        {
            self.projects[active].tab = tab;
            self.projects[active].peer =
                usize::from(tab == 0 && next.projects[active].tabs.len() > 1);
        }
        self.catalog = next;
        self.sidebar_scroll = 0;
        self.enter(active);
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
        self.search = None;
        self.copy = false;
        self.notice = None;
        self.capture = self.available();
        self.chrome = None
    }
    fn enter(&mut self, j: usize) {
        self.project = j;
        self.capture = self.available();
        self.search = None;
        self.notice = None;
        let mut row = 0;
        for (g, open) in self.catalog.groups.iter().zip(&mut self.groups) {
            if let Some(at) = g.items.iter().position(|&i| i == j) {
                *open = true;
                let selected = row + at + 1;
                if selected < self.sidebar_scroll || selected > self.sidebar_scroll + 10 {
                    self.sidebar_scroll = selected.saturating_sub(4)
                }
                break;
            }
            row += 1 + if *open { g.items.len() } else { 0 };
        }
        self.copy = false;
        self.slide = None;
    }
    fn action(&mut self, cmd: &str) -> Result<()> {
        self.chrome = None;
        self.menu = None;
        self.choice = 0;
        self.prefix = false;
        let tab = self.current().tab;
        let count = self.item().tabs.len();
        let parse = |prefix: &str, limit: usize| {
            cmd.strip_prefix(prefix)
                .and_then(|s| s.parse::<usize>().ok())
                .filter(|i| *i < limit)
        };
        match cmd {
            "layout" => {
                self.compact = !self.compact;
                self.slide = None
            }
            "projects" => {
                self.menu = Some(Menu::Projects);
                self.choice = Menu::Projects
                    .entries(self)
                    .iter()
                    .position(|(_, cmd)| *cmd == format!("project{}", self.project))
                    .unwrap_or_default()
            }
            "help" => self.menu = Some(Menu::Help),
            "sessions" => {
                self.menu = Some(Menu::Sessions);
                self.choice = self.catalog.selected;
            }
            "tabs" => {
                self.menu = Some(Menu::Tabs);
                self.choice = tab;
            }
            "refresh" => self.switch_session(self.catalog.selected),
            "split" if count < 2 => self.notice = Some("This project has one terminal".into()),
            "split" => self.projects[self.project].split = !self.current().split,
            "next" => self.focus((tab + 1) % count),
            "prev" => self.focus((tab + count - 1) % count),
            "cycle" => {
                if self.current().split {
                    self.focus(self.current().peer)
                } else {
                    self.focus((tab + 1) % count)
                }
            }
            "release" => {
                self.capture = false;
                self.copy = false
            }
            "capture" => {
                self.capture = !self.capture && self.available();
                if self.capture {
                    self.notice = None;
                }
                self.copy = false
            }
            "search" => {
                if self.available() {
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
                self.capture = self.available();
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
            _ => {
                if let Some(i) = parse("session", self.catalog.sessions.len()) {
                    self.switch_session(i)
                } else if let Some(i) = parse("project", self.projects.len()) {
                    self.enter(i)
                } else if let Some(i) = parse("zoom", count) {
                    self.focus(i);
                    self.projects[self.project].split = false;
                } else if let Some(i) = parse("tab", count) {
                    self.focus(i)
                } else if let Some(i) = parse("group", self.groups.len()) {
                    self.groups[i] = !self.groups[i];
                    self.clamp_sidebar();
                }
            }
        }
        Ok(())
    }
    fn clamp_sidebar(&mut self) {
        let rows: usize = if self.compact {
            self.projects.len()
        } else {
            self.catalog
                .groups
                .iter()
                .zip(&self.groups)
                .map(|(g, &open)| 1 + if open { g.items.len() } else { 0 })
                .sum()
        };
        self.sidebar_scroll = self.sidebar_scroll.min(rows.saturating_sub(1));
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
        if self.capture && self.menu.is_none() && !self.copy && self.available() {
            let Some(p) = self.panes.get_mut(&k) else {
                return Ok(());
            };
            if self.live && !p.watch.as_ref().is_some_and(|w| w.ready_for_input()) {
                return Ok(());
            }
            p.live();
            if let Err(e) = self.broker.input(&p.source, s, paste) {
                self.capture = false;
                self.notice = Some(format!("Input unavailable · {e}"));
                self.chrome = None;
            }
        }
        Ok(())
    }
    fn scroll(&mut self, n: isize) -> Result<()> {
        let k = self.key();
        if let Some(p) = self.panes.get_mut(&k)
            && let Err(e) = p.scroll(&mut self.broker, n)
        {
            if !self.live {
                return Err(e);
            }
            self.notice = Some(format!("History unavailable · {e}"));
            self.chrome = None;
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
        for &(i, r) in &l.panes {
            let grid = ((r.width / CW).clamp(2, 512), (r.height / CH).clamp(1, 192));
            let item = &self.catalog.projects[project];
            let tab = &item.tabs[i];
            let pane = match self.panes.entry((project, i)) {
                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    let source = if self.live {
                        let Some(src) = &tab.source else {
                            if i == self.projects[project].tab {
                                self.capture = false;
                                self.notice =
                                    Some("No attached local terminal · F5 to refresh".into());
                            }
                            continue;
                        };
                        src.clone()
                    } else if item.status.is_empty() {
                        self.broker.open(&item.name, &tab.label, grid)?
                    } else {
                        continue;
                    };
                    e.insert(Pane::new(source))
                }
            };
            if let Err(e) = pane.attach(&mut self.broker, grid) {
                if !self.live {
                    return Err(e);
                }
                if i == self.projects[project].tab {
                    self.capture = false;
                    self.notice = Some(format!("Unavailable · {e}"));
                }
            }
        }
        Ok(())
    }
    fn poll(&mut self) -> Result<bool> {
        let mut dirty = false;
        let selected = self.key();
        for (key, p) in &mut self.panes {
            if p.watch.is_none() {
                continue;
            }
            match p.poll() {
                Ok(d) => {
                    dirty |= d;
                    if d && self.live
                        && let Some(agent) = p.watch.as_ref().and_then(|w| w.agent_label())
                    {
                        let tab = &mut self.catalog.projects[key.0].tabs[key.1];
                        if tab
                            .label
                            .strip_prefix("Terminal ")
                            .is_some_and(|s| s.parse::<usize>().is_ok())
                        {
                            tab.label = agent.into();
                            self.chrome = None;
                            self.slide = None;
                        }
                    }
                }
                Err(e) if !self.live => return Err(e),
                Err(e) => {
                    eprintln!("STAR/FLUX viewer: {e}");
                    if *key == selected && p.watch.as_ref().is_some_and(|w| !w.is_closed()) {
                        self.notice = Some("History unavailable · return to live output".into());
                        self.chrome = None;
                    }
                    dirty = true
                }
            }
            if self.live
                && selected == *key
                && p.watch.as_ref().is_none_or(|w| w.is_closed())
                && self.capture
            {
                self.capture = false;
                self.notice = Some("Terminal disconnected · F5 to reconnect".into());
                self.chrome = None;
                dirty = true;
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
        chrome::underline(self, &l, out, pos);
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
            // Composite the review design's #080a0db0 scrim over both the
            // application chrome and the live grid, before painting the menu.
            for pixel in out.iter_mut() {
                let mix = |shift: u32, tint: u32| {
                    ((((*pixel >> shift) & 255) * 79 + tint * 176 + 127) / 255) << shift
                };
                *pixel = mix(16, 8) | mix(8, 10) | mix(0, 13);
            }
            terminal::blit(out, w as usize, img, r.x, r.y)
        }
        Ok(())
    }
}
fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let mut peer = None;
    let mut fixture = false;
    let mut dock = false;
    let mut session = None;
    let mut project = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--peer" => {
                peer = Some(
                    args.next()
                        .ok_or_else(|| anyhow::anyhow!("Missing endpoint"))?,
                )
            }
            "--fixture" => fixture = true,
            "--dock" => dock = true,
            "--session" => {
                session = Some(
                    args.next()
                        .ok_or_else(|| anyhow::anyhow!("Missing session id"))?,
                )
            }
            "--project" => {
                project = Some(
                    args.next()
                        .ok_or_else(|| anyhow::anyhow!("Missing project id"))?,
                )
            }
            "--reduced-motion" => {}
            "--help" | "-h" => {
                println!(
                    "Usage: starflux-native [--peer ENDPOINT --session WORKSPACE | --session ID] [--project ID] [--reduced-motion] [--dock | --fixture]"
                );
                return Ok(());
            }
            _ => anyhow::bail!("Unknown option: {arg}"),
        }
    }
    anyhow::ensure!(!(fixture && dock), "--dock requires a live workspace");
    if let Some(id) = peer {
        anyhow::ensure!(
            !fixture
                && !dock
                && project.is_none()
                && id.len() == 64
                && id
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
            "Choose one STAR/PORT endpoint"
        );
        let expected = session
            .ok_or_else(|| anyhow::anyhow!("Specify the shared workspace with --session"))?;
        anyhow::ensure!(
            !expected.is_empty()
                && expected.len() <= 32
                && expected
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b)),
            "Invalid shared workspace"
        );
        return presenter::run(&expected, &expected, None, false, Some(&id));
    }
    let mut catalog = if fixture {
        Catalog::fixture()
    } else {
        Catalog::load(session.as_deref())?
    };
    if let Some(id) = project {
        catalog.active = catalog
            .projects
            .iter()
            .position(|p| p.id == id || p.name == id)
            .ok_or_else(|| anyhow::anyhow!("Unknown project {id}"))?;
    }
    if fixture {
        return window::run(App::start(catalog, false)?);
    }
    presenter::run(
        &catalog.workspace,
        &catalog.projects[catalog.active].id,
        catalog.size,
        dock,
        None,
    )
}
#[cfg(test)]
mod tests;
