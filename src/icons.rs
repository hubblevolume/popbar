use crate::model::ActionId;
use egui::{Color32, Painter, Pos2, Rect, Stroke};
use std::ffi::{c_char, CStr};

#[derive(Clone, Copy, Debug, Hash)]
pub enum Glyph {
    Search,
    Link,
    Puzzle,
    Translate,
    Scissors,
    Copy,
    Paste,
    Folder,
    Book,
    Mail,
    Spelling,
    Restore,
}

impl From<ActionId> for Glyph {
    fn from(a: ActionId) -> Self {
        match a {
            ActionId::Search => Glyph::Search,
            ActionId::OpenLink => Glyph::Link,
            ActionId::Cut => Glyph::Scissors,
            ActionId::Copy => Glyph::Copy,
            ActionId::Paste => Glyph::Paste,
            ActionId::RevealFile => Glyph::Folder,
            ActionId::Lookup => Glyph::Book,
            ActionId::Mail => Glyph::Mail,
            ActionId::Spelling => Glyph::Spelling,
        }
    }
}

impl Glyph {
    pub fn extension(id: &str) -> Self {
        if crate::extensions::is_bob(id) {
            Self::Translate
        } else {
            Self::Puzzle
        }
    }

    pub fn symbol(self) -> &'static CStr {
        match self {
            Self::Search => c"magnifyingglass",
            Self::Link => c"link",
            Self::Puzzle => c"puzzlepiece",
            Self::Translate => c"character.bubble",
            Self::Scissors => c"scissors",
            Self::Copy => c"doc.on.doc",
            Self::Paste => c"doc.on.clipboard",
            Self::Folder => c"folder",
            Self::Book => c"book",
            Self::Mail => c"envelope",
            Self::Spelling => c"textformat.abc",
            Self::Restore => c"arrow.counterclockwise",
        }
    }
}

fn pixel_aligned_square(rect: Rect, ppp: f32) -> (Rect, usize) {
    let side_px = (rect.width().min(rect.height()) * ppp).round().max(1.0);
    let center = rect.center();
    let left = (center.x * ppp - side_px / 2.0).round() / ppp;
    let top = (center.y * ppp - side_px / 2.0).round() / ppp;
    let aligned = Rect::from_min_size(Pos2::new(left, top), egui::Vec2::splat(side_px / ppp));
    (aligned, side_px.min(128.0) as usize)
}

/// Paint the shared hand-drawn action glyphs at backing resolution, retaining
/// AppKit system symbols for other controls and extension fallbacks.
pub fn paint_glyph(painter: &Painter, rect: Rect, glyph: Glyph, color: Color32) {
    if rect.width().min(rect.height()) <= 0.0 {
        return;
    }
    let ctx = painter.ctx();
    let (r, pixels) = pixel_aligned_square(rect, ctx.pixels_per_point());
    let s = r.width();
    // Quarter-point buckets bound cache growth as zoom or hover scale changes.
    let points = (s * 4.0).round().max(1.0) as u16;
    let id = egui::Id::unique(("popbar-system-glyph", glyph, pixels, points));
    let cached = ctx.data(|data| data.get_temp::<Option<egui::TextureHandle>>(id));
    let texture = cached.unwrap_or_else(|| {
        let pixels_rgba = if let Some(paths) = glyph.artwork() {
            let mut rgba = vec![0; pixels * pixels * 4];
            raster_action(paths, &mut rgba, pixels);
            Some(rgba)
        } else {
            crate::mac::symbol_pixels(glyph.symbol(), pixels, f32::from(points) / 4.0)
        };
        let result = pixels_rgba.map(|rgba| {
            ctx.load_texture(
                format!("PopBar {glyph:?} {pixels}px"),
                egui::ColorImage::from_rgba_unmultiplied([pixels, pixels], &rgba),
                egui::TextureOptions::LINEAR,
            )
        });
        ctx.data_mut(|data| data.insert_temp(id, result.clone()));
        result
    });
    if let Some(texture) = texture {
        painter.image(
            texture.id(),
            r,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            color,
        );
        return;
    }
    // Original line art is a fallback if AppKit cannot rasterize a symbol.
    let width = (s * 0.088).clamp(1.05, 2.8);
    let stroke = Stroke::new(width, color);
    let p = |x: f32, y: f32| Pos2::new(r.left() + r.width() * x, r.top() + r.height() * y);
    let seg = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([p(a.0, a.1), p(b.0, b.1)], stroke);
    };
    match glyph {
        Glyph::Puzzle => {
            // An original jigsaw outline: a notch on top, a tab on the right.
            let mut points = vec![p(0.24, 0.24), p(0.41, 0.24)];
            for i in 0..=10 {
                let a = std::f32::consts::PI * (1.0 - i as f32 / 10.0);
                points.push(p(0.5 + 0.09 * a.cos(), 0.24 + 0.09 * a.sin()));
            }
            points.push(p(0.80, 0.24));
            points.push(p(0.80, 0.41));
            for i in 0..=10 {
                let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * (i as f32 / 10.0);
                points.push(p(0.80 + 0.09 * a.cos(), 0.5 + 0.09 * a.sin()));
            }
            points.push(p(0.80, 0.80));
            points.push(p(0.24, 0.80));
            points.push(p(0.24, 0.24));
            painter.add(egui::Shape::line(points, stroke));
        }
        Glyph::Translate => {
            painter.circle_stroke(r.center(), s * 0.36, stroke);
            seg((0.5, 0.14), (0.5, 0.86));
            seg((0.14, 0.5), (0.86, 0.5));
        }
        Glyph::Restore => {
            let arc = (0..=20)
                .map(|i| {
                    let a = -2.45 + std::f32::consts::TAU * 0.77 * i as f32 / 20.0;
                    let (sin, cos) = a.sin_cos();
                    p(0.5 + 0.31 * cos, 0.5 + 0.31 * sin)
                })
                .collect();
            painter.add(egui::Shape::line(arc, stroke));
            seg((0.25, 0.19), (0.25, 0.36));
            seg((0.25, 0.36), (0.42, 0.36));
        }
        // The nine built-in actions have already received their outline masks.
        _ => {}
    }
}

const ACTION_GLYPHS: [Glyph; 9] = [
    Glyph::Search,
    Glyph::Link,
    Glyph::Scissors,
    Glyph::Copy,
    Glyph::Paste,
    Glyph::Folder,
    Glyph::Book,
    Glyph::Mail,
    Glyph::Spelling,
];

#[derive(Clone, Copy)]
enum Ink {
    Line(&'static [Point]),
    Ring(Point, f32),
}

impl Glyph {
    fn artwork(self) -> Option<&'static [Ink]> {
        use Ink::{Line, Ring};
        Some(match self {
            Self::Search => &[Ring((10.2, 10.2), 5.9), Line(&[(14.5, 14.5), (19.6, 19.6)])],
            Self::Link => &[
                Line(&[
                    (10.2, 8.2),
                    (12.5, 5.9),
                    (14.4, 4.9),
                    (16.5, 4.9),
                    (18.1, 5.9),
                    (19.1, 7.5),
                    (19.1, 9.6),
                    (18.1, 11.5),
                    (15.8, 13.8),
                ]),
                Line(&[
                    (8.2, 10.2),
                    (5.9, 12.5),
                    (4.9, 14.4),
                    (4.9, 16.5),
                    (5.9, 18.1),
                    (7.5, 19.1),
                    (9.6, 19.1),
                    (11.5, 18.1),
                    (13.8, 15.8),
                ]),
                Line(&[(9.7, 14.3), (14.3, 9.7)]),
            ],
            Self::Scissors => &[
                Ring((6.4, 17.7), 2.7),
                Ring((17.6, 17.7), 2.7),
                Line(&[(8.4, 15.9), (19.8, 4.5)]),
                Line(&[(15.6, 15.9), (4.2, 4.5)]),
            ],
            Self::Copy => &[
                // Stop the rear sheet where it passes behind the front sheet.
                Line(&[
                    (8.5, 6.5),
                    (8.5, 4.8),
                    (9.5, 3.8),
                    (18.3, 3.8),
                    (19.3, 4.8),
                    (19.3, 15.5),
                    (18.3, 16.5),
                    (16.0, 16.5),
                ]),
                Line(&[
                    (5.7, 7.6),
                    (14.7, 7.6),
                    (15.7, 8.6),
                    (15.7, 19.2),
                    (14.7, 20.2),
                    (5.7, 20.2),
                    (4.7, 19.2),
                    (4.7, 8.6),
                    (5.7, 7.6),
                ]),
            ],
            Self::Paste => &[
                // A single clipboard with an unmistakable top clip, not a second sheet.
                Line(&[
                    (8.3, 6.3),
                    (6.2, 6.3),
                    (5.1, 7.4),
                    (5.1, 19.2),
                    (6.2, 20.3),
                    (17.8, 20.3),
                    (18.9, 19.2),
                    (18.9, 7.4),
                    (17.8, 6.3),
                    (15.7, 6.3),
                ]),
                Line(&[
                    (8.3, 7.2),
                    (8.3, 5.0),
                    (9.4, 3.9),
                    (14.6, 3.9),
                    (15.7, 5.0),
                    (15.7, 7.2),
                    (8.3, 7.2),
                ]),
                Line(&[(8.8, 12.0), (15.2, 12.0)]),
                Line(&[(8.8, 15.8), (13.2, 15.8)]),
            ],
            Self::Folder => &[Line(&[
                (4.5, 5.2),
                (9.5, 5.2),
                (11.8, 7.6),
                (19.4, 7.6),
                (20.7, 8.9),
                (20.7, 17.5),
                (19.5, 18.7),
                (4.5, 18.7),
                (3.3, 17.5),
                (3.3, 6.4),
                (4.5, 5.2),
            ])],
            Self::Book => &[Line(&[
                (12.0, 6.4),
                (9.0, 5.0),
                (5.0, 5.0),
                (3.5, 5.6),
                (3.5, 17.6),
                (5.2, 17.1),
                (9.0, 17.1),
                (12.0, 18.7),
                (15.0, 17.1),
                (18.8, 17.1),
                (20.5, 17.6),
                (20.5, 5.6),
                (19.0, 5.0),
                (15.0, 5.0),
                (12.0, 6.4),
                (12.0, 18.7),
            ])],
            Self::Mail => &[
                Line(&[
                    (5.0, 5.8),
                    (19.0, 5.8),
                    (20.5, 7.3),
                    (20.5, 16.7),
                    (19.0, 18.2),
                    (5.0, 18.2),
                    (3.5, 16.7),
                    (3.5, 7.3),
                    (5.0, 5.8),
                ]),
                Line(&[(4.0, 7.0), (12.0, 12.8), (20.0, 7.0)]),
            ],
            Self::Spelling => &[
                Line(&[(4.0, 15.6), (8.6, 4.7), (13.3, 15.6)]),
                Line(&[(5.6, 12.0), (11.4, 12.0)]),
                Line(&[(12.7, 17.4), (15.3, 20.0), (20.5, 14.1)]),
            ],
            _ => return None,
        })
    }
}

fn raster_action(paths: &[Ink], rgba: &mut [u8], side: usize) {
    // All nine are built in the same 24-unit frame with one 1.7-unit rounded pen.
    let step = 24.0 / side as f32;
    for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let point = (
            ((i % side) as f32 + 0.5) * step,
            ((i / side) as f32 + 0.5) * step,
        );
        let mut distance_sq = f32::INFINITY;
        for path in paths {
            match path {
                Ink::Line(vertices) => {
                    for pair in vertices.windows(2) {
                        distance_sq = distance_sq.min(segment_distance_sq(point, pair[0], pair[1]));
                    }
                }
                Ink::Ring((x, y), radius) => {
                    let distance = (point.0 - x).hypot(point.1 - y) - radius;
                    distance_sq = distance_sq.min(distance * distance);
                }
            }
        }
        let alpha = (0.5 + (0.85 - distance_sq.sqrt()) / step).clamp(0.0, 1.0);
        pixel.copy_from_slice(&[255, 255, 255, (255.0 * alpha).round() as u8]);
    }
}

/// Optional AppKit bridge. The name is the existing SF Symbol identifier; the
/// bitmap is straight white RGBA in top-to-bottom row order for template tinting.
///
/// # Safety
/// Non-null `symbol` must be a valid C string, and non-null `rgba` must be
/// writable for `pixels * pixels * 4` bytes without overlapping the string.
#[no_mangle]
pub unsafe extern "C" fn pb_action_glyph_rgba(
    symbol: *const c_char,
    rgba: *mut u8,
    pixels: usize,
) -> u32 {
    if symbol.is_null() || rgba.is_null() || !(8..=128).contains(&pixels) {
        return 0;
    }
    // SAFETY: the bridge caller supplies a readable, NUL-terminated string.
    let name = unsafe { CStr::from_ptr(symbol) };
    let Some(paths) = ACTION_GLYPHS
        .iter()
        .find(|glyph| glyph.symbol() == name)
        .and_then(|glyph| glyph.artwork())
    else {
        return 0;
    };
    // SAFETY: the caller provides the validated size of a writable RGBA buffer.
    let buffer = unsafe { std::slice::from_raw_parts_mut(rgba, pixels * pixels * 4) };
    raster_action(paths, buffer, pixels);
    1
}

/// Paint the same original mark used in Finder and the Dock, directly at the
/// title bar's backing size so the fold and notch are not resampled.
pub fn paint_app_mark(painter: &Painter, rect: Rect) {
    let ctx = painter.ctx();
    let (rect, side) = pixel_aligned_square(rect, ctx.pixels_per_point());
    let id = egui::Id::unique(("popbar-app-mark-texture", side));
    let cached = ctx.data(|data| data.get_temp::<egui::TextureHandle>(id));
    let texture = cached.unwrap_or_else(|| {
        let pixels = app_icon_rgba(side);
        let texture = ctx.load_texture(
            "PopBar app icon",
            egui::ColorImage::from_rgba_unmultiplied([side, side], &pixels),
            egui::TextureOptions::LINEAR,
        );
        ctx.data_mut(|data| data.insert_temp(id, texture.clone()));
        texture
    });
    painter.image(
        texture.id(),
        rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
}

/// Rasterize the folded bookmark used by the app, Finder and the Dock.
/// The tiny canvases use dedicated, grid-tuned geometry instead of downsampling
/// the layered artwork. Only the two defining details (notch and fold) survive.
pub fn app_icon_rgba(size: usize) -> Vec<u8> {
    let mut rgba = vec![0; size * size * 4];
    let step = 1.0 / size as f32;
    let mark = match size {
        0..=16 => MARK_16,
        17..=32 => MARK_32,
        _ => MARK_LARGE,
    };
    for y in 0..size {
        for x in 0..size {
            let u = (x as f32 + 0.5) * step;
            let v = (y as f32 + 0.5) * step;
            let sample = icon_sample(u, v, step, mark, size > 32);
            let i = (y * size + x) * 4;
            rgba[i..i + 4].copy_from_slice(&sample);
        }
    }
    rgba
}

type Point = (f32, f32);
type Rgb = [f32; 3];

#[derive(Clone, Copy)]
struct Foldmark {
    body: &'static [Point],
    fold: &'static [Point],
}

const MARK_16: Foldmark = Foldmark {
    // 16 px anchors: left 4.5, right 11.5, top 3, bottom 12.5;
    // the three-pixel fold stays readable without a highlight seam.
    body: &[
        (0.28125, 0.1875),
        (0.53125, 0.1875),
        (0.71875, 0.375),
        (0.71875, 0.78125),
        (0.5, 0.625),
        (0.28125, 0.78125),
    ],
    fold: &[(0.53125, 0.1875), (0.71875, 0.375), (0.53125, 0.375)],
};
const MARK_32: Foldmark = Foldmark {
    // 32 px anchors and a slightly broader jade face than the display mark.
    body: &[
        (0.28125, 0.1875),
        (0.5625, 0.1875),
        (0.71875, 0.34375),
        (0.71875, 0.78125),
        (0.5, 0.65625),
        (0.28125, 0.78125),
    ],
    fold: &[(0.5625, 0.1875), (0.71875, 0.34375), (0.5625, 0.34375)],
};
const MARK_LARGE: Foldmark = Foldmark {
    body: &[
        (0.293, 0.221),
        (0.308, 0.203),
        (0.558, 0.203),
        (0.707, 0.352),
        (0.707, 0.756),
        (0.694, 0.773),
        (0.5, 0.654),
        (0.306, 0.773),
        (0.293, 0.756),
    ],
    fold: &[(0.558, 0.203), (0.707, 0.352), (0.57, 0.352), (0.558, 0.34)],
};

fn icon_sample(x: f32, y: f32, cell: f32, mark: Foldmark, detailed: bool) -> [u8; 4] {
    let cover = |d: f32| (0.5 - d / cell).clamp(0.0, 1.0);
    let tile = |offset: f32| {
        let qx = (x - 0.5).abs() - 0.225;
        let qy = (y - 0.483 - offset).abs() - 0.225;
        qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - 0.199
    };
    let pixel = (x, y);
    let face = tile(0.0);
    let a = cover(face);
    let drop = 0.25 * shadow(tile(0.022), 0.049) * (1.0 - a);
    if a + drop < 0.5 / 255.0 {
        return [0; 4];
    }
    let light = (1.05 - 0.85 * y - 0.24 * x).clamp(0.0, 1.0);
    let mut rgb = mix_rgb([14.0, 25.0, 29.0], [36.0, 56.0, 56.0], light);
    if detailed {
        let inside = cover(face + 0.003);
        let rim = mix_rgb([30.0, 48.0, 48.0], [80.0, 109.0, 99.0], light);
        if a > 0.0 {
            rgb = mix_rgb(rim, rgb, inside / a);
        }
        let depth = polygon_distance((x, y - 0.017), mark.body);
        rgb = mix_rgb(rgb, [5.0, 21.0, 20.0], 0.64 * shadow(depth, 0.022));
    }

    let body = polygon_distance(pixel, mark.body);
    let jade = if detailed {
        let light = (1.05 - 0.84 * y - 0.23 * x).clamp(0.0, 1.0);
        mix_rgb([28.0, 127.0, 104.0], [131.0, 236.0, 175.0], light)
    } else {
        [82.0, 198.0, 150.0]
    };
    let inner = polygon_distance(pixel, mark.fold);
    let amber = if detailed {
        mix_rgb(
            [218.0, 140.0, 60.0],
            [255.0, 211.0, 131.0],
            (1.0 - (y - 0.203) * 5.4).clamp(0.0, 1.0),
        )
    } else {
        [243.0, 180.0, 91.0]
    };
    // Layer an inset under the fold, but interpolate through its shared
    // diagonal so the silhouette has just one antialiased outer edge.
    let seam = if detailed && y < 0.372 {
        mix_rgb(jade, [22.0, 101.0, 83.0], 0.56 * cover(inner - 0.009))
    } else {
        jade
    };
    let body_alpha = cover(body);
    if body_alpha > 0.0 {
        rgb = mix_rgb(
            rgb,
            mix_rgb(seam, amber, cover(inner).min(body_alpha) / body_alpha),
            body_alpha,
        );
    }

    let alpha = a + drop;
    let rgb = mix_rgb([7.0, 16.0, 21.0], rgb, a / alpha);
    [
        rgb[0].round() as u8,
        rgb[1].round() as u8,
        rgb[2].round() as u8,
        (alpha * 255.0).round() as u8,
    ]
}

fn segment_distance_sq((x, y): Point, (ax, ay): Point, (bx, by): Point) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let (px, py) = (x - ax, y - ay);
    let length_sq = dx * dx + dy * dy;
    let t = if length_sq > 0.0 {
        ((px * dx + py * dy) / length_sq).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (px - t * dx).powi(2) + (py - t * dy).powi(2)
}

fn polygon_distance((x, y): Point, vertices: &[Point]) -> f32 {
    let mut nearest = f32::INFINITY;
    let mut inside = false;
    let mut previous = vertices[vertices.len() - 1];
    for &point in vertices {
        nearest = nearest.min(segment_distance_sq((x, y), previous, point));
        if (point.1 > y) != (previous.1 > y)
            && x < (previous.0 - point.0) * (y - point.1) / (previous.1 - point.1) + point.0
        {
            inside = !inside;
        }
        previous = point;
    }
    nearest.sqrt() * if inside { -1.0 } else { 1.0 }
}

fn shadow(distance: f32, spread: f32) -> f32 {
    let t = (0.5 - distance / spread).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

#[cfg(test)]
mod tests {
    use super::{app_icon_rgba, pixel_aligned_square, Glyph, Pos2, Rect};

    #[test]
    fn preview_glyphs_align_to_backing_pixels() {
        let slot = Rect::from_min_size(Pos2::new(8.2, 11.7), egui::Vec2::new(15.0, 16.0));
        for ppp in [1.0, 1.5, 2.0] {
            let (aligned, side) = pixel_aligned_square(slot, ppp);
            assert_eq!(side, (15.0 * ppp).round() as usize);
            for coord in [aligned.min.x, aligned.min.y, aligned.max.x, aligned.max.y] {
                let physical = coord * ppp;
                assert!((physical - physical.round()).abs() < 0.001);
            }
            assert!((aligned.center() - slot.center()).length() <= 1.0 / ppp);
        }
    }

    #[test]
    fn compact_system_symbols_produce_distinct_masks_at_1x_and_2x() {
        for scale in [1, 2] {
            let side = 14 * scale;
            let masks = [Glyph::Scissors, Glyph::Mail, Glyph::Spelling].map(|glyph| {
                crate::mac::symbol_pixels(glyph.symbol(), side, 14.0)
                    .unwrap_or_else(|| panic!("missing {glyph:?} at @{scale}x"))
            });
            for mask in &masks {
                let alpha = &mask[3..];
                assert_eq!(mask.len(), side * side * 4);
                assert!(alpha.iter().step_by(4).any(|&a| a >= 160));
                assert!([0, side - 1, side * (side - 1), side * side - 1]
                    .iter()
                    .all(|&corner| alpha[corner * 4] == 0));
            }
            assert_ne!(masks[0], masks[1]);
            assert_ne!(masks[1], masks[2]);
            assert_ne!(masks[0], masks[2]);
        }
    }

    #[test]
    fn app_icon_retains_ink_jade_amber_and_open_notch_at_native_sizes() {
        for size in [16, 32, 64, 128, 256, 512, 1024] {
            let rgba = app_icon_rgba(size);
            assert_eq!(rgba.len(), size * size * 4);
            let at = |x: f32, y: f32| {
                let offset = (((y * size as f32) as usize) * size + (x * size as f32) as usize) * 4;
                &rgba[offset..offset + 4]
            };

            assert_eq!(at(0.0, 0.0), [0; 4]);
            let ink = at(0.18, 0.46);
            let jade = at(0.38, 0.48);
            let amber = at(0.60, 0.31);
            let notch = at(0.50, 0.75);
            assert!(ink[3] == 255 && ink[1] < 80, "{size}px dark ink: {ink:?}");
            assert!(
                jade[1] > ink[1] + 88 && jade[1] > jade[0] + 65,
                "{size}px jade: {jade:?}"
            );
            assert!(
                amber[0] > amber[2] + 80 && amber[0] > amber[1] + 33,
                "{size}px amber: {amber:?}"
            );
            assert!(notch[1] < 65, "{size}px open V: {notch:?}");
        }
    }

    #[test]
    fn appkit_action_bridge_preserves_names_and_distinct_shapes() {
        use super::{pb_action_glyph_rgba, ACTION_GLYPHS};
        use crate::model::ActionId;
        let actions = [
            ActionId::Search,
            ActionId::OpenLink,
            ActionId::Cut,
            ActionId::Copy,
            ActionId::Paste,
            ActionId::RevealFile,
            ActionId::Lookup,
            ActionId::Mail,
            ActionId::Spelling,
        ];
        for (action, expected) in actions.into_iter().zip(ACTION_GLYPHS) {
            assert_eq!(Glyph::from(action).symbol(), expected.symbol());
        }
        for side in [16, 32] {
            let mut seen = Vec::new();
            for glyph in ACTION_GLYPHS {
                let mut mask = vec![0; side * side * 4];
                let drawn = unsafe {
                    pb_action_glyph_rgba(glyph.symbol().as_ptr(), mask.as_mut_ptr(), side)
                };
                assert_eq!(drawn, 1);
                assert_eq!(mask[3], 0);
                assert!(mask.as_chunks::<4>().0.iter().all(|p| p[..3] == [255; 3]));
                assert!(mask.iter().skip(3).step_by(4).any(|&a| a > 190));
                assert!(!seen.contains(&mask), "duplicate {glyph:?} at {side}px");
                seen.push(mask);
            }
            let mut unchanged = vec![0; side * side * 4];
            let unexpected = unsafe {
                pb_action_glyph_rgba(
                    Glyph::Restore.symbol().as_ptr(),
                    unchanged.as_mut_ptr(),
                    side,
                )
            };
            assert_eq!(unexpected, 0);
            assert!(unchanged.iter().all(|&byte| byte == 0));
        }
    }
}
