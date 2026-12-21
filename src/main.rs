mod anim;
mod app;
mod bar;
mod clipwatch;
mod extensions;
mod icons;
mod lens;
mod login;
mod mac;
mod model;
mod prefs;
mod selectionwatch;
mod theme;
mod widgets;
mod word;

use std::path::PathBuf;
use std::sync::Arc;

const PREVIEW_BUILD: bool = cfg!(feature = "preview-b");
const APP_TITLE: &str = if PREVIEW_BUILD {
    "PopBar Lens Preview"
} else {
    "PopBar"
};

fn main() -> eframe::Result<()> {
    let mut screenshot: Option<PathBuf> = None;
    let mut iconset: Option<PathBuf> = None;
    let mut shot_theme = None;
    let mut shot_small = false;
    let mut shot_tall = false;
    let mut shot_empty = false;
    let mut sample = lens::Sample::Words;
    let mut shot_section = None;
    let mut spectrum = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--screenshot" {
            screenshot = args.next().map(PathBuf::from);
        } else if let Some(rest) = arg.strip_prefix("--screenshot=") {
            screenshot = Some(PathBuf::from(rest));
        } else if arg == "--screenshot-theme=light" {
            shot_theme = Some(egui::Theme::Light);
        } else if arg == "--screenshot-theme=dark" {
            shot_theme = Some(egui::Theme::Dark);
        } else if arg == "--screenshot-small" {
            shot_small = true;
        } else if arg == "--screenshot-tall" {
            shot_tall = true;
        } else if arg == "--screenshot-empty" {
            shot_empty = true;
        } else if arg == "--screenshot-link" {
            sample = lens::Sample::Link;
        } else if arg == "--screenshot-email" {
            sample = lens::Sample::Email;
        } else if arg == "--preview-reduce-motion" {
            #[cfg(feature = "preview-b")]
            mac::enable_preview_reduced_motion();
        } else if arg == "--screenshot-spectrum" {
            spectrum = true;
            shot_section = Some(prefs::Section::Appearance);
        } else if arg == "--screenshot-settings" {
            shot_section = Some(prefs::Section::Appearance);
        } else if let Some(rest) = arg.strip_prefix("--screenshot-section=") {
            shot_section = match rest {
                "actions" => Some(prefs::Section::Actions),
                "extensions" => Some(prefs::Section::Extensions),
                "trigger" => Some(prefs::Section::Trigger),
                "appearance" => Some(prefs::Section::Appearance),
                "software" => Some(prefs::Section::Software),
                _ => None,
            };
        } else if arg == "--export-iconset" {
            iconset = args.next().map(PathBuf::from);
        } else if let Some(rest) = arg.strip_prefix("--export-iconset=") {
            iconset = Some(PathBuf::from(rest));
        }
    }

    // Packaging helper: write the app icon at the sizes `iconutil` expects.
    if let Some(dir) = iconset {
        if let Err(err) = export_iconset(&dir) {
            eprintln!("popbar: could not write the icon set: {err}");
            std::process::exit(1);
        }
        return Ok(());
    }

    let icon = egui::IconData {
        rgba: icons::app_icon_rgba(128),
        width: 128,
        height: 128,
    };

    let screenshot = screenshot.map(|path| app::Screenshot {
        path,
        select_text: !shot_empty,
        sample,
        section: shot_section,
        spectrum,
    });
    let capturing = screenshot.is_some();
    if !capturing && !PREVIEW_BUILD {
        if mac::activate_existing_instance() {
            return Ok(());
        }
        login::migrate_legacy_agent();
    }
    // The title bar is part of the content view, so its strip is added to each height.
    let normal_size = [560.0, 432.0 + app::TITLE_BAR];
    let min_size = [480.0, 310.0 + app::TITLE_BAR];
    let viewport = egui::ViewportBuilder::default()
        .with_title(APP_TITLE)
        .with_inner_size(if capturing && shot_small {
            min_size
        } else if capturing && shot_tall {
            [560.0, 900.0]
        } else {
            normal_size
        })
        .with_min_inner_size(min_size)
        .with_transparent(true)
        .with_fullsize_content_view(true)
        .with_titlebar_shown(false)
        .with_title_shown(false)
        .with_icon(Arc::new(icon));

    let mut options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let settings = if capturing {
        model::Settings::fresh()
    } else {
        model::Settings::load()
    };
    let start_in_menu_bar = settings.menu_bar_only && !capturing;
    // Set the activation policy before the first window is created so the Dock
    // icon doesn't briefly appear during a menu-bar-only launch.
    options.event_loop_builder = Some(Box::new(move |builder| {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS as _};
        builder.with_activate_ignoring_other_apps(false);
        if start_in_menu_bar {
            builder.with_activation_policy(ActivationPolicy::Accessory);
        }
    }));

    eframe::run_native(
        APP_TITLE,
        options,
        Box::new(move |cc| {
            if capturing {
                if let Some(theme) = shot_theme {
                    cc.egui_ctx.set_theme(theme);
                }
            }
            Ok(Box::new(app::PopBarApp::new(cc, settings, screenshot)))
        }),
    )
}

/// Write the drawn app icon as the ten PNGs an `.iconset` folder holds, so
/// `iconutil` can turn it into the bundle's `AppIcon.icns`.
fn export_iconset(dir: &std::path::Path) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};

    const NAMES: [(&str, usize); 10] = [
        ("icon_16x16.png", 16),
        ("icon_16x16@2x.png", 32),
        ("icon_32x32.png", 32),
        ("icon_32x32@2x.png", 64),
        ("icon_128x128.png", 128),
        ("icon_128x128@2x.png", 256),
        ("icon_256x256.png", 256),
        ("icon_256x256@2x.png", 512),
        ("icon_512x512.png", 512),
        ("icon_512x512@2x.png", 1024),
    ];
    std::fs::create_dir_all(dir)?;
    for (name, size) in NAMES {
        let rgba = icons::app_icon_rgba(size);
        let side = size as u32;
        let image = image::RgbaImage::from_raw(side, side, rgba).ok_or_else(|| {
            Error::new(ErrorKind::InvalidData, "icon pixels don't match their size")
        })?;
        image
            .save(dir.join(name))
            .map_err(|err| Error::new(ErrorKind::InvalidData, err))?;
    }
    Ok(())
}
