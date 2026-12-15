//! Claude Code colors drawn from the STAR/FLUX theme.
//!
//! Claude Code reads custom themes from `~/.claude/themes/<slug>.json`: a
//! preset to start from and token overrides. Each STAR/FLUX theme writes one,
//! `starflux-<theme>`, from its own terminal palette, and the Claude agents it
//! launches select it through their per-launch settings, so Claude's accent,
//! text, status and diff colors are the theme's. A theme's file depends only
//! on that theme, so any process may write it; `starflux-system` follows the
//! system theme, and Claude reloads it when it changes.
use crate::appearance::Appearance;
use anyhow::{Context, Result};
use serde_json::{Map, Value, json};
use starcore::theme::color::Rgb;
use std::path::PathBuf;

/// The Claude theme name for a STAR/FLUX theme.
pub fn slug(theme: &Appearance) -> String {
    format!("starflux-{}", theme.id)
}

fn rgb(hex: &str) -> Rgb {
    Rgb::parse_hex(hex).unwrap_or(Rgb::new(128, 128, 128))
}

fn mix(a: Rgb, b: Rgb, amount: f64) -> Rgb {
    let c = |x: u8, y: u8| (f64::from(x) * (1. - amount) + f64::from(y) * amount).round() as u8;
    Rgb::new(c(a.r, b.r), c(a.g, b.g), c(a.b, b.b))
}

/// `color` moved toward the terminal's far end until it reads on `bg`.
fn readable(color: Rgb, bg: Rgb) -> Rgb {
    let end = if bg.luminance() > 0.5 {
        Rgb::new(0, 0, 0)
    } else {
        Rgb::new(255, 255, 255)
    };
    (0..=100)
        .map(|i| mix(color, end, f64::from(i) / 100.))
        .find(|c| c.contrast(bg) >= TEXT_CONTRAST)
        .unwrap_or(end)
}

const TEXT_CONTRAST: f64 = 4.5;

/// Tokens Claude draws as text or rules on the terminal background.
const FOREGROUNDS: [&str; 10] = [
    "claude",
    "permission",
    "suggestion",
    "remember",
    "text",
    "success",
    "error",
    "warning",
    "merged",
    "planMode",
];

/// The theme file Claude Code reads. The chrome's colors are tuned for its
/// own surfaces, and a soft theme's terminal is a dark card on a light page,
/// so each is lifted until it reads on the terminal.
pub fn document(t: &Appearance) -> Value {
    let bg = rgb(&t.term_bg);
    let fg = rgb(&t.term_fg);
    let light = bg.luminance() > 0.5;
    let ink = |hex: &str| readable(rgb(hex), bg);
    let ansi = |i: usize, fallback: &str| ink(t.ansi.get(i).map_or(fallback, String::as_str));
    let accent = ink(&t.accent);
    let success = ink(&t.success);
    let error = ink(&t.error);
    let warning = ink(&t.warning);
    let magenta = ansi(5, &t.accent);
    let cyan = ansi(6, &t.accent);
    // Shimmer is the brighter sweep across animated text.
    let shimmer = |c: Rgb| mix(c, if light { bg } else { fg }, 0.35);
    // Diff rows tint the terminal; changed words tint it more strongly.
    let tint = |c: Rgb, amount: f64| mix(bg, c, amount);
    let soft_fg = |amount: f64| mix(fg, bg, amount);
    let colors: [(&str, Rgb); 30] = [
        ("claude", accent),
        ("claudeShimmer", shimmer(accent)),
        ("permission", accent),
        ("permissionShimmer", shimmer(accent)),
        ("suggestion", accent),
        ("remember", accent),
        ("text", readable(fg, bg)),
        ("inactive", soft_fg(0.42)),
        ("inactiveShimmer", soft_fg(0.22)),
        ("subtle", soft_fg(0.62)),
        ("promptBorder", soft_fg(0.62)),
        ("promptBorderShimmer", soft_fg(0.4)),
        ("success", success),
        ("error", error),
        ("warning", warning),
        ("warningShimmer", shimmer(warning)),
        ("merged", magenta),
        ("planMode", cyan),
        ("autoAccept", magenta),
        ("bashBorder", magenta),
        ("diffAdded", tint(success, 0.28)),
        ("diffRemoved", tint(error, 0.28)),
        ("diffAddedDimmed", tint(success, 0.13)),
        ("diffRemovedDimmed", tint(error, 0.13)),
        ("diffAddedWord", tint(success, 0.5)),
        ("diffRemovedWord", tint(error, 0.5)),
        ("userMessageBackground", mix(bg, fg, 0.07)),
        ("selectionBg", rgb(&t.term_selection)),
        ("composerSidebarBackground", mix(bg, fg, 0.04)),
        ("inverseText", bg),
    ];
    let overrides: Map<String, Value> = colors
        .iter()
        .map(|(token, color)| ((*token).to_string(), Value::String(color.to_hex())))
        .collect();
    json!({
        "name": format!("STAR/FLUX {}", t.name),
        "base": if light { "light" } else { "dark" },
        "overrides": overrides,
    })
}

/// Claude Code's configuration directory.
fn config_dir() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|home| home.join(".claude")))
}

/// Writes the theme's Claude file unless it already holds these colors, and
/// returns the name to select it by.
pub fn install(t: &Appearance) -> Result<String> {
    let dir = config_dir().context("No home directory")?.join("themes");
    let name = slug(t);
    write_into(&dir, &name, t)?;
    Ok(format!("custom:{name}"))
}

fn write_into(dir: &std::path::Path, name: &str, t: &Appearance) -> Result<()> {
    let path = dir.join(format!("{name}.json"));
    let bytes = serde_json::to_vec_pretty(&document(t))?;
    if std::fs::read(&path).is_ok_and(|current| current == bytes) {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    crate::automation::persist(&path, &bytes)
}

/// The current theme's Claude theme, written if need be; `None` when it
/// cannot be, so Claude keeps its own.
pub fn current() -> Option<String> {
    let theme = crate::settings::Settings::appearance().ok()?;
    install(&theme).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_text_reads_on_each_themes_terminal_over_a_matching_base() {
        for builtin in crate::appearance::builtins() {
            let t = Appearance::load(builtin.id).unwrap();
            let bg = rgb(&t.term_bg);
            let doc = document(&t);
            let light = bg.luminance() > 0.5;
            assert_eq!(
                doc["base"],
                if light { "light" } else { "dark" },
                "{}",
                t.id
            );
            for token in FOREGROUNDS {
                let color = Rgb::parse_hex(doc["overrides"][token].as_str().unwrap()).unwrap();
                assert!(color.contrast(bg) >= TEXT_CONTRAST, "{} {token}", t.id);
            }
            for value in doc["overrides"].as_object().unwrap().values() {
                assert!(Rgb::parse_hex(value.as_str().unwrap()).is_ok(), "{value}");
            }
        }
        // Soft themes set a dark terminal card on a light page.
        let harbor = document(&Appearance::load("harbor").unwrap());
        assert_eq!(harbor["base"], "dark");
    }

    #[test]
    fn a_theme_file_is_written_once_and_named_for_its_theme() {
        let dir = tempfile::tempdir().unwrap();
        let t = Appearance::load("harbor").unwrap();
        assert_eq!(slug(&t), "starflux-harbor");
        write_into(dir.path(), "starflux-harbor", &t).unwrap();
        let path = dir.path().join("starflux-harbor.json");
        let written = std::fs::metadata(&path).unwrap().modified().unwrap();
        write_into(dir.path(), "starflux-harbor", &t).unwrap();
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            written
        );
        let doc: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(doc, document(&t));
    }
}
