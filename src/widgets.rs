use crate::anim::{self, SpringConfig};
use crate::theme::{self, mix, Palette, RADIUS_CONTROL, RADIUS_INNER};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, Painter, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};

/// The recess a row of choices sits in.
pub fn track(painter: &Painter, rect: Rect, pal: &Palette) {
    painter.rect_filled(rect, RADIUS_CONTROL, pal.control_bg);
    painter.rect_stroke(
        rect,
        RADIUS_CONTROL,
        Stroke::new(0.5, pal.control_stroke),
        StrokeKind::Inside,
    );
}

/// The one way the window shows what is selected: a raised glass capsule.
pub fn capsule(painter: &Painter, rect: Rect, radius: u8, pal: &Palette) {
    painter.add(theme::surface(rect, radius, pal.raised, 3.0, pal));
}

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
    );
    // The knob may lean half a point past its stop; colour never overshoots.
    let knob_t = t.clamp(-0.05, 1.05);
    let t = t.clamp(0.0, 1.0);

    // Keep the clickable target 24 pt tall and right-aligned, painting a 32x18 pt macOS pill.
    let track = Rect::from_min_size(
        egui::pos2(hit.max.x - 32.0, hit.center().y - 9.0),
        Vec2::new(32.0, 18.0),
    );
    let radius = CornerRadius::same(9);
    let hover = resp.hovered() || resp.is_pointer_button_down_on();
    let pressed = resp.is_pointer_button_down_on();

    let track_fill = mix(pal.switch_off, crate::theme::ORANGE, t);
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
            mix(pal.control_stroke, crate::theme::ORANGE, 0.55)
        } else {
            mix(pal.control_stroke, crate::theme::ORANGE, t * 0.65)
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
    let knob_left = track.left() + 2.0 + travel * knob_t;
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
    let font = theme::label_font(theme::TEXT_LABEL);
    let texts: Vec<f32> = options
        .iter()
        .map(|label| {
            ui.painter()
                .layout_no_wrap((*label).to_owned(), font.clone(), pal.text)
                .size()
                .x
        })
        .collect();
    let slots = segments(rect, &texts);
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
    track(painter, rect, pal);
    let last = options.len() - 1;
    let at = position.clamp(0.0, last as f32);
    let (from, to) = (slots[at.floor() as usize], slots[at.ceil() as usize]);
    // A spring may lean a hair past the end; the capsule leans with it.
    let lean = (position - at).clamp(-0.05, 0.05) * from.width();
    let pill = Rect::from_x_y_ranges(
        egui::lerp(from.left()..=to.left(), at.fract())
            ..=egui::lerp(from.right()..=to.right(), at.fract()),
        rect.y_range(),
    )
    .translate(Vec2::new(lean, 0.0))
    .shrink(2.0);
    capsule(painter, pill, RADIUS_INNER, pal);

    let mut changed = false;
    for (index, label) in options.iter().enumerate() {
        let seg = slots[index];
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
                RADIUS_INNER,
                Stroke::new(1.5, pal.accent),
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
            // One weight for every segment: only the ink changes, so no label jumps.
            font.clone(),
            color,
        );
    }
    changed
}

/// Equal segments while every label fits its own; otherwise each keeps its label and the
/// spare width is shared, so one long name never spills into its neighbours.
fn segments(rect: Rect, texts: &[f32]) -> Vec<Rect> {
    let count = texts.len() as f32;
    let equal = rect.width() / count;
    let fits = texts.iter().all(|text| text + 12.0 <= equal);
    let spare = (rect.width() - texts.iter().sum::<f32>()) / count;
    let mut left = rect.left();
    texts
        .iter()
        .map(|text| {
            let width = if fits { equal } else { (text + spare).max(1.0) };
            let slot =
                Rect::from_min_size(Pos2::new(left, rect.top()), Vec2::new(width, rect.height()));
            left += width;
            slot
        })
        .collect()
}

pub fn button(ui: &mut Ui, text: &str, primary: bool, pal: &Palette) -> Response {
    named_button(ui, text, text, 12.0, primary, pal)
}

/// A button whose face is a sign rather than its name.
pub fn named_button(
    ui: &mut Ui,
    text: &str,
    name: &str,
    padding: f32,
    primary: bool,
    pal: &Palette,
) -> Response {
    let font = theme::label_font(theme::TEXT_LABEL);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, Color32::WHITE);
    let size = Vec2::new((galley.size().x + 2.0 * padding).max(24.0), 24.0);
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
        (pal.accent, pal.on_accent)
    } else {
        (pal.control_bg, pal.text)
    };
    let mut fill = if primary {
        mix(base, Color32::WHITE, hover * 0.14)
    } else {
        mix(base, pal.text, hover * 0.08)
    };
    fill = mix(fill, Color32::BLACK, press * 0.07);
    ui.painter().rect_filled(body, RADIUS_CONTROL, fill);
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
            RADIUS_CONTROL,
            Stroke::new(0.5, pal.control_stroke),
            StrokeKind::Inside,
        );
    }
    let origin = body.center() - galley.size() * 0.5;
    ui.painter()
        .galley_with_override_text_color(origin, galley, label);
    if resp.has_focus() {
        ui.painter().rect_stroke(
            body,
            RADIUS_CONTROL,
            Stroke::new(1.5, pal.accent),
            StrokeKind::Inside,
        );
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), name));
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, PointerButton, Rect, Shape};

    #[test]
    fn segments_fill_the_track_and_long_labels_keep_their_room() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(326.0, 26.0));
        let equal = segments(rect, &[30.0, 30.0]);
        assert_eq!(equal[0].width(), equal[1].width());
        let texts = [46.0, 30.0, 26.0, 78.0, 39.0];
        let slots = segments(rect, &texts);
        assert!((slots[4].right() - rect.right()).abs() < 0.01);
        for (slot, text) in slots.iter().zip(texts) {
            assert!(slot.width() >= text + 12.0, "{slot:?} for {text}");
        }
    }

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
