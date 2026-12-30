//! Folder and session rows for both presentations.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub const UNASSIGNED: &str = "uncategorized";
pub const HEADER_PADDING: u16 = 6;
pub const HEADER_HEIGHT: u16 = 32 + HEADER_PADDING * 2;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatKind {
    Codex,
    Claude,
    Terminal,
}

impl ChatKind {
    pub const ALL: [Self; 3] = [Self::Codex, Self::Claude, Self::Terminal];

    pub fn label(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude",
            Self::Terminal => "Terminal",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Terminal => "terminal",
        }
    }

    pub fn step(self, backwards: bool) -> Self {
        let i = Self::ALL.iter().position(|&k| k == self).unwrap();
        Self::ALL[(i + if backwards { Self::ALL.len() - 1 } else { 1 }) % Self::ALL.len()]
    }
}

pub fn row_action(id: &str) -> String {
    if id.starts_with("folder-") && id.contains(':') {
        format!("categories:{id}")
    } else {
        format!("project:{id}")
    }
}
pub fn row_height(id: &str) -> u16 {
    if id.starts_with("category-end:") {
        if crate::shelf::soft() { 6 } else { 12 }
    } else if id.starts_with("category:") {
        // Soft themes use a single line per folder.
        if crate::shelf::soft() {
            26
        } else {
            HEADER_HEIGHT
        }
    } else if id.starts_with("folder-") {
        // One line for the chat title and its activity icon.
        if crate::shelf::soft() { 32 } else { 28 }
    } else if crate::shelf::soft() {
        // Soft themes give each project room to breathe.
        44
    } else {
        34
    }
}
/// The folder heading and sidebar toggle share the first row.
pub fn list_top() -> u16 {
    44
}
pub fn sidebar_capacity(height: u16, offset: usize, ids: &[&str]) -> usize {
    let mut used = 0u16;
    let mut count = 0;
    for id in ids.iter().skip(offset) {
        let next = used.saturating_add(row_height(id));
        if count > 0 && next > height.saturating_sub(list_top() + 76) {
            break;
        }
        used = next;
        count += 1;
    }
    count.max(1)
}
/// The furthest the sidebar scrolls: the first offset from which every
/// remaining row fits. Rows differ in height, so this is not the row count
/// less one page.
pub fn sidebar_max_offset(height: u16, ids: &[&str]) -> usize {
    (0..ids.len())
        .find(|&offset| offset + sidebar_capacity(height, offset, ids) >= ids.len())
        .unwrap_or(0)
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Catalog {
    pub revision: u64,
    pub groups: Vec<Group>,
    pub assignments: BTreeMap<String, String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    pub name: String,
}
impl Catalog {
    pub fn category<'a>(&'a self, project: &str) -> &'a str {
        self.assignments
            .get(project)
            .filter(|id| self.groups.iter().any(|g| g.id == **id))
            .map(String::as_str)
            .unwrap_or(UNASSIGNED)
    }
    pub fn owner<'a>(&'a self, workspace: &'a str) -> &'a str {
        self.assignments
            .get(workspace)
            .map(String::as_str)
            .unwrap_or(workspace)
    }
}
/// A snapshot of a folder's project paths. Browsing never selects a
/// workspace or uses a terminal slot.
#[derive(Clone)]
pub struct Browser {
    pub folder: String,
    pub root: std::path::PathBuf,
    pub paths: Vec<String>,
    pub selected: usize,
}

#[derive(Serialize)]
pub struct ProjectGrid {
    pub folder: String,
    pub query: String,
    pub cursor: usize,
    pub total: usize,
    pub matches: usize,
    pub start: usize,
    pub selected: usize,
    pub items: Vec<String>,
    pub path: String,
    pub width: u16,
    pub height: u16,
    pub top: u16,
    pub step: u16,
    pub columns: usize,
    pub capacity: usize,
}

impl Browser {
    fn filtered(&self, query: &str) -> Vec<&String> {
        let needle = query.trim().to_lowercase();
        self.paths
            .iter()
            .filter(|p| needle.is_empty() || p.to_lowercase().contains(&needle))
            .collect()
    }

    pub fn selected_path(&self, query: &str) -> Option<std::path::PathBuf> {
        self.filtered(query)
            .get(self.selected)
            .map(|p| self.root.join(p))
    }

    pub fn grid(
        &self,
        query: &str,
        cursor: usize,
        width: u16,
        height: u16,
        cells: bool,
    ) -> ProjectGrid {
        // The same page geometry drives pointer hits, keyboard navigation,
        // and drawing. Keep the dialog steady while filtering.
        let (width, limit, top, step, bottom, column_width) = if cells {
            let h = height.saturating_sub(2).max(1);
            let (top, step, bottom) = if h < 16 { (2, 1, 4) } else { (3, 2, 5) };
            (
                width.saturating_sub(4).clamp(1, 112),
                h,
                top,
                step,
                bottom,
                23,
            )
        } else {
            let h = height.saturating_sub(24).max(1);
            let (top, step, bottom) = if h < 260 { (74, 28, 52) } else { (100, 36, 72) };
            (
                width.saturating_sub(24).clamp(1, 928),
                h,
                top,
                step,
                bottom,
                195,
            )
        };
        let columns = usize::from((width / column_width).clamp(1, 4));
        let rows = (limit.saturating_sub(top + bottom) / step)
            .clamp(1, 6)
            .min(self.paths.len().div_ceil(columns).clamp(1, 6) as u16);
        let height = limit.min(top + step * rows + bottom);
        let capacity = usize::from(rows) * columns;
        let filtered = self.filtered(query);
        let matches = filtered.len();
        let selected = self.selected.min(matches.saturating_sub(1));
        let start = selected / capacity * capacity;
        let path = filtered
            .get(selected)
            .map(|p| self.root.join(p).display().to_string())
            .unwrap_or_default();
        let items = filtered
            .into_iter()
            .skip(start)
            .take(capacity)
            .cloned()
            .collect();
        ProjectGrid {
            folder: self.folder.clone(),
            query: query.into(),
            cursor,
            total: self.paths.len(),
            matches,
            start,
            selected,
            items,
            path,
            width,
            height,
            top,
            step,
            columns,
            capacity,
        }
    }
}

impl ProjectGrid {
    pub fn path_hint(&self, width: usize) -> String {
        let len = self.path.chars().count();
        if len <= width {
            return self.path.clone();
        }
        let end = self
            .path
            .chars()
            .skip(len - width.saturating_sub(1))
            .collect::<String>();
        format!("…{end}")
    }

    pub fn range(&self) -> String {
        if self.matches == 0 {
            return if self.total == 0 {
                "No projects found"
            } else {
                "No matching projects"
            }
            .into();
        }
        if self.matches > self.capacity {
            format!(
                "{}–{} of {}",
                self.start + 1,
                self.start + self.items.len(),
                self.matches
            )
        } else if self.matches != self.total {
            format!("{} of {}", self.matches, self.total)
        } else {
            format!(
                "{} project{}",
                self.total,
                if self.total == 1 { "" } else { "s" }
            )
        }
    }
    pub fn navigate(&self, key: &str) -> Option<usize> {
        let step = self.columns as isize;
        let page = self.capacity as isize;
        let delta = match key {
            "left" | "backtab" => -1,
            "right" | "tab" => 1,
            "up" => -step,
            "down" => step,
            "pageup" | "scroll_up" => -page,
            "pagedown" | "scroll_down" => page,
            "home" => -isize::MAX,
            "end" => isize::MAX,
            _ => {
                let target = key.strip_prefix("item:")?.parse().ok()?;
                return (self.start..self.start + self.items.len())
                    .contains(&target)
                    .then_some(target);
            }
        };
        Some(
            self.selected
                .saturating_add_signed(delta)
                .min(self.matches.saturating_sub(1)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_sidebar_scrolls_until_its_last_row_shows_and_no_further() {
        // Room for 136 pixels of rows: four projects, or two headers and one.
        let ids = [
            "category:a",
            "p1",
            "p2",
            "category:b",
            "p3",
            "p4",
            "p5",
            "p6",
        ];
        let height = list_top() + 76 + 136;
        assert_eq!(sidebar_capacity(height, 0, &ids), 3);
        assert_eq!(sidebar_capacity(height, 4, &ids), 4);
        let max = sidebar_max_offset(height, &ids);
        assert_eq!(max, 4);
        assert_eq!(max + sidebar_capacity(height, max, &ids), ids.len());
        assert_eq!(sidebar_max_offset(height, &ids[..3]), 0);
        assert_eq!(sidebar_max_offset(height, &[]), 0);
    }
    fn browser(count: usize) -> Browser {
        Browser {
            folder: "Playtronics".into(),
            root: "/projects/playtronics".into(),
            paths: (0..count).map(|n| format!("team/repo-{n:03}")).collect(),
            selected: 0,
        }
    }

    #[test]
    fn project_grid_fits_a_folder_and_pages_large_collections() {
        for (w, h, cells) in [(1200, 750, false), (100, 36, true)] {
            let small = browser(22).grid("", 0, w, h, cells);
            assert_eq!(
                (small.columns, small.capacity, small.items.len()),
                (4, 24, 22)
            );
            let mut large = browser(512);
            let mut names = vec![];
            loop {
                let grid = large.grid("", 0, w, h, cells);
                assert!(grid.items.len() <= 24);
                assert_eq!(grid.height, small.height);
                assert_eq!(grid.navigate("item:600"), None);
                names.extend(grid.items.iter().cloned());
                if grid.start + grid.items.len() == grid.matches {
                    break;
                }
                large.selected = grid.navigate("pagedown").unwrap();
            }
            assert_eq!(names, large.paths);
        }
    }

    #[test]
    fn project_search_and_resize_keep_the_highlight_on_screen() {
        let mut b = browser(52);
        b.paths.push("team/Café".into());
        for (w, h, cells) in [
            (320, 240, false),
            (440, 280, false),
            (32, 10, true),
            (75, 18, true),
        ] {
            b.selected = 52;
            let grid = b.grid("", 0, w, h, cells);
            assert!(grid.width <= w && grid.height <= h);
            assert!(grid.capacity <= grid.columns * 6);
            assert_eq!(grid.items[grid.selected - grid.start], "team/Café");
            assert_eq!(grid.navigate("home"), Some(0));
            assert_eq!(grid.navigate("end"), Some(52));
            assert_eq!(grid.path_hint(5), "…Café");
            b.selected = 0;
            let matched = b.grid("CAFÉ", 5, w, h, cells);
            assert_eq!(matched.items, ["team/Café"]);
            assert_eq!(matched.height, grid.height);
            assert_eq!(b.selected_path("CAFÉ"), Some(b.root.join("team/Café")));
            let empty = b.grid("absent", 6, w, h, cells);
            assert!(empty.items.is_empty() && empty.path.is_empty());
            assert_eq!(empty.navigate("item:0"), None);
            assert_eq!(empty.navigate("down"), Some(0));
        }
    }
    #[test]
    fn folder_sessions_and_legacy_ids_are_distinct() {
        assert_eq!(
            row_action("folder-list:dir_123"),
            "categories:folder-list:dir_123"
        );
        assert_eq!(row_action("folder-tools"), "project:folder-tools");
    }
}
