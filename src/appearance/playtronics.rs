//! STAR/WM writes the active workspace and its overrides atomically to
//! workspace-themes. Read that small snapshot on the existing theme timer.
//! Never run the control client or wait for a compositor during drawing.
use super::Rgb;
use std::{env, io::Read, path::PathBuf};

// STAR/WM desk/src/palette.rs. All palettes share the same Graphite surfaces.
const ACCENTS: &[(&str, u32)] = &[
    ("graphite", 0xFF7A1A),
    ("paper", 0xE6E2DA),
    ("phosphor", 0x5BE38A),
    ("cobalt", 0x6FA8FF),
    ("midnight", 0x84D6FF),
    ("obsidian", 0xFFFFFF),
    ("ember", 0xFF753D),
    ("cherry", 0xFF6388),
    ("orchid", 0xDB92FF),
    ("indigo", 0xA79AFF),
    ("lagoon", 0x40EEE0),
    ("pine", 0x84E6A5),
    ("citron", 0xC6F348),
    ("amber", 0xFFC246),
    ("copper", 0xF09D67),
    ("petrol", 0x37C4F8),
    ("plum", 0xFF92D6),
    ("carbon", 0xF1E55E),
    ("ivory", 0xFFE4AC),
    ("porcelain", 0xB7D8FF),
    ("mint", 0x95FFD1),
    ("rose", 0xFFA3B7),
    ("lavender", 0xC7B6FF),
];

fn rgb(value: u32) -> Rgb {
    Rgb::new((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

fn setting<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.lines().rev().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == name).then(|| value.trim())
    })
}

fn workspace(text: &str) -> Option<&str> {
    let mut lines = text.lines();
    let active = lines.next()?.parse::<usize>().ok()?;
    let mut row = lines.nth(active)?.split_whitespace();
    if row.next()? != "playtronics" {
        return None;
    }
    let name = row.next()?;
    (name == "auto" || ACCENTS.iter().any(|(key, _)| *key == name)).then_some(name)
}

// Match Playtronics' integer lift for a dark accent on Graphite.
fn automatic(text: &str) -> Option<Rgb> {
    let value = setting(text, "accent")?
        .trim_matches('"')
        .trim_start_matches('#');
    if value.len() != 6 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let c = rgb(u32::from_str_radix(value, 16).ok()?);
    let brightness = (299 * u32::from(c.r) + 587 * u32::from(c.g) + 114 * u32::from(c.b)) / 1000;
    if brightness >= 125 {
        return Some(c);
    }
    let amount = (126 - brightness) * 255 / (255 - brightness);
    let lift = |v: u8| ((u32::from(v) * (255 - amount) + 255 * amount) / 255) as u8;
    Some(Rgb::new(lift(c.r), lift(c.g), lift(c.b)))
}

fn read(path: PathBuf) -> String {
    let mut text = String::new();
    if let Ok(file) = std::fs::File::open(path) {
        if file.take(65537).read_to_string(&mut text).is_err() || text.len() > 65536 {
            text.clear();
        }
    }
    text
}

pub(super) fn current() -> Rgb {
    let xdg = |var: &str, fallback: &str| {
        env::var_os(var)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(fallback))
    };
    let state = xdg("XDG_STATE_HOME", ".local/state");
    let config = env::var_os("STARWM_PLAYTRONICS_CONFIG")
        .map(PathBuf::from)
        .unwrap_or_else(|| xdg("XDG_CONFIG_HOME", ".config").join("starwm/playtronics/config"));
    accent(
        &read(state.join("starwm/playtronics/workspace-themes")),
        || read(config),
        || read(state.join("omarchy/current/theme/colors.toml")),
    )
}

fn accent(snapshot: &str, config: impl FnOnce() -> String, colors: impl FnOnce() -> String) -> Rgb {
    let fallback = rgb(0x84D6FF);
    let global;
    let name = match workspace(snapshot) {
        Some(name) => name,
        None => {
            global = config();
            setting(&global, "palette").unwrap_or("auto")
        }
    };
    if name.eq_ignore_ascii_case("auto") {
        return automatic(&colors()).unwrap_or(fallback);
    }
    ACCENTS
        .iter()
        .find(|(key, _)| name.eq_ignore_ascii_case(key))
        .map_or(fallback, |(_, value)| rgb(*value))
}

pub(super) fn is_current(colors: &std::path::Path) -> bool {
    colors
        .parent()
        .and_then(std::path::Path::parent)
        .is_some_and(|dir| read(dir.join("theme.name")).trim() == "playtronics")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_overrides_global_and_auto_uses_system_accent() {
        let global = || "palette = midnight".to_owned();
        assert_eq!(
            accent("0\nplaytronics mint floating", global, String::new),
            rgb(0x95FFD1)
        );
        assert_eq!(
            accent("0\nplaytronics - floating", global, String::new),
            rgb(0x84D6FF)
        );
        assert_eq!(
            accent("", String::new, || "accent = \"#aabbcc\"".into()),
            rgb(0xAABBCC)
        );
    }
}
