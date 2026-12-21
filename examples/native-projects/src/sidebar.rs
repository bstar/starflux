//! The controller supplies hit targets and terminal geometry. During a slide,
//! composite the last fully drawn sidebar at the display's frame cadence.
use starcore::{
    image::RgbaImage,
    native_surface::PixelRect,
    terminal_graphics::{Component, Scene},
};
use std::time::Instant;

const SECONDS: f64 = 0.180;

#[derive(Default)]
pub(super) struct Sidebar {
    width: usize,
    height: usize,
    pixels: Vec<u32>,
    motion: Option<Motion>,
    expanded: bool,
    toggle: Option<PixelRect>,
}

struct Motion {
    at: Instant,
    from: f64,
    opening: bool,
    sample: usize,
}

impl Motion {
    fn phase(&self, now: Instant) -> f64 {
        let elapsed = now.saturating_duration_since(self.at).as_secs_f64() / SECONDS;
        (self.from + if self.opening { elapsed } else { -elapsed }).clamp(0., 1.)
    }

    fn update(&mut self, sample: usize, now: Instant) {
        if sample != self.sample {
            let opening = sample > self.sample;
            if opening != self.opening {
                self.from = self.phase(now);
                self.at = now;
                self.opening = opening;
            }
            self.sample = sample;
        }
    }
}

impl Sidebar {
    pub fn scene(&mut self, scene: &mut Scene, previous: &RgbaImage, now: Instant) {
        let mut moving = None;
        let mut toggle = None;
        for (index, component) in scene.components.iter().enumerate() {
            if let Component::Surface { surface, .. } = component {
                for hit in &surface.hits {
                    match hit.action.as_str() {
                        "sidebar:sliding" => moving = Some((index, usize::from(hit.rect.width))),
                        "sidebar:toggle" => toggle = Some(hit.rect),
                        _ => {}
                    }
                }
            }
        }
        let Some((index, sample)) = moving else {
            self.motion = None;
            if let Some(r) = toggle {
                self.expanded = r.x > 48;
                if self.expanded {
                    self.toggle = Some(r);
                    self.width = usize::from(r.x) + usize::from(r.width) + 1;
                }
            }
            return;
        };
        if !matches!(&scene.components[index], Component::Surface {surface, ..}
            if surface.background == "transparent")
        {
            self.motion = None;
            return;
        }
        if self.motion.is_none() && self.expanded {
            self.capture(previous);
        }
        if self.width == 0
            || sample > self.width
            || self.width >= scene.viewport.width as usize
            || self.height != scene.viewport.height as usize
            || self.pixels.is_empty()
        {
            self.motion = None;
            return;
        }
        let motion = self.motion.get_or_insert_with(|| Motion {
            at: now,
            // Invert the controller's smoothstep. The first visible
            // sample can arrive well into the transition.
            from: 0.5 - ((1. - 2. * sample as f64 / self.width as f64).asin() / 3.).sin(),
            opening: !self.expanded,
            sample,
        });
        motion.update(sample, now);
        // Keep the live hit regions, but don't rasterize the list and blend
        // a transparent foreground over millions of terminal pixels per tick.
        if let Component::Surface { surface, .. } = &mut scene.components[index] {
            surface.retain_nodes(|_| false);
        }
    }

    pub fn active(&self) -> bool {
        self.motion.is_some()
    }

    fn capture(&mut self, image: &RgbaImage) {
        self.pixels.clear();
        self.height = image.height() as usize;
        let stride = image.width() as usize;
        if self.width == 0 || self.width >= stride || self.width > 512 {
            return;
        }
        self.pixels.reserve(self.width * self.height);
        for row in image.as_raw().chunks_exact(stride * 4) {
            self.pixels.extend(
                row[..self.width * 4]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|p| u32::from_le_bytes([p[2], p[1], p[0], 0])),
            );
        }
    }

    pub fn compose(&self, buffer: &mut [u32], stride: usize, now: Instant) -> bool {
        let Some(m) = &self.motion else { return false };
        if stride < self.width || buffer.len() / stride < self.height {
            return false;
        }
        let phase = m.phase(now);
        let progress = phase * phase * (3. - 2. * phase);
        let visible = (self.width as f64 * progress).round() as usize;
        let skip = self.width - visible;
        for (row, panel) in buffer
            .chunks_exact_mut(stride)
            .zip(self.pixels.chunks_exact(self.width))
        {
            row[..visible].copy_from_slice(&panel[skip..]);
        }
        // The toggle stays accessible in the header even after the list
        // leaves the viewport. Move its icon independently of the list.
        if let Some(r) = self.toggle {
            let cx = usize::from(r.x) + usize::from(r.width) / 2;
            let cy = usize::from(r.y) + usize::from(r.height) / 2;
            let target = (28. + (cx as f64 - 28.) * progress).round() as usize;
            if cx >= 12 && cy >= 12 && cx + 12 < self.width && target + 12 <= stride {
                for y in cy - 12..(cy + 12).min(self.height) {
                    let panel = &self.pixels[y * self.width..][..self.width];
                    let row = &mut buffer[y * stride..][..stride];
                    let left = (cx - 12).saturating_sub(skip);
                    let right = (cx + 12).saturating_sub(skip);
                    row[left..right].fill(panel[cx - 12]);
                    row[target - 12..target + 12].copy_from_slice(&panel[cx - 12..cx + 12]);
                }
            }
        }
        if m.opening { phase < 1. } else { phase > 0. }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use starcore::{
        image::Rgba,
        native_surface::{HitRegion, Surface},
        ratatui::buffer::Buffer,
        terminal_graphics::{Rect, Viewport},
    };
    use std::time::Duration;

    #[test]
    fn reversal_retraces_travel_and_stops_at_endpoint() {
        let at = Instant::now();
        let mut m = Motion {
            at,
            from: 1.,
            opening: false,
            sample: 252,
        };
        let halfway = at + Duration::from_millis(90);
        m.update(126, halfway);
        assert_eq!(m.phase(halfway), 0.5);
        m.update(127, halfway);
        assert_eq!(m.phase(halfway), 0.5);
        assert_eq!(m.phase(at + Duration::from_millis(180)), 1.);
    }

    #[test]
    fn composition_clips_to_each_row_and_leaves_padding_alone() {
        let at = Instant::now();
        let mut sidebar = Sidebar {
            width: 4,
            ..Default::default()
        };
        sidebar.capture(&RgbaImage::from_fn(6, 2, |x, y| {
            Rgba([0, 0, (x + 10 * y) as u8, 255])
        }));
        sidebar.motion = Some(Motion {
            at,
            from: 1.,
            opening: false,
            sample: 4,
        });
        let mut buf = [99; 12];
        assert!(sidebar.compose(&mut buf, 6, at + Duration::from_millis(90)));
        assert_eq!(buf, [2, 3, 99, 99, 99, 99, 12, 13, 99, 99, 99, 99]);
        assert!(!sidebar.compose(&mut buf, 6, at + Duration::from_millis(180)));
        assert!(!sidebar.compose(&mut buf, 3, at));
    }

    #[test]
    fn instant_layout_changes_never_start_a_slide() {
        let viewport = Viewport {
            columns: 100,
            rows: 30,
            width: 700,
            height: 480,
            generation: 1,
        };
        let grid = Buffer::empty(starcore::ratatui::layout::Rect::new(0, 0, 100, 30));
        let mut scene = Scene::from_buffer(&grid, viewport, 1);
        let mut sidebar = Sidebar::default();
        let image = RgbaImage::new(700, 480);
        for (x, w) in [(212, 39), (12, 32), (212, 39)] {
            let mut surface = Surface::new(700, 480, "#16181a".into());
            surface.hits.push(HitRegion {
                rect: PixelRect::new(x, 0, w, 32),
                action: "sidebar:toggle".into(),
            });
            scene.components = vec![Component::Surface {
                rect: Rect {
                    x: 0,
                    y: 0,
                    width: 100,
                    height: 30,
                },
                surface,
            }];
            sidebar.scene(&mut scene, &image, Instant::now());
            assert!(!sidebar.active());
            assert!(sidebar.pixels.is_empty());
        }
    }
}
