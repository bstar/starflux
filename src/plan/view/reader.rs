//! The plan library and outline share the task dashboard's responsive
//! controls, but never derive a plan or a percent complete from a task list.
use super::*;
use crate::{
    categories::ChatKind,
    plan::documents::{Document, Library},
};

#[derive(Clone)]
pub struct Desk {
    pub library: Library,
    pub selector: Option<PathBuf>,
    pub monitor: crate::plans::Monitor,
    pub page: Page,
    pub history: Vec<(Page, usize)>,
}

#[derive(Clone)]
pub enum Page {
    Library,
    Agent(Option<Id>, ChatKind),
    Files(Vec<String>),
    Picking(picker::Picker),
    Browse(organizer::Browser),
    Organize(Box<organizer::Organizer>),
    Delete(Box<removal::Removal>),
    Deleted(PathBuf),
    Paste,
    Read(Box<Paper>),
    Discard(Id),
    Dashboard(dashboard::Dashboard),
    Analyze(Id, ChatKind),
    Approve(Id),
    Publish {
        id: Id,
        preview: Box<Plan>,
        added: Vec<Id>,
    },
    Assign(Launch),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Edition {
    Import,
    Current(Id),
    Update(Id),
    Preview,
    Draft(Id),
}

#[derive(Clone)]
pub struct Paper {
    pub edition: Edition,
    pub document: Document,
    sections: Vec<Section>,
    reference: Option<(usize, String)>,
}

#[derive(Clone)]
struct Section {
    name: String,
    start: usize,
    body: Vec<(Tone, String)>,
}

impl Section {
    fn new(name: &str) -> Self {
        Self {
            name: name.chars().take(160).collect(),
            start: 1,
            body: vec![],
        }
    }
}

/// Keep the original Markdown verbatim in storage. The reading copy ignores
/// presentation markup and never follows a link or executes embedded text.
impl Paper {
    pub fn new(document: Document, edition: Edition) -> Self {
        let mut sections = Vec::new();
        let mut part = Section::new("Overview");
        let mut fence = None;
        let mut size = 0;
        let mut gap = false;
        let mut heading_seen = false;
        let mut section_heading = false;
        for (n, raw) in document.markdown.lines().enumerate() {
            let s = raw.trim();
            if s.is_empty() {
                gap = true;
                continue;
            }
            if let Some(marker) = fence {
                if s.starts_with(marker) {
                    fence = None;
                    continue;
                }
            } else if s.starts_with("~~~") || s.starts_with("```") {
                fence = Some(&s[..3]);
                continue;
            } else {
                let trim = s.trim_start_matches('#');
                let level = s.len() - trim.len();
                if (1..=6).contains(&level) && trim.starts_with(' ') {
                    let heading = trim.trim().trim_end_matches('#').trim();
                    if !heading.is_empty() {
                        if !heading_seen && heading == document.title && part.body.is_empty() {
                            heading_seen = true;
                            continue;
                        }
                        if !part.body.is_empty() || section_heading {
                            sections.push(part);
                        }
                        section_heading = true;
                        heading_seen = true;
                        part = Section::new(heading);
                        part.start = n + 1;
                        size = 0;
                        gap = false;
                        continue;
                    }
                }
            }
            if size >= 8192 {
                let mut next = Section::new(&format!(
                    "{} · continued",
                    part.name.trim_end_matches(" · continued")
                ));
                next.start = n + 1;
                sections.push(std::mem::replace(&mut part, next));
                size = 0;
            }
            if gap && !part.body.is_empty() {
                part.body.push((Tone::Muted, String::new()));
            }
            gap = false;
            let (tone, text) = if fence.is_some() {
                (Tone::Muted, s.to_string())
            } else if let Some(text) = s.strip_prefix("> ") {
                (Tone::Accent, text.to_string())
            } else if let Some(text) = s.strip_prefix("- ").or_else(|| s.strip_prefix("* ")) {
                (Tone::Normal, format!("• {text}"))
            } else {
                (Tone::Normal, s.to_string())
            };
            size += s.len();
            part.body.push((tone, text));
        }
        if part.body.is_empty() && sections.is_empty() {
            part.body.push((Tone::Normal, document.title.clone()));
        }
        sections.push(part);
        Self {
            document,
            edition,
            sections,
            reference: None,
        }
    }

    pub fn cite(&mut self, line: usize) -> usize {
        let cursor = self.at_line(line);
        if let Some(text) = self.document.markdown.lines().nth(line.saturating_sub(1)) {
            self.reference = Some((line, text.trim().chars().take(360).collect()));
        }
        cursor
    }

    fn at_line(&self, line: usize) -> usize {
        self.sections
            .partition_point(|s| s.start <= line)
            .saturating_sub(1)
    }

    fn draw(&self, v: &mut View, cursor: usize) {
        let b = Button::new;
        let n = self.sections.len();
        v.subtitle = self.document.title.clone();
        v.heading = Some(format!(
            "{}    /    {} section{}",
            self.document.source,
            n,
            if n == 1 { "" } else { "s" }
        ));
        v.hint = "↑ ↓ sections   ·   Enter expand   ·   Shift+PgDn scroll   ·   Esc back".into();
        for i in v.window(n) {
            let section = &self.sections[i];
            v.rows.push(Row {
                title: section.name.clone(),
                meta: format!("Section {:02}  ·  Line {}", i + 1, section.start),
                ..Row::default()
            });
        }
        if let Some(part) = self.sections.get(cursor) {
            v.line(Tone::Title, &part.name);
            if let Some((line, text)) = &self.reference
                && self.at_line(*line) == cursor
            {
                v.line(Tone::Accent, format!("Line {line}  ·  {text}"));
            }
            for (tone, text) in &part.body {
                v.line(*tone, text);
            }
        }
        match self.edition {
            Edition::Update(_) => {
                v.buttons.push(b("Update saved plan", "confirm"));
                v.hint = "Ctrl+Enter replace saved copy   ·   Esc back".into();
            }
            Edition::Preview => {}
            Edition::Import => {
                v.buttons.push(b("Import plan", "confirm"));
                v.hint = "Review the document   ·   Ctrl+Enter import   ·   Esc cancel".into();
            }
            Edition::Draft(_) => {
                v.buttons.push(b("Accept plan", "confirm"));
                v.hint = "Ctrl+Enter accept   ·   Esc return to plans".into();
            }
            Edition::Current(_) => {}
        }
    }
}

impl Desk {
    pub fn new(library: Library) -> Self {
        Self {
            library,
            selector: None,
            monitor: Default::default(),
            page: Page::Library,
            history: vec![],
        }
    }

    pub fn title(&self) -> &'static str {
        match &self.page {
            Page::Library => "Plans",
            Page::Agent(None, _) => "Create with agent",
            Page::Agent(Some(_), _) => "Revise with agent",
            Page::Files(_) => "Import plan",
            Page::Picking(_) => "Choose a plan",
            Page::Browse(_) => "Browse plans",
            Page::Organize(_) => "Organize plans",
            Page::Delete(_) => "Review deletion",
            Page::Deleted(_) => "Deletion complete",
            Page::Paste => "Paste plan",
            Page::Read(paper) => match paper.edition {
                Edition::Import => "Review import",
                Edition::Update(_) => "Review changes",
                Edition::Preview => "Preview file",
                Edition::Current(_) => "Plan",
                Edition::Draft(_) => "Review draft",
            },
            Page::Discard(_) => "Discard proposal?",
            Page::Dashboard(_) => "Plan dashboard",
            Page::Analyze(..) => "Analyze plan",
            Page::Approve(_) => "Approve analysis?",
            Page::Publish { .. } => "Review new tasks",
            Page::Assign(_) => "Review assignment",
        }
    }

    pub fn full_width(&self) -> bool {
        match self.page {
            Page::Library => self.library.visible().next().is_none(),
            Page::Files(_)
            | Page::Read(_)
            | Page::Browse(_)
            | Page::Organize(_)
            | Page::Dashboard(_)
            | Page::Publish { .. }
            | Page::Assign(_) => false,
            _ => true,
        }
    }

    pub fn can_pair(&self) -> bool {
        matches!(self.page, Page::Library | Page::Dashboard(_))
            && self.library.visible().next().is_some()
    }

    pub fn input(&self) -> bool {
        matches!(
            self.page,
            Page::Agent(..) | Page::Files(_) | Page::Analyze(..) | Page::Assign(_)
        )
    }

    pub fn draw(
        &self,
        v: &mut View,
        state: &ProjectState,
        field: (&str, usize),
        health: &impl Fn(&Assignment) -> String,
    ) -> Result<()> {
        let b = Button::new;
        let input = |label: &str| {
            format!(
                "{label}   {}",
                crate::responsive::edit_window(field.0, field.1, v.layout.input_width(label))
            )
        };
        let desktop = !v.layout.cells && self.selector.is_some();
        v.heading = Some(v.folder.clone());
        match &self.page {
            Page::Library => {
                let count = self.library.visible().count();
                let pending = self
                    .library
                    .visible()
                    .filter(|e| {
                        e.draft.is_some() || e.analysis.draft.as_ref().is_some_and(|a| a.complete)
                    })
                    .count();
                v.tools = vec![b("Tasks", "tasks"), b("Organize", "organize")];
                if desktop {
                    v.tools
                        .extend([b("Project files", "files"), b("Paste text", "paste")]);
                    v.hint = "I STAR/FOLD   ·   F project files   ·   P paste   ·   A create   ·   O organize   ·   T tasks".into();
                } else {
                    v.hint =
                        "A create with agent   ·   I import   ·   O organize   ·   T tasks".into();
                }
                if count == 0 {
                    v.welcome = true;
                    v.heading = Some("Project direction".into());
                    v.subtitle = "What should this project achieve?".into();
                    v.line(Tone::Title, "Create with an agent");
                    v.line(
                        Tone::Normal,
                        "Discuss the goal with Codex or Claude and review the proposed plan here.",
                    );
                    v.line(Tone::Muted, "");
                    v.line(Tone::Title, "Import a plan");
                    v.line(Tone::Normal,"Choose a Markdown or text file, or paste a document. Preview the sections before saving.");
                    v.buttons = vec![b("Create with agent", "agent"), b("Import plan", "import")];
                    return Ok(());
                }
                v.tools
                    .extend([b("Import plan", "import"), b("Create with agent", "agent")]);
                v.heading = Some(format!(
                    "{count} plan{}    /    {pending} awaiting review",
                    if count == 1 { "" } else { "s" }
                ));
                v.subtitle = "Choose a plan to read its sections or work on a revision".into();
                v.hint = format!("↑ ↓ select   ·   Enter open   ·   {}", v.hint);
                for entry in self.library.visible() {
                    let origin = entry
                        .draft
                        .as_ref()
                        .or(entry.current.as_ref())
                        .map(|doc| doc.source.as_str())
                        .or_else(|| entry.author.as_ref().map(|a| a.provider.as_str()))
                        .unwrap_or("");
                    v.rows.push(Row {
                        title: entry.title().into(),
                        meta: format!("{}  ·  {origin}", entry.status(state)),
                        ..Row::default()
                    });
                }
                if let Some(entry) = self.library.visible().nth(v.selected) {
                    v.line(Tone::Accent, entry.status(state));
                    if let Some(status) = self.monitor.status.get(&entry.id) {
                        v.line(Tone::Accent, status);
                    }
                    v.line(Tone::Title, entry.title());
                    if let Some(agent) = entry.active(state) {
                        v.line(
                            Tone::Muted,
                            format!(
                                "{}   ·   Chat {}   ·   {}",
                                agent.provider,
                                agent.pane + 1,
                                health(agent)
                            ),
                        );
                    }
                    if let Some(doc) = entry.draft.as_ref().or(entry.current.as_ref()) {
                        v.line(Tone::Muted, &doc.source);
                        v.line(Tone::Normal, "");
                        for line in doc
                            .markdown
                            .lines()
                            .filter(|l| !l.trim().is_empty())
                            .take(18)
                        {
                            let text = line.trim().trim_start_matches('#').trim();
                            if text != doc.title {
                                v.line(
                                    if line.trim_start().starts_with('#') {
                                        Tone::Accent
                                    } else {
                                        Tone::Normal
                                    },
                                    text.chars().take(360).collect::<String>(),
                                );
                            }
                        }
                    } else if entry.active(state).is_some() {
                        v.line(Tone::Normal,"Continue in the planning chat. When the agent submits a draft, it will appear here for review.");
                    } else {
                        v.line(Tone::Normal,"The chat ended before a draft arrived. Start another planning chat or discard this proposal.");
                    }
                    if entry.draft.is_some() {
                        v.buttons.push(b("Review draft", "choose"));
                    }
                    if entry.current.is_some() {
                        v.buttons.push(b(
                            if entry.analysis.draft.is_some() {
                                "Review analysis"
                            } else {
                                "Dashboard"
                            },
                            "dashboard",
                        ));
                        if entry.author.is_none() {
                            v.buttons.push(b("Analyze", "analyze"));
                        }
                        v.buttons.push(b(
                            if entry.draft.is_some() {
                                "Read current"
                            } else {
                                "Read plan"
                            },
                            "current",
                        ));
                    }
                    if entry.active(state).is_some() {
                        v.buttons.push(b("Open chat", "chat"));
                    } else if entry.draft.is_none() && !entry.analysis.analyzing {
                        v.buttons.push(b(
                            if entry.current.is_some() {
                                "Revise with agent"
                            } else {
                                "Try again"
                            },
                            "revise",
                        ));
                    }
                    if entry.draft.is_some() || entry.author.is_some() {
                        v.buttons.push(b(
                            if entry.analysis.analyzing {
                                "Discard analysis"
                            } else {
                                "Discard proposal"
                            },
                            "discard",
                        ));
                    } else {
                        v.buttons.push(b("Delete…", "delete"));
                    }
                }
            }
            Page::Dashboard(_) | Page::Assign(_) => unreachable!(),
            Page::Analyze(id, provider) => {
                let entry = self.library.get(*id)?;
                v.heading = Some(format!("{}    /    Plan #{}", provider.label(), id));
                v.input = Some(input("Focus"));
                v.subtitle = "What should the agent pay special attention to?".into();
                v.line(Tone::Title, entry.title());
                v.line(Tone::Normal,"The agent reads the saved plan and project context, looks for gaps, and proposes milestones, priorities, dependencies and acceptance criteria.");
                v.line(Tone::Accent, "Review before execution");
                v.line(Tone::Normal,"You can ask for changes in chat. Approving an analysis saves the proposal. Creating tasks and launching agents are separate actions.");
                v.line(Tone::Muted,"This opens a chat with your normal permissions. Leave the focus blank for a complete review.");
                v.buttons = vec![
                    Button::switch_provider(*provider),
                    b("Cancel", "back"),
                    b("Start analysis", "confirm"),
                ];
                v.hint = "Tab change agent   ·   Ctrl+Enter start   ·   Esc cancel".into();
            }
            Page::Approve(id) => {
                let entry = self.library.get(*id)?;
                let report = entry
                    .analysis
                    .draft
                    .as_ref()
                    .context("Analysis no longer available")?;
                v.heading = Some(format!(
                    "{}    /    {}    /    {}",
                    quantity(report.tasks.len(), "task"),
                    quantity(report.gaps.len(), "gap"),
                    quantity(report.recommendations.len(), "recommendation")
                ));
                v.subtitle = entry.title().into();
                v.line(Tone::Title, "Approve this breakdown?");
                v.line(Tone::Normal, &report.summary);
                v.line(Tone::Accent, "Next step");
                v.line(Tone::Normal,"This saves the analysis. Select tasks to add to the queue afterwards. No agent will start.");
                if entry.analysis.accepted.is_some() {
                    v.line(Tone::Warning,"This replaces the earlier analysis and its gap decisions. Existing tasks, progress and assignments are preserved.");
                }
                v.buttons = vec![b("Cancel", "back"), b("Approve analysis", "confirm")];
                v.hint = "Ctrl+Enter approve   ·   Esc back".into();
            }
            Page::Publish { preview, added, .. } => {
                v.heading = Some(format!(
                    "{} including prerequisites",
                    quantity(added.len(), "new task")
                ));
                v.subtitle = "Review the additions. Existing work stays in place.".into();
                for id in added {
                    let t = preview.task(*id)?;
                    v.rows.push(Row {
                        title: t.title.clone(),
                        meta: format!("#{id}   /   {}", t.goal),
                        priority: Some(t.priority),
                        ..Row::default()
                    });
                }
                let t = preview.task(added[v.selected.min(added.len() - 1)])?;
                v.line(Tone::Title, &t.title);
                v.line(Tone::Accent, t.scope());
                v.line(Tone::Normal, &t.brief);
                if !t.needs.is_empty() {
                    v.line(Tone::Muted, format!("Requires {}", ids(&t.needs)));
                }
                if !t.hold.is_empty() {
                    v.line(Tone::Warning, &t.hold);
                }
                v.buttons = vec![
                    b("Cancel", "back"),
                    Button::new(
                        format!(
                            "Create {} task{}",
                            added.len(),
                            if added.len() == 1 { "" } else { "s" }
                        ),
                        "confirm",
                    ),
                ];
                v.hint = "Ctrl+Enter create tasks   ·   Esc cancel".into();
            }
            Page::Agent(id, provider) => {
                let item = id.map(|n| self.library.get(n)).transpose()?;
                v.heading = Some(format!("{}    /    New planning chat", provider.label()));
                v.input = Some(input("Request"));
                v.subtitle = "Enter a goal, or leave it blank to start a conversation".into();
                v.line(
                    Tone::Title,
                    if item.is_some_and(|e| e.current.is_some()) {
                        "What should change?"
                    } else {
                        "What would you like to plan?"
                    },
                );
                if let Some(entry) = item {
                    v.line(Tone::Accent, entry.title());
                }
                v.line(Tone::Normal,"Describe the outcome, constraints, and any decisions you want help with. Leave the request blank to discuss it in chat.");
                v.line(Tone::Normal, "");
                v.line(
                    Tone::Accent,
                    format!("{} will open in {}", provider.label(), v.folder),
                );
                v.line(Tone::Normal,"The agent will use project context to propose goals, milestones, risks, and success criteria. Reopen Plans to review the draft.");
                v.line(Tone::Muted,"This starts a regular chat with your usual permissions. The initial request is for planning only. Accepting a plan leaves Tasks unchanged.");
                v.buttons = vec![
                    Button::switch_provider(*provider),
                    b("Start planning", "confirm"),
                ];
                v.hint = "Tab change agent   ·   Ctrl+Enter start   ·   Esc cancel".into();
            }
            Page::Organize(org) => org.draw(v, &self.library, state, desktop)?,
            Page::Browse(browser) => browser.draw(v),
            Page::Delete(review) => review.draw(v),
            Page::Deleted(path) => {
                v.heading = Some("Recovery copies saved".into());
                v.subtitle = "Review any working tree changes in Git".into();
                v.line(Tone::Title, "Recovery folder");
                v.line(Tone::Accent, path.display().to_string());
                v.line(Tone::Normal, "Original files are under files/ with their folder structure. Saved plans use their plan numbers. Copy a file back or import its Markdown to recover a plan.");
                v.line(Tone::Muted, "Git staging, chats and Tasks are unchanged.");
                v.buttons = vec![b("Back to plans", "plans"), b("Organize", "organize")];
                v.hint = "Esc back".into();
            }
            Page::Picking(_) => {
                v.tools.clear();
                v.subtitle = "Choose a document in STAR/FOLD".into();
                v.line(Tone::Title, "Review before importing");
                v.line(Tone::Normal, "Choose one UTF-8 Markdown or text file up to 2 MiB. Files outside this project are imported as private copies.");
                v.buttons.push(b("Cancel", "back"));
                v.hint = "Esc cancel".into();
            }
            Page::Files(files) => {
                v.tools = vec![
                    b("Back", "back"),
                    b("Paste text", "paste"),
                    b(
                        if desktop {
                            "STAR/FOLD"
                        } else {
                            "Browse folders"
                        },
                        "browse",
                    ),
                ];
                v.heading = Some("Select a file, type a path, or paste a plan".into());
                v.input = Some(input("File"));
                v.subtitle = "Enter a folder-relative file path or choose below".into();
                v.hint =
                    "↑ ↓ select   ·   Enter preview   ·   Ctrl+B browse   ·   Tab paste   ·   Esc back".into();
                let needle = field.0.trim().to_lowercase();
                for file in files.iter().filter(|f| f.to_lowercase().contains(&needle)) {
                    v.rows.push(Row {
                        title: file.clone(),
                        meta: "Markdown or text".into(),
                        ..Row::default()
                    });
                }
                v.empty = "Enter the path to a .md, .markdown or .txt file".into();
                if let Some(selected) = v.rows.get(v.selected.min(v.rows.len().saturating_sub(1))) {
                    v.line(Tone::Title, selected.title.clone());
                } else {
                    v.line(Tone::Title, "Import a document");
                }
                v.line(Tone::Normal,"Select a file or type its path relative to this folder. Choose Paste text to use a plan copied from another app.");
                v.line(Tone::Normal, "");
                v.line(Tone::Muted,"Preview the document before saving. The original file stays untouched and checkboxes remain part of the text.");
                v.buttons.push(b("Preview", "choose"));
            }
            Page::Paste => {
                v.subtitle = "Paste a Markdown or plain-text document".into();
                v.line(Tone::Title, "Paste your plan here");
                v.line(Tone::Normal,"Use your terminal’s paste command. You can review the document before saving. The first heading or line becomes the title.");
                v.hint = "Paste to preview   ·   Esc back".into();
            }
            Page::Read(paper) => {
                paper.draw(v, v.selected);
                if let Edition::Draft(id) = paper.edition
                    && self.library.get(id)?.active(state).is_some()
                {
                    v.buttons.insert(0, b("Open chat", "chat"));
                }
            }
            Page::Discard(id) => {
                let entry = self.library.get(*id)?;
                v.subtitle = entry.title().into();
                v.line(Tone::Title, entry.title());
                v.line(Tone::Normal,"Discard this proposal and end its planning assignment? The chat stays open and any accepted plan stays in place.");
                v.buttons = vec![b("Cancel", "back"), b("Discard", "confirm")];
                v.hint = "Ctrl+Enter confirm   ·   Esc cancel".into();
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn outline_ignores_fenced_headings_and_keeps_prose() {
        let body = "# Direction\nWhy this matters.\n## Risks\n~~~\n## sample\n~~~\n## Success\n- Measured by sign-in time";
        let paper = Paper::new(Document::new(body, "file", None).unwrap(), Edition::Import);
        assert_eq!(
            paper
                .sections
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>(),
            ["Overview", "Risks", "Success"]
        );
        assert_eq!(paper.sections[1].body[0].1, "## sample");
        assert_eq!(paper.sections[2].body[0].1, "• Measured by sign-in time");
        assert_eq!(paper.document.markdown, body);
    }
}
