//! Physical coordinates, like winit's CursorMoved and the presented grid.
use starcore::{
    native_surface::{Cursor, CursorRegion, PixelRect as R},
    terminal_graphics::protocol::{Component, Scene},
};
use winit::window::CursorIcon;

#[derive(Default)]
pub struct Map {
    regions: Vec<CursorRegion>,
    pub accent: [u8; 3],
}

#[derive(Default, Copy, Clone, Debug, PartialEq, Eq)]
pub struct Hover {
    pub icon: CursorIcon,
    rect: Option<R>,
}

impl Map {
    pub fn take(scene: &mut Scene) -> Self {
        let mut regions = Vec::new();
        // Consume the controller's hit-only overlay. It must never create a
        // transparent full-window texture or invalidate cached terminal rows.
        if matches!(scene.components.last(),Some(Component::Surface{surface,..})
            if surface.background=="transparent" && surface.nodes.is_empty() && surface.hits.is_empty())
            && let Some(Component::Surface { surface, .. }) = scene.components.pop()
        {
            regions = surface.cursors;
        }
        let v = scene.viewport;
        let x = |n: u16| (u32::from(n) * v.width / u32::from(v.columns.max(1))) as u16;
        let y = |n: u16| (u32::from(n) * v.height / u32::from(v.rows.max(1))) as u16;
        for r in &scene.pointer_regions {
            regions.push(CursorRegion {
                cursor: Cursor::Pointer,
                rect: R::new(
                    x(r.x),
                    y(r.y),
                    x(r.x + r.width) - x(r.x),
                    y(r.y + r.height) - y(r.y),
                ),
            });
        }
        Self {
            regions,
            accent: crate::production_paint::color(&scene.accent).unwrap_or([132, 214, 255]),
        }
    }

    pub fn at(&self, [x, y]: [f64; 2], canvas: bool) -> Hover {
        let (x, y) = (x as u16, y as u16);
        let Some(i) = self.regions.iter().rposition(|h| h.rect.contains(x, y)) else {
            return Hover::default();
        };
        let h = self.regions[i];
        let icon = match h.cursor {
            Cursor::Pointer => CursorIcon::Pointer,
            Cursor::Text => CursorIcon::Text,
            Cursor::Grab => CursorIcon::Grab,
            Cursor::Grabbing => CursorIcon::Grabbing,
            Cursor::ColumnResize => CursorIcon::EwResize,
            Cursor::RowResize => CursorIcon::NsResize,
            _ => return Hover::default(),
        };
        if canvas && icon == CursorIcon::Text {
            return Hover { icon, rect: None };
        }
        // Never highlight a nested close button, ellipsis or scrollbar when
        // hovering its parent. Clip to the exposed portion under the pointer.
        let mut r = h.rect;
        for upper in &self.regions[i + 1..] {
            let u = upper.rect;
            let right = r.x + r.width;
            let bottom = r.y + r.height;
            if u.x >= right || u.y >= bottom || u.x + u.width <= r.x || u.y + u.height <= r.y {
                continue;
            }
            if u.x > x {
                r.width = u.x - r.x
            } else if u.x + u.width <= x {
                r.x = u.x + u.width;
                r.width = right - r.x
            } else if u.y > y {
                r.height = u.y - r.y
            } else {
                r.y = u.y + u.height;
                r.height = bottom - r.y
            }
        }
        Hover {
            icon,
            rect: Some(r),
        }
    }
}

impl Hover {
    pub fn divider(r: R) -> Self {
        Self {
            icon: CursorIcon::EwResize,
            rect: Some(R::new(r.x + r.width / 2 - 1, r.y, 2, r.height)),
        }
    }
    pub fn captured(self) -> Self {
        Self {
            icon: match self.icon {
                CursorIcon::Grab => CursorIcon::Grabbing,
                CursorIcon::NsResize | CursorIcon::EwResize | CursorIcon::Text => self.icon,
                _ => CursorIcon::Default,
            },
            rect: None,
        }
    }
    pub fn changes_pixels(self, other: Self) -> bool {
        self.rect != other.rect
    }
    pub fn paint(self, buf: &mut [u32], stride: usize, accent: [u8; 3]) {
        let Some(r) = self.rect else { return };
        let x = usize::from(r.x);
        let y = usize::from(r.y);
        let end = (x + usize::from(r.width)).min(stride);
        let bottom = (y + usize::from(r.height)).min(buf.len() / stride);
        // Chat targets span the left rail in both compact and soft themes.
        // Keep the stronger edge on buttons, links and drag handles.
        let chat = self.icon == CursorIcon::Pointer
            && r.x == 0
            && r.width >= 184
            && matches!(r.height, 28 | 32);
        let [red, green, blue] = accent;
        for row in y..bottom {
            for col in x..end {
                let dst = &mut buf[row * stride + col];
                let weight =
                    if !chat && (row == y || row + 1 == bottom || col == x || col + 1 == end) {
                        96u16
                    } else {
                        36
                    };
                let mut bytes = dst.to_le_bytes();
                for (channel, tint) in bytes.iter_mut().zip([blue, green, red]) {
                    *channel = ((u16::from(*channel) * (256 - weight) + u16::from(tint) * weight)
                        >> 8) as u8;
                }
                *dst = u32::from_le_bytes(bytes);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use starcore::{
        native_surface::{Surface, style::Style},
        terminal_graphics::protocol::{Rect, Viewport},
    };

    #[test]
    fn chat_hover_tints_the_entire_row_evenly() {
        for height in [28, 32] {
            let mut frame = vec![0; 220 * 40];
            let row = Hover {
                icon: CursorIcon::Pointer,
                rect: Some(R::new(0, 4, 212, height)),
            };
            row.paint(&mut frame, 220, [120, 200, 240]);
            for (i, pixel) in frame.into_iter().enumerate() {
                let inside = (4..4 + usize::from(height)).contains(&(i / 220)) && i % 220 < 212;
                assert_eq!(pixel, if inside { 0x101c21 } else { 0 });
            }
        }
    }

    #[test]
    fn nested_controls_block_parent_tint_and_disabled_regions_are_inert() {
        let mut layer = Surface::new(100, 80, "transparent".into());
        layer.cursor(R::new(0, 0, 100, 32), Cursor::Grab);
        layer.cursor(R::new(60, 4, 20, 20), Cursor::Pointer);
        layer.cursor(R::new(80, 0, 20, 32), Cursor::Default);
        let map = Map {
            regions: layer.cursors,
            ..Default::default()
        };
        let row = map.at([12., 12.], false);
        assert_eq!(row.captured().icon, CursorIcon::Grabbing);
        assert!(!row.changes_pixels(map.at([59.99, 12.], false)));
        assert_eq!(map.at([60., 12.], false).icon, CursorIcon::Pointer);
        assert_eq!(map.at([85., 12.], false), Hover::default());
        assert_eq!(map.at([2., 40.], false), Hover::default());
        let mut frame = vec![0; 107 * 80];
        row.paint(&mut frame, 107, [120, 200, 240]);
        assert_eq!(frame[0], 0x2d4b5a);
        assert_eq!(frame[107 + 1], 0x101c21);
        assert_eq!(frame[107 * 12 + 60], 0);
        assert_eq!(frame[107 * 32], 0);
    }

    #[test]
    fn physical_grid_scales_links_and_keeps_text_and_split_handles_distinct() {
        for scale in [1, 2] {
            let v = Viewport {
                width: 434 * scale,
                height: 768 * scale,
                columns: 62,
                rows: 48,
                generation: 1,
            };
            let mut scene = Style::default().scene(v);
            let mut layer = Surface::new(v.width as u16, v.height as u16, "transparent".into());
            layer.cursor(R::new(0, 0, 300, 300), Cursor::Text);
            layer.cursor(R::new(300, 0, 12, 300), Cursor::ColumnResize);
            layer.cursor(R::new(0, 300, 312, 12), Cursor::RowResize);
            scene.components.push(Component::Surface {
                rect: Rect {
                    x: 0,
                    y: 0,
                    width: 62,
                    height: 48,
                },
                surface: layer,
            });
            scene.pointer_regions.push(Rect {
                x: 2,
                y: 2,
                width: 6,
                height: 1,
            });
            let map = Map::take(&mut scene);
            let s = f64::from(scale);
            assert_eq!(map.at([14. * s, 32. * s], true).icon, CursorIcon::Pointer);
            let text = map.at([56. * s, 32. * s], true);
            assert_eq!(text.icon, CursorIcon::Text);
            assert_eq!(text.rect, None);
            assert_eq!(map.at([56. * s, 32. * s], false).icon, CursorIcon::Text);
            assert_eq!(
                map.at([305., 100.], true).captured().icon,
                CursorIcon::EwResize
            );
            assert_eq!(
                map.at([100., 305.], true).captured().icon,
                CursorIcon::NsResize
            );
            assert_eq!(map.at([434. * s, 40.], false), Hover::default());
        }
    }
}
