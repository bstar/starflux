//! Adapt retained FLUX rows to STAR/PORT's Ghostty snapshot painter.
//! The broker owns the PTY. Never replay application escapes in the viewer.
use super::{BACKGROUND, GridRow, Rgba, RgbaImage, Row, starport};
use anyhow::{Result, ensure};
use egui::{Color32, FontFamily, FontId, Rect, Shape, pos2};
use ghostty_vt::{self as vt, RenderState};
use std::fmt::Write;
use unicode_width::UnicodeWidthStr;

pub(super) struct Starport {
    terminal: vt::Terminal,
    cols: u16,
    state: RenderState,
    painter: starport::PainterState,
    ctx: egui::Context,
    gpu: Option<super::gpu::Gpu>,
    atlas: egui::ColorImage,
    buffer: String,
}

impl Starport {
    pub fn new(family: &str) -> Result<Self> {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        for name in [
            "BlexMono Nerd Font Mono",
            "JetBrainsMono Nerd Font Mono",
            family,
        ] {
            let Some(id) = db.query(&fontdb::Query {
                families: &[fontdb::Family::Name(name)],
                ..Default::default()
            }) else {
                continue;
            };
            if let Some(data) = db.with_face_data(id, |bytes, index| {
                let mut data = egui::FontData::from_owned(bytes.to_vec());
                data.index = index;
                data.tweak.hinting = Some(false);
                data
            }) {
                fonts.font_data.insert(name.into(), data.into());
                let stack = fonts.families.entry(FontFamily::Monospace).or_default();
                stack.retain(|s| s != name);
                stack.insert(0, name.into());
            }
        }
        ctx.set_fonts(fonts);
        let mut terminal = vt::Terminal::new(vt::TerminalOptions {
            cols: 80,
            rows: 1,
            max_scrollback: 0,
        })?;
        terminal.set_default_bg_color(Some(BACKGROUND))?;
        terminal.set_glyph_protocol_enabled(false)?;
        terminal.set_clipboard_write_policy(vt::terminal::ClipboardWritePolicy::Deny);
        Ok(Self {
            terminal,
            cols: 80,
            state: RenderState::new()?,
            painter: starport::PainterState::new()?,
            ctx,
            gpu: match super::gpu::Gpu::new() {
                Ok(gpu) => Some(gpu),
                Err(e) => {
                    eprintln!("STAR/PORT GPU unavailable, using software rendering: {e}");
                    None
                }
            },
            atlas: egui::ColorImage::filled([1, 1], Color32::WHITE),
            buffer: String::new(),
        })
    }

    pub fn metrics(&mut self, pixels: f32) -> ([u16; 2], [[u16; 2]; 23]) {
        self.ctx.begin_pass(Default::default());
        let measure = |size| {
            let v = starport::cell_pixels(&self.ctx, &FontId::monospace(size));
            [v.x as u16, v.y as u16]
        };
        let metrics = (
            measure(pixels),
            std::array::from_fn(|i| measure((i + 10) as f32)),
        );
        if std::env::var_os("STAR_GRAPHICS_FONT_DEBUG").is_some() {
            eprintln!("STAR/PORT {pixels}px cell {:?}", metrics.0);
        }
        let mut pass = self.ctx.end_pass();
        self.upload(&mut pass);
        metrics
    }

    fn paint_row(
        &mut self,
        row: &Row,
        g: &GridRow,
        font: u32,
        top: f32,
        cursor: Option<(u16, [u8; 3])>,
    ) -> Result<()> {
        let cols = row
            .runs
            .iter()
            .try_fold(0u16, |n, r| n.checked_add(r.columns))
            .ok_or_else(|| anyhow::anyhow!("Invalid terminal row width"))?;
        ensure!(cols > 0, "Empty terminal grid");
        if cols != self.cols {
            self.terminal.resize(cols, 1, 1, 1)?;
            self.cols = cols;
        }
        // Absolute addresses preserve the broker's column boundaries even
        // when Unicode width tables disagree. The workspace overlays its cursor.
        let buf = &mut self.buffer;
        buf.clear();
        buf.push_str("\x1b[?25l\x1b[?7l\x1b[0m\x1b[H\x1b[2K");
        let mut col = 0;
        for run in &row.runs {
            write!(buf, "\x1b[{}G\x1b[0", col + 1)?;
            for (bit, code) in [(1, 1), (2, 2), (4, 3), (8, 4), (16, 7)] {
                if run.attributes & bit != 0 {
                    write!(buf, ";{code}")?;
                }
            }
            let [r, g, b] = run.foreground;
            let [x, y, z] = run.background;
            write!(buf, ";38;2;{r};{g};{b};48;2;{x};{y};{z}m")?;
            let start = buf.len();
            buf.extend(run.text.chars().filter(|c| !c.is_control()));
            let padding = usize::from(run.columns).saturating_sub(buf[start..].width());
            buf.extend(std::iter::repeat_n(' ', padding));
            col += run.columns;
        }
        if let Some((column, [r, g, b])) = cursor {
            self.terminal
                .set_default_cursor_color(Some(vt::style::RgbColor { r, g, b }))?;
            write!(buf, "\x1b[{}G\x1b[2 q\x1b[?25h", column + 1)?;
        }
        self.terminal.vt_write(buf.as_bytes());
        let snapshot = self.state.update(&self.terminal)?;
        let bounds = Rect::from_min_max(
            pos2(0., top),
            pos2(g.width.into(), top + f32::from(g.height)),
        );
        let painter = self
            .ctx
            .layer_painter(egui::LayerId::background())
            .with_clip_rect(bounds);
        let result = self.painter.paint(
            &snapshot,
            &painter,
            FontId::monospace(font as f32 / 1000.),
            true,
            |x, _, w| {
                Rect::from_min_max(
                    pos2(g.edge(x).into(), top),
                    pos2(g.edge((x + w as u16).min(cols)).into(), bounds.bottom()),
                )
            },
        );
        result?;
        snapshot.clean()?;
        Ok(())
    }

    fn upload(&mut self, pass: &mut egui::FullOutput) {
        for (id, delta) in pass.textures_delta.set.drain() {
            if id != egui::TextureId::default() {
                continue;
            }
            for delta in delta {
                if let Some(gpu) = self.gpu.as_mut() {
                    gpu.upload(id, &delta);
                    continue;
                }
                let egui::ImageData::Color(image) = delta.image;
                if let Some([x, y]) = delta.pos {
                    let width = self.atlas.width();
                    for (dy, row) in image.pixels.chunks(image.width()).enumerate() {
                        let start = (y + dy) * width + x;
                        self.atlas.pixels[start..start + row.len()].copy_from_slice(row);
                    }
                } else {
                    self.atlas = (*image).clone()
                }
            }
        }
        pass.textures_delta.clear();
    }

    pub fn batch(
        &mut self,
        rows: &[(&Row, GridRow)],
        font: u32,
        cursor: Option<[u16; 2]>,
        accent: [u8; 3],
    ) -> Result<Vec<RgbaImage>> {
        if rows.is_empty() {
            return Ok(vec![]);
        }
        let width = u32::from(rows[0].1.width);
        let height = rows.iter().map(|(_, g)| u32::from(g.height)).sum::<u32>();
        let bounds = Rect::from_min_max(pos2(0., 0.), pos2(width as f32, height as f32));
        self.ctx.begin_pass(egui::RawInput {
            screen_rect: Some(bounds),
            ..Default::default()
        });
        let mut top = 0.;
        let result = rows.iter().try_for_each(|(row, g)| {
            let block = cursor
                .filter(|[_, y]| *y == row.index)
                .map(|[x, _]| (x, accent));
            self.paint_row(row, g, font, top, block)?;
            top += f32::from(g.height);
            Ok::<_, anyhow::Error>(())
        });
        let mut pass = self.ctx.end_pass();
        self.upload(&mut pass);
        result?;
        let pixels = if let Some(gpu) = self.gpu.as_mut() {
            let jobs = self.ctx.tessellate(pass.shapes, pass.pixels_per_point);
            gpu.draw(&jobs, width, height)?
        } else {
            self.software(pass, width, height).into_raw()
        };
        let mut data = pixels.as_slice();
        Ok(rows
            .iter()
            .map(|(_, g)| {
                let (line, rest) = data.split_at(width as usize * g.height as usize * 4);
                data = rest;
                RgbaImage::from_raw(width, g.height.into(), line.to_vec()).unwrap()
            })
            .collect())
    }

    fn software(&self, pass: egui::FullOutput, width: u32, height: u32) -> RgbaImage {
        let mut out = RgbaImage::from_pixel(
            width,
            height,
            Rgba([BACKGROUND.r, BACKGROUND.g, BACKGROUND.b, 255]),
        );
        for item in pass.shapes {
            match item.shape {
                Shape::Rect(r) => fill(&mut out, r.rect, r.fill),
                Shape::LineSegment {
                    points: [a, b],
                    stroke,
                } => fill(
                    &mut out,
                    Rect::from_min_max(a, pos2(b.x, b.y + 1.)),
                    stroke.color,
                ),
                Shape::Text(t) => glyphs(&mut out, &self.atlas, &t),
                _ => {}
            }
        }
        out
    }

    #[cfg(test)]
    fn row(&mut self, row: &Row, g: &GridRow, font: u32) -> Result<RgbaImage> {
        Ok(self.batch(&[(row, *g)], font, None, [0; 3])?.remove(0))
    }
}

fn fill(out: &mut RgbaImage, rect: Rect, color: Color32) {
    let pixel = Rgba(color.to_array());
    for y in rect.top().round() as u32..(rect.bottom().round() as u32).min(out.height()) {
        for x in rect.left().round() as u32..(rect.right().round() as u32).min(out.width()) {
            out.put_pixel(x, y, pixel);
        }
    }
}

// PORT emits unrotated glyph quads. Sample their atlas directly into the
// native viewer's CPU backing store, including the shear on italic glyphs.
fn glyphs(out: &mut RgbaImage, atlas: &egui::ColorImage, t: &egui::epaint::TextShape) {
    for row in &t.galley.rows {
        let origin = t.pos.round() + row.pos.to_vec2();
        for quad in row.visuals.mesh.vertices.chunks_exact(4) {
            let [a, b, c, _] = quad else { continue };
            let color = if a.color == Color32::PLACEHOLDER {
                t.fallback_color
            } else {
                a.color
            };
            let h = (c.uv.y - a.uv.y) as usize;
            for dy in 0..h {
                let y = (origin.y + a.pos.y).round() as i32 + dy as i32;
                if !(0..out.height() as i32).contains(&y) {
                    continue;
                }
                let left = (origin.x + a.pos.x + (c.pos.x - a.pos.x) * dy as f32 / h as f32).round()
                    as i32;
                for dx in 0..(b.uv.x - a.uv.x) as usize {
                    let x = left + dx as i32;
                    if !(0..out.width() as i32).contains(&x) {
                        continue;
                    }
                    let alpha = u16::from(atlas[(a.uv.x as usize + dx, a.uv.y as usize + dy)].a());
                    let pixel = out.get_pixel_mut(x as u32, y as u32);
                    for i in 0..3 {
                        pixel[i] = ((u16::from(color[i]) * alpha
                            + u16::from(pixel[i]) * (255 - alpha)
                            + 127)
                            / 255) as u8;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use starcore::terminal_graphics::{Rect, Viewport, terminal_cells::Run};
    #[test]
    fn starport_renders_glyphs_styles_and_clears_reused_grid() -> Result<()> {
        let mut port = Starport::new("ZedMono Nerd Font Mono")?;
        for cols in [12, 4, 1, 8] {
            let grid = GridRow::new(
                Viewport {
                    columns: cols,
                    rows: 1,
                    width: u32::from(cols) * 10,
                    height: 20,
                    generation: 1,
                },
                Rect {
                    x: 0,
                    y: 0,
                    width: cols,
                    height: 1,
                },
                0,
            );
            let mut row = Row {
                index: 0,
                runs: vec![Run {
                    text: "A".into(),
                    foreground: [255, 128, 32],
                    background: [1, 2, 3],
                    attributes: 0,
                    columns: cols,
                }],
            };
            let img = port.row(&row, &grid, 15000)?;
            assert!(
                img.pixels().any(|p| p[0] > 80 && p[0] > p[1]),
                "missing glyph at {cols} columns"
            );
            row.runs[0].text.clear();
            row.runs[0].attributes = 16;
            let img = port.row(&row, &grid, 15000)?;
            assert!(
                img.pixels().all(|p| p.0 == [255, 128, 32, 255]),
                "cols {cols} first unexpected {:?}",
                img.enumerate_pixels()
                    .find(|(_, _, p)| p.0 != [255, 128, 32, 255])
            );
            row.runs[0].attributes = 8;
            let img = port.row(&row, &grid, 15000)?;
            assert_eq!(img.get_pixel(1, 19).0, [255, 128, 32, 255]);
            assert_eq!(img.get_pixel(1, 5).0, [1, 2, 3, 255]);
        }
        Ok(())
    }
}
