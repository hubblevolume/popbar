use crate::anim::{self, SpringConfig};
use crate::theme::{mix, Palette};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};

pub fn switch(ui: &mut Ui, on: &mut bool, name: &str, pal: &Palette) -> Response {
    let (hit, mut resp) = ui.allocate_exact_size(Vec2::new(34.0, 24.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let instant = crate::mac::reduce_motion();
    let t = anim::spring_value(
        ui.ctx(),
        resp.id.with("pill-knob"),
        f32::from(*on),
        SpringConfig::SNAPPY,
        instant,
    )
    .clamp(0.0, 1.0);

    // Keep the clickable target 24 pt tall and right-aligned, painting a 32x18 pt macOS pill.
    let track = Rect::from_min_size(
        egui::pos2(hit.max.x - 32.0, hit.center().y - 9.0),
        Vec2::new(32.0, 18.0),
    );
    let radius = CornerRadius::same(9);
    let hover = resp.hovered() || resp.is_pointer_button_down_on();
    let pressed = resp.is_pointer_button_down_on();

    let off_fill = if pal.dark {
        Color32::from_rgb(56, 66, 61)
    } else {
        Color32::from_rgb(212, 218, 210)
    };
    let track_fill = mix(off_fill, pal.accent, t);
    let track_fill = if hover {
        mix(
            track_fill,
            if pal.dark { Color32::WHITE } else { pal.text },
            if pressed { 0.08 } else { 0.05 },
        )
    } else {
        track_fill
    };
    ui.painter().rect_filled(track, radius, track_fill);
    if t < 0.99 || hover {
        let stroke_color = if hover && !*on {
            mix(pal.control_stroke, pal.accent, 0.55)
        } else {
            mix(pal.control_stroke, pal.accent, t * 0.65)
        };
        ui.painter().rect_stroke(
            track,
            radius,
            Stroke::new(0.65, stroke_color),
            StrokeKind::Inside,
        );
    }

    // Subtle stretch while the knob is mid-travel, zero stretch at either rest pose.
    let mid_motion = (1.0 - (2.0 * t - 1.0).abs()).max(0.0);
    let knob_h = if pressed { 13.0 } else { 14.0 };
    let knob_w = knob_h + 2.2 * mid_motion;
    let travel = (track.width() - 4.0 - knob_w).max(0.0);
    let knob_left = track.left() + 2.0 + travel * t;
    let knob = Rect::from_min_size(
        Pos2::new(knob_left, track.center().y - knob_h * 0.5),
        Vec2::new(knob_w, knob_h),
    );
    let knob_radius = CornerRadius::same(7);
    ui.painter().rect_filled(
        knob.translate(Vec2::new(0.0, 0.75)),
        knob_radius,
        Color32::from_black_alpha(if pal.dark { 72 } else { 34 }),
    );
    ui.painter().rect_filled(knob, knob_radius, Color32::WHITE);

    if resp.has_focus() {
        ui.painter().rect_stroke(
            track.expand(2.5),
            CornerRadius::same(11),
            Stroke::new(1.5, pal.accent),
            StrokeKind::Inside,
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
    let key = ui.scope_id().with((&id_salt, "segment-spring"));
    let position = anim::spring_value(
        ui.ctx(),
        key,
        target,
        SpringConfig::SNAPPY,
        crate::mac::reduce_motion(),
    );

    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(8), pal.control_bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(0.5, pal.control_stroke),
        StrokeKind::Inside,
    );
    let clamped_pos = position.clamp(-0.08, (options.len().saturating_sub(1)) as f32 + 0.08);
    let pill_x = (rect.left() + clamped_pos * seg_width + 2.0).clamp(
        rect.left() + 1.5,
        (rect.right() - seg_width + 2.5).max(rect.left() + 1.5),
    );
    let pill = Rect::from_min_size(
        egui::pos2(pill_x, rect.top() + 2.0),
        Vec2::new((seg_width - 4.0).max(2.0), rect.height() - 4.0),
    );
    painter.rect_filled(
        pill.translate(Vec2::new(0.0, 0.75)),
        CornerRadius::same(6),
        Color32::from_black_alpha(if pal.dark { 58 } else { 18 }),
    );
    let fill = if pal.dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 36)
    } else {
        Color32::WHITE
    };
    painter.rect_filled(pill, CornerRadius::same(6), fill);
    painter.rect_stroke(
        pill,
        CornerRadius::same(6),
        Stroke::new(
            0.5,
            if pal.dark {
                Color32::from_rgba_unmultiplied(255, 255, 255, 28)
            } else {
                Color32::from_black_alpha(22)
            },
        ),
        StrokeKind::Inside,
    );

    let mut changed = false;
    for (index, label) in options.iter().enumerate() {
        let seg = Rect::from_min_size(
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
    let size = Vec2::new(galley.size().x + 24.0, 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let instant = crate::mac::reduce_motion();
    let hover = anim::spring_value(
        ui.ctx(),
        resp.id.with("btn-hover"),
        f32::from(resp.hovered()),
        SpringConfig::SNAPPY,
        instant,
    )
    .clamp(0.0, 1.0);
    let press = anim::spring_value(
        ui.ctx(),
        resp.id.with("btn-press"),
        f32::from(resp.is_pointer_button_down_on()),
        SpringConfig::SNAPPY,
        instant,
    )
    .clamp(0.0, 1.0);
    let body = if instant {
        rect
    } else {
        rect.shrink(0.55 * press)
    };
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
        mix(base, Color32::from_rgb(255, 255, 255), hover * 0.14)
    } else {
        mix(base, pal.text, hover * 0.08)
    };
    fill = mix(fill, Color32::BLACK, press * 0.07);
    ui.painter().rect_filled(body, CornerRadius::same(7), fill);
    if primary {
        ui.painter().hline(
            (body.left() + 6.0)..=(body.right() - 6.0),
            body.top() + 0.75,
            Stroke::new(
                0.75,
                Color32::from_white_alpha(if pal.dark { 64 } else { 88 }),
            ),
        );
    } else {
        ui.painter().rect_stroke(
            body,
            CornerRadius::same(7),
            Stroke::new(0.6, pal.control_stroke),
            StrokeKind::Inside,
        );
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, PointerButton, Rect, Shape};

    #[test]
    fn checkbox_paints_immediately_and_supports_keyboard_and_hit_padding() {
        let ctx = egui::Context::default();
        let mut on = false;
        let mut time = 0.0;
        let mut run = |events: Vec<Event>, enabled| {
            time += 1.0 / 60.0;
            let mut hit = Rect::NOTHING;
            let mut changed = false;
            let mut focused = false;
            let mut frame = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let resp = ui
                        .add_enabled_ui(enabled, |ui| {
                            switch(ui, &mut on, "测试", &crate::theme::main_palette(&ctx))
                        })
                        .inner;
                    hit = resp.interact_rect;
                    changed = resp.changed();
                    focused = resp.has_focus();
                },
            );
            frame.textures_delta.clear();
            let track = Rect::from_min_size(
                egui::pos2(hit.max.x - 32.0, hit.center().y - 9.0),
                Vec2::new(32.0, 18.0),
            );
            assert_eq!(hit.size(), Vec2::new(34.0, 24.0));
            assert!(frame
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, Shape::Rect(r) if r.rect == track)));
            if focused {
                assert!(frame
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape, Shape::Rect(r) if r.rect == track.expand(2.5) && r.stroke.width >= 1.5)));
            }
            if changed {
                assert!(frame
                    .platform_output
                    .events
                    .iter()
                    .map(|e| e.widget_info())
                    .any(|w| w.role == egui::Role::CheckBox
                        && w.enabled
                        && w.selected == Some(on)
                        && w.label.as_deref() == Some("测试")));
            }
            (hit, changed, focused, on)
        };
        let key = |key| {
            vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]
        };
        let (hit, _, _, _) = run(vec![], true);
        assert_eq!(run(key(Key::Tab), true), (hit, false, true, false));
        assert_eq!(run(key(Key::Space), true), (hit, true, true, true));
        assert_eq!(run(key(Key::Enter), true), (hit, true, true, false));
        let pos = hit.left_center() + Vec2::new(0.5, 0.0); // inside hit padding, outside visual track
        let click = |pressed| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        assert!(!run(click(true), true).1);
        assert!(run(click(false), true).1);
        run(vec![], false);
        assert!(!run(click(true), false).1);
        assert!(run(click(false), false).3);
        assert!(!run(key(Key::Space), false).1);
    }
}
