//! Navigation and explicit review for the plan library. Every saved change
//! starts from the revision that supplied the visible confirmation screen.
use super::*;
use crate::plan::{
    documents::{self, Document},
    organizer::{Browser, FILTERS, Key, Organizer},
    picker::Picker,
    removal::Removal,
    view::{
        dashboard::Dashboard,
        reader::{Edition, Paper},
    },
};

pub(super) fn key<'a>(page: &Page, code: &'a str, modifiers: u8) -> Option<&'a str> {
    Some(match code {
        "escape" => "back",
        "enter" if modifiers & 2 != 0 => "confirm",
        "enter" => "choose",
        "tab" | "backtab"
            if matches!(page, Page::Agent(..) | Page::Analyze(..) | Page::Assign(_)) =>
        {
            "provider"
        }
        "tab" if modifiers & 1 != 0 && matches!(page, Page::Dashboard(_)) => "prev",
        "backtab" | "left" if matches!(page, Page::Dashboard(_)) => "prev",
        "tab" | "right" if matches!(page, Page::Dashboard(_)) => "next",
        "space" | "char: " if matches!(page, Page::Dashboard(_)) => "check",
        "char:w" if matches!(page, Page::Library | Page::Dashboard(_)) => "web-open",
        "char:k" if matches!(page, Page::Library | Page::Dashboard(_)) => "web-pair",
        "char:d" if matches!(page, Page::Library) => "dashboard",
        "char:y" if matches!(page, Page::Library | Page::Dashboard(_)) => "analyze",
        "tab" | "backtab" if matches!(page, Page::Files(_)) => "paste",
        "char:b" if modifiers & 2 != 0 && matches!(page, Page::Files(_)) => "browse",
        "left" | "backspace" if matches!(page, Page::Browse(_)) => "parent",
        "right" if matches!(page, Page::Browse(_)) => "choose",
        "tab" if modifiers & 1 != 0 && matches!(page, Page::Organize(_)) => "prev",
        "backtab" | "left" if matches!(page, Page::Organize(_)) => "prev",
        "tab" | "right" if matches!(page, Page::Organize(_)) => "next",
        "char:a" if modifiers & 2 != 0 && matches!(page, Page::Organize(_)) => "all",
        "space" | "char: " if matches!(page, Page::Organize(_)) => "check",
        "delete" if matches!(page, Page::Organize(_)) => "delete",
        "char:o" if matches!(page, Page::Library) => "organize",
        "pageup" if modifiers & 1 != 0 => "less",
        "pagedown" if modifiers & 1 != 0 => "more",
        "up" | "down" | "pageup" | "pagedown" => code,
        _ if matches!(
            page,
            Page::Files(_) | Page::Agent(..) | Page::Analyze(..) | Page::Assign(_)
        ) =>
        {
            return None;
        }
        "home" | "end" => code,
        _ if modifiers & !1 != 0 => "noop",
        "char:t" if matches!(page, Page::Library) => "tasks",
        "char:a" if matches!(page, Page::Library) => "agent",
        "char:i" if matches!(page, Page::Library) => "import",
        "char:f" if matches!(page, Page::Library) => "files",
        "char:p" if matches!(page, Page::Library) => "paste",
        "char:b" if matches!(page, Page::Organize(_)) => "browse",
        "char:r" if matches!(page, Page::Library) => "revise",
        "char:c" => "chat",
        "delete" if matches!(page, Page::Library) => "delete",
        _ => "noop",
    })
}

pub(super) fn paste(modal: &mut Modal, text: &str, narrow: bool) {
    let Prompt::Plan(board) = &mut modal.kind else {
        return;
    };
    match Document::new(text, "Pasted text", None) {
        Ok(doc) => {
            paper(board, doc, Edition::Import, narrow);
            modal.error.clear();
            board.notice.clear();
        }
        Err(error) => modal.error = error.to_string(),
    }
}

pub(super) fn page(b: &mut Board, page: Page) {
    if let Mode::Documents(desk) = &mut b.mode {
        let save = matches!(
            desk.page,
            Page::Files(_) | Page::Paste | Page::Organize(_) | Page::Browse(_) | Page::Dashboard(_)
        ) && !matches!(
            (&desk.page, &page),
            (Page::Browse(_), Page::Browse(_)) | (Page::Organize(_), Page::Organize(_))
        );
        let old = std::mem::replace(&mut desk.page, page);
        if save || matches!(desk.page, Page::Picking(_)) {
            desk.history.push((old, b.cursor));
        }
    }
    b.cursor = 0;
    b.offset = 0;
    b.actions_page = 0;
    b.expanded = false;
}

fn paper(b: &mut Board, doc: Document, edition: Edition, narrow: bool) {
    page(b, Page::Read(Box::new(Paper::new(doc, edition))));
    b.expanded = narrow;
}

fn open_file(b: &mut Board, doc: Document, narrow: bool) {
    let Mode::Documents(desk) = &b.mode else {
        return;
    };
    let edition = match desk.library.linked(&doc.source) {
        Some(e) if e.filing.archived || e.author.is_some() || e.current.as_ref() == Some(&doc) => {
            Edition::Preview
        }
        Some(e) => Edition::Update(e.id),
        None if desk
            .library
            .files
            .get(&doc.source)
            .is_some_and(|f| f.archived) =>
        {
            Edition::Preview
        }
        None => Edition::Import,
    };
    paper(b, doc, edition, narrow);
}

fn home(b: &mut Board, library: Library, id: Option<plan::Id>) {
    let at = library
        .visible()
        .position(|e| Some(e.id) == id)
        .unwrap_or(0);
    let Mode::Documents(desk) = &mut b.mode else {
        unreachable!()
    };
    desk.library = library;
    desk.page = Page::Library;
    desk.history.clear();
    b.cursor = at;
    b.offset = 0;
    b.expanded = false;
}

impl Workspace {
    pub(in crate::ui) fn poll_plan_picker(&mut self) {
        let Some(Modal {
            kind: Prompt::Plan(board),
            error,
            ..
        }) = &mut self.modal
        else {
            return;
        };
        let Mode::Documents(desk) = &mut board.mode else {
            return;
        };
        let Page::Picking(picker) = &mut desk.page else {
            return;
        };
        let std::task::Poll::Ready(result) = picker.poll() else {
            return;
        };
        match result {
            Ok(Some(doc)) => {
                let narrow = board
                    .layout(
                        self.viewport.width as u16,
                        self.viewport.height as u16,
                        false,
                    )
                    .narrow();
                open_file(board, doc, narrow);
            }
            other => {
                if let Some((previous, at)) = desk.history.pop() {
                    desk.page = previous;
                    board.cursor = at;
                }
                if let Err(e) = other {
                    *error = format!("{e:#}");
                }
            }
        }
    }

    pub(super) fn document_command(
        &mut self,
        config: &Config,
        b: &mut Board,
        fields: &mut Fields,
        v: &View,
        command: &str,
    ) -> Result<bool> {
        let state = self
            .plan_state(&b.folder)
            .context("Folder no longer open")?;
        let Mode::Documents(desk) = &mut b.mode else {
            unreachable!()
        };
        if command == "back" {
            if b.expanded
                && matches!(
                    desk.page,
                    Page::Read(_) | Page::Publish { .. } | Page::Dashboard(_)
                )
            {
                b.expanded = false;
                b.offset = 0;
                return Ok(false);
            }
            if let Page::Browse(browser) = &desk.page
                && !browser.directory.is_empty()
            {
                let (parent, at) = browser
                    .parent(&crate::folders::root(config).context("Open a project folder")?)?;
                desk.page = Page::Browse(parent);
                b.cursor = at;
                b.offset = 0;
                return Ok(false);
            }
            if let Some((previous, at)) = desk.history.pop() {
                desk.page = previous;
                b.cursor = at;
                b.expanded = false;
                b.offset = 0;
                return Ok(false);
            }
            let previous = match &desk.page {
                Page::Agent(id, _) => *id,
                Page::Analyze(id, _) => Some(*id),
                Page::Dashboard(info) => Some(info.id),
                Page::Discard(id) => Some(*id),
                Page::Delete(r) => r.saved.first().map(|(id, _)| *id),
                Page::Read(paper) => match paper.edition {
                    Edition::Draft(id) | Edition::Current(id) => Some(id),
                    Edition::Update(id) => Some(id),
                    Edition::Import | Edition::Preview => None,
                },
                _ => None,
            };
            home(b, Library::load(config)?, previous);
            return Ok(false);
        }
        if command == "details"
            && !matches!(
                desk.page,
                Page::Read(_) | Page::Dashboard(_) | Page::Publish { .. } | Page::Assign(_)
            )
        {
            return Ok(false);
        }
        if matches!(
            command,
            "up" | "down"
                | "pageup"
                | "pagedown"
                | "home"
                | "end"
                | "more"
                | "less"
                | "detail-up"
                | "detail-down"
                | "details"
        ) || command.starts_with("row:")
        {
            let full = desk.full_width();
            if full
                && matches!(
                    command,
                    "up" | "down" | "pageup" | "pagedown" | "home" | "end"
                )
            {
                b.offset = navigate(
                    command,
                    v.offset,
                    v.length.saturating_sub(v.layout.lines),
                    v.layout.lines,
                );
            } else {
                navigate_board(b, fields, state, v, command)?;
            }
            return Ok(false);
        }
        if matches!(
            desk.page,
            Page::Dashboard(_)
                | Page::Approve(_)
                | Page::Publish { .. }
                | Page::Analyze(..)
                | Page::Assign(_)
        ) {
            return self.dashboard_command(config, b, fields, v, command);
        }
        let library = &desk.library;
        let selected = || {
            library
                .visible()
                .nth(v.selected)
                .context("Select a plan first")
        };
        let open = |id| {
            library
                .get(id)?
                .active(state)
                .cloned()
                .context("Planning chat is no longer available")
        };
        let field = fields[0].1.text().trim();
        let root = || crate::folders::root(config).context("Open a project folder");
        if !v.layout.cells
            && matches!(
                (&desk.page, command),
                (Page::Library, "import") | (Page::Files(_) | Page::Organize(_), "browse")
            )
            && let Some(program) = &desk.selector
        {
            let picker = Picker::start(program, root()?)?;
            page(b, Page::Picking(picker));
            return Ok(false);
        }
        if matches!(desk.page, Page::Library | Page::Deleted(_)) && command == "organize" {
            let library = Library::load(config)?;
            let org = Organizer::load(config, &library, 0)?;
            home(b, library, None);
            page(b, Page::Organize(Box::new(org)));
            return Ok(false);
        }
        match &mut desk.page {
            Page::Library => match command {
                "dashboard" | "analyze" => {
                    let e = selected()?;
                    let id = e.id;
                    ensure!(e.current.is_some(), "Accept a plan first");
                    if command == "analyze" {
                        ensure!(e.author.is_none(), "Finish the existing proposal first");
                        *fields = vec![input("Focus", "")];
                        page(b, Page::Analyze(id, ChatKind::Codex));
                    } else {
                        b.plan = Plan::load(config)?;
                        page(b, Page::Dashboard(Dashboard::new(id)));
                    }
                }
                "agent" | "revise" => {
                    let id = if command == "revise" {
                        let entry = selected()?;
                        ensure!(
                            entry.draft.is_none() && entry.active(state).is_none(),
                            "Open the active chat or review its draft"
                        );
                        Some(entry.id)
                    } else {
                        None
                    };
                    let previous = id
                        .and_then(|id| library.get(id).ok())
                        .and_then(|e| e.author.as_ref())
                        .map_or("", |a| a.focus.as_str());
                    *fields = vec![input("Request", previous)];
                    page(b, Page::Agent(id, ChatKind::Codex));
                }
                "import" | "files" => {
                    let mut files = documents::sources(config)?;
                    files.retain(|file| {
                        !library.files.get(file).is_some_and(|f| f.archived)
                            && !library.linked(file).is_some_and(|e| e.filing.archived)
                    });
                    *fields = vec![input("File", "")];
                    page(b, Page::Files(files));
                }
                "paste" => page(b, Page::Paste),
                "choose" if library.visible().next().is_none() => {
                    *fields = vec![input("Request", "")];
                    page(b, Page::Agent(None, ChatKind::Codex));
                }
                "choose" | "current" => {
                    let entry = selected()?;
                    let id = entry.id;
                    if command == "choose"
                        && let Some(doc) = entry.draft.clone()
                    {
                        paper(b, doc, Edition::Draft(id), v.layout.narrow());
                    } else if command == "choose" && entry.current.is_some() {
                        b.plan = Plan::load(config)?;
                        page(b, Page::Dashboard(Dashboard::new(id)));
                    } else if let Some(doc) = entry.current.clone() {
                        paper(b, doc, Edition::Current(id), v.layout.narrow());
                    } else {
                        let chat = open(entry.id)?;
                        self.open_plan_chat(config, &chat)?;
                        return Ok(true);
                    }
                }
                "chat" => {
                    let chat = open(selected()?.id)?;
                    self.open_plan_chat(config, &chat)?;
                    return Ok(true);
                }
                "discard" | "delete" => {
                    let entry = selected()?;
                    if entry.author.is_some() {
                        let id = entry.id;
                        page(b, Page::Discard(id));
                    } else if command == "delete" {
                        let org = Organizer::collect(&root()?, library, vec![], 0);
                        let item = org
                            .items
                            .iter()
                            .find(|i| i.key == Key::Saved(entry.id))
                            .context("Select a plan")?;
                        let review = Removal::prepare(config, library, &[item])?;
                        page(b, Page::Delete(Box::new(review)));
                    }
                }
                _ => {}
            },
            Page::Agent(id, provider) => {
                if command == "provider" {
                    let next = if *provider == ChatKind::Codex {
                        ChatKind::Claude
                    } else {
                        ChatKind::Codex
                    };
                    let id = *id;
                    page(b, Page::Agent(id, next));
                } else if command == "confirm" {
                    let mut copy = library.clone();
                    self.launch_folder_chats(config, |state| {
                        copy.prepare(config, state, *provider, field, *id, false)?;
                        copy.commit(config)
                    })?;
                    return Ok(true);
                } else if command == "choose" {
                    b.notice = "Click Start planning or press Ctrl+Enter to launch".into();
                }
            }
            Page::Files(files) => {
                if command == "browse" {
                    page(b, Page::Browse(Browser::open(&root()?, "")?));
                } else if command == "paste" {
                    page(b, Page::Paste);
                } else if matches!(command, "choose" | "confirm" | "accept") {
                    let path = if v.rows.is_empty() || files.iter().any(|file| file == field) {
                        field
                    } else {
                        v.row().context("Choose a file")?.title.as_str()
                    };
                    ensure!(
                        !path.is_empty(),
                        "Select a file or enter its path in this folder"
                    );
                    let doc = documents::preview(config, path)?;
                    open_file(b, doc, v.layout.narrow());
                }
            }
            Page::Browse(browser) => match command {
                "choose" | "confirm" => {
                    let (dir, path) = browser
                        .items
                        .get(v.selected)
                        .context("Choose a file or folder")?;
                    if *dir {
                        let next = Browser::open(&root()?, path)?;
                        page(b, Page::Browse(next));
                    } else {
                        let doc = documents::preview(config, path)?;
                        open_file(b, doc, v.layout.narrow());
                    }
                }
                "parent" if !browser.directory.is_empty() => {
                    let (parent, at) = browser.parent(&root()?)?;
                    page(b, Page::Browse(parent));
                    b.cursor = at;
                }
                "files" | "parent" => {
                    if let Some((previous, at)) = desk.history.pop() {
                        desk.page = previous;
                        b.cursor = at;
                        b.offset = 0;
                    }
                }
                _ => {}
            },
            Page::Organize(org) => {
                let at = v.selected;
                if let Some(f) = command.strip_prefix("filter:") {
                    let index = f.parse::<usize>()?;
                    ensure!(index < FILTERS.len(), "Unknown filter");
                    org.filter = index;
                    org.marked.clear();
                    b.cursor = 0;
                } else if matches!(command, "prev" | "next") {
                    org.filter = (org.filter
                        + if command == "next" {
                            1
                        } else {
                            FILTERS.len() - 1
                        })
                        % FILTERS.len();
                    org.marked.clear();
                    b.cursor = 0;
                } else if command == "check" || command.starts_with("check:") {
                    let n = command
                        .strip_prefix("check:")
                        .map(str::parse)
                        .transpose()?
                        .unwrap_or(at);
                    let item = org.at(n)?;
                    ensure!(!item.protected, "Resolve the proposal first");
                    let key = item.key.clone();
                    if !org.marked.remove(&key) {
                        org.marked.insert(key);
                    }
                    b.cursor = n;
                } else {
                    match command {
                        "all" => {
                            org.marked = org
                                .visible()
                                .filter(|i| !i.protected)
                                .map(|i| i.key.clone())
                                .collect()
                        }
                        "clear" => org.marked.clear(),
                        "refresh" | "archive" | "restore" | "flag" | "reviewed" => {
                            let prior = org.at(at).ok().map(|i| i.key.clone());
                            let mut copy = if command == "refresh" {
                                Library::load(config)?
                            } else {
                                library.clone()
                            };
                            if command != "refresh" {
                                let count = org.file(&mut copy, at, command)?;
                                copy.commit(config)?;
                                b.notice = format!(
                                    "Updated {count} plan{}",
                                    if count == 1 { "" } else { "s" }
                                );
                            }
                            let next = Organizer::load(config, &copy, org.filter)?;
                            b.cursor = next
                                .visible()
                                .position(|i| Some(&i.key) == prior.as_ref())
                                .unwrap_or(at.min(next.visible().count().saturating_sub(1)));
                            desk.library = copy;
                            **org = next;
                        }
                        "browse" => page(b, Page::Browse(Browser::open(&root()?, "")?)),
                        "delete" => {
                            let review = Removal::prepare(config, library, &org.targets(at)?)?;
                            page(b, Page::Delete(Box::new(review)));
                        }
                        "revise" => {
                            let item = org.at(at)?;
                            let Key::Saved(id) = item.key else {
                                anyhow::bail!("Import the plan first")
                            };
                            ensure!(
                                !item.protected && !item.filing.archived,
                                "Resolve the proposal or restore the plan first"
                            );
                            *fields = vec![input("Request", "")];
                            page(b, Page::Agent(Some(id), ChatKind::Codex));
                        }
                        "source" | "choose" => {
                            let item = org.at(at)?;
                            if command == "choose"
                                && let Key::Saved(id) = item.key
                            {
                                let entry = library.get(id)?;
                                if let Some(doc) = entry.draft.clone() {
                                    paper(b, doc, Edition::Draft(id), v.layout.narrow());
                                } else if let Some(doc) = entry.current.clone() {
                                    paper(b, doc, Edition::Current(id), v.layout.narrow());
                                } else {
                                    self.open_plan_chat(config, &open(id)?)?;
                                    return Ok(true);
                                }
                            } else {
                                let doc = documents::preview(
                                    config,
                                    item.file.as_deref().context("No source file")?,
                                )?;
                                open_file(b, doc, v.layout.narrow());
                            }
                        }
                        _ => {}
                    }
                }
                b.offset = 0;
            }
            Page::Read(doc) => {
                if command == "choose" {
                    b.expanded = !b.expanded;
                    b.offset = 0;
                } else if command == "chat"
                    && let Edition::Draft(id) = doc.edition
                {
                    let chat = open(id)?;
                    self.open_plan_chat(config, &chat)?;
                    return Ok(true);
                } else if command == "confirm" {
                    let mut copy = library.clone();
                    let id = match doc.edition {
                        Edition::Import => copy.import(doc.document.clone())?,
                        Edition::Update(id) => {
                            copy.update_from_file(id, doc.document.clone())?;
                            id
                        }
                        Edition::Draft(id) => {
                            copy.accept(id)?;
                            id
                        }
                        Edition::Current(_) | Edition::Preview => return Ok(false),
                    };
                    copy.commit(config)?;
                    b.notice = if doc.edition == Edition::Import {
                        "Plan imported"
                    } else {
                        "Plan accepted"
                    }
                    .into();
                    home(b, copy, Some(id));
                }
            }
            Page::Discard(id) if command == "confirm" => {
                let mut copy = library.clone();
                copy.discard(*id, false)?;
                copy.commit(config)?;
                b.notice = "Proposal discarded".into();
                let id = *id;
                home(b, copy, Some(id));
            }
            Page::Delete(review) if command == "keep-files" && review.can_keep => {
                review.keep_files = !review.keep_files;
                b.offset = 0;
            }
            Page::Delete(review) if command == "confirm" => {
                let copy = review.apply(config)?;
                let path = review.recovery.clone();
                home(b, copy, None);
                page(b, Page::Deleted(path));
            }
            Page::Deleted(_) if command == "plans" => home(b, Library::load(config)?, None),
            _ => {}
        }
        Ok(false)
    }
}
