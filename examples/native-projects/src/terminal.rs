//! Viewer state belongs to a source, never to a particular chrome layout.
use crate::broker::*;
use anyhow::{Result, anyhow};
use serde_json::Value;
use starcore::{
    image::{Rgba, RgbaImage},
    native_surface::{PixelRect as R, Primitive, Surface},
    terminal_graphics::{
        renderer::SurfaceOverlayRenderer,
        terminal_cells::{Row, Run},
    },
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;
type Point = (u16, u16); // row, column
type Selection = (Point, Point);
type CachedRow = (Row, Option<(u16, u16)>, RgbaImage);

struct PendingHistory {
    rx: std::sync::mpsc::Receiver<Result<vt100::Parser>>,
    offset: usize,
    query: String,
}

pub struct Pane {
    pub source: Value,
    pub watch: Option<Watch>,
    pub selection: Option<Selection>,
    frozen: Option<Vec<Option<Row>>>,
    review: Option<vt100::Parser>,
    pending: Option<PendingHistory>,
    freeze_cursor: Option<[u16; 2]>,
    review_top: u16,
    viewport: Grid,
    live_source: bool,
    pub offset: usize,
    cache: Vec<Option<CachedRow>>,
    cache_view: (u16, u16, u16),
}
impl Pane {
    pub fn cache_clear(&mut self) {
        self.cache.clear()
    }
    pub fn new(source: Value) -> Self {
        Self {
            source,
            watch: None,
            selection: None,
            frozen: None,
            review: None,
            pending: None,
            freeze_cursor: None,
            review_top: 0,
            viewport: (0, 0),
            live_source: false,
            offset: 0,
            cache: vec![],
            cache_view: (0, 0, 0),
        }
    }
    pub fn attach(&mut self, b: &mut Broker, grid: Grid) -> Result<()> {
        self.live_source = b.is_live();
        if self.watch.is_none() || (!self.live_source && self.viewport != grid) {
            self.watch = None;
            self.watch = Some(b.watch(&self.source, grid)?);
            self.cache.clear();
        }
        self.viewport = grid;
        Ok(())
    }

    pub fn poll(&mut self) -> Result<bool> {
        let updated = self
            .watch
            .as_mut()
            .map(Watch::poll)
            .transpose()?
            .unwrap_or(false);
        if let Some(pending) = &self.pending {
            match pending.rx.try_recv() {
                Ok(result) => {
                    let pending = self.pending.take().unwrap();
                    self.review = Some(result?);
                    self.apply_review(pending.offset);
                    self.find(&pending.query);
                    return Ok(true);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => (),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    return Err(anyhow!("Terminal history request disconnected"));
                }
            }
        }
        Ok(updated)
    }

    pub fn live(&mut self) {
        self.review = None;
        self.frozen = None;
        self.pending = None;
        self.freeze_cursor = None;
        self.selection = None;
        self.offset = 0
    }
    pub fn scroll(&mut self, b: &mut Broker, by: isize) -> Result<()> {
        let Some(w) = &self.watch else { return Ok(()) };
        let next = self
            .pending
            .as_ref()
            .map_or(self.offset, |p| p.offset)
            .saturating_add_signed(by);
        if next == 0 {
            self.live();
            return Ok(());
        }
        if self.review.is_none() {
            if let Some(pending) = &mut self.pending {
                pending.offset = next;
                return Ok(());
            }
            if w.rows.is_empty() || w.is_closed() {
                return Ok(());
            }
            self.freeze_cursor = w.viewport_cursor();
            self.review_top = self.live_top();
            match b.history(&self.source, w.grid)? {
                History::Ready(parser) => self.review = Some(*parser),
                History::Pending(rx) => {
                    self.pending = Some(PendingHistory {
                        rx,
                        offset: next,
                        query: String::new(),
                    });
                    return Ok(());
                }
            }
        }
        self.apply_review(next);
        Ok(())
    }

    fn apply_review(&mut self, offset: usize) {
        let parser = self.review.as_mut().unwrap();
        self.review_top = self
            .review_top
            .min(parser.screen().size().0.saturating_sub(1));
        parser.screen_mut().set_scrollback(offset);
        self.offset = parser.screen().scrollback();
        self.selection = None;
        self.frozen = Some(history_rows(parser.screen(), self.review_top));
    }
    pub fn find(&mut self, query: &str) {
        self.selection = None;
        if let Some(pending) = &mut self.pending {
            query.clone_into(&mut pending.query);
            return;
        }
        if query.is_empty() {
            return;
        }
        let Some(parser) = self.review.as_mut() else {
            return;
        };
        let screen = parser.screen_mut();
        screen.set_scrollback(usize::MAX);
        let max = screen.scrollback();
        let (h, _) = screen.size();
        for absolute in (0..max + usize::from(h)).rev() {
            let offset = max.saturating_sub(absolute);
            screen.set_scrollback(offset);
            let y = absolute.saturating_sub(max) as u16;
            let line = screen
                .rows(0, screen.size().1)
                .nth(y as usize)
                .unwrap_or_default();
            if let Some(index) = line.find(query) {
                let start = line[..index].width() as u16;
                self.offset = offset;
                self.review_top = y.saturating_sub(self.viewport.1.saturating_sub(1));
                let local_y = y - self.review_top;
                self.freeze_cursor = Some([start, local_y]);
                self.frozen = Some(history_rows(screen, self.review_top));
                self.selection = Some((
                    (local_y, start),
                    (local_y, start + (query.width() as u16).saturating_sub(1)),
                ));
                return;
            }
        }
        screen.set_scrollback(self.offset)
    }
    pub fn select(&mut self, point: Point, start: bool) {
        if start {
            if self.review.is_none() {
                self.frozen = Some(self.rows().to_vec());
                self.freeze_cursor = self.watch.as_ref().and_then(Watch::viewport_cursor);
            }
            self.selection = Some((point, point))
        } else if let Some(sel) = &mut self.selection {
            sel.1 = point
        }
    }
    pub fn rows(&self) -> &[Option<Row>] {
        self.frozen
            .as_deref()
            .or_else(|| {
                self.watch
                    .as_ref()?
                    .rows
                    .get(usize::from(self.live_top())..)
            })
            .unwrap_or_default()
    }

    fn live_top(&self) -> u16 {
        let Some(watch) = self.watch.as_ref() else {
            return 0;
        };
        let visible = self.viewport.1;
        let max_top = watch.grid.1.saturating_sub(visible);
        let below = visible.saturating_sub(1).min(3);
        watch.viewport_cursor().map_or(0, |[_, row]| {
            (row + 1 + below).saturating_sub(visible).min(max_top)
        })
    }

    fn horizontal(&self, area: R, columns: u16) -> (u16, u16, u16) {
        let cw = if self.live_source {
            (area.width / columns).clamp(7, CW)
        } else {
            CW
        };
        let visible = (area.width / cw).min(columns);
        let cursor = if self.frozen.is_some() {
            self.freeze_cursor
        } else {
            self.watch.as_ref().and_then(Watch::viewport_cursor)
        };
        let left = cursor.map_or(0, |[x, _]| (x + 1).saturating_sub(visible));
        (cw, visible, left.min(columns - visible))
    }

    pub fn point(&self, area: R, x: u16, y: u16) -> Option<Point> {
        let (cw, visible, left) = self.horizontal(area, self.watch.as_ref()?.grid.0);
        let col = x.checked_sub(area.x)? / cw;
        let row = y.checked_sub(area.y)? / CH;
        (col < visible && row < area.height / CH && usize::from(row) < self.rows().len())
            .then_some((row, left + col))
    }
    fn range(&self, y: u16) -> Option<(u16, u16)> {
        let (a, b) = self.selection?;
        let (lo, hi) = (a.min(b), a.max(b));
        (lo.0 <= y && y <= hi.0).then_some((
            if y == lo.0 { lo.1 } else { 0 },
            if y == hi.0 { hi.1 } else { u16::MAX },
        ))
    }
    pub fn selected_text(&self) -> String {
        self.rows()
            .iter()
            .enumerate()
            .filter_map(|(y, row)| {
                let (l, r) = self.range(y as u16)?;
                let mut line = String::new();
                if let Some(row) = row {
                    glyphs(row, |x, width, s, _| {
                        if x <= r && x + width > l {
                            line.push_str(s)
                        }
                    })
                }
                Some(line.trim_end().to_string())
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
    pub fn draw(
        &mut self,
        paint: &mut SurfaceOverlayRenderer,
        out: &mut [u32],
        stride: usize,
        area: R,
        focused: bool,
    ) -> Result<()> {
        let Some(w) = &self.watch else { return Ok(()) };
        let (cw, cols, left) = self.horizontal(area, w.grid.0);
        let top = self.live_top();
        if cols == 0 {
            return Ok(());
        }
        let rows = area.height / CH;
        if self.cache_view != (cw, cols, left) {
            self.cache.clear();
            self.cache_view = (cw, cols, left);
        }
        self.cache.resize_with(usize::from(rows), || None);
        let visible = self
            .frozen
            .as_deref()
            .unwrap_or_else(|| w.rows.get(usize::from(top)..).unwrap_or_default());
        for (i, row) in visible.iter().take(usize::from(rows)).enumerate() {
            let range = self.range(i as u16);
            let Some(row) = row else {
                continue;
            };
            if self.cache[i]
                .as_ref()
                .is_none_or(|(old, sel, _)| old != row || *sel != range)
            {
                self.cache[i] = Some((
                    row.clone(),
                    range,
                    render_row(paint, row, (cw, cols, left), range)?,
                ))
            }
            let pix = &self.cache[i].as_ref().unwrap().2;
            blit(out, stride, pix, area.x, area.y + i as u16 * CH)
        }
        if focused
            && self.frozen.is_none()
            && let Some([x, y]) = w.cursor
            && (left..left + cols).contains(&x)
            && (top..top + rows).contains(&y)
        {
            let start = usize::from(area.y + (y - top) * CH + CH - 2) * stride
                + usize::from(area.x + (x - left) * cw);
            out[start..start + usize::from(cw)].fill(0x84d6ff);
        }
        Ok(())
    }
}
pub fn blit(out: &mut [u32], stride: usize, img: &RgbaImage, x: u16, y: u16) {
    for (dy, row) in img.rows().enumerate() {
        let start = (y as usize + dy) * stride + x as usize;
        for (dst, pix) in out[start..].iter_mut().zip(row) {
            *dst = u32::from_be_bytes([0, pix[0], pix[1], pix[2]])
        }
    }
}
fn glyphs(row: &Row, mut f: impl FnMut(u16, u16, &str, &Run)) {
    let mut x = 0;
    for run in &row.runs {
        let end = x + run.columns;
        for g in run.text.graphemes(true) {
            if x >= end {
                break;
            }
            let width = (g.width() as u16).clamp(1, 2).min(end - x);
            f(x, width, g, run);
            x += width
        }
        x = end;
    }
}
fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}
fn render_row(
    paint: &mut SurfaceOverlayRenderer,
    row: &Row,
    (cw, cols, left): (u16, u16, u16),
    sel: Option<(u16, u16)>,
) -> Result<RgbaImage> {
    let mut surface = Surface::new(cols * cw, CH, hex(BG)).with_physical_text();
    glyphs(row, |x, width, g, run| {
        if x < left || x + width > left + cols {
            return;
        }
        let rect = R::new((x - left) * cw, 0, width * cw, CH);
        let (mut fg, mut bg) = (run.foreground, run.background);
        if run.attributes & 16 != 0 {
            std::mem::swap(&mut fg, &mut bg)
        }
        if run.attributes & 2 != 0 {
            for (v, b) in fg.iter_mut().zip(bg) {
                *v = ((*v as u16 + b as u16) / 2) as u8
            }
        }
        if sel.is_some_and(|(l, r)| x <= r && x + width > l) {
            bg = [63, 87, 119];
            fg = [255; 3]
        }
        if bg != BG {
            surface.fill(rect, &hex(bg), 0)
        }
        if g != " " {
            surface.text(rect, g, &hex(fg), cw + 5, run.attributes & 1 != 0);
            if let Some(Primitive::Text { mono, .. }) = surface.nodes.last_mut() {
                *mono = true
            }
        }
        if run.attributes & 8 != 0 {
            surface.fill(R::new(rect.x, CH - 2, rect.width, 1), &hex(fg), 0)
        }
    });
    let base = RgbaImage::from_pixel((cols * cw).into(), CH.into(), Rgba([22, 24, 26, 255]));
    paint.render(&base, &surface)
}
fn color(c: vt100::Color, default: [u8; 3]) -> [u8; 3] {
    match c {
        vt100::Color::Default => default,
        vt100::Color::Rgb(r, g, b) => [r, g, b],
        vt100::Color::Idx(i) if i < 16 => ANSI[i as usize],
        vt100::Color::Idx(i) if i >= 232 => [8 + (i - 232) * 10; 3],
        vt100::Color::Idx(i) => {
            let n = i - 16;
            let level = |v| if v == 0 { 0 } else { 55 + 40 * v };
            [level(n / 36), level(n / 6 % 6), level(n % 6)]
        }
    }
}
fn history_rows(s: &vt100::Screen, top: u16) -> Vec<Option<Row>> {
    let (rows, cols) = s.size();
    (top..rows)
        .map(|y| {
            let mut row = Row {
                index: y,
                runs: vec![],
            };
            for x in 0..cols {
                let Some(c) = s.cell(y, x) else { continue };
                if c.is_wide_continuation() {
                    continue;
                }
                row.runs.push(Run {
                    text: if c.has_contents() {
                        c.contents().into()
                    } else {
                        " ".into()
                    },
                    columns: if c.is_wide() { 2 } else { 1 },
                    foreground: color(c.fgcolor(), FG),
                    background: color(c.bgcolor(), BG),
                    attributes: c.bold() as u8
                        | ((c.dim() as u8) << 1)
                        | ((c.italic() as u8) << 2)
                        | ((c.underline() as u8) << 3)
                        | ((c.inverse() as u8) << 4),
                })
            }
            Some(row)
        })
        .collect()
}
