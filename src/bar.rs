use crate::icons::{paint_glyph, Glyph};
use crate::model::{ColorMode, PopupConfig, Settings};
use crate::theme::{fade, mix};
use egui::{
    Align2, Color32, Context, CornerRadius, CursorIcon, FontId, Id, Order, Painter, Pos2, Rect,
    Sense, Stroke, StrokeKind, Vec2,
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
    pub hovered: bool,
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

/// Draw the demo bar. Its fading-out buttons stop accepting clicks immediately.
#[allow(clippy::too_many_arguments)]
pub fn show(
    ctx: &Context,
    anchor: Pos2,
    settings: &Settings,
    items: &[BarItem],
    system_dark: bool,
    alpha: f32,
    scale: f32,
    interactive: bool,
) -> BarResponse {
    if items.is_empty() {
        return BarResponse::default();
    }
    let cfg = PopupConfig::update(settings.popup_size).scaled(scale.clamp(0.5, 1.1));
    let screen = ctx.viewport_rect().shrink(6.0);
    let layout = RowLayout::for_preview(ctx, &cfg, items, settings.show_labels, screen.width());
    let size = layout.size;
    let above = anchor.y - cfg.pointer_distance - size.y;
    let below = anchor.y + cfg.pointer_distance;
    let mut top = if settings.popup_under { below } else { above };
    if top < screen.top() {
        top = below;
    }
    if top + size.y > screen.bottom() {
        top = above;
    }
    top = top.clamp(screen.top(), (screen.bottom() - size.y).max(screen.top()));
    let left = (anchor.x - size.x / 2.0)
        .clamp(screen.left(), (screen.right() - size.x).max(screen.left()));
    let colors = colors(settings, system_dark);
    egui::Area::new(Id::unique("popbar-popup"))
        .order(Order::Foreground)
        .fixed_pos(Pos2::new(left, top))
        .interactable(interactive)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let hovered = interactive
                && ui
                    .ctx()
                    .pointer_hover_pos()
                    .is_some_and(|p| rect.contains(p));
            let mut hover_index = None;
            let mut clicked = None;
            let mut x = rect.left();
            for (index, (item, &width)) in items.iter().zip(&layout.widths).enumerate() {
                if !interactive {
                    break;
                }
                let button =
                    Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(width, size.y));
                let resp = ui.interact(
                    button,
                    ui.scope_id().with(("popbar-btn", index)),
                    Sense::click(),
                );
                if resp.hovered() {
                    if item.enabled {
                        hover_index = Some(index);
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    let mut tooltip = item.title.clone();
                    if let Some(shortcut) = item.shortcut {
                        tooltip.push_str("  ");
                        tooltip.push_str(shortcut);
                    }
                    if !item.enabled {
                        tooltip.push_str("\n此操作暂时不可用");
                    }
                    resp.clone().on_hover_text(tooltip);
                }
                if resp.clicked() && item.enabled {
                    clicked = Some(index);
                }
                x += width;
            }
            paint_contents(
                ui.painter(),
                rect,
                &cfg,
                items,
                &colors,
                &layout,
                alpha,
                hover_index,
            );
            BarResponse { clicked, hovered }
        })
        .inner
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
