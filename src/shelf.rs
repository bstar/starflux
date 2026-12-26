//! App Shelf: single pixel borders, drafting grid, project spaces and app cards.
use crate::{appearance::Appearance, project_state::Space};
use starcore::native_surface::{HitRegion, PixelRect as R, Primitive, Surface, TextFace};

const FOOTER_HEIGHT: u16 = 40;
const TAB_HEIGHT: u16 = 31;
/// Soft tabs are 32px pills inside a 3px margin.
const SOFT_TAB_HEIGHT: u16 = 38;
const TAB_LEAD: u16 = 16;
const TAB_TAIL: u16 = 8;
const TAB_TOP_PADDING: u16 = 4;
const TERMINAL_PADDING: u16 = 6;
/// Soft themes set the terminal in a card on an open stage.
const CARD_MARGIN: u16 = 18;
const CARD_PADDING: u16 = 12;
const SOFT_TEXT_STEP: u16 = 1;
/// Sidebar names and their detail lines in soft themes, before the step.
const SOFT_NAME: u16 = 11;
const SOFT_DETAIL: u16 = 10;
static SOFT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Lay out later windows for a soft theme or a square one.
pub fn set_soft(soft: bool) {
    SOFT.store(soft, std::sync::atomic::Ordering::Relaxed)
}
pub fn soft() -> bool {
    SOFT.load(std::sync::atomic::Ordering::Relaxed)
}
/// The card a soft terminal canvas sits in.
fn terminal_card(canvas: R) -> R {
    R::new(
        canvas.x.saturating_sub(CARD_PADDING),
        canvas.y.saturating_sub(CARD_PADDING),
        canvas.width + 2 * CARD_PADDING,
        canvas.height + 2 * CARD_PADDING,
    )
}
/// The project header's height: soft themes give it the design's air.
fn header_height(soft: bool) -> u16 {
    if soft { 94 } else { 82 }
}
/// The terminal toolbar's height, under the header.
fn bar_height(soft: bool) -> u16 {
    if soft { 50 } else { 37 }
}
/// Soft themes set project names in Medium, as the design does.
fn name_face() -> TextFace {
    TextFace::weight(TextFace::MEDIUM)
}
/// The width of soft text set in `face`.
fn face_width(text: &str, size: u16, face: TextFace) -> f32 {
    starcore::terminal_graphics::text::ui_sans_face_width(
        text,
        f32::from(size + SOFT_TEXT_STEP),
        face,
        false,
    )
}
/// The width of soft text as [`Pen::text`] draws it.
fn sans_width(text: &str, size: u16, bold: bool) -> f32 {
    starcore::terminal_graphics::text::ui_sans_width(text, f32::from(size + SOFT_TEXT_STEP), bold)
}
/// A soft pill button sized to its label, as the design draws them.
fn pill_width(label: &str) -> u16 {
    if matches!(label, "−" | "+") {
        return 42;
    }
    sans_width(label, 12, false).ceil() as u16 + 34
}
fn terminal_inset(bounds: R) -> R {
    let x = TERMINAL_PADDING.min(bounds.width.saturating_sub(1) / 2);
    let y = TERMINAL_PADDING.min(bounds.height.saturating_sub(1) / 2);
    R::new(
        bounds.x + x,
        bounds.y + y,
        bounds.width - 2 * x,
        bounds.height - 2 * y,
    )
}
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    /// The window manager draws a title bar directly above this content.
    pub window_header: bool,
    pub width: u16,
    pub height: u16,
    pub sidebar: R,
    pub frame: R,
    pub canvas: R,
    pub shelf: R,
    pub tabs: R,
    pub footer: R,
}
impl Layout {
    pub fn with_sidebar(
        width: u16,
        height: u16,
        space: Space,
        hidden: bool,
        preferred: Option<u16>,
    ) -> Self {
        if hidden && width >= 600 {
            return Self::body(width, height, space, soft());
        }
        Self::sized(width, height, space, soft(), preferred)
    }
    pub fn new(width: u16, height: u16, space: Space) -> Self {
        Self::styled(
            width,
            height,
            space,
            SOFT.load(std::sync::atomic::Ordering::Relaxed),
        )
    }
    pub fn styled(width: u16, height: u16, space: Space, soft: bool) -> Self {
        Self::sized(width, height, space, soft, None)
    }
    fn sized(width: u16, height: u16, space: Space, soft: bool, preferred: Option<u16>) -> Self {
        if width < 600 {
            let header = 38.min(height.saturating_sub(2));
            let tab_h = if space == Space::Apps {
                0
            } else {
                (28 + TAB_TOP_PADDING).min(height.saturating_sub(header + 1))
            };
            let bottom = height.saturating_sub(FOOTER_HEIGHT).max(header + tab_h + 1);
            let mut canvas = R::new(
                0,
                header + tab_h,
                width.max(1),
                bottom.saturating_sub(header + tab_h).max(1),
            );
            if space == Space::Apps {
                canvas = crate::app_view::canvas(canvas);
            } else {
                canvas = terminal_inset(canvas);
            }
            return Self {
                width,
                height,
                window_header: false,
                sidebar: R::default(),
                frame: R::new(0, header, width, bottom.saturating_sub(header)),
                canvas,
                shelf: R::default(),
                tabs: R::new(
                    0,
                    header
                        + if space == Space::Apps {
                            0
                        } else {
                            TAB_TOP_PADDING
                        },
                    width,
                    tab_h.saturating_sub(if space == Space::Apps {
                        0
                    } else {
                        TAB_TOP_PADDING
                    }),
                ),
                footer: R::new(
                    0,
                    height.saturating_sub(FOOTER_HEIGHT),
                    width,
                    FOOTER_HEIGHT,
                ),
            };
        }
        let side = preferred.map_or_else(
            || match width {
                1100.. => 252,
                800.. => 224,
                _ => 188,
            },
            |px| px.clamp(184, 520.min(width - 400)),
        );
        let mut layout = Self::body(width.saturating_sub(side).max(1), height, space, soft);
        layout.width = width;
        layout.sidebar = R::new(0, 0, side, height);
        for r in [
            &mut layout.frame,
            &mut layout.canvas,
            &mut layout.shelf,
            &mut layout.tabs,
            &mut layout.footer,
        ] {
            r.x += side;
        }
        layout
    }
    fn body(width: u16, height: u16, space: Space, soft: bool) -> Self {
        let x = 0;
        let w = width.max(1);
        let y = header_height(soft).min(height.saturating_sub(100));
        let bar = bar_height(soft);
        let shelf_h = 0;
        let bottom = height.saturating_sub(FOOTER_HEIGHT + shelf_h);
        let frame = R::new(x, y, w, bottom.saturating_sub(y).max(1));
        let tab_h = if space == Space::Apps {
            0
        } else if soft {
            // Pills 15px under the toolbar, as the design spaces them.
            SOFT_TAB_HEIGHT + 12
        } else {
            34 + TAB_TOP_PADDING
        };
        let mut canvas = R::new(
            x,
            y + bar + tab_h,
            w,
            frame.height.saturating_sub(bar + tab_h).max(1),
        );
        if space == Space::Apps {
            canvas = crate::app_view::canvas(canvas);
        } else if soft && canvas.width > 2 * (CARD_MARGIN + CARD_PADDING) + 40 && canvas.height > 80
        {
            canvas = R::new(
                canvas.x + CARD_MARGIN + CARD_PADDING,
                canvas.y + 10 + CARD_PADDING,
                canvas.width - 2 * (CARD_MARGIN + CARD_PADDING),
                // A gap under the tabs and one above the footer.
                canvas.height - 2 * CARD_PADDING - 10 - CARD_MARGIN / 2,
            );
        } else {
            canvas = terminal_inset(canvas);
        }
        Self {
            width,
            height,
            window_header: false,
            sidebar: R::default(),
            frame,
            canvas,
            shelf: R::new(x, bottom.saturating_add(10), w, shelf_h.saturating_sub(12)),
            tabs: R::new(x, y + bar, w, tab_h),
            footer: R::new(
                0,
                height.saturating_sub(FOOTER_HEIGHT),
                width,
                FOOTER_HEIGHT,
            ),
        }
    }
}
#[derive(serde::Serialize)]
pub struct ProjectTab<'a> {
    pub portfolio_index: usize,
    pub portfolio_locked: bool,
    pub worker: Option<&'a str>,
    pub failed: usize,
    pub id: &'a str,
    pub name: &'a str,
    pub host: &'a str,
    pub working: usize,
    pub waiting: usize,
    pub running: usize,
    pub questions: usize,
    /// Agents between turns with background shells or monitors running.
    pub background: usize,
}
#[derive(Clone, Copy, serde::Serialize)]
pub struct DesktopMap<'a> {
    pub size: [u32; 2],
    pub windows: &'a [crate::project::WindowLayout],
    pub selected: Option<usize>,
}
#[derive(serde::Serialize)]
pub struct AppCard<'a> {
    pub action: String,
    pub name: &'a str,
    pub selected: bool,
}
#[derive(serde::Serialize)]
pub struct ModalField<'a> {
    pub label: &'a str,
    pub text: &'a str,
    pub cursor: usize,
}
#[derive(serde::Serialize)]
pub struct ApplicationPicker<'a> {
    pub query: &'a str,
    pub cursor: usize,
    pub focused: bool,
    pub status: &'a str,
    pub selection_name: Option<&'a str>,
    pub selected: usize,
    pub count: usize,
    pub rows: Vec<(usize, &'a str, &'a str)>,
}
#[derive(serde::Serialize)]
pub struct SessionPicker {
    pub query: String,
    pub cursor: usize,
    pub external: bool,
    pub selected: usize,
    pub selected_default: bool,
    pub offset: usize,
    pub status: String,
    pub rows: Vec<(usize, String, String)>,
}
#[derive(serde::Serialize)]
pub struct Modal<'a> {
    pub preview_hint: Option<&'a str>,
    pub end_terminal: bool,
    pub sessions: Option<SessionPicker>,
    pub applications: Option<ApplicationPicker<'a>>,
    pub catalog_available: bool,
    pub title: &'a str,
    pub fields: Vec<ModalField<'a>>,
    pub selected: usize,
    pub error: &'a str,
}
#[derive(Clone, serde::Serialize)]
pub struct MenuItem {
    pub label: String,
    pub hint: String,
    pub action: String,
}
#[derive(Clone, serde::Serialize)]
pub struct ContextMenu {
    pub position: [u16; 2],
    pub title: String,
    pub subtitle: String,
    pub items: Vec<MenuItem>,
    pub selected: Option<usize>,
}
impl ContextMenu {
    pub fn offset(&self, capacity: usize) -> usize {
        let capacity = capacity.max(1);
        self.selected.unwrap_or(0) / capacity * capacity
    }
    pub fn bounds(&self, width: u16, height: u16) -> R {
        let w = (if matches!(self.title.as_str(), "Plugins") {
            760
        } else if matches!(
            self.title.as_str(),
            "Keyboard shortcuts"
                | "Planner tools"
                | "Agent status"
                | "Attention inbox"
                | "Attention item"
                | "Machines"
                | "SSH machine"
                | "Machine projects"
                | "Agents on saved machines"
                | "Notification settings"
                | "Notification delivery"
                | "Monospace fonts"
        ) {
            480
        } else {
            288
        })
        .min(width.saturating_sub(12));
        let h = if matches!(self.title.as_str(), "Plugins") {
            height.saturating_sub(24)
        } else {
            (88usize.saturating_add(self.items.len().saturating_mul(34)))
                .min(usize::from(height.saturating_sub(12))) as u16
        };
        R::new(
            self.position[0].min(width.saturating_sub(w + 6)),
            self.position[1].min(height.saturating_sub(h + 6)),
            w,
            h,
        )
    }
}
#[derive(serde::Serialize)]
pub struct Model<'a> {
    pub preview_review: bool,
    pub preview: &'a str,
    pub app_view: bool,
    pub project: &'a str,
    pub project_label: &'a str,
    pub project_offset: usize,
    pub project_total: usize,
    pub sort_hover: bool,
    pub sort_mode_hover: bool,
    pub project_hover: Option<&'a str>,
    pub project_manual: bool,
    pub project_drag: Option<(&'a str, Option<usize>)>,
    pub project_sort_high: bool,
    pub wave_phase: u16,
    pub reduced_motion: bool,
    pub directory: &'a str,
    pub host: &'a str,
    pub theme: &'a str,
    pub audio_label: &'a str,
    pub space: Space,
    pub projects: Vec<ProjectTab<'a>>,
    pub terminals: Vec<(usize, String)>,
    pub terminal_status: std::collections::BTreeMap<usize, String>,
    pub closable_terminals: std::collections::BTreeSet<usize>,
    pub terminal: usize,
    pub terminal_font_size: String,
    pub split: bool,
    pub plugin_overlay: bool,
    pub agent_name: &'a str,
    pub agent_state: &'a str,
    pub status: &'a str,
    pub apps: Vec<AppCard<'a>>,
    pub app_desktop: Option<DesktopMap<'a>>,
    pub connected: bool,
    pub desktop_host: &'a str,
    pub context_menu: Option<&'a ContextMenu>,
    pub git: Option<&'a crate::git::Status>,
    pub git_open: bool,
    pub git_scroll: usize,
    pub modal: Option<Modal<'a>>,
    pub transferring: bool,
    pub hover: bool,
}
struct Pen {
    surface: Surface,
    /// The theme asks for rounded shapes and sans-serif labels.
    soft: bool,
}
impl Pen {
    fn new(w: u16, h: u16, bg: &str) -> Self {
        Self {
            surface: Surface::new(w, h, bg.into()).with_physical_text(),
            soft: false,
        }
    }
    fn themed(mut self, t: &Appearance) -> Self {
        self.soft = t.soft;
        self.surface.ui_sans = t.soft;
        self
    }
    /// A rounded box with an optional one-pixel edge. The renderer strokes
    /// borders two pixels wide, so the edge is an outer fill instead.
    fn rounded(&mut self, r: R, fill: &str, edge: Option<&str>, radius: u16) {
        let Some(r) = self.clip(r) else {
            return;
        };
        match edge {
            Some(edge) if r.width > 2 && r.height > 2 => {
                self.surface.fill(r, edge, radius);
                self.surface.fill(
                    R::new(r.x + 1, r.y + 1, r.width - 2, r.height - 2),
                    fill,
                    radius.saturating_sub(1),
                );
            }
            _ => self.surface.fill(r, fill, radius),
        }
    }
    /// A row highlight: full width and square, or an inset rounded pad.
    fn highlight(&mut self, r: R, c: &str) {
        if self.soft {
            self.rounded(
                R::new(r.x + 8, r.y, r.width.saturating_sub(8), r.height),
                c,
                None,
                8,
            );
        } else {
            self.fill(r, c);
        }
    }
    /// A framed box: square with a border, or rounded when soft.
    fn boxed(&mut self, r: R, fill: &str, edge: &str) {
        if self.soft {
            let radius = if r.height > 80 {
                8
            } else {
                6.min(r.height / 2)
            };
            self.rounded(r, fill, Some(edge), radius);
        } else {
            self.fill(r, fill);
            self.border(r, edge);
        }
    }
    /// A plain filled area, rounded when soft.
    fn pad(&mut self, r: R, fill: &str) {
        if self.soft {
            self.rounded(r, fill, None, 8);
        } else {
            self.fill(r, fill);
        }
    }
    /// A hard drop shadow; soft themes go without.
    fn shadow(&mut self, r: R, c: &str) {
        if !self.soft {
            self.fill(r, c);
        }
    }
    /// A selected row: filled with an accent bar, or a rounded pad when soft.
    fn marked(&mut self, row: R, fill: &str, bar: R, accent: &str) {
        if self.soft {
            self.rounded(row, fill, None, 8);
        } else {
            self.fill(row, fill);
            self.fill(bar, accent);
        }
    }
    fn clip(&self, r: R) -> Option<R> {
        let w = r.width.min(self.surface.width.saturating_sub(r.x));
        let h = r.height.min(self.surface.height.saturating_sub(r.y));
        (w > 0 && h > 0).then(|| R::new(r.x, r.y, w, h))
    }
    /// The STAR/FLUX mark, the `>_` prompt the Omarchy bar widget also
    /// shows: 12 by 9 whole pixels, like a bitmap terminal font.
    fn mark(&mut self, x: u16, y: u16, c: &str) {
        for (dx, dy) in [
            (0, 0),
            (1, 1),
            (2, 2),
            (3, 3),
            (4, 4),
            (3, 5),
            (2, 6),
            (1, 7),
            (0, 8),
        ] {
            self.fill(R::new(x + dx, y + dy, 2, 1), c);
        }
        self.fill(R::new(x + 7, y + 8, 5, 1), c);
    }
    fn fill(&mut self, r: R, c: &str) {
        if let Some(r) = self.clip(r) {
            self.surface.fill(r, c, 0)
        }
    }
    fn text(&mut self, r: R, text: impl Into<String>, c: &str, size: u16, bold: bool) {
        if let Some(r) = self.clip(r) {
            let mut text = text.into();
            if text.len() > 4096 {
                let mut end = 4096;
                while !text.is_char_boundary(end) {
                    end -= 1
                }
                text.truncate(end);
            }
            self.surface.nodes.push(Primitive::Text {
                rect: r,
                text,
                color: c.into(),
                // The UI sans reads small beside the mono face at the same size.
                size: if self.soft {
                    size + SOFT_TEXT_STEP
                } else {
                    size
                },
                bold,
                mono: !self.soft,
            });
        }
    }
    /// Text set in a [`TextFace`] where the UI sans draws it; the mono
    /// face of classic themes keeps the plain weight.
    fn faced_text(&mut self, r: R, text: impl Into<String>, c: &str, size: u16, face: TextFace) {
        let node = self.surface.nodes.len();
        self.text(
            r,
            text,
            c,
            size,
            face.resolved_weight(false) >= TextFace::SEMIBOLD,
        );
        if self.soft && self.surface.nodes.len() > node {
            self.surface.face(face);
        }
    }
    fn centered_text(&mut self, r: R, text: impl Into<String>, color: &str, size: u16, bold: bool) {
        let node = self.surface.nodes.len();
        self.text(r, text, color, size, bold);
        if self.surface.nodes.len() > node {
            self.surface.centered_text.push(node as u16);
        }
    }
    fn border(&mut self, r: R, c: &str) {
        if r.width < 2 || r.height < 2 {
            return;
        }
        self.fill(R::new(r.x, r.y, r.width, 1), c);
        self.fill(R::new(r.x, r.y + r.height - 1, r.width, 1), c);
        self.fill(R::new(r.x, r.y, 1, r.height), c);
        self.fill(R::new(r.x + r.width - 1, r.y, 1, r.height), c)
    }
    fn hit(&mut self, r: R, action: impl Into<String>) {
        if let Some(r) = self.clip(r) {
            self.surface.hits.push(HitRegion {
                rect: r,
                action: action.into(),
            })
        }
    }
    fn button(
        &mut self,
        r: R,
        text: &str,
        action: impl Into<String>,
        t: &Appearance,
        selected: bool,
    ) {
        let action = action.into();
        let tint = if self.soft && t.is_playtronics() && !selected {
            match action.as_str() {
                "view:apps" => t.portfolio(0),
                "audio:toggle" | "terminal:new" => t.portfolio(1),
                "theme:next" => t.portfolio(3),
                _ => None,
            }
        } else {
            None
        };
        if let Some(color) = tint {
            self.rounded(
                r,
                &Appearance::blend(&t.bg, &color.heading, 0.12),
                Some(&color.guide),
                r.height / 2,
            );
        } else if self.soft {
            self.rounded(
                r,
                if selected { &t.selection } else { &t.raised },
                Some(if selected { &t.accent } else { &t.border }),
                r.height / 2,
            );
        } else {
            self.fill(r, if selected { &t.selection } else { &t.panel });
            self.border(r, if selected { &t.accent } else { &t.border });
        }
        self.centered_text(
            R::new(
                r.x + 2,
                r.y + 2,
                r.width.saturating_sub(4),
                r.height.saturating_sub(4),
            ),
            text,
            tint.map_or(if selected { &t.accent } else { &t.fg }, |c| &c.heading),
            match text {
                "−" | "+" if self.soft => 14,
                "−" | "+" => 20,
                _ => 12,
            },
            false,
        );
        self.hit(r, action)
    }
    /// The one main action in a panel: filled with ink when the theme is soft.
    fn primary(&mut self, r: R, text: &str, action: impl Into<String>, t: &Appearance) {
        if !self.soft {
            return self.button(r, text, action, t, false);
        }
        self.rounded(r, &t.fg, None, r.height / 2);
        self.centered_text(
            R::new(
                r.x + 2,
                r.y + 2,
                r.width.saturating_sub(4),
                r.height.saturating_sub(4),
            ),
            text,
            &t.bg,
            11,
            false,
        );
        self.hit(r, action)
    }
    fn tab(
        &mut self,
        r: R,
        text: &str,
        action: impl Into<String>,
        t: &Appearance,
        selected: bool,
        close: Option<usize>,
    ) {
        let reserved = if close.is_some() { 22 } else { 0 };
        self.hit(r, action);
        // The active tab interrupts the shared baseline with a square, open-bottom
        // outline. All labels share the same centered text box and neutral ink.
        let ink = t.tab_color();
        if self.soft {
            let pill = R::new(
                r.x + 2,
                r.y + 3,
                r.width.saturating_sub(4),
                r.height.saturating_sub(6),
            );
            let radius = pill.height / 2;
            if selected {
                self.rounded(pill, &t.raised, Some(&t.border), radius);
            }
            // Keep a long label clear of the pill's rounded ends.
            self.centered_text(
                R::new(
                    pill.x + radius,
                    pill.y,
                    pill.width.saturating_sub(2 * radius + reserved),
                    pill.height,
                ),
                text,
                if !selected {
                    &t.muted
                } else if t.is_playtronics() {
                    &t.accent
                } else {
                    &t.fg
                },
                12,
                selected,
            );
        } else {
            if selected {
                self.fill(r, &t.bg);
                self.fill(R::new(r.x, r.y, r.width, 1), &ink);
                self.fill(R::new(r.x, r.y, 1, r.height), &ink);
                self.fill(R::new(r.x + r.width - 1, r.y, 1, r.height), &ink);
            }
            let inset = 2;
            self.centered_text(
                R::new(
                    r.x + 12,
                    r.y + inset,
                    r.width.saturating_sub(24 + reserved),
                    r.height.saturating_sub(4),
                ),
                text,
                &ink,
                12,
                false,
            );
        }
        if let Some(id) = close {
            let button = R::new(r.x + r.width - 29, r.y, 24, r.height);
            self.centered_text(button, "×", &t.muted, 14, false);
            self.hit(button, format!("terminate-terminal:{id}"));
        }
    }
    fn grid(&mut self, r: R, c: &str) {
        for x in (r.x..r.x + r.width).step_by(24) {
            self.fill(R::new(x, r.y, 1, r.height), c)
        }
        for y in (r.y..r.y + r.height).step_by(24) {
            self.fill(R::new(r.x, y, r.width, 1), c)
        }
    }
}
// Fit the complete desktop, then clip windows in source coordinates before
// projecting; partly offscreen windows must not spill into labels or borders.
fn desktop_bounds(area: R, size: [u32; 2]) -> Option<R> {
    if area.width < 2 || area.height < 2 || size.contains(&0) {
        return None;
    }
    let scale = (f64::from(area.width) / f64::from(size[0]))
        .min(f64::from(area.height) / f64::from(size[1]));
    let width = (f64::from(size[0]) * scale).round().max(1.) as u16;
    let height = (f64::from(size[1]) * scale).round().max(1.) as u16;
    Some(R::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    ))
}
fn map_window(desktop: R, size: [u32; 2], window: &crate::project::WindowLayout) -> Option<R> {
    if size.contains(&0) || window.width <= 0 || window.height <= 0 {
        return None;
    }
    let x = i64::from(window.x).clamp(0, i64::from(size[0]));
    let y = i64::from(window.y).clamp(0, i64::from(size[1]));
    let right = (i64::from(window.x) + i64::from(window.width)).clamp(0, i64::from(size[0]));
    let bottom = (i64::from(window.y) + i64::from(window.height)).clamp(0, i64::from(size[1]));
    if right <= x || bottom <= y {
        return None;
    }
    let px =
        |value: i64| (value as f64 * f64::from(desktop.width) / f64::from(size[0])).round() as u16;
    let py =
        |value: i64| (value as f64 * f64::from(desktop.height) / f64::from(size[1])).round() as u16;
    Some(R::new(
        desktop.x + px(x),
        desktop.y + py(y),
        (px(right) - px(x)).max(1),
        (py(bottom) - py(y)).max(1),
    ))
}
fn desktop_map(p: &mut Pen, area: R, map: Option<DesktopMap<'_>>, t: &Appearance) {
    let size = map.map_or([16, 9], |m| m.size);
    let Some(bounds) = desktop_bounds(area, size) else {
        return;
    };
    p.grid(bounds, &t.grid);
    p.border(bounds, &t.border);
    let Some(map) = map else {
        return;
    };
    // Draw the selected window last so its outline remains visible in overlaps.
    for selected in [false, true] {
        for (index, window) in map.windows.iter().enumerate() {
            let active = map.selected == Some(index);
            if active != selected {
                continue;
            }
            if let Some(rect) = map_window(bounds, size, window) {
                p.fill(rect, if active { &t.selection } else { &t.panel });
                p.border(rect, if active { &t.accent } else { &t.muted });
                if rect.width > 6 && rect.height > 8 {
                    p.fill(
                        R::new(rect.x + 2, rect.y + 3, rect.width - 4, 1),
                        if active { &t.accent } else { &t.border },
                    );
                }
            }
        }
    }
}
/// How a sidebar detail line is tinted, shared by both presentations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Muted,
    Accent,
    Warning,
}
/// The second line of a project row: host plus what its agents are doing.
pub fn project_detail(project: &ProjectTab<'_>, fits: impl Fn(&str) -> bool) -> (String, Tone) {
    if let Some(worker) = project.worker {
        let full = format!("Worker {worker}");
        return (
            if fits(&full) { full } else { worker.into() },
            if worker.starts_with("failed") || worker.starts_with("abandoned") {
                Tone::Warning
            } else {
                Tone::Accent
            },
        );
    }
    if project.id.starts_with("orchestrator:") {
        return (project.host.into(), Tone::Accent);
    }
    if project.portfolio_locked {
        // A surviving lock says nothing about job status or terminal health.
        let full = format!("{} · Locked", project.host);
        return (
            if project.host != "local" && fits(&full) {
                full
            } else {
                "Locked".into()
            },
            Tone::Muted,
        );
    }
    let working = project.working > 0;
    let text = if project.failed > 0 {
        format!(
            "{} · {} agent error{}",
            project.host,
            project.failed,
            if project.failed == 1 { "" } else { "s" }
        )
    } else if working && project.waiting > 0 {
        format!("{} working · {} waiting", project.working, project.waiting)
    } else if working {
        format!("{} · {} working", project.host, project.working)
    } else if project.questions > 0 {
        format!("{} · question pending", project.host)
    } else if project.waiting > 0 {
        format!("{} · approval requested", project.host)
    } else if project.background > 0 {
        format!("{} · running in background", project.host)
    } else if project.running > 0 {
        format!(
            "{} · {} agent{}",
            project.host,
            project.running,
            if project.running == 1 { "" } else { "s" }
        )
    } else {
        project.host.into()
    };
    let tone = if project.waiting > 0 {
        Tone::Warning
    } else if working {
        Tone::Accent
    } else {
        Tone::Muted
    };
    (text, tone)
}
/// The warning mark a project row shows, if any: `!` for errors and
/// approvals, `?` for a pending question.
pub fn project_mark(project: &ProjectTab<'_>) -> Option<&'static str> {
    if project.failed > 0 {
        Some("!")
    } else if project.waiting > 0 {
        Some(if project.questions > 0 { "?" } else { "!" })
    } else {
        None
    }
}
pub fn project_indicator<'a>(
    project: &ProjectTab<'_>,
    t: &'a Appearance,
) -> Option<(&'static str, &'a str)> {
    let mark = project_mark(project)?;
    let ink = if project.failed > 0 && t.is_playtronics() {
        &t.error
    } else {
        &t.warning
    };
    Some((mark, ink))
}
/// The guide beside a soft portfolio's projects, under its folder.
const GUIDE_X: u16 = 24;
/// How far a soft portfolio's projects sit in from loose ones.
const MEMBER_INDENT: u16 = 18;

/// Where a soft portfolio's folder mark starts, so its guide (`GUIDE_X`)
/// falls from the folder's middle.
const FOLDER_X: u16 = 16;

/// A folder in one-pixel line art centred on `mid`: closed, its tab over a
/// body; open, the body's back with a front flap leaning right, ink lines
/// on the sidebar's ground. Whole pixels keep it crisp at every font size.
fn folder(p: &mut Pen, x: u16, mid: u16, open: bool, ground: &str, line: &str) {
    p.rounded(R::new(x, mid - 7, 8, 4), ground, Some(line), 1);
    if !open {
        p.rounded(R::new(x, mid - 5, 17, 12), ground, Some(line), 3);
        return;
    }
    p.rounded(R::new(x, mid - 5, 16, 12), ground, Some(line), 3);
    // The flap spans eight rows and leans one pixel for every two.
    for k in 0..8u16 {
        let lean = 3 - (3 * k + 3) / 7;
        let row = mid - 1 + k;
        let left = x + lean;
        if k == 0 || k == 7 {
            p.fill(R::new(left, row, 16, 1), line);
        } else {
            p.fill(R::new(left + 1, row, 14, 1), ground);
            p.fill(R::new(left, row, 1, 1), line);
            p.fill(R::new(left + 15, row, 1, 1), line);
        }
    }
}

/// A soft portfolio heading, drawn as a folder in a tree: a folder mark
/// shown open or closed with the portfolio, the name at project size with
/// its count muted, and at the right either how many projects need the user
/// or the details menu. The folder opens and closes it, the guide its
/// projects hang from starts under the folder.
#[allow(clippy::too_many_arguments)]
fn folder_heading(
    p: &mut Pen,
    t: &Appearance,
    ground: &str,
    project: &ProjectTab<'_>,
    y: u16,
    height: u16,
    right: u16,
    drop_target: bool,
) {
    let mid = y + height / 2;
    let collapsed = project.name.starts_with('▸');
    let accent = t.portfolio(project.portfolio_index);
    let heading = accent.map_or(&t.fg, |c| &c.heading);
    let line = Appearance::blend(ground, heading, if accent.is_some() { 0.84 } else { 0.55 });
    folder(p, FOLDER_X, mid, !collapsed, ground, &line);
    if !collapsed {
        p.fill(
            R::new(GUIDE_X, mid + 10, 1, (y + height).saturating_sub(mid + 10)),
            accent.map_or(&t.border, |c| &c.guide),
        );
    }
    let name = project
        .name
        .strip_prefix("▸ ")
        .or_else(|| project.name.strip_prefix("▾ "))
        .unwrap_or(project.name);
    let (label, count) = name
        .rsplit_once(" (")
        .map_or((name, String::new()), |(label, count)| {
            (label, count.replacen(')', "", 1))
        });
    let pill = if drop_target {
        Some(("Drop here".to_string(), &t.accent))
    } else if project.failed > 0 {
        Some((format!("{} needs you", project.failed), &t.warning))
    } else {
        None
    };
    let pill_width = pill.as_ref().map_or(22, |(text, _)| {
        sans_width(text, SOFT_DETAIL - 1, false).ceil() as u16 + 14
    });
    let title = R::new(42, mid - 9, right.saturating_sub(42 + pill_width + 8), 18);
    p.text(title, label, heading, SOFT_NAME, true);
    let x = sans_width(label, SOFT_NAME, true).ceil() as u16 + 7;
    if x < title.width {
        p.faced_text(
            R::new(title.x + x, title.y, title.width - x, title.height),
            count,
            &t.muted,
            SOFT_NAME,
            TextFace::tabular(),
        );
    }
    match pill {
        Some((text, ink)) => {
            let r = R::new(
                right.saturating_sub(pill_width + 4),
                mid - 8,
                pill_width,
                17,
            );
            p.rounded(r, &t.raised, Some(&t.border), 8);
            p.text(
                R::new(r.x + 7, r.y + 1, r.width - 7, 15),
                text,
                ink,
                SOFT_DETAIL - 1,
                false,
            );
        }
        None => {
            for dot in 0..3 {
                p.fill(
                    R::new(right.saturating_sub(19) + dot * 5, mid, 2, 2),
                    &t.muted,
                );
            }
        }
    }
}

/// Whether row `n` is a project inside an open portfolio.
fn in_portfolio(m: &Model<'_>, n: usize) -> bool {
    m.projects[..n]
        .iter()
        .rev()
        .find(|p| p.id.starts_with("category:") || p.id.starts_with("category-end:"))
        .is_some_and(|p| p.id.starts_with("category:"))
}

// 960 ticks span whole cycles of the rings, braille frames and colour waves.
// Rates in steps of 1/64 tick let every project loop seamlessly at rollover.
const ACTIVITY_PERIOD: u16 = crate::appearance::WAVE_TICKS * 5;
pub const ACTIVITY_TICKS: u16 = ACTIVITY_PERIOD * 64;

/// Keep each project's timing independent of sorting and scrolling.
pub fn project_phase(id: &str, tick: u16, reduced: bool) -> f64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    if reduced {
        return 0.;
    }
    let mut hash = DefaultHasher::new();
    id.hash(&mut hash);
    let seed = hash.finish();
    let offset = (seed % u64::from(ACTIVITY_TICKS)) as f64 / 64.;
    let rate = (57 + (seed >> 32) % 15) as f64 / 64.;
    (offset + f64::from(tick) * rate) % f64::from(ACTIVITY_PERIOD)
}

/// Strength of the activity wave over letter `index` of a working project's
/// name, so names in both presentations shimmer the same way.
pub fn name_wave(index: usize, length: usize, phase: u16, reduced: bool) -> f64 {
    if reduced {
        return 0.65;
    }
    let phase = f64::from((phase / 2) % 48) / 48.;
    let center =
        (1. - (phase * std::f64::consts::TAU).cos()) * 0.5 * length.saturating_sub(1) as f64;
    let distance = ((index as f64 - center).abs() / 6.).min(1.);
    0.12 + 0.88 * ((distance * std::f64::consts::PI).cos() + 1.) * 0.5
}
/// How the header tints the Git summary: warnings for conflicts or an
/// operation in progress, the accent for a clean repository.
pub fn git_tone(git: Option<&crate::git::Status>) -> Tone {
    if git.is_some_and(|g| g.conflicts > 0 || !g.operation.is_empty()) {
        Tone::Warning
    } else if git.is_some_and(|g| g.kind == "repo") {
        Tone::Accent
    } else {
        Tone::Muted
    }
}
/// A tab's label with its agent status mark.
pub fn tab_label(name: &str, status: Option<&str>) -> String {
    match status {
        Some("needs_input" | "waiting_for_approval" | "needs_approval" | "needs_permission") => {
            format!("{name} ?")
        }
        Some("stopped" | "disconnected") => format!("{name} ×"),
        Some(_) => format!("{name} ▪"),
        None => name.to_owned(),
    }
}
/// The terminal frame's title line.
pub fn frame_title(agent_name: &str, agent_state: &str, host: &str) -> String {
    if agent_state == "stopped" {
        "Terminal exited · right-click its tab to reopen a shell".into()
    } else if agent_name.is_empty() {
        format!("Project terminals / {host}")
    } else {
        format!("{agent_name} · {agent_state} / {host}")
    }
}
pub fn project_rows(height: u16) -> usize {
    usize::from(height.saturating_sub(198) / 34).max(1)
}
/// A 12 px ring with a 2 px stroke and one open quarter that turns, the
/// soft themes' activity spinner. `turn` is the rotation, 0 to 1. Edge
/// pixels take part coverage over `ground`, so the ring stays round.
fn spinner(p: &mut Pen, at: [u16; 2], ink: &str, ground: &str, turn: f64) {
    const SIZE: u16 = 12;
    const SAMPLES: u16 = 4;
    let (outer, inner) = (6., 4.);
    let gap = turn * std::f64::consts::TAU;
    for py in 0..SIZE {
        for px in 0..SIZE {
            let mut hits = 0;
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let x = f64::from(px) + (f64::from(sx) + 0.5) / f64::from(SAMPLES) - 6.;
                    let y = f64::from(py) + (f64::from(sy) + 0.5) / f64::from(SAMPLES) - 6.;
                    let r = x.hypot(y);
                    if r > outer || r < inner {
                        continue;
                    }
                    // The open quarter sits right of centre before turning.
                    let a = (y.atan2(x) - gap).rem_euclid(std::f64::consts::TAU);
                    if a < std::f64::consts::FRAC_PI_4 || a > 7. * std::f64::consts::FRAC_PI_4 {
                        continue;
                    }
                    hits += 1;
                }
            }
            if hits > 0 {
                let coverage = f64::from(hits) / f64::from(SAMPLES * SAMPLES);
                p.fill(
                    R::new(at[0] + px, at[1] + py, 1, 1),
                    &Appearance::blend(ground, ink, coverage),
                );
            }
        }
    }
}
fn activity_icon(
    p: &mut Pen,
    position: [u16; 2],
    t: &Appearance,
    phase: u16,
    reduced_motion: bool,
    attention: bool,
    working: bool,
) {
    let [x, y] = position;
    // A comet orbit: twelve fixed points on an 18 px ring. A bright head
    // travels continuously and the tail fades by angular distance, so the
    // motion reads smoothly even though every point stays on whole pixels.
    const POINTS: usize = 12;
    let head = if reduced_motion {
        0.
    } else {
        f64::from(phase % 48) / 48. * POINTS as f64
    };
    let tint = |strength: f64| {
        if attention {
            t.attention_color(&t.border, strength)
        } else {
            t.activity_color(&t.border, strength * if working { 1. } else { 0.55 })
        }
    };
    for i in 0..POINTS {
        let angle = i as f64 / POINTS as f64 * std::f64::consts::TAU - std::f64::consts::FRAC_PI_2;
        let dx = (8. + 7. * angle.cos()).round() as u16;
        let dy = (8. + 7. * angle.sin()).round() as u16;
        // How far this point trails the head, in points (0 = at the head).
        let behind = (head - i as f64).rem_euclid(POINTS as f64);
        let strength = if behind > POINTS as f64 - 1. {
            // The point just ahead brightens as the head arrives.
            1. - (POINTS as f64 - behind)
        } else {
            (1. - behind / (POINTS as f64 * 0.7)).max(0.).powf(1.6)
        };
        p.fill(R::new(x + dx, y + dy, 2, 2), &tint(strength.max(0.08)));
    }
    // A soft centre that breathes once per orbit.
    let pulse = if reduced_motion {
        0.6
    } else {
        0.45 + 0.4 * ((f64::from(phase % 48) / 48. * std::f64::consts::TAU).sin() + 1.) * 0.5
    };
    p.fill(R::new(x + 7, y + 7, 4, 4), &tint(pulse));
    let ink = if attention { &t.warning } else { &t.accent };
    p.fill(
        R::new(x + 8, y + 8, 2, 2),
        &if attention {
            t.attention_color(ink, 0.9)
        } else {
            t.activity_color(ink, 0.9)
        },
    );
}
fn move_surface(surface: &mut Surface, x: u16, width: u16) {
    surface.width = width;
    for node in &mut surface.nodes {
        let r = match node {
            Primitive::Text { rect, .. }
            | Primitive::Fill { rect, .. }
            | Primitive::Border { rect, .. } => rect,
            _ => continue,
        };
        r.x += x;
    }
    for hit in &mut surface.hits {
        hit.rect.x += x;
    }
}
/// The window's outer corners in soft themes, as STAR/MESSAGES rounds its
/// frame: the curve shows the host terminal's own background.
const WINDOW_RADIUS: u16 = 12;
pub fn surfaces(l: Layout, t: &Appearance, m: &Model<'_>) -> (Surface, Surface) {
    let (mut chrome, foreground) = square_surfaces(l, t, m);
    if t.soft {
        round_window(&mut chrome, &t.term_bg, WINDOW_RADIUS, l.window_header);
    }
    (chrome, foreground)
}
/// The colour a surface's fills leave at a pixel, ignoring their radii.
fn fill_color_at(surface: &Surface, x: u16, y: u16) -> String {
    surface
        .nodes
        .iter()
        .rev()
        .find_map(|n| match n {
            Primitive::Fill { rect, color, .. }
                if x >= rect.x
                    && y >= rect.y
                    && x < rect.x + rect.width
                    && y < rect.y + rect.height =>
            {
                Some(color.clone())
            }
            _ => None,
        })
        .unwrap_or_else(|| surface.background.clone())
}
/// Round exposed corners over `outside`, keeping the join with a header flush,
/// blending the edge pixels so the curve stays smooth.
fn round_window(surface: &mut Surface, outside: &str, radius: u16, header: bool) {
    let (w, h) = (surface.width, surface.height);
    if radius == 0 || w < 2 * radius || h < 2 * radius {
        return;
    }
    const SAMPLES: u16 = 4;
    let r = f64::from(radius);
    let mut caps = Vec::new();
    for (cx, cy, left, top) in [
        (0, 0, true, true),
        (w - radius, 0, false, true),
        (w - radius, h - radius, false, false),
        (0, h - radius, true, false),
    ] {
        if top && header {
            continue;
        }
        for dy in 0..radius {
            for dx in 0..radius {
                let mut outer = 0;
                for sy in 0..SAMPLES {
                    for sx in 0..SAMPLES {
                        let fx = f64::from(dx) + (f64::from(sx) + 0.5) / f64::from(SAMPLES);
                        let fy = f64::from(dy) + (f64::from(sy) + 0.5) / f64::from(SAMPLES);
                        // Distance from the curve's centre, inside the corner.
                        let ax = if left { r - fx } else { fx };
                        let ay = if top { r - fy } else { fy };
                        if ax.hypot(ay) > r {
                            outer += 1;
                        }
                    }
                }
                if outer > 0 {
                    let (x, y) = (cx + dx, cy + dy);
                    let under = fill_color_at(surface, x, y);
                    let amount = f64::from(outer) / f64::from(SAMPLES * SAMPLES);
                    caps.push((x, y, Appearance::blend(&under, outside, amount)));
                }
            }
        }
    }
    for (x, y, color) in caps {
        surface.fill(R::new(x, y, 1, 1), &color, 0);
    }
}
/// Height of the soft sidebar's header band, the brand and sessions.
const SIDEBAR_BAND: u16 = 58;
fn square_surfaces(l: Layout, t: &Appearance, m: &Model<'_>) -> (Surface, Surface) {
    if l.width < 600 {
        return compact_surfaces(l, t, m);
    }
    let body = Layout::body(
        l.width.saturating_sub(l.sidebar.width).max(1),
        l.height,
        m.space,
        t.soft,
    );
    let (mut chrome, mut foreground) = body_surfaces(body, t, m, l.sidebar.width == 0, 0);
    move_surface(&mut chrome, l.sidebar.width, l.width);
    move_surface(&mut foreground, l.sidebar.width, l.width);
    if l.sidebar.width > 0 {
        let mut p = Pen {
            surface: chrome,
            soft: t.soft,
        };
        draw_sidebar(&mut p, l, t, m, true);
        chrome = p.surface;
    }
    let mut fg = Pen {
        surface: foreground,
        soft: t.soft,
    };
    if let Some(sessions) = m.modal.as_ref().and_then(|m| m.sessions.as_ref()) {
        draw_session_dropdown(&mut fg, l, t, sessions);
    }
    if m.git_open {
        draw_git(&mut fg, l, t, m);
    }
    if let Some(menu) = m.context_menu {
        draw_context_menu(&mut fg, l, t, menu);
    }
    (chrome, fg.surface)
}

/// Only the chrome moves. The overlay masks the terminal until its final
/// cell geometry is ready. Lay out the list once at its normal width so
/// labels and controls never reflow through the intermediate widths.
pub fn sliding_surfaces(
    l: Layout,
    t: &Appearance,
    m: &Model<'_>,
    progress: f64,
    preferred: Option<u16>,
) -> (Surface, Surface) {
    let expanded = Layout::sized(l.width, l.height, m.space, t.soft, preferred);
    let width = expanded.sidebar.width;
    let visible = (f64::from(width) * progress).round() as u16;
    let body = Layout::body(l.width - visible, l.height, m.space, t.soft);
    let inset = (28. * (1. - progress)).round() as u16;
    let (mut chrome, _) = body_surfaces(body, t, m, false, inset);
    move_surface(&mut chrome, visible, l.width);
    if t.soft {
        round_window(&mut chrome, &t.term_bg, WINDOW_RADIUS, l.window_header);
    }

    // Clip at the moving edge, then restore the viewport for the glyph.
    let mut panel = Pen::new(visible, l.height, "transparent").themed(t);
    draw_sidebar(&mut panel, expanded, t, m, false);
    panel.surface.width = l.width;
    panel.surface.hits.clear();
    let palette = t.sidebar_palette();
    let opacity = ((progress - 0.25) / 0.75).clamp(0., 1.);
    for node in &mut panel.surface.nodes {
        if let Primitive::Text { color, .. }
        | Primitive::Fill { color, .. }
        | Primitive::Border { color, .. } = node
        {
            *color = Appearance::blend(&palette.background, color, opacity);
        }
    }
    if visible > 0 {
        panel.fill(R::new(visible - 1, 0, 1, l.height), &t.border);
        panel.hit(R::new(0, 0, visible, l.height), "sidebar:sliding");
    }
    let x = (12. + (f64::from(width) - 48.) * progress).round() as u16;
    let y = if t.soft { 11 } else { 7 } + progress.round() as u16;
    sidebar_toggle(
        &mut panel,
        R::new(x, y, 32, 32),
        &palette.background,
        &t.muted,
        progress,
    );
    (chrome, panel.surface)
}

/// An 18px split-panel glyph inside a larger pointer target.
fn sidebar_toggle(p: &mut Pen, target: R, ground: &str, ink: &str, progress: f64) {
    let x = target.x + (target.width - 18) / 2;
    let y = target.y + (target.height - 15) / 2;
    p.rounded(R::new(x, y, 18, 15), ground, Some(ink), 3);
    p.fill(R::new(x + 6, y + 1, 1, 13), ink);
    if progress > 0. {
        let fill = Appearance::blend(ground, ink, progress);
        p.rounded(R::new(x + 2, y + 2, 3, 11), &fill, None, 1);
    }
    p.hit(target, "sidebar:toggle");
}

fn draw_sidebar(p: &mut Pen, l: Layout, t: &Appearance, m: &Model<'_>, show_toggle: bool) {
    let w = l.sidebar.width;
    let content_right = w.saturating_sub(20);
    let sidebar = t.sidebar_palette();
    p.fill(R::new(0, 0, w, l.height), &sidebar.background);
    p.fill(R::new(w - 1, 0, 1, l.height), &t.border);
    // Soft themes leave the design's air above the brand.
    let drop = if t.soft { 10 } else { 0 };
    let header = if t.soft {
        use starcore::theme::color::Rgb;
        let dark = Rgb::parse_hex(&sidebar.background)
            .is_ok_and(|c| c.contrast(Rgb::new(255, 255, 255)) > c.contrast(Rgb::new(0, 0, 0)));
        let header = if dark {
            Appearance::blend(&sidebar.background, "#ffffff", 0.045 * 0.75)
        } else {
            Appearance::blend(&sidebar.background, &t.fg, 0.045)
        };
        p.fill(R::new(0, 0, w - 1, SIDEBAR_BAND), &header);
        p.fill(R::new(0, SIDEBAR_BAND, w - 1, 1), &t.border);
        header
    } else {
        sidebar.background.clone()
    };
    p.hit(R::new(0, 0, w - 40, 48 + drop), "sessions:open");
    if show_toggle {
        sidebar_toggle(p, R::new(w - 40, 0, 39, 48 + drop), &header, &t.muted, 1.);
    }
    p.mark(16, 10 + drop, if t.soft { &t.accent } else { &t.fg });
    // The wordmark is SemiBold, its slash raised to sit with the capitals.
    p.faced_text(
        R::new(34, 4 + drop, w.saturating_sub(50), 21),
        if t.soft {
            "STAR/FLUX"
        } else {
            "S T A R / F L U X"
        },
        &t.fg,
        if t.soft {
            11
        } else if w >= 188 {
            10
        } else {
            8
        },
        TextFace::weight(TextFace::SEMIBOLD).with_caps(),
    );
    // Small muted labels are set Medium so they hold up beside the names.
    p.faced_text(
        R::new(16, 26 + drop, w.saturating_sub(48), 16),
        "Sessions",
        &t.muted,
        if t.soft { 8 } else { 9 },
        TextFace::weight(TextFace::MEDIUM),
    );
    p.text(
        R::new(16, 63 + drop, w.saturating_sub(60), 22),
        "Projects",
        &t.fg,
        if t.soft { 9 } else { 10 },
        t.soft,
    );
    p.faced_text(
        R::new(content_right.saturating_sub(28), 63 + drop, 28, 22),
        m.project_total.to_string(),
        &t.muted,
        if t.soft { 9 } else { 10 },
        TextFace::tabular(),
    );
    let rows = crate::categories::sidebar_capacity(
        l.height,
        m.project_offset,
        &m.projects.iter().map(|p| p.id).collect::<Vec<_>>(),
    );
    let start = m.project_offset.min(m.projects.len().saturating_sub(rows));
    for (n, project) in m.projects.iter().enumerate().skip(start).take(rows) {
        let y = crate::categories::list_top()
            + m.projects[start..n]
                .iter()
                .map(|p| crate::categories::row_height(p.id))
                .sum::<u16>();
        let r = R::new(8, y, w.saturating_sub(20), 32);
        if let Some(id) = project.id.strip_prefix("category-end:") {
            let target = m
                .project_drag
                .is_some_and(|(source, gap)| !source.starts_with("category:") && gap == Some(n));
            let gap = crate::categories::row_height(project.id);
            if target {
                p.fill(R::new(8, y, w.saturating_sub(20), 2), &t.accent);
            }
            if target && gap >= 12 {
                p.text(
                    R::new(24, y, w.saturating_sub(32), 12),
                    "Drop at end of portfolio",
                    &t.accent,
                    8,
                    false,
                );
            }
            p.hit(R::new(0, y, w, gap), format!("categories:append:{id}"));
            continue;
        }
        if let Some(id) = project.id.strip_prefix("category:") {
            let header_height = crate::categories::row_height(project.id);
            let padding = crate::categories::HEADER_PADDING
                + header_height.saturating_sub(crate::categories::HEADER_HEIGHT) / 2;
            let drop_target = m
                .project_drag
                .is_some_and(|(source, gap)| !source.starts_with("category:") && gap == Some(n));
            if m.project_hover == Some(project.id) || drop_target {
                p.highlight(R::new(0, y, content_right, header_height), &sidebar.hover);
            }
            if p.soft {
                folder_heading(
                    p,
                    t,
                    &sidebar.background,
                    project,
                    y,
                    header_height,
                    content_right,
                    drop_target,
                );
                p.hit(
                    R::new(0, y, w, header_height),
                    format!("categories:orchestrate:{id}"),
                );
                p.hit(
                    R::new(0, y, 40.min(w), header_height),
                    format!("categories:toggle:{id}"),
                );
                p.hit(
                    R::new(content_right.saturating_sub(28), y, 28, header_height),
                    format!("categories:details:{id}"),
                );
                continue;
            }
            let collapsed = project.name.starts_with('▸');
            let name = project
                .name
                .strip_prefix("▸ ")
                .or_else(|| project.name.strip_prefix("▾ "))
                .unwrap_or(project.name);
            let ink = if project.failed > 0 {
                &t.warning
            } else {
                t.portfolio(project.portfolio_index)
                    .map_or(&t.fg, |c| &c.heading)
            };
            // Native one-pixel strokes keep the disclosure crisp at every font.
            let title = R::new(44, y + padding, content_right.saturating_sub(76), 18);
            {
                let size = 11;
                let glyph = 3;
                let center = size / 2;
                let inset = (size - glyph) / 2;
                let disclosure = R::new(20, title.y + (title.height - size) / 2, size, size);
                p.border(
                    disclosure,
                    t.portfolio(project.portfolio_index)
                        .map_or(&t.muted, |c| &c.heading),
                );
                p.fill(
                    R::new(disclosure.x + inset, disclosure.y + center, glyph, 1),
                    ink,
                );
                if collapsed {
                    p.fill(
                        R::new(disclosure.x + center, disclosure.y + inset, 1, glyph),
                        ink,
                    );
                }
            }
            p.text(title, name, ink, 11, false);
            p.text(
                R::new(18, y + padding + 21, content_right.saturating_sub(18), 12),
                if drop_target {
                    "Drop project here"
                } else {
                    project.host
                },
                if drop_target { &t.accent } else { &t.muted },
                8,
                false,
            );
            p.hit(
                R::new(0, y, w, header_height),
                format!("categories:orchestrate:{id}"),
            );
            p.hit(
                R::new(0, y, 40.min(w), header_height),
                format!("categories:toggle:{id}"),
            );
            for dot in 0..3 {
                p.fill(
                    R::new(
                        content_right.saturating_sub(19) + dot * 5,
                        title.y + 8,
                        2,
                        2,
                    ),
                    &t.muted,
                );
            }
            p.hit(
                R::new(content_right.saturating_sub(24), y + padding, 24, 20),
                format!("categories:details:{id}"),
            );
            continue;
        }
        let selected = project.id == m.project;
        let row = crate::categories::row_height(project.id);
        // A portfolio's projects sit indented beside its guide, as in a tree.
        let planner = project.id.starts_with("orchestrator:");
        let indent = if (p.soft && in_portfolio(m, n)) || planner {
            let guide = t
                .portfolio(project.portfolio_index)
                .map_or(&t.border, |c| &c.guide);
            p.fill(R::new(GUIDE_X, y, 1, row), guide);
            MEMBER_INDENT
        } else {
            0
        };
        let band = R::new(indent, y, content_right.saturating_sub(indent), row);
        // Soft rows are taller: centre the two lines in them.
        let top = y + (row - 34) / 2;
        if m.project_hover == Some(project.id) {
            p.highlight(band, &sidebar.hover);
        }
        if m.project_drag.is_some_and(|(id, _)| id == project.id) {
            p.border(r, &t.border);
        }
        if selected && p.soft {
            // Soft themes mark the selection with a short accent bar alone,
            // leaving the row on the sidebar's own ground.
            p.rounded(
                R::new(band.x + 14, y + 10, 3, row.saturating_sub(20)),
                &t.accent,
                None,
                1,
            );
        } else if selected {
            p.highlight(band, &sidebar.selection);
            p.fill(R::new(r.x, r.y, 2, r.height), &t.accent);
        }
        let working = project.working > 0;
        let background = !working && project.background > 0;
        let time = project_phase(project.id, m.wave_phase, m.reduced_motion);
        let phase = time as u16;
        let crest = working
            .then(|| t.working_crest(project.portfolio_index, phase, m.reduced_motion))
            .flatten();
        let name_color = |base: &str, strength| t.working_color(base, crest.as_deref(), strength);
        // Leave the activity mark its own column: before the name when soft.
        let label = R::new(
            44 + indent,
            if p.soft { top + 3 } else { top + 2 },
            content_right.saturating_sub(
                if (working || background) && !p.soft {
                    76
                } else {
                    64
                } + indent,
            ),
            19,
        );
        let icon_x = if p.soft {
            18 + indent
        } else {
            content_right.saturating_sub(28)
        };
        if let Some((mark, color)) = project_indicator(project, t) {
            let r = R::new(
                if p.soft {
                    20 + indent
                } else {
                    w.saturating_sub(33)
                },
                top + 5,
                14,
                14,
            );
            p.text(
                R::new(r.x + 3, r.y.saturating_sub(2), 10, 19),
                mark,
                color,
                15,
                true,
            );
        } else if p.soft && (working || background) {
            // The design's spinner: accent while working; muted, dimmer and
            // at half speed in the background. 24 ticks of 40 ms a turn.
            let ground = &sidebar.background;
            let (ink, ticks) = if working {
                (crest.clone().unwrap_or_else(|| t.accent.clone()), 24.)
            } else {
                (Appearance::blend(ground, &t.muted, 0.8), 48.)
            };
            let turn = time / ticks;
            spinner(p, [icon_x + 3, top + 10], &ink, ground, turn);
        } else if working {
            activity_icon(
                p,
                [icon_x, top + 7],
                t,
                phase % 48,
                m.reduced_motion,
                project.waiting > 0,
                working,
            );
        } else if background {
            // Dimmer and at half speed, so it reads apart from work.
            activity_icon(
                p,
                [icon_x, top + 7],
                t,
                (phase / 2) % 48,
                m.reduced_motion,
                false,
                false,
            );
        }
        let base = if working || (selected && (!p.soft || t.is_playtronics())) {
            &t.accent
        } else {
            &t.fg
        };
        let face = name_face();
        // Soft names are shaped whole, with the font's own kerning and
        // fractional advances; only a working name, whose letters each take
        // the wave's colour, is set letter by letter.
        if project.name.is_ascii() && (!p.soft || project.working > 0) {
            // Fixed mono positions keep names still as the activity wave passes.
            // A broad crest travels back and forth across the actual name;
            // short names no longer spend most of a cycle outside the wave.
            let bold = selected || working || p.soft;
            let size = if p.soft { SOFT_NAME } else { 11 };
            for (i, c) in project.name.char_indices() {
                // Sans labels advance by the font's own widths.
                let (offset, advance) = if p.soft {
                    let width = |s: &str| face_width(s, size, face).ceil() as u16;
                    (
                        width(&project.name[..i]),
                        width(c.encode_utf8(&mut [0; 4])) + 2,
                    )
                } else {
                    ((i as f64 * 6.6).round() as u16, 9)
                };
                if offset >= label.width {
                    break;
                }
                let strength = if project.working > 0 {
                    name_wave(i, project.name.len(), phase, m.reduced_motion)
                } else {
                    0.
                };
                let color = name_color(base, strength);
                let r = R::new(
                    label.x + offset,
                    label.y,
                    advance.min(label.width - offset),
                    label.height,
                );
                if p.soft {
                    p.faced_text(r, c.to_string(), &color, size, face);
                } else {
                    p.text(r, c.to_string(), &color, size, bold);
                }
            }
        } else {
            let strength = if project.working > 0 {
                if m.reduced_motion {
                    0.65
                } else {
                    ((f64::from(phase / 2) / 48. * std::f64::consts::TAU).sin() + 1.) * 0.5
                }
            } else {
                0.
            };
            if p.soft {
                p.faced_text(
                    label,
                    project.name,
                    &name_color(base, strength),
                    SOFT_NAME,
                    face,
                );
            } else {
                p.text(
                    label,
                    project.name,
                    &name_color(base, strength),
                    11,
                    selected || working,
                );
            }
        }
        let room = content_right.saturating_sub(44 + indent);
        let face = TextFace::weight(TextFace::MEDIUM).with_tabular();
        let (detail, tone) = project_detail(project, |text| {
            if p.soft {
                face_width(text, SOFT_DETAIL, face) <= f32::from(room)
            } else {
                unicode_width::UnicodeWidthStr::width(text) * 5 <= usize::from(room)
            }
        });
        p.faced_text(
            R::new(
                44 + indent,
                if p.soft { top + 24 } else { top + 21 },
                room,
                if p.soft { 15 } else { 13 },
            ),
            detail,
            match tone {
                Tone::Warning => &t.warning,
                Tone::Accent => &t.accent,
                Tone::Muted => &t.muted,
            },
            if p.soft { SOFT_DETAIL } else { 8 },
            face,
        );
        // The entire row is the selection target, including its padding and
        // activity mark. More specific controls are layered after this target.
        p.hit(
            R::new(0, y, w, row),
            crate::categories::row_action(project.id),
        );
    }
    if let Some((_, Some(gap))) = m.project_drag
        && gap >= start
        && gap <= start + rows
    {
        if gap == m.projects.len() {
            p.text(
                R::new(
                    16,
                    126 + m.projects[start..gap]
                        .iter()
                        .map(|p| crate::categories::row_height(p.id))
                        .sum::<u16>(),
                    w.saturating_sub(32),
                    18,
                ),
                "Drop at end",
                &t.accent,
                9,
                false,
            );
        }
        p.fill(
            R::new(
                12,
                crate::categories::list_top()
                    + m.projects[start..gap]
                        .iter()
                        .map(|p| crate::categories::row_height(p.id))
                        .sum::<u16>(),
                w.saturating_sub(28),
                2,
            ),
            &t.accent,
        );
    }
    if m.projects.len() > rows {
        let top = crate::categories::list_top();
        let track = l.height.saturating_sub(top + 76);
        let ids = m.projects.iter().map(|p| p.id).collect::<Vec<_>>();
        let max = crate::categories::sidebar_max_offset(l.height, &ids).max(1);
        let thumb =
            ((usize::from(track) * (ids.len() - max) / ids.len()).max(18) as u16).min(track);
        let offset = (usize::from(track - thumb) * start.min(max) / max) as u16;
        // Leave six pixels at the edge for the independent sidebar divider.
        p.hit(R::new(w - 16, top, 10, track), "projects:track");
        p.hit(R::new(w - 16, top + offset, 10, thumb), "projects:thumb");
        if t.soft {
            // A quiet rounded thumb with no track.
            p.rounded(
                R::new(
                    w.saturating_sub(11),
                    crate::categories::list_top() + offset,
                    4,
                    thumb,
                ),
                &t.border,
                None,
                2,
            );
        } else {
            p.fill(
                R::new(
                    w.saturating_sub(10),
                    crate::categories::list_top(),
                    2,
                    track,
                ),
                &t.border,
            );
            p.fill(
                R::new(
                    w.saturating_sub(10),
                    crate::categories::list_top() + offset,
                    2,
                    thumb,
                ),
                &t.accent,
            );
        }
    }
    if l.height > 140 {
        p.primary(
            R::new(14, l.height - 66, w.saturating_sub(28), 30),
            "+ Add project",
            "project:new",
            t,
        );
        p.text(
            R::new(14, l.height - 28, w.saturating_sub(24), 21),
            format!(
                "{} projects · {} shown",
                m.project_total,
                m.projects
                    .iter()
                    .skip(start)
                    .take(rows)
                    .filter(|project| !project.id.starts_with("category:")
                        && !project.id.starts_with("category-end:"))
                    .count()
            ),
            &t.muted,
            8,
            false,
        );
    }
}

fn project_title(p: &mut Pen, t: &Appearance, rect: R, label: &str) {
    if !t.soft || !t.is_playtronics() {
        p.text(rect, label, &t.fg, if t.soft { 20 } else { 18 }, true);
        return;
    }
    let size = 17;
    let emphasis = TextFace::weight(TextFace::SEMIBOLD).with_caps();
    // Keep a single shaped run for long titles and names without a namespace.
    if let Some((prefix, name)) = label.rsplit_once('/')
        && !prefix.is_empty()
        && !name.is_empty()
        && label.is_ascii()
    {
        let face = name_face().with_caps();
        let left = face_width(prefix, size, face).ceil() as u16;
        let slash = face_width("/", size, face).ceil() as u16;
        let right = face_width(name, size, emphasis).ceil() as u16;
        if u32::from(left) + u32::from(slash) + u32::from(right) + 10 <= u32::from(rect.width) {
            let run = |x, width| R::new(rect.x + x, rect.y, width, rect.height);
            p.faced_text(run(0, left + 2), prefix, &t.fg, size, face);
            p.faced_text(
                run(left + 4, slash + 2),
                "/",
                t.portfolio(0).map_or(&t.muted, |c| &c.heading),
                size,
                face,
            );
            let x = left + slash + 8;
            p.faced_text(run(x, rect.width - x), name, &t.accent, size, emphasis);
            return;
        }
    }
    p.faced_text(rect, label, &t.accent, size, emphasis);
}

fn body_surfaces(
    l: Layout,
    t: &Appearance,
    m: &Model<'_>,
    show_toggle: bool,
    title_inset: u16,
) -> (Surface, Surface) {
    let space = if !m.app_view && m.space == Space::Apps {
        Space::Terminals
    } else {
        m.space
    };
    let mut p = Pen::new(l.width, l.height, &t.bg).themed(t);
    let mut fg = Pen::new(l.width, l.height, "transparent").themed(t);
    if !t.soft {
        p.grid(R::new(0, 84, l.width, l.height.saturating_sub(84)), &t.grid);
    }
    // Soft themes keep the header and toolbar on the window itself.
    let bar = if t.soft { &t.bg } else { &t.panel };
    let head = header_height(t.soft);
    p.fill(R::new(0, 0, l.width, head), bar);
    p.fill(R::new(0, head - 1, l.width, 1), &t.border);
    let theme_w = if t.soft {
        pill_width(m.theme)
    } else if l.width > 850 {
        150
    } else {
        100
    };
    let refresh_w = if l.width > 720 {
        if t.soft {
            pill_width("Refresh") + 8
        } else {
            104
        }
    } else {
        0
    };
    // Soft headers sit lower, with taller pills, to match the design.
    let (title_y, path_y, button_y, button_h) = if t.soft {
        (14, 43, 13, 34)
    } else {
        (10, 37, 10, 26)
    };
    if show_toggle {
        sidebar_toggle(&mut p, R::new(12, title_y - 3, 32, 32), bar, &t.muted, 0.);
    }
    let inset = if show_toggle { 28 } else { title_inset };
    project_title(
        &mut p,
        t,
        R::new(
            20 + inset,
            title_y,
            l.width.saturating_sub(theme_w + 205 + refresh_w + inset),
            26,
        ),
        m.project_label,
    );
    p.hit(
        R::new(
            16 + inset,
            title_y - 2,
            l.width.saturating_sub(theme_w + 185 + refresh_w + inset),
            28,
        ),
        format!("project:{}", m.project),
    );
    p.text(
        R::new(20, path_y, l.width.saturating_sub(210), 17),
        m.directory,
        &t.muted,
        11,
        false,
    );
    let edge = if t.soft { 18 } else { 14 };
    p.button(
        R::new(
            l.width.saturating_sub(theme_w + edge),
            button_y,
            theme_w,
            button_h,
        ),
        m.theme,
        "theme:next",
        t,
        false,
    );
    if m.app_view && l.width > 600 {
        let audio_x = if t.soft {
            l.width
                .saturating_sub(theme_w + edge + refresh_w + 8 + pill_width(m.audio_label))
        } else {
            l.width.saturating_sub(theme_w + 144)
        };
        let audio_w = if t.soft {
            pill_width(m.audio_label)
        } else {
            122
        };
        p.button(
            R::new(audio_x, button_y, audio_w, button_h),
            m.audio_label,
            "audio:toggle",
            t,
            m.audio_label == "Muted",
        );
    }
    if refresh_w > 0 {
        let refresh = if t.soft {
            R::new(
                l.width.saturating_sub(theme_w + edge + refresh_w),
                button_y,
                refresh_w - 8,
                button_h,
            )
        } else {
            R::new(l.width.saturating_sub(theme_w + 248), 10, 96, 26)
        };
        p.button(refresh, "Refresh", "ui:refresh", t, false);
    }
    let planning = crate::portfolio_agent::is_space(m.project);
    if planning {
        p.button(
            R::new(16, 55, 96, 24),
            preview_label(m.preview_review),
            "preview:open",
            t,
            m.preview_review,
        );
        p.button(
            R::new(120, 55, 106, 24),
            "Planner tools",
            "categories:tools",
            t,
            false,
        );
        p.text(
            R::new(236, 59, l.width.saturating_sub(252), 20),
            m.preview,
            &t.muted,
            11,
            false,
        );
    } else {
        let git_summary = m
            .git
            .map_or_else(|| "Checking Git…".into(), |g| g.summary());
        let git_ink = match git_tone(m.git) {
            Tone::Warning => &t.warning,
            Tone::Accent if t.soft => &t.success,
            Tone::Accent => &t.accent,
            Tone::Muted => &t.muted,
        };
        if t.soft {
            git_chips(&mut p, l, t, &git_summary, git_ink);
        } else {
            p.text(
                R::new(20, 59, l.width.saturating_sub(40), 20),
                git_summary,
                git_ink,
                11,
                false,
            );
        }
        p.hit(
            R::new(
                16,
                if t.soft { 62 } else { 56 },
                l.width.saturating_sub(32),
                24,
            ),
            "git:details",
        );
    }
    let toolbar = bar_height(t.soft);
    p.fill(l.frame, &t.bg);
    p.fill(R::new(l.frame.x, l.frame.y, l.frame.width, toolbar), bar);
    if t.soft {
        p.fill(
            R::new(l.frame.x, l.frame.y + toolbar - 1, l.frame.width, 1),
            &t.border,
        );
        if space != Space::Apps && l.canvas.width + 2 * CARD_PADDING < l.frame.width {
            let card = terminal_card(l.canvas);
            p.rounded(card, &t.term_bg, Some(&t.term_edge), 8);
        }
    }
    let title = match space {
        Space::Agent | Space::Terminals => frame_title(m.agent_name, m.agent_state, m.host),
        Space::Apps => format!("Virtual app desktop / {}", m.desktop_host),
    };
    if space != Space::Apps {
        p.text(
            R::new(
                l.frame.x + if t.soft { 18 } else { 12 },
                l.frame.y + if t.soft { 14 } else { 9 },
                l.frame
                    .width
                    .saturating_sub(if m.app_view { 554 } else { 438 }),
                24,
            ),
            title,
            &t.fg,
            13,
            false,
        );
    }
    if space == Space::Apps {
        let y = l.frame.y + 6;
        p.button(
            R::new(
                l.frame.x + 12,
                y,
                136.min(l.frame.width.saturating_sub(24)),
                26,
            ),
            "‹ Terminals",
            "view:terminals",
            t,
            false,
        );
        if l.frame.width >= 470 {
            let x = l.width.saturating_sub(310);
            p.button(R::new(x, y, 54, 26), "Tile", "apps:tile", t, false);
            p.button(
                R::new(x + 60, y, 82, 26),
                "Maximize",
                "apps:maximize",
                t,
                false,
            );
            p.button(R::new(x + 148, y, 62, 26), "Close", "apps:close", t, false);
            p.button(
                R::new(x + 216, y, 78, 26),
                "Reconnect",
                "apps:reconnect",
                t,
                false,
            );
        }
    }
    if t.soft && space != Space::Apps {
        soft_toolbar(&mut p, l, t, m);
    }
    if !planning && !t.soft && m.app_view && space != Space::Apps && l.frame.width >= 554 {
        p.button(
            R::new(l.width.saturating_sub(530), l.frame.y + 6, 106, 26),
            "App Space",
            "view:apps",
            t,
            false,
        );
    }
    if !t.soft && space != Space::Apps {
        let x = l.width.saturating_sub(414);
        let y = l.frame.y + 6;
        p.button(
            R::new(x, y, 34, 26),
            "−",
            "terminal:font:decrease",
            t,
            false,
        );
        p.button(
            R::new(x + 40, y, 166, 26),
            &m.terminal_font_size,
            "terminal:font:select",
            t,
            false,
        );
        p.button(
            R::new(x + 212, y, 34, 26),
            "+",
            "terminal:font:increase",
            t,
            false,
        );
    }
    if planning {
        p.text(
            R::new(
                l.tabs.x + 12,
                l.tabs.y,
                l.tabs.width.saturating_sub(24),
                l.tabs.height,
            ),
            m.project_label,
            &t.accent,
            12,
            true,
        );
    } else if space != Space::Apps {
        if !t.soft {
            let y = l.frame.y + 6;
            p.button(
                R::new(l.width.saturating_sub(160), y, 74, 26),
                "+ Tab",
                "terminal:new",
                t,
                false,
            );
            p.button(
                R::new(l.width.saturating_sub(80), y, 68, 26),
                if m.split { "Unsplit" } else { "Split" },
                "terminal:split",
                t,
                false,
            );
        }
        let tab_left = l.tabs.x;
        let mut x = tab_left + TAB_LEAD;
        let mut controls = if m.split { 110 } else { 0 };
        // Shape the marker with the label so their complete visual group is
        // centered. An independently anchored dot made the right padding uneven.
        let labels = m
            .terminals
            .iter()
            .map(|(id, name)| tab_label(name, m.terminal_status.get(id).map(String::as_str)))
            .collect::<Vec<_>>();
        let widths: Vec<_> = labels
            .iter()
            .zip(&m.terminals)
            .map(|(label, (id, _))| {
                let extra = if m.closable_terminals.contains(id) {
                    22
                } else {
                    0
                };
                (label.chars().count() as u16 * 8 + 34 + extra).clamp(90, 240)
            })
            .collect();
        let available = l.width.saturating_sub(controls + x + TAB_TAIL + 12);
        let overflow = widths.iter().map(|w| u32::from(*w)).sum::<u32>() > u32::from(available);
        if overflow {
            controls += 68;
        }
        let available = l.width.saturating_sub(controls + x + TAB_TAIL + 12);
        let selected = m
            .terminals
            .iter()
            .position(|(id, _)| *id == m.terminal)
            .unwrap_or(0);
        let mut start = 0;
        while start < selected
            && widths[start..=selected]
                .iter()
                .map(|w| u32::from(*w))
                .sum::<u32>()
                > u32::from(available)
        {
            start += 1;
        }
        // Give the baseline the same short lead and tail, with an explicit
        // gap before the fixed controls rather than filling the whole strip.
        let tabs_right = l.width.saturating_sub(controls + TAB_TAIL + 12);
        let mut tab_end = x;
        for width in widths.iter().skip(start) {
            if tab_end + width > tabs_right {
                break;
            }
            tab_end += width;
        }
        let baseline_end = (tab_end + TAB_TAIL).min(l.width.saturating_sub(controls + 12));
        // Soft tabs are pills and need no shared baseline.
        if !p.soft {
            p.fill(
                R::new(
                    tab_left,
                    l.tabs.y + l.tabs.height - 1,
                    baseline_end.saturating_sub(tab_left),
                    1,
                ),
                &t.tab_color(),
            );
        }
        for (((id, _), label), width) in m.terminals.iter().zip(&labels).zip(widths).skip(start) {
            if x + width > tabs_right {
                break;
            }
            p.tab(
                R::new(
                    x,
                    l.tabs.y
                        + l.tabs.height.saturating_sub(if p.soft {
                            SOFT_TAB_HEIGHT
                        } else {
                            TAB_HEIGHT
                        }),
                    width,
                    if p.soft { SOFT_TAB_HEIGHT } else { TAB_HEIGHT }.min(l.tabs.height),
                ),
                label,
                format!("terminal:{id}"),
                t,
                *id == m.terminal,
                m.closable_terminals.contains(id).then_some(*id),
            );
            x += width
        }
        if overflow {
            p.button(
                R::new(l.width.saturating_sub(controls), l.tabs.y + 3, 28, 27),
                "‹",
                "terminal:previous",
                t,
                false,
            );
            p.button(
                R::new(l.width.saturating_sub(controls) + 34, l.tabs.y + 3, 28, 27),
                "›",
                "terminal:next",
                t,
                false,
            );
        }
        if m.split || m.plugin_overlay {
            p.button(
                R::new(l.width.saturating_sub(110), l.tabs.y + 3, 94, 27),
                if m.plugin_overlay {
                    "Close overlay"
                } else {
                    "Hide pane"
                },
                "terminal:close-pane",
                t,
                false,
            );
        }
    }
    if space != Space::Apps && m.terminals.is_empty() {
        p.centered_text(
            R::new(
                l.canvas.x + 12,
                l.canvas.y + 30,
                l.canvas.width.saturating_sub(24),
                30,
            ),
            "No terminals open · use + Tab to start a shell",
            &t.muted,
            13,
            false,
        );
    }
    if space == Space::Apps && !m.connected {
        p.text(
            R::new(
                l.canvas.x + 24,
                l.canvas.y + 35,
                l.canvas.width.saturating_sub(48),
                45,
            ),
            "Launch an app, or reconnect to its existing desktop.",
            &t.muted,
            15,
            false,
        );
        p.text(R::new(l.canvas.x+24,l.canvas.y+88,l.canvas.width.saturating_sub(48),60),"The app host needs S T A R / F L U X and a usable graphics device.\nAgent and terminal sessions stay available.",&t.muted,12,false);
    }
    if m.app_view && space != Space::Apps && l.shelf.height > 0 {
        let card = R::new(l.shelf.x, l.shelf.y, 190.min(l.shelf.width), l.shelf.height);
        p.fill(card, &t.panel);
        p.border(card, if m.connected { &t.accent } else { &t.border });
        desktop_map(
            &mut p,
            R::new(
                card.x + 10,
                card.y + 6,
                card.width.saturating_sub(20),
                card.height.saturating_sub(46),
            ),
            m.app_desktop,
            t,
        );
        p.centered_text(
            R::new(
                card.x + 2,
                card.y + card.height.saturating_sub(36),
                card.width.saturating_sub(4),
                19,
            ),
            "Open app space >",
            &t.fg,
            12,
            false,
        );
        let count = m.app_desktop.map_or(0, |d| d.windows.len());
        p.centered_text(
            R::new(
                card.x + 2,
                card.y + card.height.saturating_sub(18),
                card.width.saturating_sub(4),
                17,
            ),
            format!(
                "{count} {} · {}",
                if count == 1 { "app" } else { "apps" },
                m.desktop_host
            ),
            &t.muted,
            10,
            false,
        );
        p.hit(card, "view:apps");
    }
    if space == Space::Apps {
        p.fill(
            R::new(
                14,
                l.height.saturating_sub(36),
                l.width.saturating_sub(28),
                1,
            ),
            &t.tab_color(),
        );
        p.button(
            R::new(
                l.width.saturating_sub(160),
                l.height.saturating_sub(66),
                146,
                30,
            ),
            "+ Launch app",
            "launch-app",
            t,
            false,
        );
        let mut x = 22;
        for app in &m.apps {
            if x + 170 > l.width.saturating_sub(174) {
                break;
            }
            p.tab(
                R::new(x, l.height.saturating_sub(62), 160, 27),
                app.name,
                app.action.clone(),
                t,
                app.selected,
                None,
            );
            x += 160;
        }
    }
    p.fill(l.footer, bar);
    // Soft themes leave the status bar unruled; classic keeps its top line.
    if !t.soft {
        p.fill(R::new(0, l.footer.y, l.width, 1), &t.border);
    }
    p.text(
        R::new(
            14,
            l.footer.y + (FOOTER_HEIGHT - 22) / 2,
            l.width
                .saturating_sub(if m.transferring { 120 } else { 190 }),
            22,
        ),
        m.status,
        &t.muted,
        11,
        false,
    );
    if m.transferring {
        p.button(
            R::new(
                l.width.saturating_sub(110),
                l.footer.y + (FOOTER_HEIGHT - 24) / 2,
                96,
                24,
            ),
            "Cancel",
            "cancel-transfer",
            t,
            false,
        );
    } else {
        p.text(
            R::new(
                l.width.saturating_sub(185),
                l.footer.y + (FOOTER_HEIGHT - 20) / 2,
                170,
                20,
            ),
            "Ctrl+Esc / release",
            &t.muted,
            11,
            false,
        );
    }
    // The session manager drops from the sidebar instead; see
    // `square_surfaces`.
    if let Some(modal) = m.modal.as_ref().filter(|m| m.sessions.is_none()) {
        draw_modal(&mut fg, l, t, modal)
    }
    (p.surface, fg.surface)
}
/// The Git summary as a row of pills, the first marked with its tone.
/// The terminal toolbar's buttons in a soft theme: label-sized pills laid
/// out from the right edge with even gaps.
fn soft_toolbar(p: &mut Pen, l: Layout, t: &Appearance, m: &Model<'_>) {
    let y = l.frame.y + 8;
    let mut right = l.width.saturating_sub(18);
    let mut buttons = vec![
        (if m.split { "Unsplit" } else { "Split" }, "terminal:split"),
        ("+ Tab", "terminal:new"),
        ("+", "terminal:font:increase"),
        (m.terminal_font_size.as_str(), "terminal:font:select"),
        ("−", "terminal:font:decrease"),
    ];
    if crate::portfolio_agent::is_space(m.project) {
        buttons.drain(..2);
    } else if m.app_view && l.frame.width >= 554 {
        buttons.push(("App Space", "view:apps"));
    }
    for (label, action) in buttons {
        let w = pill_width(label);
        if right < l.frame.x + w + 200 {
            break;
        }
        right -= w;
        p.button(R::new(right, y, w, 34), label, action, t, false);
        right -= 8;
    }
}
fn git_chips(p: &mut Pen, l: Layout, t: &Appearance, summary: &str, ink: &str) {
    let mut x = 20;
    let right = l.width.saturating_sub(20);
    for (i, part) in summary.split(" · ").enumerate() {
        let lead = if i == 0 { 16 } else { 9 };
        let w = lead + sans_width(part, 11, false).ceil() as u16 + 10;
        if x + w > right {
            break;
        }
        let r = R::new(x, 63, w, 20);
        let mut label = if i == 0 { ink } else { &t.muted };
        if t.is_playtronics() {
            label = match i {
                0 => ink,
                _ if part.ends_with(" CONFLICTS") => &t.error,
                _ if part.starts_with("0 ") || part == "+0 −0" => &t.muted,
                1 => &t.success,
                2 => &t.warning,
                3 => t.portfolio(3).map_or(&t.accent, |c| &c.heading),
                4 => t.portfolio(0).map_or(&t.accent, |c| &c.heading),
                _ => &t.muted,
            };
        }
        if t.is_playtronics() && label != t.muted {
            p.rounded(
                r,
                &Appearance::blend(&t.bg, label, 0.12),
                Some(&Appearance::blend(&t.bg, label, 0.34)),
                10,
            );
        } else {
            p.rounded(r, &t.raised, Some(&t.border), 10);
        }
        if i == 0 {
            p.rounded(R::new(x + 8, 70, 6, 6), ink, None, 3);
        }
        p.text(R::new(x + lead, 65, w - lead, 16), part, label, 11, false);
        x += w + 6;
    }
}
pub fn git_rows(height: u16) -> usize {
    usize::from(680.min(height.saturating_sub(24)).saturating_sub(282) / 26)
}
fn draw_git(p: &mut Pen, l: Layout, t: &Appearance, m: &Model<'_>) {
    if l.width < 600 || l.height < 400 {
        draw_compact_git(p, l, t, m);
        return;
    }
    let w = 1000.min(l.width.saturating_sub(24));
    let h = 680.min(l.height.saturating_sub(24));
    let r = R::new((l.width - w) / 2, (l.height - h) / 2, w, h);
    p.hit(R::new(0, 0, l.width, l.height), "git:close");
    p.shadow(R::new(r.x + 4, r.y + 5, w, h), &t.bg);
    p.boxed(r, &t.panel, &t.border);
    p.hit(r, "git:panel");
    let mut body = Pen::new(w, h, "transparent").themed(t);
    body.text(
        R::new(20, 14, w.saturating_sub(180), 28),
        "Working tree",
        &t.fg,
        18,
        true,
    );
    body.button(
        R::new(w.saturating_sub(144), 14, 90, 27),
        "Refresh",
        "git:refresh",
        t,
        false,
    );
    body.button(
        R::new(w.saturating_sub(44), 14, 26, 27),
        "x",
        "git:close",
        t,
        false,
    );
    if let Some(g) = m.git {
        if g.kind == "repo" {
            body.text(
                R::new(20, 50, w.saturating_sub(40), 23),
                format!(
                    "{}{}  ↑{} ↓{}  {}",
                    g.branch,
                    if g.unborn { " / no commits" } else { "" },
                    g.ahead,
                    g.behind,
                    g.operation
                ),
                &t.accent,
                14,
                true,
            );
            body.text(
                R::new(20, 77, w.saturating_sub(40), 19),
                format!(
                    "{}  ·  {}",
                    g.root,
                    if g.upstream.is_empty() {
                        "No upstream configured"
                    } else {
                        &g.upstream
                    }
                ),
                &t.muted,
                11,
                false,
            );
            let col = w.saturating_sub(40) / 3;
            for (i, title, value, detail, color) in [
                (
                    0,
                    "STAGED",
                    g.staged,
                    format!(
                        "+{} −{} / ready to commit",
                        g.staged_lines.additions, g.staged_lines.deletions
                    ),
                    &t.success,
                ),
                (
                    1,
                    "UNSTAGED",
                    g.unstaged,
                    format!(
                        "+{} −{} / working changes",
                        g.unstaged_lines.additions, g.unstaged_lines.deletions
                    ),
                    &t.warning,
                ),
                (
                    2,
                    "UNTRACKED",
                    g.untracked,
                    format!("{} conflicts · {} stashes", g.conflicts, g.stash),
                    if g.conflicts > 0 { &t.error } else { &t.accent },
                ),
            ] {
                let x = 20 + i * col;
                body.fill(R::new(x, 108, col.saturating_sub(10), 66), &t.bg);
                body.text(
                    R::new(x + 10, 114, col.saturating_sub(30), 17),
                    title,
                    &t.muted,
                    10,
                    true,
                );
                body.text(
                    R::new(x + 10, 133, 48, 30),
                    value.to_string(),
                    color,
                    22,
                    true,
                );
                body.text(
                    R::new(x + 59, 139, col.saturating_sub(75), 25),
                    detail,
                    &t.muted,
                    10,
                    false,
                );
            }
            body.text(
                R::new(20, 185, w.saturating_sub(40), 20),
                if g.last_commit.is_empty() {
                    "No commits yet"
                } else {
                    &g.last_commit
                },
                &t.muted,
                11,
                false,
            );
            body.fill(R::new(20, 211, w.saturating_sub(40), 1), &t.border);
            body.text(R::new(26, 217, 52, 20), "INDEX", &t.muted, 9, true);
            body.text(R::new(90, 217, 56, 20), "WORK", &t.muted, 9, true);
            body.text(
                R::new(157, 217, w.saturating_sub(180), 20),
                "CHANGED FILES",
                &t.muted,
                9,
                true,
            );
            let rows = git_rows(l.height);
            let start = m.git_scroll.min(g.files.len().saturating_sub(rows));
            for (i, file) in g.files.iter().skip(start).take(rows).enumerate() {
                let y = 242 + i as u16 * 26;
                if i % 2 == 0 {
                    body.fill(R::new(20, y, w.saturating_sub(40), 25), &t.bg);
                }
                let color = if file.conflict { &t.error } else { &t.fg };
                body.text(
                    R::new(32, y + 4, 38, 20),
                    &file.index,
                    if file.index == "." {
                        &t.muted
                    } else {
                        &t.success
                    },
                    12,
                    true,
                );
                body.text(
                    R::new(100, y + 4, 38, 20),
                    &file.worktree,
                    if file.conflict { &t.error } else { &t.warning },
                    12,
                    true,
                );
                body.text(
                    R::new(157, y + 4, w.saturating_sub(180), 20),
                    file.original
                        .as_ref()
                        .map_or_else(|| file.path.clone(), |old| format!("{old} → {}", file.path)),
                    color,
                    12,
                    false,
                );
            }
            if g.clean() {
                body.text(
                    R::new(28, 254, w.saturating_sub(56), 30),
                    "Working tree clean / all work committed",
                    &t.success,
                    14,
                    false,
                );
            }
            body.text(
                R::new(20, h.saturating_sub(31), w.saturating_sub(40), 20),
                format!(
                    "{} files · {}–{} shown{} · tracked line totals · scroll / ↑ ↓ · Esc / close",
                    g.total_files,
                    if g.files.is_empty() { 0 } else { start + 1 },
                    (start + rows).min(g.files.len()),
                    if g.truncated { " (first 1000)" } else { "" }
                ),
                &t.muted,
                10,
                false,
            );
        } else {
            body.text(
                R::new(20, 64, w.saturating_sub(40), h.saturating_sub(100)),
                if g.kind == "none" {
                    "This project directory is outside a Git repository."
                } else {
                    &g.error
                },
                &t.muted,
                13,
                false,
            );
        }
    } else {
        body.text(
            R::new(20, 64, w.saturating_sub(40), 30),
            "Reading repository state on the project host…",
            &t.muted,
            13,
            false,
        );
    }
    move_surface(&mut body.surface, r.x, l.width);
    for node in &mut body.surface.nodes {
        let rect = match node {
            Primitive::Fill { rect, .. }
            | Primitive::Text { rect, .. }
            | Primitive::Border { rect, .. } => rect,
            _ => continue,
        };
        rect.y += r.y;
    }
    for hit in &mut body.surface.hits {
        hit.rect.y += r.y;
    }
    let offset = p.surface.nodes.len() as u16;
    p.surface
        .centered_text
        .extend(body.surface.centered_text.into_iter().map(|i| i + offset));
    p.surface.nodes.extend(body.surface.nodes);
    p.surface.hits.extend(body.surface.hits);
}
fn draw_context_menu(p: &mut Pen, l: Layout, t: &Appearance, m: &ContextMenu) {
    let r = m.bounds(l.width, l.height);
    // Capture the full viewport so dismissal never clicks through into a session.
    p.hit(R::new(0, 0, l.width, l.height), "menu:dismiss");
    p.shadow(R::new(r.x + 4, r.y + 5, r.width, r.height), &t.bg);
    p.boxed(r, &t.panel, &t.border);
    p.hit(r, "menu:panel");
    p.text(
        R::new(r.x + 16, r.y + 12, r.width.saturating_sub(32), 18),
        &m.title,
        &t.fg,
        12,
        true,
    );
    p.text(
        R::new(r.x + 16, r.y + 32, r.width.saturating_sub(32), 16),
        &m.subtitle,
        &t.muted,
        10,
        false,
    );
    p.fill(
        R::new(r.x + 12, r.y + 56, r.width.saturating_sub(24), 1),
        &t.border,
    );
    let capacity = usize::from(r.height.saturating_sub(63) / 34);
    for (row_index, (i, item)) in m
        .items
        .iter()
        .enumerate()
        .skip(m.offset(capacity))
        .take(capacity)
        .enumerate()
    {
        let y = r.y + 63 + row_index as u16 * 34;
        if y + 32 > r.y + r.height {
            break;
        }
        let row = R::new(r.x + 6, y, r.width.saturating_sub(12), 32);
        if m.selected == Some(i) {
            p.marked(
                row,
                &t.selection,
                R::new(row.x, row.y + 6, 2, 20),
                &t.accent,
            );
        }
        let hint_width = (item.hint.chars().count() as u16 * 7 + 12)
            .max(44)
            .min(row.width / 2);
        p.text(
            R::new(
                row.x + 12,
                y + 7,
                row.width.saturating_sub(hint_width + 26),
                22,
            ),
            &item.label,
            if m.selected == Some(i) {
                &t.accent
            } else {
                &t.fg
            },
            12,
            false,
        );
        p.text(
            R::new(
                row.x + row.width.saturating_sub(hint_width + 10),
                y + 8,
                hint_width,
                20,
            ),
            &item.hint,
            &t.muted,
            10,
            false,
        );
        if item.action == "menu:panel" {
            p.hit(row, "menu:panel");
        } else {
            p.hit(row, format!("menu:item:{i}"));
        }
    }
}
pub fn application_rows(height: u16) -> usize {
    usize::from(height.saturating_sub(190).min(410) / 42).max(1)
}
fn draw_application_picker(
    p: &mut Pen,
    l: Layout,
    t: &Appearance,
    m: &Modal<'_>,
    apps: &ApplicationPicker<'_>,
) {
    let w = 940.min(l.width.saturating_sub(24));
    let h = 600.min(l.height.saturating_sub(20));
    let r = R::new((l.width - w) / 2, (l.height - h) / 2, w, h);
    p.boxed(r, &t.bg, if p.soft { &t.border } else { &t.accent });
    p.text(
        R::new(r.x + 20, r.y + 14, w.saturating_sub(70), 30),
        "Launch application",
        &t.fg,
        18,
        true,
    );
    p.button(
        R::new(r.x + w - 40, r.y + 11, 26, 26),
        "x",
        "modal:cancel",
        t,
        false,
    );
    let split = w >= 676;
    let left = if split {
        w * 45 / 100
    } else {
        w.saturating_sub(40)
    };
    let search = R::new(r.x + 20, r.y + 62, left, 34);
    p.boxed(
        search,
        &t.panel,
        if apps.focused { &t.accent } else { &t.border },
    );
    let text = if apps.focused {
        format!(
            "{}|{}",
            &apps.query[..apps.cursor],
            &apps.query[apps.cursor..]
        )
    } else if apps.query.is_empty() {
        "Search applications…".into()
    } else {
        apps.query.into()
    };
    p.text(
        R::new(
            search.x + 9,
            search.y + 6,
            search.width.saturating_sub(18),
            24,
        ),
        text,
        &t.fg,
        13,
        false,
    );
    p.hit(search, "modal:search");
    p.text(
        R::new(search.x, r.y + 104, left, 20),
        format!("{} / {} matches", apps.status, apps.count),
        &t.muted,
        10,
        false,
    );
    for (row, (index, name, executable)) in apps.rows.iter().enumerate() {
        let y = r.y + 132 + row as u16 * 42;
        if y + 40 > r.y + h.saturating_sub(56) {
            break;
        }
        let rect = R::new(search.x, y, left, 40);
        if *index == apps.selected {
            p.marked(
                rect,
                &t.selection,
                R::new(rect.x, rect.y + 5, 2, 30),
                &t.accent,
            );
        }
        p.text(
            R::new(rect.x + 10, rect.y + 3, left.saturating_sub(20), 21),
            *name,
            if *index == apps.selected {
                &t.accent
            } else {
                &t.fg
            },
            13,
            false,
        );
        p.text(
            R::new(rect.x + 10, rect.y + 23, left.saturating_sub(20), 16),
            *executable,
            &t.muted,
            10,
            false,
        );
        p.hit(rect, format!("modal:application:{index}"));
    }
    if apps.rows.is_empty() {
        p.text(
            R::new(search.x + 10, r.y + 143, left.saturating_sub(20), 60),
            if apps.query.is_empty() {
                "No applications loaded"
            } else {
                "No matching applications"
            },
            &t.muted,
            12,
            false,
        );
    }
    if split {
        let x = r.x + left + 42;
        let width = w.saturating_sub(left + 62);
        let capacity = usize::from(h.saturating_sub(162) / 84).max(1);
        for (row, i) in
            crate::responsive::field_range(m.fields.len(), m.selected, capacity).enumerate()
        {
            let f = &m.fields[i];
            let y = r.y + 62 + row as u16 * 84;
            p.text(
                R::new(x, y, width, 21),
                if i == 0 && apps.selection_name.is_some() {
                    "Application"
                } else {
                    f.label
                },
                &t.muted,
                11,
                false,
            );
            let field = R::new(x, y + 25, width, 34);
            p.boxed(
                field,
                &t.panel,
                if !apps.focused && i == m.selected {
                    &t.accent
                } else {
                    &t.border
                },
            );
            let text = if let Some(name) = apps.selection_name.filter(|_| i == 0) {
                name.into()
            } else if !apps.focused && i == m.selected {
                crate::responsive::edit_window(
                    f.text,
                    f.cursor,
                    usize::from(width.saturating_sub(18) / 8).max(1),
                )
            } else {
                f.text.into()
            };
            p.text(
                R::new(x + 9, y + 31, width.saturating_sub(18), 24),
                text,
                &t.fg,
                12,
                false,
            );
            p.hit(
                field,
                if i == 0 && apps.selection_name.is_some() {
                    "modal:details".into()
                } else {
                    format!("modal:field:{i}")
                },
            );
        }
        p.text(
            R::new(x, r.y + h.saturating_sub(96), width, 40),
            m.error,
            &t.error,
            11,
            false,
        );
    }
    if !m.error.is_empty() {
        p.text(
            R::new(
                r.x + 20,
                r.y + h.saturating_sub(70),
                w.saturating_sub(40),
                22,
            ),
            m.error,
            &t.error,
            11,
            false,
        );
    }
    p.button(
        R::new(r.x + 20, r.y + h.saturating_sub(43), 132, 27),
        "Custom / host…",
        "modal:details",
        t,
        false,
    );
    p.text(
        R::new(
            r.x + 164,
            r.y + h.saturating_sub(37),
            w.saturating_sub(320),
            22,
        ),
        "↑↓ / select · Enter / launch",
        &t.muted,
        10,
        false,
    );
    p.button(
        R::new(r.x + w - 120, r.y + h.saturating_sub(43), 100, 27),
        "Launch",
        "modal:accept",
        t,
        false,
    );
}
fn draw_modal(p: &mut Pen, l: Layout, t: &Appearance, m: &Modal<'_>) {
    if let Some(sessions) = &m.sessions {
        draw_sessions(p, l, t, sessions);
        return;
    }
    if let Some(apps) = &m.applications {
        draw_application_picker(p, l, t, m, apps);
        return;
    }
    let w = 640.min(l.width.saturating_sub(24));
    let h = (135 + m.fields.len() as u16 * 68).min(l.height.saturating_sub(20));
    let r = R::new((l.width - w) / 2, (l.height - h) / 2, w, h);
    p.boxed(r, &t.bg, if p.soft { &t.border } else { &t.accent });
    p.text(
        R::new(r.x + 20, r.y + 14, w.saturating_sub(70), 31),
        m.title,
        &t.fg,
        18,
        true,
    );
    p.button(
        R::new(r.x + w - 40, r.y + 11, 26, 26),
        "x",
        "modal:cancel",
        t,
        false,
    );
    if m.end_terminal {
        let left = r.x + 16;
        let width = w.saturating_sub(32);
        for (i, text) in [
            m.fields[0].label,
            "Stops all programs in this terminal across all windows.",
            "Unsaved work may be lost. Codex conversation locks will be released.",
            m.error,
        ]
        .into_iter()
        .enumerate()
        {
            p.text(
                R::new(left, r.y + 46 + 25 * i as u16, width, 23),
                text,
                if i == 3 { &t.error } else { &t.fg },
                12,
                i == 0,
            );
        }
        let y = r.y + h.saturating_sub(40);
        p.text(
            R::new(left, y, width.saturating_sub(240), 27),
            "Esc cancels · Ctrl+Enter ends terminal",
            &t.muted,
            11,
            false,
        );
        p.button(
            R::new(r.x + w.saturating_sub(238), y, 92, 28),
            "Cancel",
            "modal:cancel",
            t,
            true,
        );
        p.button(
            R::new(r.x + w.saturating_sub(138), y, 122, 28),
            "End terminal",
            "modal:end-terminal",
            t,
            false,
        );
        return;
    }
    let compact_preview = m.preview_hint.is_some() && h < 269;
    let capacity = if compact_preview {
        2
    } else {
        usize::from(h.saturating_sub(133) / 68).max(1)
    };
    let range = crate::responsive::field_range(m.fields.len(), m.selected, capacity);
    if range.len() < m.fields.len() {
        p.text(
            R::new(r.x + w.saturating_sub(112), r.y + 15, 66, 23),
            format!("{}/{}", m.selected + 1, m.fields.len()),
            &t.accent,
            12,
            true,
        );
    }
    for (row, i) in range.enumerate() {
        let f = &m.fields[i];
        let y = if compact_preview {
            r.y + 42 + row as u16 * 53
        } else {
            r.y + 57 + row as u16 * 68
        };
        p.text(
            R::new(r.x + 20, y, w.saturating_sub(40), 20),
            f.label,
            &t.muted,
            11,
            false,
        );
        let field = R::new(
            r.x + 20,
            y + if compact_preview { 21 } else { 23 },
            w.saturating_sub(40),
            if compact_preview { 30 } else { 34 },
        );
        p.boxed(
            field,
            &t.panel,
            if i == m.selected {
                &t.accent
            } else {
                &t.border
            },
        );
        let text = if i == m.selected {
            crate::responsive::edit_window(
                f.text,
                f.cursor,
                usize::from(field.width.saturating_sub(18) / 8).max(1),
            )
        } else {
            f.text.into()
        };
        p.text(
            R::new(field.x + 9, field.y + 6, field.width.saturating_sub(18), 25),
            text,
            &t.fg,
            13,
            false,
        );
        p.hit(field, format!("modal:field:{i}"));
    }
    p.text(
        R::new(r.x + 20, r.y + h - 56, w.saturating_sub(40), 23),
        m.error,
        &t.error,
        11,
        false,
    );
    if let Some(hint) = m.preview_hint {
        let y = r.y + h - 36;
        if m.error.is_empty() {
            p.text(
                R::new(r.x + 20, y - 21, w - 40, 20),
                hint,
                &t.muted,
                11,
                false,
            );
        }
        p.button(
            R::new(r.x + 20, y, 80, 27),
            "Cancel",
            "modal:cancel",
            t,
            false,
        );
        p.button(
            R::new(r.x + w - 164, y, 144, 27),
            "Launch preview",
            "preview:launch",
            t,
            true,
        );
        return;
    }
    if m.catalog_available {
        p.button(
            R::new(r.x + 20, r.y + h - 36, 152, 27),
            "Browse system apps",
            "modal:catalog",
            t,
            false,
        );
    } else {
        p.text(
            R::new(r.x + 20, r.y + h - 30, w.saturating_sub(165), 21),
            "Tab / next   Ctrl+Enter / accept",
            &t.muted,
            10,
            false,
        );
    }
    p.button(
        R::new(r.x + w - 120, r.y + h - 36, 100, 27),
        "Accept",
        "modal:accept",
        t,
        false,
    );
}

fn draw_sessions(p: &mut Pen, l: Layout, t: &Appearance, m: &SessionPicker) {
    let w = 760.min(l.width.saturating_sub(24));
    let h = 650.min(l.height.saturating_sub(24));
    let r = R::new((l.width - w) / 2, (l.height - h) / 2, w, h);
    p.boxed(r, &t.bg, if p.soft { &t.border } else { &t.accent });
    if w < 500 || h < 300 {
        draw_compact_sessions(p, l, t, m);
        return;
    }
    p.text(
        R::new(r.x + 20, r.y + 14, w.saturating_sub(90), 30),
        if m.external {
            "Import a session"
        } else {
            "Sessions"
        },
        &t.fg,
        18,
        true,
    );
    p.button(
        R::new(r.x + w - 45, r.y + 12, 26, 26),
        "x",
        "modal:cancel",
        t,
        false,
    );
    if !m.external {
        p.button(
            R::new(r.x + w - 224, r.y + 12, 166, 28),
            if m.selected_default {
                "Clear default"
            } else {
                "Make default"
            },
            "sessions:default",
            t,
            false,
        );
    }
    p.hit(
        R::new(r.x + 20, r.y + 58, w.saturating_sub(40), 34),
        "modal:field:0",
    );
    p.pad(
        R::new(r.x + 20, r.y + 58, w.saturating_sub(40), 34),
        &t.panel,
    );
    p.text(
        R::new(r.x + 30, r.y + 64, w.saturating_sub(60), 24),
        format!(
            "Search: {}",
            crate::responsive::edit_window(
                &m.query,
                m.cursor,
                usize::from(w.saturating_sub(100) / 7)
            )
        ),
        &t.fg,
        12,
        false,
    );
    let rows = usize::from(h.saturating_sub(230) / 52);
    for (position, (index, name, detail)) in m.rows.iter().enumerate().skip(m.offset).take(rows) {
        let y = r.y + 106 + (position - m.offset) as u16 * 52;
        let row = R::new(r.x + 20, y, w.saturating_sub(40), 48);
        if position == m.selected {
            p.marked(
                row,
                &t.panel,
                R::new(row.x, row.y, 2, row.height),
                &t.accent,
            );
        }
        p.hit(row, format!("sessions:row:{index}"));
        p.text(
            R::new(row.x + 12, y + 4, row.width.saturating_sub(24), 22),
            name,
            &t.fg,
            13,
            true,
        );
        p.text(
            R::new(row.x + 12, y + 27, row.width.saturating_sub(24), 16),
            detail,
            &t.muted,
            10,
            false,
        );
    }
    p.text(
        R::new(
            r.x + 20,
            r.y + h.saturating_sub(117),
            w.saturating_sub(40),
            23,
        ),
        &m.status,
        &t.muted,
        11,
        false,
    );
    let y = r.y + h.saturating_sub(82);
    p.button(
        R::new(r.x + 20, y, 94, 30),
        "New session",
        "sessions:new",
        t,
        false,
    );
    p.button(
        R::new(r.x + 122, y, 104, 30),
        if m.external {
            "Saved sessions"
        } else {
            "Import…"
        },
        if m.external {
            "sessions:open"
        } else {
            "sessions:import"
        },
        t,
        false,
    );
    if !m.external {
        p.button(
            R::new(r.x + 234, y, 68, 30),
            "Delete…",
            "sessions:delete",
            t,
            false,
        );
        p.button(
            R::new(r.x + 310, y, 72, 30),
            "Rename…",
            "sessions:rename",
            t,
            false,
        );
    }
    p.button(
        R::new(r.x + w - 110, y, 90, 30),
        if m.external { "Import" } else { "Open" },
        "sessions:choose",
        t,
        true,
    );
    p.text(
        R::new(
            r.x + 20,
            r.y + h.saturating_sub(38),
            w.saturating_sub(40),
            20,
        ),
        "↑/↓ select · Enter open · F2 rename · Delete remove · Esc close",
        &t.muted,
        10,
        false,
    );
}
/// Height of a session in the dropdown: its name over its detail.
const SESSION_ROW: u16 = 44;
/// Inner padding of the session dropdown.
const SESSION_PAD: u16 = 6;
/// Height of the dropdown's chrome around its rows when it is tallest:
/// padding, the import heading, search, the rule, two actions and the footer.
const SESSION_CHROME: u16 = 2 * SESSION_PAD + 30 + 38 + 9 + 60 + 22;

/// Where the session dropdown falls from the "Sessions" label, and where
/// its parts sit, so drawing and pointing agree.
pub struct SessionDropdown {
    pub panel: R,
    heading: Option<R>,
    search: R,
    list: R,
    actions: R,
    footer: R,
}
impl SessionDropdown {
    fn top() -> u16 {
        if soft() { 58 } else { 48 }
    }
    /// The most sessions shown at once in a window `height` pixels tall.
    pub fn capacity(height: u16) -> usize {
        usize::from(height.saturating_sub(Self::top() + SESSION_CHROME + 12) / SESSION_ROW)
            .clamp(1, 8)
    }
    pub fn new(width: u16, height: u16, external: bool, rows: usize) -> Self {
        let shown = rows.clamp(1, Self::capacity(height)) as u16;
        let (x, top) = (10, Self::top());
        let w = 360.min(width.saturating_sub(20));
        let inner = w.saturating_sub(2 * SESSION_PAD);
        let mut y = top + SESSION_PAD;
        let mut take = |h: u16, after: u16| {
            let r = R::new(x + SESSION_PAD, y, inner, h);
            y += h + after;
            r
        };
        let heading = external.then(|| take(30, 0));
        let search = take(32, 6);
        let list = take(shown * SESSION_ROW, 9);
        let actions = take(60, 0);
        // The footer counts the sessions and gives the keys, so an empty
        // list, which shows its status in place, has none.
        let footer = take(if rows == 0 { 0 } else { 22 }, SESSION_PAD);
        Self {
            panel: R::new(x, top, w, y - top),
            heading,
            search,
            list,
            actions,
            footer,
        }
    }
    /// The `n`th visible session row.
    pub fn row(&self, n: usize) -> R {
        R::new(
            self.list.x,
            self.list.y + n as u16 * SESSION_ROW,
            self.list.width,
            SESSION_ROW,
        )
    }
}

/// The session manager as a dropdown under the sidebar's "Sessions"
/// label: search, the sessions themselves (a click opens one, "…" manages
/// it), then new and import.
fn draw_session_dropdown(p: &mut Pen, l: Layout, t: &Appearance, m: &SessionPicker) {
    let d = SessionDropdown::new(l.width, l.height, m.external, m.rows.len());
    let r = d.panel;
    // Capture the whole window, so a click outside closes the dropdown
    // rather than reaching a session.
    p.hit(R::new(0, 0, l.width, l.height), "modal:cancel");
    if p.soft {
        let shade = Appearance::blend(&t.bg, "#000000", 0.14);
        p.rounded(
            R::new(r.x.saturating_sub(1), r.y + 1, r.width + 2, r.height + 2),
            &shade,
            None,
            11,
        );
        p.rounded(r, &t.raised, Some(&t.border), 10);
    } else {
        p.shadow(R::new(r.x + 4, r.y + 5, r.width, r.height), &t.bg);
        p.boxed(r, &t.panel, &t.accent);
    }
    p.hit(r, "menu:panel");
    if let Some(h) = d.heading {
        p.faced_text(
            R::new(h.x + 10, h.y + 6, h.width.saturating_sub(20), 20),
            "Import a session",
            &t.fg,
            12,
            TextFace::weight(TextFace::SEMIBOLD),
        );
    }
    let field = d.search;
    p.hit(field, "modal:field:0");
    if p.soft {
        p.rounded(field, &t.bg, Some(&t.border), 8);
    } else {
        p.fill(field, &t.bg);
        p.border(field, &t.border);
    }
    let (text, ink) = if m.query.is_empty() {
        ("Search sessions".to_string(), &t.muted)
    } else {
        (
            crate::responsive::edit_window(
                &m.query,
                m.cursor,
                usize::from(field.width.saturating_sub(24) / 7),
            ),
            &t.fg,
        )
    };
    p.text(
        R::new(
            field.x + 10,
            field.y + 7,
            field.width.saturating_sub(20),
            20,
        ),
        text,
        ink,
        12,
        false,
    );
    let capacity = SessionDropdown::capacity(l.height);
    if m.rows.is_empty() {
        let row = d.row(0);
        p.text(
            R::new(row.x + 10, row.y + 13, row.width.saturating_sub(20), 20),
            &m.status,
            &t.muted,
            11,
            false,
        );
    }
    for (position, (index, name, detail)) in m.rows.iter().enumerate().skip(m.offset).take(capacity)
    {
        let row = d.row(position - m.offset);
        if position == m.selected {
            if p.soft {
                p.rounded(row, &t.selection, None, 8);
            } else {
                p.marked(
                    row,
                    &t.selection,
                    R::new(row.x, row.y, 2, row.height),
                    &t.accent,
                );
            }
        }
        p.hit(row, format!("sessions:pick:{index}"));
        // The open session is marked with a dot in the accent.
        let name = match name.strip_prefix("● ") {
            Some(name) => {
                if p.soft {
                    p.rounded(R::new(row.x + 10, row.y + 13, 6, 6), &t.accent, None, 3);
                } else {
                    p.fill(R::new(row.x + 10, row.y + 13, 5, 5), &t.accent);
                }
                name
            }
            None => name.as_str(),
        };
        let more = if m.external { 0 } else { 30 };
        let text_w = row.width.saturating_sub(24 + more + 6);
        p.faced_text(
            R::new(row.x + 24, row.y + 5, text_w, 20),
            name,
            &t.fg,
            12,
            TextFace::weight(TextFace::MEDIUM),
        );
        p.text(
            R::new(row.x + 24, row.y + 24, text_w, 16),
            detail,
            &t.muted,
            10,
            false,
        );
        if !m.external {
            let button = R::new(row.x + row.width - 30, row.y + 10, 24, 24);
            for dot in 0..3 {
                p.fill(
                    R::new(button.x + 7 + dot * 5, button.y + 11, 2, 2),
                    &t.muted,
                );
            }
            p.hit(button, format!("sessions:more:{index}"));
        }
    }
    let a = d.actions;
    p.fill(
        R::new(
            r.x + 12,
            a.y.saturating_sub(5),
            r.width.saturating_sub(24),
            1,
        ),
        &t.border,
    );
    let actions = if m.external {
        [
            ("New session…", "sessions:new"),
            ("Saved sessions", "sessions:open"),
        ]
    } else {
        [
            ("New session…", "sessions:new"),
            ("Import a session…", "sessions:import"),
        ]
    };
    for (i, (label, action)) in actions.into_iter().enumerate() {
        let row = R::new(a.x, a.y + i as u16 * 30, a.width, 30);
        p.text(
            R::new(row.x + 10, row.y + 6, row.width.saturating_sub(20), 20),
            label,
            &t.fg,
            12,
            false,
        );
        p.hit(row, action);
    }
    // With no rows, the status already stands in the list.
    let f = d.footer;
    if !m.rows.is_empty() {
        p.text(
            R::new(f.x + 10, f.y + 3, f.width.saturating_sub(20), 18),
            &m.status,
            &t.muted,
            10,
            false,
        );
    }
    if !m.external && !m.rows.is_empty() {
        let hint = "Enter open · F2 rename · Del delete";
        let w = if p.soft {
            sans_width(hint, 10, false).ceil() as u16
        } else {
            hint.chars().count() as u16 * 6
        };
        p.text(
            R::new(f.x + f.width.saturating_sub(w + 10), f.y + 3, w + 2, 18),
            hint,
            &t.muted,
            10,
            false,
        );
    }
}
pub(crate) fn preview_label(review: bool) -> &'static str {
    if review { "Preview!" } else { "Preview" }
}

fn compact_surfaces(l: Layout, t: &Appearance, m: &Model<'_>) -> (Surface, Surface) {
    let mut p = Pen::new(l.width, l.height, &t.bg).themed(t);
    let mut fg = Pen::new(l.width, l.height, "transparent").themed(t);
    p.fill(R::new(0, 0, l.width, 38), &t.panel);
    p.button(R::new(4, 5, 56, 27), "Menu", "workspace:menu", t, false);
    p.button(
        R::new(64, 5, 80, 27),
        "Projects",
        "workspace:projects",
        t,
        false,
    );
    let planning = crate::portfolio_agent::is_space(m.project);
    if planning {
        p.button(
            R::new(148, 5, 80, 27),
            preview_label(m.preview_review),
            "preview:open",
            t,
            m.preview_review,
        );
        p.button(
            R::new(232, 5, 100, 27),
            "Planner tools",
            "categories:tools",
            t,
            false,
        );
    }
    let start = if planning { 336 } else { 152 };
    p.text(
        R::new(start, 8, l.width.saturating_sub(start + 8), 23),
        m.project_label,
        &t.fg,
        12,
        true,
    );
    if m.space != Space::Apps {
        p.button(
            R::new(3, l.tabs.y, 28, 27),
            "‹",
            "terminal:previous",
            t,
            false,
        );
        let label = m
            .terminals
            .iter()
            .find(|(id, _)| *id == m.terminal)
            .map(|(_, name)| name.as_str())
            .unwrap_or("Terminal tabs");
        p.button(
            R::new(35, l.tabs.y, l.width.saturating_sub(111), 27),
            label,
            "workspace:tabs",
            t,
            true,
        );
        p.button(
            R::new(l.width.saturating_sub(72), l.tabs.y, 30, 27),
            "›",
            "terminal:next",
            t,
            false,
        );
        p.button(
            R::new(l.width.saturating_sub(38), l.tabs.y, 34, 27),
            "+",
            "terminal:new",
            t,
            false,
        );
    }
    p.fill(l.canvas, &t.bg);
    p.fill(l.footer, &t.panel);
    p.text(
        R::new(
            6,
            l.footer.y + (FOOTER_HEIGHT - 20) / 2,
            l.footer
                .width
                .saturating_sub(if m.transferring { 90 } else { 12 }),
            20,
        ),
        if planning { m.preview } else { m.status },
        &t.muted,
        10,
        false,
    );
    if m.transferring {
        p.button(
            R::new(
                l.width.saturating_sub(84),
                l.footer.y + (FOOTER_HEIGHT - 24) / 2,
                80,
                24,
            ),
            "Cancel",
            "cancel-transfer",
            t,
            false,
        );
    }
    if let Some(modal) = &m.modal {
        draw_modal(&mut fg, l, t, modal);
    }
    if m.git_open {
        draw_git(&mut fg, l, t, m);
    }
    if let Some(menu) = m.context_menu {
        draw_context_menu(&mut fg, l, t, menu);
    }
    (p.surface, fg.surface)
}
fn draw_compact_sessions(p: &mut Pen, l: Layout, t: &Appearance, m: &SessionPicker) {
    let w = 760.min(l.width.saturating_sub(16));
    let h = 650.min(l.height.saturating_sub(16));
    let r = R::new((l.width - w) / 2, (l.height - h) / 2, w, h);
    p.boxed(r, &t.bg, if p.soft { &t.border } else { &t.accent });
    p.text(
        R::new(r.x + 10, r.y + 6, w.saturating_sub(50), 25),
        if m.external {
            "Import session"
        } else {
            "Sessions"
        },
        &t.fg,
        15,
        true,
    );
    p.button(
        R::new(r.x + w.saturating_sub(36), r.y + 5, 26, 26),
        "x",
        "modal:cancel",
        t,
        false,
    );
    let search = R::new(r.x + 10, r.y + 38, w.saturating_sub(20), 26);
    p.hit(search, "modal:field:0");
    p.fill(search, &t.panel);
    p.text(
        R::new(
            search.x + 6,
            search.y + 3,
            search.width.saturating_sub(12),
            21,
        ),
        format!(
            "Search: {}",
            crate::responsive::edit_window(
                &m.query,
                m.cursor,
                usize::from(search.width.saturating_sub(64) / 7)
            )
        ),
        &t.fg,
        11,
        false,
    );
    for (position, (index, name, _)) in m
        .rows
        .iter()
        .enumerate()
        .skip(m.offset)
        .take(crate::responsive::session_rows(l.width, l.height, false))
    {
        let row = R::new(
            r.x + 10,
            r.y + 70 + (position - m.offset) as u16 * 28,
            w.saturating_sub(20),
            26,
        );
        p.button(
            row,
            name,
            format!("sessions:row:{index}"),
            t,
            position == m.selected,
        );
    }
    p.text(
        R::new(
            r.x + 10,
            r.y + h.saturating_sub(64),
            w.saturating_sub(20),
            20,
        ),
        &m.status,
        &t.muted,
        10,
        false,
    );
    let labels = if m.external {
        [
            ("New", "sessions:new"),
            ("Saved", "sessions:open"),
            ("Import", "sessions:choose"),
            ("Close", "modal:cancel"),
            ("", "menu:panel"),
            ("", "menu:panel"),
        ]
    } else {
        [
            ("New", "sessions:new"),
            ("Import", "sessions:import"),
            ("Delete", "sessions:delete"),
            ("Rename", "sessions:rename"),
            ("Default", "sessions:default"),
            ("Open", "sessions:choose"),
        ]
    };
    let count = if m.external { 4 } else { 6 };
    let button_w = w.saturating_sub(20 + (count - 1) * 4) / count;
    for (i, (label, action)) in labels.into_iter().take(count as usize).enumerate() {
        p.button(
            R::new(
                r.x + 10 + i as u16 * (button_w + 4),
                r.y + h.saturating_sub(36),
                button_w,
                27,
            ),
            label,
            action,
            t,
            action == "sessions:choose" || (action == "sessions:default" && m.selected_default),
        );
    }
}

fn draw_compact_git(p: &mut Pen, l: Layout, t: &Appearance, m: &Model<'_>) {
    let w = l.width.saturating_sub(16);
    let h = l.height.saturating_sub(16);
    let r = R::new(8, 8, w, h);
    p.hit(R::new(0, 0, l.width, l.height), "git:close");
    p.fill(r, &t.panel);
    p.border(r, &t.accent);
    p.hit(r, "git:panel");
    p.text(
        R::new(18, 14, w.saturating_sub(120), 26),
        "Working tree",
        &t.fg,
        14,
        true,
    );
    p.button(
        R::new(r.x + w.saturating_sub(110), r.y + 5, 68, 26),
        "Refresh",
        "git:refresh",
        t,
        false,
    );
    p.button(
        R::new(r.x + w.saturating_sub(36), r.y + 5, 26, 26),
        "x",
        "git:close",
        t,
        false,
    );
    let lines = crate::responsive::git_lines(m.git, usize::from(w.saturating_sub(20) / 7));
    let rows = usize::from(h.saturating_sub(72) / 22).max(1);
    let offset = m.git_scroll.min(lines.len().saturating_sub(rows));
    for (i, line) in lines.iter().skip(offset).take(rows).enumerate() {
        p.text(
            R::new(r.x + 10, r.y + 42 + i as u16 * 22, w.saturating_sub(20), 21),
            line,
            &t.fg,
            11,
            false,
        );
    }
    p.text(
        R::new(
            r.x + 10,
            r.y + h.saturating_sub(25),
            w.saturating_sub(20),
            20,
        ),
        format!(
            "{}–{} / {} · ↑↓ / PgUp PgDn · Esc",
            offset + 1,
            (offset + rows).min(lines.len()),
            lines.len()
        ),
        &t.muted,
        10,
        false,
    );
}
pub fn minimum_surface(width: u16, height: u16, t: &Appearance) -> Surface {
    let mut p = Pen::new(width, height, &t.bg);
    p.text(
        R::new(
            4,
            4,
            width.saturating_sub(8),
            height.saturating_sub(8).min(80),
        ),
        "Resize to at least 320 × 240. Sessions remain running.",
        &t.fg,
        12,
        true,
    );
    if width >= 120 && height >= 100 {
        p.button(
            R::new(8, height.saturating_sub(36), 104, 28),
            "Detach",
            "keyboard:detach",
            t,
            false,
        );
    }
    p.surface
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sidebar_preference_preserves_body_and_compact_mode() {
        for space in [Space::Terminals, Space::Agent, Space::Apps] {
            for (width, requested, expected) in [
                (440, 360, 0),
                (600, 520, 200),
                (700, 360, 300),
                (900, 1, 184),
                (1400, 360, 360),
                (1400, u16::MAX, 520),
            ] {
                let layout = Layout::with_sidebar(width, 800, space, false, Some(requested));
                assert_eq!(layout.sidebar.width, expected);
                assert_eq!(layout.frame.x, expected);
                assert_eq!(layout.frame.width, width - expected);
                assert_eq!(
                    Layout::with_sidebar(width, 800, space, true, Some(requested))
                        .sidebar
                        .width,
                    0
                );
            }
        }
    }
    #[test]
    fn session_dropdown_fits_the_window() {
        for (width, height) in [(600, 360), (1200, 800), (2400, 1600)] {
            let capacity = SessionDropdown::capacity(height);
            assert!((1..=8).contains(&capacity));
            for (external, rows) in [(false, 0), (false, 40), (true, 3)] {
                let d = SessionDropdown::new(width, height, external, rows);
                assert!(d.panel.x + d.panel.width <= width);
                assert!(d.panel.y + d.panel.height <= height, "{width}x{height}");
                let last = d.row(rows.clamp(1, capacity) - 1);
                assert!(last.y + last.height <= d.actions.y);
                assert_eq!(d.heading.is_some(), external);
            }
        }
    }
    fn tab(
        failed: usize,
        working: usize,
        waiting: usize,
        running: usize,
        questions: usize,
    ) -> ProjectTab<'static> {
        tab_with_background(failed, working, waiting, running, questions, 0)
    }
    fn tab_with_background(
        failed: usize,
        working: usize,
        waiting: usize,
        running: usize,
        questions: usize,
        background: usize,
    ) -> ProjectTab<'static> {
        ProjectTab {
            portfolio_index: 0,
            failed,
            id: "p",
            name: "starflux",
            host: "vm",
            portfolio_locked: false,
            worker: None,
            working,
            waiting,
            running,
            questions,
            background,
        }
    }
    #[test]
    fn project_animation_timing_varies_and_wraps_cleanly() {
        let mut speeds = std::collections::BTreeSet::new();
        let mut angles = std::collections::BTreeSet::new();
        for id in ["starflux", "starwm", "starcore", "light", "sound"] {
            let phase = |tick| project_phase(id, tick, false);
            assert_eq!(phase(0), phase(ACTIVITY_TICKS));
            assert_eq!(project_phase(id, 42, true), 0.);
            let delta = (phase(1) - phase(0)).rem_euclid(f64::from(ACTIVITY_PERIOD));
            assert!((0.88..1.12).contains(&delta));
            speeds.insert((delta * 64.) as u16);
            angles.insert(phase(0) as u16 % 24);
        }
        assert!(angles.len() > 1 && speeds.len() > 1);
    }

    #[test]
    fn project_titles_split_only_when_both_parts_fit() {
        let t = Appearance::load("playtronics").unwrap();
        for (label, width, expected) in [
            ("STAR/FLUX", 180, vec!["STAR", "/", "FLUX"]),
            ("STAR/FLUX", 56, vec!["STAR/FLUX"]),
            ("LightCraft", 180, vec!["LightCraft"]),
        ] {
            let mut p = Pen::new(width, 26, &t.bg).themed(&t);
            project_title(&mut p, &t, R::new(0, 0, width, 26), label);
            p.surface.validate().unwrap();
            let parts: Vec<_> = p
                .surface
                .nodes
                .iter()
                .filter_map(|node| match node {
                    Primitive::Text { text, .. } => Some(text.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(parts, expected);
        }
    }

    #[test]
    fn playtronics_header_distinguishes_changes_and_keeps_empty_counts_muted() {
        let t = Appearance::load("playtronics").unwrap();
        let mut p = Pen::new(1184, 150, &t.bg).themed(&t);
        git_chips(
            &mut p,
            Layout::new(1184, 800, Space::Agent),
            &t,
            "main · 0 staged · 13 modified · 54 new · +767 −109 · no upstream · 2 CONFLICTS",
            &t.success,
        );
        p.button(
            R::new(600, 100, 100, 34),
            "App Space",
            "view:apps",
            &t,
            false,
        );
        p.surface.validate().unwrap();
        for (label, ink) in [
            ("main", &t.success),
            ("0 staged", &t.muted),
            ("13 modified", &t.warning),
            ("54 new", &t.portfolio(3).unwrap().heading),
            ("+767 −109", &t.portfolio(0).unwrap().heading),
            ("no upstream", &t.muted),
            ("2 CONFLICTS", &t.error),
            ("App Space", &t.portfolio(0).unwrap().heading),
        ] {
            assert!(
                p.surface.nodes.iter().any(|node| matches!(node,
                Primitive::Text { text, color, .. } if text == label && color == ink)),
                "{label}"
            );
        }
    }

    #[test]
    fn playtronics_portfolio_color_survives_collapse_and_attention() {
        let t = Appearance::load("playtronics").unwrap();
        let palette = t.sidebar_palette();
        let mut group = tab(1, 0, 0, 0, 0);
        group.portfolio_index = 1;
        for name in ["▾ Creative (2)", "▸ Creative (2)"] {
            group.name = name;
            let mut p = Pen::new(252, 26, &palette.background).themed(&t);
            folder_heading(&mut p, &t, &palette.background, &group, 0, 26, 232, false);
            p.surface.validate().unwrap();
            for (label, ink) in [
                ("Creative", &t.portfolio(1).unwrap().heading),
                ("1 needs you", &t.warning),
            ] {
                assert!(p.surface.nodes.iter().any(|node| matches!(node,
                    Primitive::Text { text, color, .. } if text == label && color == ink)));
            }
        }
        assert_eq!(
            project_indicator(&tab(1, 0, 0, 0, 0), &t),
            Some(("!", t.error.as_str()))
        );
        assert_eq!(
            project_indicator(&tab(0, 0, 1, 1, 1), &t),
            Some(("?", t.warning.as_str()))
        );
    }

    #[test]
    fn portfolio_folder_renders_open_and_closed() {
        let t = Appearance::load("playtronics").unwrap();
        let mut group = tab(0, 0, 0, 0, 0);
        group.id = "category:portfolio";
        for name in ["▾ STAR (3)", "▸ STAR (3)"] {
            group.name = name;
            let mut p = Pen::new(252, 26, &t.bg).themed(&t);
            folder_heading(&mut p, &t, &t.bg, &group, 0, 26, 232, false);
            p.surface.validate().unwrap();
        }
    }

    #[test]
    fn project_rows_say_what_their_agents_are_doing() {
        for (project, text, tone, mark) in [
            (tab(0, 0, 0, 0, 0), "vm", Tone::Muted, None),
            (
                tab(2, 0, 0, 0, 0),
                "vm · 2 agent errors",
                Tone::Muted,
                Some("!"),
            ),
            (tab(0, 2, 0, 2, 0), "vm · 2 working", Tone::Accent, None),
            (
                tab(0, 1, 1, 2, 0),
                "1 working · 1 waiting",
                Tone::Warning,
                Some("!"),
            ),
            (
                tab(0, 0, 1, 1, 1),
                "vm · question pending",
                Tone::Warning,
                Some("?"),
            ),
            (
                tab(0, 0, 1, 1, 0),
                "vm · approval requested",
                Tone::Warning,
                Some("!"),
            ),
            (tab(0, 0, 0, 1, 0), "vm · 1 agent", Tone::Muted, None),
            (
                tab_with_background(0, 0, 0, 1, 0, 1),
                "vm · running in background",
                Tone::Muted,
                None,
            ),
            (
                tab_with_background(0, 1, 0, 2, 0, 1),
                "vm · 1 working",
                Tone::Accent,
                None,
            ),
        ] {
            assert_eq!(project_detail(&project, |_| true), (text.to_owned(), tone));
            assert_eq!(project_mark(&project), mark);
        }
    }
    #[test]
    fn portfolio_lock_stays_visible_on_narrow_rows() {
        let mut project = tab(0, 0, 1, 1, 0);
        project.portfolio_locked = true;
        assert_eq!(
            project_detail(&project, |_| true),
            ("vm · Locked".into(), Tone::Muted)
        );
        assert_eq!(project_detail(&project, |_| false).0, "Locked");
    }
    #[test]
    fn tabs_and_frames_share_their_wording() {
        assert_eq!(tab_label("shell", None), "shell");
        assert_eq!(tab_label("a", Some("needs_approval")), "a ?");
        assert_eq!(tab_label("a", Some("stopped")), "a ×");
        assert_eq!(tab_label("a", Some("working")), "a ▪");
        assert_eq!(frame_title("", "running", "vm"), "Project terminals / vm");
        assert_eq!(
            frame_title("codex", "working", "vm"),
            "codex · working / vm"
        );
        assert!(frame_title("codex", "stopped", "vm").starts_with("Terminal exited"));
        // The wave peaks where it is centred and never goes dark.
        let peak = (0..12)
            .map(|i| name_wave(i, 12, 0, false))
            .fold(0., f64::max);
        assert!(peak > 0.99);
        assert!((0..12).all(|i| name_wave(i, 12, 40, false) >= 0.12));
        assert_eq!(name_wave(3, 12, 40, true), 0.65);
    }
    #[test]
    fn compact_preview_shows_both_targets_and_actions() {
        let theme = Appearance::load("kanagawa").unwrap();
        for selected in 0..2 {
            let modal = Modal {
                preview_hint: Some("Click required to launch"),
                end_terminal: false,
                sessions: None,
                applications: None,
                catalog_available: false,
                title: "eve-convex · godvii",
                fields: ["2", "DP-1"]
                    .into_iter()
                    .map(|text| ModalField {
                        label: "Target",
                        text,
                        cursor: text.len(),
                    })
                    .collect(),
                selected,
                error: "",
            };
            let mut p = Pen::new(320, 240, "transparent");
            draw_modal(
                &mut p,
                Layout::new(320, 240, Space::Terminals),
                &theme,
                &modal,
            );
            p.surface.validate().unwrap();
            let rect = |action: &str| {
                p.surface
                    .hits
                    .iter()
                    .rev()
                    .find(|h| h.action == action)
                    .unwrap()
                    .rect
            };
            let first = rect("modal:field:0");
            let second = rect("modal:field:1");
            let cancel = rect("modal:cancel");
            let launch = rect("preview:launch");
            assert!(first.y + first.height < second.y && second.y + second.height < launch.y);
            assert!(cancel.x + cancel.width < launch.x && cancel.y == launch.y);
        }
    }

    #[test]
    fn short_forms_keep_each_selected_field_and_accept_button_visible() {
        let theme = Appearance::load("kanagawa").unwrap();
        let text = "/very/long/café/世界/directory/name";
        for (width, height) in [(320, 240), (480, 320), (800, 300), (1200, 700)] {
            for selected in 0..5 {
                let modal = Modal {
                    preview_hint: None,
                    end_terminal: false,
                    sessions: None,
                    applications: None,
                    catalog_available: false,
                    title: "Saved SSH machine",
                    fields: (0..5)
                        .map(|_| ModalField {
                            label: "Field",
                            text,
                            cursor: text.len(),
                        })
                        .collect(),
                    selected,
                    error: "",
                };
                let mut p = Pen::new(width, height, "transparent");
                draw_modal(
                    &mut p,
                    Layout::new(width, height, Space::Terminals),
                    &theme,
                    &modal,
                );
                p.surface.validate().unwrap();
                let field = p
                    .surface
                    .hits
                    .iter()
                    .find(|h| h.action == format!("modal:field:{selected}"))
                    .expect("focused field must be visible");
                let accept = p
                    .surface
                    .hits
                    .iter()
                    .find(|h| h.action == "modal:accept")
                    .unwrap();
                assert!(field.rect.y + field.rect.height < accept.rect.y);
            }
        }
    }
    #[test]
    fn emergency_views_fit_tiny_viewports() {
        let theme = Appearance::load("kanagawa").unwrap();
        for (w, h) in [(1, 1), (80, 40), (160, 120), (319, 239)] {
            minimum_surface(w, h, &theme).validate().unwrap();
        }
    }
    #[test]
    fn title_bar_keeps_the_top_flush_and_the_bottom_round() {
        let mut surface = Surface::new(100, 80, "#f0f4f9".into());
        surface.fill(R::new(0, 0, 100, 80), "#f0f4f9", 0);
        round_window(&mut surface, "#011627", WINDOW_RADIUS, true);
        for x in [0, 99] {
            assert_eq!(fill_color_at(&surface, x, 0), "#f0f4f9");
            assert_eq!(fill_color_at(&surface, x, 79), "#011627");
        }
    }
    #[test]
    fn soft_windows_round_their_outer_corners_onto_the_terminal_background() {
        let mut surface = Surface::new(100, 80, "#ffffff".into());
        surface.fill(R::new(0, 0, 100, 80), "#f0f4f9", 0);
        round_window(&mut surface, "#011627", 22, false);
        // The very corner is the terminal's; the middle and edges stay.
        assert_eq!(fill_color_at(&surface, 0, 0), "#011627");
        assert_eq!(fill_color_at(&surface, 99, 79), "#011627");
        assert_eq!(fill_color_at(&surface, 50, 0), "#f0f4f9");
        assert_eq!(fill_color_at(&surface, 0, 40), "#f0f4f9");
        assert_eq!(fill_color_at(&surface, 11, 11), "#f0f4f9");
    }
    #[test]
    fn the_spinner_is_a_ring_with_an_open_quarter_that_turns() {
        let pen = |turn| {
            let mut p = Pen {
                surface: Surface::new(40, 40, "#ffffff".into()),
                soft: true,
            };
            spinner(&mut p, [10, 10], "#000000", "#ffffff", turn);
            p.surface
                .nodes
                .iter()
                .filter_map(|n| match n {
                    Primitive::Fill { rect, .. } => Some((rect.x - 10, rect.y - 10)),
                    _ => None,
                })
                .collect::<std::collections::HashSet<_>>()
        };
        let still = pen(0.);
        // Nothing at the centre; the ring's left and top are drawn.
        assert!(!still.contains(&(6, 6)) && !still.contains(&(5, 5)));
        assert!(still.contains(&(0, 6)) && still.contains(&(6, 0)));
        // The open quarter is on the right, and a quarter turn moves it down.
        assert!(!still.contains(&(11, 6)));
        let turned = pen(0.25);
        assert!(turned.contains(&(11, 6)) && !turned.contains(&(6, 11)));
    }
    #[test]
    fn a_long_soft_tab_label_stays_clear_of_the_rounded_ends() {
        let theme = Appearance::load("harbor").unwrap();
        let mut pen = Pen::new(400, 100, "transparent").themed(&theme);
        let tab = R::new(10, 10, 240, SOFT_TAB_HEIGHT);
        pen.tab(
            tab,
            &"checkpoint-then-wire-".repeat(4),
            "terminal:1",
            &theme,
            true,
            None,
        );
        let radius = (SOFT_TAB_HEIGHT - 6) / 2;
        for node in &pen.surface.nodes {
            if let Primitive::Text { rect, .. } = node {
                assert!(rect.x >= tab.x + 2 + radius, "{rect:?}");
                assert!(
                    rect.x + rect.width <= tab.x + tab.width - 2 - radius,
                    "{rect:?}"
                );
            }
        }
    }
    #[test]
    fn tab_close_hit_is_separate_from_the_label_in_both_shapes() {
        for soft in [true, false] {
            let mut theme = Appearance::load("harbor").unwrap();
            theme.soft = soft;
            let mut pen = Pen::new(400, 100, "transparent").themed(&theme);
            let tab = R::new(10, 10, 130, 32);
            pen.tab(tab, "Shell", "terminal:7", &theme, true, Some(7));
            let action = |x| {
                pen.surface
                    .hits
                    .iter()
                    .rev()
                    .find(|h| h.rect.contains(x, 25))
                    .unwrap()
                    .action
                    .as_str()
            };
            assert_eq!(action(50), "terminal:7");
            assert_eq!(action(123), "terminate-terminal:7");
            pen.surface.validate().unwrap();
        }
    }
    #[test]
    fn soft_themes_round_buttons_and_set_labels_in_sans() {
        let draw = |id: &str, soft: bool| {
            let mut theme = Appearance::load(id).unwrap();
            theme.soft = soft;
            let mut pen = Pen::new(400, 200, "transparent").themed(&theme);
            pen.button(R::new(10, 10, 120, 30), "Refresh", "refresh", &theme, false);
            pen.tab(
                R::new(10, 60, 120, 34),
                "Claude",
                "terminal:1",
                &theme,
                true,
                None,
            );
            pen.surface.validate().unwrap();
            let rounded = pen
                .surface
                .nodes
                .iter()
                .any(|n| matches!(n, Primitive::Fill { radius, .. } if *radius > 0));
            let mono = pen
                .surface
                .nodes
                .iter()
                .any(|n| matches!(n, Primitive::Text { mono: true, .. }));
            (rounded, mono, pen.surface.ui_sans)
        };
        assert_eq!(draw("harbor", true), (true, false, true));
        assert_eq!(draw("nextstep", true), (true, false, true));
        // The classic shape, which a theme file or the shape setting can choose.
        assert_eq!(draw("nextstep", false), (false, true, false));
    }
    #[test]
    fn large_context_menu_bounds_do_not_overflow() {
        let menu = ContextMenu {
            position: [16, 16],
            title: "Attention inbox".into(),
            subtitle: String::new(),
            items: vec![
                MenuItem {
                    label: "Retained item".into(),
                    hint: String::new(),
                    action: "menu:panel".into()
                };
                3000
            ],
            selected: Some(2999),
        };
        let bounds = menu.bounds(800, 600);
        assert!(bounds.width <= 788 && bounds.height <= 588);
        assert!(bounds.x + bounds.width <= 800 && bounds.y + bounds.height <= 600);
    }

    #[test]
    fn session_manager_controls_fit_and_keep_delete_separate_from_open() {
        let theme = Appearance::load("kanagawa").unwrap();
        for (width, height) in [(320, 240), (800, 600), (1400, 900)] {
            let mut pen = Pen::new(width, height, "transparent");
            draw_sessions(
                &mut pen,
                Layout::new(width, height, Space::Terminals),
                &theme,
                &SessionPicker {
                    query: String::new(),
                    cursor: 0,
                    external: false,
                    selected: 0,
                    selected_default: false,
                    offset: 0,
                    status: "2 sessions".into(),
                    rows: vec![
                        (0, "● Default".into(), "starflux · 2 projects".into()),
                        (1, "My project".into(), "starflux · 1 project".into()),
                    ],
                },
            );
            pen.surface.validate().unwrap();
            if width >= 800 {
                let open = pen
                    .surface
                    .hits
                    .iter()
                    .find(|h| h.action == "sessions:choose")
                    .unwrap();
                let delete = pen
                    .surface
                    .hits
                    .iter()
                    .find(|h| h.action == "sessions:delete")
                    .unwrap();
                assert!(delete.rect.x + delete.rect.width <= open.rect.x);
                assert!(
                    pen.surface
                        .hits
                        .iter()
                        .any(|h| h.action == "sessions:row:1")
                );
            } else {
                assert!(pen.surface.hits.iter().any(|h| h.action == "modal:cancel"));
            }
        }
    }
    #[test]
    fn desktop_map_keeps_aspect_and_clips_offscreen_windows() {
        let bounds = desktop_bounds(R::new(10, 20, 140, 80), [1000, 1000]).unwrap();
        assert_eq!(
            (bounds.x, bounds.y, bounds.width, bounds.height),
            (40, 20, 80, 80)
        );
        let mut window = crate::project::WindowLayout {
            app_id: "test".into(),
            x: -250,
            y: 500,
            width: 750,
            height: 1000,
        };
        let rect = map_window(bounds, [1000, 1000], &window).unwrap();
        assert_eq!((rect.x, rect.y, rect.width, rect.height), (40, 60, 40, 40));
        window.x = 1000;
        assert!(map_window(bounds, [1000, 1000], &window).is_none());
        assert!(desktop_bounds(bounds, [0, 1000]).is_none());
    }
    #[test]
    fn native_surfaces_validate_in_all_spaces_and_sizes() {
        let theme = Appearance {
            soft: false,
            ..Appearance::load("kanagawa").unwrap()
        };
        let windows = [
            crate::project::WindowLayout {
                app_id: "handy".into(),
                x: 0,
                y: 0,
                width: 1280,
                height: 1080,
            },
            crate::project::WindowLayout {
                app_id: "support".into(),
                x: 1280,
                y: 0,
                width: 640,
                height: 1080,
            },
        ];
        for (width, height) in [(320, 240), (800, 600), (1400, 900), (3424, 2150)] {
            for space in [Space::Agent, Space::Terminals, Space::Apps] {
                let mut model = Model {
                    app_view: false,
                    project: "sample",
                    project_label: "sample",
                    project_offset: 0,
                    project_total: 1,
                    sort_hover: false,
                    sort_mode_hover: false,
                    project_hover: None,
                    project_manual: true,
                    project_drag: None,
                    project_sort_high: true,
                    wave_phase: 0,
                    reduced_motion: false,
                    directory: "/work/sample",
                    host: "ssh-host",
                    desktop_host: "local",
                    theme: "Kanagawa",
                    audio_label: "Audio on",
                    space,
                    projects: vec![],
                    terminals: vec![(0, "Shell".into())],
                    terminal_status: Default::default(),
                    closable_terminals: Default::default(),
                    terminal: 0,
                    terminal_font_size: "16px".into(),
                    split: false,
                    plugin_overlay: false,
                    agent_name: "Codex",
                    agent_state: "running",
                    preview_review: false,
                    preview: "eve-convex",
                    status: "Ready",
                    apps: vec![
                        AppCard {
                            action: "app:desktop:1".into(),
                            name: "Handy",
                            selected: true,
                        },
                        AppCard {
                            action: "app:desktop:2".into(),
                            name: "Supporting app",
                            selected: false,
                        },
                    ],
                    app_desktop: Some(DesktopMap {
                        size: [1920, 1080],
                        windows: &windows,
                        selected: Some(0),
                    }),
                    connected: false,
                    git: None,
                    git_open: false,
                    git_scroll: 0,
                    context_menu: None,
                    modal: None,
                    transferring: false,
                    hover: false,
                };
                let (chrome, foreground) =
                    surfaces(Layout::new(width, height, space), &theme, &model);
                assert!(
                    !chrome
                        .hits
                        .iter()
                        .any(|h| crate::features::app_action(&h.action)),
                    "Unsupported frontends must hide app controls, including restored app space"
                );
                chrome.validate().unwrap();
                foreground.validate().unwrap();
                assert!(!chrome.hits.iter().any(|h| h.action == "preview:open"));
                assert!(!chrome.hits.iter().any(|h| h.action == "categories:tools"));
                model.project = "pf_0123456789abcdef0123456789abc";
                let (portfolio, _) = surfaces(Layout::new(width, height, space), &theme, &model);
                portfolio.validate().unwrap();
                assert_eq!(
                    portfolio
                        .hits
                        .iter()
                        .filter(|h| h.action == "categories:tools")
                        .count(),
                    1
                );
                assert_eq!(
                    portfolio
                        .hits
                        .iter()
                        .filter(|h| h.action == "preview:open")
                        .count(),
                    1
                );
                model.preview_review = true;
                let (pending, _) = surfaces(Layout::new(width, height, space), &theme, &model);
                pending.validate().unwrap();
                let button = |surface: &Surface| {
                    surface
                        .hits
                        .iter()
                        .find(|h| h.action == "preview:open")
                        .unwrap()
                        .rect
                };
                let r = button(&pending);
                assert_eq!(r, button(&portfolio));
                assert!(r.x + r.width <= width && r.y + r.height <= height);
                assert!(pending.nodes.iter().any(|n| matches!(n, Primitive::Text { text, rect, .. } if text == "Preview!" && rect.x >= r.x && rect.x + rect.width <= r.x + r.width)));
                model.preview_review = false;
                model.project = "sample";
                model.app_view = true;
                let layout = Layout::new(width, height, space);
                let (enabled, _) = surfaces(layout, &theme, &model);
                if width < 600 {
                    assert_eq!(layout.sidebar.width, 0);
                    assert_eq!(
                        layout.canvas.width,
                        if space == Space::Apps {
                            width / 2 * 2
                        } else {
                            width.saturating_sub(TERMINAL_PADDING * 2)
                        }
                    );
                    assert!(enabled.hits.iter().any(|h| h.action == "workspace:menu"));
                    assert!(
                        enabled
                            .hits
                            .iter()
                            .any(|h| h.action == "workspace:projects")
                    );
                } else if space == Space::Apps {
                    assert!(enabled.hits.iter().any(|h| h.action == "launch-app"));
                    assert!(enabled.hits.iter().any(|h| h.action == "view:terminals"));
                } else if layout.frame.width >= 554 {
                    assert!(enabled.hits.iter().any(|h| h.action == "view:apps"));
                }
                if width >= 600 && space != Space::Apps {
                    let controls = enabled
                        .hits
                        .iter()
                        .filter(|h| {
                            h.action.starts_with("terminal:font:")
                                || matches!(
                                    h.action.as_str(),
                                    "view:apps" | "terminal:new" | "terminal:split"
                                )
                        })
                        .collect::<Vec<_>>();
                    for (index, a) in controls.iter().enumerate() {
                        for b in controls.iter().skip(index + 1) {
                            let overlap = a.rect.x < b.rect.x + b.rect.width
                                && b.rect.x < a.rect.x + a.rect.width
                                && a.rect.y < b.rect.y + b.rect.height
                                && b.rect.y < a.rect.y + a.rect.height;
                            assert!(
                                !overlap,
                                "Toolbar controls overlap: {} and {} at {width}px",
                                a.action, b.action
                            );
                        }
                    }
                }
                enabled.validate().unwrap();
                model.app_view = false;
                let menu = ContextMenu {
                    position: [width - 2, height - 2],
                    title: "Project".into(),
                    subtitle: "PROJECT / SSH".into(),
                    selected: Some(0),
                    items: vec![MenuItem {
                        label: "Rename…".into(),
                        hint: String::new(),
                        action: "rename-project:sample".into(),
                    }],
                };
                model.context_menu = Some(&menu);
                let (_, overlay) = surfaces(Layout::new(width, height, space), &theme, &model);
                overlay.validate().unwrap();
                let bounds = menu.bounds(width, height);
                assert!(bounds.x + bounds.width <= width && bounds.y + bounds.height <= height);
                assert_eq!(overlay.hits.first().unwrap().action, "menu:dismiss");
                assert_eq!(overlay.hits.last().unwrap().action, "menu:item:0");
                let mut disabled = menu.clone();
                disabled.items[0].action = "menu:panel".into();
                model.context_menu = Some(&disabled);
                let (_, blocked) = surfaces(Layout::new(width, height, space), &theme, &model);
                let item = overlay.hits.last().unwrap().rect;
                assert_eq!(blocked.hit(item.x, item.y).unwrap().action, "menu:panel");
                let long_menu = ContextMenu {
                    position: [width - 2, height - 2],
                    title: "Keyboard shortcuts".into(),
                    subtitle: "Navigation".into(),
                    selected: Some(99),
                    items: (0..100)
                        .map(|i| MenuItem {
                            label: format!("Command {i}"),
                            hint: "Ctrl+b Shift+r".into(),
                            action: format!("command:{i}"),
                        })
                        .collect(),
                };
                model.context_menu = Some(&long_menu);
                let (_, overlay) = surfaces(Layout::new(width, height, space), &theme, &model);
                overlay.validate().unwrap();
                assert!(overlay.hits.iter().any(|h| h.action == "menu:item:99"));
                model.context_menu = None;
                model.git_open = true;
                let git = crate::git::Status {
                    kind: "repo".into(),
                    branch: "main".into(),
                    ..Default::default()
                };
                model.git = Some(&git);
                let (_, overlay) = surfaces(Layout::new(width, height, space), &theme, &model);
                overlay.validate().unwrap();
                assert_eq!(overlay.hits.first().unwrap().action, "git:close");
            }
        }
    }
    #[test]
    fn twenty_projects_are_visible_without_paging_and_small_lists_scroll() {
        let theme = Appearance::load("kanagawa").unwrap();
        let ids = (0..20)
            .map(|i| format!("project-{i:02}"))
            .collect::<Vec<_>>();
        for (height, offset) in [(900, 0), (500, 5)] {
            let model = Model {
                preview_review: false,
                preview: "eve-convex",
                app_view: false,
                project: &ids[18],
                project_label: "Zendocon decompile",
                project_offset: offset,
                project_total: 20,
                sort_hover: false,
                sort_mode_hover: false,
                project_hover: None,
                project_manual: true,
                project_drag: None,
                project_sort_high: true,
                wave_phase: 0,
                reduced_motion: false,
                directory: "/work/zendocon",
                host: "local",
                theme: "Kanagawa",
                audio_label: "Audio on",
                space: Space::Agent,
                projects: ids
                    .iter()
                    .map(|id| ProjectTab {
                        portfolio_index: 0,
                        failed: 0,
                        id,
                        name: id,
                        host: "local",
                        portfolio_locked: false,
                        worker: None,
                        working: 0,
                        waiting: 0,
                        running: 0,
                        questions: 0,
                        background: 0,
                    })
                    .collect(),
                terminals: vec![(0, "Shell".into())],
                terminal_status: Default::default(),
                closable_terminals: Default::default(),
                terminal: 0,
                terminal_font_size: "14.7px".into(),
                split: false,
                plugin_overlay: false,
                agent_name: "Codex",
                agent_state: "working",
                status: "Ready",
                apps: vec![],
                app_desktop: None,
                connected: false,
                desktop_host: "local",
                git: None,
                git_open: false,
                git_scroll: 0,
                context_menu: None,
                modal: None,
                transferring: false,
                hover: false,
            };
            let l = Layout::new(1400, height, Space::Agent);
            let (chrome, fg) = surfaces(l, &theme, &model);
            assert!(chrome.hits.iter().any(|h| h.action == "sidebar:toggle"));
            let hidden = Layout::with_sidebar(1400, height, Space::Agent, true, None);
            for step in 0..=20 {
                let (body, panel) =
                    sliding_surfaces(hidden, &theme, &model, f64::from(step) / 20., None);
                body.validate().unwrap();
                panel.validate().unwrap();
                assert_eq!(
                    body.hits
                        .iter()
                        .chain(&panel.hits)
                        .filter(|h| h.action == "sidebar:toggle")
                        .count(),
                    1
                );
            }
            assert_eq!(hidden.sidebar.width, 0);
            assert_eq!(hidden.canvas.width, l.canvas.width + l.sidebar.width);
            let (wide, overlay) = surfaces(hidden, &theme, &model);
            wide.validate().unwrap();
            overlay.validate().unwrap();
            assert!(
                wide.hits
                    .iter()
                    .any(|h| h.action == "sidebar:toggle" && h.rect.x < 20)
            );
            assert!(!wide.hits.iter().any(|h| h.action == "sessions:open"));
            assert!(!wide.nodes.iter().any(
                |node| matches!(node, Primitive::Text { text, .. } if text == "Show sidebar")
            ));
            chrome.validate().unwrap();
            fg.validate().unwrap();
            let hits = chrome
                .hits
                .iter()
                .filter(|h| h.action.starts_with("project:project-") && h.rect.x < l.sidebar.width)
                .collect::<Vec<_>>();
            assert_eq!(hits.len(), 20.min(project_rows(height)));
            if hits.len() < 20 {
                let thumb = chrome
                    .hits
                    .iter()
                    .find(|h| h.action == "projects:thumb")
                    .unwrap();
                assert_eq!(
                    chrome.hit(thumb.rect.x, thumb.rect.y).unwrap().action,
                    "projects:thumb"
                );
                assert!(thumb.rect.x + thumb.rect.width <= l.sidebar.width - 6);
            }
            assert_eq!(hits[0].action, format!("project:{}", ids[offset]));
            assert!(
                hits.iter().all(|h| h.rect.x == 0
                    && h.rect.width == l.sidebar.width
                    && h.rect.height == 34)
            );
            assert!(
                !chrome
                    .hits
                    .iter()
                    .any(|h| h.action.starts_with("project:page:"))
            );
        }
    }
    #[test]
    fn borderless_workspace_keeps_only_a_small_terminal_content_inset() {
        for (width, height) in [(460, 420), (800, 600), (1400, 900), (1920, 1080)] {
            let layout = Layout::styled(width, height, Space::Terminals, false);
            assert_eq!(layout.canvas.x, layout.sidebar.width + TERMINAL_PADDING);
            assert_eq!(
                layout.canvas.x + layout.canvas.width + TERMINAL_PADDING,
                width
            );
            assert_eq!(
                layout.canvas.y,
                layout.tabs.y + layout.tabs.height + TERMINAL_PADDING
            );
            assert_eq!(
                layout.canvas.y + layout.canvas.height + TERMINAL_PADDING,
                layout.footer.y
            );
        }
        let l = Layout::styled(1400, 900, Space::Agent, false);
        assert_eq!(l.sidebar.width, 252);
        assert_eq!(l.canvas.width, 1136);
        assert_eq!(l.canvas.x, l.sidebar.width + TERMINAL_PADDING);
        assert_eq!(l.shelf.height, 0);
        assert_eq!(l.canvas.x, l.sidebar.width + TERMINAL_PADDING);
        assert_eq!(l.canvas.x + l.canvas.width + TERMINAL_PADDING, l.width);
        assert_eq!(l.canvas.y + l.canvas.height + TERMINAL_PADDING, l.footer.y);
        let apps = Layout::styled(1400, 900, Space::Apps, false);
        assert!(apps.canvas.height >= l.canvas.height);
        assert!(apps.canvas.y < l.canvas.y);
    }
    #[test]
    fn soft_layouts_set_the_terminal_in_a_card_below_the_tabs() {
        for (width, height) in [(800, 600), (1400, 900), (1920, 1080)] {
            let l = Layout::styled(width, height, Space::Terminals, true);
            let card = terminal_card(l.canvas);
            assert_eq!(card.x, l.sidebar.width + CARD_MARGIN);
            assert_eq!(card.x + card.width + CARD_MARGIN, width);
            assert!(card.y > l.tabs.y + l.tabs.height);
            // All four corners show: the card stops short of the footer.
            assert_eq!(card.y + card.height + CARD_MARGIN / 2, l.footer.y);
        }
        // Too narrow for a card: keep the plain inset.
        let compact = Layout::styled(460, 420, Space::Terminals, true);
        assert_eq!(compact.canvas.x, TERMINAL_PADDING);
    }
}
