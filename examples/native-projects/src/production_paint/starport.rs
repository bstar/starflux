//! Shared STAR/PORT Ghostty snapshot painter for windows and embedded grids.
use super::egui::{
    self, Align2, Color32, FontId, Painter, Rect, Stroke, StrokeKind, epaint::text::VariationCoords,
};
use ghostty_vt::{
    self as vt,
    render::{CellIterator, Colors, CursorVisualStyle, RowIterator, Snapshot},
    screen::CellWide,
    style::{RgbColor, StyleColor, Underline},
};

pub const FONT_SIZE: f32 = 14.0;

pub fn cell_pixels(ctx: &egui::Context, font: &FontId) -> egui::Vec2 {
    let metrics =
        ctx.fonts_mut(|fonts| egui::vec2(fonts.glyph_width(font, 'M'), fonts.row_height(font)));
    (metrics * ctx.pixels_per_point())
        .round()
        .max(egui::Vec2::ONE)
}

pub struct PainterState {
    rows: RowIterator,
    cells: CellIterator,
}
impl PainterState {
    pub fn new() -> vt::error::Result<Self> {
        Ok(Self {
            rows: RowIterator::new()?,
            cells: CellIterator::new()?,
        })
    }
    pub fn paint(
        &mut self,
        snapshot: &Snapshot<'_>,
        painter: &Painter,
        font: FontId,
        focused: bool,
        cell_rect: impl Fn(u16, u16, f32) -> Rect,
    ) -> vt::error::Result<()> {
        let colors = snapshot.colors()?;
        let background = color(colors.background);
        let cursor = snapshot.cursor()?;
        let cursor_color = color(colors.cursor.unwrap_or(colors.foreground));
        let cursor_pos = cursor
            .viewport
            .filter(|_| cursor.visible)
            .map(|pos| (pos.x.saturating_sub(u16::from(pos.at_wide_tail)), pos.y));
        let mut rows = self.rows.update(snapshot)?;
        let mut grapheme = String::new();
        while let Some(row) = rows.next() {
            let y = row.viewport_y()? as u16;
            let selection = row.selection()?;
            let mut cells = self.cells.update(row)?;
            let mut x = 0;
            while let Some(cell) = cells.next() {
                let col = x;
                x += 1;
                let raw = cell.raw_cell()?;
                let has_cursor = cursor_pos == Some((col, y));
                // Image-only screens still have a full grid of empty cells.
                let selected = selection
                    .as_ref()
                    .is_some_and(|range| (range.start_x..=range.end_x).contains(&col));
                if !has_cursor
                    && !selected
                    && !raw.has_text()?
                    && !raw.has_styling()?
                    && raw.content_tag()? == vt::screen::CellContentTag::Codepoint
                {
                    continue;
                }
                let wide = raw.wide()?;
                if wide == CellWide::SpacerTail {
                    continue;
                }
                let rect = cell_rect(col, y, if wide == CellWide::Wide { 2.0 } else { 1.0 });
                let mut fg = cell
                    .fg_color()?
                    .map_or_else(|| color(colors.foreground), color);
                let mut bg = cell.bg_color()?.map_or(background, color);
                let style = cell.style()?;
                if style.inverse {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if style.faint {
                    fg = fg.gamma_multiply(0.6);
                }
                if selected {
                    fg = color(super::BACKGROUND);
                    bg = Color32::from_rgb(145, 208, 235);
                } else if has_cursor && focused && cursor.visual_style == CursorVisualStyle::Block {
                    fg = bg;
                    bg = cursor_color;
                }
                if bg != background {
                    painter.rect_filled(rect, 0.0, bg);
                }
                if !style.invisible {
                    grapheme.clear();
                    cell.graphemes_utf8(&mut grapheme)?;
                    if !grapheme.is_empty() && grapheme != " " {
                        if style.italic || style.bold {
                            let mut job = egui::text::LayoutJob::default();
                            let mut format = egui::TextFormat::simple(font.clone(), fg);
                            format.italics = style.italic;
                            if style.bold {
                                format.coords = VariationCoords::new([(b"wght", 700.0)]);
                            }
                            job.append(&grapheme, 0.0, format);
                            let galley = painter.fonts_mut(|fonts| fonts.layout_job(job));
                            painter.galley(rect.min, galley, fg);
                        } else {
                            painter.text(rect.min, Align2::LEFT_TOP, &grapheme, font.clone(), fg);
                        }
                    }
                    if style.underline != Underline::None {
                        let underline = style_color(style.underline_color, &colors).unwrap_or(fg);
                        horizontal_line(painter, rect, rect.bottom() - 1.0, underline);
                        if style.underline == Underline::Double {
                            horizontal_line(painter, rect, rect.bottom() - 3.0, underline);
                        }
                    }
                    if style.strikethrough {
                        horizontal_line(painter, rect, rect.center().y, fg);
                    }
                    if style.overline {
                        horizontal_line(painter, rect, rect.top() + 1.0, fg);
                    }
                }
                if has_cursor {
                    paint_cursor(painter, rect, cursor_color, cursor.visual_style, focused);
                }
            }
        }
        Ok(())
    }
}

pub(super) fn color(rgb: RgbColor) -> Color32 {
    Color32::from_rgb(rgb.r, rgb.g, rgb.b)
}

fn style_color(style: StyleColor, colors: &Colors) -> Option<Color32> {
    match style {
        StyleColor::None => None,
        StyleColor::Palette(index) => Some(color(colors.palette[usize::from(index.0)])),
        StyleColor::Rgb(rgb) => Some(color(rgb)),
    }
}

fn horizontal_line(painter: &Painter, rect: Rect, y: f32, color: Color32) {
    painter.line_segment(
        [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
        Stroke::new(1.0, color),
    );
}

fn paint_cursor(
    painter: &Painter,
    rect: Rect,
    color: Color32,
    style: CursorVisualStyle,
    focused: bool,
) {
    if !focused || style == CursorVisualStyle::BlockHollow {
        painter.rect_stroke(rect, 0.0, Stroke::new(1.0, color), StrokeKind::Inside);
    } else if style == CursorVisualStyle::Bar {
        painter.rect_filled(
            Rect::from_min_size(rect.min, egui::Vec2::new(1.5, rect.height())),
            0.0,
            color,
        );
    } else if style == CursorVisualStyle::Underline {
        horizontal_line(painter, rect, rect.bottom() - 1.0, color);
    }
}
