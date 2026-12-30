//! One selection, page model and set of actions for pixels and cells.
pub mod dashboard;
mod filing;
pub mod reader;
use super::*;
use dispatch::{Launch, ids};
use unicode_width::UnicodeWidthChar;

pub(crate) fn quantity(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

#[derive(Clone)]
pub enum Mode {
    Documents(Box<reader::Desk>),
    Tasks,
    Goals,
    Files(Vec<String>),
    Import(Box<Plan>),
    Chats(Id, Vec<Assignment>),
    Edit(Option<Id>),
    Launch(Launch),
    Remove(Id),
}

impl Mode {
    pub fn title(&self) -> &'static str {
        match self {
            Self::Documents(d) => d.title(),
            Self::Tasks => "Tasks",
            Self::Goals => "Goals",
            Self::Files(_) => "Import checklist",
            Self::Import(_) => "Review import",
            Self::Chats(..) => "Task chats",
            Self::Launch(_) => "Review assignment",
            Self::Edit(None) => "New task",
            Self::Edit(Some(_)) => "Edit task",
            Self::Remove(_) => "Remove task?",
        }
    }
}

#[derive(Clone)]
pub struct Board {
    pub folder: String,
    pub name: String,
    pub plan: Plan,
    pub mode: Mode,
    pub goal: Option<String>,
    pub filter: usize,
    pub query: String,
    pub searching: bool,
    pub selected: Option<Id>,
    pub marked: BTreeSet<Id>,
    pub cursor: usize,
    pub offset: usize,
    pub expanded: bool,
    pub actions_page: usize,
    pub notice: String,
}

#[derive(Clone, Copy, Serialize)]
pub struct Layout {
    pub cells: bool,
    pub width: u16,
    pub height: u16,
    pub top: u16,
    pub bottom: u16,
    pub step: u16,
    pub split: u16,
    pub capacity: usize,
    pub lines: usize,
    pub columns: usize,
}

impl Layout {
    pub fn new(width: u16, height: u16, cells: bool, expanded: bool) -> Self {
        // In cells these are the dimensions *inside* the dialog frame.
        let (width, height, top, bottom, step, split, line, char_width, pad) = if cells {
            let w = width.saturating_sub(6).min(142);
            let h = height.saturating_sub(4).min(48);
            (
                w,
                h,
                if h < 12 { 2 } else { 4 },
                if h < 12 { 2 } else { 4 },
                if h < 20 { 1 } else { 2 },
                if w >= 91 { w * 54 / 100 } else { w },
                1,
                1,
                4,
            )
        } else {
            let w = width
                .saturating_sub(if width < 600 { 12 } else { 40 })
                .min(1200);
            let h = height
                .saturating_sub(if height < 400 { 12 } else { 40 })
                .min(820);
            (
                w,
                h,
                if h < 400 { 78 } else { 116 },
                if h < 400 { 68 } else { 98 },
                if h < 400 { 36 } else { 58 },
                if w >= 780 { w * 54 / 100 } else { w },
                21,
                8,
                40,
            )
        };
        let split = if expanded { 0 } else { split };
        let body = height.saturating_sub(top + bottom);
        let detail_width = width.saturating_sub(split);
        let pad = if !cells && expanded {
            if width < 660 { 48 } else { 68 }
        } else {
            pad
        };
        Self {
            cells,
            width,
            height,
            top,
            bottom,
            step,
            split,
            capacity: usize::from((body / step).max(1)),
            lines: usize::from(
                (body / line)
                    .saturating_sub(if cells { 0 } else { 1 })
                    .max(1),
            ),
            columns: usize::from((detail_width.saturating_sub(pad) / char_width).max(8)),
        }
    }

    pub fn narrow(&self) -> bool {
        self.width < if self.cells { 91 } else { 780 }
    }

    fn content(&self) -> u16 {
        let margin = if self.cells {
            1
        } else if self.width < 660 {
            20
        } else {
            40
        };
        self.width.saturating_sub(margin)
    }

    fn input_width(&self, label: &str) -> usize {
        let columns = if self.cells {
            self.content()
        } else {
            self.content().saturating_sub(16) / 8
        };
        usize::from(columns).saturating_sub(label.len() + 2).max(4)
    }
}

/// Preserve an unambiguous label when there is too little room for counts.
pub fn filter_label(view: &View, index: usize, count: usize, columns: usize) -> String {
    let full = if view.dashboard.is_some() {
        dashboard::TABS[index]
    } else if view.organizing {
        organizer::FILTERS[index]
    } else if index == 0 {
        "All"
    } else {
        Status::ALL[index - 1].name()
    };
    let short = if view.dashboard.is_some() {
        ["Map", "Work", "Gaps", "Next", "Team", "Cov"][index]
    } else if view.organizing {
        ["All", "Rev", "Sav", "File", "Arch"][index]
    } else {
        ["All", "Rdy", "Act", "Rev", "Blk", "Fin"][index]
    };
    let counted = format!("{full} {count}");
    if counted.len() <= columns {
        counted
    } else if full.len() <= columns {
        full.into()
    } else {
        short.into()
    }
}

#[derive(Default, Serialize)]
pub struct Row {
    pub id: Option<Id>,
    pub title: String,
    pub meta: String,
    pub status: Option<Status>,
    pub priority: Option<u8>,
    pub checked: Option<bool>,
    pub progress: Option<(usize, usize)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proposal: Option<usize>,
}

impl Row {
    fn for_task(t: &Task, rank: &Rank) -> Self {
        Row {
            id: Some(t.id),
            title: t.title.clone(),
            meta: format!("#{}  ·  {}  /  {}", t.id, t.scope(), t.goal),
            status: Some(rank.status),
            priority: Some(rank.priority),
            ..Row::default()
        }
    }
}

#[derive(Clone, Copy, Serialize)]
pub enum Tone {
    Title,
    Normal,
    Muted,
    Accent,
    Warning,
    Success,
}

#[derive(Serialize)]
pub struct Line {
    pub text: String,
    pub tone: Tone,
    pub continued: bool,
    pub action: Option<String>,
}

#[derive(Serialize)]
pub struct Button {
    pub label: String,
    pub action: String,
}

impl Button {
    pub fn confirms(&self) -> bool {
        self.action == "confirm" || self.action.starts_with("web-confirm:")
    }

    pub fn width(&self, cells: bool) -> u16 {
        let n = unicode_width::UnicodeWidthStr::width(self.label.as_str()) as u16;
        if cells { n + 2 } else { (24 + n * 8).max(48) }
    }

    fn switch_provider(current: crate::categories::ChatKind) -> Self {
        let next = if current == crate::categories::ChatKind::Codex {
            "Use Claude"
        } else {
            "Use Codex"
        };
        Self::new(next, "provider")
    }

    fn new(label: impl Into<String>, action: &str) -> Self {
        Self {
            label: label.into(),
            action: action.into(),
        }
    }
}

#[derive(Serialize)]
pub struct View {
    pub heading: Option<String>,
    pub welcome: bool,
    pub organizing: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dashboard: Option<dashboard::Summary>,
    pub title: &'static str,
    pub folder: String,
    pub progress: (usize, usize),
    pub filter: usize,
    pub filtered: bool,
    pub counts: Vec<usize>,
    pub layout: Layout,
    pub rows: Vec<Row>,
    pub selected: usize,
    pub start: usize,
    pub total: usize,
    pub detail: Vec<Line>,
    pub offset: usize,
    pub length: usize,
    pub tools: Vec<Button>,
    pub buttons: Vec<Button>,
    pub subtitle: String,
    pub hint: String,
    pub input: Option<String>,
    pub message: String,
    pub error: bool,
    pub empty: String,
    pub expanded: bool,
}

impl View {
    pub fn row(&self) -> Option<&Row> {
        self.rows.get(self.selected.saturating_sub(self.start))
    }

    fn line(&mut self, tone: Tone, text: impl Into<String>) {
        self.append(tone, text.into(), None)
    }

    fn link(&mut self, text: String, action: String) {
        self.append(Tone::Accent, text, Some(action))
    }

    fn append(&mut self, tone: Tone, text: String, action: Option<String>) {
        if self.layout.split == self.layout.width {
            return;
        }
        let columns = if !self.layout.cells && matches!(tone, Tone::Title) {
            self.layout.columns * 4 / 5
        } else {
            self.layout.columns
        };
        let mut current = String::new();
        let mut width = 0;
        for word in text.split_whitespace() {
            let len = unicode_width::UnicodeWidthStr::width(word);
            if width > 0 && width + 1 + len > columns {
                self.detail.push(Line {
                    text: std::mem::take(&mut current),
                    tone,
                    continued: true,
                    action: action.clone(),
                });
                width = 0;
            }
            if width > 0 {
                current.push(' ');
                width += 1;
            }
            for c in word.chars() {
                let advance = c.width().unwrap_or(0);
                if width + advance > columns {
                    self.detail.push(Line {
                        text: std::mem::take(&mut current),
                        tone,
                        continued: true,
                        action: action.clone(),
                    });
                    width = 0;
                }
                width += advance;
                current.push(c);
            }
        }
        self.detail.push(Line {
            text: current,
            continued: false,
            tone,
            action,
        });
    }

    fn task(
        &mut self,
        task: &Task,
        plan: &Plan,
        ranks: &Ranks,
        state: &ProjectState,
        health: &impl Fn(&Assignment) -> String,
        interactive: bool,
    ) {
        let id = task.id;
        let rank = &ranks[&id];
        self.line(
            Tone::Accent,
            format!(
                "#{id}   ·   P{}   ·   {}",
                task.priority,
                rank.status.name()
            ),
        );
        self.line(Tone::Title, &task.title);
        self.line(Tone::Muted, format!("{}  /  {}", task.scope(), task.goal));
        if rank.priority < task.priority {
            self.line(
                Tone::Warning,
                format!("Scheduled as P{} for higher-priority work", rank.priority),
            );
        }
        if !task.hold.is_empty() {
            self.line(Tone::Warning, format!("On hold · {}", task.hold));
        }
        if !rank.waiting.is_empty() {
            self.line(Tone::Warning, format!("Waiting for {}", ids(&rank.waiting)));
        }
        for chat in &task.sessions {
            if chat.current(state) {
                let summary = format!(
                    "› {} · {}",
                    state
                        .terminal_labels
                        .get(&chat.pane)
                        .map_or(chat.provider.as_str(), String::as_str),
                    health(chat)
                );
                if interactive {
                    self.link(summary, format!("open:{}", chat.epoch));
                } else {
                    self.line(Tone::Muted, summary);
                }
            } else {
                self.line(
                    Tone::Muted,
                    format!("{} · chat {} ended", chat.provider, chat.pane + 1),
                );
            }
            if let Some((kind, note)) = &chat.report {
                let tone = match kind {
                    Progress::Working => Tone::Normal,
                    Progress::Blocked => Tone::Warning,
                    Progress::Review => Tone::Success,
                };
                self.line(tone, format!("{kind:?} · {note}"));
            }
        }
        if !task.brief.is_empty() {
            self.line(Tone::Normal, "");
            self.line(Tone::Normal, &task.brief);
        }
        for (label, related) in [("Requires", &task.needs), ("Needed by", &rank.unlocks)] {
            if !related.is_empty() {
                self.line(Tone::Muted, label);
            }
            for &n in related {
                if let Ok(other) = plan.task(n) {
                    let status = ranks[&n].status.name();
                    let text = format!("› #{n} · {} · {status}", other.title);
                    if interactive || self.dashboard.is_some() {
                        let action = if !interactive
                            && task.plan.as_ref().is_some_and(|src| {
                                other.plan.as_ref().is_some_and(|link| src.id == link.id)
                            }) {
                            "related"
                        } else {
                            "jump"
                        };
                        self.link(text, format!("{action}:{n}"));
                    } else {
                        self.line(Tone::Muted, text);
                    }
                }
            }
        }
        if let Some(origin) = &task.source {
            self.line(
                Tone::Muted,
                format!("{} · line {}", origin.file, origin.line),
            );
        }
    }

    // Both renderers use one row of actions. Move overflowing header
    // controls into it and page instead of silently dropping hit targets.
    fn fit_actions(&mut self, page: usize) {
        let width = self.layout.content();
        let cells = self.layout.cells;
        let gap = if cells { 1 } else { 8 };
        if cells && width < 28 {
            for button in self.tools.iter_mut().chain(&mut self.buttons) {
                if button.width(true) + 7 > width {
                    let label = match button.action.as_str() {
                        "agent" => "Use agent",
                        "revise" => "Revise",
                        "discard" => "Discard",
                        "keep-files" => "Keep files",
                        "update" => "Update",
                        "reviewed" => "Current",
                        "flag" => "Flag",
                        "source" => "Source",
                        _ => continue,
                    };
                    button.label = label.into();
                }
            }
        }
        let mut room = width.saturating_sub(if cells { 11 } else { 180 });
        let mut keep = self.tools.len();
        for button in self.tools.iter().rev() {
            if room < button.width(cells) {
                break;
            }
            room = room.saturating_sub(button.width(cells) + gap);
            keep -= 1;
        }
        for tool in self.tools.drain(..keep) {
            if !self.buttons.iter().any(|b| b.action == tool.action) {
                self.buttons.push(tool);
            }
        }
        if self
            .buttons
            .iter()
            .map(|b| b.width(cells) + gap)
            .sum::<u16>()
            <= width + gap
        {
            return;
        }
        let more = Button::new("More", "actions");
        let mut pages: Vec<Vec<Button>> = vec![vec![]];
        let mut space = width.saturating_sub(more.width(cells));
        for button in std::mem::take(&mut self.buttons) {
            let n = button.width(cells) + gap;
            if n > space && !pages.last().unwrap().is_empty() {
                pages.push(vec![]);
                space = width.saturating_sub(more.width(cells));
            }
            space = space.saturating_sub(n);
            pages.last_mut().unwrap().push(button);
        }
        self.buttons = pages.swap_remove(page % pages.len());
        self.buttons.push(more);
    }

    /// A document can contain thousands of sections. Its reader and
    /// coverage tab only materialize the page containing the selection.
    fn window(&mut self, count: usize) -> std::ops::Range<usize> {
        self.total = count;
        self.selected = self.selected.min(count.saturating_sub(1));
        self.start = self.selected / self.layout.capacity * self.layout.capacity;
        self.start..(self.start + self.layout.capacity).min(count)
    }

    fn finish(&mut self, board: &Board) {
        self.fit_actions(board.actions_page);
        if self.total == 0 {
            let visible = self.window(self.rows.len());
            self.rows = std::mem::take(&mut self.rows)
                .into_iter()
                .skip(visible.start)
                .take(visible.len())
                .collect();
        }
        self.length = self.detail.len();
        self.offset = board
            .offset
            .min(self.length.saturating_sub(self.layout.lines));
        self.detail = std::mem::take(&mut self.detail)
            .into_iter()
            .skip(self.offset)
            .take(self.layout.lines)
            .collect();
    }
}

impl Board {
    pub fn layout(&self, width: u16, height: u16, cells: bool) -> Layout {
        let expanded = self.expanded || matches!(&self.mode, Mode::Documents(d) if d.full_width());
        let mut layout = Layout::new(width, height, cells, expanded);
        if !expanded
            && !layout.narrow()
            && let Mode::Documents(desk) = &self.mode
        {
            let percent = match desk.page {
                reader::Page::Read(_) => 32,
                reader::Page::Library => 40,
                _ => 54,
            };
            let split = layout.width * percent / 100;
            layout.columns +=
                usize::from(layout.split.saturating_sub(split) / if cells { 1 } else { 8 });
            layout.split = split;
        }
        if !cells
            && width >= 820
            && height >= 540
            && matches!(&self.mode,Mode::Documents(d) if matches!(d.page,reader::Page::Dashboard(_)))
        {
            let h = usize::from(height);
            let chrome = if h >= 900 {
                390
            } else if h >= 700 {
                345
            } else {
                259
            };
            layout.capacity = layout.capacity.min(((h - chrome) / 53).max(2));
            layout.lines = layout.lines.min(((h - chrome - 55) / 35).max(4));
        }
        layout
    }

    pub fn new(config: &Config, selected: Option<Id>, tasks: bool) -> Result<Self> {
        Ok(Self {
            folder: config.workspace.clone(),
            name: config
                .label
                .clone()
                .unwrap_or_else(|| config.workspace.clone()),
            plan: if tasks {
                Plan::load(config)?
            } else {
                Plan::default()
            },
            mode: if tasks {
                Mode::Tasks
            } else {
                Mode::Documents(Box::new(reader::Desk::new(documents::Library::load(
                    config,
                )?)))
            },
            goal: None,
            filter: 0,
            query: String::new(),
            searching: false,
            selected,
            marked: BTreeSet::new(),
            cursor: 0,
            offset: 0,
            expanded: false,
            actions_page: 0,
            notice: String::new(),
        })
    }

    fn matches(&self, task: &Task, needle: &str) -> bool {
        self.goal.as_ref().is_none_or(|g| *g == task.goal)
            && (needle.is_empty()
                || format!(
                    "#{} {} {} {} {} {}",
                    task.id, task.title, task.goal, task.project, task.brief, task.hold
                )
                .to_lowercase()
                .contains(needle))
    }

    pub fn filtered(&self, ranks: &Ranks, query: &str) -> Vec<&Task> {
        let needle = query.trim().to_lowercase();
        self.plan
            .sorted(ranks)
            .into_iter()
            .filter(|t| {
                self.matches(t, &needle)
                    && (self.filter == 0 || Status::ALL[self.filter - 1] == ranks[&t.id].status)
            })
            .collect()
    }

    pub fn chats(&self, id: Id, state: &ProjectState) -> Result<Vec<Assignment>> {
        let mut chats = self.plan.task(id)?.sessions.clone();
        for &pane in &state.terminals {
            if let Some(epoch) = state.terminal_epochs.get(&pane)
                && !state.terminal_plugins.contains_key(&pane)
                && !self
                    .plan
                    .tasks
                    .iter()
                    .flat_map(|t| &t.sessions)
                    .any(|s| s.epoch == *epoch)
            {
                chats.push(Assignment {
                    pane,
                    epoch: epoch.clone(),
                    provider: "Linked".into(),
                    focus: String::new(),
                    report: None,
                });
            }
        }
        Ok(chats)
    }

    pub fn view(
        &self,
        state: &ProjectState,
        layout: Layout,
        field: (&str, usize),
        error: &str,
        health: impl Fn(&Assignment) -> String,
    ) -> Result<View> {
        let b = Button::new;
        let count = self.plan.tasks.len();
        let done = self
            .plan
            .tasks
            .iter()
            .filter(|t| t.stage == Stage::Done)
            .count();
        let mut v = View {
            heading: None,
            welcome: false,
            organizing: false,
            dashboard: None,
            title: self.mode.title(),
            folder: self.name.clone(),
            progress: (done, count),
            filter: self.filter,
            filtered: self.filter != 0 || !self.query.is_empty() || self.goal.is_some(),
            counts: vec![],
            layout,
            rows: vec![],
            selected: self.cursor,
            start: 0,
            total: 0,
            detail: vec![],
            offset: 0,
            length: 0,
            tools: vec![b("Back", "back")],
            buttons: vec![],
            subtitle: String::new(),
            hint: "↑ ↓ select   ·   Enter choose   ·   Esc back".into(),
            input: None,
            message: if error.is_empty() {
                self.notice.clone()
            } else {
                error.into()
            },
            error: !error.is_empty(),
            empty: String::new(),
            expanded: self.expanded,
        };
        match &self.mode {
            Mode::Documents(desk) => match &desk.page {
                reader::Page::Dashboard(info) => info.draw(
                    &mut v,
                    desk.library.get(info.id)?,
                    &self.plan,
                    state,
                    &health,
                )?,
                reader::Page::Assign(request) => self.launch_view(&mut v, state, request, field)?,
                _ => desk.draw(&mut v, state, field, &health)?,
            },
            Mode::Tasks => self.queue_view(&mut v, state, field, &health)?,
            Mode::Goals => self.goals_view(&mut v, state)?,
            Mode::Files(files) => {
                v.subtitle = "Choose a Markdown checklist to preview".into();
                v.hint = "Enter preview   ·   Esc back".into();
                v.empty = "No checklists found in this folder or its projects".into();
                for file in files {
                    v.rows.push(Row {
                        title: file.clone(),
                        meta: "Markdown checklist".into(),
                        ..Row::default()
                    });
                }
                v.line(Tone::Title, "Import tasks from a checklist");
                v.line(Tone::Normal, "Choose TASKS.md, TODO.md, GOALS.md, ROADMAP.md or PLAN.md at the folder or project root. Headings become goals. Import checkboxes or a Gate, Deliverable and Evidence table.");
                v.line(
                    Tone::Muted,
                    "New tasks are added once. Your local edits and original files stay untouched.",
                );
                if !files.is_empty() {
                    v.buttons.push(b("Preview", "choose"));
                }
            }
            Mode::Import(plan) => {
                let added = plan.tasks.len() - count;
                let ranks = plan.ranks(state)?;
                v.subtitle = format!(
                    "{}  ·  Existing work stays unchanged",
                    quantity(added, "new task")
                );
                v.empty = "No new tasks to import".into();
                v.hint = "Enter details   ·   Ctrl+Enter import   ·   Esc cancel".into();
                for t in &plan.tasks[count..] {
                    v.rows.push(Row::for_task(t, &ranks[&t.id]));
                }
                if let Some(t) = plan.tasks.get(count + self.cursor) {
                    v.task(t, plan, &ranks, state, &health, false);
                }
                if added > 0 {
                    v.buttons
                        .push(Button::new(format!("Import {added}"), "confirm"));
                }
            }
            Mode::Chats(id, chats) => self.chats_view(&mut v, state, *id, chats, &health)?,
            Mode::Launch(request) => self.launch_view(&mut v, state, request, field)?,
            Mode::Remove(id) => {
                let task = self.plan.task(*id)?;
                v.subtitle = format!("Remove #{id} · {}?", task.title);
                v.line(Tone::Title, v.subtitle.clone());
                v.line(Tone::Normal,"This removes the task and its links from the queue. Chats and source files are kept.");
                v.hint = "Ctrl+Enter remove   ·   Esc cancel".into();
                v.buttons = vec![b("Cancel", "back"), b("Remove task", "confirm")];
            }
            Mode::Edit(_) => {}
        }
        if let Mode::Documents(desk) = &self.mode
            && desk.can_pair()
        {
            if let Some(code) = &desk.monitor.pairing {
                v.message = format!(
                    "Owner access to {} · Check {code} in your tab · Ctrl+Enter allow · Esc cancel",
                    v.folder
                );
                v.buttons = vec![b("Cancel", "web-cancel")];
                if desk.monitor.clipboard {
                    v.buttons.push(b("Paste code", "web-paste"));
                }
                v.buttons.push(Button::new(
                    format!("Allow {code}"),
                    &format!("web-confirm:{code}"),
                ));
                v.tools.clear();
                v.hint = "Esc cancel   ·   Ctrl+Enter allow the displayed code".into();
            } else {
                v.buttons.insert(0, b("Open in browser", "web-open"));
                v.buttons.insert(1, b("Pair browser", "web-pair"));
                let paste = if desk.monitor.clipboard {
                    v.buttons.insert(1, b("Paste code", "web-paste"));
                    "Ctrl+V paste code   ·   "
                } else {
                    ""
                };
                v.hint = format!("W browser   ·   {paste}K pair   ·   {}", v.hint);
                if let reader::Page::Dashboard(info) = &desk.page
                    && v.message.is_empty()
                    && let Some(status) = desk.monitor.status.get(&info.id)
                {
                    v.message = status.clone();
                }
            }
        }
        if layout.split == layout.width
            && !matches!(&self.mode, Mode::Documents(desk) if desk.monitor.pairing.is_some())
            && !v.rows.is_empty()
            && !self.expanded
            && !matches!(&self.mode, Mode::Documents(desk) if !matches!(desk.page,reader::Page::Read(_)|reader::Page::Dashboard(_)|reader::Page::Publish{..}|reader::Page::Assign(_)))
        {
            let pos = usize::from(v.buttons.first().is_some_and(|b| b.action == "launch"));
            v.buttons.insert(pos, b("Details", "details"));
        }
        v.finish(self);
        Ok(v)
    }

    fn queue_view(
        &self,
        v: &mut View,
        state: &ProjectState,
        field: (&str, usize),
        health: &impl Fn(&Assignment) -> String,
    ) -> Result<()> {
        let b = Button::new;
        let layout = v.layout;
        let count = self.plan.tasks.len();
        let ranks = self.plan.ranks(state)?;
        v.tools = vec![
            b("Plans", "plans"),
            b("Goals", "goals"),
            b("Search", "search"),
            b("Import", "import"),
            b("+ Task", "new"),
        ];
        v.hint = "↑ ↓ select   ·   Tab filter   ·   Space mark   ·   M suggest   ·   A assign   ·   Enter details".into();
        let query = if self.searching { field.0 } else { &self.query };
        if self.searching {
            v.input = Some(format!(
                "Search   {}",
                crate::responsive::edit_window(query, field.1, layout.input_width("Search"))
            ));
            v.hint = "Search tasks, projects or goals   ·   Enter apply   ·   Esc cancel".into();
        }
        let needle = query.trim().to_lowercase();
        v.counts = vec![0; 6];
        for t in self.plan.sorted(&ranks) {
            if !self.matches(t, &needle) {
                continue;
            }
            let rank = &ranks[&t.id];
            let filter = 1 + Status::ALL.iter().position(|s| *s == rank.status).unwrap();
            v.counts[0] += 1;
            v.counts[filter] += 1;
            if self.filter != 0 && self.filter != filter {
                continue;
            }
            let mut item = Row::for_task(t, rank);
            if rank.status == Status::Ready {
                item.checked = Some(self.marked.contains(&t.id));
            }
            let live = t.live(state).count();
            let detail = if !t.hold.is_empty() && t.stage != Stage::Done {
                t.hold.clone()
            } else if !rank.waiting.is_empty() && rank.status == Status::Blocked {
                format!("Needs {}", ids(&rank.waiting))
            } else if let Some((_, note)) = t
                .live(state)
                .filter_map(|s| s.report.as_ref())
                .find(|(kind, _)| *kind == Progress::Blocked && rank.status == Status::Blocked)
            {
                note.clone()
            } else if live > 0 {
                let states = t.live(state).map(health).collect::<Vec<_>>();
                format!(
                    "{live} chat{} · {}",
                    if live == 1 { "" } else { "s" },
                    states.join(" / ")
                )
            } else if rank.status == Status::Ready && !rank.unlocks.is_empty() {
                format!("Needed by {}", ids(&rank.unlocks))
            } else {
                String::new()
            };
            if !detail.is_empty() {
                item.meta = format!("#{}  ·  {detail}  ·  {}  /  {}", t.id, t.scope(), t.goal);
            }
            v.rows.push(item);
        }
        if let Some(goal) = &self.goal {
            v.subtitle = goal.clone();
            v.progress = self
                .plan
                .tasks
                .iter()
                .filter(|t| t.goal == *goal)
                .fold((0, 0), |(done, total), t| {
                    (done + usize::from(t.stage == Stage::Done), total + 1)
                });
        }
        if !needle.is_empty() && !self.searching {
            if !v.subtitle.is_empty() {
                v.subtitle.push_str("   /   ");
            }
            v.subtitle.push_str(&format!("“{query}”"));
        }
        if v.rows
            .first()
            .is_some_and(|r| r.status == Some(Status::Ready))
        {
            if self.marked.is_empty() {
                v.tools.insert(0, b("Suggest batch", "suggest"));
            }
            if v.subtitle.is_empty() && !self.searching {
                let t = &v.rows[0];
                v.subtitle = format!("Next up   #{} · {}", t.id.unwrap(), t.title);
            }
        }
        if v.filtered && (layout.cells || layout.content() <= 860) {
            v.tools.insert(0, b("Clear filters", "reset"));
        }
        v.selected = self
            .selected
            .and_then(|id| v.rows.iter().position(|r| r.id == Some(id)))
            .unwrap_or(0);
        if !self.marked.is_empty() {
            v.buttons.push(Button::new(
                format!("Assign {}…", self.marked.len()),
                "launch",
            ));
            v.buttons.push(b("Clear marks", "clear"));
        }
        if let Some(id) = v.rows.get(v.selected).and_then(|r| r.id) {
            let t = self.plan.task(id)?;
            let rank = &ranks[&id];
            v.task(t, &self.plan, &ranks, state, health, true);
            if self.marked.is_empty() {
                match rank.status {
                    Status::Ready => v.buttons.push(b("Start agent…", "launch")),
                    Status::Active | Status::Review => v.buttons.push(b("Add agent…", "launch")),
                    Status::Blocked if !rank.waiting.is_empty() => {
                        v.buttons.push(b("Show blocker", "blocker"))
                    }
                    _ => {}
                }
                v.buttons.push(Button::new(
                    format!("Chats {}", t.live(state).count()),
                    "chats",
                ));
                v.buttons.push(b("Edit", "edit"));
                v.buttons
                    .push(Button::new(format!("P{}", t.priority), "priority"));
                if rank.status != Status::Blocked {
                    v.buttons.push(b(
                        if t.stage == Stage::Done {
                            "Reopen"
                        } else {
                            "Done"
                        },
                        "done",
                    ));
                    if t.stage != Stage::Done {
                        v.buttons.push(b(
                            if rank.status == Status::Review {
                                "Return"
                            } else {
                                "Review"
                            },
                            "review",
                        ));
                    }
                }
                v.buttons.push(b("Remove", "remove"));
            }
        } else if count == 0 {
            v.empty = "Start with a task or import a checklist".into();
            v.line(Tone::Title, "What should this folder achieve?");
            v.line(Tone::Normal,"Give a task a goal and a priority. Add prerequisites to show what can run together.");
            v.line(Tone::Normal,"Import Markdown checklists or a gated roadmap. Review each assignment before launching a chat.");
            v.buttons = vec![b("New task", "new"), b("Import checklist", "import")];
        } else {
            v.empty = "No tasks match this view".into();
            v.buttons.push(b("Show all tasks", "reset"));
        }
        Ok(())
    }

    fn launch_view(
        &self,
        v: &mut View,
        state: &ProjectState,
        request: &Launch,
        field: (&str, usize),
    ) -> Result<()> {
        let b = Button::new;
        let layout = v.layout;
        let ranks = self.plan.ranks(state)?;
        let n = request.tasks.len();
        let provider = request.provider.label();
        v.subtitle = format!(
            "{n} new {provider} chat{} · Shared folder",
            if n == 1 { "" } else { "s" }
        );
        let mut shared = BTreeSet::new();
        for &id in &request.tasks {
            let t = self.plan.task(id)?;
            v.rows.push(Row::for_task(t, &ranks[&id]));
            for other in &self.plan.tasks {
                if other.stage != Stage::Done
                    && t.overlaps(other)
                    && (other.live(state).next().is_some()
                        || other.id != t.id && request.tasks.contains(&other.id))
                {
                    shared.extend([id, other.id]);
                }
            }
        }
        if !shared.is_empty() && !v.error {
            let conflicts = ids(&shared.into_iter().collect::<Vec<_>>());
            v.message = format!("Overlapping work · {conflicts} · Separate edits or use worktrees");
        }
        let focus = field.0.trim();
        let text =
            crate::responsive::edit_window(field.0, field.1, layout.input_width("Agent focus"));
        v.input = Some(format!("Agent focus   {text}"));
        v.hint =
            "Tab switch agent   ·   ↑ ↓ preview   ·   Shift+PgDn scroll   ·   Ctrl+Enter start   ·   Esc cancel".into();
        v.buttons = vec![
            Button::new(format!("Start {provider} × {n}"), "confirm"),
            Button::switch_provider(request.provider),
            b("Cancel", "back"),
        ];
        let id = request.tasks[self.cursor.min(n - 1)];
        if matches!(ranks[&id].status, Status::Active | Status::Review) {
            v.line(
                Tone::Warning,
                "Define a separate focus for this agent before starting.",
            );
        }
        match self.plan.brief(id, focus, state) {
            Ok(text) => {
                v.line(Tone::Accent, "Initial prompt");
                for line in text.lines() {
                    v.line(Tone::Normal, line);
                }
            }
            Err(error) => v.line(Tone::Warning, error.to_string()),
        }
        Ok(())
    }

    fn chats_view(
        &self,
        v: &mut View,
        state: &ProjectState,
        id: Id,
        chats: &[Assignment],
        health: &impl Fn(&Assignment) -> String,
    ) -> Result<()> {
        let b = Button::new;
        let task = self.plan.task(id)?;
        v.subtitle = format!("#{id} · {}", task.title);
        v.empty = "No chats available".into();
        for (n, s) in chats.iter().enumerate() {
            let current = s.current(state);
            let linked = n < task.sessions.len();
            let title = if current {
                state.terminal_labels.get(&s.pane).cloned()
            } else {
                None
            }
            .unwrap_or_else(|| format!("Terminal {}", s.pane + 1));
            let meta = if !current {
                "Ended".into()
            } else if linked {
                format!("{} · {}", s.provider, health(s))
            } else {
                "Available to link".into()
            };
            v.rows.push(Row {
                title,
                meta,
                ..Row::default()
            });
        }
        if let Some(s) = chats.get(self.cursor) {
            let linked = self.cursor < task.sessions.len();
            if s.current(state) {
                v.buttons.push(b("Open chat", "choose"));
            }
            if linked {
                v.buttons.push(b("Unlink", "link"));
                v.line(
                    Tone::Title,
                    if s.focus.is_empty() {
                        "Task assignment"
                    } else {
                        &s.focus
                    },
                );
                if let Some((kind, note)) = &s.report {
                    v.line(Tone::Accent, format!("{kind:?} · {note}"));
                }
                v.line(
                    Tone::Muted,
                    "Unlinking keeps the terminal and conversation running.",
                );
            } else {
                v.buttons.insert(0, b("Link chat", "link"));
                v.line(Tone::Title, "Link an existing chat");
                v.line(Tone::Normal,"Linking tracks this chat without sending it a prompt. A chat can belong to one task at a time.");
            }
        }
        v.hint = "↑ ↓ select   ·   L link or unlink   ·   Enter open   ·   Esc back".into();
        Ok(())
    }

    fn goals_view(&self, v: &mut View, state: &ProjectState) -> Result<()> {
        let ranks = self.plan.ranks(state)?;
        let mut groups = BTreeMap::<&str, Vec<&Task>>::new();
        let queue = self.plan.sorted(&ranks);
        for task in &queue {
            groups.entry(&task.goal).or_default().push(task);
        }
        let summary = |title: &str, tasks: &[&Task]| {
            let count = |status| {
                tasks
                    .iter()
                    .filter(|t| ranks[&t.id].status == status)
                    .count()
            };
            let meta = Status::ALL
                .into_iter()
                .filter(|s| *s != Status::Done)
                .filter_map(|s| {
                    let n = count(s);
                    (n > 0).then(|| format!("{n} {}", s.name().to_lowercase()))
                })
                .collect::<Vec<_>>()
                .join(" · ");
            Row {
                title: title.into(),
                progress: Some((count(Status::Done), tasks.len())),
                meta: if meta.is_empty() {
                    if tasks.is_empty() {
                        "Create your first task"
                    } else {
                        "Complete"
                    }
                    .into()
                } else {
                    meta
                },
                ..Row::default()
            }
        };
        v.subtitle = "Choose a goal to focus the queue".into();
        v.hint = "Enter show tasks   ·   N new task in this goal   ·   Esc back".into();
        v.rows.push(summary("All goals", &queue));
        v.rows
            .extend(groups.iter().map(|(title, tasks)| summary(title, tasks)));
        v.selected = v.selected.min(groups.len());
        let title = v.rows[v.selected].title.clone();
        let tasks = if v.selected == 0 {
            &queue
        } else {
            &groups[title.as_str()]
        };
        v.line(Tone::Title, title);
        let mut group = None;
        for task in tasks {
            let rank = &ranks[&task.id];
            if group != Some(rank.status) {
                group = Some(rank.status);
                v.line(Tone::Muted, rank.status.name());
            }
            v.link(
                format!("P{} · #{} · {}", rank.priority, task.id, task.title),
                format!("jump:{}", task.id),
            );
        }
        v.buttons = vec![
            Button::new("Show tasks", "choose"),
            Button::new("New task", "new"),
        ];
        Ok(())
    }
}
