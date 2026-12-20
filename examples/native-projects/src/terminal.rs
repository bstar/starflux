//! Viewer state belongs to a source, never to a particular chrome layout.
use crate::broker::*;
use anyhow::Result;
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
pub struct Pane {
    pub source: Value,
    pub watch: Option<Watch>,
    pub selection: Option<Selection>,
    frozen: Option<Vec<Option<Row>>>,
    review: Option<vt100::Parser>,
    pub offset: usize,
    cache: Vec<Option<(Row, Option<(u16, u16)>, RgbaImage)>>,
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
            offset: 0,
            cache: vec![],
        }
    }
    pub fn attach(&mut self, b: &mut Broker, grid: Grid) -> Result<()> {
        if self.watch.as_ref().is_none_or(|w| w.grid != grid) {
            self.watch = None;
            self.watch = Some(b.watch(&self.source, grid)?);
            self.cache.clear();
        }
        Ok(())
    }
    pub fn live(&mut self) {
        self.review = None;
        self.frozen = None;
        self.selection = None;
        self.offset = 0
    }
    pub fn scroll(&mut self, b: &mut Broker, by: isize) -> Result<()> {
        let Some(w) = &self.watch else { return Ok(()) };
        let next = self.offset.saturating_add_signed(by);
        if next == 0 {
            self.live();
            return Ok(());
        }
        if self.review.is_none() {
            let mut parser = vt100::Parser::new(w.grid.1, w.grid.0, 1100);
            let bytes = b.history(&self.source)?;
            parser.process(bytes.strip_suffix(b"\r\n").unwrap_or(&bytes));
            self.review = Some(parser)
        }
        let parser = self.review.as_mut().unwrap();
        parser.screen_mut().set_scrollback(next);
        self.offset = parser.screen().scrollback();
        self.selection = None;
        self.frozen = Some(history_rows(parser.screen()));
        Ok(())
    }
    pub fn find(&mut self, query: &str) {
        self.selection = None;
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
        for n in 0..max + h as usize {
            let offset = n.saturating_sub(h as usize - 1);
            screen.set_scrollback(offset);
            let y = (h as usize - 1).saturating_sub(n) as u16;
            let line = screen
                .rows(0, screen.size().1)
                .nth(y as usize)
                .unwrap_or_default();
            if let Some(index) = line.find(query) {
                let start = line[..index].width() as u16;
                self.offset = offset;
                self.frozen = Some(history_rows(screen));
                self.selection = Some((
                    (y, start),
                    (y, start + (query.width() as u16).saturating_sub(1)),
                ));
                return;
            }
        }
        screen.set_scrollback(self.offset)
    }
    pub fn select(&mut self, point: Point, start: bool) {
        if start {
            if self.review.is_none() {
                self.frozen = self.watch.as_ref().map(|w| w.rows.clone())
            }
            self.selection = Some((point, point))
        } else if let Some(sel) = &mut self.selection {
            sel.1 = point
        }
    }
    pub fn rows(&self) -> &[Option<Row>] {
        self.frozen
            .as_deref()
            .or_else(|| self.watch.as_ref().map(|w| w.rows.as_slice()))
            .unwrap_or_default()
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
        let (cols, rows) = w.grid;
        self.cache.resize_with(rows as usize, || None);
        for i in 0..rows as usize {
            let range = self.range(i as u16);
            let Some(Some(row)) = self.frozen.as_ref().unwrap_or(&w.rows).get(i) else {
                continue;
            };
            if self.cache[i]
                .as_ref()
                .is_none_or(|(old, sel, _)| old != row || *sel != range)
            {
                self.cache[i] = Some((row.clone(), range, render_row(paint, row, cols, range)?))
            }
            let pix = &self.cache[i].as_ref().unwrap().2;
            blit(out, stride, pix, area.x, area.y + i as u16 * CH)
        }
        if focused
            && self.frozen.is_none()
            && let Some([x, y]) = w.cursor
            && x < cols
            && y < rows
        {
            let start = (area.y + y * CH + CH - 2) as usize * stride + (area.x + x * CW) as usize;
            out[start..start + CW as usize].fill(0x84d6ff);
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
    cols: u16,
    sel: Option<(u16, u16)>,
) -> Result<RgbaImage> {
    let mut surface = Surface::new(cols * CW, CH, hex(BG)).with_physical_text();
    glyphs(row, |x, width, g, run| {
        if x >= cols {
            return;
        }
        let rect = R::new(x * CW, 0, width.min(cols - x) * CW, CH);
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
            surface.text(rect, g, &hex(fg), 14, run.attributes & 1 != 0);
            if let Some(Primitive::Text { mono, .. }) = surface.nodes.last_mut() {
                *mono = true
            }
        }
        if run.attributes & 8 != 0 {
            surface.fill(R::new(rect.x, CH - 2, rect.width, 1), &hex(fg), 0)
        }
    });
    let base = RgbaImage::from_pixel((cols * CW).into(), CH.into(), Rgba([22, 24, 26, 255]));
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
fn history_rows(s: &vt100::Screen) -> Vec<Option<Row>> {
    let (rows, cols) = s.size();
    (0..rows)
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
