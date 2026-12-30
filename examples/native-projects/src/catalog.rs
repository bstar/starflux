//! Read-only projection of the same saved collections, project folders and
//! native terminal identities as the workspace controller. No launch or repair.
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone)]
pub struct Tab {
    pub label: String,
    pub source: Option<Value>,
    pub slot: usize,
}
pub struct Item {
    pub id: String,
    pub name: String,
    pub detail: String,
    pub status: String,
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub lead: bool,
    pub child: bool,
}
pub struct Group {
    pub name: String,
    pub items: Vec<usize>,
    pub expanded: bool,
}
#[derive(Clone)]
pub struct Session {
    pub id: String,
    pub name: String,
    pub count: usize,
}
pub struct Catalog {
    pub workspace: String,
    pub size: Option<[u32; 2]>,
    pub sessions: Vec<Session>,
    pub selected: usize,
    pub session_name: String,
    pub projects: Vec<Item>,
    pub groups: Vec<Group>,
    pub active: usize,
}
fn valid(s: &str, limit: usize) -> bool {
    !s.is_empty()
        && s.len() <= limit
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
}
fn read(path: impl AsRef<Path>) -> Value {
    fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
fn text(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty())
}
fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn files(dir: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
}
fn model(root: &Path, id: &str) -> Value {
    let p = root.join("projects").join(format!("{id}.model.json"));
    if p.exists() {
        read(p)
    } else {
        read(root.join("projects").join(format!("{id}.layout.json")))
    }
}
fn tabs(root: &Path, id: &str, m: &Value, local: bool) -> Vec<Tab> {
    let mut tabs = Vec::new();
    for slot in array(&m["terminals"]).iter().filter_map(Value::as_u64) {
        let k = slot.to_string();
        let saved = &m["native_sources"][&k];
        let b = &saved["binding"];
        let epoch = &m["terminal_epochs"][&k];
        let ok = local
            && saved["namespace"].as_str().map(Path::new) == Some(root)
            && b["project"] == id
            && b["pane"] == slot
            && epoch.is_string()
            && b["terminal_epoch"] == *epoch
            && b["source"].is_object()
            && b["source"]["id"] == b["source_id"]
            && b["source"]["epoch"] == b["source_epoch"];
        let name = text(&m["terminal_labels"][&k]).or_else(|| text(&m["agent_labels"][&k]));
        let label = match name {
            Some(s) if s.bytes().all(|b| b.is_ascii_digit()) => format!("Terminal {s}"),
            Some(s) => s.to_owned(),
            None => format!("Terminal {}", slot.saturating_add(1)),
        };
        tabs.push(Tab {
            slot: slot as usize,
            label,
            source: ok.then(|| saved.clone()),
        });
    }
    if tabs.is_empty() {
        tabs.push(Tab {
            slot: 0,
            label: "No active terminal".into(),
            source: None,
        });
    }
    tabs
}
fn item(root: &Path, id: &str, c: &Value, view: &Value) -> Item {
    let m = model(root, id);
    let mut tabs = tabs(root, id, &m, c["host"].is_null());
    let current = view["active_project"] == id;
    let selected = if current {
        view["active"].as_u64()
    } else {
        None
    }
    .or_else(|| m["terminal"].as_u64());
    let active = tabs
        .iter()
        .position(|t| Some(t.slot as u64) == selected)
        .unwrap_or(0);
    if current {
        for s in array(&view["sessions"]) {
            if let Some(t) = tabs.iter_mut().find(|t| s["pane"] == t.slot)
                && let Some(source) = &t.source
                && source["binding"]["source"] == s["health"]["source"]
                && let Some(agent) = text(&s["health"]["agent"])
                && t.label.starts_with("Terminal ")
            {
                t.label = match agent {
                    "codex" => "Codex",
                    "claude" => "Claude Code",
                    a => a,
                }
                .to_string();
            }
        }
    }
    let directory = text(&c["directory"]).unwrap_or("");
    let branch = if c["host"].is_null() && directory.starts_with('/') {
        fs::read_to_string(Path::new(directory).join(".git/HEAD"))
            .ok()
            .and_then(|head| {
                head.trim()
                    .strip_prefix("ref: refs/heads/")
                    .map(str::to_owned)
            })
    } else {
        None
    };
    let detail = if current && let Some(branch) = text(&view["git"]["branch"]) {
        let n = view["git"]["total_files"].as_u64().unwrap_or_default();
        format!("{branch}    │    {n} changed")
    } else if let Some(b) = branch {
        format!("{b}    │    {directory}")
    } else {
        directory.to_string()
    };
    let status = if tabs.iter().any(|t| t.source.is_some()) {
        ""
    } else {
        "Offline"
    }
    .to_owned();
    Item {
        id: id.into(),
        name: text(&c["label"]).unwrap_or(id).into(),
        detail,
        status,
        tabs,
        active,
        lead: false,
        child: false,
    }
}

impl Catalog {
    pub fn load(wanted: Option<&str>) -> Result<Self> {
        let home = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::home_dir().map(|h| h.join(".local/share")))
            .context("No FLUX data home")?;
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .map(|p| p.join("starflux"));
        Self::from_root(&home.join("starflux"), runtime.as_deref(), wanted)
    }
    fn from_root(root: &Path, runtime: Option<&Path>, wanted: Option<&str>) -> Result<Self> {
        let sessions_path = root.join("sessions");
        let projects_path = root.join("projects");
        let mut by_session: BTreeMap<String, BTreeMap<String, Value>> = BTreeMap::new();
        for dir in runtime.into_iter().chain([projects_path.as_path()]) {
            for path in files(dir) {
                let Some(id) = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .filter(|s| valid(s, 32))
                else {
                    continue;
                };
                // Portfolio spaces have a retained PTY but aren't projects.
                if id.len() == 32
                    && id
                        .strip_prefix("pf_")
                        .is_some_and(|h| h.bytes().all(|b| b.is_ascii_hexdigit()))
                {
                    continue;
                }
                let c = read(&path);
                if c["workspace"] != id || !c["executable"].is_string() || !c["host"].is_null() {
                    continue;
                }
                let sid = text(&c["collection"]).unwrap_or("default");
                if !valid(sid, 64) {
                    continue;
                }
                if projects_path.join(format!("{id}.worktree.json")).exists()
                    && read(projects_path.join(format!("{id}.worktree.json")))["state"] == "removed"
                {
                    continue;
                }
                by_session
                    .entry(sid.into())
                    .or_default()
                    .insert(id.into(), c);
            }
        }
        let mut sessions: Vec<_> = by_session
            .iter()
            .map(|(id, cfg)| {
                let saved = read(sessions_path.join(format!("{id}.json")));
                Session {
                    id: id.clone(),
                    name: text(&saved["name"]).unwrap_or(id).into(),
                    count: cfg.len(),
                }
            })
            .collect();
        sessions.sort_by_key(|s| s.name.to_lowercase());
        ensure!(
            !sessions.is_empty(),
            "No saved STAR/FLUX sessions found in {}",
            root.display()
        );
        let default = read(sessions_path.join("default-session"));
        let target = wanted.or_else(|| text(&default));
        let selected = sessions
            .iter()
            .position(|s| Some(s.id.as_str()) == target)
            .unwrap_or_default();
        let session = &sessions[selected];
        let id = &session.id;
        if let Some(w) = wanted {
            ensure!(w == id, "Session is no longer available")
        }
        let cfg = &by_session[id];
        let file = |suffix: &str| read(sessions_path.join(format!("{id}{suffix}")));
        let saved = file(".json");
        let order = file(".order.json");
        let folded = file(".portfolios.json");
        let view = runtime
            .into_iter()
            .flat_map(files)
            .filter(|p| p.to_string_lossy().ends_with(".state.json"))
            .filter_map(|p| {
                let v = read(&p);
                let pid = v["controller_pid"].as_u64()?;
                if v["session_id"] != *id || !Path::new(&format!("/proc/{pid}")).exists() {
                    return None;
                }
                Some((p.metadata().ok()?.modified().ok()?, v))
            })
            .max_by_key(|(t, _)| *t)
            .map(|(_, v)| v)
            .unwrap_or_default();
        let owner = text(&view["workspace"])
            .or_else(|| text(&saved["project"]))
            .filter(|p| cfg.contains_key(*p));
        let nav = owner
            .map(|p| read(projects_path.join(format!("{p}.navigation.json"))))
            .unwrap_or_default();
        let closed: HashSet<_> = array(&nav["closed_projects"])
            .iter()
            .filter_map(text)
            .collect();
        let mut seen = HashSet::new();
        let mut projects = Vec::new();
        for key in array(&view["project_order"])
            .iter()
            .chain(array(&order["manual_order"]))
            .filter_map(text)
            .chain(cfg.keys().map(String::as_str))
        {
            if let Some(c) = cfg.get(key)
                && !closed.contains(key)
                && seen.insert(key)
            {
                projects.push(item(root, key, c, &view))
            }
        }
        ensure!(!projects.is_empty(), "No open projects in {}", session.name);
        let selected_id = text(&view["active_project"]).or_else(|| text(&saved["project"]));
        let active = projects
            .iter()
            .position(|p| Some(p.id.as_str()) == selected_id)
            .unwrap_or_default();
        let mut groups = Vec::new();
        let mut grouped = HashSet::new();
        let canonical = |path: &str| fs::canonicalize(path).unwrap_or_else(|_| path.into());
        let mut roots = cfg
            .iter()
            .filter_map(|(id, c)| {
                let path = text(&c["directory"])?;
                let marker = read(projects_path.join(format!("{id}.folder.json")));
                (marker == path).then(|| (canonical(path), id, text(&c["label"]).unwrap_or(id)))
            })
            .collect::<Vec<_>>();
        roots.sort_by_key(|(root, _, _)| std::cmp::Reverse(root.components().count()));
        let paths = projects
            .iter()
            .map(|p| text(&cfg[&p.id]["directory"]).map(canonical))
            .collect::<Vec<_>>();
        let mut group = |key: &str, name: &str, folder: Option<&Path>| {
            let mut items: Vec<_> = paths
                .iter()
                .enumerate()
                .filter(|(i, path)| {
                    !grouped.contains(i)
                        && folder.is_none_or(|r| path.as_ref().is_some_and(|p| p.starts_with(r)))
                })
                .map(|(i, _)| i)
                .collect();
            if !items.is_empty() {
                items.sort_by_key(|&i| projects[i].id != key);
                grouped.extend(items.iter().copied());
                let expanded = items.contains(&active) || !array(&folded).iter().any(|s| s == key);
                groups.push(Group {
                    name: name.into(),
                    items,
                    expanded,
                });
            }
        };
        for (root, id, label) in roots {
            group(id, label, Some(&root))
        }
        group("uncategorized", "Other sessions", None);
        Ok(Self {
            workspace: owner.unwrap_or(&projects[active].id).into(),
            size: serde_json::from_value::<[u32; 2]>(serde_json::json!([
                view["viewport"]["width"],
                view["viewport"]["height"]
            ]))
            .ok()
            .filter(|size| size.iter().all(|v| (440..=8192).contains(v))),
            session_name: session.name.clone(),
            selected,
            sessions,
            projects,
            groups,
            active,
        })
    }
    pub fn fixture() -> Self {
        let projects = [
            "Meridian", "Atlas UI", "Relay", "Tidepool", "Waypoint", "Ember", "Quarry", "Orbit",
        ]
        .iter()
        .enumerate()
        .map(|(i, name)| Item {
            id: name.to_string(),
            name: name.to_string(),
            detail: "Private fixture".into(),
            status: if i == 2 { "Offline" } else { "" }.into(),
            tabs: ["Codex", "Claude Code", "Shell"]
                .iter()
                .enumerate()
                .map(|(slot, label)| Tab {
                    label: label.to_string(),
                    source: None,
                    slot,
                })
                .collect(),
            lead: i == 0,
            child: matches!(i, 1 | 2),
            active: 0,
        })
        .collect();
        let groups = [("Managed", 0..3), ("Projects", 3..6), ("Archive", 6..8)]
            .into_iter()
            .map(|(name, items)| Group {
                name: name.into(),
                items: items.collect(),
                expanded: true,
            })
            .collect();
        Self {
            workspace: "private".into(),
            size: None,
            projects,
            groups,
            active: 0,
            selected: 0,
            session_name: "Private workspace".into(),
            sessions: vec![Session {
                id: "private".into(),
                name: "Private workspace".into(),
                count: 8,
            }],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn saved_sessions_project_folders_and_pinned_slots() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        fs::create_dir(root.join("sessions"))?;
        fs::create_dir(root.join("projects"))?;
        let save = |name: &str, v: Value| fs::write(root.join(name), v.to_string());
        for (id, collection) in [
            ("wm", "fleet"),
            ("amp", "fleet"),
            ("other", "fleet"),
            ("closed", "fleet"),
            ("shell", "private"),
        ] {
            save(
                &format!("projects/{id}.json"),
                json!({"workspace":id,"label":id.to_uppercase(),"collection":collection,"executable":"starflux"}),
            )?;
        }
        // Retired manual grouping must not override filesystem membership.
        for (id, dir) in [
            ("wm", "tools"),
            ("amp", "tools/amp"),
            ("other", "tools-other"),
        ] {
            let file = format!("projects/{id}.json");
            let mut config = read(root.join(&file));
            config["directory"] = json!(root.join(dir));
            save(&file, config)?;
        }
        save("projects/wm.folder.json", json!(root.join("tools")))?;
        save("sessions/default-session", json!("fleet"))?;
        save(
            "sessions/fleet.json",
            json!({"name":"Fleet","id":"fleet","project":"wm"}),
        )?;
        save(
            "sessions/fleet.order.json",
            json!({"manual_order":["wm","closed","other","amp"],"categories":{"groups":[{"id":"tools","name":"Tools"}],"assignments":{"wm":"tools","other":"tools"}}}),
        )?;
        save("sessions/fleet.portfolios.json", json!(["tools"]))?;
        save(
            "sessions/fleet.management.json",
            json!({"assignments":{"amp":{"manager":"wm"}}}),
        )?;
        save(
            "projects/wm.navigation.json",
            json!({"closed_projects":["closed"]}),
        )?;
        let mut m = json!({"terminal":4,"terminals":[0,4],"terminal_labels":{"4":"Build"},"terminal_epochs":{"4":"epoch"},"native_sources":{"4":{"namespace":root,"binding":{"project":"wm","pane":4,"terminal_epoch":"epoch","source_id":"key","source_epoch":"gen","source":{"id":"key","epoch":"gen"}}}}});
        save("projects/wm.model.json", m.clone())?;
        let c = Catalog::from_root(root, None, None)?;
        assert_eq!(c.projects.len(), 3);
        assert_eq!(c.sessions.len(), 2);
        assert_eq!(c.groups[0].items, [0, 2]);
        assert!(c.projects.iter().all(|p| !p.lead && !p.child));
        assert_eq!(c.groups[0].name, "WM");
        assert_eq!(c.groups[1].items, [1]);
        assert_eq!(c.groups[1].name, "Other sessions");
        assert!(c.groups[0].expanded);
        assert_eq!(c.projects[0].active, 1);
        assert!(c.projects[0].tabs[1].source.is_some());
        assert_eq!(c.projects[0].tabs[1].label, "Build");
        m["terminal_epochs"]["4"] = json!("new");
        save("projects/wm.model.json", m)?;
        assert!(
            Catalog::from_root(root, None, None)?.projects[0].tabs[1]
                .source
                .is_none()
        );
        let other = Catalog::from_root(root, None, Some("private"))?;
        assert_eq!(other.projects.len(), 1);
        assert_eq!(other.projects[0].id, "shell");
        assert!(Catalog::from_root(root, None, Some("missing")).is_err());
        Ok(())
    }
}
