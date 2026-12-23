use egui::epaint::{Mesh, PathShape, PathStroke};
use egui::{
    vec2, Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect, Shape,
    Theme, Vec2,
};

/// Colours for the app chrome, following the macOS light/dark appearance.
/// Claude's colours: a warm neutral ramp per appearance and one orange. With one hairline
/// weight, every surface in the window is derived from these instead of ad-hoc tints.
///
/// The ramp is opaque and is what `mix` and contrast checks work with. The
/// `glass_*` tones are only ever painted: they let the blurred desktop through,
/// or repeat the opaque ramp when there is no blur behind the window.
pub struct Palette {
    pub dark: bool,
    pub window_bg: Color32,
    pub group_bg: Color32,
    pub field_bg: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub accent_soft: Color32,
    pub control_bg: Color32,
    pub control_stroke: Color32,
    pub hover_bg: Color32,
    pub separator: Color32,
    pub glass_window: Color32,
    pub glass_card: Color32,
    pub glass_group: Color32,
    pub glass_stroke: Color32,
    /// The one raised surface: the capsule behind whatever is selected.
    pub raised: Color32,
    pub switch_off: Color32,
    /// Something went well. The accent cannot say so: it is too close to `warn`.
    pub good: Color32,
    pub warn: Color32,
    /// Fills behind white text: a passing notice, and one that reports a failure.
    pub notice: Color32,
    pub danger: Color32,
    /// Light caught by the upper edge of a pane, and the shade it casts below.
    pub highlight: Color32,
    pub shadow: Color32,
}

fn glass_flag() -> egui::Id {
    egui::Id::unique("popbar-window-has-glass")
}

/// Record whether the native blur is installed behind the window.
pub fn set_glass(ctx: &Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(glass_flag(), on));
}

/// Type scale in points: four clearly different steps and nothing in between.
pub const TEXT_CAPTION: f32 = 11.0;
pub const TEXT_LABEL: f32 = 13.0;
pub const TEXT_TITLE: f32 = 16.0;
pub const TEXT_HERO: f32 = 22.0;

/// Claude's orange, for areas without words on them. Small words on a light ground need the
/// deeper `accent`.
pub const ORANGE: Color32 = Color32::from_rgb(217, 119, 87);
/// Something went well, on dark ground whatever the appearance.
pub const LEAF: Color32 = Color32::from_rgb(160, 184, 128);

/// Corner radii: a pane, a control on it, and the capsule inside a control.
pub const RADIUS_CARD: u8 = 12;
pub const RADIUS_CONTROL: u8 = 8;
pub const RADIUS_INNER: u8 = 6;

pub fn palette(ctx: &Context) -> Palette {
    let dark = matches!(ctx.theme(), Theme::Dark);
    let glass = ctx.data(|d| d.get_temp(glass_flag())).unwrap_or(false);
    if dark {
        let window_bg = Color32::from_rgb(31, 30, 29);
        let text = Color32::from_rgb(250, 249, 245);
        let accent = Color32::from_rgb(217, 119, 87);
        Palette {
            dark,
            window_bg,
            group_bg: Color32::from_rgb(48, 48, 46),
            field_bg: Color32::from_rgb(38, 38, 36),
            text,
            weak: Color32::from_rgb(176, 174, 165),
            accent,
            on_accent: Color32::from_rgb(38, 18, 10),
            accent_soft: fade(accent, 0.16),
            control_bg: Color32::from_rgb(56, 55, 52),
            control_stroke: Color32::from_rgb(78, 76, 71),
            hover_bg: fade(text, 0.08),
            separator: fade(text, 0.09),
            glass_window: if glass {
                fade(window_bg, 0.62)
            } else {
                window_bg
            },
            glass_card: if glass {
                Color32::from_white_alpha(15)
            } else {
                Color32::from_rgb(42, 41, 39)
            },
            glass_group: fade(text, 0.05),
            glass_stroke: Color32::from_white_alpha(20),
            raised: Color32::from_rgb(92, 90, 84),
            switch_off: Color32::from_rgb(77, 75, 70),
            good: Color32::from_rgb(160, 184, 128),
            warn: Color32::from_rgb(240, 178, 74),
            notice: Color32::from_rgb(66, 64, 60),
            danger: Color32::from_rgb(122, 48, 51),
            highlight: Color32::from_white_alpha(58),
            shadow: Color32::from_black_alpha(66),
        }
    } else {
        let window_bg = Color32::from_rgb(250, 249, 245);
        let text = Color32::from_rgb(31, 30, 29);
        let accent = Color32::from_rgb(178, 83, 50);
        Palette {
            dark,
            window_bg,
            group_bg: Color32::from_rgb(240, 238, 230),
            field_bg: Color32::WHITE,
            text,
            weak: Color32::from_rgb(100, 97, 89),
            accent,
            on_accent: Color32::WHITE,
            accent_soft: fade(accent, 0.12),
            control_bg: Color32::from_rgb(237, 234, 225),
            control_stroke: Color32::from_rgb(218, 214, 202),
            hover_bg: fade(text, 0.06),
            separator: fade(text, 0.09),
            glass_window: if glass {
                fade(window_bg, 0.60)
            } else {
                window_bg
            },
            glass_card: if glass {
                Color32::from_white_alpha(153)
            } else {
                Color32::WHITE
            },
            glass_group: fade(Color32::from_rgb(120, 104, 64), 0.08),
            glass_stroke: Color32::from_black_alpha(20),
            raised: Color32::WHITE,
            switch_off: Color32::from_rgb(209, 205, 193),
            good: Color32::from_rgb(88, 108, 62),
            warn: Color32::from_rgb(196, 122, 16),
            notice: Color32::from_rgb(48, 47, 44),
            danger: Color32::from_rgb(156, 48, 52),
            highlight: Color32::from_black_alpha(12),
            shadow: Color32::from_black_alpha(20),
        }
    }
}

/// Points along a rounded rectangle, grown outwards by `grow`. Every ring of the same
/// rectangle has the same number of points, so two rings can be joined into a band.
fn rounded_ring(rect: Rect, radius: f32, grow: f32) -> Vec<Pos2> {
    const STEPS: usize = 8;
    let radius = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let core = rect.shrink(radius);
    let corners = [
        core.right_bottom(),
        core.left_bottom(),
        core.left_top(),
        core.right_top(),
    ];
    let mut points = Vec::with_capacity(corners.len() * (STEPS + 1));
    for (quarter, corner) in corners.into_iter().enumerate() {
        for step in 0..=STEPS {
            let turn = quarter as f32 + step as f32 / STEPS as f32;
            let angle = turn * std::f32::consts::FRAC_PI_2;
            points.push(corner + Vec2::angled(angle) * (radius + grow));
        }
    }
    points
}

/// The shade a pane casts, painted only outside its outline: the pane is translucent, so
/// anything under it would show through as a dirty tint.
fn cast_shadow(rect: Rect, radius: f32, reach: f32, color: Color32) -> Mesh {
    const BANDS: u32 = 5;
    let mut mesh = Mesh::default();
    let count = rounded_ring(rect, radius, 0.0).len() as u32;
    for band in 0..=BANDS {
        let t = band as f32 / BANDS as f32;
        let ink = fade(color, (1.0 - t) * (1.0 - t));
        // It falls downwards: the outer bands slide below the pane.
        for point in rounded_ring(rect, radius, reach * t) {
            mesh.colored_vertex(point + vec2(0.0, reach * 0.3 * t), ink);
        }
        if band > 0 {
            let (inner, outer) = ((band - 1) * count, band * count);
            for i in 0..count {
                let next = (i + 1) % count;
                mesh.add_triangle(inner + i, outer + i, inner + next);
                mesh.add_triangle(outer + i, outer + next, inner + next);
            }
        }
    }
    mesh
}

/// A pane of glass: shade below, body, a faint fall of light, and a rim that is brightest
/// along the top. Cards, command keys and selection capsules are all this one shape;
/// `depth` is how far its shade reaches.
pub fn surface(rect: Rect, radius: u8, fill: Color32, depth: f32, pal: &Palette) -> Shape {
    let corner = f32::from(radius);
    let mut sheen = Mesh::default();
    let glow = Color32::from_white_alpha(if pal.dark { 9 } else { 0 });
    // Colour is linear in y, so a plain fan interpolates it exactly.
    let ring = rounded_ring(rect, corner, -0.4);
    for point in &ring {
        let down = ((point.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
        sheen.colored_vertex(*point, fade(glow, 1.0 - down));
    }
    for i in 1..ring.len() as u32 - 1 {
        sheen.add_triangle(0, i, i + 1);
    }
    let (top, rest) = (pal.highlight, pal.glass_stroke);
    let rim = PathStroke::new_uv(0.75, move |bounds, at| {
        // The bright edge fades out within the first corner's height.
        mix(top, rest, (at.y - bounds.top()) / 14.0)
    })
    .inside();
    Shape::Vec(vec![
        cast_shadow(rect, corner, depth, pal.shadow).into(),
        Shape::rect_filled(rect, radius, fill),
        sheen.into(),
        PathShape {
            points: rounded_ring(rect, corner, 0.0),
            closed: true,
            fill: Color32::TRANSPARENT,
            stroke: rim,
        }
        .into(),
    ])
}

/// A soft pool of light that falls off to nothing at `radius`.
pub fn glow(center: Pos2, radius: Vec2, color: Color32) -> Shape {
    const RINGS: u32 = 7;
    const SIDES: u32 = 40;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, color);
    for ring in 1..=RINGS {
        let t = ring as f32 / RINGS as f32;
        let ink = fade(color, (1.0 - t * t).powi(2));
        for side in 0..SIDES {
            let turn = side as f32 / SIDES as f32 * std::f32::consts::TAU;
            mesh.colored_vertex(center + Vec2::angled(turn) * radius * t, ink);
        }
        for side in 0..SIDES {
            let next = (side + 1) % SIDES;
            let outer = 1 + (ring - 1) * SIDES;
            if ring == 1 {
                mesh.add_triangle(0, outer + side, outer + next);
            } else {
                let inner = outer - SIDES;
                mesh.add_triangle(inner + side, outer + side, inner + next);
                mesh.add_triangle(outer + side, outer + next, inner + next);
            }
        }
    }
    mesh.into()
}

/// The same light on a rounded card. A clip rectangle would leave a lit square behind each
/// round corner, so the mesh is the card itself: rows from edge to edge, never overlapping.
pub fn glow_in(card: Rect, corner: f32, center: Pos2, radius: Vec2, color: Color32) -> Shape {
    const BEND: u32 = 6;
    const MIDDLE: u32 = 10;
    const COLUMNS: u32 = 28;
    let mut mesh = Mesh::default();
    let straight = card.height() - 2.0 * corner;
    let rows = 2 * BEND + MIDDLE;
    for row in 0..=rows {
        // How far down, and how far in the round corners push the edges there.
        let bend = |step: u32| {
            let turn = step as f32 / BEND as f32 * std::f32::consts::FRAC_PI_2;
            (corner * (1.0 - turn.cos()), corner * (1.0 - turn.sin()))
        };
        let (y, inset) = if row < BEND {
            bend(row)
        } else if row <= BEND + MIDDLE {
            let t = (row - BEND) as f32 / MIDDLE as f32;
            (corner + straight * t, 0.0)
        } else {
            let (up, inset) = bend(rows - row);
            (card.height() - up, inset)
        };
        for column in 0..=COLUMNS {
            let t = column as f32 / COLUMNS as f32;
            let x = inset + (card.width() - 2.0 * inset) * t;
            let pos = card.min + vec2(x, y);
            let far = ((pos - center) / radius).length_sq().min(1.0);
            mesh.colored_vertex(pos, fade(color, (1.0 - far).powi(2)));
        }
    }
    let width = COLUMNS + 1;
    for row in 0..rows {
        for column in 0..COLUMNS {
            let a = row * width + column;
            mesh.add_triangle(a, a + 1, a + width);
            mesh.add_triangle(a + 1, a + width + 1, a + width);
        }
    }
    mesh.into()
}

/// Two faint warm lights in opposite corners give the window depth without a picture
/// behind it. Weak enough that text contrast stays that of the plain ground.
pub fn ambient(window: Rect, pal: &Palette) -> Shape {
    let (orange, sand) = if pal.dark {
        (
            fade(ORANGE, 0.055),
            fade(Color32::from_rgb(212, 162, 127), 0.055),
        )
    } else {
        (
            fade(Color32::from_rgb(222, 160, 110), 0.100),
            fade(Color32::from_rgb(212, 162, 127), 0.110),
        )
    };
    let reach = vec2(window.width() * 0.62, window.height() * 0.70);
    Shape::Vec(vec![
        glow(window.left_top() + vec2(30.0, 0.0), reach, orange),
        glow(window.right_bottom(), reach, sand),
    ])
}

/// The preferences window and the demo share the app palette. Kept as a
/// separate entry point so callers do not need to know that.
pub fn main_palette(ctx: &Context) -> Palette {
    palette(ctx)
}

const KEYCAP: &str = "Keycap";
const MAIN_EMPHASIS: &str = "PopBar Main Emphasis";
const LABEL: &str = "PopBar Label";

pub fn label_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(LABEL.into()))
}

pub fn main_emphasis_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MAIN_EMPHASIS.into()))
}

/// Small secondary text: captions, column titles, helper lines.
pub fn caption_font(size: f32) -> FontId {
    label_font(size)
}

/// PingFang SC is the macOS Chinese system face. Latin and digits come from SF Pro, as in
/// every native window and in the floating bar; see [`baseline_shift`] for how the two
/// are kept on one line.
fn pingfang_path() -> Option<std::path::PathBuf> {
    for candidate in [
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/Supplemental/PingFang.ttc",
    ] {
        let path = std::path::Path::new(candidate);
        if path.is_file() {
            return Some(path.to_path_buf());
        }
    }
    // Some macOS releases keep PingFang in a versioned font asset; look for it
    // without depending on the asset's hash.
    fn search(dir: &std::path::Path, depth: usize) -> Option<std::path::PathBuf> {
        if depth == 0 {
            return None;
        }
        for entry in std::fs::read_dir(dir).ok()?.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Some(found) = search(&path, depth - 1) {
                    return Some(found);
                }
            } else if path.file_name().is_some_and(|name| name == "PingFang.ttc") {
                return Some(path);
            }
        }
        None
    }
    for entry in std::fs::read_dir("/System/Library/AssetsV2")
        .ok()?
        .flatten()
    {
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with("com_apple_MobileAsset_Font")
        {
            if let Some(found) = search(&entry.path(), 4) {
                return Some(found);
            }
        }
    }
    None
}

/// System-provided collections vary between macOS versions. Never assume a
/// region or weight from its numeric position (the first face can be HK/TC).
fn face_index(bytes: &[u8], postscript: &str) -> Option<u32> {
    (0..ttf_parser::fonts_in_collection(bytes).unwrap_or(1)).find(|&index| {
        ttf_parser::Face::parse(bytes, index).is_ok_and(|face| {
            face.names().into_iter().any(|n| {
                n.name_id == ttf_parser::name_id::POST_SCRIPT_NAME
                    && (n.name == postscript.as_bytes()
                        || n.to_string().as_deref() == Some(postscript))
            })
        })
    })
}

/// Share one immutable blob across weights; never ship system font bytes.
fn add_collection(fonts: &mut FontDefinitions, path: &std::path::Path, names: &[(&str, &str)]) {
    let Ok(bytes) = std::fs::read(path) else {
        return;
    };
    let blob = FontData::from_owned(bytes);
    for &(key, ps) in names {
        if let Some(index) = face_index(blob.bytes(), ps) {
            let data = FontData::from_blob(blob.font.clone(), index);
            fonts
                .font_data
                .insert(key.into(), std::sync::Arc::new(data));
        }
    }
}

/// Where a face puts its baseline below the middle of a row, in ems. The text engine
/// centres each face's own box in the row instead of aligning baselines.
fn baseline_below_middle(bytes: &[u8], index: u32) -> Option<f32> {
    let face = ttf_parser::Face::parse(bytes, index).ok()?;
    let (up, down) = (f32::from(face.ascender()), f32::from(face.descender()));
    let height = up - down + f32::from(face.line_gap());
    Some((up - height / 2.0) / f32::from(face.units_per_em()))
}

/// SF Pro is one variable file: take the three weights the interface uses from it, at the
/// optical size for text, and lift it onto PingFang's baseline.
fn add_latin(fonts: &mut FontDefinitions) {
    let Ok(bytes) = std::fs::read("/System/Library/Fonts/SFNS.ttf") else {
        return;
    };
    let chinese = fonts
        .font_data
        .get("pf-regular")
        .and_then(|data| baseline_below_middle((*data.font).as_ref(), data.index));
    let shift = match (chinese, baseline_below_middle(&bytes, 0)) {
        (Some(chinese), Some(latin)) => chinese - latin,
        _ => 0.0,
    };
    let blob = FontData::from_owned(bytes);
    for (key, weight) in [
        ("sf-regular", 400.0),
        ("sf-medium", 510.0),
        ("sf-semibold", 590.0),
    ] {
        let mut data = FontData::from_blob(blob.font.clone(), 0);
        data.tweak.y_offset_factor = shift;
        data.tweak.coords =
            egui::epaint::text::VariationCoords::new([(b"wght", weight), (b"opsz", 17.0)]);
        fonts
            .font_data
            .insert(key.into(), std::sync::Arc::new(data));
    }
}

fn system_fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    if let Some(path) = pingfang_path() {
        add_collection(
            &mut fonts,
            &path,
            &[
                ("pf-regular", "PingFangSC-Regular"),
                ("pf-medium", "PingFangSC-Medium"),
                ("pf-semibold", "PingFangSC-Semibold"),
            ],
        );
    }
    add_collection(
        &mut fonts,
        "/System/Library/Fonts/Hiragino Sans GB.ttc".as_ref(),
        &[
            ("gb-regular", "HiraginoSansGB-W3"),
            ("gb-bold", "HiraginoSansGB-W6"),
        ],
    );
    add_latin(&mut fonts);
    if let Ok(bytes) = std::fs::read("/Library/Fonts/Arial Unicode.ttf") {
        fonts.font_data.insert(
            "arial-unicode".into(),
            std::sync::Arc::new(FontData::from_owned(bytes)),
        );
    }
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let stack = |first: &[&str]| -> Vec<String> {
        first
            .iter()
            .filter(|k| fonts.font_data.contains_key(**k))
            .map(|k| k.to_string())
            .chain(fallback.iter().cloned())
            .collect()
    };
    let body = stack(&["sf-regular", "pf-regular", "gb-regular", "arial-unicode"]);
    // Prefer the same family's regular over switching to a different family
    // just for medium. Headings can fall back to a genuine Hiragino W6.
    let label = stack(&[
        "sf-medium",
        "pf-medium",
        "pf-regular",
        "gb-regular",
        "arial-unicode",
    ]);
    let heading = stack(&[
        "sf-semibold",
        "pf-semibold",
        "pf-medium",
        "pf-regular",
        "gb-bold",
        "gb-regular",
        "arial-unicode",
    ]);
    let keycaps = stack(&["sf-regular", "pf-regular", "gb-regular", "arial-unicode"]);
    fonts.families.insert(FontFamily::Proportional, body);
    for (name, family) in [(LABEL, label), (MAIN_EMPHASIS, heading), (KEYCAP, keycaps)] {
        fonts.families.insert(FontFamily::Name(name.into()), family);
    }
    for key in ["pf-regular", "gb-regular", "arial-unicode"] {
        if fonts.font_data.contains_key(key) {
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .push(key.into());
        }
    }
    fonts
}

pub fn install_fonts(ctx: &Context) {
    static BASE: std::sync::OnceLock<FontDefinitions> = std::sync::OnceLock::new();
    ctx.set_fonts(BASE.get_or_init(system_fonts).clone());
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    // Channels are stored premultiplied, and blending them that way is the correct blend.
    Color32::from_rgba_premultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
}

pub fn fade(c: Color32, alpha: f32) -> Color32 {
    c.gamma_multiply(alpha.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_in_a_card_never_reaches_past_its_round_corners() {
        let card = Rect::from_min_size(Pos2::new(10.0, 20.0), vec2(160.0, 42.0));
        for center in [card.left_bottom(), card.center(), Pos2::new(-40.0, 0.0)] {
            let light = glow_in(card, 8.0, center, Vec2::splat(92.0), LEAF);
            let Shape::Mesh(mesh) = light else {
                panic!("light is one mesh")
            };
            assert!(mesh.is_valid());
            for vertex in &mesh.vertices {
                let core = card.shrink(8.0).clamp(vertex.pos);
                assert!((vertex.pos - core).length() <= 8.01, "{:?}", vertex.pos);
            }
        }
    }

    #[test]
    fn both_appearances_keep_text_legible_on_every_surface() {
        let luminance = |c: Color32| {
            let c = egui::Rgba::from(c);
            0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b()
        };
        let contrast = |a: Color32, b: Color32| {
            let (a, b) = (luminance(a), luminance(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        let ctx = Context::default();
        for theme in [Theme::Light, Theme::Dark] {
            ctx.set_theme(theme);
            let pal = palette(&ctx);
            for surface in [
                pal.window_bg,
                pal.glass_card,
                pal.group_bg,
                pal.field_bg,
                pal.control_bg,
                pal.raised,
            ] {
                assert_eq!(surface.a(), 255, "no blur means no transparency");
                let quiet = if surface == pal.raised {
                    pal.text
                } else {
                    pal.weak
                };
                for ink in [pal.text, quiet] {
                    let ratio = contrast(ink, surface);
                    assert!(ratio >= 4.5, "{theme:?}: {ink:?} on {surface:?} = {ratio}");
                }
            }
            assert!(contrast(pal.on_accent, pal.accent) >= 4.5);
            // Both are also used for small words on a card or the window.
            for ink in [pal.accent, pal.good] {
                for surface in [pal.window_bg, pal.glass_card] {
                    let ratio = contrast(ink, surface);
                    assert!(ratio >= 4.5, "{theme:?}: {ink:?} on {surface:?} = {ratio}");
                }
            }
        }
        set_glass(&ctx, true);
        let pal = palette(&ctx);
        assert!(pal.glass_window.a() < 255 && pal.glass_card.a() < 255);
    }

    #[test]
    fn latin_and_chinese_share_one_baseline_in_every_text_size() {
        let fonts = system_fonts();
        if !(fonts.font_data.contains_key("sf-medium") && fonts.font_data.contains_key("pf-medium"))
        {
            return; // Not a stock macOS: nothing to align.
        }
        let ctx = Context::default();
        ctx.set_fonts(fonts.clone());
        // Rows snap to whole pixels; a dense screen leaves only the real difference.
        ctx.set_pixels_per_point(8.0);
        for _ in 0..2 {
            ctx.run_ui(Default::default(), |_| {})
                .textures_delta
                .clear();
        }
        for size in [TEXT_CAPTION, TEXT_LABEL, TEXT_TITLE, TEXT_HERO] {
            for font in [
                FontId::proportional(size),
                label_font(size),
                main_emphasis_font(size),
            ] {
                let key = &fonts.families[&font.family][0];
                assert!(key.starts_with("sf-"), "{key} leads {font:?}");
                let lift = fonts.font_data[key].tweak.y_offset_factor * size;
                let galley =
                    ctx.fonts_mut(|f| f.layout_no_wrap("App 中".into(), font, Color32::WHITE));
                let glyphs = &galley.rows[0].glyphs;
                let (latin, chinese) = (glyphs[0].pos.y + lift, glyphs[4].pos.y);
                assert!((latin - chinese).abs() <= 0.2, "{size}: {latin} {chinese}");
            }
        }
    }

    #[test]
    fn translucent_colours_keep_their_tone_when_faded_or_mixed() {
        let glass = Color32::from_white_alpha(60);
        assert_eq!(fade(glass, 1.0), glass);
        assert_eq!(mix(glass, glass, 0.5), glass);
        assert_eq!(fade(Color32::WHITE, 0.0), Color32::TRANSPARENT);
    }

    #[test]
    fn a_pane_shades_only_its_surroundings_and_keeps_its_own_tone() {
        let rect = Rect::from_min_size(Pos2::new(40.0, 40.0), vec2(200.0, 80.0));
        let mesh = cast_shadow(rect, 12.0, 14.0, Color32::BLACK);
        assert!(mesh.is_valid());
        for triangle in mesh.indices.chunks(3) {
            let at = |i: usize| mesh.vertices[triangle[i] as usize].pos.to_vec2();
            let middle = ((at(0) + at(1) + at(2)) / 3.0).to_pos2();
            assert!(!rect.shrink(4.0).contains(middle), "{middle:?} is inside");
        }
    }

    #[test]
    fn semantic_fonts_resolve_and_weight_names_match_installed_faces() {
        let fonts = system_fonts();
        for name in [LABEL, MAIN_EMPHASIS, KEYCAP] {
            let family = &fonts.families[&FontFamily::Name(name.into())];
            assert!(!family.is_empty() && family.iter().all(|k| fonts.font_data.contains_key(k)));
        }
        assert_eq!(face_index(b"not a font", "PingFangSC-Regular"), None);
        if let Some(path) = pingfang_path() {
            let bytes = std::fs::read(path).unwrap();
            for (key, ps) in [
                ("pf-regular", "PingFangSC-Regular"),
                ("pf-medium", "PingFangSC-Medium"),
                ("pf-semibold", "PingFangSC-Semibold"),
            ] {
                assert_eq!(
                    fonts.font_data.get(key).map(|f| f.index),
                    face_index(&bytes, ps)
                );
            }
        }
    }
}
