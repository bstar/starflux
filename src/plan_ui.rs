//! Folder plan controller. Rendering and inspection are read-only. Mutating
//! a task rechecks the saved revision under the folder's model transaction.
#[path = "plan_ui/dashboard.rs"]
mod dashboard_ui;
#[path = "plan_ui/documents.rs"]
mod document_ui;

use super::*;
use crate::plan::{documents::Library, view::reader::Page};
use crate::{
    activity::Activity,
    categories::ChatKind,
    plan::{
        self, Assignment, Plan, Stage, Status, Task,
        dispatch::{BATCH, Launch},
        view::{Board, Layout, Mode, View},
    },
};

type Fields = Vec<(String, TextInput)>;

fn input(label: &str, text: &str) -> (String, TextInput) {
    (
        label.into(),
        TextInput::single().with_max_chars(2048).with_text(text),
    )
}

fn form(task: &Task) -> Fields {
    vec![
        input("Task", &task.title),
        input("Goal · same name groups tasks", &task.goal),
        input(
            "Project · relative path, blank for whole folder",
            &task.project,
        ),
        input("Brief · outcome and acceptance criteria", &task.brief),
        input(
            "Priority · 0 urgent, 1 high, 2 normal, 3 later",
            &task.priority.to_string(),
        ),
        input(
            "Requires · task numbers separated by commas",
            &plan::dispatch::ids(&task.needs),
        ),
        input("Hold until · clear to release a manual blocker", &task.hold),
    ]
}

fn update(task: &mut Task, fields: &Fields) -> Result<()> {
    let value = |index: usize| fields[index].1.text().trim();
    task.title = value(0).into();
    task.goal = if value(1).is_empty() {
        "General"
    } else {
        value(1)
    }
    .into();
    ensure!(
        plan::relative(value(2)),
        "Use a relative path inside this folder"
    );
    task.project = value(2).trim_end_matches('/').into();
    task.brief = value(3).into();
    task.priority = value(4)
        .trim_start_matches(['P', 'p'])
        .parse()
        .context("Choose priority 0–3")?;
    task.needs = value(5)
        .split([',', ' '])
        .filter(|s| !s.is_empty())
        .map(|n| {
            n.trim_start_matches('#')
                .parse()
                .context("Use task numbers such as 1, 3")
        })
        .collect::<Result<_>>()?;
    task.hold = value(6).into();
    Ok(())
}

impl Workspace {
    fn plan_board(
        &self,
        config: &Config,
        selected: Option<plan::Id>,
        tasks: bool,
    ) -> Result<Board> {
        let mut board = Board::new(config, selected, tasks)?;
        if let Mode::Documents(desk) = &mut board.mode {
            desk.selector = self.desktop_picker(config);
            desk.monitor.clipboard = self.owns_desktop(config)
                && std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
            desk.monitor.poll(config);
        }
        Ok(board)
    }

    pub(super) fn open_plan(&mut self, config: &Config, tasks: bool) -> Result<()> {
        crate::folders::require_owner(config)?;
        let board = self.plan_board(
            config,
            self.plan_selection.get(&config.workspace).copied(),
            tasks,
        )?;
        if config.workspace != self.config.workspace {
            self.states.insert(
                config.workspace.clone(),
                ProjectState::load_view(config, &self.controller_id)?,
            );
        }
        self.open_prompt(Prompt::Plan(Box::new(board)));
        Ok(())
    }

    pub(super) fn dashboard_open(&self) -> bool {
        matches!(self.modal.as_ref().map(|m|&m.kind), Some(Prompt::Plan(b)) if matches!(&b.mode,Mode::Documents(d) if matches!(d.page,Page::Dashboard(_))))
    }

    pub(super) fn plan_open(&self) -> bool {
        matches!(self.modal.as_ref().map(|m| &m.kind), Some(Prompt::Plan(_)))
    }

    /// STAR/CORE rejects a pointer press on an obsolete interaction target.
    /// Repainting chat activity is harmless, but a different task, provider
    /// or confirmation must require a newly presented scene.
    pub(super) fn plan_interaction(&self) -> Option<u64> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let modal = self.modal.as_ref()?;
        let Prompt::Plan(b) = &modal.kind else {
            return None;
        };
        let mut key = DefaultHasher::new();
        self.plan_renderer.presented.hash(&mut key);
        (
            &b.folder,
            b.plan.revision,
            b.mode.title(),
            b.selected,
            &b.marked,
            b.cursor,
            b.offset,
            b.expanded,
            b.actions_page,
        )
            .hash(&mut key);
        (&b.query, b.searching, b.filter, &b.goal, modal.selected).hash(&mut key);
        for (_, field) in &modal.fields {
            field.text().hash(&mut key);
        }
        if let Mode::Documents(desk) = &b.mode {
            desk.library.revision.hash(&mut key);
            desk.monitor.pairing.hash(&mut key);
            match &desk.page {
                Page::Agent(id, provider) => (id, provider.id()).hash(&mut key),
                Page::Read(paper) => {
                    paper.edition.hash(&mut key);
                    paper.document.markdown.hash(&mut key);
                }
                Page::Discard(id) | Page::Approve(id) => id.hash(&mut key),
                Page::Analyze(id, provider) => (id, provider.id()).hash(&mut key),
                Page::Dashboard(info) => info.hash(&mut key),
                Page::Assign(r) => (&r.tasks, r.provider.id()).hash(&mut key),
                Page::Publish { id, added, .. } => (id, added).hash(&mut key),
                Page::Organize(o) => o.hash(&mut key),
                Page::Browse(browser) => browser.hash(&mut key),
                Page::Delete(review) => review.hash(&mut key),
                Page::Files(files) => files.hash(&mut key),
                _ => {}
            }
        }
        if let Mode::Launch(r) = &b.mode {
            (&r.tasks, r.provider.id()).hash(&mut key);
        }
        if let Some(state) = self.plan_state(&b.folder) {
            state.terminal_epochs.hash(&mut key);
        }
        Some(key.finish() | 1)
    }

    fn plan_state(&self, folder: &str) -> Option<&ProjectState> {
        if folder == self.config.workspace {
            Some(&self.state)
        } else {
            self.states.get(folder)
        }
    }

    fn plan_health(&self, folder: &str, chat: &Assignment) -> String {
        let key = (folder.to_owned(), chat.pane);
        let Some(health) = self.health.get(&key).filter(|_| {
            self.session_epochs.get(&key).and_then(Option::as_ref) == Some(&chat.epoch)
        }) else {
            return "Linked".into();
        };
        let mut activity = Activity::default();
        activity.observe_terminal(health);
        if activity.failed > 0 {
            "Agent error"
        } else if activity.questions > 0 {
            "Needs input"
        } else if activity.waiting > 0 {
            "Needs approval"
        } else if activity.working > 0 {
            "Working"
        } else if activity.background > 0 {
            "Background"
        } else if health["alive"] == false {
            "Stopped"
        } else if activity.running > 0 && activity.unknown == 0 {
            "Idle"
        } else {
            "Linked"
        }
        .into()
    }

    fn plan_layout(&self, board: &Board) -> Layout {
        let v = self.viewport;
        if self.cells {
            board.layout(v.columns, v.rows, true)
        } else {
            board.layout(v.width as u16, v.height as u16, false)
        }
    }

    pub(super) fn plan_view(&self) -> Option<View> {
        let modal = self.modal.as_ref()?;
        let Prompt::Plan(board) = &modal.kind else {
            return None;
        };
        if matches!(board.mode, Mode::Edit(_)) {
            return None;
        }
        let state = self.plan_state(&board.folder)?;
        let field = &modal.fields[0].1;
        board
            .view(
                state,
                self.plan_layout(board),
                (field.text(), field.cursor()),
                &modal.error,
                |s| self.plan_health(&board.folder, s),
            )
            .ok()
    }

    /// A form/confirmation keeps the exact revision the user reviewed.
    /// Background updates are visible in the live queue, never silently
    /// applied to a pending edit or a proposed launch.
    pub(super) fn refresh_plan(&mut self) {
        let Some(Modal {
            kind: Prompt::Plan(board),
            error,
            ..
        }) = &mut self.modal
        else {
            return;
        };
        let Some(config) = self
            .category_projects
            .iter()
            .find(|c| c.workspace == board.folder)
        else {
            return;
        };
        if let Mode::Documents(desk) = &mut board.mode {
            desk.monitor.poll(config);
            if let Page::Dashboard(data) = &mut desk.page {
                if let Ok(plan) = Plan::load(config)
                    && plan.revision != board.plan.revision
                {
                    board.plan = plan;
                    data.marked.clear();
                    board.notice = "Task progress updated".into();
                }
                if desk.library.changed(config).unwrap_or(true) {
                    match Library::load(config) {
                        Ok(library) => {
                            if library.get(data.id).is_ok_and(|e| !e.filing.archived) {
                                *data = plan::view::dashboard::Dashboard::new(data.id);
                            } else {
                                desk.page = Page::Library;
                            }
                            desk.library = library;
                            board.cursor = 0;
                            board.offset = 0;
                            board.expanded = false;
                            error.clear();
                            board.notice = "Plan updated in another session".into();
                        }
                        Err(err) => *error = err.to_string(),
                    }
                }
            }
            if matches!(desk.page, Page::Library) && desk.library.changed(config).unwrap_or(true) {
                match Library::load(config) {
                    Ok(library) => {
                        let last = desk
                            .library
                            .visible()
                            .nth(board.cursor)
                            .map(|entry| entry.id);
                        board.cursor = library
                            .visible()
                            .position(|e| Some(e.id) == last)
                            .unwrap_or(0);
                        desk.library = library;
                        board.offset = 0;
                        board.notice = if desk.library.entries.iter().any(|e| e.draft.is_some()) {
                            "Draft ready for review"
                        } else {
                            "Plans updated"
                        }
                        .into();
                    }
                    Err(err) => *error = err.to_string(),
                }
            }
            if !desk.can_pair() {
                desk.monitor.pairing = None;
            }
            return;
        }
        if !matches!(board.mode, Mode::Tasks | Mode::Goals) {
            return;
        }
        match Plan::load(config) {
            Ok(plan) if plan.revision != board.plan.revision => {
                board.plan = plan;
                board.notice = "Updated from another session".into();
            }
            Ok(_) => {}
            Err(err) => *error = err.to_string(),
        }
    }

    pub(super) fn plan_scroll(&mut self, action: &str, x: u32) -> Result<bool> {
        let Some(Prompt::Plan(board)) = self.modal.as_ref().map(|m| &m.kind) else {
            return Ok(false);
        };
        let layout = self.plan_layout(board);
        let width = if self.cells {
            u32::from(self.viewport.columns)
        } else {
            self.viewport.width
        };
        let split = width.saturating_sub(u32::from(layout.width)) / 2 + u32::from(layout.split);
        let detail = layout.split < layout.width && x >= split;
        self.plan_action(match (detail, action == "scroll_up") {
            (true, true) => "detail-up",
            (true, false) => "detail-down",
            (false, true) => "up",
            (false, false) => "down",
        })?;
        Ok(true)
    }

    pub(super) fn plan_paste(&mut self, text: &str) -> Result<bool> {
        let Some(Prompt::Plan(b)) = self.modal.as_ref().map(|m| &m.kind) else {
            return Ok(false);
        };
        if let Mode::Documents(desk) = &b.mode {
            if desk.can_pair() {
                let code = crate::plans::Monitor::pasted_code(text);
                if code.is_some()
                    || desk.monitor.pairing.is_some()
                    || matches!(desk.page, Page::Dashboard(_))
                {
                    // Forward only the normalized digits, never the raw clipboard.
                    self.plan_action(&format!("web-code:{}", code.unwrap_or_default()))?;
                    return Ok(true);
                }
            }
            if matches!(desk.page, Page::Paste | Page::Library)
                || matches!(desk.page, Page::Files(_)) && text.trim().contains(['\r', '\n'])
            {
                let narrow = self.plan_layout(b).narrow();
                if let Some(modal) = &mut self.modal {
                    document_ui::paste(modal, text, narrow);
                }
                return Ok(true);
            }
            return Ok(!desk.input());
        }
        if b.searching || matches!(b.mode, Mode::Edit(_) | Mode::Launch(_)) {
            return Ok(false);
        }
        if matches!(b.mode, Mode::Tasks) {
            self.plan_action("search")?;
            if let Some(m) = &mut self.modal {
                m.fields[0].1.paste(text);
            }
        }
        Ok(true)
    }

    pub(super) fn plan_key(&mut self, code: &str, modifiers: u8) -> Result<bool> {
        let Some(Prompt::Plan(board)) = self.modal.as_ref().map(|m| &m.kind) else {
            return Ok(false);
        };
        if let Mode::Documents(desk) = &board.mode {
            if modifiers == 2
                && code.eq_ignore_ascii_case("char:v")
                && desk.can_pair()
                && desk.monitor.clipboard
            {
                self.plan_action("web-paste")?;
                return Ok(true);
            }
            if let Some(pair) = &desk.monitor.pairing {
                let command = if code == "enter" && modifiers & 2 != 0 {
                    format!("web-confirm:{pair}")
                } else if code == "escape" {
                    "web-cancel".into()
                } else {
                    return Ok(true);
                };
                self.plan_action(&command)?;
                return Ok(true);
            }
            let Some(action) = document_ui::key(&desk.page, code, modifiers) else {
                return Ok(false);
            };
            self.plan_action(action)?;
            return Ok(true);
        }
        let action = match code {
            "escape" => "back",
            _ if matches!(board.mode, Mode::Edit(_)) => return Ok(false),
            "enter" if board.searching => "accept",
            _ if board.searching => return Ok(false),
            "enter" if modifiers & 2 != 0 => "confirm",
            "enter" => "choose",
            "tab" | "backtab" if matches!(board.mode, Mode::Launch(_)) => "provider",
            "pageup" if modifiers & 1 != 0 => "less",
            "pagedown" if modifiers & 1 != 0 => "more",
            "up" | "down" | "pageup" | "pagedown" => code,
            _ if matches!(board.mode, Mode::Launch(_)) => return Ok(false),
            "home" | "end" => code,
            "char:l" if matches!(board.mode, Mode::Chats(..)) => "link",
            "char:n" if matches!(board.mode, Mode::Goals) => "new",
            _ if !matches!(board.mode, Mode::Tasks) => return Ok(true),
            _ if modifiers & !1 != 0 => return Ok(true),
            "tab" if modifiers & 1 != 0 => "prev",
            "tab" | "right" => "next",
            "backtab" | "left" => "prev",
            "char:n" => "new",
            "char:e" => "edit",
            "char:i" => "import",
            "char:g" => "goals",
            "char:p" => "priority",
            "char:s" => "chats",
            "char:d" => "done",
            "char:b" => "blocker",
            "char:r" => "review",
            "char:a" => "launch",
            "char:m" => "suggest",
            "char:/" => "search",
            "delete" => "remove",
            "space" | "char: " => "mark",
            _ => return Ok(true),
        };
        self.plan_action(action)?;
        Ok(true)
    }

    pub(super) fn plan_action(&mut self, command: &str) -> Result<()> {
        if !self.plan_open() || command == "noop" {
            return Ok(());
        }
        let view = self.plan_view();
        let mut modal = self.modal.take().unwrap();
        let Prompt::Plan(board) = &mut modal.kind else {
            unreachable!()
        };
        if command == "actions" {
            board.actions_page = board.actions_page.wrapping_add(1);
            self.modal = Some(modal);
            return Ok(());
        }
        board.actions_page = 0;
        modal.error.clear();
        board.notice.clear();
        let result = self.plan_command(
            board,
            &mut modal.fields,
            &mut modal.selected,
            view.as_ref(),
            command,
        );
        if let Some(id) = board.selected {
            self.plan_selection.insert(board.folder.clone(), id);
        }
        if let Err(err) = &result {
            modal.error = format!("{err:#}");
        }
        if matches!(result, Ok(true)) {
            self.panel_focus = None;
            self.cell_ui.terminal_focus = true;
            self.focus_terminals();
        } else {
            self.modal = Some(modal);
        }
        Ok(())
    }

    fn plan_command(
        &mut self,
        b: &mut Board,
        fields: &mut Fields,
        selected: &mut usize,
        view: Option<&View>,
        command: &str,
    ) -> Result<bool> {
        let config = self
            .category_projects
            .iter()
            .find(|p| p.workspace == b.folder)
            .cloned();
        if command == "close" {
            return Ok(true);
        }
        if let Mode::Documents(desk) = &mut b.mode {
            if desk.can_pair() && (command == "web-paste" || command.starts_with("web-code:")) {
                // A failed replacement must never leave the previous code armed.
                desk.monitor.pairing = None;
                let code = match command.strip_prefix("web-code:") {
                    Some(text) => crate::plans::Monitor::pasted_code(text),
                    None => desk.monitor.clipboard_code(),
                }
                .context("Copy the eight digits from your browser, then paste again")?;
                desk.monitor.pairing = Some(crate::plans::comparison(
                    config.as_ref().context("Folder unavailable")?,
                    Some(code),
                )?);
                return Ok(false);
            }
            if let Some(code) = desk.monitor.pairing.take() {
                if desk.can_pair() && command == format!("web-confirm:{code}") {
                    crate::plans::pair_desktop(
                        config.as_ref().context("Folder unavailable")?,
                        code,
                    )?;
                    b.notice = "Browser paired for this folder".into();
                }
                return Ok(false);
            }
            if matches!(command, "web-open" | "web-pair") {
                let c = config.as_ref().context("Folder no longer available")?;
                let selected = match &desk.page {
                    Page::Library => desk.library.visible().nth(b.cursor).map(|e| e.id),
                    Page::Dashboard(d) => Some(d.id),
                    _ => None,
                }
                .context("Choose a plan in the library first")?;
                if command == "web-pair" {
                    desk.monitor.pairing = Some(crate::plans::comparison(c, None)?);
                } else {
                    let url = crate::plans::desktop_open(c, Some(selected))?;
                    b.notice = format!("Browser opened · Paste the code here or press K · {url}");
                }
                return Ok(false);
            }
            if command == "back"
                && matches!(&b.mode,Mode::Documents(d) if matches!(d.page,Page::Library))
            {
                return Ok(true);
            }
            let config = config.context("Folder no longer available")?;
            if command == "tasks" {
                *b = Board::new(&config, b.selected, true)?;
                *fields = vec![input("Search tasks", "")];
                *selected = 0;
                return Ok(false);
            }
            return self.document_command(
                &config,
                b,
                fields,
                view.context("Plans unavailable")?,
                command,
            );
        }
        if command == "plans" && matches!(b.mode, Mode::Tasks) {
            *b = self.plan_board(
                &config.context("Folder no longer available")?,
                b.selected,
                false,
            )?;
            *fields = vec![input("Plan", "")];
            *selected = 0;
            return Ok(false);
        }
        if command == "back" {
            if b.searching {
                b.searching = false;
            } else if matches!(b.mode, Mode::Tasks) && b.expanded {
                b.expanded = false;
                b.offset = 0;
            } else if !matches!(b.mode, Mode::Tasks) {
                home(b, fields, selected);
                if let Some(config) = config {
                    b.plan = Plan::load(&config)?;
                }
            } else if !b.marked.is_empty() {
                b.marked.clear();
            } else if !b.query.is_empty() || b.goal.is_some() || b.filter != 0 {
                reset(b);
            } else {
                return Ok(true);
            }
            return Ok(false);
        }
        let config = config.context("Folder no longer available")?;
        let state = self
            .plan_state(&b.folder)
            .context("Folder is no longer open")?;
        if let Mode::Edit(id) = b.mode {
            if command == "accept" || command == "confirm" {
                let mut plan = b.plan.clone();
                let t = match id {
                    Some(id) => plan.task_mut(id)?,
                    None => plan.add()?,
                };
                update(t, fields)?;
                let id = t.id;
                plan.commit(&config)?;
                b.plan = plan;
                reset(b);
                home(b, fields, selected);
                b.selected = Some(id);
                b.notice = format!("Saved task #{id}");
            }
            return Ok(false);
        }
        let v = view.context("Plan unavailable")?;
        if matches!(b.mode, Mode::Tasks) {
            b.selected = v.row().and_then(|r| r.id);
        }
        let current = b.selected;
        let id = || current.context("Choose a task first");
        if b.searching && matches!(command, "accept" | "choose") {
            b.query = fields[0].1.text().trim().into();
            b.searching = false;
            b.offset = 0;
            return Ok(false);
        }
        if let Some(raw) = command.strip_prefix("open:") {
            let task = b.plan.task(id()?)?;
            let chat = task
                .sessions
                .iter()
                .find(|s| s.epoch == raw)
                .context("Chat link has changed")?;
            self.open_plan_chat(&config, chat)?;
            return Ok(true);
        }
        if navigate_board(b, fields, state, v, command)? {
            return Ok(false);
        }
        if matches!(command, "new" | "edit") && matches!(b.mode, Mode::Tasks | Mode::Goals) {
            let mut task = Task::new(0);
            let editing = if command == "edit" { Some(id()?) } else { None };
            if let Some(id) = editing {
                task = b.plan.task(id)?.clone();
            } else if matches!(b.mode, Mode::Goals) && v.selected > 0 {
                task.goal = v.row().unwrap().title.clone();
            } else if let Some(goal) = &b.goal {
                task.goal = goal.clone();
            } else {
                task.goal.clear();
            }
            *fields = form(&task);
            *selected = 0;
            b.mode = Mode::Edit(editing);
            b.searching = false;
            return Ok(false);
        }
        match &mut b.mode {
            Mode::Tasks => queue_action(b, &config, state, v, fields, selected, command)?,
            Mode::Goals if command == "choose" => {
                reset(b);
                if v.selected > 0 {
                    b.goal = v.row().map(|r| r.title.clone());
                }
                b.selected = None;
            }
            Mode::Files(files) if command == "choose" => {
                let path = files.get(v.selected).context("Choose a checklist first")?;
                let plan = plan::import::preview(&config, path, &b.plan)?;
                b.mode = Mode::Import(Box::new(plan));
                b.cursor = 0;
                b.offset = 0;
                b.expanded = false;
            }
            Mode::Import(preview) if command == "confirm" => {
                let mut plan = (**preview).clone();
                let before = b.plan.tasks.len();
                ensure!(plan.tasks.len() > before, "No new tasks to import");
                plan.commit(&config)?;
                reset(b);
                b.selected = Some(plan.tasks[before].id);
                b.notice = format!(
                    "Imported {}",
                    plan::view::quantity(plan.tasks.len() - before, "task")
                );
                b.plan = plan;
            }
            Mode::Remove(id) if command == "confirm" => {
                let mut plan = b.plan.clone();
                plan.remove(*id)?;
                plan.commit(&config)?;
                b.plan = plan;
                b.selected = None;
                reset(b);
            }
            Mode::Chats(task, chats) => {
                let chat = chats.get(v.selected).context("No chat selected")?;
                if command == "choose" {
                    self.open_plan_chat(&config, chat)?;
                    return Ok(true);
                }
                if command == "link" {
                    let _lock = crate::project_sync::transaction(&config)?;
                    let latest = ProjectState::load(&config)?;
                    let mut plan = b.plan.clone();
                    let t = plan.task_mut(*task)?;
                    if v.selected < t.sessions.len() {
                        t.sessions.remove(v.selected);
                    } else {
                        ensure!(chat.current(&latest), "Chat has ended or changed");
                        t.sessions.push(chat.clone());
                    }
                    plan.commit(&config)?;
                    b.plan = plan;
                    home(b, fields, selected);
                }
            }
            Mode::Launch(request) => {
                if command == "provider" {
                    request.provider = if request.provider == ChatKind::Codex {
                        ChatKind::Claude
                    } else {
                        ChatKind::Codex
                    };
                } else if command == "confirm" {
                    request.focus = fields[0].1.text().trim().into();
                    self.launch_plan(&config, &b.plan, request)?;
                    return Ok(true);
                }
            }
            _ => {}
        }
        Ok(false)
    }

    fn open_plan_chat(&mut self, config: &Config, chat: &Assignment) -> Result<()> {
        self.reopen_project(config.clone())?;
        let _lock = crate::project_sync::transaction(config)?;
        self.sync_project()?;
        ensure!(
            self.config.workspace == config.workspace && chat.current(&self.state),
            "Chat has ended or changed"
        );
        self.action(&format!("terminal:{}", chat.pane))
    }

    fn launch_plan(&mut self, config: &Config, original: &Plan, request: &Launch) -> Result<()> {
        self.launch_folder_chats(config, |state| {
            let root = crate::folders::root(config).context("Choose a folder")?;
            let executable = crate::plugin_panes::launcher()?;
            let mut plan = original.clone();
            plan.prepare(state, &config.workspace, &root, &executable, request)?;
            plan.commit(config)
        })
    }

    fn launch_folder_chats(
        &mut self,
        config: &Config,
        prepare: impl FnOnce(&mut ProjectState) -> Result<()>,
    ) -> Result<()> {
        crate::folders::require_owner(config)?;
        ensure!(
            !crate::portfolio_agent::locked(&config.workspace),
            "Folder is in use by an older worker"
        );
        crate::folders::refresh(config)?;
        self.reopen_project(config.clone())?;
        ensure!(self.config.workspace == config.workspace, "Folder changed");
        let _guard = crate::project_sync::transaction(config)?;
        self.sync_project()?;
        let mut state = self.state.clone();
        prepare(&mut state)?;
        self.commit_chats(&config.workspace, state)?;
        Ok(())
    }
}

fn reset(b: &mut Board) {
    b.goal = None;
    b.filter = 0;
    b.query.clear();
    b.marked.clear();
    b.cursor = 0;
    b.offset = 0;
    b.expanded = false;
    b.searching = false;
    b.mode = Mode::Tasks;
}
fn home(b: &mut Board, fields: &mut Fields, selected: &mut usize) {
    b.mode = Mode::Tasks;
    b.searching = false;
    b.expanded = false;
    b.offset = 0;
    b.cursor = 0;
    *fields = vec![input("Search tasks", &b.query)];
    *selected = 0;
}

/// Change selection or scroll the inspector without mutating the plan.
fn navigate_board(
    b: &mut Board,
    fields: &Fields,
    state: &ProjectState,
    v: &View,
    command: &str,
) -> Result<bool> {
    if let Some(raw) = command.strip_prefix("jump:") {
        let target = raw.parse()?;
        b.plan.task(target)?;
        reset(b);
        b.selected = Some(target);
        return Ok(true);
    }
    if (command == "details" && !v.rows.is_empty())
        || (command == "choose"
            && matches!(b.mode, Mode::Tasks | Mode::Launch(_) | Mode::Import(_)))
    {
        b.expanded = !b.expanded;
        b.offset = 0;
        return Ok(true);
    }
    if matches!(command, "more" | "less" | "detail-up" | "detail-down")
        || b.expanded
            && matches!(
                command,
                "up" | "down" | "pageup" | "pagedown" | "home" | "end"
            )
    {
        let last = v.length.saturating_sub(v.layout.lines);
        b.offset = navigate(command, v.offset, last, v.layout.lines);
        return Ok(true);
    }
    if matches!(
        command,
        "up" | "down" | "pageup" | "pagedown" | "home" | "end"
    ) || command.starts_with("row:")
    {
        let next = if let Some(s) = command.strip_prefix("row:") {
            let n = s.parse::<usize>()?;
            ensure!(n < v.total, "Row no longer visible");
            n
        } else {
            navigate(
                command,
                v.selected,
                v.total.saturating_sub(1),
                v.layout.capacity,
            )
        };
        b.offset = 0;
        if matches!(b.mode, Mode::Tasks) {
            let ranks = b.plan.ranks(state)?;
            let tasks = b.filtered(
                &ranks,
                if b.searching {
                    fields[0].1.text()
                } else {
                    &b.query
                },
            );
            b.selected = tasks.get(next).map(|t| t.id);
        } else {
            b.cursor = next;
        }
        return Ok(true);
    }
    Ok(false)
}

fn queue_action(
    b: &mut Board,
    config: &Config,
    state: &ProjectState,
    v: &View,
    fields: &mut Fields,
    selected: &mut usize,
    command: &str,
) -> Result<()> {
    let current = b.selected;
    let id = || current.context("Choose a task first");
    b.offset = 0;
    if let Some(index) = command.strip_prefix("filter:") {
        let index = index.parse::<usize>()?;
        ensure!(index <= Status::ALL.len(), "Invalid plan filter");
        b.filter = index;
        b.expanded = false;
        b.selected = None;
    } else if command == "next" || command == "prev" {
        let n = Status::ALL.len() + 1;
        b.filter = (b.filter + if command == "next" { 1 } else { n - 1 }) % n;
        b.expanded = false;
        b.selected = None;
    } else if command == "search" {
        b.searching = true;
        b.expanded = false;
        fields[0] = input("Search tasks", &b.query);
    } else if command == "reset" {
        reset(b);
    } else if command == "clear" {
        b.marked.clear();
    } else if command == "suggest" {
        let ranks = b.plan.ranks(state)?;
        let query = if b.searching {
            fields[0].1.text()
        } else {
            &b.query
        };
        let queue = b.filtered(&ranks, query);
        ensure!(
            state.free_terminal_slots().next().is_some(),
            "No free terminal slots"
        );
        ensure!(
            queue.iter().any(|t| ranks[&t.id].status == Status::Ready),
            "No ready tasks in this view"
        );
        let picks = b.plan.suggest(state, &ranks, &queue);
        ensure!(
            !picks.is_empty(),
            "All ready projects have linked chats. Mark tasks manually to share a project"
        );
        b.selected = picks.first().copied();
        b.notice = format!(
            "Suggested {} · Review marks, then choose Assign",
            plan::dispatch::ids(&picks)
        );
        b.marked = picks.into_iter().collect();
        b.expanded = false;
        if b.searching {
            b.query = fields[0].1.text().trim().into();
            b.searching = false;
        }
    } else if command == "mark" || command.starts_with("mark:") {
        let n = if let Some(s) = command.strip_prefix("mark:") {
            s.parse()?
        } else {
            id()?
        };
        let ranks = b.plan.ranks(state)?;
        ensure!(
            ranks.get(&n).is_some_and(|r| r.status == Status::Ready),
            "Only ready tasks can be marked"
        );
        if !b.marked.remove(&n) {
            ensure!(b.marked.len() < BATCH, "Select up to {BATCH} tasks at once");
            b.marked.insert(n);
        }
        b.selected = Some(n);
    } else if command == "blocker" {
        let ranks = b.plan.ranks(state)?;
        let blocker = *ranks[&id()?]
            .waiting
            .first()
            .context("No outstanding prerequisite")?;
        reset(b);
        b.selected = Some(blocker);
    } else if matches!(command, "priority" | "done" | "review") {
        change_task(b, config, state, id()?, command)?;
    } else {
        b.cursor = 0;
        b.expanded = false;
        b.searching = false;
        b.mode = match command {
            "goals" => Mode::Goals,
            "import" => Mode::Files(plan::import::sources(config)?),
            "remove" => {
                b.expanded = true;
                Mode::Remove(id()?)
            }
            "chats" => Mode::Chats(id()?, b.chats(id()?, state)?),
            "launch" => {
                let tasks = assignment_tasks(b, state)?;
                *fields = vec![input("Agent focus", "")];
                *selected = 0;
                b.expanded = v.layout.narrow();
                Mode::Launch(Launch {
                    tasks,
                    provider: ChatKind::Codex,
                    focus: String::new(),
                })
            }
            _ => return Ok(()),
        };
    }
    Ok(())
}

fn assignment_tasks(b: &Board, state: &ProjectState) -> Result<Vec<plan::Id>> {
    let id = || b.selected.context("Choose a task first");
    let ranks = b.plan.ranks(state)?;
    let tasks = if b.marked.is_empty() {
        ensure!(
            !matches!(ranks[&id()?].status, Status::Blocked | Status::Done),
            "Resolve blockers or reopen the task before starting"
        );
        vec![id()?]
    } else {
        ensure!(
            b.marked
                .iter()
                .all(|n| ranks.get(n).is_some_and(|r| r.status == Status::Ready)),
            "Selection changed. Clear marks and review the queue"
        );
        b.plan
            .sorted(&ranks)
            .into_iter()
            .filter(|t| b.marked.contains(&t.id))
            .map(|t| t.id)
            .collect()
    };

    ensure!(
        state.free_terminal_slots().count() >= tasks.len(),
        "Not enough free terminal slots for this assignment"
    );
    Ok(tasks)
}

fn change_task(
    b: &mut Board,
    config: &Config,
    state: &ProjectState,
    id: plan::Id,
    command: &str,
) -> Result<()> {
    let mut plan = b.plan.clone();
    let ranks = plan.ranks(state)?;
    let task = plan.task_mut(id)?;
    match command {
        "priority" => task.priority = (task.priority + 1) % 4,
        "done" => {
            if task.stage == Stage::Done {
                task.stage = Stage::Open;
            } else {
                ensure!(
                    ranks[&id].status != Status::Blocked,
                    "Resolve blockers before completing this task"
                );
                task.stage = Stage::Done;
            }
        }
        _ => {
            ensure!(
                !matches!(ranks[&id].status, Status::Blocked | Status::Done),
                "Only open work can move to review"
            );
            if ranks[&id].status == Status::Review {
                task.stage = Stage::Open;
                for s in &mut task.sessions {
                    if matches!(s.report, Some((plan::Progress::Review, _))) {
                        s.report = None;
                    }
                }
            } else {
                task.stage = Stage::Review;
            }
        }
    }
    plan.commit(config)?;
    b.marked.remove(&id);
    b.plan = plan;
    Ok(())
}

fn navigate(action: &str, current: usize, last: usize, step: usize) -> usize {
    match action {
        "up" | "detail-up" => current.saturating_sub(1),
        "down" | "detail-down" => (current + 1).min(last),
        "pageup" | "less" => current.saturating_sub(step),
        "pagedown" | "more" => (current + step).min(last),
        "home" => 0,
        "end" => last,
        _ => current,
    }
}
