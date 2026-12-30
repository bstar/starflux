//! STAR/WM Settings publishes two RGB tiles on release, dark then light.
//! Glass is opt-in and only touches the project rail's background fill.
use super::{Component, Primitive, RgbaImage, Scene, color};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};
const W: usize = 252;
const H: usize = 996;
const BYTES: usize = W * H * 3;

#[derive(Default)]
pub(super) struct Glass {
    checked: Option<Instant>,
    stamp: Option<SystemTime>,
    tile: Vec<u8>,
}
impl Glass {
    pub fn changed(&mut self) -> bool {
        if self
            .checked
            .is_some_and(|t| t.elapsed() < Duration::from_millis(200))
        {
            return false;
        }
        self.checked = Some(Instant::now());
        let Some(dir) = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        else {
            return false;
        };
        let path = dir.join("starwm/playtronics/sidebar-glass-v1.rgb");
        let stamp = fs::metadata(&path)
            .ok()
            .filter(|m| m.is_file() && m.len() == (BYTES * 2) as u64)
            .and_then(|m| m.modified().ok());
        if self.stamp == stamp {
            return false;
        }
        self.stamp = stamp;
        self.tile = if stamp.is_some() {
            fs::read(path).unwrap_or_default()
        } else {
            Vec::new()
        };
        true
    }

    pub fn paint(&self, scene: &Scene, img: &mut RgbaImage) {
        if self.tile.len() != BYTES * 2 {
            return;
        }
        for component in &scene.components {
            let Component::Surface { surface, .. } = component else {
                continue;
            };
            let Some(toggle) = surface
                .hits
                .iter()
                .find(|h| h.action == "sidebar:toggle" && h.rect.x > 48)
            else {
                continue;
            };
            let width = usize::from(toggle.rect.x) + usize::from(toggle.rect.width) + 1;
            for node in &surface.nodes {
                if let Primitive::Fill {
                    rect, color: ink, ..
                } = node
                    && rect.x == 0
                    && rect.y == 0
                    && usize::from(rect.width) == width
                    && let Some(bg) = color(ink)
                {
                    self.apply(img, width, bg);
                    return;
                }
            }
        }
    }

    fn apply(&self, img: &mut RgbaImage, width: usize, bg: [u8; 3]) {
        let stride = img.width() as usize;
        if width < 2 || width >= stride {
            return;
        }
        let start = if bg[1] > 128 { BYTES } else { 0 };
        let tile = &self.tile[start..start + BYTES];
        let xs: Vec<_> = (0..width - 1).map(|x| x * W / width * 3).collect();
        for (y, row) in img.as_mut().chunks_exact_mut(stride * 4).enumerate() {
            let line = &tile[y % H * W * 3..];
            for (px, &i) in row.chunks_exact_mut(4).zip(&xs) {
                if px[..3] == bg && px[3] == 255 {
                    px[..3].copy_from_slice(&line[i..i + 3]);
                }
            }
        }
    }
}
#[test]
fn preserves_text_separator_and_terminal() {
    let glass = Glass {
        tile: vec![44; BYTES * 2],
        ..Default::default()
    };
    let mut img = RgbaImage::from_pixel(6, 1, starcore::image::Rgba([10, 10, 10, 255]));
    img.get_pixel_mut(1, 0).0 = [200; 4];
    glass.apply(&mut img, 4, [10; 3]);
    assert_eq!(img.get_pixel(0, 0).0, [44, 44, 44, 255]);
    assert_eq!(img.get_pixel(1, 0).0, [200; 4]);
    for x in 3..6 {
        assert_eq!(img.get_pixel(x, 0).0, [10, 10, 10, 255]);
    }
}
