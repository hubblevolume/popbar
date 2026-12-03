use crate::icons::{paint_glyph, Glyph};
use crate::model::{ColorMode, PopupConfig, Settings};
use crate::theme::{fade, mix, Palette};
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

    let reduce_motion = crate::mac::reduce_motion();
    let mut left = bar_rect.left();
    for (index, (item, &width)) in items.iter().zip(&layout.widths).enumerate() {
        let button = Rect::from_min_size(
            Pos2::new(left, bar_rect.top()),
            Vec2::new(width, bar_rect.height()),
        );
        left += width;
        let hovered = hover_index == Some(index) && item.enabled;
        let hover = if reduce_motion {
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

pub const DEMO_TRACK_HEIGHT: f32 = 108.0;
const COLS: usize = 3;
const CELLS: usize = COLS * COLS;
const HOVER_SECONDS: f64 = 0.090;
const LINE_SECONDS: f64 = 0.140;

fn slot(index: usize) -> Vec2 {
    Vec2::new((index % COLS) as f32, (index / COLS) as f32)
}

/// Fractional slots are paint-only. Hit rectangles always use integer slots.
fn cell_rect(track: Rect, slot: Vec2) -> Rect {
    let gap = Vec2::new(7.0, 5.0);
    let inset = Vec2::new(0.0, 2.0);
    let size = ((track.size() - 2.0 * inset - 2.0 * gap) / COLS as f32).max(Vec2::ZERO);
    Rect::from_min_size(track.min + inset + slot * (size + gap), size)
}

#[derive(Clone, Default)]
struct GridMotion {
    target: Option<usize>,
    from: Vec2,
    moved_at: f64,
    active: bool,
    line_at: Option<f64>,
}

impl GridMotion {
    fn position(&self, now: f64) -> Option<(Vec2, bool)> {
        let to = slot(self.target?);
        let t = ((now - self.moved_at) / HOVER_SECONDS).clamp(0.0, 1.0) as f32;
        if t >= 1.0 || self.from == to {
            Some((to, false))
        } else {
            Some((
                self.from + (to - self.from) * crate::anim::cubic_out(t),
                true,
            ))
        }
    }

    fn update(&mut self, hover: Option<usize>, active: bool, now: f64, reduced: bool) {
        if hover != self.target || reduced {
            // Start from the sampled in-flight position, never from last frame's
            // destination. Slot coordinates survive scrolling and resizing.
            self.from = self
                .position(now)
                .filter(|_| !reduced)
                .map(|p| p.0)
                .or_else(|| hover.map(slot))
                .unwrap_or_default();
            self.target = hover;
            self.moved_at = now;
        }
        if active && !self.active && !reduced {
            self.line_at = Some(now);
        }
        if reduced || !active || self.line_at.is_some_and(|at| now - at >= LINE_SECONDS) {
            self.line_at = None;
        }
        self.active = active;
    }
}

fn navigate(ui: &Ui, items: &[BarItem], id: Id) {
    use egui::Key::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp};
    let focused = ui.memory(|m| (0..items.len()).find(|&i| m.has_focus(id.with(i))));
    let Some(from) = focused else { return };
    let step = ui.input_mut(|input| {
        [
            (ArrowLeft, -1),
            (ArrowRight, 1),
            (ArrowUp, -(COLS as i32)),
            (ArrowDown, COLS as i32),
        ]
        .into_iter()
        .find(|(key, _)| input.consume_key(egui::Modifiers::NONE, *key))
        .map(|(_, step)| step)
    });
    if let Some(step) = step {
        // Horizontal reading order; vertical movement stays in its column.
        let next = (1..=CELLS as i32)
            .map(|n| (from as i32 + step * n).rem_euclid(CELLS as i32) as usize)
            .find(|&i| items.get(i).is_some_and(|item| item.enabled));
        ui.memory_mut(|m| {
            m.move_focus(egui::FocusDirection::None); // cancel egui's queued spatial move
            if let Some(next) = next {
                m.request_focus(id.with(next));
            }
        });
    }
}

/// Home commands are always painted, independent of selection and popup settings.
/// The caller supplies the stable row-major command list, including unavailable items.
pub fn show_demo(
    ui: &mut Ui,
    track: Rect,
    items: &[BarItem],
    pal: &Palette,
    active: bool,
    id: Id,
    copied: Option<usize>,
) -> BarResponse {
    let items = &items[..items.len().min(CELLS)];
    let interactive = active && ui.is_enabled();
    let reduced = crate::mac::reduce_motion();
    let (now, pointer) = ui.input(|i| (i.time, i.pointer.hover_pos()));
    let painter = ui.painter().with_clip_rect(track);
    let clip = painter.clip_rect();
    if interactive {
        navigate(ui, items, id);
    }

    let mut result = BarResponse::default();
    let mut hover = None;
    let mut focus = None;
    let mut pressed = false;
    for (index, item) in items.iter().enumerate() {
        let button = cell_rect(track, slot(index));
        let ready = interactive && item.enabled;
        // Register even completely clipped buttons for Tab traversal. egui keeps
        // the full response.rect for scrolling, but clips response.interact_rect.
        let response = ui.interact(
            button,
            id.with(index),
            if ready {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        response.widget_info(|| WidgetInfo::labeled(Role::Button, ready, &item.title));
        if ready && response.has_focus() {
            focus = Some(index);
            if response.gained_focus() && !clip.contains_rect(button) {
                response.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
            }
        }
        let hit = button.intersect(clip);
        // egui's hit slop/previous-frame hit test must not reach into a sibling
        // cell or out of the *current* viewport during a scroll.
        if ready
            && response.clicked()
            && (!response.clicked_by(egui::PointerButton::Primary)
                || response
                    .interact_pointer_pos()
                    .is_some_and(|pos| hit.contains(pos)))
        {
            result.clicked = Some(index);
        }
        if response.hovered() && pointer.is_some_and(|pos| hit.contains(pos)) {
            if ready {
                hover = Some(index);
                pressed = response.is_pointer_button_down_on();
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if let Some(shortcut) = item.shortcut.filter(|_| ready) {
                response.on_hover_text(shortcut);
            }
        }
        if hit.is_positive() {
            painter.rect(
                button,
                7,
                if ready {
                    pal.control_bg
                } else {
                    mix(pal.control_bg, pal.card_bg, 0.45)
                },
                Stroke::new(0.7, pal.card_stroke),
                StrokeKind::Inside,
            );
        }
    }

    let (highlight, pulse_age) = ui.data_mut(|data| {
        let motion = data.get_temp_mut_or_default::<GridMotion>(id.with("motion"));
        motion.update(hover, interactive, now, reduced);
        (
            motion.position(now),
            motion.line_at.map(|at| ((now - at) / LINE_SECONDS) as f32),
        )
    });
    if let Some((position, moving)) = highlight {
        let highlight = cell_rect(track, position);
        painter.rect(
            highlight,
            7,
            mix(pal.hover_bg, pal.accent, if pressed { 0.20 } else { 0.09 }),
            Stroke::new(1.0, mix(pal.card_stroke, pal.accent, 0.36)),
            StrokeKind::Inside,
        );
        if moving && clip.intersects(track) {
            ui.ctx().request_repaint();
        }
    }
    if let Some(t) = pulse_age {
        let y = track.top() + 0.75;
        let rail = Rect::from_min_max(
            Pos2::new(track.left(), y - 0.6),
            Pos2::new(track.right(), y + 0.6),
        );
        if clip.intersects(rail) {
            painter.hline(
                track.x_range(),
                y,
                Stroke::new(1.2, fade(pal.accent, (1.0 - t) * 0.75)),
            );
            ui.ctx().request_repaint();
        }
    }

    for (index, item) in items.iter().enumerate() {
        let cell = cell_rect(track, slot(index));
        if !cell.intersect(clip).is_positive() {
            continue;
        }
        let ink = if interactive && item.enabled {
            pal.text
        } else {
            pal.weak
        };
        let painter = painter.with_clip_rect(cell);
        if focus == Some(index) {
            painter.rect_stroke(
                cell.shrink(1.0),
                6,
                Stroke::new(2.0, pal.accent),
                StrokeKind::Inside,
            );
        }
        let icon = Rect::from_center_size(
            Pos2::new(cell.left() + 19.0, cell.center().y),
            Vec2::splat(16.0),
        );
        if copied == Some(index) {
            let p = |x, y| icon.min + Vec2::new(x, y);
            painter.add(egui::Shape::line(
                vec![p(1.5, 8.0), p(6.0, 12.5), p(14.5, 3.0)],
                Stroke::new(2.0, pal.accent),
            ));
        } else {
            paint_glyph(&painter, icon, item.glyph, ink);
        }
        painter.text(
            Pos2::new(icon.right() + 8.0, cell.center().y),
            Align2::LEFT_CENTER,
            &item.title,
            if interactive && item.enabled {
                crate::theme::label_font(14.0)
            } else {
                FontId::proportional(14.0)
            },
            ink,
        );
    }
    result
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

    fn commands() -> [BarItem; CELLS] {
        crate::model::ActionId::ALL.map(|action| BarItem {
            title: action.title().into(),
            glyph: action.into(),
            enabled: true,
            shortcut: action.shortcut(),
        })
    }

    fn key_event(key: egui::Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn inactive_first_frame_paints_nine_labels_in_stable_grid_order() {
        let ctx = Context::default();
        crate::theme::install_fonts(&ctx);
        let id = Id::unique("first-frame-grid");
        let items = commands();
        let track =
            Rect::from_min_size(Pos2::new(24.0, 120.0), Vec2::new(510.0, DEMO_TRACK_HEIGHT));
        let mut frame = ctx.run_ui(Default::default(), |ui| {
            assert!(show_demo(
                ui,
                track,
                &items,
                &crate::theme::main_palette(&ctx),
                false,
                id,
                None
            )
            .clicked
            .is_none());
        });
        frame.textures_delta.clear(); // no renderer in these input/shape tests
        let labels: Vec<_> = frame
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((t, s.clip_rect)),
                _ => None,
            })
            .collect();
        assert_eq!(labels.len(), CELLS);
        for (i, (label, clip)) in labels.into_iter().enumerate() {
            let rect = ctx.read_response(id.with(i)).unwrap().rect;
            assert_eq!(rect, cell_rect(track, slot(i)));
            assert!(track.contains_rect(rect));
            if i % COLS != 0 {
                assert!(cell_rect(track, slot(i - 1)).right() < rect.left());
            }
            if i >= COLS {
                assert!(cell_rect(track, slot(i - COLS)).bottom() < rect.top());
            }
            assert_eq!(label.galley.text(), items[i].title);
            assert!(clip.contains_rect(Rect::from_min_size(label.pos, label.galley.size())));
            assert!(label.pos.x - rect.left() >= 32.0);
        }
    }

    #[test]
    fn narrow_grid_keyboard_traverses_enabled_actions_without_reflow() {
        use egui::Key::*;
        let ctx = Context::default();
        crate::theme::install_fonts(&ctx);
        let id = Id::unique("narrow-grid");
        let mut items = commands();
        for i in [0, 2, 4] {
            items[i].enabled = false;
        }
        let run = |key: Option<egui::Key>, active| {
            let mut clicked = None;
            let mut frame = ctx.run_ui(
                egui::RawInput {
                    events: key.into_iter().map(key_event).collect(),
                    ..Default::default()
                },
                |ui| {
                    let track = Rect::from_min_size(
                        Pos2::new(16.0, 16.0),
                        Vec2::new(360.0, DEMO_TRACK_HEIGHT),
                    );
                    clicked = show_demo(
                        ui,
                        track,
                        &items,
                        &crate::theme::main_palette(&ctx),
                        active,
                        id,
                        None,
                    )
                    .clicked;
                },
            );
            frame.textures_delta.clear();
            clicked
        };
        let focus = |i: usize| ctx.memory(|m| m.has_focus(id.with(i)));
        assert_eq!(run(None, true), None);
        assert_eq!(run(Some(Tab), true), None);
        assert!(focus(1));
        assert_eq!(run(Some(Enter), true), Some(1));
        assert_eq!(run(Some(ArrowDown), true), None);
        assert!(focus(7)); // skip 4
        assert_eq!(run(Some(ArrowUp), true), None);
        assert!(focus(1));
        assert_eq!(run(Some(ArrowRight), true), None);
        assert!(focus(3)); // skip 2
        assert_eq!(run(Some(ArrowLeft), true), None);
        assert!(focus(1));
        assert_eq!(run(Some(Tab), true), None);
        assert!(focus(3));
        assert_eq!(run(Some(Space), true), Some(3));
        assert_eq!(run(Some(Enter), false), None);
        assert!(!focus(3));
    }

    #[test]
    fn moving_tint_does_not_move_hits_and_copied_replaces_the_icon() {
        let ctx = Context::default();
        crate::theme::install_fonts(&ctx);
        let id = Id::unique("pointer-grid");
        let mut items = commands();
        items[2].enabled = false;
        let track = Rect::from_min_size(Pos2::new(20.0, 42.0), Vec2::new(510.0, DEMO_TRACK_HEIGHT));
        let a = cell_rect(track, slot(0));
        let b = cell_rect(track, slot(1));
        let disabled = cell_rect(track, slot(2)).center();
        let gap = Pos2::new((a.right() + b.left()) * 0.5, a.center().y);
        let run = |time, pos, pressed: Option<bool>, copied| {
            let mut clicked = None;
            let mut events = vec![egui::Event::PointerMoved(pos)];
            if let Some(pressed) = pressed {
                events.push(egui::Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            let mut frame = ctx.run_ui(
                egui::RawInput {
                    events,
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    clicked = show_demo(
                        ui,
                        track,
                        &items,
                        &crate::theme::main_palette(&ctx),
                        true,
                        id,
                        copied,
                    )
                    .clicked;
                },
            );
            frame.textures_delta.clear();
            let has_check = frame.shapes.iter().any(|s| {
                s.clip_rect == b
                    && matches!(&s.shape, egui::Shape::Path(path) if path.points.len() == 3)
            });
            let target = ctx.data(|d| d.get_temp::<GridMotion>(id.with("motion")).unwrap().target);
            (clicked, target, has_check)
        };
        run(0.0, a.center(), None, None); // prime the widget hit map
        assert_eq!(run(0.01, a.center(), None, None), (None, Some(0), false));
        assert_eq!(run(0.02, gap, None, None), (None, None, false));
        assert_eq!(run(0.025, a.center(), None, None), (None, Some(0), false));
        assert_eq!(
            run(0.03, b.center(), Some(true), None),
            (None, Some(1), false)
        );
        assert_eq!(run(0.04, b.center(), Some(false), None).0, Some(1));
        assert_eq!(run(0.05, disabled, Some(true), Some(1)), (None, None, true));
        assert_eq!(run(0.06, disabled, Some(false), None), (None, None, false));
    }

    #[test]
    fn motion_reverses_in_place_finishes_and_honors_reduce_motion() {
        let mut motion = GridMotion::default();
        motion.update(Some(0), true, 1.0, false);
        assert_eq!(motion.position(1.0), Some((slot(0), false)));
        motion.update(Some(8), true, 1.01, false);
        let (mid, moving) = motion.position(1.04).unwrap();
        assert!(moving && mid.x > 0.0 && mid.x < 2.0);
        motion.update(Some(0), true, 1.04, false);
        assert_eq!(motion.position(1.04), Some((mid, true)));
        assert_eq!(motion.position(1.14), Some((slot(0), false)));
        motion.update(Some(0), true, 1.15, false);
        assert_eq!(motion.line_at, None); // sustained activation does not replay the line
        motion.update(None, false, 2.0, false);
        motion.update(Some(8), true, 3.0, false);
        assert_eq!(motion.line_at, Some(3.0));
        motion.update(Some(0), true, 3.01, true);
        assert_eq!(
            (motion.position(3.01), motion.line_at),
            (Some((slot(0), false)), None)
        );
    }

    #[test]
    fn clipped_pointer_cannot_hit_but_keyboard_can_scroll_to_hidden_row() {
        let ctx = Context::default();
        crate::theme::install_fonts(&ctx);
        let id = Id::unique("scroll-grid");
        let items = commands();
        let run = |events| {
            let mut result = (None, 0.0);
            let mut frame = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    let out = egui::ScrollArea::vertical()
                        .max_height(52.0)
                        .show(ui, |ui| {
                            let (track, _) = ui.allocate_exact_size(
                                Vec2::new(510.0, DEMO_TRACK_HEIGHT),
                                Sense::hover(),
                            );
                            show_demo(
                                ui,
                                track,
                                &items,
                                &crate::theme::main_palette(&ctx),
                                true,
                                id,
                                None,
                            )
                            .clicked
                        });
                    result = (out.inner, out.state.clamped_offset().y);
                },
            );
            frame.textures_delta.clear();
            result
        };
        run(vec![]);
        let hidden = ctx.read_response(id.with(6usize)).unwrap();
        assert!(!hidden.interact_rect.is_positive());
        let pos = hidden.rect.center();
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        run(vec![egui::Event::PointerMoved(pos), button(true)]);
        assert_eq!(run(vec![button(false)]).0, None);
        assert_eq!(
            ctx.data(|d| d.get_temp::<GridMotion>(id.with("motion")).unwrap().target),
            None
        );
        run(vec![key_event(egui::Key::Tab)]);
        run(vec![key_event(egui::Key::ArrowDown)]);
        let (_, offset) = run(vec![key_event(egui::Key::ArrowDown)]);
        assert!(offset > 0.0);
        // The ScrollArea resolves its target *after* laying out this frame, then
        // applies the new content origin on a subsequent paint (including the
        // animated ScrollArea path, even for an instant target).
        for _ in 0..3 {
            run(vec![]);
        }
        let shown = ctx.read_response(id.with(6usize)).unwrap();
        assert_eq!(shown.interact_rect, shown.rect);
        assert_eq!(run(vec![key_event(egui::Key::Enter)]).0, Some(6));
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
