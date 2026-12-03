use crate::theme::{mix, Palette};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Response, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};

#[derive(Clone, Copy)]
struct SegmentMotion {
    from: f32,
    target: f32,
    started: f64,
}

fn segment_position(motion: &SegmentMotion, now: f64) -> f32 {
    let t = (((now - motion.started) / 0.16) as f32).clamp(0.0, 1.0);
    if t >= 1.0 {
        motion.target
    } else {
        motion.from + (motion.target - motion.from) * crate::anim::cubic_out(t)
    }
}

pub fn switch(ui: &mut Ui, on: &mut bool, name: &str, pal: &Palette) -> Response {
    let desired = Vec2::new(36.0, 24.0);
    let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let reduce = crate::mac::reduce_motion();
    let t = ui.ctx().animate_bool_with_time_and_easing(
        resp.id,
        *on,
        if reduce { 0.0 } else { 0.14 },
        egui::emath::easing::cubic_out,
    );
    let hover = ui.ctx().animate_bool_with_time_and_easing(
        resp.id.with("hover"),
        resp.hovered(),
        if crate::mac::reduce_motion() {
            0.0
        } else {
            0.10
        },
        egui::emath::easing::cubic_out,
    );
    // Both states are solid and clearly different, like the system switch:
    // a light gray capsule when off, the accent colour when on.
    let off = if pal.dark {
        Color32::from_rgb(88, 88, 94)
    } else {
        Color32::from_rgb(207, 207, 213)
    };
    let mut track = mix(off, pal.accent, t);
    let lift = hover * if pal.dark { 0.05 } else { 0.20 };
    track = mix(track, Color32::WHITE, lift);
    let rect = rect.shrink2(Vec2::new(1.0, 2.0));
    let radius = CornerRadius::same(10);
    ui.painter().rect_filled(rect, radius, track);
    ui.painter().rect_stroke(
        rect,
        radius,
        Stroke::new(
            0.6,
            if pal.dark {
                Color32::from_rgba_unmultiplied(255, 255, 255, 24)
            } else {
                Color32::from_rgba_unmultiplied(0, 0, 0, 18)
            },
        ),
        StrokeKind::Inside,
    );
    let x = egui::lerp((rect.left() + 10.0)..=(rect.right() - 10.0), t);
    let center = egui::pos2(x, rect.center().y);
    let knob = egui::Rect::from_center_size(center, Vec2::splat(16.0));
    let radius = CornerRadius::same(9);
    ui.painter().rect_filled(
        knob.translate(Vec2::new(0.0, 0.75)),
        radius,
        Color32::from_black_alpha(48),
    );
    ui.painter()
        .rect_filled(knob, radius, Color32::from_rgb(255, 255, 255));
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            12,
            Stroke::new(1.5, pal.accent),
            StrokeKind::Outside,
        );
    }
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *on, name)
    });
    resp.on_hover_text(format!("{}{}", if *on { "停用" } else { "启用" }, name))
}

pub fn segmented(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    selected: &mut usize,
    options: &[&str],
    pal: &Palette,
) -> bool {
    if options.is_empty() {
        return false;
    }
    let total_width = ui.available_width();
    let height = 26.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total_width, height), Sense::hover());
    let seg_width = rect.width() / options.len() as f32;
    let target = *selected as f32;

    // Only the selection pill travels; its target hit areas stay fixed.
    let key = ui.scope_id().with((&id_salt, "segment-position"));
    let now = ui.input(|i| i.time);
    let position = if crate::mac::reduce_motion() {
        target
    } else {
        let before = ui
            .data_mut(|data| data.get_temp::<SegmentMotion>(key))
            .unwrap_or(SegmentMotion {
                from: target,
                target,
                started: now - 1.0,
            });
        let motion = if (before.target - target).abs() > f32::EPSILON {
            SegmentMotion {
                from: segment_position(&before, now),
                target,
                started: now,
            }
        } else {
            before
        };
        ui.data_mut(|data| data.insert_temp(key, motion));
        let position = segment_position(&motion, now);
        if (position - target).abs() > 0.001 {
            ui.ctx().request_repaint();
        }
        position
    };

    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(7), pal.control_bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(7),
        Stroke::new(0.6, pal.control_stroke),
        StrokeKind::Inside,
    );
    let pill_x = rect.left() + position * seg_width + 2.0;
    let pill = egui::Rect::from_min_size(
        egui::pos2(pill_x, rect.top() + 2.0),
        Vec2::new(seg_width - 4.0, rect.height() - 4.0),
    );
    let fill = if pal.dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 42)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 235)
    };
    painter.rect_filled(pill, CornerRadius::same(6), fill);
    if !pal.dark {
        painter.rect_stroke(
            pill,
            CornerRadius::same(6),
            Stroke::new(0.6, Color32::from_black_alpha(26)),
            StrokeKind::Inside,
        );
    }

    let mut changed = false;
    for (index, label) in options.iter().enumerate() {
        let seg = egui::Rect::from_min_size(
            egui::pos2(rect.left() + index as f32 * seg_width, rect.top()),
            Vec2::new(seg_width, rect.height()),
        );
        let resp = ui.interact(
            seg,
            ui.scope_id().with((&id_salt, "segment", index)),
            Sense::click(),
        );
        resp.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::RadioButton,
                ui.is_enabled(),
                *selected == index,
                *label,
            )
        });
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.has_focus() {
            painter.rect_stroke(
                seg.shrink(2.0),
                CornerRadius::same(6),
                Stroke::new(1.25, pal.accent),
                StrokeKind::Inside,
            );
        }
        if resp.clicked() && *selected != index {
            *selected = index;
            changed = true;
        }
        // Text darkens as the pill approaches, so both move as one object.
        let weight = 1.0 - (position - index as f32).abs().clamp(0.0, 1.0);
        let color = mix(pal.weak, pal.text, weight);
        painter.text(
            seg.center(),
            Align2::CENTER_CENTER,
            *label,
            if *selected == index {
                crate::theme::label_font(12.5)
            } else {
                FontId::proportional(12.5)
            },
            color,
        );
    }
    changed
}

pub fn button(ui: &mut Ui, text: &str, primary: bool, pal: &Palette) -> Response {
    let font = crate::theme::label_font(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, Color32::WHITE);
    // 24 pt matches the switches and the shortcut caps, so a row of controls
    // shares one height and one centre line.
    let size = Vec2::new(galley.size().x + 24.0, 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let hover = ui.ctx().animate_bool_with_time_and_easing(
        resp.id,
        resp.hovered(),
        if crate::mac::reduce_motion() {
            0.0
        } else {
            0.10
        },
        egui::emath::easing::cubic_out,
    );
    let press = f32::from(resp.is_pointer_button_down_on());
    let body = rect;
    let (base, label) = if primary {
        (
            pal.accent,
            if pal.dark {
                pal.window_bg
            } else {
                Color32::WHITE
            },
        )
    } else {
        (pal.control_bg, pal.text)
    };
    let mut fill = if primary {
        mix(base, Color32::from_rgb(255, 255, 255), hover * 0.12)
    } else {
        mix(base, pal.text, hover * 0.08)
    };
    fill = mix(fill, Color32::BLACK, press * 0.06);
    ui.painter().rect_filled(body, CornerRadius::same(7), fill);
    ui.painter().rect_stroke(
        body,
        CornerRadius::same(7),
        Stroke::new(
            0.6,
            if primary {
                Color32::TRANSPARENT
            } else {
                pal.control_stroke
            },
        ),
        StrokeKind::Inside,
    );
    let origin = body.center() - galley.size() * 0.5;
    ui.painter()
        .galley_with_override_text_color(origin, galley, label);
    if resp.has_focus() {
        ui.painter()
            .rect_stroke(body, 7, Stroke::new(1.5, pal.accent), StrokeKind::Inside);
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text));
    resp
}
