use egui::{Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Theme};

/// Colours for the app chrome, following the macOS light/dark appearance.
/// One neutral ramp per appearance, one accent, one hairline weight: every
/// surface in the window is derived from these instead of ad-hoc tints.
pub struct Palette {
    pub dark: bool,
    pub window_bg: Color32,
    pub card_bg: Color32,
    pub group_bg: Color32,
    pub field_bg: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub accent_soft: Color32,
    pub control_bg: Color32,
    pub control_stroke: Color32,
    pub card_stroke: Color32,
    pub specular: Color32,
    pub shadow_tint: Color32,
    pub hover_bg: Color32,
    pub separator: Color32,
}

/// Type scale in points. The window is 520 pt wide, so five steps are enough;
/// captions never drop below 11 pt and the specimen never exceeds the title.
pub const TEXT_CAPTION: f32 = 11.0;
pub const TEXT_LABEL: f32 = 13.0;
pub const TEXT_TITLE: f32 = 15.0;
pub const TEXT_HERO: f32 = 19.5;

pub fn palette(ctx: &Context) -> Palette {
    let dark = matches!(ctx.theme(), Theme::Dark);
    if dark {
        Palette {
            dark,
            window_bg: Color32::from_rgb(22, 26, 24),
            card_bg: Color32::from_rgb(30, 36, 33),
            group_bg: Color32::from_rgb(37, 44, 40),
            field_bg: Color32::from_rgb(32, 39, 35),
            text: Color32::from_rgb(241, 245, 242),
            weak: Color32::from_rgb(163, 176, 169),
            accent: Color32::from_rgb(111, 224, 175),
            on_accent: Color32::from_rgb(11, 33, 24),
            accent_soft: Color32::from_rgba_unmultiplied(111, 224, 175, 34),
            control_bg: Color32::from_rgb(40, 48, 44),
            control_stroke: Color32::from_rgb(58, 69, 63),
            card_stroke: Color32::from_rgba_unmultiplied(241, 245, 242, 18),
            specular: Color32::from_rgba_unmultiplied(255, 255, 255, 20),
            shadow_tint: Color32::from_rgba_unmultiplied(0, 0, 0, 64),
            hover_bg: Color32::from_rgba_unmultiplied(241, 245, 242, 20),
            separator: Color32::from_rgba_unmultiplied(241, 245, 242, 22),
        }
    } else {
        Palette {
            dark,
            window_bg: Color32::from_rgb(246, 247, 244),
            card_bg: Color32::from_rgb(255, 255, 255),
            group_bg: Color32::from_rgb(239, 242, 237),
            field_bg: Color32::from_rgb(245, 247, 243),
            text: Color32::from_rgb(24, 30, 27),
            weak: Color32::from_rgb(102, 112, 106),
            accent: Color32::from_rgb(17, 114, 79),
            on_accent: Color32::WHITE,
            accent_soft: Color32::from_rgba_unmultiplied(17, 114, 79, 26),
            control_bg: Color32::from_rgb(238, 241, 235),
            control_stroke: Color32::from_rgb(220, 225, 217),
            card_stroke: Color32::from_rgba_unmultiplied(24, 30, 27, 20),
            specular: Color32::from_rgba_unmultiplied(255, 255, 255, 190),
            shadow_tint: Color32::from_rgba_unmultiplied(18, 28, 22, 16),
            hover_bg: Color32::from_rgba_unmultiplied(24, 30, 27, 18),
            separator: Color32::from_rgba_unmultiplied(24, 30, 27, 22),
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
