use egui::{Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Theme};

/// Colours for the app chrome, following the macOS light/dark appearance.
/// One neutral ramp per appearance, one accent, one hairline weight: every
/// surface in the window is derived from these instead of ad-hoc tints.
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
}

fn glass_flag() -> egui::Id {
    egui::Id::unique("popbar-window-has-glass")
}

/// Record whether the native blur is installed behind the window.
pub fn set_glass(ctx: &Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(glass_flag(), on));
}

/// Type scale in points. The window is 520 pt wide, so five steps are enough;
/// captions never drop below 11 pt and the specimen never exceeds the title.
pub const TEXT_CAPTION: f32 = 11.0;
pub const TEXT_LABEL: f32 = 13.0;
pub const TEXT_TITLE: f32 = 15.5;
pub const TEXT_HERO: f32 = 19.5;

pub fn palette(ctx: &Context) -> Palette {
    let dark = matches!(ctx.theme(), Theme::Dark);
    let glass = ctx.data(|d| d.get_temp(glass_flag())).unwrap_or(false);
    if dark {
        let window_bg = Color32::from_rgb(24, 26, 30);
        let text = Color32::from_rgb(243, 245, 247);
        let accent = Color32::from_rgb(111, 224, 175);
        Palette {
            dark,
            window_bg,
            group_bg: Color32::from_rgb(41, 44, 50),
            field_bg: Color32::from_rgb(30, 33, 38),
            text,
            weak: Color32::from_rgb(165, 172, 181),
            accent,
            on_accent: Color32::from_rgb(11, 33, 24),
            accent_soft: fade(accent, 0.16),
            control_bg: Color32::from_rgb(47, 50, 56),
            control_stroke: Color32::from_rgb(68, 73, 82),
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
                Color32::from_rgb(34, 37, 42)
            },
            glass_group: fade(text, 0.05),
            glass_stroke: Color32::from_white_alpha(26),
        }
    } else {
        let window_bg = Color32::from_rgb(244, 245, 247);
        let text = Color32::from_rgb(27, 30, 35);
        let accent = Color32::from_rgb(17, 114, 79);
        Palette {
            dark,
            window_bg,
            group_bg: Color32::from_rgb(236, 238, 241),
            field_bg: Color32::WHITE,
            text,
            weak: Color32::from_rgb(92, 99, 108),
            accent,
            on_accent: Color32::WHITE,
            accent_soft: fade(accent, 0.12),
            control_bg: Color32::from_rgb(232, 235, 239),
            control_stroke: Color32::from_rgb(212, 216, 222),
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
            glass_group: fade(text, 0.04),
            glass_stroke: Color32::from_black_alpha(20),
        }
    }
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

/// PingFang SC is the macOS Chinese system face, and it also carries Latin and
/// digits. Using it first means a line like "允许 PopBar" is shaped entirely by
/// one face, so the two scripts share one baseline instead of being centred
/// against different faces (Avenir for Latin, Hiragino for Chinese).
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
    for (key, path) in [
        ("sf-pro", "/System/Library/Fonts/SFNS.ttf"),
        ("arial-unicode", "/Library/Fonts/Arial Unicode.ttf"),
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(key.into(), std::sync::Arc::new(FontData::from_owned(bytes)));
        }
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
    let body = stack(&["pf-regular", "gb-regular", "sf-pro", "arial-unicode"]);
    // Prefer the same family's regular over switching to a different family
    // just for medium. Headings can fall back to a genuine Hiragino W6.
    let label = stack(&[
        "pf-medium",
        "pf-regular",
        "gb-regular",
        "sf-pro",
        "arial-unicode",
    ]);
    let heading = stack(&[
        "pf-semibold",
        "pf-medium",
        "pf-regular",
        "gb-bold",
        "gb-regular",
        "sf-pro",
        "arial-unicode",
    ]);
    let keycaps = stack(&["sf-pro", "pf-regular", "gb-regular", "arial-unicode"]);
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
    Color32::from_rgba_unmultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
}

pub fn fade(c: Color32, alpha: f32) -> Color32 {
    let a = (c.a() as f32 * alpha).clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

#[cfg(test)]
mod tests {
    use super::*;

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
            ] {
                assert_eq!(surface.a(), 255, "no blur means no transparency");
                for ink in [pal.text, pal.weak] {
                    let ratio = contrast(ink, surface);
                    assert!(ratio >= 4.5, "{theme:?}: {ink:?} on {surface:?} = {ratio}");
                }
            }
            assert!(contrast(pal.on_accent, pal.accent) >= 4.5);
        }
        set_glass(&ctx, true);
        let pal = palette(&ctx);
        assert!(pal.glass_window.a() < 255 && pal.glass_card.a() < 255);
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
