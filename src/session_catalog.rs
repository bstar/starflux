//! Saved groups of projects and non-destructive external session discovery.
use crate::{
    project_state::{self, ProjectState},
    runtime::{self, Config},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
    process::Command,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub name: String,
    pub project: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub detail: String,
    pub source: String,
    pub is_default: bool,
    pub project: Option<String>,
}
pub fn group(config: &Config) -> String {
    config
        .collection
        .clone()
        .unwrap_or_else(|| "default".into())
}
pub fn view_group(config: &Config) -> String {
    crate::folders::collection(config).unwrap_or_else(|| "default".into())
}
fn root() -> Result<PathBuf> {
    let path = project_state::data_root()?
        .parent()
        .context("No session directory")?
        .join("sessions");
    starcore::terminal_graphics::session::private_root(&path)?;
    Ok(path)
}
pub(crate) fn valid(id: &str) -> Result<()> {
    ensure!(
        !id.is_empty()
            && id.len() <= 64
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b)),
        "Invalid session identity"
    );
    Ok(())
}
pub fn management_path(id: &str) -> Result<PathBuf> {
    valid(id)?;
    Ok(root()?.join(format!("{id}.management.json")))
}
pub fn order_path(config: &Config) -> Result<PathBuf> {
    let id = view_group(config);
    valid(&id)?;
    Ok(root()?.join(format!("{id}.order.json")))
}
pub fn portfolio_view_path(config: &Config) -> Result<PathBuf> {
    let id = view_group(config);
    valid(&id)?;
    Ok(root()?.join(format!("{id}.portfolios.json")))
}
pub fn default_id() -> Result<Option<String>> {
    let path = root()?.join("default-session");
    match fs::read(path) {
        Ok(bytes) => {
            let id: Option<String> = serde_json::from_slice(&bytes)?;
            if let Some(id) = &id {
                valid(id)?;
            }
            Ok(id)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}
pub fn set_default(id: Option<&str>) -> Result<()> {
    if let Some(id) = id {
        valid(id)?;
        ensure!(
            projects().iter().any(|p| group(p) == id),
            "Session no longer exists"
        );
    }
    crate::automation::persist(&root()?.join("default-session"), &serde_json::to_vec(&id)?)?;
    session_catalog_changed()
}
pub fn default_project() -> Result<Option<String>> {
    let Some(id) = default_id()? else {
        return Ok(None);
    };
    Ok(list()?
        .into_iter()
        .find(|entry| entry.id == id)
        .and_then(|entry| entry.project))
}
pub fn projects() -> Vec<Config> {
    let mut projects = BTreeMap::new();
    // Durable metadata wins over a retained runtime copy.
    for root in [runtime::root(), project_state::data_root()]
        .into_iter()
        .flatten()
    {
        if let Ok(entries) = fs::read_dir(root) {
            for entry in entries.flatten() {
                if !runtime::config_file(&entry.path()) {
                    continue;
                }
                if let Ok(bytes) = fs::read(entry.path())
                    && let Ok(config) = serde_json::from_slice::<Config>(&bytes)
                    && config.validate().is_ok()
                    && !crate::worktrees::removed(&config)
                {
                    projects.insert(config.workspace.clone(), config);
                }
            }
        }
    }
    projects.into_values().collect()
}
pub fn save(session: &Session) -> Result<()> {
    valid(&session.id)?;
    project_state::validate_label(&session.name)?;
    let _lock = metadata_lock(&session.id)?;
    crate::automation::persist(
        &root()?.join(format!("{}.json", session.id)),
        &serde_json::to_vec_pretty(session)?,
    )?;
    session_catalog_changed()
}
fn session_catalog_changed() -> Result<()> {
    project_state::catalog_changed()?;
    crate::automation::journal::sessions_saved()
}
fn metadata_lock(id: &str) -> Result<crate::project_sync::Transaction> {
    crate::project_sync::Transaction::acquire(root()?.join(format!("{id}.metadata.lock")))
}
pub fn rename(id: &str, expected_name: &str, name: &str) -> Result<Session> {
    valid(id)?;
    project_state::validate_label(name)?;
    let _lock = metadata_lock(id)?;
    let entry = list()?
        .into_iter()
        .find(|entry| entry.id == id)
        .context("Session no longer exists")?;
    ensure!(
        entry.name == expected_name,
        "Session name changed; refresh the session list"
    );
    let session = Session {
        id: id.into(),
        name: name.into(),
        project: entry.project.context("Session has no saved project")?,
    };
    save(&session)?;
    Ok(session)
}
pub fn remember(config: &Config) -> Result<()> {
    if crate::portfolio_agent::is_space(&config.workspace) {
        return Ok(());
    }
    let id = group(config);
    valid(&id)?;
    let _lock = metadata_lock(&id)?;
    let path = root()?.join(format!("{id}.json"));
    let saved = fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Session>(&bytes).ok());
    if saved
        .as_ref()
        .is_some_and(|s| s.project == config.workspace)
    {
        return Ok(());
    }
    let name = saved.map(|s| s.name).unwrap_or_else(|| {
        if id == "default" {
            "Default".into()
        } else {
            id.clone()
        }
    });
    crate::automation::persist(
        &path,
        &serde_json::to_vec_pretty(&Session {
            id,
            name,
            project: config.workspace.clone(),
        })?,
    )?;
    crate::automation::journal::sessions_saved()
}
pub fn list() -> Result<Vec<Entry>> {
    let default = default_id()?;
    let projects = projects();
    let folders = crate::folders::catalog(&projects);
    let mut entries = BTreeMap::<String, Entry>::new();
    let primary: Vec<_> = projects
        .iter()
        .filter(|p| folders.owner(&p.workspace) == p.workspace)
        .collect();
    for config in &primary {
        let id = group(config);
        let count = primary.iter().filter(|c| group(c) == id).count();
        entries.entry(id.clone()).or_insert_with(|| Entry {
            id: id.clone(),
            name: if id == "default" {
                "Default".into()
            } else {
                id.clone()
            },
            detail: format!("{count} folder{}", if count == 1 { "" } else { "s" }),
            source: "starflux".into(),
            is_default: default.as_deref() == Some(id.as_str()),
            project: Some(config.workspace.clone()),
        });
    }
    for entry in fs::read_dir(root()?)? {
        let entry = entry?;
        if let Ok(bytes) = fs::read(entry.path())
            && let Ok(session) = serde_json::from_slice::<Session>(&bytes)
            && let Some(entry) = entries.get_mut(&session.id)
        {
            entry.name = session.name;
            let folder = folders.owner(&session.project);
            if primary
                .iter()
                .any(|p| p.workspace == folder && group(p) == session.id)
            {
                entry.project = Some(folder.into());
            }
        }
    }
    let mut entries = entries.into_values().collect::<Vec<_>>();
    entries.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.id.cmp(&b.id))
    });
    Ok(entries)
}
pub fn create(name: &str, directory: &str, theme: &str) -> Result<Config> {
    project_state::validate_label(name)?;
    let directory = fs::canonicalize(directory).context("Choose an existing project directory")?;
    ensure!(directory.is_dir(), "Choose a directory");
    let id = format!(
        "session-{}",
        &uuid::Uuid::new_v4().simple().to_string()[..16]
    );
    let config = Config {
        workspace: format!("work-{}", &uuid::Uuid::new_v4().simple().to_string()[..16]),
        label: Some(name.into()),
        collection: Some(id.clone()),
        agent_mux: None,
        adopted: Default::default(),
        native_terminals: false,
        theme: theme.into(),
        host: None,
        ssh_config: None,
        directory: Some(directory.to_string_lossy().into_owned()),
        agent: None,
        executable: crate::plugin_panes::launcher()?
            .to_string_lossy()
            .into_owned(),
        project_host: true,
        desktop_helper: runtime::default_desktop_helper(),
    };
    crate::folders::register(&config)?;
    save(&Session {
        id,
        name: name.into(),
        project: config.workspace.clone(),
    })?;
    Ok(config)
}
pub fn external() -> Vec<Entry> {
    let mut entries = Vec::new();
    let Some(agent_mux) = crate::agent_mux::executable() else {
        return entries;
    };
    let mut command = Command::new(agent_mux);
    command.args(["session", "list", "--json"]);
    if let Ok(out) = crate::read_query::output(command)
        && let Ok(data) = serde_json::from_slice::<serde_json::Value>(&out)
        && let Some(sessions) = data["sessions"].as_array()
    {
        for session in sessions.iter().filter(|s| s["running"] == true) {
            if let Some(name) = session["name"].as_str() {
                entries.push(Entry {
                    id: format!("{}-{name}", crate::agent_mux::SOURCE),
                    name: name.into(),
                    detail: "Live multiplexer projects and terminals".into(),
                    source: crate::agent_mux::SOURCE.into(),
                    is_default: false,
                    project: None,
                });
            }
        }
    }
    entries
}
pub fn import(entry: &Entry) -> Result<Config> {
    import_prepared(entry, None)
}
pub(crate) fn import_prepared(
    entry: &Entry,
    snapshot: Option<serde_json::Value>,
) -> Result<Config> {
    if entry.source == crate::agent_mux::SOURCE {
        let config = match snapshot {
            Some(snapshot) => crate::agent_mux::import_snapshot(&entry.name, snapshot)?,
            None => crate::agent_mux::import(&entry.name)?,
        };
        save(&Session {
            id: group(&config),
            name: format!("{} / {}", crate::agent_mux::display_name(), entry.name),
            project: config.workspace.clone(),
        })?;
        return Ok(config);
    }
    anyhow::bail!("Select a live multiplexer session")
}
pub fn delete(id: &str, presenting: &str, fallback: &Config) -> Result<()> {
    delete_checked(id, presenting, fallback, None)
}

pub fn delete_checked(
    id: &str,
    presenting: &str,
    fallback: &Config,
    expected_projects: Option<&BTreeSet<String>>,
) -> Result<()> {
    valid(id)?;
    let configs = projects()
        .into_iter()
        .filter(|c| group(c) == id)
        .collect::<Vec<_>>();
    ensure!(!configs.is_empty(), "Session no longer exists");
    ensure!(
        group(fallback) != id,
        "Open another session before deleting this one"
    );
    let identities = configs
        .iter()
        .map(|c| c.workspace.clone())
        .collect::<BTreeSet<_>>();
    ensure!(
        expected_projects.is_none_or(|expected| expected == &identities),
        "Session membership changed; refresh the project list before deleting"
    );
    let mut closing = Vec::new();
    for entry in fs::read_dir(runtime::root()?)? {
        let path = entry?.path();
        if path.file_name().is_some_and(|n| {
            n.to_string_lossy().starts_with("v-")
                && n.to_string_lossy().ends_with(".state.json")
                && n.to_string_lossy() != format!("{presenting}.state.json")
        }) && let Ok(bytes) = fs::read(&path)
            && let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes)
            && value["active_project"]
                .as_str()
                .is_some_and(|p| identities.contains(p))
        {
            let name = path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .replace(".state.json", ".close");
            fs::write(path.with_file_name(name), b"close")?;
            closing.push(
                path.with_file_name(
                    path.file_name()
                        .unwrap()
                        .to_string_lossy()
                        .replace(".state.json", ".sock"),
                ),
            );
        }
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    for socket in closing {
        while crate::socket_active(&socket)? {
            ensure!(
                std::time::Instant::now() < deadline,
                "A session view did not close; saved projects were left intact"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
    // An attached frontend can have been launched through a project that is
    // now being deleted. Retain only a runtime routing alias for that view;
    // it points to a surviving project and is never a saved deleted session.
    let runtime_root = runtime::root()?;
    let mut anchors = BTreeSet::new();
    for entry in fs::read_dir(&runtime_root)? {
        let path = entry?.path();
        if path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().ends_with(".frontend.json"))
            && let Ok(bytes) = fs::read(path)
            && let Ok(view) = serde_json::from_slice::<crate::frontend::View>(&bytes)
            && crate::socket_active(&runtime_root.join(format!("{}.sock", view.id)))?
        {
            anchors.insert(view.workspace);
        }
    }
    for config in configs {
        let _transaction = crate::project_sync::transaction(&config)?;
        let state = ProjectState::load(&config)?;
        for pane in state.terminal_ids() {
            config.call(pane, &config.request(pane, "stop"))?;
        }
        for pane in 0..32 {
            crate::cold_start::remove(&config.workspace, pane)?;
        }
        let recovery = project_state::data_root()?
            .parent()
            .context("No recovery directory")?
            .join("terminal-recovery")
            .join(&config.workspace);
        match fs::remove_dir_all(recovery) {
            Ok(()) => (),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
            Err(error) => return Err(error.into()),
        }
        for target in state.app_targets {
            let mut app = config.clone();
            app.host = target.host;
            app.desktop_helper = target.helper;
            crate::app_desktop::stop(&app)?;
        }
        for root in [runtime::root()?, project_state::data_root()?] {
            for suffix in [
                ".json",
                ".layout.json",
                ".model.json",
                ".agents.json",
                ".folder.json",
                ".context.json",
            ] {
                let path = root.join(format!("{}{suffix}", config.workspace));
                match fs::remove_file(path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e.into()),
                }
            }
        }
    }
    for entry in fs::read_dir(&runtime_root)? {
        let path = entry?.path();
        if let Ok(bytes) = fs::read(&path)
            && let Ok(config) = serde_json::from_slice::<Config>(&bytes)
            && identities.contains(config.workspace.as_str())
        {
            if path
                .file_stem()
                .is_some_and(|name| anchors.contains(name.to_string_lossy().as_ref()))
            {
                starcore::fs::write_private(&path, &serde_json::to_vec_pretty(fallback)?)?;
            } else {
                fs::remove_file(path)?;
            }
        }
    }
    for anchor in anchors.intersection(&identities) {
        starcore::fs::write_private(
            &runtime::config_path(anchor)?,
            &serde_json::to_vec_pretty(fallback)?,
        )?;
    }
    {
        let _lock = metadata_lock(id)?;
        let management = management_path(id)?;
        let _management_lock =
            crate::project_sync::Transaction::acquire(management.with_extension("lock"))?;
        if management.exists() {
            fs::remove_file(management)?;
        }
        let path = root()?.join(format!("{id}.json"));
        if path.exists() {
            fs::remove_file(path)?;
        }
    }
    if default_id()?.as_deref() == Some(id) {
        set_default(None)?;
    }
    session_catalog_changed()
}
