use egui::{Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Theme};

/// Colours for the app chrome, following the macOS light/dark appearance.
pub struct Palette {
    pub dark: bool,
    pub window_bg: Color32,
    pub card_bg: Color32,
    pub card_stroke: Color32,
    pub group_bg: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub accent: Color32,
    pub control_bg: Color32,
    pub control_stroke: Color32,
    pub hover_bg: Color32,
    pub separator: Color32,
}

pub fn palette(ctx: &Context) -> Palette {
    let dark = matches!(ctx.theme(), Theme::Dark);
    if dark {
        Palette {
            dark,
            window_bg: Color32::from_rgb(28, 28, 30),
            card_bg: Color32::from_rgb(44, 44, 46),
            card_stroke: Color32::from_rgba_unmultiplied(255, 255, 255, 18),
            group_bg: Color32::from_rgb(38, 38, 40),
            text: Color32::from_rgb(245, 245, 247),
            weak: Color32::from_rgb(152, 152, 157),
            accent: Color32::from_rgb(10, 132, 255),
            control_bg: Color32::from_rgb(58, 58, 60),
            control_stroke: Color32::from_rgba_unmultiplied(255, 255, 255, 20),
            hover_bg: Color32::from_rgba_unmultiplied(255, 255, 255, 22),
            separator: Color32::from_rgba_unmultiplied(255, 255, 255, 26),
        }
    } else {
        Palette {
            dark,
            window_bg: Color32::from_rgb(236, 236, 238),
            card_bg: Color32::from_rgb(252, 252, 253),
            card_stroke: Color32::from_rgba_unmultiplied(0, 0, 0, 26),
            group_bg: Color32::from_rgb(248, 248, 250),
            text: Color32::from_rgb(29, 29, 31),
            weak: Color32::from_rgb(120, 120, 128),
            accent: Color32::from_rgb(0, 122, 255),
            control_bg: Color32::from_rgb(234, 234, 237),
            control_stroke: Color32::from_rgba_unmultiplied(0, 0, 0, 16),
            hover_bg: Color32::from_rgba_unmultiplied(0, 0, 0, 18),
            separator: Color32::from_rgba_unmultiplied(0, 0, 0, 30),
        }
    }
}

/// Shared palette for the editor, category navigation, and inline preferences.
pub fn main_palette(ctx: &Context) -> Palette {
    let mut pal = palette(ctx);
    let rgb = |r, g, b| Color32::from_rgb(r, g, b);
    if pal.dark {
        pal.window_bg = rgb(24, 26, 30);
        pal.card_bg = rgb(37, 41, 50);
        pal.card_stroke = rgb(57, 64, 77);
        pal.group_bg = rgb(30, 33, 40);
        pal.control_bg = rgb(35, 39, 47);
        pal.text = rgb(240, 243, 248);
        pal.weak = rgb(180, 189, 203);
        pal.accent = rgb(152, 194, 252);
        pal.hover_bg = rgb(53, 62, 76);
    } else {
        pal.window_bg = rgb(240, 241, 243);
        pal.card_bg = rgb(253, 253, 254);
        pal.card_stroke = rgb(211, 218, 228);
        pal.group_bg = rgb(239, 242, 247);
        pal.control_bg = rgb(246, 247, 249);
        pal.text = rgb(31, 38, 51);
        pal.weak = rgb(70, 82, 101);
        pal.accent = rgb(24, 87, 167);
        pal.hover_bg = rgb(233, 238, 246);
    }
    pal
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

/// Shortcut labels such as `⌘C`: SF carries both the command symbol and the
/// Latin keys, so the whole cap stays on one face and one baseline.
pub fn keycap_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(KEYCAP.into()))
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
