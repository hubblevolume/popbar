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
    Gear,
    Restore,
    TextSelection,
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
            Self::Gear => c"gearshape",
            Self::Restore => c"arrow.counterclockwise",
            Self::TextSelection => c"text.viewfinder",
        }
    }
}

/// Use the system symbol in both the native panel and the settings preview.
pub fn paint_glyph(painter: &Painter, rect: Rect, glyph: Glyph, color: Color32) {
    let s = rect.width().min(rect.height());
    let r = Rect::from_center_size(rect.center(), egui::vec2(s, s));
    let ctx = painter.ctx();
    let id = egui::Id::unique(("popbar-system-glyph", glyph));
    let cached = ctx.data(|data| data.get_temp::<Option<egui::TextureHandle>>(id));
    let texture = cached.unwrap_or_else(|| {
        const SIDE: usize = 64;
        let result = crate::mac::symbol_pixels(glyph.symbol(), SIDE).map(|rgba| {
            ctx.load_texture(
                format!("PopBar {glyph:?}"),
                egui::ColorImage::from_rgba_unmultiplied([SIDE, SIDE], &rgba),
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
        Glyph::TextSelection => {
            for (x, dx) in [(0.14, 0.2), (0.86, -0.2)] {
                for (y, dy) in [(0.2, 0.2), (0.8, -0.2)] {
                    seg((x, y + dy), (x, y));
                    seg((x, y), (x + dx, y));
                }
            }
            seg((0.37, 0.43), (0.63, 0.43));
            seg((0.37, 0.57), (0.56, 0.57));
        }
        Glyph::Gear => {
            painter.circle_stroke(p(0.5, 0.5), s * 0.17, stroke);
            for i in 0..8 {
                let a = std::f32::consts::TAU * (i as f32) / 8.0 + 0.2;
                let (sin, cos) = a.sin_cos();
                let inner = 0.27;
                let outer = 0.4;
                seg(
                    (0.5 + cos * inner, 0.5 + sin * inner),
                    (0.5 + cos * outer, 0.5 + sin * outer),
                );
            }
        }
    }
}

/// Paint the same original mark used in Finder and the Dock.
pub fn paint_app_mark(painter: &Painter, rect: Rect) {
    let ctx = painter.ctx();
    let id = egui::Id::unique("popbar-app-mark-texture");
    let cached = ctx.data(|data| data.get_temp::<egui::TextureHandle>(id));
    let texture = cached.unwrap_or_else(|| {
        const SIZE: usize = 128;
        let pixels = app_icon_rgba(SIZE);
        let texture = ctx.load_texture(
            "PopBar app icon",
            egui::ColorImage::from_rgba_unmultiplied([SIZE, SIZE], &pixels),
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

/// An original pearl-glass tile: a raised graphite toolbar floats above a
/// blue text selection. The shape and lighting are rendered at every icon size.
pub fn app_icon_rgba(size: usize) -> Vec<u8> {
    let mut rgba = vec![0u8; size * size * 4];
    let n = size as f32;
    let aa = 0.5 / n;
    let coverage = |d| smoothstep(aa, -aa, d);
    for y in 0..size {
        for x in 0..size {
            let u = (x as f32 + 0.5) / n;
            let v = (y as f32 + 0.5) / n;
            let shape = |cx, cy, hw, hh, r| rounded_rect_sdf(u - cx, v - cy, hw, hh, r);
            let tile = shape(0.5, 0.477, 0.422, 0.422, 0.182);
            let tile_alpha = coverage(tile);
            let shadow = shape(0.5, 0.498, 0.422, 0.422, 0.182);
            let shadow_alpha = 0.25 * smoothstep(0.046, -0.016, shadow);
            let alpha = tile_alpha + shadow_alpha * (1.0 - tile_alpha);
            if alpha <= 0.0 {
                continue;
            }

            let light = (0.70 * v + 0.30 * u).clamp(0.0, 1.0);
            let mut color = mix_rgb([255, 253, 250], [185, 197, 221], light * light);
            let rim = smoothstep(-0.027, -0.003, tile);
            let rim_color = mix_rgb([255, 255, 255], [153, 167, 195], v * v);
            color = mix_rgb(color, rim_color, 0.78 * rim);
            let gloss = ((1.0 - v * 2.1 - (u - 0.32).abs() * 0.84).max(0.0)).powi(2);
            color = mix_rgb(color, [255, 255, 255], gloss);

            // The tinted selection and a line of quieter, unselected text.
            let selection = shape(0.484, 0.612, 0.237, 0.073, 0.032);
            let blue = mix_rgb([207, 232, 255], [138, 183, 252], smoothstep(0.54, 0.685, v));
            color = mix_rgb(color, blue, coverage(selection));
            let selected_line = shape(0.453, 0.612, 0.160, 0.015, 0.015);
            color = mix_rgb(color, [43, 81, 148], 0.79 * coverage(selected_line));
            let cursor = shape(0.717, 0.612, 0.013, 0.080, 0.013);
            color = mix_rgb(color, [46, 104, 209], coverage(cursor));
            let line = shape(0.416, 0.732, 0.164, 0.013, 0.013);
            color = mix_rgb(color, [92, 108, 137], 0.54 * coverage(line));

            // The lifted pill uses a contact shadow and a thin, lit rim.
            let pill = shape(0.5, 0.362, 0.278, 0.101, 0.088);
            let pill_shadow = shape(0.5, 0.387, 0.279, 0.100, 0.086);
            color = mix_rgb(
                color,
                [42, 63, 104],
                0.32 * smoothstep(0.055, -0.013, pill_shadow),
            );
            let t = smoothstep(0.261, 0.462, v);
            let graphite = mix_rgb([76, 88, 114], [24, 34, 54], t);
            let edge_light = smoothstep(-0.016, -0.002, pill) * (1.0 - t);
            let graphite = mix_rgb(graphite, [171, 194, 226], edge_light * 0.64);
            color = mix_rgb(color, graphite, coverage(pill));
            let active = shape(0.5, 0.362, 0.065, 0.059, 0.031);
            let action_blue = mix_rgb([122, 184, 255], [60, 121, 231], smoothstep(0.303, 0.421, v));
            color = mix_rgb(color, action_blue, coverage(active));
            for (cx, tone) in [
                (0.339, [224, 233, 250]),
                (0.5, [255, 255, 255]),
                (0.661, [224, 233, 250]),
            ] {
                let dot = shape(cx, 0.362, 0.032, 0.032, 0.032);
                color = mix_rgb(color, tone, coverage(dot));
            }

            let rgb = mix_rgb([37, 45, 72], color, tile_alpha / alpha);
            let idx = (y * size + x) * 4;
            rgba[idx..idx + 3].copy_from_slice(&rgb);
            rgba[idx + 3] = (alpha * 255.0).round() as u8;
        }
    }
    rgba
}

fn rounded_rect_sdf(x: f32, y: f32, hw: f32, hh: f32, radius: f32) -> f32 {
    let qx = x.abs() - (hw - radius);
    let qy = y.abs() - (hh - radius);
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    [
        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t) as u8,
        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t) as u8,
        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t) as u8,
    ]
}
