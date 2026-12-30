//! Durable project metadata. tmux session IDs remain stable across UI migrations.
use crate::runtime::Config;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Space {
    #[default]
    Agent,
    Terminals,
    Apps,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectState {
    #[serde(skip)]
    pub baseline: std::cell::RefCell<serde_json::Value>,
    /// Legacy agent slots are launch hints only; all sessions are terminal tabs.
    #[serde(default)]
    pub terminal_first: bool,
    #[serde(default)]
    pub reserved_slots: Vec<usize>,
    #[serde(default)]
    pub space: Space,
    #[serde(default)]
    pub terminal: usize,
    #[serde(default = "default_terminals")]
    pub terminals: Vec<usize>,
    #[serde(default)]
    pub terminal_epochs: std::collections::BTreeMap<usize, String>,
    #[serde(default)]
    pub native_sources: std::collections::BTreeMap<usize, crate::native_backend::Pane>,
    #[serde(default)]
    pub split: bool,
    #[serde(default)]
    pub split_panes: Option<[usize; 2]>,
    #[serde(default)]
    pub pane_tree: Option<crate::panes::Tree>,
    #[serde(default)]
    pub pane_zoom: bool,
    #[serde(default)]
    pub plugin_overlay: Option<crate::plugin_panes::Overlay>,
    #[serde(default)]
    pub terminal_labels: std::collections::BTreeMap<usize, String>,
    #[serde(default)]
    pub terminal_commands: std::collections::BTreeMap<usize, String>,
    /// Where a terminal's command starts, when it is not the project's
    /// directory: a resumed program's own directory.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub terminal_directories: std::collections::BTreeMap<usize, String>,
    /// Persistent plugin ownership; never an automatic restart instruction.
    #[serde(default)]
    pub terminal_plugins: std::collections::BTreeMap<usize, String>,
    /// One-shot launch permission, consumed before later attachment/recovery.
    #[serde(default)]
    pub terminal_launch_pending: Vec<usize>,
    #[serde(default = "enabled")]
    pub save_terminal_screens: bool,
    #[serde(default = "default_ratio")]
    pub split_ratio: f64,
    #[serde(default = "default_agent")]
    pub agent: usize,
    #[serde(default)]
    pub agents: Vec<usize>,
    #[serde(default)]
    pub agent_labels: std::collections::BTreeMap<usize, String>,
    #[serde(default)]
    pub app_command: String,
    #[serde(default = "default_terminal_font_size")]
    pub terminal_font_size: u16,
    #[serde(default)]
    pub terminal_font_explicit: bool,
    #[serde(default)]
    pub app_targets: Vec<AppTarget>,
    #[serde(default)]
    pub app_layout: Vec<crate::project::WindowLayout>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppTarget {
    pub host: Option<String>,
    pub directory: String,
    pub helper: String,
}
/// Register a new project: its owned model first, then its configuration. The
/// name must not belong to any saved configuration or model.
pub fn register(config: &Config) -> Result<()> {
    config.validate()?;
    ensure!(
        config.directory.as_deref().is_some_and(|d| !d.is_empty()),
        "Project directory is required"
    );
    let config_path = crate::runtime::config_path(&config.workspace)?;
    {
        let _transaction = crate::project_sync::transaction(config)?;
        let root = data_root()?;
        ensure!(
            !config_path.exists()
                && ["json", "model.json", "layout.json"]
                    .iter()
                    .all(|suffix| !root.join(format!("{}.{suffix}", config.workspace)).exists()),
            "A project with that name already exists"
        );
        if config.agent.is_some() {
            ProjectState::load(config)?.save(config)?;
        } else {
            ProjectState::new_owned().save(config)?;
        }
    }
    starcore::fs::write_private(&config_path, &serde_json::to_vec_pretty(config)?)?;
    Ok(())
}

/// Give a project a new display name; its identity and processes are unchanged.
pub fn rename(original: &Config, label: &str) -> Result<Config> {
    validate_label(label)?;
    let mut config = original.clone();
    config.label = Some(label.into());
    let _transaction = crate::project_sync::transaction(&config)?;
    // Saving merges only the configuration fields that differ from the loaded
    // one, so load with the original and save with the renamed configuration.
    ProjectState::load(original)?.save(&config)?;
    starcore::fs::write_private(
        &crate::runtime::config_path(&config.workspace)?,
        &serde_json::to_vec_pretty(&config)?,
    )?;
    Ok(config)
}

/// Change the default for future launches without moving files or live PTYs.
pub fn relocate(original: &Config, directory: &str) -> Result<Config> {
    let root = data_root()?;
    let id = &original.workspace;
    let locks = root.join("portfolio-locks");
    fs::create_dir_all(&locks)?;
    let _worker = crate::project_sync::Transaction::try_acquire(locks.join(format!("{id}.lock")))?
        .context("Project is still in use by an older worker")?;
    let _model = crate::project_sync::transaction(original)?;
    let path = root.join(format!("{id}.json"));
    let mut document: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
    let current: Config = serde_json::from_value(document.clone())?;
    ensure!(
        current.workspace == *id
            && current.collection == original.collection
            && current.host == original.host
            && current.directory == original.directory,
        "Project changed. Reopen Edit project location."
    );
    ensure!(
        current.agent_mux.is_none(),
        "Imported projects use their source directory"
    );
    ensure!(
        crate::worktrees::link(&current)?.is_none(),
        "Linked worktrees manage their own location"
    );
    ensure!(
        !directory.is_empty() && !directory.chars().any(char::is_control),
        "Enter a directory"
    );
    let directory = if current.host.is_some() {
        ensure!(
            directory.starts_with('/') || directory.starts_with("~/"),
            "Enter an absolute path on the SSH host"
        );
        directory.to_owned()
    } else {
        let requested = crate::ui::home_path(directory);
        ensure!(requested.is_absolute(), "Enter an absolute path or ~/…");
        let path = requested
            .canonicalize()
            .context("Choose an existing project directory")?;
        ensure!(path.is_dir(), "Choose a directory");
        path.to_str().context("Directory must be UTF-8")?.to_owned()
    };
    crate::folders::require_owner(&current)?;
    crate::folders::check_directory(std::path::Path::new(&directory))?;
    ensure!(
        crate::folders::root(&current).is_none(),
        "Open the new folder instead"
    );
    document["directory"] = serde_json::json!(directory);
    let config: Config = serde_json::from_value(document.clone())?;
    config.validate()?;
    let bytes = serde_json::to_vec_pretty(&document)?;
    starcore::fs::write_private(&path, &bytes)?;
    starcore::fs::write_private(&crate::runtime::config_path(id)?, &bytes)?;
    catalog_changed()?;
    Ok(config)
}

pub fn validate_label(label: &str) -> Result<()> {
    ensure!(!label.trim().is_empty(), "Enter a name");
    ensure!(
        label.chars().count() <= 64 && !label.chars().any(char::is_control),
        "Use up to 64 characters without control characters"
    );
    Ok(())
}
pub fn default_terminal_font_size() -> u16 {
    0
}
fn default_terminals() -> Vec<usize> {
    vec![0]
}
fn enabled() -> bool {
    true
}
fn default_ratio() -> f64 {
    0.5
}
fn default_agent() -> usize {
    1
}
impl Default for ProjectState {
    fn default() -> Self {
        Self {
            baseline: Default::default(),
            terminal_first: true,
            reserved_slots: vec![],
            space: Space::Terminals,
            terminal: 0,
            terminals: vec![0],
            terminal_epochs: Default::default(),
            native_sources: Default::default(),
            terminal_commands: Default::default(),
            terminal_directories: Default::default(),
            terminal_plugins: Default::default(),
            terminal_launch_pending: vec![],
            save_terminal_screens: true,
            split: false,
            split_panes: None,
            pane_tree: None,
            pane_zoom: false,
            plugin_overlay: None,
            terminal_labels: Default::default(),
            split_ratio: 0.5,
            agent: 1,
            agents: vec![],
            agent_labels: Default::default(),
            app_command: String::new(),
            terminal_font_size: default_terminal_font_size(),
            terminal_font_explicit: false,
            app_targets: vec![],
            app_layout: vec![],
        }
    }
}
pub fn data_path() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or(
            std::env::home_dir()
                .unwrap_or_else(|| PathBuf::from("/tmp"))
                .join(".local/share"),
        )
        .join("starflux/projects")
}
pub fn data_root() -> Result<PathBuf> {
    let path = data_path();
    starcore::terminal_graphics::session::private_root(&path)?;
    Ok(path)
}
impl ProjectState {
    /// Start a newly allocated workspace with an identity for its first pane.
    /// Loading an existing workspace preserves any legacy null generations.
    pub fn new_owned() -> Self {
        let mut state = Self::default();
        state
            .terminal_epochs
            .insert(0, uuid::Uuid::new_v4().to_string());
        state
    }

    pub fn load(config: &Config) -> Result<Self> {
        let model = data_root()?.join(format!("{}.model.json", config.workspace));
        let path = if model.exists() {
            model
        } else {
            data_root()?.join(format!("{}.layout.json", config.workspace))
        };
        let mut state: Self = if path.exists() {
            serde_json::from_slice(&fs::read(&path)?)?
        } else if config.agent_mux.is_none()
            && config.adopted.is_empty()
            && crate::folders::owner(config).is_some_and(|f| f.workspace != config.workspace)
        {
            // A pre-folder bookmark without a saved model owns no terminal.
            Self {
                terminals: Vec::new(),
                ..Self::default()
            }
        } else {
            let mut s = Self::default();
            if config.agent.is_some() {
                s.agents = vec![s.agent];
                s.terminal = s.agent;
                s.terminal_launch_pending.push(s.agent);
            }
            if !config.project_host
                && config
                    .call(0, &config.request(0, "inspect"))
                    .ok()
                    .is_some_and(|v| v["command"] == "codex")
            {
                s.agent = 0;
                s.agents = vec![0];
                s.terminal = 1;
                s.terminals = vec![1];
            }
            s
        };
        let baseline = if path.exists() {
            serde_json::from_slice(&fs::read(&path)?)?
        } else {
            serde_json::Value::Null
        };
        state.migrate_terminals(config);
        // Earlier releases saved the automatic 16px default as a numeric value.
        // Preserve non-default user zooms while returning untouched defaults to inheritance.
        if !state.terminal_font_explicit && state.terminal_font_size == 16 {
            state.terminal_font_size = 0;
        }
        state.validate()?;
        let mut baseline = baseline;
        if baseline.is_object() {
            baseline["__config"] = serde_json::to_value(config)?;
        }
        *state.baseline.borrow_mut() = baseline;
        Ok(state)
    }
    pub fn agent_ids(&self) -> Vec<usize> {
        if self.agents.is_empty() && !self.terminal_first {
            vec![self.agent]
        } else {
            self.agents.clone()
        }
    }
    pub fn terminal_ids(&self) -> Vec<usize> {
        let mut ids = self.terminals.clone();
        for id in self.agent_ids() {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        ids
    }
    fn migrate_terminals(&mut self, config: &Config) {
        if let Some(source) = &config.agent_mux {
            self.reserved_slots = source
                .panes
                .keys()
                .copied()
                .filter(|id| config.canonical_pane(*id) != *id)
                .collect();
        }
        if !self.terminal_first {
            let hints = self.agent_ids();
            if self.space == Space::Agent {
                self.terminal = self.agent;
            }
            self.agents = hints;
            self.terminal_first = true;
        }
        if self.space == Space::Agent {
            self.space = Space::Terminals;
        }
        // the multiplexer's legacy agent shortcut may alias an existing terminal slot.
        // Normalize only our metadata; preserve its original session/process.
        let imported: Vec<_> = self
            .agents
            .iter()
            .copied()
            .filter(|id| {
                config
                    .agent_mux
                    .as_ref()
                    .is_some_and(|h| h.panes.contains_key(id))
            })
            .collect();
        for id in imported {
            let canonical = config.canonical_pane(id);
            if !self.terminals.contains(&canonical) {
                self.terminals.push(canonical);
            }
            self.agents.retain(|agent| *agent != id);
        }
        self.terminal = config.canonical_pane(self.terminal);
        self.split_panes = self
            .split_panes
            .map(|pair| pair.map(|id| config.canonical_pane(id)));
        if self.split_panes.is_some_and(|pair| pair[0] == pair[1]) {
            self.split_panes = None;
        }
        for (id, label) in self.agent_labels.clone() {
            self.terminal_labels
                .entry(config.canonical_pane(id))
                .or_insert(label);
        }
        self.agent_labels.retain(|id, _| self.agents.contains(id));
        self.terminal_launch_pending = self
            .terminal_launch_pending
            .iter()
            .map(|id| config.canonical_pane(*id))
            .collect();
        let ids = self.terminal_ids();
        self.terminal_launch_pending.retain(|id| ids.contains(id));
        if let Some(tree) = &mut self.pane_tree {
            tree.map_ids(&|id| config.canonical_pane(id));
        }
        self.repair_view();
    }
    pub fn add_agent(&mut self) -> Result<usize> {
        let mut agents = self.agent_ids();
        let id = (0..32)
            .find(|id| {
                !agents.contains(id)
                    && !self.terminals.contains(id)
                    && !self.reserved_slots.contains(id)
            })
            .ok_or_else(|| anyhow::anyhow!("Session limit reached (32)"))?;
        self.terminal_epochs
            .insert(id, uuid::Uuid::new_v4().to_string());
        agents.push(id);
        self.terminal_launch_pending.push(id);
        self.agents = agents;
        self.agent = id;
        self.terminal = id;
        self.space = if self.terminal_first {
            Space::Terminals
        } else {
            Space::Agent
        };
        Ok(id)
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.native_sources.len() <= 32,
            "Too many native source references"
        );
        for (pane, source) in &self.native_sources {
            source.validate()?;
            ensure!(
                self.terminal_ids().contains(pane)
                    && source.binding.pane == *pane
                    && self.terminal_epochs.get(pane) == Some(&source.binding.terminal_epoch),
                "Native source belongs to an obsolete pane epoch"
            );
        }

        ensure!(
            self.terminal_plugins.len() <= 32
                && self.terminal_plugins.iter().all(|(pane, id)| self
                    .terminal_ids()
                    .contains(pane)
                    && self.terminal_epochs.contains_key(pane)
                    && uuid::Uuid::parse_str(id).is_ok()),
            "Invalid plugin pane ownership"
        );

        ensure!(
            self.terminal_launch_pending.len() <= 32
                && self
                    .terminal_launch_pending
                    .iter()
                    .all(|id| self.terminal_ids().contains(id)),
            "Invalid pending terminal launch"
        );
        ensure!(
            self.pane_tree
                .as_ref()
                .is_none_or(|tree| tree.valid(&self.terminal_ids())),
            "Invalid pane layout"
        );
        ensure!(
            self.terminal_commands
                .iter()
                .all(|(pane, command)| self.terminal_ids().contains(pane)
                    && !command.trim().is_empty()
                    && command.len() <= 262144
                    && !command.contains('\0')),
            "Invalid saved terminal command"
        );
        ensure!(
            self.terminal_directories
                .iter()
                .all(
                    |(pane, directory)| self.terminal_commands.contains_key(pane)
                        && directory.starts_with('/')
                        && directory.len() <= 4096
                        && !directory.contains('\0')
                ),
            "Invalid saved terminal directory"
        );
        let agents = self.agent_ids();
        let mut unique = agents.clone();
        unique.sort();
        unique.dedup();
        ensure!(
            (self.terminal_first || !agents.is_empty())
                && agents.len() == unique.len()
                && (agents.is_empty() || agents.contains(&self.agent))
                && agents
                    .iter()
                    .all(|id| *id < 32 && !self.terminals.contains(id)),
            "Invalid agent sessions"
        );
        for (id, label) in &self.agent_labels {
            ensure!(agents.contains(id), "Label belongs to a missing agent");
            validate_label(label)?;
        }
        for (id, label) in &self.terminal_labels {
            ensure!(
                self.terminal_ids().contains(id),
                "Label belongs to a missing terminal"
            );
            validate_label(label)?;
        }
        ensure!(
            self.terminal_font_size == 0 || (10..=32).contains(&self.terminal_font_size),
            "Terminal font size must be 10–32 pixels"
        );
        ensure!(
            self.split_ratio.is_finite() && (0.2..=0.8).contains(&self.split_ratio),
            "Invalid split ratio"
        );
        ensure!(
            self.agent < 32
                && self.terminal_ids().len() <= 32
                && self.terminals.iter().all(|i| *i < 32),
            "Invalid session list"
        );
        ensure!(
            self.terminal_ids().is_empty() || self.terminal_ids().contains(&self.terminal),
            "Selected terminal is missing"
        );
        if let Some(pair) = self.split_panes {
            ensure!(
                pair[0] != pair[1] && pair.iter().all(|id| self.terminal_ids().contains(id)),
                "Invalid split terminals"
            );
        }
        let mut ids = self.terminals.clone();
        ids.sort();
        ids.dedup();
        ensure!(ids.len() == self.terminals.len(), "Duplicate terminal IDs");
        Ok(())
    }
    pub fn save(&self, config: &Config) -> Result<()> {
        self.validate()?;
        let _transaction = crate::project_sync::transaction(config)?;
        let root = data_root()?;
        let path = root.join(format!("{}.model.json", config.workspace));
        let mut local = serde_json::to_value(self)?;
        let latest = fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| local.clone());
        let merged = crate::project_sync::merge(&self.baseline.borrow(), &local, &latest);
        let mut durable: Self = serde_json::from_value(merged)?;
        durable.repair_view();
        durable.validate()?;
        // This is the common commit point for splits, plugins, transfers and
        // API clients, including views opened before a folder was registered.
        // Existing processes may always reconnect, update and exit.
        let durable_value = serde_json::to_value(&durable)?;
        let panes_changed = ["terminals", "agents"]
            .iter()
            .any(|key| latest[*key] != durable_value[*key]);
        if panes_changed {
            // Older models may carry implicit slots, including an agent
            // alias. Normalize those before checking for newly added IDs.
            let mut prior: Self = serde_json::from_value(latest.clone())?;
            prior.migrate_terminals(config);
            let saved = prior.terminal_ids();
            if durable.terminal_ids().iter().any(|id| !saved.contains(id)) {
                crate::folders::require_owner(config)?;
            }
        }
        starcore::fs::write_private(&path, &serde_json::to_vec_pretty(&durable)?)?;
        let local_config = serde_json::to_value(config)?;
        let config_path = root.join(format!("{}.json", config.workspace));
        let mut merged_config: serde_json::Value = fs::read(&config_path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| local_config.clone());
        let previous_config = merged_config.clone();
        let baseline_config = self.baseline.borrow()["__config"].clone();
        for (key, value) in local_config.as_object().unwrap() {
            if baseline_config.is_null() || baseline_config[key] != *value {
                merged_config[key] = value.clone();
            }
        }
        let config_changed = !config_path.exists() || previous_config != merged_config;
        if config_changed {
            starcore::fs::write_private(&config_path, &serde_json::to_vec_pretty(&merged_config)?)?;
        }
        let runtime_path = crate::runtime::root()?.join(format!("{}.json", config.workspace));
        if config_changed && runtime_path.exists() {
            starcore::fs::write_private(
                &runtime_path,
                &serde_json::to_vec_pretty(&merged_config)?,
            )?;
        }
        local["__config"] = local_config;
        *self.baseline.borrow_mut() = local;
        if config_changed
            || panes_changed
            || ["terminal_epochs", "terminal_labels"]
                .iter()
                .any(|key| latest[*key] != durable_value[*key])
        {
            // Folder tabs can be visible in another window even while its
            // active terminal belongs to a different backing workspace.
            catalog_changed()?;
            let event_config: Config = serde_json::from_value(merged_config)?;
            crate::automation::journal::project_saved(&event_config, &durable)?;
        }
        crate::layout_snapshots::take_if_due();
        Ok(())
    }
    pub fn save_view(&self, config: &Config, frontend: &str) -> Result<()> {
        let directory = data_root()?.join("views").join(frontend);
        fs::create_dir_all(&directory)?;
        starcore::fs::write_private(
            &directory.join(format!("{}.json", config.workspace)),
            &serde_json::to_vec(self)?,
        )
    }
    pub fn load_view(config: &Config, frontend: &str) -> Result<Self> {
        let mut state = Self::load(config)?;
        if let Ok(bytes) = fs::read(
            data_root()?
                .join("views")
                .join(frontend)
                .join(format!("{}.json", config.workspace)),
        ) {
            let view: serde_json::Value = serde_json::from_slice(&bytes)?;
            let mut local = serde_json::to_value(&state)?;
            for key in crate::project_sync::VIEW {
                if let Some(value) = view.get(*key) {
                    local[*key] = value.clone();
                }
            }
            let baseline = state.baseline.clone();
            state = serde_json::from_value(local)?;
            state.baseline = baseline;
        }
        state.repair_view();
        Ok(state)
    }
    pub fn sync_shared(&mut self, config: &Config) -> Result<bool> {
        let path = data_root()?.join(format!("{}.model.json", config.workspace));
        let Ok(bytes) = fs::read(path) else {
            return Ok(false);
        };
        let latest: serde_json::Value = serde_json::from_slice(&bytes)?;
        let local = serde_json::to_value(&self)?;
        let mut result = local.clone();
        for key in crate::project_sync::SHARED {
            if let Some(value) = latest.get(*key) {
                result[*key] = value.clone();
            }
        }
        if local == result {
            return Ok(false);
        }
        let config_baseline = self.baseline.borrow()["__config"].clone();
        *self = serde_json::from_value(result)?;
        let mut latest = latest;
        latest["__config"] = config_baseline;
        *self.baseline.borrow_mut() = latest;
        self.repair_view();
        Ok(true)
    }
    pub(crate) fn repair_view(&mut self) {
        if self
            .plugin_overlay
            .as_ref()
            .is_some_and(|o| !self.terminal_ids().contains(&o.pane))
        {
            self.restore_plugin_overlay();
        }
        let ids = self.terminal_ids();
        if !ids.contains(&self.terminal) {
            self.terminal = ids.first().copied().unwrap_or(0)
        }
        if let Some(tree) = self.pane_tree.take() {
            let retained = tree.retain(&ids);
            if let Some(tree) = &retained
                && !tree.ids().contains(&self.terminal)
            {
                self.terminal = tree.ids()[0];
            }
            self.install_tree(retained);
            return;
        }
        if self.split
            && (ids.len() < 2
                || self
                    .split_panes
                    .is_some_and(|p| p.iter().any(|id| !ids.contains(id))))
        {
            self.split = false;
            self.split_panes = None;
        }
    }
    pub fn add_background_terminal(&mut self) -> Result<usize> {
        let mut addition = self.clone();
        let pane = addition.add_terminal()?;
        self.terminals = addition.terminals;
        self.terminal_epochs = addition.terminal_epochs;
        Ok(pane)
    }
    pub fn free_terminal_slots(&self) -> impl Iterator<Item = usize> + '_ {
        let used = self.terminal_ids();
        (0..32).filter(move |i| !used.contains(i) && !self.reserved_slots.contains(i))
    }
    pub fn add_terminal(&mut self) -> Result<usize> {
        let id = self
            .free_terminal_slots()
            .next()
            .ok_or_else(|| anyhow::anyhow!("Terminal limit reached"))?;
        self.terminal_epochs
            .insert(id, uuid::Uuid::new_v4().to_string());
        self.terminals.push(id);
        self.select_terminal(id);
        self.space = Space::Terminals;
        Ok(id)
    }
    pub fn remove_terminal(&mut self, pane: usize) -> bool {
        if self.plugin_overlay.as_ref().is_some_and(|o| o.pane == pane) {
            self.restore_plugin_overlay();
        }
        let tree = self.split.then(|| self.unzoomed_tree()).flatten();
        let ids = self.terminal_ids();
        let Some(index) = ids.iter().position(|id| *id == pane) else {
            return false;
        };
        let neighbor = self.visible().into_iter().find(|id| *id != pane);
        self.terminal_first = true;
        self.terminal_epochs.remove(&pane);
        self.native_sources.remove(&pane);
        self.terminals.retain(|id| *id != pane);
        self.agents.retain(|id| *id != pane);
        self.terminal_labels.remove(&pane);
        self.terminal_commands.remove(&pane);
        self.terminal_directories.remove(&pane);
        self.terminal_plugins.remove(&pane);
        self.terminal_launch_pending.retain(|id| *id != pane);
        self.agent_labels.remove(&pane);
        if self.agent == pane {
            self.agent = self.agents.first().copied().unwrap_or(1);
        }
        let remaining = self.terminal_ids();
        if self.split
            && (self.split_panes.is_some_and(|pair| pair.contains(&pane))
                || remaining.len() < 2
                || (self.split_panes.is_none() && ids.contains(&pane)))
        {
            self.split = false;
            self.split_panes = None;
        }
        if self.terminal == pane {
            self.terminal = neighbor
                .filter(|id| remaining.contains(id))
                .or_else(|| {
                    remaining
                        .get(index.min(remaining.len().saturating_sub(1)))
                        .copied()
                })
                .unwrap_or(0);
        }
        if let Some(tree) = tree {
            let retained = tree.retain(&remaining);
            if let Some(tree) = &retained
                && !tree.ids().contains(&self.terminal)
            {
                self.terminal = tree.ids()[0];
            }
            self.install_tree(retained);
        }
        true
    }
    pub fn select_terminal(&mut self, id: usize) {
        if self.plugin_overlay.as_ref().is_some_and(|o| o.pane != id) {
            self.restore_plugin_overlay();
        }
        if let Some(tree) = &mut self.pane_tree
            && !tree.ids().contains(&id)
        {
            tree.replace(self.terminal, id);
        }
        if let Some(pair) = &mut self.split_panes
            && !pair.contains(&id)
        {
            let half = usize::from(pair[1] == self.terminal);
            pair[half] = id;
        }
        self.terminal = id;
    }
    pub fn toggle_split(&mut self) -> Result<()> {
        if self.terminal_ids().is_empty() {
            self.add_terminal()?;
            return Ok(());
        }
        if self.split {
            self.install_tree(None);
        } else {
            self.split_pane(crate::panes::Axis::Right)?;
        }
        self.space = Space::Terminals;
        Ok(())
    }
    pub fn selected(&self) -> usize {
        if self.space == Space::Agent {
            self.agent
        } else {
            self.terminal
        }
    }
    pub fn visible(&self) -> Vec<usize> {
        self.layout_tree()
            .map(|tree| tree.ids())
            .unwrap_or_default()
    }
    pub fn unzoomed_tree(&self) -> Option<crate::panes::Tree> {
        use crate::panes::{Axis, Tree};
        if self.terminal_ids().is_empty() {
            return None;
        }
        if self.split {
            if let Some(tree) = &self.pane_tree
                && tree.valid(&self.terminal_ids())
            {
                return Some(tree.clone());
            }
            if let Some(pair) = self.split_panes
                && pair.iter().all(|id| self.terminal_ids().contains(id))
            {
                return Some(Tree::pair(
                    pair[0],
                    pair[1],
                    Axis::Right,
                    (self.split_ratio * 10000.) as u16,
                ));
            }
            if let Some(other) = self
                .terminal_ids()
                .into_iter()
                .find(|id| *id != self.terminal)
            {
                let (a, b) = (self.terminal.min(other), self.terminal.max(other));
                return Some(Tree::pair(
                    a,
                    b,
                    Axis::Right,
                    (self.split_ratio * 10000.) as u16,
                ));
            }
        }
        Some(Tree::leaf(self.terminal))
    }
    pub fn layout_tree(&self) -> Option<crate::panes::Tree> {
        if self.terminal_ids().is_empty() || self.space == Space::Apps {
            None
        } else if self.space == Space::Agent {
            Some(crate::panes::Tree::leaf(self.agent))
        } else if self.pane_zoom {
            Some(crate::panes::Tree::leaf(self.terminal))
        } else {
            self.unzoomed_tree()
        }
    }
    fn install_tree(&mut self, tree: Option<crate::panes::Tree>) {
        let tree = tree.filter(|t| t.ids().len() > 1);
        self.split = tree.is_some();
        self.split_panes = tree.as_ref().and_then(|t| t.ids().try_into().ok());
        if let Some(t) = &tree {
            self.split_ratio = t.root_ratio().clamp(0.2, 0.8);
        }
        self.pane_tree = tree;
        if !self.split {
            self.pane_zoom = false;
        }
    }
    pub fn split_pane(&mut self, axis: crate::panes::Axis) -> Result<()> {
        if self.terminal_ids().is_empty() {
            self.add_terminal()?;
            return Ok(());
        }
        let previous = self.terminal;
        let mut tree = self.unzoomed_tree().unwrap();
        let fresh = self.add_terminal()?;
        ensure!(
            tree.split(previous, fresh, axis),
            "Focused pane is missing from layout"
        );
        self.install_tree(Some(tree));
        self.terminal = fresh;
        self.pane_zoom = false;
        self.space = Space::Terminals;
        Ok(())
    }
    pub fn split_with_tab(
        &mut self,
        anchor: usize,
        tab: usize,
        axis: crate::panes::Axis,
    ) -> Result<()> {
        ensure!(
            self.plugin_overlay.is_none(),
            "Close the plugin overlay first"
        );
        ensure!(
            self.terminal_ids().contains(&tab),
            "Terminal tab is missing"
        );
        let mut tree = self.unzoomed_tree().context("No terminal layout")?;
        ensure!(
            !tree.ids().contains(&tab),
            "Terminal is already in the split layout"
        );
        ensure!(
            tree.split(anchor, tab, axis),
            "Target pane is outside the current split layout"
        );
        self.install_tree(Some(tree));
        self.terminal = tab;
        self.pane_zoom = false;
        self.space = Space::Terminals;
        Ok(())
    }
    pub fn close_pane(&mut self, pane: usize) -> bool {
        if let Some(overlay) = &self.plugin_overlay {
            return overlay.pane == pane && self.restore_plugin_overlay();
        }
        let Some(tree) = self.unzoomed_tree().filter(|_| self.split) else {
            return false;
        };
        let mut ids = tree.ids();
        let Some(index) = ids.iter().position(|id| *id == pane) else {
            return false;
        };
        ids.remove(index);
        let Some(&first) = ids.first() else {
            return false;
        };
        if self.terminal == pane {
            self.terminal = first;
            self.pane_zoom = false;
        }
        self.install_tree(tree.retain(&ids));
        true
    }
    pub fn resize_pane(&mut self, path: &[bool], ratio: u16) {
        if let Some(mut tree) = self.unzoomed_tree() {
            tree.set_ratio(path, ratio);
            self.install_tree(Some(tree));
        }
    }
    pub fn move_pane_to_edge(
        &mut self,
        pane: usize,
        axis: crate::panes::Axis,
        leading: bool,
    ) -> Result<()> {
        use crate::panes::Tree;
        let ids = self.terminal_ids();
        ensure!(ids.contains(&pane), "Terminal no longer exists");
        ensure!(self.plugin_overlay.is_none(), "Close the plugin pane first");
        let tree = self.unzoomed_tree().context("No terminal layout")?;
        let remaining = ids.into_iter().filter(|id| *id != pane).collect::<Vec<_>>();
        let rest = tree
            .retain(&remaining)
            .context("There is no other visible pane")?;
        let pane_leaf = Tree::leaf(pane);
        let (first, second, ratio) = if leading {
            (pane_leaf, rest, 3500)
        } else {
            (rest, pane_leaf, 6500)
        };
        self.install_tree(Some(Tree::Split {
            axis,
            ratio,
            first: Box::new(first),
            second: Box::new(second),
        }));
        self.terminal = pane;
        self.pane_zoom = false;
        self.space = Space::Terminals;
        Ok(())
    }
    pub fn swap_panes(&mut self, a: usize, b: usize) {
        if let Some(mut tree) = self.unzoomed_tree() {
            tree.swap(a, b);
            self.install_tree(Some(tree));
        }
    }
}
pub fn catalog_changed() -> Result<()> {
    starcore::fs::write_private(
        &data_root()?.join("catalog-version"),
        uuid::Uuid::new_v4().as_bytes(),
    )
}
pub fn catalog(current: &Config) -> Vec<Config> {
    let mut projects = crate::session_catalog::projects();
    projects.retain(|p| p.workspace != current.workspace);
    if !crate::portfolio_agent::is_space(&current.workspace) {
        projects.push(current.clone());
    }
    let mut configs = crate::folders::members(current, &projects);
    configs.sort_by(|a, b| {
        a.agent_mux
            .as_ref()
            .map(|h| h.order)
            .unwrap_or(usize::MAX)
            .cmp(&b.agent_mux.as_ref().map(|h| h.order).unwrap_or(usize::MAX))
            .then_with(|| a.workspace.cmp(&b.workspace))
    });
    configs
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn app_view_and_metadata_survive_model_repair() {
        let mut state = ProjectState {
            space: Space::Apps,
            app_command: "saved-app".into(),
            app_targets: vec![AppTarget {
                host: Some("remote".into()),
                directory: "/project".into(),
                helper: "starflux".into(),
            }],
            ..ProjectState::default()
        };
        state.repair_view();
        assert_eq!(state.space, Space::Apps);
        assert!(state.visible().is_empty());
        assert_eq!(state.app_command, "saved-app");
        assert_eq!(state.app_targets[0].host.as_deref(), Some("remote"));
    }
    #[test]
    fn exiting_a_split_terminal_focuses_its_neighbor_and_removes_its_metadata() {
        let mut state = ProjectState::default();
        state.add_terminal().unwrap();
        state.select_terminal(0);
        state.toggle_split().unwrap();
        assert_eq!(state.visible(), vec![0, 2]);
        state.terminal_labels.insert(2, "Exited".into());
        assert!(state.remove_terminal(2));
        assert_eq!(state.terminal, 0);
        assert!(!state.split);
        assert_eq!(state.visible(), vec![0]);
        assert_eq!(state.terminal_ids(), vec![0, 1]);
        assert!(!state.terminal_labels.contains_key(&2));
        state.validate().unwrap();
    }
    #[test]
    fn exiting_last_terminal_keeps_an_empty_project_and_reuses_the_slot_on_request() {
        let mut state = ProjectState::default();
        assert!(state.remove_terminal(0));
        assert!(state.terminal_ids().is_empty());
        assert!(state.visible().is_empty());
        state.validate().unwrap();
        let restored: ProjectState =
            serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
        restored.validate().unwrap();
        assert!(restored.terminal_ids().is_empty());
        assert!(!state.remove_terminal(0));
        assert_eq!(state.add_terminal().unwrap(), 0);
        state.validate().unwrap();
    }
    #[test]
    fn exiting_a_hidden_terminal_preserves_the_current_split() {
        let mut state = ProjectState::default();
        state.add_terminal().unwrap();
        state.select_terminal(0);
        state.toggle_split().unwrap();
        assert!(state.remove_terminal(1));
        assert_eq!(state.visible(), vec![0, 2]);
        assert!(state.split);
        state.validate().unwrap();
    }
    #[test]
    fn split_opens_a_fresh_shell_and_keeps_the_other_tabs_out() {
        let mut state = ProjectState::default();
        state.add_terminal().unwrap();
        state.add_terminal().unwrap();
        state.select_terminal(1);
        state.toggle_split().unwrap();
        assert_eq!(state.terminal, 3);
        assert_eq!(state.visible(), vec![1, 3]);
        state.select_terminal(1);
        assert_eq!(state.visible(), vec![1, 3]);
        state.select_terminal(2);
        assert_eq!(state.visible(), vec![2, 3]);
        let loaded: ProjectState =
            serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
        assert_eq!(loaded.visible(), vec![2, 3]);
        loaded.validate().unwrap();
        state.toggle_split().unwrap();
        assert_eq!(state.visible(), vec![2]);
        state.toggle_split().unwrap();
        assert_eq!(state.visible(), vec![2, 4]);
    }
    #[test]
    fn split_at_capacity_preserves_the_current_view() {
        let mut state = ProjectState::default();
        for _ in 1..32 {
            state.add_terminal().unwrap();
        }
        assert!(state.toggle_split().is_err());
        assert!(!state.split);
        assert_eq!(state.visible(), vec![31]);
        assert_eq!(state.split_panes, None);
    }
    #[test]
    fn legacy_and_multiple_agents_keep_distinct_durable_sessions() {
        for original in [0, 1, 31] {
            let terminal = if original == 0 { 1 } else { 0 };
            let mut state: ProjectState = serde_json::from_value(serde_json::json!({
                "agent": original, "terminal": terminal, "terminals": [terminal]
            }))
            .unwrap();
            assert_eq!(state.agent_ids(), vec![original]);
            let next = state.add_agent().unwrap();
            assert_ne!(next, original);
            assert_ne!(next, terminal);
            let shell = state.add_terminal().unwrap();
            assert!(!state.agent_ids().contains(&shell));
            let restored: ProjectState =
                serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
            assert_eq!(restored.agent_ids(), vec![original, next]);
            assert_eq!(restored.agent, next);
            restored.validate().unwrap();
        }
        let mut state = ProjectState {
            terminal_first: false,
            ..Default::default()
        };
        for _ in 0..30 {
            state.add_agent().unwrap();
        }
        assert_eq!(state.agent_ids().len(), 31);
        assert!(state.add_agent().is_err());
        assert!(state.add_terminal().is_err());
        state.validate().unwrap();
    }
    #[test]
    fn renamed_tabs_round_trip_without_changing_session_identity() {
        let mut state = ProjectState::default();
        state.terminal_labels.insert(0, "Build / café".into());
        let loaded: ProjectState =
            serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
        loaded.validate().unwrap();
        assert_eq!(loaded.selected(), state.selected());
        assert_eq!(loaded.terminals, state.terminals);
        assert_eq!(loaded.terminal_labels[&0], "Build / café");
        let mut invalid = loaded;
        invalid.terminal_labels.insert(31, "Unknown".into());
        assert!(invalid.validate().is_err());
        for label in ["", "  ", "hello\nworld", "hello\0world"] {
            assert!(validate_label(label).is_err());
        }
        assert!(validate_label(&"a".repeat(65)).is_err());
    }
    #[test]
    fn nested_layout_survives_focus_zoom_close_and_unrelated_exit() {
        use crate::panes::Axis;
        let mut state = ProjectState::default();
        state.split_pane(Axis::Right).unwrap();
        state.split_pane(Axis::Down).unwrap();
        state.select_terminal(0);
        state.split_pane(Axis::Down).unwrap();
        assert_eq!(state.visible(), vec![0, 3, 1, 2]);
        let tree = state.pane_tree.clone();
        state.select_terminal(1);
        assert_eq!(state.pane_tree, tree);
        state.pane_zoom = true;
        assert_eq!(state.visible(), vec![1]);
        state.pane_zoom = false;
        let restored: ProjectState =
            serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
        assert_eq!(restored.pane_tree, tree);
        restored.validate().unwrap();
        assert!(state.close_pane(1));
        assert_eq!(state.visible(), vec![0, 3, 2]);
        assert!(state.terminal_ids().contains(&1));
        state.remove_terminal(1);
        assert_eq!(state.visible(), vec![0, 3, 2]);
        state.remove_terminal(3);
        assert_eq!(state.visible(), vec![0, 2]);
        state.validate().unwrap();
    }
    #[test]
    fn shared_exit_focuses_the_remaining_visible_leaf() {
        let mut state = ProjectState::default();
        for _ in 0..3 {
            state.add_terminal().unwrap();
        }
        state.pane_tree = Some(crate::panes::Tree::pair(
            0,
            3,
            crate::panes::Axis::Right,
            5000,
        ));
        state.split = true;
        state.terminal = 0;
        state.terminals.retain(|id| *id != 0);
        state.terminal_epochs.remove(&0);
        state.repair_view();
        assert_eq!(state.visible(), vec![3]);
        assert_eq!(state.terminal, 3);
        assert!(!state.split);
    }
    #[test]
    fn nested_layout_respects_terminal_capacity_without_partial_mutation() {
        let mut state = ProjectState::default();
        for i in 0..31 {
            state
                .split_pane(if i % 2 == 0 {
                    crate::panes::Axis::Right
                } else {
                    crate::panes::Axis::Down
                })
                .unwrap();
        }
        state.validate().unwrap();
        assert_eq!(state.visible().len(), 32);
        let before = serde_json::to_value(&state).unwrap();
        assert!(state.split_pane(crate::panes::Axis::Right).is_err());
        assert_eq!(before, serde_json::to_value(&state).unwrap());
    }
    #[test]
    fn terminals_are_primary_and_legacy_sessions_migrate_without_new_ids() {
        let mut state = ProjectState::default();
        assert!(state.agent_ids().is_empty());
        assert_eq!(state.visible(), vec![0]);
        let second = state.add_terminal().unwrap();
        assert_eq!(second, 1);
        state.split = true;
        assert_eq!(state.visible(), vec![0, 1]);
        state.terminal = 0;
        assert_eq!(state.visible(), vec![0, 1]);
        let config: Config = serde_json::from_value(serde_json::json!({"workspace":"migration","host":null,"directory":null,"agent":"codex","executable":"starflux"})).unwrap();
        let mut legacy: ProjectState = serde_json::from_value(serde_json::json!({"space":"agent","agent":1,"agents":[1,3],"terminal":0,"terminals":[0,2],"agent_labels":{"3":"Review"}})).unwrap();
        legacy.migrate_terminals(&config);
        assert_eq!(legacy.terminal_ids(), vec![0, 2, 1, 3]);
        assert_eq!(legacy.terminal, 1);
        assert_eq!(legacy.space, Space::Terminals);
        assert_eq!(legacy.terminal_labels[&3], "Review");
        legacy.validate().unwrap();
        legacy.migrate_terminals(&config);
        assert_eq!(legacy.terminal_ids(), vec![0, 2, 1, 3]);
        legacy.terminal = 3;
        legacy.validate().unwrap();
        let mut restored: ProjectState =
            serde_json::from_slice(&serde_json::to_vec(&legacy).unwrap()).unwrap();
        restored.validate().unwrap();
        assert_eq!(restored.add_terminal().unwrap(), 4);
    }
}
