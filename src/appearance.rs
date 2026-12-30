//! Blueprint's semantic palette, matching the HTML treatment's byte-space mixes.
mod playtronics;
pub const WAVE_TICKS: u16 = 192;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use starcore::theme::{Builtin, Theme, ThemeFile, Variant, color::Rgb};

/// STAR/FLUX's own palettes. They carry a `[flux]` table, which only this
/// application reads, so they live here rather than among STAR/CORE's shared
/// themes.
pub const FLUX_THEMES: &[Builtin] = &[
    Builtin {
        id: "playtronics",
        toml: include_str!("../themes/playtronics.toml"),
    },
    Builtin {
        id: "harbor",
        toml: include_str!("../themes/harbor.toml"),
    },
    Builtin {
        id: "linen",
        toml: include_str!("../themes/linen.toml"),
    },
    Builtin {
        id: "dusk",
        toml: include_str!("../themes/dusk.toml"),
    },
];
/// Every built-in palette, STAR/FLUX's own first.
pub fn builtins() -> impl Iterator<Item = &'static Builtin> {
    FLUX_THEMES.iter().chain(starcore::theme::BUILTINS)
}
/// A theme file's `[flux]` table.
#[derive(Default, Deserialize)]
#[serde(default)]
struct FluxTable {
    /// "soft" rounds the shelf's corners and sets its labels in the UI sans;
    /// "classic" keeps them square. Unset, a theme is soft.
    shape: Option<String>,
    terminal: Option<TerminalTable>,
}
/// Terminal colours that differ from the chrome's.
#[derive(Deserialize)]
struct TerminalTable {
    bg: String,
    fg: String,
    ansi: Vec<String>,
}

/// A retired palette's successor, so settings that name it keep working:
/// Paper's chrome was Harbor's with a slightly different navy terminal.
fn retired(id: &str) -> &str {
    match id {
        "paper" => "harbor",
        "kaleidoscope" => "playtronics",
        id => id,
    }
}

pub fn default_theme() -> String {
    "system".into()
}
/// The chrome's shape setting: the theme's own, or always soft or classic.
pub const SHAPES: &[&str] = &["auto", "soft", "classic"];
pub fn default_shape() -> String {
    "auto".into()
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Appearance {
    pub id: String,
    pub name: String,
    pub bg: String,
    pub panel: String,
    pub raised: String,
    pub fg: String,
    pub muted: String,
    pub border: String,
    pub accent: String,
    pub selection: String,
    pub success: String,
    pub warning: String,
    pub error: String,
    pub grid: String,
    /// Rounded shelf shapes and sans-serif labels.
    pub soft: bool,
    /// The terminal's own palette; the chrome's unless the theme sets one.
    pub term_bg: String,
    pub term_fg: String,
    pub term_selection: String,
    pub term_cursor: String,
    /// The edge of a soft terminal card: none to see when the card stands
    /// apart from the window on its own.
    pub term_edge: String,
    pub ansi: Vec<String>,
    pub(crate) portfolios: Vec<PortfolioColor>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PortfolioColor {
    pub heading: String,
    pub guide: String,
}
pub struct SidebarPalette {
    pub background: String,
    pub hover: String,
    pub selection: String,
}
fn mix(a: Rgb, b: Rgb, amount: f64) -> Rgb {
    let c = |x: u8, y: u8| (f64::from(x) * (1. - amount) + f64::from(y) * amount).round() as u8;
    Rgb::new(c(a.r, b.r), c(a.g, b.g), c(a.b, b.b))
}
fn readable(color: Rgb, surfaces: &[Rgb], target: f64) -> Rgb {
    let white = Rgb::new(255, 255, 255);
    let black = Rgb::new(0, 0, 0);
    let end = if surfaces[0].contrast(black) > surfaces[0].contrast(white) {
        black
    } else {
        white
    };
    for i in 0..=100 {
        let c = mix(color, end, f64::from(i) / 100.);
        if surfaces.iter().all(|b| c.contrast(*b) >= target) {
            return c;
        }
    }
    end
}
impl Appearance {
    pub fn sidebar_palette(&self) -> SidebarPalette {
        let bg = Rgb::parse_hex(&self.bg).unwrap();
        let named = |family: &str| {
            self.id.starts_with(family) || self.name.to_ascii_lowercase().contains(family)
        };
        let dark = bg.contrast(Rgb::new(255, 255, 255)) > bg.contrast(Rgb::new(0, 0, 0));
        // Gruvbox's hard background gives navigation a distinct dark plane;
        // Kanagawa's navigation sits on the base background, the colour the
        // desktop uses. Both apply when the palette comes from the System theme.
        let plane = if !dark {
            None
        } else if named("gruvbox") {
            Some(Rgb::new(29, 32, 33))
        } else if named("kanagawa") {
            Some(bg)
        } else {
            None
        };
        if let Some(background) = plane {
            return SidebarPalette {
                background: background.to_hex(),
                hover: mix(background, Rgb::new(255, 255, 255), 0.045).to_hex(),
                selection: mix(background, Rgb::parse_hex(&self.accent).unwrap(), 0.14).to_hex(),
            };
        }
        SidebarPalette {
            background: self.panel.clone(),
            hover: self.raised.clone(),
            selection: self.selection.clone(),
        }
    }
    pub fn load(id: &str) -> Result<Self> {
        let id = retired(id);
        // Follow STAR/FLEET's live desktop selection. Playtronics owns
        // the default, including headless and newly created workspaces.
        if id == "system" {
            let desktop = starcore::theme::desktop::current();
            let palette = desktop
                .as_ref()
                .and_then(|d| {
                    let id = if d.theme.is_empty() {
                        d.chrome()?.theme()
                    } else {
                        &d.theme
                    };
                    builtins().find(|b| b.id == id).map(|b| b.id)
                })
                .unwrap_or("playtronics");
            let mut theme = Self::load(palette)?;
            theme.id = id.into();
            theme.name = format!("System / {}", theme.name);
            return Ok(theme);
        }
        let file = if let Some(b) = builtins().find(|b| b.id == id) {
            ThemeFile::parse(b.toml)?
        } else {
            bail!("Unknown theme '{id}'. Run starflux --themes for available palettes")
        };
        Self::from_file(id, &file)
    }
    fn from_file(id: &str, file: &ThemeFile) -> Result<Self> {
        let core = Theme::resolve(file);
        let b = file.base16;
        let bg = b.map_or(core.bg, |b| b.base00);
        let panel = b.map_or(core.panel_bg, |b| b.base01);
        let base_fg = b.map_or(core.fg, |b| b.base05);
        let raised = mix(
            panel,
            Rgb::new(255, 255, 255),
            if file.meta.variant == Variant::Light {
                0.48
            } else {
                0.06
            },
        );
        let surfaces = [bg, panel, raised];
        let fg = readable(base_fg, &surfaces, 4.5);
        let accent = readable(b.map_or(core.accent, |b| b.base0D), &surfaces, 4.5);
        let raw = if let Some(b) = b {
            vec![
                b.base00, b.base08, b.base0B, b.base0A, b.base0D, b.base0E, b.base0C, b.base05,
                b.base03, b.base08, b.base0B, b.base0A, b.base0D, b.base0E, b.base0C, b.base07,
            ]
        } else {
            vec![
                core.bg,
                core.error,
                core.ok,
                core.warn,
                core.accent,
                core.accent,
                core.ok,
                core.fg,
                core.dim,
                core.error,
                core.ok,
                core.warn,
                core.accent,
                core.accent,
                core.ok,
                core.fg,
            ]
        };
        let mut theme = Self {
            id: id.into(),
            portfolios: Vec::new(),
            name: if id == "system" {
                format!("System / {}", core.name)
            } else {
                core.name
            },
            bg: bg.to_hex(),
            panel: panel.to_hex(),
            raised: raised.to_hex(),
            fg: fg.to_hex(),
            muted: readable(mix(bg, readable(base_fg, &[bg], 4.5), 0.58), &surfaces, 4.5).to_hex(),
            border: readable(mix(bg, readable(base_fg, &[bg], 4.5), 0.19), &[bg], 1.35).to_hex(),
            accent: accent.to_hex(),
            selection: mix(
                bg,
                accent,
                if file.meta.variant == Variant::Light {
                    0.10
                } else {
                    0.16
                },
            )
            .to_hex(),
            success: readable(b.map_or(core.ok, |b| b.base0B), &surfaces, 4.5).to_hex(),
            warning: readable(b.map_or(core.warn, |b| b.base0A), &surfaces, 4.5).to_hex(),
            error: readable(b.map_or(core.error, |b| b.base08), &surfaces, 4.5).to_hex(),
            grid: mix(bg, accent, 0.03).to_hex(),
            ansi: raw
                .into_iter()
                .enumerate()
                .map(|(i, c)| {
                    let c = match i {
                        0 => bg,
                        1 | 9 => readable(b.map_or(core.error, |b| b.base08), &surfaces, 4.5),
                        2 | 10 => readable(b.map_or(core.ok, |b| b.base0B), &surfaces, 4.5),
                        3 | 11 => readable(b.map_or(core.warn, |b| b.base0A), &surfaces, 4.5),
                        4 | 12 => accent,
                        7 | 15 => fg,
                        _ => readable(c, &surfaces, 4.5),
                    };
                    c.to_hex()
                })
                .collect(),
            soft: false,
            term_bg: bg.to_hex(),
            term_fg: fg.to_hex(),
            term_selection: String::new(),
            term_cursor: accent.to_hex(),
            term_edge: String::new(),
        };
        theme.term_selection = theme.selection.clone();
        theme.term_edge = theme.border.clone();
        let flux: FluxTable = file
            .table("flux")
            .context("Read the theme's [flux] table")?;
        theme.soft = flux.shape.as_deref() != Some("classic");
        if let Some(terminal) = flux.terminal {
            let parse = |c: &str| {
                Rgb::parse_hex(c)
                    .ok()
                    .with_context(|| format!("Bad colour {c}"))
            };
            let term_bg = parse(&terminal.bg)?;
            ensure!(
                terminal.ansi.len() == 16,
                "A terminal palette has 16 colours"
            );
            let ansi = terminal
                .ansi
                .iter()
                .map(|c| parse(c))
                .collect::<Result<Vec<_>>>()?;
            let term_fg = readable(parse(&terminal.fg)?, &[term_bg], 4.5);
            theme.term_bg = term_bg.to_hex();
            theme.term_fg = term_fg.to_hex();
            theme.term_cursor = ansi[12].to_hex();
            theme.term_selection = mix(term_bg, ansi[12], 0.28).to_hex();
            theme.term_edge = if term_bg.contrast(bg) > 3. {
                term_bg
            } else {
                mix(term_bg, term_fg, 0.14)
            }
            .to_hex();
            theme.ansi = ansi
                .into_iter()
                .enumerate()
                .map(|(i, c)| match i {
                    0 => term_bg,
                    7 | 15 => c,
                    _ => readable(c, &[term_bg], 4.5),
                })
                .map(|c| c.to_hex())
                .collect();
        }
        if id == "playtronics" {
            let base = b.context("Playtronics needs its graphite surface palette")?;
            // Lavender, sea glass, apricot and sky distinguish the tree levels
            // without borrowing the alert colours or changing terminal ANSI.
            theme.portfolios = [base.base0E, base.base0C, base.base09, base.base0D]
                .map(|ink| PortfolioColor {
                    heading: readable(ink, &[panel, base.base02], 4.5).to_hex(),
                    guide: mix(panel, ink, 0.29).to_hex(),
                })
                .into();
            theme.raised = base.base02.to_hex();
            theme.selection = theme.raised.clone();
            theme.border = base.base03.to_hex();
            theme.muted = base.base04.to_hex();
            theme.grid = theme.bg.clone();
            theme.accent = readable(playtronics::current(), &surfaces, 4.5).to_hex();
            theme.term_cursor = theme.accent.clone();
            theme.term_edge = theme.border.clone();
            theme.term_selection = mix(bg, base.base0E, 0.28).to_hex();
        }
        Ok(theme)
    }
    /// This theme drawn in the `shape` setting's chrome.
    pub fn shaped(mut self, shape: &str) -> Self {
        match shape {
            "soft" => self.soft = true,
            "classic" => self.soft = false,
            _ => {}
        }
        self
    }
    pub fn portfolio(&self, index: usize) -> Option<&PortfolioColor> {
        self.portfolios
            .get(index.checked_rem(self.portfolios.len())?)
    }
    pub fn is_playtronics(&self) -> bool {
        self.id == "playtronics" || self.name == "System / Kaleidoscope"
    }
    pub fn tab_color(&self) -> String {
        if self.is_playtronics() {
            return self.ansi[5].clone();
        }
        let bg = Rgb::parse_hex(&self.bg).unwrap();
        let level = if bg.contrast(Rgb::new(0, 0, 0)) > bg.contrast(Rgb::new(255, 255, 255)) {
            96
        } else {
            176
        };
        Rgb::new(level, level, level).to_hex()
    }
    /// One colour cycle spans two passes back and forth across the name.
    /// Start each spinner and its wave at the parent portfolio's hue.
    pub fn working_crest(&self, portfolio: usize, phase: u16, reduced: bool) -> Option<String> {
        let phase = if reduced { 0 } else { usize::from(phase) };
        let step = phase * self.portfolios.len();
        let ticks = usize::from(WAVE_TICKS);
        let index = portfolio + step / ticks;
        let from = &self.portfolio(index)?.heading;
        let to = &self.portfolio(index + 1)?.heading;
        let progress = (step % ticks) as f64 / ticks as f64;
        Some(Self::blend(
            from,
            to,
            progress * progress * (3. - 2. * progress),
        ))
    }
    pub fn working_color(&self, base: &str, crest: Option<&str>, strength: f64) -> String {
        match crest {
            Some(ink) => Self::blend(&self.accent, &Self::blend(ink, &self.fg, 0.2), strength),
            None => self.activity_color(base, strength),
        }
    }
    pub fn activity_color(&self, base: &str, strength: f64) -> String {
        self.activity_tint(base, &self.accent, strength)
    }
    /// `a` moved `amount` of the way toward `b`.
    pub fn blend(a: &str, b: &str, amount: f64) -> String {
        match (Rgb::parse_hex(a), Rgb::parse_hex(b)) {
            (Ok(a), Ok(b)) => mix(a, b, amount.clamp(0., 1.)).to_hex(),
            _ => b.to_owned(),
        }
    }
    pub fn chat_selection(&self, background: &str) -> String {
        let fill = Self::blend(background, &self.fg, 0.12);
        Self::blend(&fill, "#000000", 0.09)
    }
    pub fn attention_color(&self, base: &str, strength: f64) -> String {
        self.activity_tint(base, &self.warning, strength)
    }
    fn activity_tint(&self, base: &str, accent: &str, strength: f64) -> String {
        let base = Rgb::parse_hex(base).unwrap();
        let crest = readable(
            mix(
                Rgb::parse_hex(accent).unwrap(),
                Rgb::parse_hex(&self.fg).unwrap(),
                0.65,
            ),
            &[Rgb::parse_hex(&self.bg).unwrap()],
            4.5,
        );
        mix(base, crest, strength.clamp(0., 1.)).to_hex()
    }
    pub fn kitty_colors(&self) -> Vec<String> {
        let mut colors = vec![
            format!("background={}", self.term_bg),
            format!("foreground={}", self.term_fg),
            format!("cursor={}", self.term_cursor),
            format!("cursor_text_color={}", self.term_bg),
            format!("selection_background={}", self.term_selection),
            format!("selection_foreground={}", self.term_fg),
        ];
        colors.extend(
            self.ansi
                .iter()
                .enumerate()
                .map(|(i, c)| format!("color{i}={c}")),
        );
        colors
    }
    pub fn cycle(&self) -> Result<Self> {
        let list = std::iter::once("system")
            .chain(builtins().map(|theme| theme.id))
            .collect::<Vec<_>>();
        let at = list.iter().position(|id| *id == self.id).unwrap_or(0);
        Self::load(list[(at + 1) % list.len()]).context("Load next theme")
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires an active Playtronics system theme"]
    fn active_system_follows_playtronics() {
        let system = Appearance::load("system").unwrap();
        assert_eq!(system.id, "system");
        assert_eq!(system.name, "System / Kaleidoscope");
        let explicit = Appearance::load("playtronics").unwrap();
        assert_eq!(system.ansi, explicit.ansi);
        assert_eq!(system.accent, explicit.accent);
        assert_eq!(system.portfolios, explicit.portfolios);
        assert_eq!(system.bg, explicit.bg);
    }
    #[test]
    fn playtronics_preserves_graphite_and_monitor_inks() {
        let renamed = Appearance::load("kaleidoscope").unwrap();
        assert_eq!(renamed.name, "Kaleidoscope");
        assert_eq!(renamed.id, "playtronics");
        assert!(renamed.is_playtronics());
        let t = Appearance::load("playtronics").unwrap();
        assert_eq!(t.bg, "#16181a");
        assert_eq!(t.panel, "#1e2124");
        assert_eq!(t.raised, "#272b2f");
        assert_eq!(t.border, "#3a4046");
        assert_eq!(t.grid, t.bg);
        assert_eq!(t.tab_color(), "#b9a0ff");
        assert_eq!(t.success, "#63d9b0");
        assert_eq!(t.error, "#ff93ac");
        assert_eq!(t.ansi[4], "#72bfff");
    }
    #[test]
    fn portfolio_accents_are_readable_and_separate_from_alerts() {
        let theme = Appearance::load("playtronics").unwrap();
        let palette = theme.sidebar_palette();
        assert_eq!(theme.portfolios.len(), 4);
        assert_eq!(theme.portfolio(0), theme.portfolio(4));
        for c in &theme.portfolios {
            assert_ne!(c.heading, theme.error);
            assert_ne!(c.heading, theme.warning);
            let ink = Rgb::parse_hex(&c.heading).unwrap();
            for bg in [&palette.background, &palette.hover] {
                assert!(ink.contrast(Rgb::parse_hex(bg).unwrap()) >= 4.5);
            }
        }
        assert!(Appearance::load("linen").unwrap().portfolio(0).is_none());
    }
    #[test]
    fn working_colors_loop_and_hold_still_with_reduced_motion() {
        let t = Appearance::load("playtronics").unwrap();
        let palette = t.sidebar_palette();
        let first = t.working_crest(0, 0, false).unwrap();
        assert_eq!(first, t.portfolio(0).unwrap().heading);
        assert_eq!(t.working_crest(0, WAVE_TICKS, false).unwrap(), first);
        assert_ne!(t.working_crest(0, WAVE_TICKS / 2, false).unwrap(), first);
        for phase in 0..WAVE_TICKS {
            assert_eq!(t.working_crest(0, phase, true).unwrap(), first);
            let crest = t.working_crest(0, phase, false).unwrap();
            for strength in [0.12, 0.5, 1.] {
                let ink = t.working_color(&t.accent, Some(&crest), strength);
                for bg in [&palette.background, &palette.hover] {
                    assert!(
                        Rgb::parse_hex(&ink)
                            .unwrap()
                            .contrast(Rgb::parse_hex(bg).unwrap())
                            >= 4.49
                    );
                }
            }
        }
        assert!(
            Appearance::load("linen")
                .unwrap()
                .working_crest(0, 10, false)
                .is_none()
        );
    }
    #[test]
    fn paper_settings_open_harbor() {
        assert_eq!(Appearance::load("paper").unwrap().id, "harbor");
        assert!(builtins().all(|b| b.id != "paper"));
    }
    #[test]
    fn every_palette_has_readable_semantic_text() {
        for b in builtins() {
            let t = Appearance::load(b.id).unwrap();
            for surface in [&t.bg, &t.panel, &t.raised] {
                for text in [&t.fg, &t.muted, &t.accent, &t.success, &t.warning, &t.error] {
                    assert!(
                        Rgb::parse_hex(text)
                            .unwrap()
                            .contrast(Rgb::parse_hex(surface).unwrap())
                            >= 4.49,
                        "{} {text} {surface}",
                        b.id
                    );
                }
            }
            for strength in [0., 0.25, 0.5, 0.75, 1.] {
                for base in [&t.fg, &t.accent] {
                    let wave = Rgb::parse_hex(&t.activity_color(base, strength)).unwrap();
                    assert!(
                        wave.contrast(Rgb::parse_hex(&t.bg).unwrap()) >= 4.49,
                        "{} activity text is too faint at {}",
                        b.id,
                        strength
                    );
                }
            }
            assert_eq!(t.ansi.len(), 16);
        }
    }
    #[test]
    fn a_theme_can_give_its_terminal_its_own_palette() {
        let harbor = Appearance::load("harbor").unwrap();
        assert_eq!(harbor.term_bg, "#0b1e30");
        assert_ne!(harbor.term_bg, harbor.bg);
        assert!(harbor.soft);
        let term = Rgb::parse_hex(&harbor.term_bg).unwrap();
        for c in harbor.ansi.iter().skip(1).chain([&harbor.term_fg]) {
            assert!(Rgb::parse_hex(c).unwrap().contrast(term) >= 4.49, "{c}");
        }
        let kanagawa = Appearance::load("kanagawa").unwrap();
        assert_eq!(kanagawa.term_bg, kanagawa.bg);
        assert_eq!(kanagawa.term_fg, kanagawa.fg);
        assert_eq!(kanagawa.term_selection, kanagawa.selection);
    }
    #[test]
    fn every_palette_is_soft() {
        for b in builtins() {
            assert!(Appearance::load(b.id).unwrap().soft, "{}", b.id);
        }
    }
    #[test]
    fn kanagawa_matches_gallery_tokens() {
        let t = Appearance::load("kanagawa").unwrap();
        assert_eq!(t.bg, "#1f1f28");
        assert_eq!(t.panel, "#2a2a37");
        assert_eq!(t.sidebar_palette().background, "#1f1f28");
        assert_eq!(t.grid, "#22232d");
        assert!(Appearance::load("../../bad").is_err());
    }
}
