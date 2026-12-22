//! Present the production relay's retained scene with native terminal cells.
use anyhow::{Result, ensure};
use starcore::{
    image::{Rgba, RgbaImage},
    native_surface::{PixelRect, Primitive, Surface},
    terminal_graphics::{
        Component, Rect, Scene, Viewport,
        renderer::{Backend, SceneRenderer, SurfaceOverlayRenderer},
        terminal_cells::{Frame, Row},
    },
};
use std::collections::HashMap;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

const TERMINAL_PANES: usize = 8;

pub struct Paint {
    scene: Option<Scene>,
    chrome: RgbaImage,
    output: RgbaImage,
    dirty_scene: bool,
    retained_terminal: Option<(Viewport, Rect)>,
    chrome_renderer: SceneRenderer,
    row_renderer: SurfaceOverlayRenderer,
    font_millipixels: Option<u32>,
    layers: HashMap<u64, HashMap<String, Layer>>,
}

struct Layer {
    rect: Rect,
    cursor: Option<[u16; 2]>,
    rows: Vec<CachedRow>,
    viewport: Option<Viewport>,
}

struct CachedRow {
    row: Row,
    raster: Option<RgbaImage>,
    dirty: bool,
}

impl Paint {
    pub fn new() -> Result<Self> {
        let family = std::env::var("STAR_GRAPHICS_FONT")
            .ok()
            .filter(|family| !family.trim().is_empty())
            .unwrap_or_else(|| "JetBrainsMono Nerd Font".to_owned());
        Ok(Self {
            scene: None,
            chrome: RgbaImage::new(1, 1),
            output: RgbaImage::from_pixel(1, 1, Rgba([0, 0, 0, 255])),
            dirty_scene: true,
            retained_terminal: None,
            chrome_renderer: SceneRenderer::new(
                if std::env::var_os("STAR_GRAPHICS_RENDERER").is_some() {
                    Backend::from_environment()?
                } else {
                    Backend::Auto
                },
            )?,
            row_renderer: SurfaceOverlayRenderer::new(&family),
            font_millipixels: None,
            layers: HashMap::new(),
        })
    }

    pub fn terminal_font(&mut self, millipixels: u32) {
        let size = Some(millipixels.clamp(4000, 96000));
        if self.font_millipixels != size {
            self.font_millipixels = size;
            for layer in self.layers.values_mut().flat_map(HashMap::values_mut) {
                layer.viewport = None;
            }
        }
    }

    pub fn output(&self) -> &RgbaImage {
        &self.output
    }

    pub fn current(&self) -> Option<&Scene> {
        self.scene.as_ref()
    }

    pub fn scene(&mut self, scene: Scene) -> Result<()> {
        scene.viewport.validate()?;
        if self
            .scene
            .as_ref()
            .is_some_and(|old| old.viewport.generation > scene.viewport.generation)
        {
            return Ok(());
        }
        self.dirty_scene |= self.scene.as_ref().is_none_or(|old| {
            old.viewport != scene.viewport
                || old.background != scene.background
                || old.foreground != scene.foreground
                || old.accent != scene.accent
                || old.border != scene.border
                || old.spans != scene.spans
                || old.components != scene.components
                || old.placements != scene.placements
                || old.indicator != scene.indicator
        });
        self.layers
            .retain(|&generation, _| generation >= scene.viewport.generation);
        self.scene = Some(scene);
        Ok(())
    }

    pub fn cells(&mut self, mut frame: Frame) -> Result<()> {
        frame.validate()?;
        let active = self.scene.as_ref().map(|scene| scene.viewport.generation);
        if active.is_some_and(|generation| frame.generation < generation) {
            return Ok(());
        }
        if let Some(latest) = self.layers.keys().copied().max()
            && active != Some(frame.generation)
            && frame.generation < latest
        {
            return Ok(());
        }
        self.layers
            .retain(|&generation, _| active == Some(generation) || generation >= frame.generation);
        let layers = self.layers.entry(frame.generation).or_default();
        if frame.complete {
            let overlaps = |other: Rect| overlap(frame.rect, other);
            let retained = layers
                .iter()
                .filter(|(id, layer)| *id == &frame.stream || !overlaps(layer.rect))
                .count();
            ensure!(
                layers.contains_key(&frame.stream) || retained < TERMINAL_PANES,
                "Too many terminal panes"
            );
            let previous = layers.remove(&frame.stream);
            let mut moved = false;
            layers.retain(|_, layer| {
                let keep = !overlaps(layer.rect);
                moved |= !keep;
                keep
            });
            if let Some(mut layer) = previous
                && layer.rect == frame.rect
            {
                layer.update(frame.rows, frame.cursor);
                layers.insert(frame.stream, layer);
            } else {
                frame.rows.sort_unstable_by_key(|row| row.index);
                layers.insert(
                    frame.stream,
                    Layer {
                        rect: frame.rect,
                        cursor: frame.cursor,
                        rows: frame
                            .rows
                            .into_iter()
                            .map(|row| CachedRow {
                                row,
                                raster: None,
                                dirty: true,
                            })
                            .collect(),
                        viewport: None,
                    },
                );
                moved = true;
            }
            self.dirty_scene |= moved && active == Some(frame.generation);
        } else if let Some(layer) = layers.get_mut(&frame.stream)
            && layer.rect == frame.rect
        {
            layer.update(frame.rows, frame.cursor);
        }
        Ok(())
    }

    pub fn draw(&mut self) -> Result<&RgbaImage> {
        let Some(scene) = &self.scene else {
            return Ok(&self.output);
        };
        let viewport = scene.viewport;
        let bg = color(&scene.background).unwrap_or([22, 24, 26]);
        let cursor_color = color(&scene.accent)
            .or_else(|| color(&scene.foreground))
            .unwrap_or([132, 214, 255]);
        // CORE's CPU scene is premultiplied unless a transparent background
        // explicitly requests straight RGBA. Its holes retain any artwork
        // painted after the Terminal component, including antialiased edges.
        let straight = scene.background == "transparent";
        if self.dirty_scene {
            // While the sidebar slides, its pixels are composited after the
            // terminal. Only repaint the chrome around an unchanged cell grid.
            let grid = slide_grid(scene).map(|r| (viewport, r));
            if let Some((_, rect)) = grid
                && self.retained_terminal == grid
                && self.chrome.dimensions() == (viewport.width, viewport.height)
            {
                let mut body = scene.clone();
                body.components.truncate(1);
                let frame = self.chrome_renderer.render(&body)?;
                copy_margins(&mut self.output, &frame, viewport, rect);
                self.dirty_scene = false;
            }
            self.retained_terminal = grid;
        }
        if self.dirty_scene {
            self.chrome = self.chrome_renderer.render(scene)?;
            self.output.clone_from(&self.chrome);
            for pixel in self.output.pixels_mut() {
                if pixel[3] != 255 {
                    *pixel = over(*pixel, bg, straight);
                }
            }
        }

        if let Some(layers) = self.layers.get_mut(&viewport.generation) {
            for layer in layers.values_mut() {
                if !inside(layer.rect, viewport)
                    || !scene
                        .components
                        .iter()
                        .any(|c| matches!(c, Component::Terminal { rect } if *rect == layer.rect))
                {
                    continue;
                }
                if layer.viewport != Some(viewport) {
                    for row in &mut layer.rows {
                        row.raster = None;
                        row.dirty = true;
                    }
                    layer.viewport = Some(viewport);
                }
                for cached in &mut layer.rows {
                    if !self.dirty_scene && !cached.dirty {
                        continue;
                    }
                    let geometry = GridRow::new(viewport, layer.rect, cached.row.index);
                    if geometry.width == 0 || geometry.height == 0 {
                        continue;
                    }
                    if cached.raster.is_none() {
                        cached.raster = Some(render_row(
                            &mut self.row_renderer,
                            &cached.row,
                            &geometry,
                            self.font_millipixels.unwrap_or_else(|| geometry.font()),
                        )?);
                    }
                    let cursor = layer
                        .cursor
                        .filter(|&[_, row]| row == cached.row.index)
                        .map(|[column, _]| {
                            (
                                geometry.edge(column),
                                geometry.edge(column + 1),
                                cursor_color,
                            )
                        });
                    underlay(
                        &mut self.output,
                        &self.chrome,
                        cached.raster.as_ref().expect("row raster was filled"),
                        &geometry,
                        cursor,
                        straight,
                    );
                    cached.dirty = false;
                }
            }
        }
        self.dirty_scene = false;
        Ok(&self.output)
    }
}

// A single terminal cuts an entirely transparent hole in the background.
// Fall back to full compositing for fractional cells, overlays and splits.
fn slide_grid(scene: &Scene) -> Option<Rect> {
    let [
        Component::Surface { surface: base, .. },
        Component::LiveCanvas { .. },
        Component::Terminal { rect },
        Component::Surface { surface, .. },
    ] = scene.components.as_slice()
    else {
        return None;
    };
    let v = scene.viewport;
    (surface.nodes.is_empty()
        && surface
            .hits
            .iter()
            .any(|hit| hit.action == "sidebar:sliding")
        && surface.background == "transparent"
        && color(&base.background).is_some()
        && color(&scene.background).is_some()
        && inside(*rect, v)
        && v.width.is_multiple_of(u32::from(v.columns))
        && v.height.is_multiple_of(u32::from(v.rows)))
    .then_some(*rect)
}

fn copy_margins(dst: &mut RgbaImage, src: &RgbaImage, v: Viewport, rect: Rect) {
    let first = GridRow::new(v, rect, 0);
    let stride = v.width as usize * 4;
    let left = first.x as usize * 4;
    let right = left + usize::from(first.width) * 4;
    let top = first.y as usize;
    let bottom = top + usize::from(first.height) * usize::from(rect.height);
    for (y, (d, s)) in dst
        .as_mut()
        .chunks_exact_mut(stride)
        .zip(src.as_raw().chunks_exact(stride))
        .enumerate()
    {
        if (top..bottom).contains(&y) {
            d[..left].copy_from_slice(&s[..left]);
            d[right..].copy_from_slice(&s[right..]);
        } else {
            d.copy_from_slice(s);
        }
    }
}

impl Layer {
    fn update(&mut self, rows: Vec<Row>, cursor: Option<[u16; 2]>) {
        for row in rows {
            let cached = &mut self.rows[usize::from(row.index)];
            if cached.row != row {
                cached.row = row;
                cached.raster = None;
                cached.dirty = true;
            }
        }
        if self.cursor != cursor {
            for [_, y] in [self.cursor, cursor].into_iter().flatten() {
                self.rows[usize::from(y)].dirty = true;
            }
            self.cursor = cursor;
        }
    }
}

fn inside(rect: Rect, viewport: Viewport) -> bool {
    u32::from(rect.x) + u32::from(rect.width) <= u32::from(viewport.columns)
        && u32::from(rect.y) + u32::from(rect.height) <= u32::from(viewport.rows)
}

fn overlap(a: Rect, b: Rect) -> bool {
    u32::from(a.x) < u32::from(b.x) + u32::from(b.width)
        && u32::from(b.x) < u32::from(a.x) + u32::from(a.width)
        && u32::from(a.y) < u32::from(b.y) + u32::from(b.height)
        && u32::from(b.y) < u32::from(a.y) + u32::from(a.height)
}

pub(super) fn color(text: &str) -> Option<[u8; 3]> {
    let text = text.strip_prefix('#')?;
    if text.len() != 6 {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(text, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn over(top: Rgba<u8>, under: [u8; 3], straight: bool) -> Rgba<u8> {
    let [r, g, b, alpha] = top.0;
    if alpha == 0 {
        return Rgba([under[0], under[1], under[2], 255]);
    }
    if alpha == 255 {
        return top;
    }
    let alpha = u32::from(alpha);
    let [r, g, b] = [r, g, b].map(u32::from);
    let mix = |top: u32, bottom: u8| {
        let premult = if straight { top * alpha } else { top * 255 };
        ((premult + u32::from(bottom) * (255 - alpha) + 127) / 255).min(255) as u8
    };
    Rgba([mix(r, under[0]), mix(g, under[1]), mix(b, under[2]), 255])
}

struct GridRow {
    viewport: Viewport,
    col: u16,
    x: u32,
    y: u32,
    width: u16,
    height: u16,
}

impl GridRow {
    fn new(viewport: Viewport, rect: Rect, row: u16) -> Self {
        let x = u32::from(rect.x) * viewport.width / u32::from(viewport.columns);
        let y = u32::from(rect.y + row) * viewport.height / u32::from(viewport.rows);
        let right = u32::from(rect.x + rect.width) * viewport.width / u32::from(viewport.columns);
        let bottom = u32::from(rect.y + row + 1) * viewport.height / u32::from(viewport.rows);
        Self {
            viewport,
            col: rect.x,
            x,
            y,
            width: (right - x) as u16,
            height: (bottom - y) as u16,
        }
    }

    fn edge(&self, relative_column: u16) -> u16 {
        let column = u32::from(self.col + relative_column);
        (column * self.viewport.width / u32::from(self.viewport.columns) - self.x) as u16
    }

    fn font(&self) -> u32 {
        let width = self.viewport.width as f32 / f32::from(self.viewport.columns);
        let height = self.viewport.height as f32 / f32::from(self.viewport.rows);
        ((width / 0.6).min(height * 0.84) * 1000.)
            .round()
            .clamp(4000., 96000.) as u32
    }

    fn integral_cell(&self) -> Option<[u16; 2]> {
        let columns = u32::from(self.viewport.columns);
        self.viewport
            .width
            .is_multiple_of(columns)
            .then_some([(self.viewport.width / columns) as u16, self.height])
            .filter(|&[width, height]| (1..=256).contains(&width) && (1..=256).contains(&height))
    }
}

fn render_row(
    renderer: &mut SurfaceOverlayRenderer,
    row: &Row,
    g: &GridRow,
    font: u32,
) -> Result<RgbaImage> {
    if let [run] = row.runs.as_slice()
        && run.attributes & 8 == 0
        && run.text.trim_matches(' ').is_empty()
    {
        let [red, green, blue] = if run.attributes & 16 == 0 {
            run.background
        } else {
            run.foreground
        };
        return Ok(RgbaImage::from_pixel(
            g.width.into(),
            g.height.into(),
            Rgba([red, green, blue, 255]),
        ));
    }
    let mut surface = Surface::new(g.width, g.height, "transparent".into()).with_physical_text();
    surface.cell_size = g.integral_cell();
    surface.terminal_font_millipixels = Some(font);
    let mut italic = surface.clone();
    let mut italic_ranges = Vec::new();
    let mut column = 0;
    for run in &row.runs {
        let start = g.edge(column);
        let end = g.edge(column + run.columns);
        let rect = PixelRect::new(start, 0, end - start, g.height);
        let (mut fg, mut bg) = (run.foreground, run.background);
        if run.attributes & 16 != 0 {
            std::mem::swap(&mut fg, &mut bg);
        }
        if run.attributes & 2 != 0 {
            for (fg, bg) in fg.iter_mut().zip(bg) {
                *fg = ((u16::from(*fg) + u16::from(bg)) / 2) as u8;
            }
        }
        let fg = hex(fg);
        surface.fill(rect, &hex(bg), 0);
        let value = run.text.trim_end_matches(' ');
        if !value.is_empty() && end > start {
            let glyphs = if run.attributes & 4 == 0 {
                &mut surface
            } else {
                italic_ranges.push(start..end);
                &mut italic
            };
            let integral = glyphs.cell_size.is_some();
            let mut add = |rect: PixelRect, text: &str| {
                glyphs.nodes.push(Primitive::Text {
                    rect,
                    text: text.into(),
                    color: fg.clone(),
                    size: 12,
                    bold: run.attributes & 1 != 0,
                    mono: true,
                });
            };
            if integral {
                add(rect, value);
            } else {
                let mut at = column;
                for glyph in value.graphemes(true) {
                    let next = at + glyph.width() as u16;
                    let left = g.edge(at);
                    let right = g.edge(next);
                    if right > left && glyph != " " {
                        add(PixelRect::new(left, 0, right - left, g.height), glyph);
                    }
                    at = next;
                }
            }
        }
        if run.attributes & 8 != 0 {
            surface.fill(
                PixelRect::new(start, g.height.saturating_sub(2), end - start, 1),
                &fg,
                0,
            );
        }
        column += run.columns;
    }
    let transparent = RgbaImage::new(g.width.into(), g.height.into());
    let mut pixels = renderer.render(&transparent, &surface)?;
    if !italic_ranges.is_empty() {
        let glyphs = renderer.render(&transparent, &italic)?;
        use starcore::image::Pixel;
        for run in italic_ranges {
            for y in 0..g.height {
                let shift = i32::from(g.height / 2) - i32::from(y);
                let shift = (shift / 5).clamp(-2, 2);
                for x in run.clone() {
                    let source = i32::from(x) - shift;
                    if (i32::from(run.start)..i32::from(run.end)).contains(&source) {
                        pixels
                            .get_pixel_mut(x.into(), y.into())
                            .blend(glyphs.get_pixel(source as u32, y.into()));
                    }
                }
            }
        }
    }
    Ok(pixels)
}

fn underlay(
    output: &mut RgbaImage,
    chrome: &RgbaImage,
    row: &RgbaImage,
    g: &GridRow,
    cursor: Option<(u16, u16, [u8; 3])>,
    straight: bool,
) {
    let stride = output.width() as usize * 4;
    let width = usize::from(g.width) * 4;
    let output: &mut [u8] = output.as_mut();
    for y in 0..usize::from(g.height) {
        let offset = (g.y as usize + y) * stride + g.x as usize * 4;
        let tops = &chrome.as_raw()[offset..offset + width];
        let under = &row.as_raw()[y * width..(y + 1) * width];
        let dest = &mut output[offset..offset + width];
        let cursor = cursor.filter(|_| y + 2 >= usize::from(g.height));
        if cursor.is_none() && tops.as_chunks::<4>().0.iter().all(|px| px[3] == 0) {
            dest.copy_from_slice(under);
            continue;
        }
        let dest = dest.as_chunks_mut::<4>().0;
        for (x, ((dst, &top), &text)) in dest
            .iter_mut()
            .zip(tops.as_chunks::<4>().0)
            .zip(under.as_chunks::<4>().0)
            .enumerate()
        {
            let color = cursor
                .filter(|&(start, end, _)| (usize::from(start)..usize::from(end)).contains(&x))
                .map_or([text[0], text[1], text[2]], |(_, _, color)| color);
            *dst = over(Rgba(top), color, straight).0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use starcore::{ratatui::buffer::Buffer, terminal_graphics::terminal_cells::Run};

    #[test]
    fn moving_chrome_preserves_the_terminal_interior() {
        let viewport = Viewport {
            columns: 4,
            rows: 4,
            width: 28,
            height: 64,
            generation: 4,
        };
        let rect = Rect {
            x: 1,
            y: 1,
            width: 2,
            height: 2,
        };
        let mut dst = RgbaImage::from_pixel(28, 64, Rgba([1; 4]));
        let src = RgbaImage::from_pixel(28, 64, Rgba([2; 4]));
        copy_margins(&mut dst, &src, viewport, rect);
        for (x, y, pixel) in dst.enumerate_pixels() {
            let inside = (7..21).contains(&x) && (16..48).contains(&y);
            assert_eq!(pixel.0, [if inside { 1 } else { 2 }; 4]);
        }
    }

    #[test]
    fn terminal_delta_stays_below_foreground_and_clears_old_cursor() -> Result<()> {
        let mut paint = Paint::new()?;
        let viewport = Viewport {
            columns: 2,
            rows: 2,
            width: 14,
            height: 32,
            generation: 4,
        };
        let grid = Buffer::empty(starcore::ratatui::layout::Rect::new(0, 0, 2, 2));
        let mut scene = Scene::from_buffer(&grid, viewport, 0);
        scene.background = "#16181a".into();
        scene.accent = "#abcdef".into();
        scene.spans.clear();
        let rect = Rect {
            x: 0,
            y: 0,
            width: 2,
            height: 2,
        };
        scene.components.push(Component::Terminal { rect });
        let mut overlay = Surface::new(14, 32, "transparent".into()).with_physical_text();
        overlay.fill(PixelRect::new(5, 5, 4, 4), "#ccddee", 0);
        scene.components.push(Component::Surface {
            rect,
            surface: overlay,
        });
        paint.scene(scene)?;
        let row = |index, background| Row {
            index,
            runs: vec![Run {
                text: String::new(),
                columns: 2,
                foreground: [255; 3],
                background,
                attributes: 0,
            }],
        };
        let original = [24, 33, 45];
        let changed = [44, 55, 66];
        let mut frame = Frame {
            stream: "term".into(),
            generation: viewport.generation,
            rect,
            complete: true,
            rows: vec![row(0, original), row(1, original)],
            cursor: Some([0, 0]),
        };
        paint.cells(frame.clone())?;
        let first = paint.draw()?;
        assert_eq!(first.get_pixel(2, 15).0, [171, 205, 239, 255]);
        assert_eq!(first.get_pixel(5, 5).0, [204, 221, 238, 255]);

        frame.complete = false;
        let mut edited = row(0, changed);
        edited.runs[0].text = "A".into();
        frame.rows = vec![edited];
        frame.cursor = Some([1, 1]);
        paint.cells(frame)?;
        let second = paint.draw()?;
        assert_eq!(second.get_pixel(2, 15).0, [44, 55, 66, 255]);
        assert_eq!(second.get_pixel(5, 5).0, [204, 221, 238, 255]);
        assert_eq!(second.get_pixel(2, 31).0, [24, 33, 45, 255]);
        assert_eq!(second.get_pixel(8, 31).0, [171, 205, 239, 255]);
        Ok(())
    }
}
