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
    Text,
    Spark,
    Restore,
    Settings,
    Back,
    Up,
    Down,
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
            ActionId::Text => Glyph::Text,
            ActionId::Ai => Glyph::Spark,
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
            Self::Text => c"textformat",
            Self::Spark => c"sparkles",
            Self::Restore => c"arrow.counterclockwise",
            Self::Settings => c"gearshape",
            Self::Back => c"chevron.left",
            Self::Up => c"chevron.up",
            Self::Down => c"chevron.down",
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

/// The same mark turned about its centre, for the restore button's spin.
pub fn paint_turned_glyph(
    painter: &Painter,
    rect: Rect,
    glyph: Glyph,
    radians: f32,
    color: Color32,
) {
    let ctx = painter.ctx();
    let (rect, pixels) = pixel_aligned_square(rect, ctx.pixels_per_point());
    if let Some(texture) = glyph_texture(ctx, glyph, rect.width(), pixels) {
        let mut mesh = egui::Mesh::with_texture(texture.id());
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        mesh.add_rect_with_uv(rect, uv, color);
        mesh.rotate(egui::emath::Rot2::from_angle(radians), rect.center());
        painter.add(mesh);
    }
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
        // Everything else has artwork of its own.
        _ => {}
    }
}

/// The marks the native bar may ask for by symbol name.
const ACTION_GLYPHS: [Glyph; 11] = [
    Glyph::Search,
    Glyph::Link,
    Glyph::Scissors,
    Glyph::Copy,
    Glyph::Paste,
    Glyph::Folder,
    Glyph::Book,
    Glyph::Mail,
    Glyph::Spelling,
    Glyph::Text,
    Glyph::Spark,
];

/// One stroke of the shared round pen, in a 24-unit frame.
#[derive(Clone, Copy)]
enum Ink {
    /// An open path with every inner corner rounded to this radius.
    Path(&'static [Point], f32),
    /// The same, closed.
    Loop(&'static [Point], f32),
    Ring(Point, f32),
    /// Centre, radius, middle angle and half the sweep, in radians (y points down).
    Arc(Point, f32, f32, f32),
}

impl Glyph {
    /// Every mark is drawn with the same pen inside the same 3.5–20.5 live area, so
    /// commands and window controls carry equal weight. Corners are true arcs.
    fn artwork(self) -> Option<&'static [Ink]> {
        use Ink::{Arc, Loop, Path, Ring};
        Some(match self {
            Self::Search => &[
                Ring((10.5, 10.5), 6.6),
                Path(&[(15.4, 15.4), (20.2, 20.2)], 0.0),
            ],
            Self::Link => &[
                Path(
                    &[(11.15, 8.04), (16.1, 3.09), (20.91, 7.9), (15.96, 12.85)],
                    3.35,
                ),
                Path(
                    &[(12.85, 15.96), (7.9, 20.91), (3.09, 16.1), (8.04, 11.15)],
                    3.35,
                ),
                Path(&[(9.6, 14.4), (14.4, 9.6)], 0.0),
            ],
            Self::Scissors => &[
                Ring((6.4, 17.5), 2.8),
                Ring((17.6, 17.5), 2.8),
                Path(&[(8.2, 15.35), (18.7, 3.9)], 0.0),
                Path(&[(15.8, 15.35), (5.3, 3.9)], 0.0),
            ],
            Self::Copy => &[
                // The rear sheet stops short of the front one instead of touching it.
                Path(
                    &[
                        (8.5, 5.6),
                        (8.5, 3.7),
                        (19.9, 3.7),
                        (19.9, 16.0),
                        (18.0, 16.0),
                    ],
                    2.6,
                ),
                Loop(&[(4.1, 8.1), (15.3, 8.1), (15.3, 20.3), (4.1, 20.3)], 2.6),
            ],
            Self::Paste => &[
                // A single clipboard with an unmistakable top clip, not a second sheet.
                Path(
                    &[
                        (8.4, 5.5),
                        (4.9, 5.5),
                        (4.9, 20.4),
                        (19.1, 20.4),
                        (19.1, 5.5),
                        (15.6, 5.5),
                    ],
                    2.6,
                ),
                Loop(&[(8.4, 3.5), (15.6, 3.5), (15.6, 7.5), (8.4, 7.5)], 1.5),
                Path(&[(8.7, 12.2), (15.3, 12.2)], 0.0),
                Path(&[(8.7, 16.0), (12.9, 16.0)], 0.0),
            ],
            Self::Folder => &[Loop(
                &[
                    (3.8, 5.2),
                    (9.4, 5.2),
                    (11.8, 7.7),
                    (20.2, 7.7),
                    (20.2, 18.7),
                    (3.8, 18.7),
                ],
                2.2,
            )],
            Self::Book => &[
                Path(
                    &[
                        (12.0, 19.0),
                        (9.4, 17.3),
                        (3.8, 17.3),
                        (3.8, 5.0),
                        (9.4, 5.0),
                        (12.0, 6.7),
                        (14.6, 5.0),
                        (20.2, 5.0),
                        (20.2, 17.3),
                        (14.6, 17.3),
                        (12.0, 19.0),
                    ],
                    1.6,
                ),
                Path(&[(12.0, 6.9), (12.0, 19.0)], 0.0),
            ],
            Self::Mail => &[
                Loop(&[(3.8, 5.6), (20.2, 5.6), (20.2, 18.4), (3.8, 18.4)], 2.6),
                Path(&[(4.7, 7.7), (12.0, 13.2), (19.3, 7.7)], 1.6),
            ],
            Self::Spelling => &[
                Path(&[(3.8, 15.4), (8.2, 4.5), (12.6, 15.4)], 0.7),
                Path(&[(5.4, 11.7), (11.0, 11.7)], 0.0),
                Path(&[(13.9, 17.5), (16.3, 19.9), (20.6, 14.3)], 0.5),
            ],
            Self::Text => &[
                // The bars sit on pixel centres at 16 px, where the stem cannot.
                Path(&[(4.5, 7.6), (4.5, 3.75), (19.5, 3.75), (19.5, 7.6)], 0.9),
                Path(&[(12.0, 3.75), (12.0, 20.25)], 0.0),
                Path(&[(8.9, 20.25), (15.1, 20.25)], 0.0),
            ],
            Self::Spark => &[
                Loop(
                    &[
                        (10.4, 5.9),
                        (12.3, 11.2),
                        (17.6, 13.1),
                        (12.3, 15.0),
                        (10.4, 20.3),
                        (8.5, 15.0),
                        (3.7, 13.1),
                        (8.5, 11.2),
                    ],
                    0.9,
                ),
                Path(&[(18.1, 3.7), (18.1, 8.1)], 0.0),
                Path(&[(15.9, 5.9), (20.3, 5.9)], 0.0),
            ],
            Self::Restore => &[
                Arc((12.3, 12.5), 7.5, -0.137, 2.5),
                Path(&[(5.1, 4.6), (5.1, 9.1), (9.6, 9.1)], 0.5),
            ],
            Self::Settings => &[
                Ring((12.0, 12.0), 2.9),
                Loop(
                    &[
                        (9.76, 5.47),
                        (10.19, 3.08),
                        (13.81, 3.08),
                        (14.24, 5.47),
                        (15.03, 5.8),
                        (17.03, 4.42),
                        (19.58, 6.97),
                        (18.2, 8.97),
                        (18.53, 9.76),
                        (20.92, 10.19),
                        (20.92, 13.81),
                        (18.53, 14.24),
                        (18.2, 15.03),
                        (19.58, 17.03),
                        (17.03, 19.58),
                        (15.03, 18.2),
                        (14.24, 18.53),
                        (13.81, 20.92),
                        (10.19, 20.92),
                        (9.76, 18.53),
                        (8.97, 18.2),
                        (6.97, 19.58),
                        (4.42, 17.03),
                        (5.8, 15.03),
                        (5.47, 14.24),
                        (3.08, 13.81),
                        (3.08, 10.19),
                        (5.47, 9.76),
                        (5.8, 8.97),
                        (4.42, 6.97),
                        (6.97, 4.42),
                        (8.97, 5.8),
                    ],
                    1.3,
                ),
            ],
            Self::Back => &[Path(&[(14.8, 5.2), (8.0, 12.0), (14.8, 18.8)], 0.8)],
            Self::Up => &[Path(&[(5.6, 15.2), (12.0, 8.8), (18.4, 15.2)], 0.8)],
            Self::Down => &[Path(&[(5.6, 8.8), (12.0, 15.2), (18.4, 8.8)], 0.8)],
            Self::Puzzle | Self::Translate => return None,
        })
    }
}

/// Distance from a point in the 24-unit artwork frame to the nearest pen stroke.
fn stroke_distance(paths: &[Ink], point: Point) -> f32 {
    let mut distance_sq = f32::INFINITY;
    for path in paths {
        match path {
            Ink::Path(points, radius) => {
                distance_sq = distance_sq.min(path_distance_sq(point, points, *radius, false));
            }
            Ink::Loop(points, radius) => {
                distance_sq = distance_sq.min(path_distance_sq(point, points, *radius, true));
            }
            Ink::Arc((x, y), radius, middle, half) => {
                let (dx, dy) = (point.0 - x, point.1 - y);
                let (sin, cos) = middle.sin_cos();
                // Fold the arc onto its middle: only one end can then be the nearest.
                let (along, across) = (dx * cos + dy * sin, (dy * cos - dx * sin).abs());
                distance_sq = distance_sq.min(if across.atan2(along) <= *half {
                    (dx.hypot(dy) - radius).powi(2)
                } else {
                    let (sin, cos) = half.sin_cos();
                    (along - radius * cos).powi(2) + (across - radius * sin).powi(2)
                });
            }
            Ink::Ring((x, y), radius) => {
                let distance = (point.0 - x).hypot(point.1 - y) - radius;
                distance_sq = distance_sq.min(distance * distance);
            }
        }
    }
    distance_sq.sqrt()
}

/// Squared distance to a polyline whose corners are replaced by tangent arcs.
fn path_distance_sq(point: Point, points: &[Point], radius: f32, closed: bool) -> f32 {
    let n = points.len();
    let edges = if closed { n } else { n - 1 };
    let sub = |a: Point, b: Point| (a.0 - b.0, a.1 - b.1);
    let along = |a: Point, d: Point, t: f32| (a.0 + d.0 * t, a.1 + d.1 * t);
    let mut nearest = f32::INFINITY;
    // Each corner trims the two edges that meet in it; the arc fills the gap.
    let corner = |i: usize| -> Option<(Point, Point, Point, f32, f32)> {
        if radius <= 0.0 || !closed && (i == 0 || i == n - 1) {
            return None;
        }
        let at = points[i];
        let (before, after) = (
            sub(points[(i + n - 1) % n], at),
            sub(points[(i + 1) % n], at),
        );
        let (l0, l1) = (before.0.hypot(before.1), after.0.hypot(after.1));
        let (u, v) = ((before.0 / l0, before.1 / l0), (after.0 / l1, after.1 / l1));
        let cos = u.0 * v.0 + u.1 * v.1;
        let (half_sin, half_cos) = (((1.0 - cos) / 2.0).sqrt(), ((1.0 + cos) / 2.0).sqrt());
        if half_cos < 0.01 {
            return None; // Straight through: nothing to round.
        }
        // An edge shared by two corners gives each of them half; an open end gives all.
        let share = |len: f32, end: bool| if end { len } else { len / 2.0 };
        let room = share(l0, !closed && i == 1).min(share(l1, !closed && i + 2 == n));
        let trim = (radius * half_cos / half_sin).min(room);
        let radius = trim * half_sin / half_cos;
        let middle = (u.0 + v.0, u.1 + v.1);
        let length = middle.0.hypot(middle.1);
        let center = along(
            at,
            (middle.0 / length, middle.1 / length),
            radius / half_sin,
        );
        Some((
            along(at, u, trim),
            along(at, v, trim),
            center,
            radius,
            half_sin,
        ))
    };
    for i in 0..edges {
        let next = (i + 1) % n;
        let from = corner(i).map_or(points[i], |c| c.1);
        let to = corner(next).map_or(points[next], |c| c.0);
        nearest = nearest.min(segment_distance_sq(point, from, to));
    }
    for (i, &at) in points.iter().enumerate() {
        if let Some((_, _, center, radius, cos)) = corner(i) {
            let (d, axis) = (sub(point, center), sub(at, center));
            let (reach, length) = (d.0.hypot(d.1), axis.0.hypot(axis.1));
            if d.0 * axis.0 + d.1 * axis.1 >= reach * length * cos {
                nearest = nearest.min((reach - radius).powi(2));
            }
        }
    }
    nearest
}

fn raster_action(paths: &[Ink], rgba: &mut [u8], side: usize) {
    // One 1.75-unit round pen: close to the stem of the medium-weight label beside it.
    let step = 24.0 / side as f32;
    for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let point = (
            ((i % side) as f32 + 0.5) * step,
            ((i / side) as f32 + 0.5) * step,
        );
        let alpha = (0.5 + (0.875 - stroke_distance(paths, point)) / step).clamp(0.0, 1.0);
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
    // Claude's orange, a little lighter than in the window: the smallest icons need the light.
    const ORANGE: Rgb = [226.0, 126.0, 92.0];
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

    // Warm graphite glass, lit from above.
    let fall = ((y - 0.06) / 0.85).clamp(0.0, 1.0);
    let mut rgb = mix_rgb([80.0, 77.0, 71.0], [29.0, 28.0, 26.0], fall);
    let mut orange = ORANGE;
    if let Some(tray) = art.tray {
        let rim = (1.0 + face / 0.007).clamp(0.0, 1.0) * (0.36 - 0.26 * fall);
        rgb = mix_rgb(rgb, WHITE, rim);
        // The lit action warms the glass around it.
        let glow = 1.0 - ((x - art.lit.0 .0).hypot(y - art.lit.0 .1) / 0.42).clamp(0.0, 1.0);
        rgb = mix_rgb(rgb, ORANGE, 0.18 * glow * glow);
        rgb = mix_rgb(
            rgb,
            [11.0, 10.0, 9.0],
            0.44 * shadow(tray.distance((x, y - 0.024)), 0.08),
        );
        let bar = tray.distance(point);
        let across = ((y - tray.0 .1) / tray.1 .1).clamp(-1.0, 1.0);
        let edge = (1.0 + bar / 0.006).clamp(0.0, 1.0) * (0.17 - 0.11 * across);
        rgb = mix_rgb(rgb, WHITE, (0.19 - 0.05 * across + edge) * cover(bar));
        orange = mix_rgb(
            [243.0, 158.0, 124.0],
            [208.0, 104.0, 70.0],
            (across + 1.0) / 2.0,
        );
    }

    let lit = cover(art.lit.distance(point));
    rgb = mix_rgb(rgb, orange, lit);
    for other in art.others {
        rgb = mix_rgb(rgb, WHITE, art.frost * cover(other.distance(point)));
    }
    if art.tray.is_some() {
        // Real command glyphs once a stroke covers a pixel, plain marks below that.
        let slots = std::iter::once(&art.lit).chain(art.others);
        for (slot, glyph) in slots.zip([Glyph::Search, Glyph::Copy, Glyph::Link]) {
            let (dx, dy) = (x - slot.0 .0, y - slot.0 .1);
            if dx.abs().max(dy.abs()) > 0.1 {
                continue;
            }
            let distance = if cell < 1.0 / 90.0 {
                const SIDE: f32 = 0.150;
                let frame = (dx / SIDE * 24.0 + 12.0, dy / SIDE * 24.0 + 12.0);
                let paths = glyph.artwork().unwrap_or_default();
                (stroke_distance(paths, frame) - 1.15) * SIDE / 24.0
            } else {
                dx.hypot(dy) - 0.034
            };
            let ink = if lit > 0.5 { [46.0, 20.0, 10.0] } else { WHITE };
            rgb = mix_rgb(rgb, ink, 0.95 * cover(distance));
        }
    }
    rgb = mix_rgb(rgb, WHITE, 0.94 * cover(art.text.distance(point)));
    rgb = mix_rgb(rgb, ORANGE, cover(art.caret.distance(point)));

    let alpha = a + drop;
    let rgb = mix_rgb([10.0, 9.0, 8.0], rgb, a / alpha);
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
    fn rounded_paths_run_on_their_arc_and_every_mark_stays_in_the_live_area() {
        use super::{path_distance_sq, raster_action};
        // A right angle at the origin, rounded to 4: the arc's middle is on the path and
        // the sharp corner is not.
        let elbow = [(0.0, 10.0), (0.0, 0.0), (10.0, 0.0)];
        let on = 4.0 - 4.0 / 2.0_f32.sqrt();
        assert!(path_distance_sq((on, on), &elbow, 4.0, false) < 1e-4);
        assert!(path_distance_sq((0.0, 0.0), &elbow, 4.0, false) > 2.0);
        assert!(path_distance_sq((0.0, 0.0), &elbow, 0.0, false) < 1e-6);
        assert!(path_distance_sq((0.0, 7.0), &elbow, 4.0, false) < 1e-6);
        for glyph in [
            Glyph::Search,
            Glyph::Link,
            Glyph::Scissors,
            Glyph::Copy,
            Glyph::Paste,
            Glyph::Folder,
            Glyph::Book,
            Glyph::Mail,
            Glyph::Spelling,
            Glyph::Restore,
            Glyph::Settings,
            Glyph::Back,
            Glyph::Up,
            Glyph::Down,
        ] {
            const SIDE: usize = 96;
            let mut mask = vec![0; SIDE * SIDE * 4];
            raster_action(glyph.artwork().unwrap(), &mut mask, SIDE);
            let (mut min, mut max) = ([f32::MAX; 2], [0.0_f32; 2]);
            for (i, pixel) in mask.as_chunks::<4>().0.iter().enumerate() {
                if pixel[3] > 127 {
                    for (axis, at) in [i % SIDE, i / SIDE].into_iter().enumerate() {
                        min[axis] = min[axis].min(at as f32 / 4.0);
                        max[axis] = max[axis].max((at + 1) as f32 / 4.0);
                    }
                }
            }
            for axis in 0..2 {
                assert!(
                    min[axis] >= 2.0 && max[axis] <= 22.0,
                    "{glyph:?} {min:?} {max:?}"
                );
                let middle = (min[axis] + max[axis]) / 2.0;
                assert!((middle - 12.0).abs() <= 0.8, "{glyph:?} sits at {middle}");
            }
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
            for orange in [lit, caret] {
                assert!(
                    orange[0] > 180 && orange[0] > orange[2] + 80,
                    "{size}px orange: {orange:?}"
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
            ActionId::Text,
            ActionId::Ai,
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
