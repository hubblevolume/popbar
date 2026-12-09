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
    let (hit, mut resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    // A binary choice reads immediately, including when Reduce Motion is on.
    // Only the mark is 16 pt; the surrounding padding is also clickable.
    // Keep the clickable 24 pt target, but let the mark sit on the row's
    // trailing edge like every other right-aligned control.
    let rect = egui::Rect::from_min_size(
        egui::pos2(hit.max.x - 16.0, hit.center().y - 8.0),
        Vec2::splat(16.0),
    );
    let radius = 5;
    let hover = resp.hovered() || resp.is_pointer_button_down_on();
    if *on {
        ui.painter().rect_filled(rect, radius, pal.accent);
    } else {
        // Empty state must be visible at 16 pt: a hairline as pale as the
        // control stroke disappears on white, so the outline is a mid neutral.
        ui.painter().rect_filled(
            rect,
            radius,
            if pal.dark {
                pal.control_bg
            } else {
                pal.card_bg
            },
        );
        ui.painter().rect_stroke(
            rect,
            radius,
            Stroke::new(
                if hover { 1.2 } else { 1.0 },
                if hover {
                    pal.accent
                } else {
                    mix(pal.control_stroke, pal.weak, 0.45)
                },
            ),
            StrokeKind::Inside,
        );
    }
    if *on {
        let at = |x, y| rect.min + Vec2::new(x, y);
        ui.painter().add(egui::Shape::line(
            vec![at(3.5, 8.0), at(6.7, 11.2), at(12.6, 4.9)],
            Stroke::new(2.0, pal.on_accent),
        ));
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(3.0),
            6,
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
    painter.rect_filled(rect, CornerRadius::same(8), pal.control_bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(0.5, pal.control_stroke),
        StrokeKind::Inside,
    );
    let pill_x = rect.left() + position * seg_width + 2.0;
    let pill = egui::Rect::from_min_size(
        egui::pos2(pill_x, rect.top() + 2.0),
        Vec2::new(seg_width - 4.0, rect.height() - 4.0),
    );
    let fill = if pal.dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 34)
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
                Color32::from_rgba_unmultiplied(255, 255, 255, 26)
            } else {
                Color32::from_black_alpha(24)
            },
        ),
        StrokeKind::Inside,
    );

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

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, PointerButton, Rect, Shape};

    #[test]
    fn checkbox_paints_immediately_and_supports_keyboard_and_hit_padding() {
        let ctx = egui::Context::default();
        let mut on = false;
        let mut run = |events: Vec<Event>, enabled| {
            let mut hit = Rect::NOTHING;
            let mut changed = false;
            let mut focused = false;
            let mut frame = ctx.run_ui(
                egui::RawInput {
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
            let body = Rect::from_min_size(
                egui::pos2(hit.max.x - 16.0, hit.center().y - 8.0),
                Vec2::splat(16.0),
            );
            assert_eq!(hit.size(), Vec2::splat(24.0));
            assert!(frame
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, Shape::Rect(r) if r.rect == body)));
            let check = frame.shapes.iter().any(|s| matches!(&s.shape, Shape::Path(p) if p.points.len() == 3 && p.points.iter().all(|&pt| body.contains(pt))));
            assert_eq!(
                check, on,
                "check must already agree with the value on the input frame"
            );
            if focused {
                assert!(frame.shapes.iter().any(|s| matches!(&s.shape, Shape::Rect(r) if r.rect == body.expand(3.0) && r.stroke.width >= 1.5)));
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
        let pos = hit.left_center() + Vec2::new(1.0, 0.0); // outside the painted mark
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
