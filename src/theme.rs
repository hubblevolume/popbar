use egui::{Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Theme};

/// Colours for the app chrome, following the macOS light/dark appearance.
pub struct Palette {
    pub dark: bool,
    pub window_bg: Color32,
    pub card_bg: Color32,
    pub card_stroke: Color32,
    pub group_bg: Color32,
    pub group_stroke: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub faint: Color32,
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
            group_stroke: Color32::from_rgba_unmultiplied(255, 255, 255, 14),
            text: Color32::from_rgb(245, 245, 247),
            weak: Color32::from_rgb(152, 152, 157),
            faint: Color32::from_rgb(110, 110, 115),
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
            group_stroke: Color32::from_rgba_unmultiplied(0, 0, 0, 20),
            text: Color32::from_rgb(29, 29, 31),
            weak: Color32::from_rgb(120, 120, 128),
            faint: Color32::from_rgb(160, 160, 168),
            accent: Color32::from_rgb(0, 122, 255),
            control_bg: Color32::from_rgb(234, 234, 237),
            control_stroke: Color32::from_rgba_unmultiplied(0, 0, 0, 16),
            hover_bg: Color32::from_rgba_unmultiplied(0, 0, 0, 18),
            separator: Color32::from_rgba_unmultiplied(0, 0, 0, 30),
        }
    }
}

/// The demo window has its own palette; preferences retain the original chrome.
pub fn main_palette(ctx: &Context) -> Palette {
    let mut pal = palette(ctx);
    let rgb = |r, g, b| Color32::from_rgb(r, g, b);
    if pal.dark {
        pal.window_bg = rgb(27, 36, 48);
        pal.card_bg = rgb(35, 44, 57);
        pal.card_stroke = rgb(54, 65, 81);
        pal.text = rgb(236, 241, 248);
        pal.weak = rgb(180, 192, 207);
        pal.accent = rgb(156, 199, 255);
        pal.hover_bg = rgb(48, 61, 77);
    } else {
        pal.window_bg = rgb(243, 246, 250);
        pal.card_bg = rgb(253, 254, 255);
        pal.card_stroke = rgb(214, 223, 235);
        pal.text = rgb(26, 35, 49);
        pal.weak = rgb(67, 80, 99);
        pal.accent = rgb(24, 87, 167);
        pal.hover_bg = rgb(233, 238, 246);
    }
    pal
}

const KEYCAP: &str = "Keycap";
const MAIN_EMPHASIS: &str = "PopBar Main Emphasis";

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
        "/System/Library/AssetsV2/com_apple_MobileAsset_Font8/86ba2c91f017a3749571a82f2c6d890ac7ffb2fb.asset/AssetData/PingFang.ttc",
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

/// System sans-serif faces for Simplified Chinese and shortcut symbols.
pub fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();

    let mut add = |name: &str, path: &str, index: u32| -> bool {
        match std::fs::read(path) {
            Ok(bytes) => {
                let mut data = FontData::from_owned(bytes);
                data.index = index;
                fonts
                    .font_data
                    .insert(name.to_owned(), std::sync::Arc::new(data));
                true
            }
            Err(_) => false,
        }
    };

    let pingfang = pingfang_path()
        .and_then(|path| path.to_str().map(str::to_owned))
        .is_some_and(|path| add("pingfang", &path, 3));
    let sf = add("sf-pro", "/System/Library/Fonts/SFNS.ttf", 0);
    let avenir = add("avenir", "/System/Library/Fonts/Avenir Next.ttc", 7);
    let cjk = add(
        "hiragino-gb",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        0,
    );
    let unicode = add("arial-unicode", "/Library/Fonts/Arial Unicode.ttf", 0);

    if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
        // One face must supply both Latin and Chinese for their baselines to
        // agree. PingFang does that; if it is unavailable, Hiragino Sans GB
        // (which also carries Latin) becomes the first face instead.
        let mut order: Vec<&str> = Vec::new();
        if pingfang {
            order.push("pingfang");
        } else if cjk {
            order.push("hiragino-gb");
        }
        if sf {
            order.push("sf-pro");
        }
        if avenir {
            order.push("avenir");
        }
        if cjk && pingfang {
            order.push("hiragino-gb");
        }
        if unicode {
            order.push("arial-unicode");
        }
        for (index, name) in order.into_iter().enumerate() {
            list.insert(index, name.to_owned());
        }
    }
    if let Some(list) = fonts.families.get_mut(&FontFamily::Monospace) {
        let mut at = 0;
        if cjk {
            list.insert(at, "hiragino-gb".to_owned());
            at += 1;
        }
        if unicode {
            list.insert(at, "arial-unicode".to_owned());
        }
    }

    let proportional = fonts.families[&FontFamily::Proportional].clone();
    let mut keycap: Vec<String> = Vec::new();
    if sf {
        keycap.push("sf-pro".to_owned());
    }
    keycap.extend(proportional.iter().cloned());
    fonts
        .families
        .insert(FontFamily::Name(KEYCAP.into()), keycap);

    let mut emphasis = proportional;
    if let Some(regular) = fonts.font_data.get("pingfang") {
        let bytes = regular.bytes();
        // Four regional faces per weight in this collection: SC regular is 3,
        // SC semibold is 11. Other system layouts keep the regular fallback.
        if bytes.starts_with(b"ttcf") && bytes.get(8..12) == Some(&24u32.to_be_bytes()) {
            let face = FontData::from_blob(regular.font.clone(), 11);
            fonts
                .font_data
                .insert("pingfang-semibold".into(), std::sync::Arc::new(face));
            emphasis.insert(0, "pingfang-semibold".into());
        }
    }
    fonts
        .families
        .insert(FontFamily::Name(MAIN_EMPHASIS.into()), emphasis);
    ctx.set_fonts(fonts);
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
