//! The desktop opens STAR/FOLD directly. Keep the path form underneath for
//! cancellation, manual entry and retry without losing a typed path.
use super::*;
use crate::fold_picker::{self, Kind, Picker};
use std::{
    path::{Path, PathBuf},
    task::Poll,
};

pub(super) struct FolderSelector {
    program: PathBuf,
    pending: Option<Picker>,
}

impl FolderSelector {
    pub(super) fn new(program: PathBuf) -> Self {
        Self {
            program,
            pending: None,
        }
    }
}

impl Workspace {
    // Only a local native viewer owns the display. A shared controller can
    // also inherit the host's desktop environment.
    pub(super) fn owns_desktop(&self, config: &Config) -> bool {
        self.native_pointers
            && !self.cells
            && self.controller_id != self.workspace_id
            && config.host.is_none()
    }

    pub(super) fn desktop_picker(&self, config: &Config) -> Option<PathBuf> {
        self.owns_desktop(config)
            .then(fold_picker::desktop)
            .flatten()
    }

    pub(super) fn open_folder_dialog(&mut self) {
        if !matches!(self.modal.as_ref().map(|m| &m.kind), Some(Prompt::Project)) {
            self.open_prompt(Prompt::Project);
        }
        self.browse_project_folder();
    }

    pub(super) fn browse_project_folder(&mut self) {
        let Some(Modal {
            folder_selector: Some(selector),
            fields,
            error,
            ..
        }) = &mut self.modal
        else {
            return;
        };
        if selector.pending.is_some() {
            return;
        }
        let home = home_path("~");
        // Opening a child of a registered folder reuses that folder. Start
        // alongside the current project so siblings are one click away.
        let start = home_path(fields[0].1.text().trim());
        let folder = if start.is_absolute() && start.is_dir() {
            start
        } else {
            crate::folders::root(&self.config)
                .filter(|dir| dir != &home)
                .and_then(|dir| dir.parent().map(Path::to_path_buf))
                .filter(|dir| dir.parent().is_some() && dir.is_dir())
                .unwrap_or(home)
        };
        error.clear();
        match Picker::start(&selector.program, &folder, Kind::Directory) {
            Ok(request) => selector.pending = Some(request),
            Err(e) => *error = format!("{e:#}"),
        }
    }

    pub(super) fn poll_project_folder(&mut self) {
        let Some(Modal {
            folder_selector: Some(selector),
            error,
            ..
        }) = &mut self.modal
        else {
            return;
        };
        let Some(request) = &mut selector.pending else {
            return;
        };
        let Poll::Ready(result) = request.poll() else {
            return;
        };
        selector.pending = None;
        match result {
            Ok(None) => {}
            Err(e) => *error = format!("{e:#}"),
            Ok(Some(path)) => {
                let mut modal = self.modal.take().unwrap();
                if let Err(e) = self.open_project_folder(&path) {
                    modal.error = format!("{e:#}");
                    self.modal = Some(modal);
                } else {
                    self.focus_terminals();
                }
            }
        }
    }

    pub(super) fn open_project_folder(&mut self, path: &Path) -> Result<()> {
        let config = crate::folders::open(&self.config, path)?;
        self.navigation
            .collapsed_categories
            .remove(&config.workspace);
        self.reopen_project(config)?;
        self.set_space(Space::Agent);
        Ok(())
    }
}
