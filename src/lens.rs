//! The home specimen: a real editable selection on a pane of glass.
//! Only the selection indicator moves; controls, text and hit areas stay put.
use crate::anim::{self, SpringConfig};
use crate::icons::{paint_app_mark, paint_glyph, Glyph};
use crate::theme::{self, Palette};
use egui::{
    pos2, vec2, Align2, Color32, FontId, Id, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sample {
    #[default]
    Words,
    Link,
    Email,
}

impl Sample {
    pub const ALL: [Self; 3] = [Self::Words, Self::Link, Self::Email];
    pub const fn index(self) -> usize {
        self as usize
    }
    fn label(self) -> &'static str {
        match self {
            Self::Words => "文字",
            Self::Link => "链接",
            Self::Email => "邮箱",
        }
    }
    pub const fn content(self) -> (&'static str, &'static str) {
        match self {
            Self::Words => ("周末去看海，顺路逛一家书店。", "书店"),
            Self::Link => ("https://example.com", "https://example.com"),
            Self::Email => ("hello@example.com", "hello@example.com"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Empty,
    Words,
    Link,
    Email,
    File,
}
impl Kind {
    pub fn of(text: &str) -> Self {
        let text = text.trim();
        if text.is_empty() {
            Self::Empty
        } else if crate::model::looks_like_email(text) {
            Self::Email
        } else if crate::model::looks_like_path(text) {
            Self::File
        } else if crate::model::looks_like_url(text) {
            Self::Link
        } else {
            Self::Words
        }
    }
    pub fn badge_label(self) -> &'static str {
        match self {
            Self::Empty => "待选",
            Self::Words => "文字",
            Self::Link => "网址",
            Self::Email => "邮箱",
            Self::File => "路径",
        }
    }
    pub fn caption(self, chars: usize) -> String {
        match self {
            Self::Empty => "拖选几个字，下方会亮起可用命令".into(),
            Self::Words if chars <= 120 => format!("已选 {chars} 字 · 可查词或拷贝"),
            Self::Words => format!("已选 {chars} 字 · 可搜索或拷贝"),
            Self::Link => "可直接在浏览器中打开链接".into(),
            Self::Email => "可启动邮件写信给该地址".into(),
            Self::File => "可在访达中定位该路径".into(),
        }
    }
    pub fn glyph(self) -> Option<Glyph> {
        match self {
            Self::Empty => None,
            Self::Words => Some(Glyph::Book),
            Self::Link => Some(Glyph::Link),
            Self::Email => Some(Glyph::Mail),
            Self::File => Some(Glyph::Folder),
        }
    }
}

pub struct HeaderAction {
    pub sample: Option<Sample>,
    pub reset: bool,
    pub settings: bool,
}

/// A quiet icon: only its wash and ink answer the pointer.
pub fn icon_button(
    ui: &Ui,
    rect: Rect,
    glyph: Glyph,
    name: &str,
    pal: &Palette,
    instant: bool,
) -> egui::Response {
    let response = ui.interact(rect, Id::unique(("lens-icon", name)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let hover = anim::spring_value(
        ui.ctx(),
        response.id.with("hover"),
        f32::from(response.hovered()),
        SpringConfig::SNAPPY,
        instant,
    )
    .clamp(0.0, 1.0);
    let p = ui.painter();
    if hover > 0.0 {
        p.rect_filled(rect, 7, theme::fade(pal.text, 0.08 * hover));
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.has_focus() {
        p.rect_stroke(
            rect.shrink(0.5),
            7,
            Stroke::new(1.5, pal.accent),
            StrokeKind::Inside,
        );
    }
    paint_glyph(
        p,
        Rect::from_center_size(rect.center(), Vec2::splat(15.0)),
        glyph,
        theme::mix(pal.weak, pal.text, hover),
    );
    response
}

/// Tab-sized hit boxes don't travel with the thumb. Reset is deliberately separate.
pub fn header(ui: &mut Ui, pal: &Palette, current: Sample, instant: bool) -> HeaderAction {
    let rect = ui.allocate_space(vec2(ui.available_width(), 28.0)).1;
    let cy = rect.center().y;
    let p = ui.painter();
    paint_app_mark(
        p,
        Rect::from_center_size(pos2(rect.left() + 9.0, cy), Vec2::splat(18.0)),
    );
    p.text(
        pos2(rect.left() + 26.0, cy),
        Align2::LEFT_CENTER,
        "划词试验台",
        theme::main_emphasis_font(theme::TEXT_TITLE),
        pal.text,
    );
    let gear = Rect::from_min_size(
        pos2(rect.right() - 26.0, rect.top()),
        vec2(26.0, rect.height()),
    );
    let reset = gear.translate(vec2(-28.0, 0.0));
    let control = Rect::from_min_size(
        pos2(reset.left() - 6.0 - 132.0, cy - 13.0),
        vec2(132.0, 26.0),
    );
    p.text(
        pos2(control.left() - 8.0, cy),
        Align2::RIGHT_CENTER,
        "示例",
        FontId::proportional(11.5),
        pal.weak,
    );
    p.rect_filled(control, 8.0, pal.control_bg);
    p.rect_stroke(
        control,
        8.0,
        Stroke::new(0.5, pal.control_stroke),
        StrokeKind::Inside,
    );
    let mut chosen = None;
    let segment = |idx: usize| {
        Rect::from_min_size(
            pos2(control.left() + 44.0 * idx as f32, control.top()),
            vec2(44.0, 26.0),
        )
    };
    for s in Sample::ALL {
        let target = segment(s.index());
        let response = ui.interact(
            target,
            Id::unique(("lens-sample", s.index())),
            Sense::click(),
        );
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::RadioButton,
                true,
                current == s,
                format!("{}示例", s.label()),
            )
        });
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() && current != s {
            chosen = Some(s);
        }
    }
    let selected = chosen.unwrap_or(current);
    let value = anim::spring_value(
        ui.ctx(),
        Id::unique("lens-sample-thumb-spring"),
        selected.index() as f32,
        SpringConfig::SNAPPY,
        instant,
    )
    .clamp(-0.08, 2.08);
    let slot = segment(0).translate(vec2(value * 44.0, 0.0)).shrink(2.0);
    p.rect_filled(
        slot.translate(vec2(0.0, 0.8)),
        6.0,
        Color32::from_black_alpha(if pal.dark { 56 } else { 18 }),
    );
    let thumb = if pal.dark {
        Color32::from_rgb(86, 92, 102)
    } else {
        Color32::WHITE
    };
    p.rect_filled(slot, 6.0, thumb);
    p.rect_stroke(
        slot,
        6.0,
        Stroke::new(0.5, pal.control_stroke),
        StrokeKind::Inside,
    );
    for s in Sample::ALL {
        let seg = segment(s.index());
        p.text(
            seg.center(),
            Align2::CENTER_CENTER,
            s.label(),
            theme::label_font(12.0),
            theme::mix(
                pal.weak,
                pal.text,
                1.0 - (value - s.index() as f32).abs().min(1.0),
            ),
        );
        if ui.memory(|m| m.has_focus(Id::unique(("lens-sample", s.index())))) {
            p.rect_stroke(
                seg.shrink(1.0),
                7.0,
                Stroke::new(1.5, pal.accent),
                StrokeKind::Inside,
            );
        }
    }
    let response = ui.interact(reset, Id::unique("lens-reset"), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "还原当前示例"));
    let hover = anim::spring_value(
        ui.ctx(),
        Id::unique("lens-reset-hover"),
        f32::from(response.hovered()),
        SpringConfig::SNAPPY,
        instant,
    );
    if hover > 0.01 {
        p.rect_filled(reset, 7, theme::fade(pal.control_bg, hover));
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.has_focus() {
        p.rect_stroke(
            reset.shrink(0.5),
            7,
            Stroke::new(1.5, pal.accent),
            StrokeKind::Inside,
        );
    }
    let spin_target_id = Id::unique("lens-reset-turns");
    let mut turns = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(spin_target_id))
        .unwrap_or(0.0);
    let hovered = response.hovered();
    let clicked = response.on_hover_text("还原当前示例的文字和选区").clicked();
    if clicked && !instant {
        turns += 1.0;
        ui.ctx().data_mut(|d| d.insert_temp(spin_target_id, turns));
    }
    let angle_turns = anim::spring_value(
        ui.ctx(),
        Id::unique("lens-reset-angle"),
        turns,
        SpringConfig::BOUNCY,
        instant,
    );
    let spinning = !instant && (angle_turns - turns).abs() > 0.005;
    if spinning {
        paint_rotated_restore(p, reset.center(), 5.1, -angle_turns * TAU, pal.accent);
    } else {
        paint_glyph(
            p,
            Rect::from_center_size(reset.center(), Vec2::splat(15.0)),
            Glyph::Restore,
            if hovered { pal.text } else { pal.weak },
        );
    }
    let settings = icon_button(ui, gear, Glyph::Settings, "设置", pal, instant)
        .on_hover_text("设置（⌘,）")
        .clicked();
    HeaderAction {
        sample: chosen,
        reset: clicked,
        settings,
    }
}

fn paint_rotated_restore(p: &Painter, center: Pos2, radius: f32, angle: f32, color: Color32) {
    let stroke = Stroke::new(1.55, color);
    let start = -2.45 + angle;
    let span = TAU * 0.77;
    let arc: Vec<Pos2> = (0..=20)
        .map(|i| {
            let a = start + span * i as f32 / 20.0;
            let (s, c) = a.sin_cos();
            center + vec2(c * radius, s * radius)
        })
        .collect();
    p.add(egui::Shape::line(arc, stroke));
    let (s, c) = start.sin_cos();
    let tip = center + vec2(c * radius, s * radius);
    let dir = vec2(-s, c);
    let inward = vec2(-c, -s);
    p.line_segment([tip, tip + inward * 3.0 - dir * 0.6], stroke);
    p.line_segment([tip, tip + dir * 2.8 + inward * 0.8], stroke);
}

/// Least height of the specimen card; it takes the room the window has to spare.
pub const CARD_HEIGHT: f32 = 84.0;

/// The highlight behind selected text; quieter once the editor has lost focus.
pub fn selection(pal: &Palette, focused: bool) -> Color32 {
    let strength = if pal.dark { 0.32 } else { 0.22 };
    theme::fade(pal.accent, strength * if focused { 1.0 } else { 0.7 })
}

pub fn card(p: &Painter, rect: Rect, pal: &Palette) {
    p.rect_filled(rect, 12, pal.glass_card);
    p.rect_stroke(
        rect,
        12,
        Stroke::new(0.75, pal.glass_stroke),
        StrokeKind::Inside,
    );
}

/// What the selection is: a small mark and one word, both in the accent.
pub fn kind_mark(p: &Painter, left: Pos2, kind: Kind, pal: &Palette, alpha: f32) {
    let ink = theme::fade(pal.accent, alpha);
    let slot = Rect::from_center_size(left + vec2(7.0, 0.0), Vec2::splat(14.0));
    match kind.glyph() {
        Some(glyph) => paint_glyph(p, slot, glyph, ink),
        None => {
            p.circle_stroke(slot.center(), 4.0, Stroke::new(1.3, ink));
        }
    }
    p.text(
        left + vec2(20.0, 0.0),
        Align2::LEFT_CENTER,
        kind.badge_label(),
        theme::label_font(11.5),
        ink,
    );
}

/// Fades the caption in when the semantic *kind* changes, not on every selected
/// character. Requests frames only for its short lifetime.
#[derive(Default)]
pub struct Reveal {
    kind: Kind,
    start: Option<f64>,
}
impl Reveal {
    const SECONDS: f64 = 0.18;

    /// Opacity of the new caption. It starts part-way in, so the line never blinks out.
    pub fn alpha(&mut self, kind: Kind, now: f64, instant: bool) -> f32 {
        if self.kind != kind {
            self.kind = kind;
            self.start = Some(now);
        }
        if instant {
            self.start = None;
        }
        match self.start {
            Some(start) if now - start < Self::SECONDS => {
                0.25 + 0.75 * anim::cubic_out(((now - start) / Self::SECONDS) as f32)
            }
            _ => {
                self.start = None;
                1.0
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reveal_has_no_idle_loop_and_reduced_motion_finishes_immediately() {
        let mut reveal = Reveal::default();
        assert_eq!(reveal.alpha(Kind::Words, 1.0, false), 0.25);
        let mid = reveal.alpha(Kind::Words, 1.05, false);
        assert!(mid > 0.25 && mid < 1.0);
        assert_eq!(reveal.alpha(Kind::Words, 1.2, false), 1.0);
        assert_eq!(reveal.alpha(Kind::Words, 100.0, false), 1.0);
        assert_eq!(reveal.alpha(Kind::Link, 101.0, true), 1.0);
        assert_eq!(reveal.alpha(Kind::Link, 101.01, false), 1.0);
    }
    #[test]
    fn classify_real_selections_not_the_sample_button() {
        for (text, expected) in [
            ("  ", Kind::Empty),
            ("书店", Kind::Words),
            ("https://example.com", Kind::Link),
            ("hello@example.com", Kind::Email),
            ("/tmp/document", Kind::File),
        ] {
            assert_eq!(Kind::of(text), expected);
        }
    }
}
