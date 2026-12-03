use crate::icons::{paint_glyph, Glyph};
use crate::model::{ColorMode, PopupConfig, Settings};
use crate::theme::{fade, mix};
use egui::{
    Align2, Color32, Context, CornerRadius, CursorIcon, FontId, Id, Painter, Pos2, Rect, Role,
    Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
};

#[derive(Clone, Debug)]
pub struct BarItem {
    pub title: String,
    pub glyph: Glyph,
    pub enabled: bool,
    pub shortcut: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct BarResponse {
    pub clicked: Option<usize>,
}

#[derive(Clone, Copy, Debug)]
pub struct BarColors {
    pub fill: Color32,
    pub stroke: Color32,
    pub fg: Color32,
    pub accent: Color32,
    pub hover_fg: Color32,
}

pub fn colors(settings: &Settings, system_dark: bool) -> BarColors {
    let rgb = |rgba: [u8; 4]| Color32::from_rgb(rgba[0], rgba[1], rgba[2]);
    let dark = match settings.color_mode {
        ColorMode::Auto => system_dark,
        ColorMode::AutoInverse => !system_dark,
        ColorMode::Light | ColorMode::Custom => false,
        ColorMode::Dark => true,
    };
    let (base, fg, accent, hover_fg) = match settings.color_mode {
        ColorMode::Custom => {
            let accent = rgb(settings.custom_accent);
            let hover_fg = if luminance(accent) > 0.179 {
                Color32::BLACK
            } else {
                Color32::WHITE
            };
            (
                rgb(settings.custom_bg),
                rgb(settings.custom_fg),
                accent,
                hover_fg,
            )
        }
        _ if dark => (
            Color32::from_rgb(45, 46, 51),
            Color32::from_rgb(243, 244, 247),
            Color32::from_rgb(63, 71, 86),
            Color32::from_rgb(227, 237, 255),
        ),
        _ => (
            Color32::from_rgb(252, 252, 253),
            Color32::from_rgb(39, 40, 43),
            Color32::from_rgb(225, 235, 250),
            Color32::from_rgb(28, 73, 135),
        ),
    };
    BarColors {
        fill: fade(base, settings.popup_opacity.clamp(0.35, 1.0)),
        stroke: if luminance(base) < 0.18 {
            Color32::from_white_alpha(46)
        } else {
            Color32::from_black_alpha(34)
        },
        fg,
        accent,
        hover_fg,
    }
}

fn luminance(color: Color32) -> f32 {
    let linear = |byte| {
        let x = f32::from(byte) / 255.0;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.r()) + 0.7152 * linear(color.g()) + 0.0722 * linear(color.b())
}

/// Both surfaces use a fixed square icon slot and the same padding. If even
/// icon-only controls do not fit, compress their hit areas without reordering.
pub struct RowLayout {
    pub widths: Vec<f32>,
    pub size: Vec2,
    pub labels: bool,
}

impl RowLayout {
    pub fn new(
        cfg: &PopupConfig,
        count: usize,
        labels: bool,
        max_width: f32,
        measure_label: impl FnMut(usize) -> f32,
    ) -> Self {
        let icon_width = cfg.icon_side + 2.0 * cfg.padding;
        let mut widths = if labels {
            (0..count)
                .map(measure_label)
                .map(|label| icon_width + cfg.label_gap + label.ceil().min(200.0) + 2.0)
                .collect()
        } else {
            vec![icon_width; count]
        };
        let mut width = widths.iter().sum::<f32>();
        let labels = labels && width <= max_width;
        if !labels {
            widths.fill(icon_width);
            width = icon_width * count as f32;
        }
        if width > max_width {
            let scale = max_width / width;
            for item in &mut widths {
                *item *= scale;
            }
        }
        Self {
            widths,
            size: Vec2::new(width.min(max_width), cfg.button_height),
            labels,
        }
    }

    fn for_preview(
        ctx: &Context,
        cfg: &PopupConfig,
        items: &[BarItem],
        labels: bool,
        max_width: f32,
    ) -> Self {
        Self::new(cfg, items.len(), labels, max_width, |index| {
            ctx.fonts_mut(|fonts| {
                fonts
                    .layout_no_wrap(
                        items[index].title.clone(),
                        FontId::proportional(cfg.font_size),
                        Color32::WHITE,
                    )
                    .size()
                    .x
            })
        })
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_contents(
    painter: &Painter,
    bar_rect: Rect,
    cfg: &PopupConfig,
    items: &[BarItem],
    colors: &BarColors,
    layout: &RowLayout,
    alpha: f32,
    hover_index: Option<usize>,
) {
    let radius = CornerRadius::same(cfg.corner_radius.round() as u8);
    let shadow = egui::epaint::Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha((68.0 * alpha) as u8),
    };
    painter.add(shadow.as_shape(bar_rect, radius));
    painter.rect_filled(bar_rect, radius, fade(colors.fill, alpha));
    painter.rect_stroke(
        bar_rect,
        radius,
        Stroke::new(0.65, fade(colors.stroke, alpha)),
        StrokeKind::Inside,
    );

    let mut left = bar_rect.left();
    for (index, (item, &width)) in items.iter().zip(&layout.widths).enumerate() {
        let button = Rect::from_min_size(
            Pos2::new(left, bar_rect.top()),
            Vec2::new(width, bar_rect.height()),
        );
        left += width;
        let hovered = hover_index == Some(index) && item.enabled;
        let hover = if crate::mac::reduce_motion() {
            if hovered {
                1.0
            } else {
                0.0
            }
        } else {
            painter.ctx().animate_bool_with_time_and_easing(
                painter.layer_id().id.with(("popbar-hover", index)),
                hovered,
                0.105,
                egui::emath::easing::cubic_out,
            )
        };
        if hover > 0.01 {
            // The highlight blooms out from the centre while the icon lifts,
            // so hovering feels like the Dock rather than a static tint.
            let base = button.shrink2(Vec2::new(2.0_f32.min(width / 4.0), 3.0));
            let pill = Rect::from_center_size(base.center(), base.size() * (0.92 + 0.08 * hover));
            painter.rect_filled(
                pill,
                CornerRadius::same((cfg.corner_radius - 3.0).round().max(2.0) as u8),
                fade(colors.accent, alpha * hover),
            );
        }

        let ink = fade(
            mix(colors.fg, colors.hover_fg, hover),
            alpha * if item.enabled { 1.0 } else { 0.4 },
        );
        let side = cfg.icon_side.min((width - 4.0).max(0.0));
        if side == 0.0 {
            continue;
        }
        let label = layout.labels.then(|| {
            let mut job = egui::text::LayoutJob::simple_singleline(
                item.title.clone(),
                FontId::proportional(cfg.font_size),
                ink,
            );
            job.wrap.max_width = (width - side - cfg.label_gap - 2.0 * cfg.padding).max(0.0);
            job.wrap.max_rows = 1;
            painter.layout_job(job)
        });
        let gap = if label.is_some() { cfg.label_gap } else { 0.0 };
        let origin =
            button.center().x - (side + gap + label.as_ref().map_or(0.0, |g| g.size().x)) / 2.0;
        let icon = Rect::from_center_size(
            Pos2::new(origin + side / 2.0, button.center().y - hover * 0.8),
            Vec2::splat(side * (1.0 + 0.05 * hover)),
        );
        paint_glyph(painter, icon, item.glyph, ink);
        if let Some(galley) = label {
            let anchor = Pos2::new(icon.right() + gap, button.center().y);
            painter.galley(
                Align2::LEFT_CENTER.anchor_size(anchor, galley.size()).min,
                galley,
                ink,
            );
        }
    }
}

pub const DEMO_TRACK_HEIGHT: f32 = 58.0;

fn demo_row_rect(track: Rect, anchor_x: f32, size: Vec2) -> Rect {
    let left =
        (anchor_x - size.x / 2.0).clamp(track.left(), (track.right() - size.x).max(track.left()));
    Rect::from_min_size(Pos2::new(left, track.center().y - size.y / 2.0), size)
}

/// Draw inside the reserved track. Inactive controls are never registered as
/// interactive widgets, even if their last frame is still fading out.
#[allow(clippy::too_many_arguments)]
pub fn show_demo(
    ui: &mut Ui,
    track: Rect,
    anchor_x: f32,
    settings: &Settings,
    items: &[BarItem],
    system_dark: bool,
    alpha: f32,
    interactive: bool,
    id: Id,
) -> BarResponse {
    if items.is_empty() || track.width() <= 8.0 || !ui.clip_rect().intersects(track) {
        return BarResponse::default();
    }
    let mut cfg = PopupConfig::update(settings.popup_size);
    // The practice toolbar has room for larger targets than the pointer panel.
    cfg.button_height += 12.0;
    cfg.corner_radius = 12.0;
    let layout = RowLayout::for_preview(ui.ctx(), &cfg, items, true, track.width() - 8.0);
    let rect = demo_row_rect(track.shrink2(Vec2::new(4.0, 0.0)), anchor_x, layout.size);
    let (fill, fg, accent, stroke) = if system_dark {
        (
            Color32::from_rgb(229, 236, 246),
            Color32::from_rgb(24, 35, 51),
            Color32::from_rgb(203, 219, 238),
            Color32::from_black_alpha(32),
        )
    } else {
        (
            Color32::from_rgb(36, 46, 61),
            Color32::from_rgb(244, 247, 251),
            Color32::from_rgb(70, 84, 103),
            Color32::from_white_alpha(26),
        )
    };
    let colors = BarColors {
        fill,
        stroke,
        fg,
        accent,
        hover_fg: fg,
    };
    let painter = ui.painter().with_clip_rect(track);
    let mut hover_index = None;
    let mut focused = None;
    let mut clicked = None;
    let mut x = rect.left();
    if interactive {
        for (index, (item, &width)) in items.iter().zip(&layout.widths).enumerate() {
            let button =
                Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(width, rect.height()));
            x += width;
            if !ui.is_rect_visible(button) {
                continue;
            }
            let sense = if item.enabled {
                Sense::click()
            } else {
                Sense::hover()
            };
            let resp = ui.interact(button, id.with(index), sense);
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, item.enabled, &item.title));
            if resp.hovered() && item.enabled {
                hover_index = Some(index);
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if item.enabled && resp.has_focus() {
                focused = Some(button);
            }
            if item.enabled && resp.clicked() {
                clicked = Some(index);
            }
            if resp.hovered() {
                let mut tooltip = item.title.clone();
                if let Some(shortcut) = item.shortcut {
                    tooltip.push_str("  ");
                    tooltip.push_str(shortcut);
                }
                if !item.enabled {
                    tooltip.push_str("\n此操作暂时不可用");
                }
                resp.on_hover_text(tooltip);
            }
        }
    }
    paint_contents(
        &painter,
        rect,
        &cfg,
        items,
        &colors,
        &layout,
        alpha,
        hover_index,
    );
    if let Some(button) = focused {
        let ink = if system_dark {
            Color32::from_rgb(137, 184, 255)
        } else {
            Color32::from_rgb(25, 83, 165)
        };
        painter.rect_stroke(
            button.shrink(2.0),
            CornerRadius::same(6),
            Stroke::new(1.5, ink),
            StrokeKind::Inside,
        );
    }
    BarResponse { clicked }
}

/// Center the settings preview in its well without spilling outside it.
pub fn paint_preview(
    painter: &Painter,
    area: Rect,
    settings: &Settings,
    items: &[BarItem],
    system_dark: bool,
) {
    if items.is_empty() {
        return;
    }
    let mut cfg = PopupConfig::update(settings.popup_size);
    let cap = (area.width() - 16.0).max(4.0);
    if settings.show_labels {
        let natural = RowLayout::for_preview(painter.ctx(), &cfg, items, true, f32::INFINITY)
            .size
            .x;
        cfg = cfg.scaled((cap / natural).clamp(0.78, 1.0));
    }
    let layout = RowLayout::for_preview(painter.ctx(), &cfg, items, settings.show_labels, cap);
    let rect = Rect::from_center_size(area.center(), layout.size);
    paint_contents(
        painter,
        rect,
        &cfg,
        items,
        &colors(settings, system_dark),
        &layout,
        1.0,
        None,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_row_stays_in_track_at_minimum_width_and_both_positions() {
        let cfg = PopupConfig::update(1.0);
        let editor = Rect::from_min_size(Pos2::new(24.0, 120.0), Vec2::new(676.0, 96.0));
        for y in [editor.top() - DEMO_TRACK_HEIGHT, editor.bottom()] {
            let track = Rect::from_min_size(
                Pos2::new(editor.left(), y),
                Vec2::new(editor.width(), DEMO_TRACK_HEIGHT),
            );
            for count in [2, 36] {
                let layout = RowLayout::new(&cfg, count, true, track.width(), |_| 240.0);
                for anchor_x in [0.0, track.center().x, 760.0] {
                    let row = demo_row_rect(track, anchor_x, layout.size);
                    assert!(track.contains_rect(row));
                    assert!(!editor.intersects(row));
                    assert_eq!(layout.widths.len(), count);
                }
            }
        }
    }

    #[test]
    fn demo_controls_skip_disabled_buttons_and_accept_keyboard_activation() {
        let ctx = Context::default();
        let id = Id::unique("keyboard-test-toolbar");
        let items = [false, true, true].map(|enabled| BarItem {
            title: "Copy".to_owned(),
            glyph: Glyph::Spelling,
            enabled,
            shortcut: None,
        });
        let run = |key: Option<egui::Key>, interactive| {
            let mut clicked = None;
            let events = key
                .into_iter()
                .map(|key| egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                })
                .collect();
            let mut frame = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    let track = Rect::from_min_size(Pos2::new(16.0, 16.0), Vec2::new(400.0, 58.0));
                    clicked = show_demo(
                        ui,
                        track,
                        track.center().x,
                        &Settings::default(),
                        &items,
                        true,
                        1.0,
                        interactive,
                        id,
                    )
                    .clicked;
                },
            );
            frame.textures_delta.clear();
            clicked
        };
        assert_eq!(run(None, true), None);
        assert_eq!(run(Some(egui::Key::Tab), true), None);
        assert!(ctx.memory(|mem| mem.has_focus(id.with(1))));
        assert_eq!(run(Some(egui::Key::Enter), true), Some(1));
        assert_eq!(run(Some(egui::Key::Space), true), Some(1));
        assert_eq!(run(Some(egui::Key::Enter), false), None);
    }

    #[test]
    fn row_preserves_order_and_fits_narrow_displays() {
        let cfg = PopupConfig::update(0.4);
        let labelled = RowLayout::new(&cfg, 3, true, 800.0, |i| [12.0, 39.0, 19.0][i]);
        assert!(labelled.labels && labelled.widths[0] < labelled.widths[2]);
        assert!(labelled.widths[2] < labelled.widths[1]);
        let narrow = RowLayout::new(&cfg, 3, true, 70.0, |_| 100.0);
        assert!(!narrow.labels);
        assert_eq!(narrow.widths.len(), 3);
        assert!((narrow.widths.iter().sum::<f32>() - narrow.size.x).abs() < 0.01);
    }
}
