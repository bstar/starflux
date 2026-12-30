use super::*;
use crate::session_catalog::{self, Entry};

pub(super) struct Picker {
    pub items: Vec<Entry>,
    pub selected: usize,
    pub offset: usize,
    pub external: bool,
    pub loading: bool,
    pub token: Instant,
}
impl Picker {
    pub fn new(external: bool) -> Self {
        Self {
            items: vec![],
            selected: 0,
            offset: 0,
            external,
            loading: true,
            token: Instant::now(),
        }
    }
    pub fn matches(&self, query: &str) -> Vec<usize> {
        let query = query.to_lowercase();
        self.items
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                format!("{} {} {}", e.name, e.detail, e.source)
                    .to_lowercase()
                    .contains(&query)
            })
            .map(|(i, _)| i)
            .collect()
    }
    pub fn model(
        &self,
        query: &str,
        cursor: usize,
        current: &str,
        error: &str,
    ) -> crate::shelf::SessionPicker {
        let selected = self
            .selected
            .min(self.matches(query).len().saturating_sub(1));
        crate::shelf::SessionPicker {
            query: query.into(),
            cursor,
            external: self.external,
            selected,
            selected_default: self
                .matches(query)
                .get(selected)
                .is_some_and(|i| self.items[*i].is_default),
            offset: self.offset.min(selected),
            status: if !error.is_empty() {
                error.into()
            } else if self.loading {
                "Loading sessions…".into()
            } else {
                format!("{} sessions", self.matches(query).len())
            },
            rows: self
                .matches(query)
                .into_iter()
                .map(|i| {
                    let e = &self.items[i];
                    (
                        i,
                        format!("{}{}", if e.id == current { "● " } else { "" }, e.name),
                        format!(
                            "{}{} · {}",
                            if e.is_default { "Default · " } else { "" },
                            e.source,
                            e.detail
                        ),
                    )
                })
                .collect(),
        }
    }
}
impl Workspace {
    pub(super) fn refresh_session_default(&mut self) -> Result<()> {
        let default = session_catalog::default_id()?;
        if let Some(picker) = self.modal.as_mut().and_then(|m| m.sessions.as_mut()) {
            for entry in &mut picker.items {
                entry.is_default =
                    !picker.external && default.as_deref() == Some(entry.id.as_str());
            }
        }
        Ok(())
    }
    pub(super) fn load_session_entries(&mut self, external: bool) {
        let Some(modal) = self.modal.as_mut() else {
            return;
        };
        let picker = Picker::new(external);
        let token = picker.token;
        modal.kind = Prompt::Sessions(external);
        modal.sessions = Some(picker);
        modal.error.clear();
        modal.fields[0].1 = TextInput::single().with_max_chars(256);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = if external {
                Ok(session_catalog::external())
            } else {
                session_catalog::list()
            };
            let _ = tx.send(Event::SessionEntries(
                token,
                result.map_err(|e| format!("{e:#}")),
            ));
        });
    }
    pub(super) fn session_model(&self) -> Option<crate::shelf::SessionPicker> {
        let m = self.modal.as_ref()?;
        Some(m.sessions.as_ref()?.model(
            m.fields[0].1.text(),
            m.fields[0].1.cursor(),
            &session_catalog::group(self.session_folder()),
            &m.error,
        ))
    }
    pub(super) fn choose_session_row(&mut self, delta: isize) {
        let (width, height) = if self.cells {
            self.cell_session_area()
        } else {
            (self.viewport.width as u16, self.viewport.height as u16)
        };
        let rows = crate::responsive::session_rows(width, height, self.cells);
        if let Some(m) = self.modal.as_mut()
            && let Some(p) = m.sessions.as_mut()
        {
            let count = p.matches(m.fields[0].1.text()).len();
            p.selected = p
                .selected
                .min(count.saturating_sub(1))
                .saturating_add_signed(delta)
                .min(count.saturating_sub(1));
            if p.selected < p.offset {
                p.offset = p.selected;
            }
            if p.selected >= p.offset + rows {
                p.offset = p.selected + 1 - rows;
            }
        }
    }
    /// The menu of one session in the dropdown, beside its row: open,
    /// rename, delete and the default, as the keys give them.
    fn session_menu(&mut self, index: usize) -> Result<()> {
        let (width, height) = (self.viewport.width as u16, self.viewport.height as u16);
        let modal = self
            .modal
            .as_mut()
            .context("Open the session manager first")?;
        let picker = modal
            .sessions
            .as_mut()
            .context("Open the session manager first")?;
        let indices = picker.matches(modal.fields[0].1.text());
        let position = indices
            .iter()
            .position(|i| *i == index)
            .context("Session is not in the filtered list")?;
        let entry = picker
            .items
            .get(index)
            .context("Session no longer exists")?
            .clone();
        picker.selected = position;
        let shown = position - picker.offset.min(position);
        let row = crate::shelf::SessionDropdown::new(width, height, picker.external, indices.len())
            .row(shown);
        let item = |label: &str, hint: &str, action: &str| crate::shelf::MenuItem {
            label: label.into(),
            hint: hint.into(),
            action: action.into(),
        };
        self.context_menu = Some(crate::shelf::ContextMenu {
            position: [row.x + row.width - 8, row.y + 8],
            title: entry.name,
            subtitle: format!("{} · {}", entry.source, entry.detail),
            items: vec![
                item("Open", "Enter", "sessions:choose"),
                item("Rename…", "F2", "sessions:rename"),
                item("Delete…", "Del", "sessions:delete"),
                item(
                    if entry.is_default {
                        "Clear default"
                    } else {
                        "Make default"
                    },
                    "",
                    "sessions:default",
                ),
            ],
            selected: Some(0),
        });
        Ok(())
    }
    pub(super) fn session_action(&mut self, action: &str) -> Result<bool> {
        match action {
            "sessions:open" => {
                self.open_prompt(Prompt::Sessions(false));
                return Ok(true);
            }
            "sessions:import" => {
                self.open_prompt(Prompt::Sessions(true));
                return Ok(true);
            }
            "sessions:new" => {
                self.open_prompt(Prompt::NewSession);
                return Ok(true);
            }
            "sessions:up" => {
                self.choose_session_row(-1);
                return Ok(true);
            }
            "sessions:down" => {
                self.choose_session_row(1);
                return Ok(true);
            }
            _ => {}
        }
        if let Some(index) = action.strip_prefix("sessions:more:") {
            return self.session_menu(index.parse()?).map(|()| true);
        }
        if action == "sessions:choose"
            || action == "sessions:delete"
            || action == "sessions:rename"
            || action == "sessions:default"
            || action.starts_with("sessions:row:")
            || action.starts_with("sessions:pick:")
        {
            let modal = self
                .modal
                .as_mut()
                .context("Open the session manager first")?;
            let picker = modal
                .sessions
                .as_mut()
                .context("Open the session manager first")?;
            if picker.loading {
                return Ok(true);
            }
            let indices = picker.matches(modal.fields[0].1.text());
            let index = if let Some(index) = action
                .strip_prefix("sessions:row:")
                .or_else(|| action.strip_prefix("sessions:pick:"))
            {
                index.parse::<usize>()?
            } else {
                *indices
                    .get(picker.selected.min(indices.len().saturating_sub(1)))
                    .context("No session selected")?
            };
            if action.starts_with("sessions:row:") || action.starts_with("sessions:pick:") {
                picker.selected = indices
                    .iter()
                    .position(|i| *i == index)
                    .context("Session is not in the filtered list")?;
            }
            // A row selects in the dialog; in the dropdown a pick opens.
            if action.starts_with("sessions:row:") {
                return Ok(true);
            }
            let entry = picker
                .items
                .get(index)
                .context("Session no longer exists")?
                .clone();
            if action == "sessions:default" {
                ensure!(
                    !picker.external,
                    "Import a session before making it the default"
                );
                let id = (session_catalog::default_id()?.as_deref() != Some(entry.id.as_str()))
                    .then_some(entry.id.as_str());
                session_catalog::set_default(id)?;
                for item in &mut picker.items {
                    item.is_default = id == Some(item.id.as_str());
                }
                modal.error = if id.is_some() {
                    "Default session saved"
                } else {
                    "Default session cleared"
                }
                .into();
            } else if matches!(action, "sessions:delete" | "sessions:rename") {
                ensure!(
                    !picker.external,
                    "Import the session before managing its STAR/FLUX copy"
                );
                self.open_prompt(if action == "sessions:rename" {
                    Prompt::RenameSession(entry.id, entry.name)
                } else {
                    Prompt::DeleteSession(entry.id)
                });
            } else if picker.external {
                picker.loading = true;
                picker.token = Instant::now();
                let token = picker.token;
                modal.error = "Importing existing terminals…".into();
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(Event::SessionImported(
                        token,
                        session_catalog::import(&entry)
                            .map(Box::new)
                            .map_err(|e| format!("{e:#}")),
                    ));
                });
            } else {
                let config = session_catalog::projects()
                    .into_iter()
                    .find(|p| Some(&p.workspace) == entry.project.as_ref())
                    .context("Session no longer exists")?;
                self.modal = None;
                self.open_session(config)?;
            }
            return Ok(true);
        }
        Ok(false)
    }
    pub(super) fn open_session(&mut self, config: Config) -> Result<()> {
        let config = crate::folders::for_view(config);
        self.release();
        self.save();
        self.navigation.save(&self.navigation_scope)?;
        self.states
            .insert(self.config.workspace.clone(), self.state.clone());
        for stopped in self.session_monitors.values() {
            stopped.store(true, Ordering::Release);
        }
        self.session_monitors.clear();
        self.registered.clear();
        self.session_epochs.clear();
        self.launched.clear();
        self.health.clear();
        self.terminals.clear();
        self.close_audio();
        self.active_app = None;
        self.projects = project_state::catalog(&config);
        self.state = ProjectState::load_view(&config, &self.controller_id)?;
        self.navigation_scope = format!(
            "{}-{}",
            self.controller_id,
            session_catalog::view_group(&config)
        );
        self.navigation =
            crate::navigation::Navigation::load_view(&config, &self.navigation_scope, &[])?;
        self.navigation.reveal_session(&config);
        self.navigation.filter_open(&mut self.projects);
        self.navigation.sort(&mut self.projects);
        self.config = config;
        self.reload_categories();
        self.appearance = crate::settings::Settings::appearance()?;
        self.project_offset = 0;
        self.native_layout_key.clear();
        self.context_menu = None;
        if !self.app_view_available && self.state.space == Space::Apps {
            self.state.space = Space::Terminals;
        }
        self.ensure_sessions();
        self.reconnect_saved_apps();
        self.layout();
        self.save();
        self.note("Session opened / existing terminals retained".into());
        Ok(())
    }
    pub(super) fn delete_session(&mut self, id: &str) -> Result<()> {
        if session_catalog::group(&self.config) == id {
            let fallback = session_catalog::list()?
                .into_iter()
                .find(|e| e.id != id)
                .and_then(|e| {
                    session_catalog::projects()
                        .into_iter()
                        .find(|p| Some(&p.workspace) == e.project.as_ref())
                });
            let fallback = match fallback {
                Some(c) => c,
                None => session_catalog::create(
                    "New session",
                    &std::env::current_dir()?.to_string_lossy(),
                    &self.config.theme,
                )?,
            };
            self.open_session(fallback)?;
        }
        let id = id.to_owned();
        let presenting = self.controller_id.clone();
        let fallback = self.config.clone();
        let tx = self.tx.clone();
        self.note("Deleting session…".into());
        std::thread::spawn(move || {
            let _ = tx.send(Event::SessionDeleted(
                session_catalog::delete(&id, &presenting, &fallback).map_err(|e| format!("{e:#}")),
            ));
        });
        Ok(())
    }
}
