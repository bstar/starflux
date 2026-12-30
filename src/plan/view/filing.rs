//! Presentation of the folder browser and plan organizer. All file and Git
//! inspection happens on navigation, never in the render loop.
use super::super::{
    documents::Library,
    organizer::{Browser, FILTERS, Key, Organizer, REVIEW_DAYS},
    removal::Removal,
};
use super::*;

impl Browser {
    pub(super) fn draw(&self, v: &mut View) {
        let b = Button::new;
        let root = self.directory.is_empty();
        v.heading = Some(if root {
            v.folder.clone()
        } else {
            format!("{}    /    {}", v.folder, self.directory)
        });
        v.subtitle = if self.limited {
            "Large directory · type a path in Import to reach other files"
        } else {
            "Choose a folder or preview a Markdown or text file"
        }
        .into();
        v.hint = "Enter or → open   ·   ← parent folder   ·   Esc back".into();
        v.empty = "No plans or subfolders here".into();
        v.tools.push(b("Back to import", "files"));
        if !root {
            v.tools.push(b("Up a folder", "parent"));
        }
        for (dir, file) in &self.items {
            let name = Path::new(file)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            v.rows.push(Row {
                title: if *dir {
                    format!("{name}/")
                } else {
                    name.into_owned()
                },
                meta: if *dir {
                    "Folder"
                } else if organizer::likely(file) {
                    "Possible plan"
                } else {
                    "Document"
                }
                .into(),
                ..Row::default()
            });
        }
        if let Some((dir, file)) = self.items.get(v.selected) {
            v.line(Tone::Accent, if *dir { "Folder" } else { "File" });
            v.line(Tone::Title, file);
            v.line(
                Tone::Normal,
                if *dir {
                    "Open this folder to see its subfolders and documents."
                } else {
                    "Review the document before importing. The original stays in place."
                },
            );
            v.buttons
                .push(b(if *dir { "Open folder" } else { "Preview" }, "choose"));
        } else {
            v.line(Tone::Title, "Choose another folder");
            v.line(
                Tone::Muted,
                "The browser lists folders and regular .md, .markdown and .txt files.",
            );
        }
    }
}

impl Organizer {
    pub(super) fn draw(
        &self,
        v: &mut View,
        library: &Library,
        state: &ProjectState,
        desktop: bool,
    ) -> Result<()> {
        let b = Button::new;
        v.organizing = true;
        v.counts = (0..FILTERS.len())
            .map(|f| self.items.iter().filter(|i| i.matches(f)).count())
            .collect();
        v.filter = self.filter;
        let n = self.marked.len();
        let selected = if n == 0 {
            "Select plans to act on several at once".into()
        } else {
            format!("{n} selected")
        };
        v.heading = Some(format!("{selected}    /    {} due for review", v.counts[1]));
        v.subtitle = "Saved plans and possible plan files in this folder".into();
        v.hint = "Space select   ·   Tab filter   ·   Enter read   ·   B browse   ·   Del review deletion   ·   Esc back".into();
        v.empty = match self.filter {
            1 => "No plans need review",
            2 => "No saved plans here",
            3 => "No matching plan files",
            4 => "No archived plans",
            _ => "No active plans. Browse folders or check Archived.",
        }
        .into();
        v.tools = vec![
            b("Plans", "back"),
            b("Refresh", "refresh"),
            b(
                if desktop {
                    "Browse in STAR/FOLD"
                } else {
                    "Browse"
                },
                "browse",
            ),
        ];
        let mut available = 0;
        for i in self.visible() {
            let source = match (&i.key, &i.file) {
                (Key::Saved(_), Some(file)) => format!("Saved · {file}"),
                (Key::Saved(_), None) => "Saved plan".into(),
                (_, Some(file)) => file.clone(),
                _ => String::new(),
            };
            if !i.protected {
                available += 1;
            }
            v.rows.push(Row {
                title: i.title.clone(),
                meta: format!("{}  ·  {source}", i.status()),
                checked: (!i.protected).then(|| self.marked.contains(&i.key)),
                ..Row::default()
            });
        }
        if n > 0 {
            v.tools.push(b("Clear selection", "clear"));
        } else if available > 0 {
            v.tools.push(b("Select all", "all"));
        }
        let Ok(i) = self.at(v.selected) else {
            v.line(Tone::Title, "Review project plans");
            v.line(Tone::Normal,format!("Plans flagged for review, missing or changed files and plans untouched for {REVIEW_DAYS} days appear in Needs review."));
            v.line(
                Tone::Muted,
                "Archiving hides a plan from active lists. Restore it at any time from Archived.",
            );
            return Ok(());
        };
        v.line(
            if i.reason().is_some() {
                Tone::Warning
            } else {
                Tone::Accent
            },
            i.status(),
        );
        v.line(Tone::Title, &i.title);
        if let Some(file) = &i.file {
            v.line(Tone::Muted, file);
        }
        if let Some(days) = i.age {
            let action = if i.filing.reviewed_at > 0 {
                "Reviewed"
            } else {
                "Last modified"
            };
            let when = match days {
                0 => "today".into(),
                1 => "yesterday".into(),
                _ => format!("{days} days ago"),
            };
            v.line(Tone::Normal, format!("{action} {when}"));
        }
        if i.changed {
            v.line(
                Tone::Warning,
                "The file has changed. Review the latest contents before updating the saved plan.",
            );
        } else if i.reason() == Some("Review due") {
            v.line(
                Tone::Warning,
                format!("Review suggested after {REVIEW_DAYS} days."),
            );
        } else if i.protected {
            v.line(
                Tone::Normal,
                "Open Plans to finish the draft or discard the proposal before filing it.",
            );
        } else if i.filing.archived {
            v.line(
                Tone::Normal,
                "Restore this plan to return it to the active list.",
            );
        }
        if let Key::Saved(id) = i.key {
            let e = library.get(id)?;
            if let Some(doc) = e.draft.as_ref().or(e.current.as_ref()) {
                v.buttons.push(b(
                    if e.draft.is_some() {
                        "Review draft"
                    } else {
                        "Read plan"
                    },
                    "choose",
                ));
                v.line(Tone::Normal, "");
                for line in doc
                    .markdown
                    .lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .take(10)
                {
                    let line = line.trim_start_matches('#').trim();
                    if line != doc.title {
                        v.line(Tone::Normal, line.chars().take(300).collect::<String>());
                    }
                }
                if i.changed && i.stamp.is_some() {
                    v.buttons.push(b("Review file", "source"));
                }
                if n == 0 && !i.protected && !i.filing.archived {
                    v.buttons.push(b("Revise with agent", "revise"));
                }
            } else if e.active(state).is_some() {
                v.buttons.push(b("Open chat", "choose"));
            }
        } else {
            v.buttons.push(b("Preview", "choose"));
            v.line(Tone::Normal, "");
            v.line(
                Tone::Normal,
                "This file has not been imported. Preview it to read or save a copy in Plans.",
            );
            v.line(
                Tone::Muted,
                "Archive hides the suggestion. Delete removes the file after confirmation.",
            );
        }
        if n > 0 || !i.protected {
            if self.filter == 4 {
                v.buttons.push(b("Restore", "restore"));
            } else {
                v.buttons.extend([
                    b("Needs review", "flag"),
                    b("Mark current", "reviewed"),
                    b("Archive", "archive"),
                ]);
            }
            v.buttons.push(b("Delete…", "delete"));
        }
        Ok(())
    }
}

impl Removal {
    pub(super) fn draw(&self, v: &mut View) {
        let b = Button::new;
        let files = if self.keep_files { 0 } else { self.files.len() };
        let plans = self.saved.len();
        v.heading = Some(format!(
            "{} saved plan{}    /    {} file{}",
            plans,
            if plans == 1 { "" } else { "s" },
            files,
            if files == 1 { "" } else { "s" }
        ));
        v.subtitle = if files > 0 {
            "Delete the listed files from the working tree?"
        } else {
            "Delete the listed saved plans?"
        }
        .into();
        v.hint = "Ctrl+Enter confirm   ·   Esc cancel   ·   ↑ ↓ scroll".into();
        if files > 0 {
            v.line(
                Tone::Warning,
                "Files will be removed from disk. Git staging and commits stay unchanged.",
            );
        } else if !self.files.is_empty() {
            v.line(Tone::Success, "The original files will stay in place.");
        }
        v.line(
            Tone::Normal,
            "STAR/FLUX saves a private recovery copy first. Tasks and chats stay in place.",
        );
        if files > 0 {
            v.line(Tone::Title, "Files to delete");
            for source in &self.files {
                v.line(Tone::Normal, &source.file);
                v.line(
                    if source.git.starts_with("Matches Git") {
                        Tone::Success
                    } else {
                        Tone::Warning
                    },
                    &source.git,
                );
            }
        }
        if plans > 0 {
            v.line(Tone::Title, "Saved plans to delete");
            for (id, title) in &self.saved {
                v.line(Tone::Normal, format!("#{id}   {title}"));
            }
        }
        v.line(Tone::Muted, "Recovery folder");
        v.line(Tone::Accent, self.recovery.display().to_string());
        v.buttons.push(b("Cancel", "back"));
        if self.can_keep && !self.files.is_empty() {
            v.buttons.push(b(
                if self.keep_files {
                    "Also delete files"
                } else {
                    "Keep files"
                },
                "keep-files",
            ));
        }
        v.buttons.push(b(
            if files == 1 {
                "Delete file"
            } else if files > 1 {
                "Delete files"
            } else if plans == 1 {
                "Delete plan"
            } else {
                "Delete plans"
            },
            "confirm",
        ));
    }
}
