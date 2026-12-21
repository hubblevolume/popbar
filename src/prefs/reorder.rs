//! Drop geometry uses the actual laid-out rows. Only the release commits a move.
use crate::{
    anim::{self, SpringConfig},
    icons::{paint_glyph, Glyph},
    model::ActionId,
    theme::{fade, Palette},
};
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, Id, Pos2, Rect, Stroke, StrokeKind, Ui,
    Vec2,
};

/// A slot is the gap before the first row whose midpoint is below the pointer.
/// The trailing switches, sticky header, and other sections are not drop targets.
fn target(rows: &[Rect], viewport: Rect, p: Pos2) -> Option<usize> {
    let bounds = rows.first()?.union(*rows.last()?).expand2(vec2(0.0, 3.0));
    bounds
        .intersect(viewport)
        .contains(p)
        .then(|| rows.partition_point(|r| r.center().y <= p.y))
}

/// Signed motion of the *content*, bounded by the list (not the whole settings page).
fn edge_scroll(rows: &[Rect], viewport: Rect, y: f32, dt: f32) -> f32 {
    let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
        return 0.0;
    };
    let band = (viewport.height() * 0.25).min(32.0);
    if band <= 1.0 {
        return 0.0;
    }
    let speed = |d: f32| (1.0 - d / band).clamp(0.0, 1.0) * 410.0 * dt.clamp(0.0, 1.0 / 24.0);
    let above = (viewport.top() - first.top()).max(0.0);
    let below = (last.bottom() - viewport.bottom()).max(0.0);
    speed(y - viewport.top()).min(above) - speed(viewport.bottom() - y).min(below)
}

pub(super) fn grip(ui: &Ui, rect: Rect, color: egui::Color32) {
    let c = rect.left_center() + vec2(10.5, 0.0);
    for y in [-4.0, 0.0, 4.0] {
        for x in [-2.0, 2.0] {
            ui.painter().circle_filled(c + vec2(x, y), 1.15, color);
        }
    }
}

/// Returns the destination for this frame. Hovering never updates the settings vector.
pub(super) fn drag_frame(
    ui: &Ui,
    rows: &[Rect],
    id: ActionId,
    p: Pos2,
    held: bool,
    pal: &Palette,
) -> Option<usize> {
    let viewport = ui.clip_rect();
    let destination = target(rows, viewport, p);
    if !held {
        return destination;
    }
    let Some(slot) = destination else {
        ui.ctx().set_cursor_icon(CursorIcon::NotAllowed);
        return None;
    };
    ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    let first = rows[0];
    let target_y = if slot == 0 {
        first.top()
    } else if slot == rows.len() {
        rows[slot - 1].bottom()
    } else {
        (rows[slot - 1].bottom() + rows[slot].top()) / 2.0
    };
    // Spring-glide the insertion indicator smoothly between row gaps.
    let y = first.top()
        + anim::spring_value(
            ui.ctx(),
            Id::unique("reorder-insert-y"),
            target_y - first.top(),
            SpringConfig::SNAPPY,
            crate::mac::reduce_motion(),
        );
    let ink = ui.painter();
    ink.hline(
        (first.left() + 4.0)..=(first.right() - 2.0),
        y,
        Stroke::new(4.5, fade(pal.accent, 0.20)),
    );
    ink.hline(
        (first.left() + 4.0)..=(first.right() - 2.0),
        y,
        Stroke::new(2.0, pal.accent),
    );
    ink.circle_filled(pos2(first.left() + 4.0, y), 3.0, pal.accent);

    // Floating Konva-style dragged chip with dual soft shadow and glyph preview.
    let galley = ink.layout_no_wrap(
        id.title().to_owned(),
        crate::theme::label_font(crate::theme::TEXT_LABEL),
        pal.on_accent,
    );
    let size = galley.size() + vec2(34.0, 8.0);
    let area = viewport.intersect(Rect::from_x_y_ranges(first.x_range(), viewport.y_range()));
    if area.width() >= size.x && area.height() >= size.y {
        let x = (p.x + 14.0).clamp(area.left(), area.right() - size.x);
        let chip_y = if p.y - size.y - 8.0 >= area.top() {
            p.y - size.y - 8.0
        } else {
            (p.y + 8.0).min(area.bottom() - size.y)
        };
        let tag = Rect::from_min_size(pos2(x, chip_y), size);
        for (spread, alpha) in [(3.0, 0.14), (1.0, 0.24)] {
            ink.rect_filled(
                tag.translate(vec2(0.0, 2.0)).expand(spread),
                CornerRadius::same((8.0 + spread) as u8),
                Color32::from_black_alpha((255.0 * alpha) as u8),
            );
        }
        ink.rect_filled(tag, CornerRadius::same(8), pal.accent);
        ink.rect_stroke(
            tag,
            CornerRadius::same(8),
            Stroke::new(0.6, Color32::from_white_alpha(64)),
            StrokeKind::Inside,
        );
        let glyph_rect =
            Rect::from_center_size(pos2(tag.left() + 13.0, tag.center().y), Vec2::splat(13.0));
        paint_glyph(ink, glyph_rect, Glyph::from(id), pal.on_accent);
        ink.galley(
            Align2::LEFT_CENTER
                .anchor_size(
                    pos2(glyph_rect.right() + 5.0, tag.center().y),
                    galley.size(),
                )
                .min,
            galley,
            pal.on_accent,
        );
    }
    let step = edge_scroll(rows, viewport, p.y, ui.input(|i| i.stable_dt));
    if step.abs() > 0.01 {
        ui.scroll_with_delta_animation(vec2(0.0, step), egui::style::ScrollAnimation::none());
        ui.ctx().request_repaint();
    }
    Some(slot)
}
