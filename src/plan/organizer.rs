//! A folder can contain both saved plans and old proposals that have never
//! been imported. Opening the organizer only reads the folder. File labels
//! live with the library and never rewrite a project's Markdown.
use super::documents::{self, Library};
use super::*;
use std::{
    os::unix::fs::MetadataExt,
    time::{SystemTime, UNIX_EPOCH},
};

const DAY: u64 = 86_400;
pub const REVIEW_DAYS: u64 = 90;
pub const FILTERS: [&str; 5] = ["All", "Needs review", "Saved", "Files", "Archived"];

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Stamp {
    pub device: u64,
    pub inode: u64,
    pub size: u64,
    pub time: i64,
    nanos: i64,
}

impl From<&fs::Metadata> for Stamp {
    fn from(m: &fs::Metadata) -> Self {
        Self {
            device: m.dev(),
            inode: m.ino(),
            size: m.len(),
            time: m.mtime(),
            nanos: m.mtime_nsec(),
        }
    }
}

#[derive(Debug, Default, Clone, Copy, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Filing {
    pub archived: bool,
    pub flagged: bool,
    pub reviewed_at: u64,
    pub reviewed_file: Option<Stamp>,
}

impl Filing {
    pub fn mark_current(&mut self, stamp: Option<Stamp>) {
        self.flagged = false;
        self.reviewed_at = now();
        self.reviewed_file = stamp;
    }
}

pub fn likely(file: &str) -> bool {
    let path = Path::new(file);
    if path
        .parent()
        .and_then(Path::file_name)
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("plans"))
    {
        return true;
    }
    let stem = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    stem.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| {
            matches!(
                word,
                "plan"
                    | "plans"
                    | "planning"
                    | "roadmap"
                    | "roadmaps"
                    | "goal"
                    | "goals"
                    | "strategy"
                    | "vision"
                    | "milestone"
                    | "milestones"
                    | "proposal"
                    | "proposals"
            )
        })
}

/// Names are always relative to the folder, including in nested repositories.
#[derive(Clone, Hash)]
pub struct Browser {
    pub directory: String,
    pub items: Vec<(bool, String)>,
    pub limited: bool,
}

impl Browser {
    pub fn open(root: &Path, directory: &str) -> Result<Self> {
        let path = root.join(directory);
        ensure!(
            relative(directory)
                && plain(directory, 512)
                && directory.split('/').all(|s| !folders::skip(s))
                && path.canonicalize().context("Folder is unavailable")? == path,
            "Choose a project folder without symbolic links"
        );
        let mut items = Vec::new();
        let mut limited = false;
        for (i, entry) in fs::read_dir(&path)?.enumerate() {
            if i >= 8192 {
                limited = true;
                break;
            }
            let Ok(entry) = entry else { continue };
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if folders::skip(&name)
                || !(kind.is_dir() || kind.is_file() && documents::supported(Path::new(&name)))
            {
                continue;
            }
            let file = if directory.is_empty() {
                name
            } else {
                format!("{directory}/{name}")
            };
            if plain(&file, 512) {
                items.push((kind.is_dir(), file));
            }
        }
        items.sort_by_cached_key(|(dir, name)| (!*dir, name.to_lowercase()));
        Ok(Self {
            directory: directory.into(),
            items,
            limited,
        })
    }

    pub fn parent(&self, root: &Path) -> Result<(Self, usize)> {
        let directory = Path::new(&self.directory)
            .parent()
            .and_then(Path::to_str)
            .context("Already at the project root")?;
        let parent = Self::open(root, directory)?;
        let at = parent
            .items
            .iter()
            .position(|(_, name)| name == &self.directory)
            .unwrap_or(0);
        Ok((parent, at))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Key {
    Saved(Id),
    File(String),
}

#[derive(Clone, Hash)]
pub struct Item {
    pub key: Key,
    pub title: String,
    pub file: Option<String>,
    pub stamp: Option<Stamp>,
    pub filing: Filing,
    pub changed: bool,
    pub protected: bool,
    pub age: Option<u64>,
}

impl Item {
    pub fn reason(&self) -> Option<&'static str> {
        if self.file.is_some() && self.stamp.is_none() {
            Some("File unavailable")
        } else if self.filing.flagged {
            Some("Needs review")
        } else if self.changed {
            Some("File changed")
        } else if self.age.is_some_and(|days| days >= REVIEW_DAYS) {
            Some("Review due")
        } else {
            None
        }
    }

    pub fn status(&self) -> &'static str {
        if self.filing.archived {
            "Archived"
        } else if self.protected {
            "Proposal"
        } else {
            self.reason().unwrap_or(if self.filing.reviewed_at == 0 {
                "Unreviewed"
            } else {
                "Current"
            })
        }
    }

    pub fn matches(&self, filter: usize) -> bool {
        if self.filing.archived {
            return filter == 4;
        }
        match filter {
            0 => true,
            1 => self.reason().is_some(),
            2 => matches!(self.key, Key::Saved(_)),
            3 => self.file.is_some(),
            _ => false,
        }
    }

    fn age(filing: Filing, stamp: Option<Stamp>) -> Option<u64> {
        let from = if filing.reviewed_at != 0 {
            filing.reviewed_at
        } else {
            u64::try_from(stamp?.time).ok()?
        };
        Some(now().saturating_sub(from) / DAY)
    }
}

pub(super) fn file_stamp(root: &Path, file: &str) -> Option<Stamp> {
    let path = root.join(file);
    if !relative(file) || !documents::supported(&path) || path.canonicalize().ok()? != path {
        return None;
    }
    let m = path.symlink_metadata().ok()?;
    m.is_file().then(|| Stamp::from(&m))
}

#[derive(Default, Clone, Hash)]
pub struct Organizer {
    pub items: Vec<Item>,
    pub marked: BTreeSet<Key>,
    pub filter: usize,
}

impl Organizer {
    pub fn load(config: &Config, library: &Library, filter: usize) -> Result<Self> {
        let root = folders::root(config).context("Open a folder first")?;
        Ok(Self::collect(
            &root,
            library,
            documents::sources(config)?,
            filter,
        ))
    }

    pub fn collect(root: &Path, library: &Library, sources: Vec<String>, filter: usize) -> Self {
        let mut items = Vec::new();
        for e in &library.entries {
            let file = e.file();
            let stamp = file.and_then(|f| file_stamp(root, f));
            let changed = if let (Some(f), Some(s), Some(current)) =
                (file, stamp, e.current.as_ref())
            {
                if let Some(previous) = e.filing.reviewed_file {
                    previous != s
                } else {
                    !documents::read_document(root, f).is_ok_and(|d| d.markdown == current.markdown)
                }
            } else {
                false
            };
            items.push(Item {
                key: Key::Saved(e.id),
                title: e.title().into(),
                file: file.map(str::to_owned),
                stamp,
                filing: e.filing,
                changed,
                protected: e.author.is_some(),
                age: Item::age(e.filing, stamp),
            });
        }
        let mut seen = BTreeSet::new();
        for file in sources
            .iter()
            .filter(|p| likely(p))
            .chain(library.files.keys())
        {
            if library.linked(file).is_some() || !seen.insert(file) {
                continue;
            }
            let Some(stamp) = file_stamp(root, file) else {
                continue;
            };
            let filing = library.files.get(file).copied().unwrap_or_default();
            let changed = filing.reviewed_file.is_some_and(|old| old != stamp);
            let title = Path::new(file)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            items.push(Item {
                key: Key::File(file.clone()),
                title,
                file: Some(file.clone()),
                stamp: Some(stamp),
                filing,
                changed,
                protected: false,
                age: Item::age(filing, Some(stamp)),
            });
        }
        items.sort_by_key(|i| (i.reason().is_none(), std::cmp::Reverse(i.age)));
        Self {
            items,
            filter,
            marked: BTreeSet::new(),
        }
    }

    pub fn visible(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(|i| i.matches(self.filter))
    }

    pub fn at(&self, at: usize) -> Result<&Item> {
        self.visible().nth(at).context("Choose a plan first")
    }

    pub fn targets(&self, at: usize) -> Result<Vec<&Item>> {
        let items = if self.marked.is_empty() {
            vec![self.at(at)?]
        } else {
            self.visible()
                .filter(|i| self.marked.contains(&i.key))
                .collect()
        };
        ensure!(
            !items.is_empty() && items.iter().all(|i| !i.protected),
            "Resolve the planning chat or draft before organizing this plan"
        );
        Ok(items)
    }

    pub fn file(&self, library: &mut Library, at: usize, action: &str) -> Result<usize> {
        let items = self.targets(at)?;
        for item in &items {
            let filing = match &item.key {
                Key::Saved(id) => &mut library.get_mut(*id)?.filing,
                Key::File(path) => library.files.entry(path.clone()).or_default(),
            };
            match action {
                "archive" => filing.archived = true,
                "restore" => filing.archived = false,
                "flag" => filing.flagged = true,
                "reviewed" => filing.mark_current(item.stamp),
                _ => anyhow::bail!("Unknown plan action"),
            }
        }
        Ok(items.len())
    }
}

#[cfg(test)]
mod tests {
    use super::documents::Document;
    use super::*;
    #[test]
    fn nested_browser_stays_inside_root_and_skips_generated_content() -> Result<()> {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        fs::create_dir_all(root.join("specs/milestones"))?;
        fs::create_dir_all(root.join("node_modules"))?;
        fs::create_dir_all(root.join(".git"))?;
        fs::write(root.join("specs/milestones/Europe.MD"), "# Europe")?;
        fs::write(root.join("file.txt"), "Example")?;
        fs::write(root.join("code.rs"), "")?;
        symlink("specs", root.join("alias"))?;
        symlink("file.txt", root.join("other.txt"))?;
        assert_eq!(
            Browser::open(&root, "")?.items,
            [(true, "specs".into()), (false, "file.txt".into())]
        );
        let child = Browser::open(&root, "specs/milestones")?;
        assert_eq!(child.items, [(false, "specs/milestones/Europe.MD".into())]);
        let (parent, at) = child.parent(&root)?;
        assert_eq!(parent.directory, "specs");
        assert_eq!(at, 0);
        for path in ["..", "alias", "../specs", ".git", "node_modules", "/"] {
            assert!(Browser::open(&root, path).is_err(), "{path}");
        }
        Ok(())
    }

    #[test]
    fn saved_files_are_listed_once_and_review_tracks_changes() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let source = "PLAN.md";
        fs::write(root.join(source), "# A")?;
        fs::write(root.join("PROPOSAL.md"), "# C")?;
        let sources = vec![source.into(), "PROPOSAL.md".into(), "planet.md".into()];
        let mut library: Library = serde_json::from_str(
            r##"{"revision":0,"last_id":1,"entries":[{"id":1,"current":{"title":"A","source":"PLAN.md","markdown":"# A"}}]}"##,
        )?;
        let collect = |l: &Library, f| Organizer::collect(root, l, sources.clone(), f);
        assert_eq!(collect(&library, 0).visible().count(), 2);
        assert_eq!(collect(&library, 1).visible().count(), 0);
        assert!(!likely("docs/planet.md"));
        assert!(likely("plans/new-concept.md"));
        assert!(likely("STARFLEET-UPSTREAM-PROPOSAL.md"));
        fs::write(root.join(source), "# B")?;
        let changed = collect(&library, 1);
        assert_eq!(changed.at(0)?.reason(), Some("File changed"));
        changed.file(&mut library, 0, "reviewed")?;
        assert_eq!(collect(&library, 1).visible().count(), 0);
        assert_eq!(library.get(1)?.title(), "A");
        library.update_from_file(1, Document::new("# B", source, None)?)?;
        assert_eq!(library.get(1)?.title(), "B");
        let mut all = collect(&library, 0);
        all.marked = all.visible().map(|i| i.key.clone()).collect();
        assert_eq!(all.file(&mut library, 0, "flag")?, 2);
        assert_eq!(collect(&library, 1).visible().count(), 2);
        all.file(&mut library, 0, "archive")?;
        assert_eq!(library.visible().count(), 0);
        assert_eq!(collect(&library, 0).visible().count(), 0);
        let mut archived = collect(&library, 4);
        archived.marked = archived.visible().map(|i| i.key.clone()).collect();
        assert_eq!(archived.file(&mut library, 0, "restore")?, 2);
        assert_eq!(library.visible().count(), 1);
        let e = library.get_mut(1)?;
        e.filing.flagged = false;
        e.filing.reviewed_at = now() - REVIEW_DAYS * DAY;
        assert_eq!(collect(&library, 2).at(0)?.reason(), Some("Review due"));
        fs::remove_file(root.join(source))?;
        assert_eq!(
            collect(&library, 2).at(0)?.reason(),
            Some("File unavailable")
        );
        Ok(())
    }
}
