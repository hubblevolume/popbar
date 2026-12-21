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
    Settings,
    Back,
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
            Self::Settings => c"gearshape",
            Self::Back => c"chevron.left",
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

/// Rasterize once per on-screen size and keep the texture.
fn glyph_texture(
    ctx: &egui::Context,
    glyph: Glyph,
    side: f32,
    pixels: usize,
) -> Option<egui::TextureHandle> {
    // Quarter-point buckets bound cache growth as zoom changes.
    let points = (side * 4.0).round().max(1.0) as u16;
    let id = egui::Id::unique(("popbar-system-glyph", glyph, pixels, points));
    let cached = ctx.data(|data| data.get_temp::<Option<egui::TextureHandle>>(id));
    cached.unwrap_or_else(|| {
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
    })
}

fn paint_texture(painter: &Painter, texture: &egui::TextureHandle, rect: Rect, color: Color32) {
    painter.image(
        texture.id(),
        rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        color,
    );
}

/// Where a glyph resting in `rest` is painted while it travels through `now`. Resting
/// glyphs sit on whole pixels; snapping every frame of a two-point move would turn it
/// into three visible jumps, so motion is applied on top of the snapped rest position.
fn moving_rect(rest: Rect, now: Rect, ppp: f32) -> Rect {
    let (aligned, _) = pixel_aligned_square(rest, ppp);
    let scale = now.width() / rest.width().max(f32::EPSILON);
    Rect::from_center_size(
        aligned.center() + (now.center() - rest.center()),
        aligned.size() * scale,
    )
}

/// Like [`paint_glyph`], for a glyph that may be mid-animation away from `rest`.
pub fn paint_moving_glyph(painter: &Painter, rest: Rect, now: Rect, glyph: Glyph, color: Color32) {
    if now == rest || rest.width().min(rest.height()) <= 0.0 {
        paint_glyph(painter, now, glyph, color);
        return;
    }
    let ctx = painter.ctx();
    let ppp = ctx.pixels_per_point();
    let (aligned, pixels) = pixel_aligned_square(rest, ppp);
    if let Some(texture) = glyph_texture(ctx, glyph, aligned.width(), pixels) {
        paint_texture(painter, &texture, moving_rect(rest, now, ppp), color);
    } else {
        paint_glyph(painter, now, glyph, color);
    }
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
    if let Some(texture) = glyph_texture(ctx, glyph, s, pixels) {
        paint_texture(painter, &texture, r, color);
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

/// Distance from a point in the 24-unit artwork frame to the nearest pen stroke.
fn stroke_distance(paths: &[Ink], point: Point) -> f32 {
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
    distance_sq.sqrt()
}

fn raster_action(paths: &[Ink], rgba: &mut [u8], side: usize) {
    // All nine are built in the same 24-unit frame with one 1.7-unit rounded pen.
    let step = 24.0 / side as f32;
    for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let point = (
            ((i % side) as f32 + 0.5) * step,
            ((i / side) as f32 + 0.5) * step,
        );
        let alpha = (0.5 + (0.85 - stroke_distance(paths, point)) / step).clamp(0.0, 1.0);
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

/// Paint the same mark used in Finder and the Dock, directly at the title bar's
/// backing size so its bar and text line are not resampled.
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

/// Rasterize the app icon: an action bar floating over text with its caret.
/// The tiny canvases use dedicated, grid-tuned geometry instead of downsampling the
/// layered artwork. What must survive is the lit first action, its neighbours, the
/// text and the caret.
pub fn app_icon_rgba(size: usize) -> Vec<u8> {
    let mut rgba = vec![0; size * size * 4];
    let step = 1.0 / size as f32;
    let art = match size {
        0..=16 => ART_16,
        17..=48 => ART_32,
        _ => ART_LARGE,
    };
    for y in 0..size {
        for x in 0..size {
            let u = (x as f32 + 0.5) * step;
            let v = (y as f32 + 0.5) * step;
            let i = (y * size + x) * 4;
            rgba[i..i + 4].copy_from_slice(&icon_sample(u, v, step, &art));
        }
    }
    rgba
}

type Point = (f32, f32);
type Rgb = [f32; 3];

/// A rounded box: centre, half size, corner radius.
#[derive(Clone, Copy)]
struct Pill(Point, Point, f32);

impl Pill {
    fn distance(self, (x, y): Point) -> f32 {
        let Pill((cx, cy), (w, h), r) = self;
        let (qx, qy) = ((x - cx).abs() - w + r, (y - cy).abs() - h + r);
        qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
    }
}

struct IconArt {
    /// The glass tray behind the actions, where there is room for one.
    tray: Option<Pill>,
    /// The highlighted first action.
    lit: Pill,
    others: &'static [Pill],
    frost: f32,
    text: Pill,
    caret: Pill,
}

// 16 px anchors: lit 3-7, neighbour 8-13, rows 4-8; text 3-9 x 11-12, caret 10-11 x 10-13.
const ART_16: IconArt = IconArt {
    tray: None,
    lit: Pill((0.3125, 0.375), (0.125, 0.125), 0.06),
    others: &[Pill((0.65625, 0.375), (0.15625, 0.125), 0.06)],
    frost: 0.56,
    text: Pill((0.375, 0.71875), (0.1875, 0.03125), 0.0),
    caret: Pill((0.65625, 0.71875), (0.03125, 0.09375), 0.0),
};
// 32 px anchors: cells 6-12, 13-19, 20-26, rows 8-15; text 6-18 x 21-23, caret 20-22 x 19-25.
const ART_32: IconArt = IconArt {
    tray: None,
    lit: Pill((0.28125, 0.359375), (0.09375, 0.109375), 0.05),
    others: &[
        Pill((0.5, 0.359375), (0.09375, 0.109375), 0.05),
        Pill((0.71875, 0.359375), (0.09375, 0.109375), 0.05),
    ],
    frost: 0.50,
    text: Pill((0.375, 0.6875), (0.1875, 0.03125), 0.02),
    caret: Pill((0.65625, 0.6875), (0.03125, 0.09375), 0.02),
};
const ART_LARGE: IconArt = IconArt {
    tray: Some(Pill((0.5, 0.385), (0.325, 0.125), 0.066)),
    lit: Pill((0.292, 0.385), (0.097, 0.097), 0.044),
    others: &[
        Pill((0.5, 0.385), (0.097, 0.097), 0.044),
        Pill((0.708, 0.385), (0.097, 0.097), 0.044),
    ],
    frost: 0.0,
    text: Pill((0.368, 0.672), (0.173, 0.024), 0.024),
    caret: Pill((0.612, 0.672), (0.017, 0.082), 0.017),
};

fn icon_sample(x: f32, y: f32, cell: f32, art: &IconArt) -> [u8; 4] {
    const MINT: Rgb = [111.0, 224.0, 175.0];
    const WHITE: Rgb = [255.0; 3];
    let cover = |d: f32| (0.5 - d / cell).clamp(0.0, 1.0);
    let tile = |offset: f32| Pill((0.5, 0.483 + offset), (0.424, 0.424), 0.199).distance((x, y));
    let point = (x, y);
    let face = tile(0.0);
    let a = cover(face);
    let drop = 0.25 * shadow(tile(0.022), 0.049) * (1.0 - a);
    if a + drop < 0.5 / 255.0 {
        return [0; 4];
    }

    // Graphite glass, lit from above.
    let fall = ((y - 0.06) / 0.85).clamp(0.0, 1.0);
    let mut rgb = mix_rgb([66.0, 73.0, 86.0], [21.0, 23.0, 28.0], fall);
    let mut mint = MINT;
    if let Some(tray) = art.tray {
        let rim = (1.0 + face / 0.007).clamp(0.0, 1.0) * (0.36 - 0.26 * fall);
        rgb = mix_rgb(rgb, WHITE, rim);
        // The lit action warms the glass around it.
        let glow = 1.0 - ((x - art.lit.0 .0).hypot(y - art.lit.0 .1) / 0.42).clamp(0.0, 1.0);
        rgb = mix_rgb(rgb, MINT, 0.18 * glow * glow);
        rgb = mix_rgb(
            rgb,
            [8.0, 9.0, 12.0],
            0.44 * shadow(tray.distance((x, y - 0.024)), 0.08),
        );
        let bar = tray.distance(point);
        let across = ((y - tray.0 .1) / tray.1 .1).clamp(-1.0, 1.0);
        let edge = (1.0 + bar / 0.006).clamp(0.0, 1.0) * (0.17 - 0.11 * across);
        rgb = mix_rgb(rgb, WHITE, (0.19 - 0.05 * across + edge) * cover(bar));
        mint = mix_rgb(
            [150.0, 242.0, 201.0],
            [82.0, 202.0, 150.0],
            (across + 1.0) / 2.0,
        );
    }

    let lit = cover(art.lit.distance(point));
    rgb = mix_rgb(rgb, mint, lit);
    for other in art.others {
        rgb = mix_rgb(rgb, WHITE, art.frost * cover(other.distance(point)));
    }
    if art.tray.is_some() {
        // Real command glyphs once a stroke covers a pixel, plain marks below that.
        let slots = std::iter::once(&art.lit).chain(art.others);
        for (slot, glyph) in slots.zip([Glyph::Search, Glyph::Copy, Glyph::Link]) {
            let (dx, dy) = (x - slot.0 .0, y - slot.0 .1);
            let distance = if cell < 1.0 / 90.0 {
                const SIDE: f32 = 0.150;
                let frame = (dx / SIDE * 24.0 + 12.0, dy / SIDE * 24.0 + 12.0);
                let paths = glyph.artwork().unwrap_or_default();
                (stroke_distance(paths, frame) - 1.15) * SIDE / 24.0
            } else {
                dx.hypot(dy) - 0.034
            };
            let ink = if lit > 0.5 { [12.0, 46.0, 33.0] } else { WHITE };
            rgb = mix_rgb(rgb, ink, 0.95 * cover(distance));
        }
    }
    rgb = mix_rgb(rgb, WHITE, 0.94 * cover(art.text.distance(point)));
    rgb = mix_rgb(rgb, MINT, cover(art.caret.distance(point)));

    let alpha = a + drop;
    let rgb = mix_rgb([7.0, 9.0, 12.0], rgb, a / alpha);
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

fn shadow(distance: f32, spread: f32) -> f32 {
    let t = (0.5 - distance / spread).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

#[cfg(test)]
mod tests {
    use super::{app_icon_rgba, moving_rect, pixel_aligned_square, Glyph, Pos2, Rect};

    #[test]
    fn moving_glyphs_glide_between_pixels_and_land_on_the_rest_position() {
        let rest = Rect::from_min_size(Pos2::new(20.3, 11.7), egui::Vec2::splat(16.0));
        let (aligned, _) = pixel_aligned_square(rest, 2.0);
        assert!((moving_rect(rest, rest, 2.0).min - aligned.min).length() < 0.001);
        let mut last = aligned.center().y;
        for step in 1..=20 {
            let now = rest.translate(egui::vec2(0.0, -0.1 * step as f32));
            let y = moving_rect(rest, now, 2.0).center().y;
            assert!((last - y - 0.1).abs() < 0.001, "uneven step {step}");
            last = y;
        }
    }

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
    fn app_icon_keeps_lit_action_text_and_caret_at_native_sizes() {
        for size in [16, 32, 64, 128, 256, 512, 1024] {
            let rgba = app_icon_rgba(size);
            assert_eq!(rgba.len(), size * size * 4);
            let at = |x: f32, y: f32| {
                let offset = (((y * size as f32) as usize) * size + (x * size as f32) as usize) * 4;
                <[u8; 4]>::try_from(&rgba[offset..offset + 4]).unwrap()
            };
            let sum = |p: [u8; 4]| p[..3].iter().map(|&c| i32::from(c)).sum::<i32>();

            assert_eq!(at(0.0, 0.0), [0; 4]);
            let glass = at(0.5, 0.58);
            // Beside the magnifier, not on it: that ink is dark by design.
            let lit = at(0.22, 0.44);
            let neighbour = at(0.65, 0.40);
            let text = at(0.42, if size > 32 { 0.672 } else { 0.69 });
            let caret = at(if size > 32 { 0.612 } else { 0.65 }, 0.69);
            assert_eq!(glass[3], 255);
            assert!(sum(glass) < 210, "{size}px graphite: {glass:?}");
            for mint in [lit, caret] {
                assert!(
                    mint[1] > 180 && mint[1] > mint[0] + 45,
                    "{size}px mint: {mint:?}"
                );
            }
            assert!(
                sum(neighbour) > sum(glass) + 60,
                "{size}px bar: {neighbour:?}"
            );
            assert!(sum(text) > 600, "{size}px text: {text:?}");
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
