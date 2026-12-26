//! Application preferences live independently of project and session metadata.
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
    #[serde(default = "crate::appearance::default_theme")]
    pub theme: String,
    /// auto, soft or classic: see [`crate::appearance::SHAPES`].
    #[serde(default = "crate::appearance::default_shape")]
    pub shape: String,
    #[serde(flatten)]
    extra: BTreeMap<String, serde_json::Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: crate::appearance::default_theme(),
            shape: crate::appearance::default_shape(),
            extra: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollSpeeds {
    codex: u8,
    claude: u8,
}

impl ScrollSpeeds {
    pub const NORMAL: Self = Self {
        codex: 1,
        claude: 1,
    };
    pub const MAX: u8 = 8;

    pub fn multiplier(self, agent: Option<&str>) -> usize {
        match agent {
            Some("codex") => self.codex.into(),
            Some("claude") => self.claude.into(),
            _ => 1,
        }
    }
}

impl Settings {
    pub fn path() -> Result<PathBuf> {
        let directory = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::home_dir().map(|home| home.join(".config")))
            .context("No configuration directory")?;
        Ok(directory.join("starflux/config.json"))
    }

    pub fn default_harness() -> Result<crate::portfolio_agent::Cli> {
        let settings = Self::read(&Self::path()?)?;
        match settings
            .extra
            .get("default_harness")
            .and_then(|v| v.as_str())
        {
            None | Some("codex") => Ok(crate::portfolio_agent::Cli::Codex),
            Some("claude") => Ok(crate::portfolio_agent::Cli::Claude),
            Some(other) => anyhow::bail!("Unsupported portfolio harness: {other}"),
        }
    }

    fn read(path: &Path) -> Result<Self> {
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .with_context(|| format!("Read application settings {}", path.display())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.into()),
        }
    }

    /// Whether agents running at a shutdown come back after the restart, and
    /// how long to wait after each before the next. On by default, two
    /// seconds apart; `restore_agents` and `restore_agents_delay_ms` change it.
    pub fn agent_restore() -> Result<(bool, std::time::Duration)> {
        let settings = Self::read(&Self::path()?)?;
        Ok(settings.restore())
    }

    fn restore(&self) -> (bool, std::time::Duration) {
        let enabled = self
            .extra
            .get("restore_agents")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);
        let delay = self
            .extra
            .get("restore_agents_delay_ms")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(2000)
            .min(60_000);
        (enabled, std::time::Duration::from_millis(delay))
    }

    pub(crate) fn scroll_speeds(&self) -> ScrollSpeeds {
        let speed = |key: &str| {
            self.extra
                .get(key)
                .and_then(serde_json::Value::as_u64)
                .filter(|v| (1..=u64::from(ScrollSpeeds::MAX)).contains(v))
                .unwrap_or(1) as u8
        };
        ScrollSpeeds {
            codex: speed("codex_scroll_speed"),
            claude: speed("claude_scroll_speed"),
        }
    }

    pub fn interface() -> Result<(crate::appearance::Appearance, ScrollSpeeds)> {
        let settings = Self::read(&Self::path()?)?;
        Ok((settings.load()?, settings.scroll_speeds()))
    }

    pub fn set_scroll_speed(agent: &str, speed: u8) -> Result<ScrollSpeeds> {
        Self::write_scroll_speed(&Self::path()?, agent, speed)
    }

    fn write_scroll_speed(path: &Path, agent: &str, speed: u8) -> Result<ScrollSpeeds> {
        anyhow::ensure!(matches!(agent, "codex" | "claude"), "Unknown agent");
        anyhow::ensure!(
            (1..=ScrollSpeeds::MAX).contains(&speed),
            "Invalid scroll speed"
        );
        let mut settings = Self::read(path)?;
        settings
            .extra
            .insert(format!("{agent}_scroll_speed"), speed.into());
        fs::create_dir_all(path.parent().context("No settings parent")?)?;
        crate::automation::persist(path, &serde_json::to_vec_pretty(&settings)?)?;
        Ok(settings.scroll_speeds())
    }

    pub fn appearance() -> Result<crate::appearance::Appearance> {
        Self::read(&Self::path()?)?.load()
    }

    fn load(&self) -> Result<crate::appearance::Appearance> {
        Ok(crate::appearance::Appearance::load(&self.theme)?.shaped(&self.shape))
    }

    pub fn set_shape(shape: &str) -> Result<crate::appearance::Appearance> {
        Self::write_shape(&Self::path()?, shape)
    }

    fn write_shape(path: &Path, shape: &str) -> Result<crate::appearance::Appearance> {
        anyhow::ensure!(
            crate::appearance::SHAPES.contains(&shape),
            "Unknown shape '{shape}': use {}",
            crate::appearance::SHAPES.join(", ")
        );
        let mut settings = Self::read(path)?;
        settings.shape = shape.into();
        let appearance = settings.load()?;
        fs::create_dir_all(path.parent().context("No settings parent")?)?;
        crate::automation::persist(path, &serde_json::to_vec_pretty(&settings)?)?;
        Ok(appearance)
    }

    pub fn set_theme(theme: &str) -> Result<crate::appearance::Appearance> {
        Self::write_theme(&Self::path()?, theme)
    }

    fn write_theme(path: &Path, theme: &str) -> Result<crate::appearance::Appearance> {
        let mut settings = Self::read(path)?;
        settings.theme = crate::appearance::Appearance::load(theme)?.id;
        let appearance = settings.load()?;
        fs::create_dir_all(path.parent().context("No settings parent")?)?;
        crate::automation::persist(path, &serde_json::to_vec_pretty(&settings)?)?;
        Ok(appearance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_speeds_are_independent_bounded_and_preserve_other_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(&path, r#"{"theme":"harbor","restore_agents":false,"codex_scroll_speed":0,"claude_scroll_speed":99}"#).unwrap();
        assert_eq!(
            Settings::read(&path).unwrap().scroll_speeds(),
            ScrollSpeeds::NORMAL
        );
        Settings::write_scroll_speed(&path, "codex", 3).unwrap();
        Settings::write_scroll_speed(&path, "claude", 8).unwrap();
        assert!(Settings::write_scroll_speed(&path, "codex", 9).is_err());
        assert!(Settings::write_scroll_speed(&path, "other", 2).is_err());
        let s = Settings::read(&path).unwrap();
        assert_eq!(s.theme, "harbor");
        assert!(!s.restore().0);
        let speeds = s.scroll_speeds();
        assert_eq!(speeds.multiplier(Some("codex")), 3);
        assert_eq!(speeds.multiplier(Some("claude")), 8);
        assert_eq!(speeds.multiplier(None), 1);
        assert_eq!(speeds.multiplier(Some("other")), 1);
    }

    #[test]
    fn agents_come_back_paced_unless_turned_off() {
        let read = |text: &str| serde_json::from_str::<Settings>(text).unwrap().restore();
        let second = std::time::Duration::from_secs;
        assert_eq!(read("{}"), (true, second(2)));
        assert_eq!(
            read(r#"{"restore_agents":false,"restore_agents_delay_ms":500}"#),
            (false, std::time::Duration::from_millis(500))
        );
        assert_eq!(
            read(r#"{"restore_agents_delay_ms":999999}"#),
            (true, second(60))
        );
        assert_eq!(read(r#"{"restore_agents":"yes"}"#), (true, second(2)));
    }

    #[test]
    fn missing_settings_and_missing_theme_follow_system() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("config.json");
        assert_eq!(Settings::read(&path).unwrap().theme, "system");
        fs::write(&path, b"{}").unwrap();
        assert_eq!(Settings::read(&path).unwrap().theme, "system");
    }

    #[test]
    fn theme_changes_preserve_other_preferences_and_reject_invalid_values() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("config.json");
        fs::write(
            &path,
            br#"{"theme":"kanagawa","future_setting":{"enabled":true}}"#,
        )
        .unwrap();
        Settings::write_theme(&path, "system").unwrap();
        let saved = fs::read(&path).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&saved).unwrap();
        assert_eq!(value["theme"], "system");
        assert_eq!(value["future_setting"]["enabled"], true);
        assert!(Settings::write_theme(&path, "not-a-theme").is_err());
        assert_eq!(fs::read(&path).unwrap(), saved);
    }

    #[test]
    fn the_shape_setting_overrides_the_themes_own() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("config.json");
        assert_eq!(Settings::read(&path).unwrap().shape, "auto");
        assert!(Settings::write_theme(&path, "kanagawa").unwrap().soft);
        assert!(!Settings::write_shape(&path, "classic").unwrap().soft);
        // Changing the theme keeps the shape.
        assert!(!Settings::write_theme(&path, "harbor").unwrap().soft);
        assert!(Settings::write_shape(&path, "soft").unwrap().soft);
        assert!(Settings::write_theme(&path, "nextstep").unwrap().soft);
        assert!(!Settings::write_shape(&path, "classic").unwrap().soft);
        // Auto gives each theme its own shape, which is soft for the built-ins.
        assert!(Settings::write_shape(&path, "auto").unwrap().soft);
        let saved = fs::read(&path).unwrap();
        assert!(Settings::write_shape(&path, "round").is_err());
        assert_eq!(fs::read(&path).unwrap(), saved);
    }
}
