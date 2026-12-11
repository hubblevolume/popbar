//! The home specimen: a real editable selection with a small visual index.
//! Illustration and selection indicator move; controls, text and hit areas stay put.
use crate::icons::{paint_app_mark, paint_glyph, Glyph};
use crate::theme::{self, Palette};
use egui::{
    pos2, vec2, Align2, Color32, FontId, Id, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};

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
    pub fn caption(self, chars: usize) -> String {
        match self {
            Self::Empty => "拖选几个字，下方会亮起可用命令".into(),
            Self::Words if chars <= 120 => format!("已选 {chars} 字 · 可查词或拷贝"),
            Self::Words => format!("已选 {chars} 字 · 可搜索或拷贝"),
            Self::Link => "已识别网址 · 可打开链接".into(),
            Self::Email => "已识别邮箱 · 可写邮件".into(),
            Self::File => "已识别路径 · 可在访达中显示".into(),
        }
    }
    fn color(self) -> Color32 {
        match self {
            Self::Empty => Color32::from_rgb(180, 199, 186),
            Self::Words => Color32::from_rgb(173, 236, 186),
            Self::Link => Color32::from_rgb(157, 219, 243),
            Self::Email => Color32::from_rgb(255, 203, 151),
            Self::File => Color32::from_rgb(232, 214, 156),
        }
    }
    fn glyph(self) -> Option<Glyph> {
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
        theme::main_emphasis_font(15.5),
        pal.text,
    );
    let reset = Rect::from_min_size(
        pos2(rect.right() - 26.0, rect.top()),
        vec2(26.0, rect.height()),
    );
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
    let value = ui.ctx().animate_value_with_time(
        Id::unique("lens-sample-thumb"),
        selected.index() as f32,
        if instant { 0.0 } else { 0.16 },
    );
    let slot = segment(0).translate(vec2(value * 44.0, 0.0)).shrink(2.0);
    let thumb = if pal.dark {
        Color32::from_rgb(72, 88, 78)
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
            if s == selected {
                theme::label_font(12.0)
            } else {
                FontId::proportional(12.0)
            },
            if s == selected { pal.text } else { pal.weak },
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
    if response.hovered() {
        p.rect_filled(reset, 7, pal.control_bg);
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
    paint_glyph(
        p,
        Rect::from_center_size(reset.center(), Vec2::splat(15.0)),
        Glyph::Restore,
        pal.weak,
    );
    let reset = response.on_hover_text("还原当前示例的文字和选区").clicked();
    HeaderAction {
        sample: chosen,
        reset,
    }
}

pub const PAPER_INK: Color32 = Color32::from_rgb(243, 250, 238);
pub const PAPER_MUTED: Color32 = Color32::from_rgb(190, 212, 199);
pub const SELECTION: Color32 = Color32::from_rgb(60, 111, 82);
const FOREST: Color32 = Color32::from_rgb(28, 61, 50);

pub fn paper(p: &Painter, field: Rect, dark: bool) {
    p.rect_filled(
        field,
        11,
        if dark {
            Color32::from_rgb(37, 64, 53)
        } else {
            FOREST
        },
    );
    p.rect_stroke(
        field,
        11,
        Stroke::new(0.7, Color32::from_rgb(65, 94, 79)),
        StrokeKind::Inside,
    );
    // A tiny printed registration grid, confined to the specimen's illustration margin.
    let c = field.right_center() - vec2(41.0, 0.0);
    for row in -3..=3i32 {
        for col in -4..=4i32 {
            let at = c + vec2(col as f32 * 6.4, row as f32 * 7.1);
            p.circle_filled(at, 0.6, Color32::from_white_alpha(58));
        }
    }
}

/// An index tab opens when the semantic *kind* changes, not on every selected character.
/// A transition only requests frames for its 220ms lifetime. Never translates the editor.
#[derive(Default)]
pub struct Fold {
    kind: Kind,
    start: Option<f64>,
    from: f32,
}
impl Fold {
    pub fn lift(&self, phase: f32) -> f32 {
        // Lift, then lay the sheet back down. Zero velocity at both ends.
        let ease = |x: f32| x * x * (3.0 - 2.0 * x);
        let p = phase.clamp(0.0, 1.0);
        if p < 0.32 {
            self.from + (1.0 - self.from) * ease(p / 0.32)
        } else {
            1.0 - ease((p - 0.32) / 0.68)
        }
    }
    pub fn phase(&mut self, kind: Kind, now: f64, instant: bool) -> f32 {
        if self.kind != kind {
            let prev = self.start.map_or(1.0, |s| ((now - s) / 0.22) as f32);
            self.from = self.lift(prev);
            self.kind = kind;
            self.start = Some(now);
        }
        if instant {
            self.start = None;
        }
        match self.start {
            Some(start) if now - start < 0.22 => ((now - start) / 0.22).clamp(0.0, 1.0) as f32,
            _ => {
                self.start = None;
                1.0
            }
        }
    }
}
fn poly(p: &Painter, points: Vec<Pos2>, color: Color32) {
    p.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
}
pub fn print_tab(p: &Painter, field: Rect, kind: Kind, flick: f32) {
    let center = field.right_center() - vec2(42.0, 0.0);
    // Two offset sheets and a notched, dog-eared ribbon. Only the illustration pivots.
    let sheet = |cx: f32, cy: f32, angle: f32, w: f32, h: f32| {
        let x = vec2(angle.cos(), angle.sin());
        let y = vec2(-angle.sin(), angle.cos());
        let mid = center + vec2(cx, cy);
        move |u: f32, v: f32| mid + x * u * w + y * v * h
    };
    let a = sheet(-7.0 - 3.0 * flick, 1.0, -0.31 - 0.16 * flick, 22.0, 31.0);
    poly(
        p,
        vec![a(-0.5, -0.5), a(0.5, -0.5), a(0.5, 0.5), a(-0.5, 0.5)],
        Color32::from_rgb(79, 120, 99),
    );
    let b = sheet(-3.0, 0.0, -0.10 - 0.12 * flick, 23.0, 34.0);
    poly(
        p,
        vec![b(-0.5, -0.5), b(0.5, -0.5), b(0.5, 0.5), b(-0.5, 0.5)],
        Color32::from_rgb(121, 164, 137),
    );
    let v = sheet(3.0, -1.0 - 5.0 * flick, 0.12 + 0.24 * flick, 25.0, 37.0);
    let ink = kind.color();
    let dark = Color32::from_rgb(31, 65, 49);
    // Concave notch split into two convex paths to keep the fold crisp at 1×.
    poly(
        p,
        vec![
            v(-0.5, -0.5),
            v(0.17, -0.5),
            v(0.5, -0.26),
            v(0.5, 0.31),
            v(-0.5, 0.31),
        ],
        ink,
    );
    poly(p, vec![v(-0.5, 0.28), v(0.04, 0.28), v(-0.5, 0.53)], ink);
    poly(p, vec![v(-0.04, 0.28), v(0.5, 0.28), v(0.5, 0.53)], ink);
    poly(
        p,
        vec![v(0.17, -0.5), v(0.5, -0.26), v(0.17, -0.26)],
        theme::mix(ink, dark, 0.38),
    );
    if let Some(glyph) = kind.glyph() {
        paint_glyph(
            p,
            Rect::from_center_size(v(0.0, -0.05), Vec2::splat(14.0)),
            glyph,
            dark,
        );
    } else {
        p.line_segment([v(-0.22, -0.05), v(0.22, -0.05)], Stroke::new(1.4, dark));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fold_has_no_idle_loop_and_reduced_motion_finishes_immediately() {
        let mut fold = Fold::default();
        assert_eq!(fold.phase(Kind::Words, 1.0, false), 0.0);
        assert!(fold.phase(Kind::Words, 1.1, false) > 0.4);
        assert_eq!(fold.phase(Kind::Words, 1.23, false), 1.0);
        assert_eq!(fold.phase(Kind::Words, 100.0, false), 1.0);
        assert_eq!(fold.phase(Kind::Link, 101.0, true), 1.0);
        assert_eq!(fold.phase(Kind::Link, 101.01, false), 1.0);
    }
    #[test]
    fn rapid_kind_change_continues_from_the_visible_pose() {
        let mut fold = Fold::default();
        fold.phase(Kind::Words, 1.0, false);
        let mid = fold.phase(Kind::Words, 1.043, false);
        let before = fold.lift(mid);
        let swapped = fold.phase(Kind::Link, 1.043, false);
        assert!((0.0..1.0).contains(&before) && before > 0.0);
        assert!((fold.lift(swapped) - before).abs() < 0.0001);
        let snap = fold.phase(Kind::Email, 1.051, true);
        assert_eq!(fold.lift(snap), 0.0);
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
