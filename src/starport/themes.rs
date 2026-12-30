// A single layout expands to both ble.sh prompt escapes and colored picker text.
// Dynamic shell values are resolved by Bash/ble.sh only at prompt display time.
pub const DEFAULT: &str = "origin";
const TABLE: &str = include_str!("themes.txt");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Astronomy,
    Tahiti,
    Kaleidoscope,
}
impl Mode {
    pub const ALL: [Self; 3] = [Self::Astronomy, Self::Tahiti, Self::Kaleidoscope];

    pub fn label(self) -> &'static str {
        match self {
            Self::Astronomy => "Astronomy",
            Self::Tahiti => "Tahiti",
            Self::Kaleidoscope => "Kaleidoscope",
        }
    }
    pub fn parse(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|mode| mode.label().eq_ignore_ascii_case(value.trim()))
            .unwrap_or_default()
    }
}

#[derive(Clone, Copy)]
pub struct Theme {
    pub mode: Mode,
    pub name: &'static str,
    pub colors: [&'static str; 6],
    pub left: &'static str,
    pub right: &'static str,
    pub mark: &'static str,
}

pub fn all() -> impl Iterator<Item = Theme> {
    TABLE.lines().map(|line| {
        let mut fields = line.split('|');
        let mut field = || fields.next().expect("incomplete prompt layout");
        let theme = Theme {
            mode: Mode::Astronomy,
            name: field(),
            colors: std::array::from_fn(|_| field()),
            left: field(),
            right: field(),
            mark: field(),
        };
        assert!(fields.next().is_none());
        theme
    })
}

impl Theme {
    pub fn in_mode(mut self, mode: Mode) -> Self {
        self.mode = mode;
        match mode {
            Mode::Astronomy => {}
            Mode::Tahiti => {
                let (accent, command) = match self.name {
                    "tide" | "harbor" | "lunar" => ("155690", "086059"),
                    "ember" | "solstice" => ("933D12", "7D4107"),
                    "circuit" | "sprig" => ("235B39", "105E65"),
                    "relay" | "nova" => ("94255F", "185088"),
                    _ => ("613D8B", "136052"),
                };
                self.colors = [accent, command, "9D3144", "645F6B", "E9E7E0", "20242B"];
            }
            Mode::Kaleidoscope => {
                self.colors = ["FF87DC", "59F7DE", "FFBC60", "B49EDA", "16181A", "F4EEFF"];
            }
        }
        self
    }

    pub fn expand(&self, layout: &str, shell: bool) -> String {
        let mut out = String::new();
        let mut it = layout.chars();
        while let Some(c) = it.next() {
            if c != '@' {
                out.push(c);
                continue;
            }
            let token = it.next().unwrap();
            if matches!(token, 'a'..='d' | 'f' | 'A' | 'B') {
                if shell {
                    let style = match token {
                        'a' if self.name == DEFAULT => format!("fg=#{},bold", self.colors[0]),
                        'A' => format!("fg=#{},bg=#{}", self.colors[4], self.colors[2]),
                        'B' => format!("fg=#{},bg=#{}", self.colors[4], self.colors[0]),
                        _ => format!("fg=#{}", self.colors[token as usize - 'a' as usize]),
                    };
                    out.push_str(&format!(r"\g{{{style}}}"));
                } else {
                    out.push('@');
                    out.push(token);
                }
                continue;
            }
            let (code, sample) = match token {
                'P' if self.mode == Mode::Kaleidoscope => {
                    (r"\q{starport/prism parent}", "@c~@d/@bdev@d/")
                }
                'p' if self.mode == Mode::Kaleidoscope => {
                    (r"\q{starport/prism}", "@c~@d/@bdev@d/@aport")
                }
                'P' => (r"\q{starport/parent}", "~/dev/"),
                'p' => (r"\w", "~/dev/port"),
                'l' => (r"\W", "port"),
                'n' => (r"\n", "\n"),
                'u' => (r"\u", "sam"),
                'h' => (r"\h", "rover"),
                'i' => (r"\!", "42"),
                't' => (r"\A", "14:32"),
                'G' => (r"\q{starport/git pill}", "  @z@Z  main • @z"),
                'o' if self.mode != Mode::Astronomy => (r"\q{starport/git}", "   main •"),
                'o' => (r"\q{starport/git classic}", "   @ymain@x*"),
                'g' => (r"\q{starport/git}", "   main •"),
                'r' => (r"\q{contrib/elapsed-real}", "82ms"),
                'e' => (r"\q{starport/status}", ""),
                _ => panic!("unknown prompt token {token}"),
            };
            out.push_str(if shell { code } else { sample });
        }
        out
    }
}

pub fn shell_presets(mode: Mode) -> String {
    let mut presets = String::new();
    for theme in all().map(|t| t.in_mode(mode)) {
        use std::fmt::Write;
        writeln!(
            presets,
            "{}|{}|{}|{}|{}",
            theme.name,
            theme.colors.join("|"),
            theme.expand(theme.left, true),
            theme.expand(theme.right, true),
            theme.mark
        )
        .unwrap();
    }
    presets
}

#[test]
fn complete_layouts() {
    let mut names = std::collections::HashSet::new();
    let mut layouts = std::collections::HashSet::new();
    for t in all() {
        assert!(names.insert(t.name));
        assert!(layouts.insert((t.left, t.right)));
        assert!(
            t.colors
                .iter()
                .all(|s| s.len() == 6 && u32::from_str_radix(s, 16).is_ok())
        );
        assert!(t.left.contains("@e"));
        // A right prompt wraps into the input rows when the terminal shrinks.
        assert!(t.right.is_empty(), "keep {} metadata inline", t.name);
        assert!(
            [t.left, t.right]
                .iter()
                .any(|s| s.contains("@g") || s.contains("@G") || s.contains("@o"))
        );
        assert!(!t.expand(t.left, false).is_empty());
    }
    for mode in Mode::ALL {
        assert_eq!(Mode::parse(mode.label()), mode);
        let presets = shell_presets(mode);
        assert_eq!(presets.lines().count(), 13);
        assert!(presets.lines().all(|s| s.split('|').count() == 10));
    }
    assert_eq!(names.len(), 13);
    assert_eq!(all().next().unwrap().name, DEFAULT);
    assert!(
        shell_presets(Mode::Astronomy)
            .lines()
            .all(|s| s.split('|').count() == 10)
    );
}
