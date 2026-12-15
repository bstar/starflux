//! Cell presentation of the shared workspace controller. It draws the
//! graphical layout region for region in character cells: a sidebar of
//! projects, the project header, the terminal frame with its tabs, framed
//! panes and a footer, with dialogs and context menus drawn over them.
use super::*;
use starcore::ratatui::{
    buffer::Buffer,
    layout::Rect as CellRect,
    style::{Color, Modifier, Style},
};

#[path = "cells/chrome.rs"]
mod chrome;
#[path = "cells/dialog.rs"]
mod dialog;
#[path = "cells/input.rs"]
mod input;
#[path = "cells/menu.rs"]
mod menu;
#[path = "cells/sidebar.rs"]
mod sidebar;
pub(super) use menu::{fill_hints, short_menu};

#[derive(Clone)]
pub(super) struct Control {
    pub action: String,
    rect: Rect,
}
pub(super) struct Ui {
    pub terminal_focus: bool,
    /// The sidebar the user chose; `None` follows the window width.
    pub sidebar: Option<bool>,
    /// The rest of the open context menu, shown by its `More…` item.
    pub more: Option<crate::shelf::ContextMenu>,
    /// The last drawn screen as text rows, for the debug snapshot.
    pub screen: Vec<String>,
    /// Where the open dialog was drawn.
    pub dialog: Option<Rect>,
    focus: usize,
    controls: Vec<Control>,
    tab_offset: usize,
    drag_origin: Option<[u16; 2]>,
    drag_project: Option<String>,
    pointer_pane: Option<usize>,
    hover: Option<[u16; 2]>,
    /// The first sidebar row below the last project, where a drop appends.
    list_end: u16,
}
impl Default for Ui {
    fn default() -> Self {
        Self {
            terminal_focus: true,
            sidebar: None,
            more: None,
            screen: vec![],
            dialog: None,
            focus: 0,
            controls: vec![],
            tab_offset: 0,
            drag_origin: None,
            drag_project: None,
            pointer_pane: None,
            hover: None,
            list_end: 0,
        }
    }
}
/// Rows above the pane frame: project header, Git line, frame title, tabs.
const HEADER_ROWS: u16 = 4;
#[derive(Clone, Copy, Debug)]
struct Layout {
    /// The full-height sidebar, its border in the last column.
    sidebar: Rect,
    /// Everything right of the sidebar.
    body: Rect,
    /// The box drawn around the panes.
    frame: Rect,
    /// Where the panes go, inside the frame.
    canvas: Rect,
    /// Too small to present anything but a request to resize.
    small: bool,
}
impl Layout {
    /// Graphical's sidebar breakpoints, in columns. Wide windows show it
    /// unless the user hid it; from 60 columns the user may show it.
    fn sidebar_width(columns: u16, choice: Option<bool>) -> u16 {
        let shown = match choice {
            Some(shown) => shown && columns >= 60,
            None => columns >= 100,
        };
        match columns {
            _ if !shown => 0,
            140.. => 30,
            100.. => 26,
            _ => 22,
        }
    }
    fn new(v: Viewport, choice: Option<bool>) -> Self {
        let small = v.columns < 32 || v.rows < 10;
        let side = if small {
            0
        } else {
            Self::sidebar_width(v.columns, choice)
        };
        let body = Rect {
            x: side,
            y: 0,
            width: v.columns.saturating_sub(side),
            height: v.rows,
        };
        // Beside the sidebar the frame's left edge is the sidebar's border.
        let shared = u16::from(side > 0);
        let frame = Rect {
            x: side - shared,
            y: HEADER_ROWS,
            width: body.width + shared,
            height: v.rows.saturating_sub(HEADER_ROWS + 1),
        };
        Self {
            sidebar: Rect {
                x: 0,
                y: 0,
                width: side,
                height: v.rows,
            },
            body,
            frame,
            canvas: Rect {
                x: frame.x + 1,
                y: frame.y + 1,
                width: frame.width.saturating_sub(2),
                height: frame.height.saturating_sub(2),
            },
            small,
        }
    }
}
fn color(s: &str) -> Color {
    u32::from_str_radix(s.trim_start_matches('#'), 16)
        .map(|n| Color::Rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
        .unwrap_or(Color::Reset)
}
fn put(b: &mut Buffer, x: u16, y: u16, width: u16, text: &str, style: Style) {
    if x < b.area.width && y < b.area.height {
        let safe: String = text.chars().filter(|c| !c.is_control()).collect();
        b.set_stringn(x, y, safe, usize::from(width.min(b.area.width - x)), style);
    }
}
fn width(text: &str) -> u16 {
    starcore::ratatui::text::Line::from(text).width() as u16
}
fn fill(b: &mut Buffer, r: Rect, style: Style) {
    let r = CellRect::new(r.x, r.y, r.width, r.height).intersection(b.area);
    for y in r.y..r.y + r.height {
        for x in r.x..r.x + r.width {
            b[(x, y)].reset();
            b[(x, y)].set_style(style);
        }
    }
}
fn pixels(v: Viewport, r: Rect) -> PixelRect {
    let x = u32::from(r.x) * v.width / u32::from(v.columns.max(1));
    let y = u32::from(r.y) * v.height / u32::from(v.rows.max(1));
    let right = u32::from(r.x + r.width) * v.width / u32::from(v.columns.max(1));
    let bottom = u32::from(r.y + r.height) * v.height / u32::from(v.rows.max(1));
    PixelRect::new(x as u16, y as u16, (right - x) as u16, (bottom - y) as u16)
}
fn contains(r: Rect, x: u16, y: u16) -> bool {
    x >= r.x && y >= r.y && x < r.x + r.width && y < r.y + r.height
}
impl Workspace {
    fn cell_layout(&self) -> Layout {
        Layout::new(self.viewport, self.cell_ui.sidebar)
    }
    pub(super) fn cell_sidebar_width(&self) -> u16 {
        self.cell_layout().sidebar.width
    }
    pub(super) fn cell_menu_bounds(&self) -> Option<Rect> {
        self.context_menu
            .as_ref()
            .map(|menu| menu::menu_rect(menu, self.viewport))
    }
    pub(super) fn cells_overlay(&self) -> bool {
        self.modal.is_some() || self.context_menu.is_some() || self.git_open
    }
    pub(super) fn presentation_canvas(&self) -> PixelRect {
        if self.cells {
            pixels(self.viewport, self.cell_layout().canvas)
        } else {
            let canvas = crate::shelf::Layout::new(
                self.viewport.width as u16,
                self.viewport.height as u16,
                self.state.space,
            )
            .canvas;
            if self.state.space == Space::Apps {
                canvas
            } else {
                snap_to_cells(canvas, self.viewport)
            }
        }
    }
    pub(super) fn cell_pane_geometry(&self) -> crate::panes::Layout {
        let layout = self.cell_layout();
        if layout.small {
            return Default::default();
        }
        let c = layout.canvas;
        self.state
            .layout_tree()
            .map(|t| {
                t.layout(
                    crate::panes::Area {
                        x: c.x,
                        y: c.y,
                        width: c.width,
                        height: c.height,
                    },
                    1,
                    [8, 3],
                    self.state.selected(),
                )
            })
            .unwrap_or_default()
    }
    /// Where a menu opened from the header's menu button drops down: under
    /// `☰ Menu` on narrow screens, otherwise under `⋯` at the right.
    pub(in crate::ui) fn cell_menu_anchor(&self) -> [u16; 2] {
        let l = self.cell_layout();
        if l.body.width < 60 && l.sidebar.width == 0 {
            [l.body.x + 1, 1]
        } else {
            [self.viewport.columns.saturating_sub(1), 1]
        }
    }
    pub(in crate::ui) fn cell_panes(&self) -> Vec<(usize, Rect)> {
        self.cell_pane_geometry()
            .panes
            .into_iter()
            .map(|(id, r)| {
                (
                    self.config.canonical_pane(id),
                    Rect {
                        x: r.x,
                        y: r.y,
                        width: r.width,
                        height: r.height,
                    },
                )
            })
            .collect()
    }
    pub(super) fn cell_pane_at(&self, x: u16, y: u16) -> Option<usize> {
        self.cell_panes()
            .iter()
            .find(|(_, r)| contains(*r, x, y))
            .map(|(id, _)| *id)
    }
    pub(super) fn cell_visible_panes(&self) -> Vec<(usize, PixelRect)> {
        let canvas = self.presentation_canvas();
        self.cell_panes()
            .into_iter()
            .map(|(id, r)| {
                let p = pixels(self.viewport, r);
                (
                    id,
                    PixelRect::new(p.x - canvas.x, p.y - canvas.y, p.width, p.height),
                )
            })
            .collect()
    }
    /// Registers a control and says whether the pointer or keyboard focus
    /// is on it.
    fn control(&mut self, rect: Rect, action: impl Into<String>) -> bool {
        let hot = (!self.cell_ui.terminal_focus
            && self.cell_ui.focus == self.cell_ui.controls.len())
            || self
                .cell_ui
                .hover
                .is_some_and(|[x, y]| contains(rect, x, y));
        self.cell_ui.controls.push(Control {
            action: action.into(),
            rect,
        });
        hot
    }
    /// A plain clickable line, as used by lists in dialogs.
    fn cell_button(&mut self, b: &mut Buffer, r: Rect, label: &str, action: String, active: bool) {
        if r.x >= b.area.width || r.y >= b.area.height {
            return;
        }
        let r = Rect {
            width: r.width.min(b.area.width - r.x),
            height: r.height.min(b.area.height - r.y),
            ..r
        };
        if r.width == 0 || r.height == 0 {
            return;
        }
        let focused = self.control(r, action);
        let t = &self.appearance;
        let style = Style::default()
            .fg(color(if active || focused { &t.accent } else { &t.fg }))
            .bg(color(if focused { &t.selection } else { &t.panel }));
        fill(b, r, style);
        put(b, r.x, r.y, r.width, label, style);
    }
    /// A button: its label padded by a space on each side over a raised
    /// fill, or the accent when it is the dialog's primary action. Returns
    /// the width it took.
    fn chip(
        &mut self,
        b: &mut Buffer,
        x: u16,
        y: u16,
        label: &str,
        action: impl Into<String>,
        primary: bool,
    ) -> u16 {
        let text = format!(" {label} ");
        let w = width(&text).min(b.area.width.saturating_sub(x));
        if w == 0 || y >= b.area.height {
            return 0;
        }
        let rect = Rect {
            x,
            y,
            width: w,
            height: 1,
        };
        let hot = self.control(rect, action);
        let t = &self.appearance;
        let style = match (primary, hot) {
            (true, false) => Style::default()
                .fg(color(&t.bg))
                .bg(color(&t.accent))
                .add_modifier(Modifier::BOLD),
            (true, true) => Style::default()
                .fg(color(&t.accent))
                .bg(color(&t.selection))
                .add_modifier(Modifier::BOLD),
            (false, false) => Style::default().fg(color(&t.fg)).bg(color(&t.raised)),
            (false, true) => Style::default()
                .fg(color(&t.accent))
                .bg(color(&t.selection)),
        };
        put(b, x, y, w, &text, style);
        w
    }
    pub(super) fn draw_cells(&mut self, v: Viewport) -> Scene {
        self.viewport = v;
        self.choose_session_row(0);
        let layout = self.cell_layout();
        let canvas = pixels(v, layout.canvas);
        self.settings.width = u32::from(canvas.width).max(1);
        self.settings.height = u32::from(canvas.height).max(1);
        self.settings.fps = self.terminal_fps;
        self.cell_ui.controls.clear();
        self.cell_ui.dialog = None;
        let t = &self.appearance;
        let base = Style::default().fg(color(&t.fg)).bg(color(&t.bg));
        let accent = base.fg(color(&t.accent)).add_modifier(Modifier::BOLD);
        let mut b = Buffer::empty(CellRect::new(0, 0, v.columns, v.rows));
        b.set_style(b.area, base);
        if layout.small {
            self.project_page_size = 0;
            let text = "Resize to at least 32 × 10 · sessions keep running";
            put(
                &mut b,
                v.columns.saturating_sub(width(text)) / 2,
                v.rows / 2,
                v.columns,
                text,
                accent,
            );
        } else {
            if layout.sidebar.width > 0 {
                self.draw_sidebar(&mut b, layout.sidebar);
            } else {
                self.project_page_size = 0;
            }
            self.draw_header(&mut b, layout);
            self.draw_tabs(&mut b, layout);
            self.draw_frames(&mut b, layout);
            self.draw_footer(&mut b, layout);
        }
        self.cell_ui.focus = self
            .cell_ui
            .focus
            .min(self.cell_ui.controls.len().saturating_sub(1));
        if (self.cells_overlay() || self.popup.is_some()) && !layout.small {
            for (pane, rect) in self.cell_panes() {
                if let Some(terminal) = self.terminals.get(&(self.config.workspace.clone(), pane)) {
                    terminal.paint_cells(&mut b, rect, &self.appearance);
                }
            }
        }
        if self.cells_overlay() && !layout.small {
            self.draw_cell_overlay(&mut b, base);
        }
        self.popup_cells(&mut b);
        self.cell_ui.screen = (0..b.area.height)
            .map(|y| {
                (0..b.area.width)
                    .map(|x| b[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect();
        let mut scene = Scene::from_buffer(&b, v, 0);
        scene.background = self.appearance.bg.clone();
        scene.foreground = self.appearance.fg.clone();
        scene.accent = self.appearance.accent.clone();
        scene.border = self.appearance.border.clone();
        scene.pointer_regions = self
            .cell_ui
            .controls
            .iter()
            .map(|control| control.rect)
            .collect();
        if !layout.small
            && let Some(menu) = &self.context_menu
        {
            scene.components.push(Component::Menu {
                rect: menu::menu_rect(menu, v),
            });
        }
        if !self.cells_overlay() {
            for (_, rect) in self.cell_panes() {
                scene.components.push(Component::Terminal { rect });
            }
        }
        scene
    }
}

/// Shrink a pixel rectangle to the whole cells inside it. Terminals draw
/// whole cells; every part of the presentation must agree on their edges.
pub(crate) fn snap_to_cells(r: PixelRect, v: Viewport) -> PixelRect {
    let cols = u32::from(v.columns.max(1));
    let rows = u32::from(v.rows.max(1));
    let (w, h) = (v.width.max(1), v.height.max(1));
    let x = (u32::from(r.x) * cols).div_ceil(w);
    let y = (u32::from(r.y) * rows).div_ceil(h);
    let right = ((u32::from(r.x) + u32::from(r.width)) * cols / w).max(x + 1);
    let bottom = ((u32::from(r.y) + u32::from(r.height)) * rows / h).max(y + 1);
    let px = |n: u32, size: u32, count: u32| (n * size / count) as u16;
    PixelRect::new(
        px(x, w, cols),
        px(y, h, rows),
        px(right, w, cols) - px(x, w, cols),
        px(bottom, h, rows) - px(y, h, rows),
    )
}
#[cfg(test)]
mod tests {
    #[test]
    fn snapped_canvases_cover_only_whole_cells() {
        let v = Viewport {
            columns: 216,
            rows: 130,
            width: 1512,
            height: 2080,
            ..Default::default()
        };
        let r = super::snap_to_cells(PixelRect::new(282, 175, 1200, 1856), v);
        assert_eq!([r.x % 7, r.y % 16, r.width % 7, r.height % 16], [0; 4]);
        assert!(r.x >= 282 && r.y >= 175);
        assert!(r.x + r.width <= 1482 && r.y + r.height <= 2031);
        assert!(r.x - 282 < 7 && 1482 - (r.x + r.width) < 7);
    }
    use super::*;
    fn viewport(columns: u16, rows: u16) -> Viewport {
        Viewport {
            columns,
            rows,
            width: u32::from(columns) * 9,
            height: u32::from(rows) * 18,
            generation: 1,
        }
    }
    #[test]
    fn sidebar_follows_graphical_breakpoints() {
        for (columns, choice, expected) in [
            (50, Some(true), 0),
            (60, None, 0),
            (60, Some(true), 22),
            (99, Some(true), 22),
            (100, None, 26),
            (100, Some(false), 0),
            (139, None, 26),
            (140, None, 30),
            (200, None, 30),
        ] {
            assert_eq!(
                Layout::new(viewport(columns, 30), choice).sidebar.width,
                expected,
                "{columns} columns, choice {choice:?}"
            );
        }
    }
    #[test]
    fn frame_holds_canvas_between_header_and_footer() {
        for (columns, rows) in [(60, 16), (80, 24), (120, 40), (200, 60)] {
            let v = viewport(columns, rows);
            let l = Layout::new(v, None);
            assert!(!l.small);
            assert_eq!(l.sidebar.width + l.body.width, columns);
            assert_eq!(l.frame.y, HEADER_ROWS);
            // The frame ends just above the footer row.
            assert_eq!(l.frame.y + l.frame.height, rows - 1);
            assert_eq!(l.canvas.x, l.sidebar.width.max(1));
            assert_eq!(l.canvas.x + l.canvas.width, columns - 1);
            assert_eq!(pixels(v, l.canvas).height, (rows - 7) * 18);
        }
    }
    #[test]
    fn tiny_layout_suspends_presentation_not_sessions() {
        let l = Layout::new(
            Viewport {
                columns: 30,
                rows: 10,
                ..Viewport::default()
            },
            Some(true),
        );
        assert!(l.small);
        assert_eq!(l.sidebar.width, 0);
    }
}
