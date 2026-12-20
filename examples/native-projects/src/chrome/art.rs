//! Pixel-aligned strokes for the reference line icons and contour illustration.
use starcore::image::{Pixel, Rgba, RgbaImage};

pub(super) fn rgb(color: &str) -> [u8; 3] {
    let packed = packed(color).to_be_bytes();
    [packed[1], packed[2], packed[3]]
}

pub(super) fn packed(color: &str) -> u32 {
    u32::from_str_radix(&color[1..], 16).expect("chrome palette uses RGB hex")
}

type Point = (f32, f32);

struct Stroke {
    width: u32,
    height: u32,
    coverage: Vec<f32>,
}

impl Stroke {
    fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            coverage: vec![0.; (width * height) as usize],
        }
    }

    fn path(&mut self, points: &[Point], weight: f32) {
        let edge = weight / 2. + 0.5;
        for segment in points.windows(2) {
            let [(ax, ay), (bx, by)] = [segment[0], segment[1]];
            let vx = bx - ax;
            let vy = by - ay;
            let length_squared = vx * vx + vy * vy;
            let left = (ax.min(bx) - edge).floor().max(0.) as u32;
            let top = (ay.min(by) - edge).floor().max(0.) as u32;
            let right = ((ax.max(bx) + edge).ceil() as u32).min(self.width);
            let bottom = ((ay.max(by) + edge).ceil() as u32).min(self.height);
            for y in top..bottom {
                for x in left..right {
                    let dx = x as f32 + 0.5 - ax;
                    let dy = y as f32 + 0.5 - ay;
                    let t = if length_squared == 0. {
                        0.
                    } else {
                        ((vx * dx + vy * dy) / length_squared).clamp(0., 1.)
                    };
                    let distance = (dx - t * vx).hypot(dy - t * vy);
                    let cover = (edge - distance).clamp(0., 1.);
                    let pixel = &mut self.coverage[(y * self.width + x) as usize];
                    *pixel = pixel.max(cover);
                }
            }
        }
    }

    fn composite(self, image: &mut RgbaImage, color: &str, opacity: f32) {
        let [r, g, b] = rgb(color);
        for (pixel, coverage) in image.pixels_mut().zip(self.coverage) {
            if coverage > 0. {
                pixel.blend(&Rgba([r, g, b, (255. * opacity * coverage).round() as u8]));
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Icon {
    Project(usize),
    Codex,
    Claude,
    Terminal,
    Sessions,
    Layout,
    Search,
    Split,
    Zoom,
    Keyboard,
    Branch,
    Host,
    Menu,
    Down,
    Right,
    More,
    Close,
}

pub(super) const PROJECT_COLORS: [&str; 8] = [
    "#8BD9FF", "#CCB1FF", "#FFB294", "#91E5C1", "#FFD290", "#FF929E", "#AFBAC6", "#ACA6FF",
];

impl Icon {
    pub(super) fn draw(self, size: u16, color: &str) -> RgbaImage {
        let size = u32::from(size);
        let mut image = RgbaImage::new(size, size);
        let mut stroke = Stroke::new(size, size);
        let scale = size as f32 / 24.;
        let mut path = |points: &[Point]| {
            let points: Vec<_> = points
                .iter()
                .map(|&(x, y)| (scale * x, scale * y))
                .collect();
            stroke.path(&points, 1.6 * scale);
        };
        match self {
            Self::Project(index) => match index % PROJECT_COLORS.len() {
                0 => {
                    path(&[
                        (2., 19.),
                        (9., 5.),
                        (12., 11.),
                        (15., 5.),
                        (22., 19.),
                        (2., 19.),
                    ]);
                    path(&[(8., 19.), (12., 11.), (16., 19.)]);
                }
                1 => {
                    path(&[(12., 2.), (2., 19.), (22., 19.), (12., 2.), (12., 19.)]);
                    path(&[(7., 12.), (17., 12.)]);
                }
                2 => {
                    path(&[(3., 8.), (20., 8.), (15., 3.)]);
                    path(&[(21., 16.), (4., 16.), (9., 21.)]);
                }
                3 => {
                    for y in [9., 16.] {
                        path(&[
                            (2., y),
                            (4., y - 2.),
                            (6., y - 3.),
                            (8., y - 2.),
                            (12., y),
                            (16., y + 2.),
                            (18., y + 3.),
                            (20., y + 2.),
                            (22., y),
                        ]);
                    }
                }
                4 => path(&[(3., 11.), (21., 3.), (13., 21.), (11., 13.), (3., 11.)]),
                5 => {
                    path(&[
                        (12., 2.),
                        (7., 7.),
                        (4.5, 12.),
                        (4.5, 16.),
                        (7., 20.),
                        (12., 22.),
                        (17., 20.),
                        (19.5, 16.),
                        (19.5, 12.),
                        (17., 7.),
                        (12., 2.),
                    ]);
                    path(&[(12., 12.), (16., 20.), (8., 20.), (12., 12.)]);
                }
                6 => {
                    path(&[
                        (3., 7.),
                        (12., 2.),
                        (21., 7.),
                        (21., 17.),
                        (12., 22.),
                        (3., 17.),
                        (3., 7.),
                    ]);
                    path(&[(3., 7.), (12., 12.), (21., 7.)]);
                    path(&[(12., 12.), (12., 22.)]);
                }
                _ => {
                    path(&circle(12., 12., 7.));
                    path(&[(2., 18.), (22., 6.)]);
                }
            },
            Self::Codex => {
                path(&[
                    (12., 2.),
                    (21., 7.),
                    (21., 17.),
                    (12., 22.),
                    (3., 17.),
                    (3., 7.),
                    (12., 2.),
                ]);
                path(&[(7., 9.), (10., 12.), (7., 15.)]);
                path(&[(12., 15.), (17., 15.)]);
            }
            Self::Claude => {
                for index in 0..8 {
                    let angle = index as f32 * std::f32::consts::PI / 8.;
                    let (dy, dx) = angle.sin_cos();
                    path(&[
                        (12. - 11. * dx, 12. - 11. * dy),
                        (12. + 11. * dx, 12. + 11. * dy),
                    ]);
                }
            }
            Self::Terminal => {
                path(&[(4., 6.), (10., 12.), (4., 18.)]);
                path(&[(13., 18.), (20., 18.)]);
            }
            Self::Sessions => {
                path(&[(7., 4.), (21., 4.), (21., 15.)]);
                path(&[(3., 8.), (17., 8.), (17., 20.), (3., 20.), (3., 8.)]);
                path(&[(6., 11.), (9., 14.), (6., 17.)]);
                path(&[(11., 17.), (14., 17.)]);
            }
            Self::Layout | Self::Split => {
                path(&[(3., 4.), (21., 4.), (21., 20.), (3., 20.), (3., 4.)]);
                if matches!(self, Self::Layout) {
                    path(&[(8., 4.), (8., 20.)]);
                    path(&[(11., 8.), (18., 8.)]);
                    path(&[(11., 12.), (16., 12.)]);
                } else {
                    path(&[(12., 4.), (12., 20.)]);
                }
            }
            Self::Search => {
                path(&circle(10., 10., 7.));
                path(&[(15., 15.), (21., 21.)]);
            }
            Self::Zoom => {
                path(&[(4., 10.), (4., 4.), (10., 4.)]);
                path(&[(14., 4.), (20., 4.), (20., 10.)]);
                path(&[(20., 14.), (20., 20.), (14., 20.)]);
                path(&[(10., 20.), (4., 20.), (4., 14.)]);
            }
            Self::Keyboard => {
                path(&[(2., 5.), (22., 5.), (22., 19.), (2., 19.), (2., 5.)]);
                for x in [6., 10., 14., 18.] {
                    path(&[(x, 10.), (x + 0.1, 10.)]);
                }
                path(&[(8., 15.), (16., 15.)]);
            }
            Self::Branch => {
                path(&[(6., 3.), (6., 15.)]);
                path(&circle(6., 18., 3.));
                path(&circle(18., 5., 3.));
                path(&[
                    (6., 13.),
                    (10., 12.8),
                    (13., 12.2),
                    (16., 11.),
                    (17.4, 9.4),
                    (18., 8.),
                ]);
            }
            Self::Host => {
                path(&[(2., 4.), (22., 4.), (22., 17.), (2., 17.), (2., 4.)]);
                path(&[(12., 17.), (12., 21.)]);
                path(&[(8., 21.), (16., 21.)]);
            }
            Self::Menu => {
                for y in [6., 12., 18.] {
                    path(&[(3., y), (21., y)]);
                }
            }
            Self::Down => path(&[(5., 8.), (12., 15.), (19., 8.)]),
            Self::Right => path(&[(9., 5.), (16., 12.), (9., 19.)]),
            Self::More => {
                for x in [5., 12., 19.] {
                    path(&[(x, 12.), (x + 0.1, 12.)]);
                }
            }
            Self::Close => {
                path(&[(6., 6.), (18., 18.)]);
                path(&[(18., 6.), (6., 18.)]);
            }
        }
        stroke.composite(&mut image, color, 1.);
        image
    }
}

fn circle(x: f32, y: f32, radius: f32) -> Vec<Point> {
    (0..=24)
        .map(|step| {
            let (sine, cosine) = (step as f32 / 24. * std::f32::consts::TAU).sin_cos();
            (x + radius * cosine, y + radius * sine)
        })
        .collect()
}

pub(super) fn contours(width: u16, height: u16, accent: &str) -> RgbaImage {
    let mut art = RgbaImage::new(width.into(), height.into());
    let stroke = || Stroke::new(width.into(), height.into());
    let stretch = |&(x, y): &Point| (x * f32::from(width) / 490., y * f32::from(height) / 106.);
    let draw = |layer: &mut Stroke, path: &[Point]| {
        let pixels: Vec<_> = path.iter().map(stretch).collect();
        layer.path(&pixels, 0.85);
    };
    let mut grid = stroke();
    for x in [95., 180., 265., 350., 435.] {
        for y in (12..102).step_by(6).map(|y| y as f32) {
            draw(&mut grid, &[(x, y), (x, y + 1.)]);
        }
    }
    for (start, y) in [(50, 30.), (18, 60.), (0, 90.)] {
        for x in (start..490).step_by(6).map(|x| x as f32) {
            draw(&mut grid, &[(x, y), (x + 1., y)]);
        }
    }
    grid.composite(&mut art, "#394147", 1.);
    for line in 0..23 {
        let i = line as f32;
        let points: Vec<_> = (-5..=500)
            .step_by(4)
            .map(|x| {
                let x = x as f32;
                let peak = |center: f32, width: f32| (-((x - center) / width).powi(2)).exp();
                let y = 99. + i * 1.9
                    - 38. * peak(133. + i * 3., 62.)
                    - 71. * peak(267. + i * 4., 60.)
                    - 36. * peak(434. - i * 1.5, 50.)
                    + 6. * (x * 0.057 + i * 0.22).sin()
                    + 2. * (x * 0.13 + i * 0.3).sin();
                (x, y)
            })
            .collect();
        let mut contour = stroke();
        draw(&mut contour, &points);
        let color = match line {
            0..8 => accent,
            8..16 => "#9FBBFF",
            _ => "#C9A4FA",
        };
        contour.composite(&mut art, color, 0.76 - i * 0.021);
    }
    let mut marker = stroke();
    draw(&mut marker, &[(270., 9.), (270., 21.)]);
    draw(&mut marker, &[(264., 15.), (276., 15.)]);
    marker.composite(&mut art, "#FFCA87", 1.);
    art
}
