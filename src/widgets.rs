use crate::icons::{paint_glyph, Glyph};
use crate::theme::{fade, mix, Palette};
use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Layout, Margin, Response, RichText,
    Sense, Stroke, StrokeKind, Ui, Vec2,
};

#[derive(Clone, Copy)]
struct SegmentMotion {
    from: f32,
    target: f32,
    started: f64,
}

fn segment_position(motion: &SegmentMotion, now: f64) -> f32 {
    let t = (((now - motion.started) / 0.26) as f32).clamp(0.0, 1.0);
    if t >= 1.0 {
        motion.target
    } else {
        motion.from + (motion.target - motion.from) * crate::anim::spring_out(t)
    }
}

pub fn switch(ui: &mut Ui, on: &mut bool, pal: &Palette) -> Response {
    let desired = Vec2::new(40.0, 24.0);
    let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let t = ui.ctx().animate_bool_with_time_and_easing(
        resp.id,
        *on,
        0.22,
        egui::emath::easing::cubic_out,
    );
    let hover = ui.ctx().animate_bool_with_time_and_easing(
        resp.id.with("hover"),
        resp.hovered(),
        0.12,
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
    let radius = CornerRadius::same(12);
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
    let x = egui::lerp((rect.left() + 12.0)..=(rect.right() - 12.0), t);
    let center = egui::pos2(x, rect.center().y);
    // The knob stretches slightly while travelling, then rounds back.
    let stretch = if crate::mac::reduce_motion() {
        0.0
    } else {
        (t * std::f32::consts::PI).sin() * 2.2
    };
    let knob =
        egui::Rect::from_center_size(center, Vec2::new(19.0 + stretch, 19.0 - stretch * 0.28));
    let radius = CornerRadius::same(9);
    ui.painter().rect_filled(
        knob.translate(Vec2::new(0.0, 0.75)),
        radius,
        Color32::from_black_alpha(48),
    );
    ui.painter()
        .rect_filled(knob, radius, Color32::from_rgb(255, 255, 255));
    resp
}

pub fn slider(
    ui: &mut Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    pal: &Palette,
) -> Response {
    let desired = Vec2::new(ui.available_width(), 22.0);
    let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::click_and_drag());
    if resp.dragged() || resp.clicked() {
        if let Some(pos) = ui.ctx().pointer_interact_pos() {
            let t = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            *value = *range.start() + t * (*range.end() - *range.start());
            resp.mark_changed();
        }
    }
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let t = ((*value - *range.start()) / (*range.end() - *range.start())).clamp(0.0, 1.0);
    let track = egui::Rect::from_center_size(rect.center(), Vec2::new(rect.width() - 4.0, 4.0));
    let painter = ui.painter();
    painter.rect_filled(track, CornerRadius::same(2), pal.control_bg);
    let filled = egui::Rect::from_min_max(
        track.left_top(),
        egui::pos2(track.left() + track.width() * t, track.bottom()),
    );
    painter.rect_filled(filled, CornerRadius::same(2), pal.accent);
    let center = egui::pos2(rect.left() + t * rect.width(), rect.center().y);
    let grow = ui.ctx().animate_bool_with_time_and_easing(
        resp.id,
        resp.hovered() || resp.dragged(),
        0.12,
        egui::emath::easing::cubic_out,
    );
    let radius = 8.0 + grow * 1.0;
    painter.circle_filled(
        center + Vec2::new(0.0, 0.5),
        radius + 0.5,
        Color32::from_black_alpha(40),
    );
    painter.circle_filled(center, radius, Color32::from_rgb(255, 255, 255));
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(0.6, Color32::from_black_alpha(30)),
    );
    resp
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

    // The selection pill travels on a short spring, so it arrives with a
    // little overshoot and the labels it passes light up on the way.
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
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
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
            FontId::proportional(12.5),
            color,
        );
    }
    changed
}

pub fn group<R>(ui: &mut Ui, title: &str, pal: &Palette, add: impl FnOnce(&mut Ui) -> R) -> R {
    // Align the section title with the group's content column, not its edge.
    let (title_rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 15.0), Sense::hover());
    ui.painter().text(
        egui::pos2(title_rect.left() + 14.0, title_rect.center().y),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(11.5),
        pal.weak,
    );
    ui.add_space(5.0);
    let inner = egui::Frame::new()
        .fill(pal.group_bg)
        .stroke(Stroke::new(0.6, pal.group_stroke))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        });
    ui.add_space(14.0);
    inner.inner
}

pub fn setting_row(
    ui: &mut Ui,
    title: &str,
    subtitle: Option<&str>,
    pal: &Palette,
    control: impl FnOnce(&mut Ui),
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new(title).size(13.0).color(pal.text));
            if let Some(sub) = subtitle {
                ui.add_space(1.0);
                ui.label(RichText::new(sub).size(10.8).color(pal.weak));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            control(ui);
        });
    });
}

pub fn button(ui: &mut Ui, text: &str, primary: bool, pal: &Palette) -> Response {
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_owned(), FontId::proportional(12.5), Color32::WHITE);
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
        0.12,
        egui::emath::easing::cubic_out,
    );
    // Pressing nudges the cap in, the way a physical key travels.
    let press = if crate::mac::reduce_motion() {
        f32::from(resp.is_pointer_button_down_on())
    } else {
        ui.ctx().animate_bool_with_time_and_easing(
            resp.id.with("press"),
            resp.is_pointer_button_down_on(),
            0.07,
            egui::emath::easing::cubic_out,
        )
    };
    let body = rect
        .shrink(press * 0.5)
        .translate(Vec2::new(0.0, press * 0.4));
    let (base, label) = if primary {
        (pal.accent, Color32::WHITE)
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
    ui.painter().text(
        body.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(12.5),
        label,
    );
    resp
}

pub fn icon_button(ui: &mut Ui, glyph: Glyph, tooltip: &str, pal: &Palette) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(34.0, 28.0), Sense::click());
    let hover = ui.ctx().animate_bool_with_time_and_easing(
        resp.id,
        resp.hovered(),
        0.12,
        egui::emath::easing::cubic_out,
    );
    if hover > 0.01 {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(7), fade(pal.hover_bg, hover));
    }
    let icon_rect = egui::Rect::from_center_size(rect.center(), Vec2::splat(16.0));
    paint_glyph(
        ui.painter(),
        icon_rect,
        glyph,
        mix(pal.text, pal.accent, hover),
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp.on_hover_text(tooltip)
}
