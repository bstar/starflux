//! Two presentations of the same model. Terminal pixels never enter the
//! chrome cache or produce hit regions.
use crate::{App, PROJECTS, TABS};
use starcore::{
    image::{Rgba, RgbaImage, imageops},
    native_surface::{HitRegion, PixelRect as R, Surface},
    terminal_graphics::renderer::SurfaceOverlayRenderer,
};
use std::sync::OnceLock;
pub const SKY: &str = "#84D6FF";
const INK: &str = "#E6E8EA";
const MUTED: &str = "#9AA3AB";
const PANEL: &str = "#1E2124";
const FACE: &str = "#272B2F";
const RULE: &str = "#3A4046";
const GOLD: &str = "#FFC16C";
const CORAL: &str = "#FF8585";
const MINT: &str = "#63D9B0";
const LILAC: &str = "#B9A0FF";
const COLORS: [&str; 8] = [
    SKY, LILAC, CORAL, MINT, "#83DCD5", "#FFB18B", "#FF93AC", GOLD,
];
pub const TAB: [&str; 3] = [SKY, "#FFB18B", MINT];
pub struct Layout {
    pub w: u16,
    pub h: u16,
    pub side: u16,
    pub head: u16,
    pub tab_y: u16,
    pub tab_w: u16,
    pub inspector: u16,
    pub panes: Vec<(usize, R)>,
}
impl Layout {
    pub fn new(a: &App, w: u16, h: u16) -> Self {
        let compact = a.compact;
        let side = if w < 760 {
            0
        } else if compact {
            62
        } else {
            (w / 5).clamp(200, 254)
        };
        let head = if compact {
            54
        } else if side == 0 {
            72
        } else {
            106
        };
        let tab_y = if compact { h - 84 } else { head };
        let top = if compact { head } else { head + 44 };
        let inspector = if compact && w >= 1150 && !a.current().split && a.project == 0 && h >= 560
        {
            242
        } else {
            0
        };
        let body = R::new(side, top, w - side - inspector, h - head - 84);
        let tab_w = ((w - side - 12) / 3).min(132);
        let state = a.current();
        let mut panes = vec![];
        let mut ids = vec![state.tab];
        if state.split {
            ids.push(state.peer);
            ids.sort()
        }
        for (i, id) in ids.into_iter().enumerate() {
            let mut r = body;
            if state.split {
                if body.width >= 850 {
                    r.width = body.width / 2;
                    r.x += i as u16 * r.width
                } else {
                    r.height = body.height / 2;
                    r.y += i as u16 * r.height
                }
            }
            panes.push((id, R::new(r.x + 15, r.y + 37, r.width - 30, r.height - 45)))
        }
        Self {
            w,
            h,
            side,
            head,
            tab_y,
            tab_w,
            inspector,
            panes,
        }
    }
    pub fn tab_x(&self, id: usize) -> u16 {
        self.side + 6 + self.tab_w * id as u16
    }
}
fn hit(s: &mut Surface, r: R, a: &str) {
    s.hits.push(HitRegion {
        rect: r,
        action: a.into(),
    })
}
fn button(s: &mut Surface, x: u16, y: u16, w: u16, text: &str, c: &str, action: &str) {
    let r = R::new(x, y, w, 32);
    s.fill(r, FACE, 6);
    s.text_centered(r, text, c, 13, false);
    hit(s, r, action)
}
fn label(s: &mut Surface, x: u16, y: u16, w: u16, t: &str, c: &str) {
    s.text(R::new(x, y, w, 24), t, c, 13, false)
}
// Same 12 x 9 prompt mark as shelf::Pen::mark.
fn prompt(s: &mut Surface, x: u16, y: u16, c: &str) {
    for i in 0..9u16 {
        s.fill(R::new(x + 4 - i.abs_diff(4), y + i, 2, 1), c, 0)
    }
    s.fill(R::new(x + 7, y + 8, 5, 1), c, 0)
}
fn project(s: &mut Surface, a: &App, i: usize, x: u16, y: u16, w: u16, rail: bool) {
    let r = R::new(x, y, w, 32);
    if a.project == i {
        s.fill(r, FACE, 0);
        s.fill(R::new(x, y, 3, 32), SKY, 0)
    }
    let child = !rail && (i == 1 || i == 2);
    let left = x + if rail {
        19
    } else if child {
        35
    } else {
        14
    };
    if child {
        s.fill(R::new(x + 19, y, 1, if i == 2 { 16 } else { 36 }), RULE, 0);
        s.fill(R::new(x + 19, y + 16, 10, 1), RULE, 0)
    }
    s.text_centered(
        R::new(left, y + 3, 22, 26),
        ["◆", "△", "◈", "≋", "◇", "✦", "▦", "◎"][i],
        COLORS[i],
        17,
        true,
    );
    if !rail {
        s.text(
            R::new(left + 29, y, w - 90, 32),
            PROJECTS[i],
            INK,
            14,
            i == 0,
        );
        if i == 0 {
            label(s, x + w - 45, y + 4, 44, "Lead", SKY)
        }
        if i == 1 || i == 2 {
            label(
                s,
                x + w - 26,
                y + 4,
                20,
                if i == 1 { "?" } else { "!" },
                if i == 1 { GOLD } else { CORAL },
            )
        }
    }
    hit(s, r, &format!("project{i}"))
}
pub fn logo() -> &'static RgbaImage {
    static LOGO: OnceLock<RgbaImage> = OnceLock::new();
    LOGO.get_or_init(|| {
        starcore::image::load_from_memory(include_bytes!(concat!(env!("OUT_DIR"), "/logo.png")))
            .unwrap()
            .to_rgba8()
    })
}
fn terrain() -> &'static RgbaImage {
    static ART: OnceLock<RgbaImage> = OnceLock::new();
    ART.get_or_init(|| {
        let mut img = RgbaImage::new(500, 106);
        for line in 0..23 {
            let i = line as f64;
            let mut prev = 0;
            for col in 0..500 {
                let x = col as f64;
                let peak = |m: f64, w: f64| (-((x - m) / w).powi(2)).exp();
                let y = (99. + i * 1.9
                    - 38. * peak(133. + i * 3., 62.)
                    - 71. * peak(267. + i * 4., 60.)
                    - 36. * peak(434. - i * 1.5, 50.)
                    + 6. * (x * 0.057 + i * 0.22).sin()
                    + 2. * (0.13 * x + i * 0.3).sin()) as u32;
                if col > 0 {
                    for v in y.min(prev)..=y.max(prev).min(105) {
                        img.put_pixel(
                            col,
                            v,
                            Rgba([
                                124,
                                192,
                                220,
                                ((500 - col).min(100) * (col.min(100)) / 125) as u8,
                            ]),
                        )
                    }
                }
                prev = y
            }
        }
        img
    })
}
pub struct Chrome {
    pub pixels: Vec<u32>,
    pub hits: Surface,
    pub overlay: Option<(R, RgbaImage)>,
}
pub fn paint(a: &App, l: &Layout, painter: &mut SurfaceOverlayRenderer) -> anyhow::Result<Chrome> {
    let Layout {
        w,
        h,
        side,
        head,
        tab_y,
        ..
    } = *l;
    let mut base = RgbaImage::from_pixel(w.into(), h.into(), Rgba([22, 24, 26, 255]));
    let mut s = Surface::new(w, h, "#16181A".into())
        .with_physical_text()
        .with_ui_sans();
    if !a.compact && w - side > 715 {
        imageops::overlay(&mut base, terrain(), (w - 510).into(), 0)
    }
    let rail = a.compact && side > 0;
    if side > 0 {
        s.fill(R::new(0, 0, side, h - 40), PANEL, 0);
        s.fill(R::new(side - 1, 0, 1, h - 40), RULE, 0);
        if rail {
            for i in 0..8 {
                project(&mut s, a, i, 0, 68 + i as u16 * 38, side - 1, true)
            }
        } else {
            s.text(R::new(57, 12, 130, 32), "STAR/FLUX", INK, 16, true);
            button(
                &mut s,
                12,
                65,
                side - 24,
                "Attention inbox     3",
                GOLD,
                "inbox",
            );
            let mut y = 119;
            for (g, (name, range)) in [("MANAGED", 0..3), ("PROJECTS", 3..6), ("ARCHIVE", 6..8)]
                .into_iter()
                .enumerate()
            {
                if y + 32 > h - 40 {
                    break;
                }
                let r = R::new(12, y, side - 24, 32);
                s.text(
                    r,
                    format!("{}   {name}", if a.groups[g] { "▾" } else { "▸" }),
                    MUTED,
                    11,
                    true,
                );
                s.text_right(r, range.len().to_string(), MUTED, 11, false);
                hit(&mut s, r, &format!("group{g}"));
                y += 34;
                if a.groups[g] {
                    for i in range {
                        if y + 32 > h - 40 {
                            break;
                        }
                        project(&mut s, a, i, 0, y, side - 1, false);
                        y += 36
                    }
                }
                y += 10
            }
            if y + 45 < h - 40 {
                label(&mut s, 16, h - 79, side - 22, "Studio   /   Local", MINT)
            }
        }
    }
    let title_x = if side == 0 { 53 } else { side + 20 };
    let compact = w < 760;
    let title_y = if a.compact {
        10
    } else if compact {
        5
    } else {
        18
    };
    let r = R::new(title_x, title_y, if compact { 135 } else { 220 }, 34);
    s.text(
        r,
        format!("{}  ▾", PROJECTS[a.project]),
        INK,
        if compact || a.compact { 17 } else { 25 },
        true,
    );
    hit(&mut s, r, "projects");
    if !a.compact {
        let detail = match a.project {
            0 => "main   /   3 files   +31  −1",
            1 | 2 => "Managed by Meridian",
            _ => "main   /   Local",
        };
        label(&mut s, title_x, title_y + 34, 220, detail, MUTED);
    }
    let y = if a.compact { 11 } else { (head - 32) / 2 };
    button(
        &mut s,
        w - 104,
        y,
        94,
        if a.compact { "Projects" } else { "Compact" },
        SKY,
        "layout",
    );
    if rail || side == 0 {
        button(&mut s, w - 189, y, 78, "Inbox  3", GOLD, "inbox")
    }
    s.fill(R::new(side, tab_y, w - side, 44), PANEL, 0);
    for i in 0..3 {
        let x = l.tab_x(i);
        let r = R::new(x, tab_y + 6, l.tab_w, 32);
        if i == a.current().tab {
            s.fill(r, FACE, 0)
        }
        if i == 2 {
            prompt(&mut s, x + 10, tab_y + 18, TAB[i])
        } else {
            label(
                &mut s,
                x + 9,
                tab_y + 10,
                20,
                if i == 0 { "✧" } else { "✦" },
                TAB[i],
            )
        }
        label(
            &mut s,
            x + 30,
            tab_y + 10,
            l.tab_w - 30,
            TABS[i],
            if i == a.current().tab { INK } else { MUTED },
        );
        hit(&mut s, r, &format!("tab{i}"))
    }
    if w - side >= 650 {
        button(&mut s, w - 186, tab_y + 6, 76, "Find", MUTED, "search")
    }
    if w - side >= 570 {
        button(
            &mut s,
            w - 102,
            tab_y + 6,
            90,
            if a.current().split { "Single" } else { "Split" },
            INK,
            "split",
        )
    }
    if l.inspector > 0 {
        let x = w - l.inspector;
        let left = x + 18;
        s.fill(R::new(x, head, l.inspector, tab_y - head), PANEL, 0);
        s.fill(R::new(x, head, 1, tab_y - head), RULE, 0);
        label(&mut s, left, head + 19, 180, "WORKING TREE", MUTED);
        label(&mut s, left, head + 53, 90, "main", INK);
        label(&mut s, left + 100, head + 53, 54, "+31", MINT);
        label(&mut s, left + 157, head + 53, 46, "−1", CORAL);
        for dy in [96, 265] {
            s.fill(R::new(left, head + dy, 202, 1), RULE, 0)
        }
        label(&mut s, left, head + 111, 200, "3 CHANGED FILES", MUTED);
        for (n, file) in ["src/routes.rs", "tests/routes.rs", "fixtures/empty.json"]
            .iter()
            .enumerate()
        {
            let y = head + 148 + n as u16 * 34;
            label(
                &mut s,
                left,
                y,
                20,
                if n == 2 { "A" } else { "M" },
                if n == 2 { MINT } else { GOLD },
            );
            label(&mut s, left + 24, y, 185, file, INK);
        }
        label(&mut s, left, head + 286, 210, "MANAGED BY MERIDIAN", MUTED);
        for i in 1..=2 {
            project(
                &mut s,
                a,
                i,
                x + 1,
                head + 286 + i as u16 * 36,
                l.inspector - 1,
                false,
            )
        }
    }
    for &(id, r) in &l.panes {
        let x = r.x - 15;
        let y = r.y - 37;
        s.fill(R::new(x, y, r.width + 30, 32), "#1B1E21", 0);
        if id == a.current().tab {
            s.fill(R::new(x, y, 3, 32), SKY, 0)
        }
        let status = match (a.project, id) {
            (0, 1) => ("Approval pending", GOLD),
            (1, 0) => ("Question pending", GOLD),
            (2, _) => ("Disconnected", CORAL),
            _ => ("Local PTY", MINT),
        };
        label(&mut s, x + 16, y + 4, 105, TABS[id], INK);
        label(&mut s, x + 125, y + 4, 165, status.0, status.1);
        hit(&mut s, R::new(x, y, r.width + 30, 32), &format!("tab{id}"));
        if a.current().split && r.x > side + 15 {
            s.fill(R::new(x, y, 1, r.height + 45), RULE, 0)
        }
        if a.project == 2 {
            label(
                &mut s,
                r.x,
                r.y + 6,
                r.width,
                "Backend unavailable · input disabled",
                CORAL,
            )
        }
    }
    s.fill(R::new(0, h - 40, w, 40), PANEL, 0);
    s.fill(R::new(0, h - 40, w, 1), RULE, 0);
    let status = if a.menu.is_some() {
        "Workspace controls"
    } else if a.search.is_some() {
        "Find in history"
    } else if a.project == 2 {
        "Disconnected"
    } else if a.prefix {
        "Ctrl+B   ·   Command"
    } else if a.copy {
        "Copy mode"
    } else if a.capture {
        "Keyboard captured"
    } else {
        "Capture keyboard"
    };
    prompt(&mut s, 14, h - 24, SKY);
    label(&mut s, 36, h - 32, 155, status, SKY);
    hit(&mut s, R::new(6, h - 36, 182, 32), "capture");
    if let Some(query) = &a.search {
        label(
            &mut s,
            169,
            h - 32,
            w.saturating_sub(375),
            &format!("{}▏", query),
            INK,
        )
    } else if w >= 700 {
        label(
            &mut s,
            196,
            h - 32,
            320,
            if a.menu.is_some() {
                "Esc to return"
            } else if a.capture {
                "Ctrl+Esc to release"
            } else {
                "F6 to capture"
            },
            MUTED,
        )
    }
    if w - side < 570 {
        button(
            &mut s,
            w - 202,
            h - 36,
            84,
            if a.current().split { "Single" } else { "Split" },
            INK,
            "split",
        )
    }
    button(&mut s, w - 111, h - 36, 101, "F1  Shortcuts", INK, "help");
    let mut result = painter.render(&base, &s)?;
    imageops::overlay(
        &mut result,
        logo(),
        14,
        if side == 0 {
            (head as i64 - 32) / 2
        } else {
            12
        },
    );
    hit(
        &mut s,
        R::new(8, if side == 0 { (head - 32) / 2 } else { 12 }, 36, 32),
        "projects",
    );
    let overlay = if let Some(menu) = a.menu {
        let entries = menu.entries();
        let width = 364.min(w - 24);
        let height = 56 + entries.len() as u16 * 34;
        let rect = R::new((w - width) / 2, (h - height) / 2, width, height);
        let mut panel = Surface::new(width, height, PANEL.into())
            .with_physical_text()
            .with_ui_sans();
        panel.text(R::new(15, 7, width - 30, 32), menu.title(), INK, 16, true);
        panel.text_right(R::new(10, 7, width - 24, 32), "Esc   ×", MUTED, 12, false);
        hit(&mut s, R::new(0, 0, w, h), "close");
        for (i, (label, action)) in entries.iter().enumerate() {
            let r = R::new(9, 44 + i as u16 * 34, width - 18, 32);
            if a.choice == i {
                panel.fill(r, FACE, 0);
                panel.fill(R::new(r.x, r.y, 3, 32), SKY, 0)
            }
            panel.text(
                R::new(r.x + 10, r.y, r.width - 10, 32),
                label,
                INK,
                13,
                false,
            );
            hit(
                &mut s,
                R::new(rect.x + r.x, rect.y + r.y, r.width, r.height),
                action,
            );
        }
        Some((
            rect,
            painter.render(
                &RgbaImage::from_pixel(width.into(), height.into(), Rgba([30, 33, 36, 255])),
                &panel,
            )?,
        ))
    } else {
        None
    };
    Ok(Chrome {
        pixels: result
            .pixels()
            .map(|p| u32::from_be_bytes([0, p[0], p[1], p[2]]))
            .collect(),
        hits: s,
        overlay,
    })
}
