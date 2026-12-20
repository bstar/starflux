//! Project and compact chrome for the same live terminal workspace.
mod art;

use crate::App;
use art::{Icon, PROJECT_COLORS, contours, packed, rgb};
use starcore::{
    image::{Rgba, RgbaImage, imageops},
    native_surface::{HitRegion, PixelRect as R, Primitive, Surface, TextFace},
    terminal_graphics::{
        Component, Rect, Scene, Viewport, renderer::SceneRenderer, text::ui_sans_face_width,
    },
};
use std::sync::OnceLock;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

pub const SKY: &str = "#84D6FF";
const BG: &str = "#16181A";
const INK: &str = "#E7EAED";
const MUTED: &str = "#9CA7B1";
const PANEL: &str = "#1E2124";
const HEADING: &str = "#1A1D20";
const COMPACT_TABS: &str = "#1B1E21";
const SESSION: &str = "#262A2E";
const ACTIVE: &str = "#263239";
const RULE: &str = "#353B40";
const WHITE: &str = "#FFFFFF";
const MINT: &str = "#91E5C1";
const GOLD: &str = "#FFCA87";
const ERROR: &str = "#FF979E";
const FOOTER: u16 = 40;
const TABS: u16 = 46;
const PANE_BAR: u16 = 34;
const MEDIUM: TextFace = TextFace {
    weight: 510,
    tabular: false,
    tracking: 0,
    sets: 0,
    caps: false,
};

const fn face(weight: u16, tracking: i16) -> TextFace {
    TextFace {
        weight,
        tracking,
        ..MEDIUM
    }
}

pub struct Layout {
    pub w: u16,
    pub h: u16,
    pub side: u16,
    head: u16,
    tab_y: u16,
    tools_x: u16,
    tool_width: u16,
    layout_label: bool,
    tabs: Vec<(usize, R)>,
    overflow: Option<R>,
    pane_bars: Vec<(usize, R)>,
    body: R,
    pub panes: Vec<(usize, R)>,
}

impl Layout {
    pub fn new(a: &App, w: u16, h: u16) -> Self {
        let side = if a.compact {
            if w > 570 { 62 } else { 0 }
        } else if w > 750 {
            (w / 5).clamp(200, 254)
        } else {
            0
        };
        let head = if a.compact {
            58
        } else if side == 0 {
            72
        } else {
            106
        };
        let footer_y = h - FOOTER;
        let tab_y = if a.compact { footer_y - TABS } else { head };
        let pad = if w <= 570 {
            6
        } else if a.compact {
            14
        } else {
            12
        };
        let layout_label = w > 855;
        let tool_width = if w <= 570 { 30 } else { 34 };
        let layout_width = if layout_label { 88 } else { tool_width };
        let tools_x = w - pad - layout_width - 2 * tool_width;
        let body_top = if a.compact { head } else { head + TABS };
        let body_bottom = if a.compact { tab_y } else { footer_y };
        let body = R::new(side, body_top, w - side, body_bottom - body_top);
        let active = a.current().tab;
        let tabs_x = side + pad;
        let tabs_right = if a.compact {
            w - pad
        } else {
            tools_x.saturating_sub(4)
        };
        let tab_h = TABS - 1;
        let tab_top = tab_y + u16::from(a.compact);
        let sizes: Vec<_> = a
            .catalog
            .projects
            .get(a.project)
            .into_iter()
            .flat_map(|project| &project.tabs)
            .map(|tab| (measure(&tab.label, 13, MEDIUM) + if w <= 570 { 34 } else { 49 }).min(196))
            .collect();

        let available = tabs_right - tabs_x;
        let full_width = sizes.iter().map(|&size| u32::from(size) + 2).sum::<u32>();
        let overflowing = full_width.saturating_sub(2) > u32::from(available);
        let mut first = 0;
        let mut last = sizes.len();
        if overflowing {
            let room = available - tool_width;
            first = active.min(sizes.len() - 1);
            last = first + 1;
            let mut used = sizes[first];
            while last < sizes.len() && used + sizes[last] + 2 <= room {
                used += sizes[last] + 2;
                last += 1;
            }
            while first > 0 && used + sizes[first - 1] + 2 <= room {
                used += sizes[first - 1] + 2;
                first -= 1;
            }
        }
        let mut left = tabs_x;
        let tab_end = if overflowing {
            tabs_right - tool_width
        } else {
            tabs_right
        };
        let tabs = (first..last)
            .map(|id| {
                let width = sizes[id].min(tab_end - left);
                let r = R::new(left, tab_top, width, tab_h);
                left += width + 2;
                (id, r)
            })
            .collect();
        let overflow =
            overflowing.then(|| R::new(tabs_right - tool_width, tab_top, tool_width, tab_h));

        let mut panes = Vec::new();
        let mut pane_bars = Vec::new();
        let state = a.current();
        if !sizes.is_empty() {
            let mut ids = vec![state.tab.min(sizes.len() - 1)];
            if state.split && state.peer < sizes.len() && state.peer != ids[0] {
                ids.push(state.peer);
                ids.sort_unstable();
            }
            let split = ids.len() == 2;
            let horizontal = w > 950;
            for (i, id) in ids.into_iter().enumerate() {
                let mut area = body;
                if split {
                    if horizontal {
                        let half = body.width / 2;
                        area.x += i as u16 * half;
                        area.width = if i == 0 { half } else { body.width - half };
                    } else {
                        let half = body.height / 2;
                        area.y += i as u16 * half;
                        area.height = if i == 0 { half } else { body.height - half };
                    }
                    pane_bars.push((id, R::new(area.x, area.y, area.width, PANE_BAR)));
                    area.y += PANE_BAR;
                    area.height -= PANE_BAR;
                }
                let margin_x = if split { 16 } else { design_pad(w) };
                let margin_y = if split {
                    12
                } else {
                    (h * 3 / 100).clamp(18, 36)
                };
                panes.push((
                    id,
                    R::new(
                        area.x + margin_x,
                        area.y + margin_y,
                        area.width - 2 * margin_x,
                        area.height - margin_y - 8,
                    ),
                ));
            }
        }
        Self {
            w,
            h,
            side,
            head,
            tab_y,
            tools_x,
            tool_width,
            layout_label,
            tabs,
            overflow,
            pane_bars,
            body,
            panes,
        }
    }

    fn layout_width(&self) -> u16 {
        if self.layout_label {
            88
        } else {
            self.tool_width
        }
    }
}

fn design_pad(w: u16) -> u16 {
    (w as f32 * 0.026).round().clamp(18., 42.) as u16
}

fn measure(label: &str, size: u16, typography: TextFace) -> u16 {
    ui_sans_face_width(label, size.into(), typography, false)
        .ceil()
        .min(8000.) as u16
}

fn clipped(label: &str, width: u16, size: u16, typography: TextFace) -> String {
    if measure(label, size, typography) <= width {
        return label.into();
    }
    let ends: Vec<_> = label.grapheme_indices(true).map(|(i, _)| i).collect();
    let count = ends
        .partition_point(|&end| measure(&format!("{}…", &label[..end]), size, typography) <= width);
    if count == 0 {
        String::new()
    } else {
        format!("{}…", &label[..ends[count - 1]])
    }
}

fn hit(s: &mut Surface, rect: R, action: &str) {
    s.hits.push(HitRegion {
        rect,
        action: action.into(),
    });
}

fn mono(s: &mut Surface, rect: R, label: &str, color: &str, size: u16, bold: bool) {
    s.nodes.push(Primitive::Text {
        rect,
        text: label.into(),
        color: color.into(),
        size,
        bold,
        mono: true,
    });
}

fn sans(s: &mut Surface, rect: R, label: &str, color: &str, size: u16, typography: TextFace) {
    s.text(
        rect,
        clipped(label, rect.width, size, typography),
        color,
        size,
        false,
    );
    s.face(typography);
}

fn point_status(s: &mut Surface, x: u16, y: u16, color: &str) {
    s.fill(R::new(x, y, 6, 6), color, 3);
}

fn tab_icon(label: &str) -> (Icon, &'static str) {
    let name = label.to_ascii_lowercase();
    if name.contains("codex") {
        (Icon::Codex, SKY)
    } else if name.contains("claude") {
        (Icon::Claude, "#FFB18B")
    } else {
        (Icon::Terminal, MINT)
    }
}

struct IconLayer(Vec<(u16, u16, RgbaImage)>);

impl IconLayer {
    fn icon(&mut self, x: u16, y: u16, size: u16, icon: Icon, color: &str) {
        self.0.push((x, y, icon.draw(size, color)));
    }

    fn center(&mut self, rect: R, size: u16, icon: Icon, color: &str) {
        self.icon(
            rect.x + (rect.width - size) / 2,
            rect.y + (rect.height - size) / 2,
            size,
            icon,
            color,
        );
    }

    fn project(&mut self, x: u16, y: u16, size: u16, id: usize) {
        self.icon(
            x,
            y,
            size,
            Icon::Project(id),
            PROJECT_COLORS[id % PROJECT_COLORS.len()],
        );
    }

    fn logo(&mut self, x: u16, y: u16) {
        self.0.push((
            x,
            y,
            imageops::resize(logo(), 29, 29, imageops::FilterType::Lanczos3),
        ));
    }

    fn composite(self, base: &mut RgbaImage) {
        for (x, y, icon) in self.0 {
            imageops::overlay(base, &icon, x.into(), y.into());
        }
    }
}

pub fn logo() -> &'static RgbaImage {
    static LOGO: OnceLock<RgbaImage> = OnceLock::new();
    LOGO.get_or_init(|| {
        starcore::image::load_from_memory(include_bytes!(concat!(env!("OUT_DIR"), "/logo.png")))
            .unwrap()
            .to_rgba8()
    })
}

fn brand(s: &mut Surface, icons: &mut IconLayer, x: u16, y: u16, wordmark: bool) -> u16 {
    let typography = face(680, 20);
    let wordmark_width = measure("STAR/FLUX", 15, typography) + 6;
    let width = if wordmark { 38 + wordmark_width } else { 29 };
    icons.logo(x, y + 2);
    if wordmark {
        sans(
            s,
            R::new(x + 38, y, wordmark_width, 32),
            "STAR/FLUX",
            INK,
            15,
            typography,
        );
    }
    hit(s, R::new(x, y, width, 32), "projects");
    width
}

fn sessions(s: &mut Surface, icons: &mut IconLayer, r: R, a: &App, filled: bool) {
    if filled {
        s.fill(r, SESSION, 0);
    }
    let icon = if r.width >= 100 { 17 } else { 15 };
    icons.icon(
        r.x + 9,
        r.y + (r.height - icon) / 2,
        icon,
        Icon::Sessions,
        GOLD,
    );
    let label = if a.catalog.session_name.is_empty() {
        "Sessions"
    } else {
        &a.catalog.session_name
    };
    sans(
        s,
        R::new(r.x + 34, r.y, r.width - 59, r.height),
        label,
        INK,
        13,
        MEDIUM,
    );
    icons.icon(
        r.x + r.width - 22,
        r.y + (r.height - 12) / 2,
        12,
        Icon::Down,
        MUTED,
    );
    hit(s, r, "sessions");
}

enum SidebarRow {
    Group(usize),
    Project(usize, bool),
}

fn sidebar(s: &mut Surface, icons: &mut IconLayer, a: &App, l: &Layout) {
    let side = l.side;
    let bottom = l.h - FOOTER;
    s.fill(R::new(0, 0, side, bottom), PANEL, 0);
    s.fill(R::new(side - 1, 0, 1, bottom), RULE, 0);
    if a.compact {
        let button = R::new(0, 6, side - 1, 45);
        icons.center(button, 21, Icon::Menu, MUTED);
        hit(s, button, "projects");
        let mut y = 63;
        let mut skip = a.sidebar_scroll;
        for group in &a.catalog.groups {
            let visible = group.items.len().saturating_sub(skip);
            skip = skip.saturating_sub(group.items.len());
            if visible == 0 || y + 58 > bottom {
                continue;
            }
            s.fill(R::new(14, y, 34, 1), RULE, 0);
            y += 13;
            for &index in group.items.iter().rev().take(visible).rev() {
                if y + 45 > bottom {
                    break;
                }
                let r = R::new(0, y, side - 1, 45);
                if a.project == index {
                    s.fill(r, ACTIVE, 0);
                    s.fill(R::new(0, y, 2, 45), SKY, 0);
                }
                icons.project((side - 21) / 2, y + 12, 21, index);
                hit(s, r, &format!("project{index}"));
                y += 50;
            }
            y += 7;
        }
        return;
    }

    brand(s, icons, 18, 16, true);
    sessions(s, icons, R::new(12, 64, side - 24, 38), a, true);
    let mut rows = Vec::new();
    for (group_id, group) in a.catalog.groups.iter().enumerate() {
        rows.push(SidebarRow::Group(group_id));
        if a.groups.get(group_id).copied().unwrap_or(true) {
            for (i, &id) in group.items.iter().enumerate() {
                let next_child = group
                    .items
                    .get(i + 1)
                    .is_some_and(|&next| a.catalog.projects[next].child);
                rows.push(SidebarRow::Project(id, next_child));
            }
        }
    }
    let peer_y = bottom - 50;
    let mut y = 118;
    for row in rows.into_iter().skip(a.sidebar_scroll) {
        match row {
            SidebarRow::Group(index) => {
                y += 10;
                if y + 34 > peer_y {
                    break;
                }
                let expanded = a.groups.get(index).copied().unwrap_or(true);
                let group = &a.catalog.groups[index];
                icons.icon(
                    17,
                    y + 11,
                    12,
                    if expanded { Icon::Down } else { Icon::Right },
                    MUTED,
                );
                sans(
                    s,
                    R::new(36, y, side - 78, 34),
                    &group.name.to_uppercase(),
                    MUTED,
                    10,
                    face(600, 110),
                );
                let count = group.items.len().to_string();
                let x = side - 19 - count.len() as u16 * 7;
                mono(s, R::new(x, y, side - 17 - x, 34), &count, MUTED, 11, false);
                hit(s, R::new(0, y, side - 1, 34), &format!("group{index}"));
                y += 34;
            }
            SidebarRow::Project(index, next_child) => {
                if y + 40 > peer_y {
                    break;
                }
                let item = &a.catalog.projects[index];
                let r = R::new(0, y, side - 1, 40);
                let on = a.project == index;
                if on {
                    s.fill(r, ACTIVE, 0);
                    s.fill(R::new(0, y, 2, 40), SKY, 0);
                }
                let x = if item.child { 42 } else { 19 };
                if item.child {
                    s.fill(
                        R::new(26, y, 1, if next_child { 40 } else { 21 }),
                        "#475057",
                        0,
                    );
                    s.fill(R::new(26, y + 20, 10, 1), "#475057", 0);
                }
                icons.project(x, y + 12, 17, index);
                let label_x = x + 28;
                sans(
                    s,
                    R::new(label_x, y, side - label_x - 47, 40),
                    &item.name,
                    if on { WHITE } else { "#CCD1D6" },
                    13,
                    MEDIUM,
                );
                if item.lead {
                    sans(
                        s,
                        R::new(side - 43, y, 28, 40),
                        "LEAD",
                        SKY,
                        9,
                        face(600, 68),
                    );
                } else if !item.status.is_empty() {
                    point_status(s, side - 26, y + 17, ERROR);
                }
                hit(s, r, &format!("project{index}"));
                y += 40;
            }
        }
    }

    s.fill(R::new(0, peer_y, side - 1, 1), RULE, 0);
    let status = a
        .catalog
        .projects
        .get(a.project)
        .map_or("", |project| project.status.as_str());
    let (label, color) = if status.is_empty() {
        ("Local", MINT)
    } else {
        (status, ERROR)
    };
    icons.icon(18, peer_y + 17, 17, Icon::Host, color);
    sans(
        s,
        R::new(44, peer_y, side - 63, 50),
        label,
        MUTED,
        12,
        TextFace::default(),
    );
}

fn tool_buttons(s: &mut Surface, icons: &mut IconLayer, a: &App, l: &Layout, y: u16) {
    let layout_width = l.layout_width();
    let layout = R::new(l.tools_x, y, layout_width, 32);
    let split = a.current().split;
    if l.layout_label {
        icons.icon(layout.x + 4, y + 7, 17, Icon::Layout, MUTED);
        sans(
            s,
            R::new(layout.x + 26, y, layout.width - 26, 32),
            if a.compact { "Projects" } else { "Compact" },
            MUTED,
            12,
            MEDIUM,
        );
    } else {
        icons.center(layout, 17, Icon::Layout, MUTED);
    }
    hit(s, layout, "layout");
    let search = R::new(layout.x + layout.width, y, l.tool_width, 32);
    icons.center(
        search,
        17,
        Icon::Search,
        if a.search.is_some() { SKY } else { MUTED },
    );
    hit(s, search, "search");
    let split_button = R::new(search.x + search.width, y, l.tool_width, 32);
    icons.center(
        split_button,
        17,
        if split { Icon::Zoom } else { Icon::Split },
        if split { SKY } else { MUTED },
    );
    hit(s, split_button, "split");
}

fn project_metadata(s: &mut Surface, icons: &mut IconLayer, r: R, detail: &str, status: &str) {
    if let Some((branch, tail)) = detail.split_once("    │    ")
        && r.width >= 43
    {
        icons.icon(r.x, r.y + (r.height - 14) / 2, 14, Icon::Branch, MUTED);
        let branch = clip_mono(branch, (usize::from(r.width) - 23) / 7);
        let branch_w = ((branch.width() as f32 * 7.23).ceil() as u16).min(r.width - 23);
        mono(
            s,
            R::new(r.x + 23, r.y, branch_w, r.height),
            &branch,
            MUTED,
            12,
            false,
        );
        let offset = 23 + branch_w + 12;
        if offset + 26 < r.width {
            s.fill(
                R::new(r.x + offset, r.y + (r.height - 13) / 2, 1, 13),
                RULE,
                0,
            );
            let rest = r.width - offset - 12;
            mono(
                s,
                R::new(r.x + offset + 12, r.y, rest, r.height),
                &clip_mono(tail, usize::from(rest) / 7),
                MUTED,
                12,
                false,
            );
        }
    } else if !detail.is_empty() {
        mono(
            s,
            r,
            &clip_mono(detail, usize::from(r.width) / 7),
            MUTED,
            12,
            false,
        );
    } else if !status.is_empty() {
        mono(s, r, status, ERROR, 12, false);
    }
}

fn clip_mono(label: &str, width: usize) -> String {
    if label.width() <= width {
        return label.to_owned();
    }
    let mut result = String::new();
    let mut left = width.saturating_sub(1);
    for cluster in label.graphemes(true) {
        let cells = cluster.width();
        if cells > left {
            break;
        }
        result.push_str(cluster);
        left -= cells;
    }
    result.push('…');
    result
}

fn header(s: &mut Surface, icons: &mut IconLayer, a: &App, l: &Layout) {
    let project = a.catalog.projects.get(a.project);
    let name = project.map_or("Projects", |item| &item.name);
    let detail = project.map_or("", |item| &item.detail);
    let status = project.map_or("", |item| &item.status);
    if a.compact {
        s.fill(R::new(l.side, 0, l.w - l.side, l.head), PANEL, 0);
        let x = l.side + if l.w > 750 { 18 } else { 10 };
        let brand_w = brand(s, icons, x, 13, l.w >= 630);
        let sep = x + brand_w + 9;
        s.fill(R::new(sep, 22, 1, 13), RULE, 0);
        let x = sep + 13;
        let desired = measure(&a.catalog.session_name, 13, MEDIUM) + 65;
        let session_w = desired.clamp(110, if l.w > 855 { 240 } else { 145 });
        let session_x = l.tools_x - session_w - 6;
        let available = session_x - x - 6;
        let name_w = (measure(name, 13, MEDIUM) + 58).min(available);
        let title = R::new(x, 13, name_w, 32);
        if name_w > 48 {
            icons.project(x + 3, 20, 17, a.project);
            sans(
                s,
                R::new(x + 30, 13, name_w - 48, 32),
                name,
                INK,
                13,
                MEDIUM,
            );
            icons.icon(x + name_w - 13, 23, 12, Icon::Down, MUTED);
        }
        hit(s, title, "projects");
        let meta_x = x + name_w + 17;
        if session_x > meta_x + 140 {
            project_metadata(
                s,
                icons,
                R::new(meta_x, 13, session_x - meta_x - 20, 32),
                detail,
                status,
            );
        }
        sessions(s, icons, R::new(session_x, 13, session_w, 32), a, false);
        tool_buttons(s, icons, a, l, 13);
    } else {
        let show_brand = l.side == 0;
        let title_x = if show_brand {
            brand(s, icons, 12, (l.head - 32) / 2, false);
            let session_w = if l.w < 500 { 114 } else { 145 };
            sessions(
                s,
                icons,
                R::new(l.w - session_w - 8, (l.head - 32) / 2, session_w, 32),
                a,
                false,
            );
            53
        } else {
            l.side + design_pad(l.w)
        };
        let name_size = if show_brand {
            22
        } else {
            (l.w as f32 * 0.022).round().clamp(26., 34.) as u16
        };
        let title_y = if show_brand { 11 } else { 18 };
        let title_h = if show_brand { 30 } else { 41 };
        let width = if show_brand {
            l.w - title_x - if l.w < 500 { 131 } else { 162 }
        } else {
            (l.w - l.side).div_ceil(2).saturating_sub(design_pad(l.w))
        };
        sans(
            s,
            R::new(title_x, title_y, width, title_h),
            name,
            INK,
            name_size,
            face(650, 0),
        );
        project_metadata(
            s,
            icons,
            R::new(title_x, title_y + title_h, width, 26),
            detail,
            status,
        );
        hit(s, R::new(title_x, title_y, width, title_h + 26), "projects");
    }
    s.fill(R::new(l.side, l.head - 1, l.w - l.side, 1), RULE, 0);
}

fn tabs(s: &mut Surface, icons: &mut IconLayer, a: &App, l: &Layout) {
    let rect = R::new(l.side, l.tab_y, l.w - l.side, TABS);
    s.fill(rect, if a.compact { COMPACT_TABS } else { PANEL }, 0);
    let edge = if a.compact {
        l.tab_y
    } else {
        l.tab_y + TABS - 1
    };
    s.fill(R::new(l.side, edge, rect.width, 1), RULE, 0);
    if let Some(project) = a.catalog.projects.get(a.project) {
        for &(index, r) in &l.tabs {
            let tab = &project.tabs[index];
            let (icon, color) = tab_icon(&tab.label);
            let pad = if l.w <= 570 { 7 } else { 12 };
            if r.width >= 34 {
                icons.icon(r.x + pad, r.y + (r.height - 17) / 2, 17, icon, color);
                let x = r.x + pad + if l.w <= 570 { 20 } else { 25 };
                if r.x + r.width > x {
                    sans(
                        s,
                        R::new(x, r.y, r.x + r.width - x, r.height),
                        &tab.label,
                        if index == a.current().tab {
                            WHITE
                        } else {
                            MUTED
                        },
                        13,
                        MEDIUM,
                    );
                }
            }
            hit(s, r, &format!("tab{index}"));
        }
    }
    if let Some(r) = l.overflow {
        icons.center(r, 17, Icon::More, MUTED);
        hit(s, r, "tabs");
    }
    if !a.compact {
        tool_buttons(s, icons, a, l, l.tab_y + 7);
    }
}

pub fn underline(a: &App, l: &Layout, out: &mut [u32], pos: f32) {
    let Some(&(_, first)) = l.tabs.first() else {
        return;
    };
    let Some(&(_, last)) = l.tabs.last() else {
        return;
    };
    let start = l.tabs[0].0 as f32;
    let end = l.tabs[l.tabs.len() - 1].0 as f32;
    let index = pos.clamp(start, end) - start;
    let floor = index as usize;
    let left = l.tabs.get(floor).map_or(first, |&(_, r)| r);
    let right = l.tabs.get(floor + 1).map_or(last, |&(_, r)| r);
    let interpolate = |edge: fn(R) -> u16| {
        (f32::from(edge(left)) * (1. - index.fract()) + f32::from(edge(right)) * index.fract())
            .round() as usize
    };
    let x = interpolate(|r| r.x);
    let edge = interpolate(|r| r.x + r.width);
    let y = if a.compact {
        l.tab_y + 1
    } else {
        l.tab_y + TABS - 3
    };
    let Some(item) = a.catalog.projects.get(a.project) else {
        return;
    };
    let Some(tab) = item.tabs.get(a.current().tab) else {
        return;
    };
    let color = packed(tab_icon(&tab.label).1);
    for y in y..y + 2 {
        let row = usize::from(y) * usize::from(l.w);
        out[row + x..row + edge].fill(color);
    }
}

fn panes(s: &mut Surface, icons: &mut IconLayer, a: &App, l: &Layout) {
    let Some(project) = a.catalog.projects.get(a.project) else {
        return;
    };
    for (slot, &(index, r)) in l.pane_bars.iter().enumerate() {
        let tab = &project.tabs[index];
        let (icon, color) = tab_icon(&tab.label);
        s.fill(r, PANEL, 0);
        s.fill(R::new(r.x, r.y + r.height - 1, r.width, 1), RULE, 0);
        if slot == 1 {
            if r.x > l.side {
                s.fill(R::new(r.x, r.y, 1, l.body.height), RULE, 0);
            } else {
                s.fill(R::new(r.x, r.y, r.width, 1), RULE, 0);
            }
        }
        if index == a.current().tab {
            s.fill(R::new(r.x, r.y, 2, r.height - 1), SKY, 0);
        }
        icons.icon(r.x + 12, r.y + 8, 17, icon, color);
        sans(
            s,
            R::new(r.x + 37, r.y, r.width - 70, r.height),
            &tab.label,
            INK,
            12,
            MEDIUM,
        );
        hit(
            s,
            R::new(r.x, r.y, r.width - 35, r.height),
            &format!("tab{index}"),
        );
        let zoom = R::new(r.x + r.width - 35, r.y, 35, r.height);
        icons.center(zoom, 17, Icon::Zoom, MUTED);
        hit(s, zoom, &format!("zoom{index}"));
    }
    if l.panes.is_empty() {
        s.text_centered(l.body, "No terminals in this project", MUTED, 13, false);
    } else if a.live {
        for &(index, rect) in &l.panes {
            if project.tabs[index].source.is_none() {
                let label = if project.status.is_empty() {
                    "Terminal unavailable"
                } else {
                    &project.status
                };
                s.text_centered(rect, label, MUTED, 13, false);
            }
        }
    }
}

fn footer(s: &mut Surface, icons: &mut IconLayer, a: &App, l: &Layout) {
    let y = l.h - FOOTER;
    s.fill(R::new(0, y, l.w, FOOTER), PANEL, 0);
    s.fill(R::new(0, y, l.w, 1), RULE, 0);
    let state = if a.search.is_some() {
        "Find in history"
    } else if a.prefix {
        "Ctrl+B · Command"
    } else if a.copy {
        "Copy mode"
    } else if a.capture {
        "Keyboard captured"
    } else {
        "Capture keyboard"
    };
    let color = if a.capture || a.prefix || a.search.is_some() {
        SKY
    } else {
        MUTED
    };
    let capture_w = measure(state, 12, MEDIUM) + 38;
    icons.icon(18, y + 12, 17, Icon::Keyboard, color);
    sans(
        s,
        R::new(41, y, capture_w, FOOTER),
        state,
        color,
        12,
        MEDIUM,
    );
    hit(s, R::new(12, y + 4, capture_w + 12, 32), "capture");

    let help_x = l.w - 94;
    s.fill(R::new(help_x - 13, y + 14, 1, 13), RULE, 0);
    mono(s, R::new(help_x, y, 19, FOOTER), "F1", MUTED, 11, false);
    sans(
        s,
        R::new(help_x + 20, y, 69, FOOTER),
        "Shortcuts",
        MUTED,
        12,
        MEDIUM,
    );
    hit(s, R::new(help_x - 6, y + 4, 92, 32), "help");
    let prompt_x = 41 + capture_w + 4;
    let right = help_x - 25;
    if let Some(query) = &a.search {
        mono(
            s,
            R::new(prompt_x, y, right - prompt_x, FOOTER),
            &clip_mono(&format!("{query}▏"), (right - prompt_x) as usize / 7),
            INK,
            12,
            false,
        );
    } else if let Some(notice) = &a.notice {
        sans(
            s,
            R::new(prompt_x, y, right - prompt_x, FOOTER),
            notice,
            GOLD,
            12,
            MEDIUM,
        );
    } else {
        let hint = if a.menu.is_some() {
            "Esc to close"
        } else if a.capture {
            "Ctrl+Esc to release"
        } else {
            "F6 to capture"
        };
        s.text_right(
            R::new(prompt_x, y, right - prompt_x, FOOTER),
            hint,
            MUTED,
            12,
            false,
        );
    }
}

pub struct Chrome {
    pub pixels: Vec<u32>,
    pub hits: Surface,
    pub overlay: Option<(R, RgbaImage)>,
}

fn menu(
    a: &App,
    l: &Layout,
    s: &mut Surface,
    painter: &mut SceneRenderer,
) -> anyhow::Result<Option<(R, RgbaImage)>> {
    let Some(menu) = a.menu else {
        return Ok(None);
    };
    let entries = menu.entries(a);
    let w = 430.min(l.w - 24);
    let row_height = 40;
    let visible = entries.len().min(usize::from((l.h - 104) / row_height));
    let first = a
        .choice
        .saturating_sub(visible / 2)
        .min(entries.len() - visible);
    let h = 65 + row_height * visible as u16;
    let r = R::new((l.w - w) / 2, (l.h - h) / 2, w, h);
    let mut panel = Surface::new(w, h, PANEL.into())
        .with_physical_text()
        .with_ui_sans();
    let mut icons = IconLayer(Vec::new());
    panel.nodes.push(Primitive::Border {
        rect: R::new(0, 0, w, h),
        color: "#4A525A".into(),
        radius: 0,
    });
    sans(
        &mut panel,
        R::new(16, 8, w - 67, 40),
        menu.title(),
        INK,
        16,
        face(600, 0),
    );
    let close = R::new(w - 42, 13, 30, 30);
    icons.center(close, 17, Icon::Close, MUTED);
    hit(s, R::new(0, 0, l.w, l.h), "close");
    hit(
        s,
        R::new(r.x + close.x, r.y + close.y, close.width, close.height),
        "close",
    );
    for (i, (label, action)) in entries.iter().enumerate().skip(first).take(visible) {
        let y = 52 + (i - first) as u16 * row_height;
        let row = R::new(12, y, w - 24, row_height);
        let selected = a.choice == i;
        if selected {
            panel.fill(row, ACTIVE, 0);
            panel.fill(R::new(row.x, y, 2, row.height), SKY, 0);
        }
        sans(
            &mut panel,
            R::new(25, y, w - 52, row_height),
            label,
            if selected { WHITE } else { INK },
            13,
            MEDIUM,
        );
        hit(
            s,
            R::new(r.x + row.x, r.y + row.y, row.width, row.height),
            action,
        );
    }
    if first > 0 {
        icons.center(R::new(w - 49, 17, 15, 15), 12, Icon::More, MUTED);
    }
    if first + visible < entries.len() {
        icons.center(R::new(w - 29, h - 16, 15, 15), 12, Icon::More, MUTED);
    }
    let mut result = render_surface(painter, panel)?;
    icons.composite(&mut result);
    Ok(Some((r, result)))
}

fn opaque(color: &str) -> Rgba<u8> {
    let [r, g, b] = rgb(color);
    Rgba([r, g, b, 255])
}

fn render_surface(painter: &mut SceneRenderer, surface: Surface) -> anyhow::Result<RgbaImage> {
    let background = surface.background.clone();
    painter.render(&Scene {
        revision: 0,
        interaction: 0,
        scroll_interaction: None,
        viewport: Viewport {
            columns: 1,
            rows: 1,
            width: u32::from(surface.width),
            height: u32::from(surface.height),
            generation: 0,
        },
        background,
        foreground: INK.into(),
        accent: SKY.into(),
        border: RULE.into(),
        spans: Vec::new(),
        components: vec![Component::Surface {
            rect: Rect {
                x: 0,
                y: 0,
                width: 1,
                height: 1,
            },
            surface,
        }],
        placements: Vec::new(),
        resize_handles: Vec::new(),
        pointer_regions: Vec::new(),
        indicator: None,
    })
}

pub fn paint(a: &App, l: &Layout, painter: &mut SceneRenderer) -> anyhow::Result<Chrome> {
    let mut base = RgbaImage::from_pixel(l.w.into(), l.h.into(), opaque(BG));
    if !a.compact {
        let heading = RgbaImage::from_pixel((l.w - l.side).into(), l.head.into(), opaque(HEADING));
        imageops::replace(&mut base, &heading, l.side.into(), 0);
        if l.side > 0 {
            let width = ((l.w - l.side) as f32 * 0.52).round().min(490.) as u16;
            let art = contours(width, l.head, PROJECT_COLORS[0]);
            imageops::overlay(&mut base, &art, (l.w - width).into(), 0);
        }
    }
    let mut s = Surface::new(l.w, l.h, "transparent".into())
        .with_physical_text()
        .with_ui_sans();
    let mut icons = IconLayer(Vec::new());
    if l.side > 0 {
        sidebar(&mut s, &mut icons, a, l);
    }
    header(&mut s, &mut icons, a, l);
    tabs(&mut s, &mut icons, a, l);
    panes(&mut s, &mut icons, a, l);
    footer(&mut s, &mut icons, a, l);
    imageops::overlay(&mut base, &render_surface(painter, s.clone())?, 0, 0);
    icons.composite(&mut base);
    let overlay = menu(a, l, &mut s, painter)?;
    Ok(Chrome {
        pixels: base
            .pixels()
            .map(|p| u32::from_be_bytes([0, p[0], p[1], p[2]]))
            .collect(),
        hits: s,
        overlay,
    })
}
