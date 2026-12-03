use crate::model::ActionId;
use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind};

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

    pub fn symbol(self) -> &'static std::ffi::CStr {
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

/// Use the same point-sized SF Symbol as the native panel, rasterized directly
/// at the preview's backing resolution instead of scaling a fixed-size bitmap.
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
        let result = crate::mac::symbol_pixels(glyph.symbol(), pixels, f32::from(points) / 4.0)
            .map(|rgba| {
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
    let round = |radius: f32| CornerRadius::same(radius.round().clamp(0.0, 255.0) as u8);

    match glyph {
        Glyph::Search => {
            painter.circle_stroke(p(0.44, 0.43), s * 0.245, stroke);
            seg((0.62, 0.61), (0.83, 0.83));
        }
        Glyph::Link => {
            painter.rect_stroke(
                Rect::from_min_max(p(0.16, 0.26), p(0.66, 0.72)),
                round(s * 0.11),
                stroke,
                StrokeKind::Inside,
            );
            seg((0.52, 0.48), (0.82, 0.18));
            seg((0.63, 0.18), (0.82, 0.18));
            seg((0.82, 0.37), (0.82, 0.18));
        }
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
        Glyph::Scissors => {
            seg((0.32, 0.69), (0.75, 0.16));
            seg((0.68, 0.69), (0.25, 0.16));
            painter.circle_stroke(p(0.24, 0.8), s * 0.1, stroke);
            painter.circle_stroke(p(0.76, 0.8), s * 0.1, stroke);
        }
        Glyph::Copy => {
            painter.rect_stroke(
                Rect::from_min_max(p(0.34, 0.14), p(0.82, 0.62)),
                round(s * 0.1),
                Stroke::new(width * 0.9, color),
                StrokeKind::Inside,
            );
            painter.rect_stroke(
                Rect::from_min_max(p(0.18, 0.32), p(0.66, 0.86)),
                round(s * 0.1),
                stroke,
                StrokeKind::Inside,
            );
        }
        Glyph::Paste => {
            painter.rect_stroke(
                Rect::from_min_max(p(0.24, 0.2), p(0.76, 0.86)),
                round(s * 0.1),
                stroke,
                StrokeKind::Inside,
            );
            painter.rect_filled(
                Rect::from_min_max(p(0.38, 0.11), p(0.62, 0.28)),
                round(s * 0.05),
                color,
            );
            seg((0.34, 0.47), (0.66, 0.47));
            seg((0.34, 0.63), (0.66, 0.63));
        }
        Glyph::Folder => {
            seg((0.14, 0.79), (0.14, 0.28));
            seg((0.14, 0.28), (0.4, 0.28));
            seg((0.4, 0.28), (0.48, 0.39));
            seg((0.48, 0.39), (0.86, 0.39));
            seg((0.86, 0.39), (0.86, 0.79));
            seg((0.86, 0.79), (0.14, 0.79));
        }
        Glyph::Book => {
            seg((0.5, 0.28), (0.5, 0.82));
            seg((0.5, 0.28), (0.18, 0.22));
            seg((0.18, 0.22), (0.18, 0.72));
            seg((0.18, 0.72), (0.5, 0.82));
            seg((0.5, 0.28), (0.82, 0.22));
            seg((0.82, 0.22), (0.82, 0.72));
            seg((0.82, 0.72), (0.5, 0.82));
        }
        Glyph::Mail => {
            painter.rect_stroke(
                Rect::from_min_max(p(0.14, 0.26), p(0.86, 0.76)),
                round(s * 0.07),
                stroke,
                StrokeKind::Inside,
            );
            seg((0.15, 0.28), (0.5, 0.54));
            seg((0.85, 0.28), (0.5, 0.54));
        }
        Glyph::Spelling => {
            seg((0.18, 0.65), (0.38, 0.20));
            seg((0.38, 0.20), (0.58, 0.65));
            seg((0.26, 0.49), (0.50, 0.49));
            seg((0.55, 0.73), (0.67, 0.85));
            seg((0.67, 0.85), (0.87, 0.59));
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
    }
}

/// Paint the same original mark used in Finder and the Dock, directly at the
/// title bar's backing size so the blue caret and three dots are not resampled.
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

/// Rasterize the approved pearl tile, graphite toolbar and blue text selection.
/// The geometry is in the 512-unit coordinate space of the design reference at
/// design-demos/apple-motion/icon-new.svg. Both packaging and the GUI use this.
pub fn app_icon_rgba(size: usize) -> Vec<u8> {
    let mut rgba = vec![0; size * size * 4];
    let step = 512.0 / size as f32;
    // Integrate the smallest strokes and circles over the native pixel grid.
    let samples = if size <= 32 { 4 } else { 1 };
    let cell = step / samples as f32;
    for y in 0..size {
        for x in 0..size {
            let mut sum = [0.0; 4];
            for sy in 0..samples {
                for sx in 0..samples {
                    let u = x as f32 * step + (sx as f32 + 0.5) * cell;
                    let v = y as f32 * step + (sy as f32 + 0.5) * cell;
                    for (total, sample) in sum.iter_mut().zip(icon_sample(u, v, cell, size)) {
                        *total += sample;
                    }
                }
            }
            let idx = (y * size + x) * 4;
            let alpha = (255.0 * sum[3] / (samples * samples) as f32).round() as u8;
            if alpha > 0 {
                for c in 0..3 {
                    rgba[idx + c] = (sum[c] / sum[3]).round() as u8;
                }
                rgba[idx + 3] = alpha;
            }
        }
    }
    rgba
}

type Rgb = [f32; 3];

fn icon_sample(x: f32, y: f32, cell: f32, size: usize) -> [f32; 4] {
    let coverage = |d: f32| (0.5 - d / cell).clamp(0.0, 1.0);
    let rect = |l, t, w: f32, h: f32, r| {
        rounded_rect_sdf(x - l - w / 2.0, y - t - h / 2.0, w / 2.0, h / 2.0, r)
    };
    // SVG object-bounding-box gradients, projected in normalized coordinates.
    let project = |u: f32, v: f32, left: f32, right: f32| {
        let dx = right - left;
        (((u - left) * dx + v) / (1.0 + dx * dx)).clamp(0.0, 1.0)
    };
    let gradient = |l, t, w, h, from, to| project((x - l) / w, (y - t) / h, from, to);
    let tile_gradient = |top, from, to| gradient(43.0, top, 426.0, 425.0, from, to);

    let tile = pearl_distance(x, y);
    let face = coverage(tile - 1.25);
    let base = coverage(pearl_distance(x, y - 9.0));
    let shadow = 0.23 * soft_shadow(pearl_distance(x, (y - 23.0) / 0.98), 11.0);
    let mut alpha = 0.0;
    let mut rgb = [0.0; 3];
    let mut layer = |color: Rgb, opacity: f32| {
        if opacity > 0.0 {
            rgb = std::array::from_fn(|i| rgb[i] * (1.0 - opacity) + color[i] * opacity);
            alpha = alpha * (1.0 - opacity) + opacity;
        }
    };
    layer([33.0, 51.0, 78.0], shadow);
    layer(
        ramp(
            tile_gradient(38.0, 0.0, 0.25),
            &[
                (0.0, [229.0, 233.0, 240.0]),
                (0.68, [201.0, 210.0, 222.0]),
                (1.0, [168.0, 182.0, 200.0]),
            ],
        ),
        base,
    );
    if face > 0.0 {
        let pearl = ramp(
            tile_gradient(29.0, 0.19, 0.75),
            &[
                (0.0, [255.0, 254.0, 250.0]),
                (0.45, [246.0, 247.0, 249.0]),
                (0.82, [230.0, 235.0, 242.0]),
                (1.0, [220.0, 228.0, 238.0]),
            ],
        );
        let rim = ramp(
            tile_gradient(29.0, 0.0, 0.7),
            &[
                (0.0, [255.0, 255.0, 255.0]),
                (0.5, [248.0, 251.0, 255.0]),
                (1.0, [193.0, 204.0, 218.0]),
            ],
        );
        layer(mix_rgb(rim, pearl, coverage(tile + 1.25) / face), face);
    }

    // Keep the selection strokes legible at Finder sizes.
    let small = size <= 32;
    let stroke = if small { 25.0 } else { 20.0 };
    let caret = if small { 26.0 } else { 22.0 };
    let text = if small { 17.0 } else { 13.0 };
    layer(
        [101.0, 117.0, 136.0],
        0.53 * coverage(rect(126.0, 374.5 - text / 2.0, 172.0, text, text / 2.0)),
    );
    layer(
        mix_rgb(
            [193.0, 220.0, 255.0],
            [156.0, 196.0, 250.0],
            gradient(126.0, 273.0, 249.0, 72.0, 0.12, 0.4),
        ),
        coverage(rect(126.0, 273.0, 249.0, 72.0, 15.0)),
    );
    layer(
        [41.0, 86.0, 142.0],
        coverage(rect(
            148.0,
            308.0 - stroke / 2.0,
            169.0,
            stroke,
            stroke / 2.0,
        )),
    );
    layer(
        [13.0, 77.0, 169.0],
        coverage(rect(363.0 - caret / 2.0, 262.0, caret, 88.0, 5.0)),
    );

    // The toolbar alone lifts off the pearl face, with a tight contact shadow.
    layer(
        [38.0, 57.0, 83.0],
        0.28 * soft_shadow(rect(112.0, 139.0, 288.0, 105.0, 51.0), 7.0),
    );
    layer(
        [32.0, 38.0, 47.0],
        coverage(rect(111.0, 135.0, 290.0, 104.0, 52.0)),
    );
    let pill = rect(111.0, 129.0, 290.0, 105.0, 52.5);
    let pill_alpha = coverage(pill - 1.0);
    if pill_alpha > 0.0 {
        let graphite = ramp(
            gradient(111.0, 129.0, 290.0, 105.0, 0.14, 0.42),
            &[
                (0.0, [73.0, 81.0, 93.0]),
                (0.37, [55.0, 62.0, 73.0]),
                (1.0, [33.0, 38.0, 47.0]),
            ],
        );
        let rim = ramp(
            gradient(111.0, 129.0, 290.0, 105.0, 0.0, 0.25),
            &[
                (0.0, [119.0, 130.0, 146.0]),
                (0.62, [69.0, 78.0, 91.0]),
                (1.0, [43.0, 50.0, 61.0]),
            ],
        );
        layer(
            mix_rgb(rim, graphite, coverage(pill + 1.0) / pill_alpha),
            pill_alpha,
        );
    }
    layer(
        [32.0, 46.0, 71.0],
        coverage(rect(215.0, 148.0, 82.0, 68.0, 18.0)),
    );
    layer(
        mix_rgb(
            [121.0, 181.0, 255.0],
            [55.0, 121.0, 224.0],
            gradient(216.0, 146.0, 80.0, 67.0, 0.0, 0.35),
        ),
        coverage(rect(216.0, 146.0, 80.0, 67.0, 17.0)),
    );
    layer(
        [187.0, 217.0, 255.0],
        0.65 * coverage(rect(233.25, 146.75, 45.5, 1.5, 0.75)),
    );
    // Align the shortest dot row with a pixel center at 16 px.
    let (dot_y, dot_r) = match size {
        0..=16 => (176.0, 24.0),
        17..=32 => (180.0, 22.0),
        _ => (180.0, 18.5),
    };
    for (cx, tone) in [
        (176.0, [231.0, 237.0, 245.0]),
        (256.0, [255.0, 255.0, 255.0]),
        (336.0, [231.0, 237.0, 245.0]),
    ] {
        layer(tone, coverage((x - cx).hypot(y - dot_y) - dot_r));
    }
    [rgb[0], rgb[1], rgb[2], alpha]
}

fn pearl_distance(x: f32, y: f32) -> f32 {
    let qx = (x - 256.0).abs() - 88.0;
    let qy = (y - 241.5).abs() - 87.5;
    if qx <= 0.0 || qy <= 0.0 {
        return qx.max(qy) - 125.0;
    }
    // Mirror the same cubic corner on all four sides. Flattening it once gives
    // a sub-unit distance estimate for the antialiased rim and shadow.
    const CORNER: [(f32, f32); 17] = {
        let mut points = [(0.0, 0.0); 17];
        let mut i = 0;
        while i < points.len() {
            let t = i as f32 / 16.0;
            let s = 1.0 - t;
            points[i] = (
                125.0 * s * s * s + 375.0 * s * s * t + 246.0 * s * t * t,
                125.0 * t * t * t + 375.0 * s * t * t + 246.0 * s * s * t,
            );
            i += 1;
        }
        points
    };
    let mut inside = true;
    let mut dist_sq = f32::INFINITY;
    for pair in CORNER.windows(2) {
        let dx = pair[1].0 - pair[0].0;
        let dy = pair[1].1 - pair[0].1;
        let px = qx - pair[0].0;
        let py = qy - pair[0].1;
        inside &= px * dy <= py * dx;
        let t = ((px * dx + py * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        dist_sq = dist_sq.min((px - t * dx).powi(2) + (py - t * dy).powi(2));
    }
    dist_sq.sqrt() * if inside { -1.0 } else { 1.0 }
}

fn rounded_rect_sdf(x: f32, y: f32, hw: f32, hh: f32, radius: f32) -> f32 {
    let qx = x.abs() - (hw - radius);
    let qy = y.abs() - (hh - radius);
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius
}

fn soft_shadow(distance: f32, sigma: f32) -> f32 {
    // Smooth, bounded approximation of the blurred mask's edge falloff.
    let t = (0.5 - distance / (4.5 * sigma)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn ramp(t: f32, stops: &[(f32, Rgb)]) -> Rgb {
    for pair in stops.windows(2) {
        let [(from, a), (to, b)] = [pair[0], pair[1]];
        if t <= to {
            return mix_rgb(a, b, (t - from) / (to - from));
        }
    }
    stops[stops.len() - 1].1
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
    fn app_icon_retains_its_landmarks_at_native_sizes() {
        for size in [16, 32, 64, 128, 256, 512, 1024] {
            let rgba = app_icon_rgba(size);
            assert_eq!(rgba.len(), size * size * 4);
            let at = |x: usize, y: usize| {
                let offset = ((y * size / 512) * size + x * size / 512) * 4;
                &rgba[offset..offset + 4]
            };

            assert_eq!(at(0, 0), [0; 4]);
            let top = at(256, 80);
            let bottom = at(256, 414);
            assert!(top[3] == 255 && top[0] > bottom[0] + 12, "{size}px pearl");
            let graphite = at(144, 180);
            for x in [176, 256, 336] {
                assert!(at(x, 180)[0] > graphite[0] + 75, "{size}px dot at {x}");
            }
            let key = at(285, 200);
            assert!(key[2] > key[0] + 80, "{size}px blue key");
            let line = at(229, 302);
            let selection = at(228, 334);
            let caret = at(363, 306);
            assert!(selection[2] > selection[0] + 45, "{size}px selection");
            assert!(selection[0] > line[0] + 40, "{size}px selected text");
            assert!(selection[0] > caret[0] + 60, "{size}px caret");
        }
    }
}
