use crate::anim::{self, SpringConfig};
use crate::icons::{paint_moving_glyph, Glyph};
use crate::model::{ColorMode, Glow, PopupConfig, Settings};
use crate::theme::{fade, mix, Palette, RADIUS_CONTROL};
use egui::{
    Align2, Color32, Context, CornerRadius, CursorIcon, Id, Painter, Pos2, Rect, Role, Sense,
    Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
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
    pub material_mode: u32,
    pub opacity: f32,
}

/// As in popup_panel.m.
const GLOW_SECONDS: f64 = 1.5;
const CLAUDE_ORANGE: Color32 = Color32::from_rgb(217, 119, 87);
/// White would be too faint for small words on it.
const ON_ORANGE: Color32 = Color32::from_rgb(38, 18, 10);

pub fn colors(settings: &Settings, system_dark: bool) -> BarColors {
    let rgb = |rgba: [u8; 4]| Color32::from_rgb(rgba[0], rgba[1], rgba[2]);
    let dark = match settings.color_mode {
        ColorMode::Auto => system_dark,
        ColorMode::AutoInverse => !system_dark,
        ColorMode::Light | ColorMode::Custom => false,
        ColorMode::Dark => true,
    };
    let material_mode = match settings.color_mode {
        ColorMode::Custom => 2,
        _ if dark => 1,
        _ => 0,
    };
    let opacity = settings.popup_opacity.clamp(0.35, 1.0);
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
            Color32::from_rgb(28, 31, 36),
            Color32::from_rgb(243, 245, 247),
            CLAUDE_ORANGE,
            ON_ORANGE,
        ),
        _ => (
            Color32::from_rgb(250, 251, 252),
            Color32::from_rgb(27, 30, 35),
            CLAUDE_ORANGE,
            ON_ORANGE,
        ),
    };
    BarColors {
        fill: fade(base, opacity),
        stroke: if luminance(base) < 0.18 {
            Color32::from_white_alpha(48)
        } else {
            Color32::from_black_alpha(32)
        },
        fg,
        accent,
        hover_fg,
        material_mode,
        opacity,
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
                        crate::theme::label_font(cfg.font_size),
                        Color32::WHITE,
                    )
                    .size()
                    .x
            })
        })
    }
}

/// The light that runs once round the edge, for the preview. AppKit draws the real one.
fn paint_glow(painter: &Painter, rect: Rect, radius: f32, glow: Glow, progress: f32) {
    const TAIL: f32 = 0.45;
    const STEPS: usize = 180;
    let colors = glow.colors();
    if colors.is_empty() || !(0.0..1.0).contains(&progress) {
        return;
    }
    let rect = rect.shrink(0.75);
    let corner = radius.clamp(0.0, rect.size().min_elem() / 2.0);
    let arc = std::f32::consts::FRAC_PI_2 * corner;
    let (w, h) = (rect.width() - 2.0 * corner, rect.height() - 2.0 * corner);
    let total = 2.0 * (w + h) + 4.0 * arc;
    // Clockwise from the left end of the top edge.
    let point = |at: f32| {
        let mut left = at.rem_euclid(1.0) * total;
        let (l, r) = (rect.left() + corner, rect.right() - corner);
        let (t, b) = (rect.top() + corner, rect.bottom() - corner);
        let sides = [
            (Pos2::new(l, rect.top()), Vec2::RIGHT, w, Pos2::new(r, t)),
            (Pos2::new(rect.right(), t), Vec2::DOWN, h, Pos2::new(r, b)),
            (Pos2::new(r, rect.bottom()), Vec2::LEFT, w, Pos2::new(l, b)),
            (Pos2::new(rect.left(), b), Vec2::UP, h, Pos2::new(l, t)),
        ];
        for (from, along, length, center) in sides {
            if left <= length {
                return from + along * left;
            }
            left -= length;
            if left <= arc {
                let turn = left / corner.max(0.01);
                let out = Vec2::new(along.y, -along.x);
                return center + (out * turn.cos() + along * turn.sin()) * corner;
            }
            left -= arc;
        }
        sides[0].0
    };
    let shown = (progress / 0.1).min((1.0 - progress) / 0.22).min(1.0);
    let head = progress * 1.15;
    for step in 0..STEPS {
        let back = step as f32 / STEPS as f32;
        if back >= TAIL {
            break;
        }
        let along = 1.0 - back / TAIL;
        let place = along * (colors.len() - 1) as f32;
        let index = (place as usize).min(colors.len().saturating_sub(2));
        let rgb = |i: usize| Color32::from_rgb(colors[i][0], colors[i][1], colors[i][2]);
        let color = mix(rgb(index), rgb(index + 1), place - index as f32);
        let strength = shown * (along * 1.6).min(1.0);
        let line = [point(head - back), point(head - back - 1.0 / STEPS as f32)];
        painter.line_segment(line, Stroke::new(4.5, fade(color, strength * 0.20)));
        painter.line_segment(line, Stroke::new(1.5, fade(color, strength)));
    }
}

/// How icons answer the pointer in a preview: as in the real bar, which AppKit draws.
#[derive(Clone, Copy)]
struct Lens {
    magnify: bool,
    /// The bar sits below the text, so icons rise downwards.
    below: bool,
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
    preview_id: Option<Id>,
    lens: Lens,
) {
    let radius = CornerRadius::same(cfg.corner_radius.round() as u8);
    let shadow = egui::epaint::Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha((64.0 * alpha) as u8),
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
    let button_rects: Vec<Rect> = {
        let mut left = bar_rect.left();
        layout
            .widths
            .iter()
            .map(|&width| {
                let r = Rect::from_min_size(
                    Pos2::new(left, bar_rect.top()),
                    Vec2::new(width, bar_rect.height()),
                );
                left += width;
                r
            })
            .collect()
    };

    // Without names, icons swell with the distance to the pointer and rise past the glass.
    let magnify = lens.magnify && !reduce_motion;
    let slot = bar_rect.width() / items.len().max(1) as f32;
    let swollen = |center: f32| -> f32 {
        let Some(id) = preview_id.filter(|_| magnify && !layout.labels) else {
            return 0.0;
        };
        let ctx = painter.ctx();
        let over = hover_index.is_some();
        let presence = anim::spring_value(
            ctx,
            id.with("lens"),
            f32::from(over),
            SpringConfig::SNAPPY,
            false,
        );
        let now = ctx.input(|i| i.pointer.hover_pos()).filter(|_| over);
        let x = ctx.data_mut(|data| {
            let last = data.get_temp_mut_or(id.with("lens-x"), center);
            *last = now.map_or(*last, |pos| pos.x);
            *last
        });
        presence.clamp(0.0, 1.0) * crate::mac::lens_weight((x - center) / slot.max(1.0))
    };
    let peak = (slot * 0.92 / cfg.icon_side.max(1.0)).clamp(1.0, 1.5);
    let outward = if lens.below { 1.0 } else { -1.0 };
    let rise = (bar_rect.height() * 0.25).round();
    let grow = |mut rect: Rect, by: f32| {
        if lens.below {
            rect.max.y += by;
        } else {
            rect.min.y -= by;
        }
        rect
    };

    // Shared sliding highlight pill across buttons when previewing interactively.
    let hovered_target = hover_index.filter(|&i| items.get(i).is_some_and(|item| item.enabled));
    if let Some(pid) = preview_id {
        let pill_alpha = anim::spring_value(
            painter.ctx(),
            pid.with("pill-alpha"),
            f32::from(hovered_target.is_some()),
            SpringConfig::SNAPPY,
            reduce_motion,
        )
        .clamp(0.0, 1.0);
        if let Some(idx) = hovered_target {
            let target_rect = button_rects[idx];
            let inset = Vec2::new(2.0_f32.min(target_rect.width() / 4.0), 3.0);
            let pill_rect = target_rect.shrink2(inset);
            let snap_pos = reduce_motion || pill_alpha <= 0.03;
            let x = anim::spring_value(
                painter.ctx(),
                pid.with("pill-x"),
                pill_rect.center().x - bar_rect.left(),
                SpringConfig::SNAPPY,
                snap_pos,
            );
            let w = anim::spring_value(
                painter.ctx(),
                pid.with("pill-w"),
                pill_rect.width(),
                SpringConfig::SNAPPY,
                snap_pos,
            );
            painter
                .ctx()
                .data_mut(|d| d.insert_temp(pid.with("last-pill"), (x, w, pill_rect.height())));
            let pill = Rect::from_center_size(
                Pos2::new(bar_rect.left() + x, pill_rect.center().y),
                Vec2::new(w.max(2.0), pill_rect.height()),
            );
            let pill = grow(pill, rise * swollen(target_rect.center().x));
            painter.rect_filled(
                pill,
                CornerRadius::same((cfg.corner_radius - 3.0).round().max(2.0) as u8),
                fade(colors.accent, alpha * pill_alpha),
            );
        } else if pill_alpha > 0.02 {
            if let Some((x, w, h)) = painter
                .ctx()
                .data(|d| d.get_temp::<(f32, f32, f32)>(pid.with("last-pill")))
            {
                let pill = Rect::from_center_size(
                    Pos2::new(bar_rect.left() + x, bar_rect.center().y),
                    Vec2::new(w.max(2.0), h),
                );
                painter.rect_filled(
                    pill,
                    CornerRadius::same((cfg.corner_radius - 3.0).round().max(2.0) as u8),
                    fade(colors.accent, alpha * pill_alpha),
                );
            }
        }
    }

    for (index, (item, &button)) in items.iter().zip(&button_rects).enumerate() {
        let width = button.width();
        let hovered = hovered_target == Some(index);
        let hover = if reduce_motion {
            if hovered {
                1.0
            } else {
                0.0
            }
        } else {
            anim::spring_value(
                painter.ctx(),
                painter.layer_id().id.with(("popbar-hover", index)),
                f32::from(hovered),
                SpringConfig::SNAPPY,
                false,
            )
            .clamp(0.0, 1.0)
        };
        if preview_id.is_none() && hover > 0.01 {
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
                crate::theme::label_font(cfg.font_size),
                ink,
            );
            job.wrap.max_width = (width - side - cfg.label_gap - 2.0 * cfg.padding).max(0.0);
            job.wrap.max_rows = 1;
            painter.layout_job(job)
        });
        let gap = if label.is_some() { cfg.label_gap } else { 0.0 };
        let origin =
            button.center().x - (side + gap + label.as_ref().map_or(0.0, |g| g.size().x)) / 2.0;
        let rest = Rect::from_center_size(
            Pos2::new(origin + side / 2.0, button.center().y),
            Vec2::splat(side),
        );
        let icon = Rect::from_center_size(
            rest.center() - Vec2::new(0.0, hover),
            Vec2::splat(side * (1.0 + if magnify { 0.16 } else { 0.05 } * hover)),
        );
        let icon = if magnify && !layout.labels && preview_id.is_some() {
            let weight = swollen(button.center().x);
            Rect::from_center_size(
                rest.center() + Vec2::new(0.0, outward * rise * 0.5 * weight),
                Vec2::splat(side * (1.0 + (peak - 1.0) * weight)),
            )
        } else {
            icon
        };
        paint_moving_glyph(painter, rest, icon, item.glyph, ink);
        if let Some(galley) = label {
            // The label holds still while its icon lifts.
            let anchor = Pos2::new(rest.right() + gap, button.center().y);
            painter.galley(
                Align2::LEFT_CENTER.anchor_size(anchor, galley.size()).min,
                galley,
                ink,
            );
        }
    }
}

const COLUMN_TITLES: [&str; 3] = ["查阅", "编辑", "打开与发送"];
const COLS: usize = COLUMN_TITLES.len();
const CELLS: usize = COLS * COLS;
const HEADER_HEIGHT: f32 = 20.0;
const ROW_HEIGHT: f32 = 32.0;
const ROW_GAP: f32 = 6.0;
/// What a key and a gap grow to when the window has the room.
const ROOMY_HEIGHT: f32 = 44.0;
const ROOMY_GAP: f32 = 8.0;
/// The title band, three rows of keys at their smallest, and the space between them.
pub const DEMO_TRACK_HEIGHT: f32 = HEADER_HEIGHT + 3.0 * ROW_HEIGHT + 2.0 * ROW_GAP;
pub const DEMO_TRACK_GROWTH: f32 = 3.0 * (ROOMY_HEIGHT - ROW_HEIGHT) + 2.0 * (ROOMY_GAP - ROW_GAP);

fn cell_rect(track: Rect, index: usize) -> Rect {
    let slot = Vec2::new((index % COLS) as f32, (index / COLS) as f32);
    let mut rows = track;
    rows.min.y = (rows.min.y + HEADER_HEIGHT).min(rows.max.y);
    // The same gap both ways, or the block reads as rows instead of a grid.
    let grown = ((track.height() - DEMO_TRACK_HEIGHT) / DEMO_TRACK_GROWTH).clamp(0.0, 1.0);
    let gap = Vec2::splat(egui::lerp(ROW_GAP..=ROOMY_GAP, grown));
    let size = ((rows.size() - 2.0 * gap) / COLS as f32).max(Vec2::ZERO);
    Rect::from_min_size(rows.min + slot * (size + gap), size)
}

fn column_title_rect(track: Rect, column: usize) -> Rect {
    let first = cell_rect(track, column);
    Rect::from_min_max(
        Pos2::new(first.left(), track.top()),
        Pos2::new(
            first.right(),
            (track.top() + HEADER_HEIGHT).min(track.bottom()),
        ),
    )
}

/// Captions start where the straight part of a key's edge does, not at its round corner.
const TITLE_INSET: f32 = 2.0;
/// A key's face: glyph, gap and label, centred together.
const KEY_GLYPH: f32 = 16.0;
const KEY_GAP: f32 = 7.0;

/// The body of a command that cannot run right now: a recess, not a raised key.
fn idle_key(pal: &Palette) -> Color32 {
    fade(pal.text, if pal.dark { 0.03 } else { 0.025 })
}

fn hover_opacity(ctx: &Context, id: Id, hovered: bool, instant: bool) -> f32 {
    anim::spring_value(ctx, id, f32::from(hovered), SpringConfig::SNAPPY, instant).clamp(0.0, 1.0)
}

fn wake_lift(ctx: &Context, id: Id, ready: bool, index: usize, reduced: bool) -> f32 {
    #[derive(Clone, Copy)]
    struct Wake {
        ready: bool,
        started: Option<f64>,
    }
    let now = ctx.input(|i| i.time);
    let prev = ctx.data(|d| d.get_temp::<Wake>(id));
    if reduced {
        ctx.data_mut(|d| {
            d.insert_temp(
                id,
                Wake {
                    ready,
                    started: None,
                },
            );
        });
        return 0.0;
    }
    let started = match prev {
        None => None,
        Some(w) if !w.ready && ready => Some(now),
        Some(_) if !ready => None,
        Some(w) => w.started,
    };
    let mut active_start = started;
    let lift = if let Some(t0) = started {
        let elapsed = (now - t0) as f32;
        let progress = anim::stagger_progress(elapsed, index, 0.016, 0.13);
        if progress < 1.0 {
            ctx.request_repaint();
            (1.0 - progress) * 2.4
        } else {
            active_start = None;
            0.0
        }
    } else {
        0.0
    };
    ctx.data_mut(|d| {
        d.insert_temp(
            id,
            Wake {
                ready,
                started: active_start,
            },
        );
    });
    lift
}

fn demo_icon_rect(slot: Rect, glyph: Glyph, hover: f32, pressure: f32, reduced: bool) -> Rect {
    if reduced {
        return slot;
    }
    // Follow the artwork: peer through the lens, follow a link, slide a page
    // into the clipboard, send an envelope. The slot itself never moves.
    let direction = match glyph {
        Glyph::Search => Vec2::new(-1.25, -1.75),
        Glyph::Link | Glyph::Copy => Vec2::new(1.5, -1.75),
        Glyph::Mail | Glyph::Folder => Vec2::new(2.0, -1.0),
        Glyph::Paste => Vec2::new(0.0, 1.5),
        Glyph::Spelling => Vec2::new(1.5, 0.0),
        _ => Vec2::new(0.0, -1.5),
    };
    let travel = egui::emath::easing::quadratic_out(hover) * (1.0 - pressure);
    slot.shrink(0.85 * pressure)
        .translate(direction * travel + Vec2::new(0.0, 0.75 * pressure))
}

fn disabled_hint(item: &BarItem) -> &'static str {
    if item.enabled {
        // The selection fits; it is the whole command surface that is inactive.
        return "选中文字并激活命令后即可使用";
    }
    match item.glyph {
        Glyph::Link => "选中网址后可打开链接",
        Glyph::Mail => "选中电子邮箱地址后可写邮件",
        Glyph::Folder => "选中文件路径后可在访达中显示",
        Glyph::Book => "选中不超过 120 个字符的词语后可查词",
        Glyph::Spelling => "选中含文字的短语（最多 120 个字符），而非网址、邮箱或路径",
        Glyph::Paste => "先在编辑区选中要替换的文字",
        _ => "先在编辑区选中文字",
    }
}

fn copy_stroke(ctx: &Context, id: Id, confirmed: bool, reduced: bool) -> f32 {
    // Trace on the rising edge only. During the hold this returns 1 without
    // waking another frame; expiration restores the original glyph immediately.
    ctx.animate_bool_with_time(
        id,
        confirmed,
        if confirmed && !reduced { 0.13 } else { 0.0 },
    )
}

fn navigate(ui: &Ui, items: &[BarItem], id: Id) {
    use egui::Key::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp};
    let focused = ui.memory(|m| (0..items.len()).find(|&i| m.has_focus(id.with(i))));
    let Some(from) = focused else { return };
    let step = ui.input_mut(|input| {
        [
            (ArrowLeft, (-1, 0)),
            (ArrowRight, (1, 0)),
            (ArrowUp, (0, -1)),
            (ArrowDown, (0, 1)),
        ]
        .into_iter()
        .find(|(key, _)| input.consume_key(egui::Modifiers::NONE, *key))
        .map(|(_, step)| step)
    });
    if let Some((dx, dy)) = step {
        // Arrow keys stay on their spatial axis, including at the edges. Tab
        // keeps egui's row-major reading order across the three groups.
        let (row, col) = ((from / COLS) as i32, (from % COLS) as i32);
        let next = (1..=COLS as i32)
            .map(|n| {
                let r = (row + n * dy).rem_euclid(COLS as i32) as usize;
                let c = (col + n * dx).rem_euclid(COLS as i32) as usize;
                r * COLS + c
            })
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
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let painter = ui.painter().with_clip_rect(track);
    let clip = painter.clip_rect();
    // The shade a key casts may leave the track, but never the page's own viewport.
    let grid = ui
        .painter()
        .with_clip_rect(ui.clip_rect().intersect(track.expand(8.0)));
    // Group captions only. No dividers and no per-group accent marks: the
    // three columns are read from alignment and whitespace alone.
    for (column, title) in COLUMN_TITLES.iter().enumerate() {
        let header = column_title_rect(track, column);
        if header.intersects(clip) {
            painter.text(
                Pos2::new(header.left() + TITLE_INSET, header.top() + 7.0),
                Align2::LEFT_CENTER,
                *title,
                crate::theme::caption_font(crate::theme::TEXT_CAPTION),
                mix(pal.weak, pal.text, 0.35),
            );
        }
    }
    if interactive {
        navigate(ui, items, id);
    }

    let mut result = BarResponse::default();
    for (index, item) in items.iter().enumerate() {
        let button = cell_rect(track, index);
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
        let is_copy = matches!(item.glyph, Glyph::Copy);
        let confirmed = ready && is_copy && copied == Some(index);
        let title = if confirmed { "已拷贝" } else { &item.title };
        response.widget_info(|| WidgetInfo::labeled(Role::Button, ready, title));
        let focused = ready && response.has_focus();
        if focused && response.gained_focus() && !clip.contains_rect(button) {
            response.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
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
        if !hit.is_positive() {
            continue;
        }
        let painter = painter.with_clip_rect(button);
        let pointer_inside = pointer.is_some_and(|pos| hit.contains(pos));
        if ready {
            let key = crate::theme::surface(button, RADIUS_CONTROL, pal.glass_card, 5.0, pal);
            grid.add(key);
            // The pointer carries a small light over the keys, brightest on the nearest one.
            if let Some(pointer) = pointer.filter(|pos| !reduced && track.contains(*pos)) {
                if button.expand(70.0).contains(pointer) {
                    let light = fade(pal.accent, if pal.dark { 0.13 } else { 0.10 });
                    let inside = button.shrink(1.0);
                    let corner = f32::from(RADIUS_CONTROL) - 1.0;
                    let reach = Vec2::splat(92.0);
                    painter.add(crate::theme::glow_in(inside, corner, pointer, reach, light));
                }
            }
        } else {
            painter.rect_filled(button, RADIUS_CONTROL, idle_key(pal));
        }
        let hovered = ready && pointer_inside && response.hovered();
        let pressed = (hovered && response.is_pointer_button_down_on())
            || (ready && response.clicked() && !response.clicked_by(egui::PointerButton::Primary));
        // Depress on the input frame and ease back on release; neither the hit
        // rectangle, the text origin nor the keyboard focus ring is animated.
        let pressure = ui.ctx().animate_bool_with_time(
            id.with((index, "press")),
            pressed,
            if reduced || pressed || !ready {
                0.0
            } else {
                0.075
            },
        );
        let opacity = hover_opacity(
            ui.ctx(),
            id.with((index, "tint")),
            hovered || pressed,
            reduced || pressed || !ready,
        )
        .max(pressure);
        if opacity > 0.0 {
            // It is ink at low alpha, so it reads the same on glass and on a solid window.
            let strength = if pressed { 0.11 } else { 0.07 };
            painter.rect_filled(button, RADIUS_CONTROL, fade(pal.text, strength * opacity));
        }
        if hovered {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            if let Some(shortcut) = item.shortcut {
                response.on_hover_text(shortcut);
            }
        } else if !ready && pointer_inside && response.contains_pointer() {
            // Unavailable cells sense hover but never click or take focus. A
            // disabled parent Ui needs egui's disabled-tooltip route instead.
            if response.enabled() {
                response.on_hover_text(disabled_hint(item));
            } else {
                response.on_disabled_hover_text(disabled_hint(item));
            }
        }
        if focused {
            painter.rect_stroke(
                button.shrink(0.5),
                RADIUS_CONTROL,
                Stroke::new(1.5, pal.accent),
                StrokeKind::Inside,
            );
        }

        // Centre on the resting name: a passing 已拷贝 must not shift the face. One weight
        // whether or not the command can run, so waking up moves nothing either.
        let font = crate::theme::label_font(crate::theme::TEXT_LABEL);
        let name = painter
            .layout_no_wrap(item.title.clone(), font.clone(), pal.text)
            .size()
            .x;
        let (side, gap) = (KEY_GLYPH, KEY_GAP);
        let icon_slot = Rect::from_min_size(
            Pos2::new(
                button.center().x - (side + gap + name) / 2.0,
                button.center().y - side * 0.5,
            ),
            Vec2::splat(side),
        );
        let wake = wake_lift(ui.ctx(), id.with((index, "wake")), ready, index, reduced);
        let ink = if ready { pal.text } else { pal.weak };
        // The action this selection calls for has its whole key tinted. Availability
        // comes from the caller, not column order.
        let matched = ready && matches!(item.glyph, Glyph::Link | Glyph::Folder | Glyph::Mail);
        if matched {
            let lens_scale = anim::spring_value(
                ui.ctx(),
                id.with((index, "lens-pop")),
                1.0,
                SpringConfig::BOUNCY,
                reduced,
            )
            .clamp(0.0, 1.0);
            painter.rect_filled(button, RADIUS_CONTROL, fade(pal.accent_soft, lens_scale));
        } else if !reduced {
            let _ = anim::spring_value(
                ui.ctx(),
                id.with((index, "lens-pop")),
                0.0,
                SpringConfig::SNAPPY,
                true,
            );
        }
        let stroke = if is_copy {
            copy_stroke(ui.ctx(), id.with((index, "copied")), confirmed, reduced)
        } else {
            0.0
        };
        if confirmed {
            // Subtle expanding ring halo drawn as a path so it stays distinct from contextual circle lenses.
            if !reduced && stroke < 0.99 {
                let r = 8.0 + 6.5 * stroke;
                let ring_alpha = (1.0 - stroke) * 0.42;
                let pts: Vec<Pos2> = (0..=24)
                    .map(|k| {
                        let a = std::f32::consts::TAU * (k as f32 / 24.0);
                        let (s, c) = a.sin_cos();
                        icon_slot.center() + Vec2::new(c * r, s * r)
                    })
                    .collect();
                painter.add(egui::Shape::line(
                    pts,
                    Stroke::new(1.2, fade(pal.accent, ring_alpha)),
                ));
            }
            // Ink the short downstroke immediately, then draw the long upstroke
            // without inheriting the preceding hover/press displacement.
            let p = |x, y| icon_slot.min + Vec2::new(x, y) * side;
            let elbow = p(0.38, 0.78);
            let tip = elbow.lerp(p(0.90, 0.20), egui::emath::easing::quadratic_out(stroke));
            painter.add(egui::Shape::line(
                vec![p(0.10, 0.50), elbow, tip],
                Stroke::new(2.0, pal.accent),
            ));
        } else {
            let icon = demo_icon_rect(icon_slot, item.glyph, opacity, pressure, reduced)
                .translate(Vec2::new(0.0, wake));
            paint_moving_glyph(
                &painter,
                icon_slot,
                icon,
                item.glyph,
                if matched { pal.accent } else { ink },
            );
        }
        painter.text(
            Pos2::new(icon_slot.right() + gap, button.center().y),
            Align2::LEFT_CENTER,
            title,
            font,
            ink,
        );
    }
    result
}

/// Center the settings preview in its well without spilling outside it.
#[allow(dead_code)]
pub fn paint_preview(
    painter: &Painter,
    area: Rect,
    settings: &Settings,
    items: &[BarItem],
    system_dark: bool,
) {
    paint_preview_with_hover(painter, area, settings, items, system_dark, None, None);
}

/// Interactive preview that smoothly morphs metrics/colors and lets the user
/// test hover pill gliding across buttons right inside Settings -> Appearance.
pub fn paint_preview_interactive(
    ui: &mut Ui,
    area: Rect,
    settings: &Settings,
    items: &[BarItem],
    system_dark: bool,
) {
    if items.is_empty() {
        return;
    }
    let ctx = ui.ctx();
    let instant = crate::mac::reduce_motion();
    let id = Id::unique("settings-live-preview");
    let target_cfg = PopupConfig::update(settings.popup_size);
    let mut smoothed = settings.clone();
    smoothed.popup_size = anim::spring_value(
        ctx,
        id.with("size"),
        settings.popup_size,
        SpringConfig::SMOOTH,
        instant,
    )
    .clamp(0.0, 1.0);
    smoothed.popup_opacity = anim::spring_value(
        ctx,
        id.with("opacity"),
        settings.popup_opacity,
        SpringConfig::SMOOTH,
        instant,
    )
    .clamp(0.35, 1.0);
    let target_colors = colors(&smoothed, system_dark);
    let mut animated_colors = target_colors;
    animated_colors.fill = anim::spring_color(
        ctx,
        id.with("fill"),
        target_colors.fill,
        SpringConfig::SMOOTH,
        instant,
    );
    animated_colors.fg = anim::spring_color(
        ctx,
        id.with("fg"),
        target_colors.fg,
        SpringConfig::SMOOTH,
        instant,
    );
    animated_colors.accent = anim::spring_color(
        ctx,
        id.with("accent"),
        target_colors.accent,
        SpringConfig::SMOOTH,
        instant,
    );
    animated_colors.hover_fg = anim::spring_color(
        ctx,
        id.with("hover-fg"),
        target_colors.hover_fg,
        SpringConfig::SMOOTH,
        instant,
    );

    let mut cfg = target_cfg;
    cfg.button_height = anim::spring_value(
        ctx,
        id.with("bh"),
        target_cfg.button_height,
        SpringConfig::SMOOTH,
        instant,
    )
    .max(20.0);
    cfg.corner_radius = anim::spring_value(
        ctx,
        id.with("cr"),
        target_cfg.corner_radius,
        SpringConfig::SMOOTH,
        instant,
    )
    .max(4.0);
    let cap = (area.width() - 16.0).max(4.0);
    if smoothed.show_labels {
        let natural = RowLayout::for_preview(ctx, &cfg, items, true, f32::INFINITY)
            .size
            .x;
        cfg = cfg.scaled((cap / natural).clamp(0.78, 1.0));
    }
    let layout = RowLayout::for_preview(ctx, &cfg, items, smoothed.show_labels, cap);
    let rect = Rect::from_center_size(area.center(), layout.size);

    let hover_index = ctx
        .input(|i| i.pointer.hover_pos())
        .filter(|pos| area.contains(*pos) && rect.contains(*pos))
        .and_then(|pos| {
            let mut left = rect.left();
            layout.widths.iter().position(|&w| {
                let hit = pos.x >= left && pos.x < left + w;
                left += w;
                hit
            })
        });
    if hover_index.is_some() {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }
    paint_contents(
        &ui.painter_at(area),
        rect,
        &cfg,
        items,
        &animated_colors,
        &layout,
        1.0,
        hover_index,
        Some(id),
        Lens {
            magnify: settings.magnify,
            below: settings.popup_under,
        },
    );

    // Run it when another kind is chosen and when the pointer comes to the bar.
    if instant || settings.glow == Glow::Off {
        return;
    }
    let now = ctx.input(|i| i.time);
    let over = hover_index.is_some();
    let start = ctx.data_mut(|data| {
        let seen: &mut (Glow, bool, f64) =
            data.get_temp_mut_or(id.with("glow"), (settings.glow, over, now));
        if seen.0 != settings.glow || (over && !seen.1) {
            seen.2 = now;
        }
        (seen.0, seen.1) = (settings.glow, over);
        seen.2
    });
    let progress = ((now - start) / GLOW_SECONDS) as f32;
    if progress < 1.0 {
        paint_glow(
            &ui.painter_at(area),
            rect,
            cfg.corner_radius,
            settings.glow,
            progress,
        );
        ctx.request_repaint();
    }
}

#[allow(dead_code)]
fn paint_preview_with_hover(
    painter: &Painter,
    area: Rect,
    settings: &Settings,
    items: &[BarItem],
    system_dark: bool,
    hover_index: Option<usize>,
    preview_id: Option<Id>,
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
        hover_index,
        preview_id,
        Lens {
            magnify: settings.magnify,
            below: settings.popup_under,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commands() -> [BarItem; CELLS] {
        use crate::model::ActionId::*;
        [
            Search, Cut, OpenLink, Lookup, Copy, RevealFile, Spelling, Paste, Mail,
        ]
        .map(|action| BarItem {
            title: action.title().into(),
            glyph: action.into(),
            enabled: true,
            shortcut: action.shortcut(),
        })
    }

    /// Whether a rectangle is the tint that marks a command this selection calls for.
    fn is_lens(items: &[BarItem], track: Rect, r: &egui::epaint::RectShape, pal: &Palette) -> bool {
        r.fill != Color32::TRANSPARENT
            && r.fill != idle_key(pal)
            && items.iter().enumerate().any(|(i, item)| {
                matches!(item.glyph, Glyph::Mail | Glyph::Folder | Glyph::Link)
                    && cell_rect(track, i) == r.rect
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
        assert_eq!(labels.len(), COLS + CELLS);
        let (titles, commands) = labels.split_at(COLS);
        for (column, (label, clip)) in titles.iter().enumerate() {
            let header = column_title_rect(track, column);
            let text = Rect::from_min_size(label.pos, label.galley.size());
            assert_eq!(label.galley.text(), ["查阅", "编辑", "打开与发送"][column]);
            assert_eq!(
                label.galley.job.sections[0].format.font_id,
                crate::theme::caption_font(crate::theme::TEXT_CAPTION)
            );
            assert!(clip.contains_rect(text) && header.contains_rect(text));
            assert!(text.bottom() < cell_rect(track, column).top());
            assert!((text.left() - header.left() - TITLE_INSET).abs() <= 1.0);
        }
        for (i, (label, clip)) in commands.iter().enumerate() {
            let rect = ctx.read_response(id.with(i)).unwrap().rect;
            assert_eq!(rect, cell_rect(track, i));
            assert!((rect.height() - ROW_HEIGHT).abs() < 0.01);
            assert_eq!(rect.size(), cell_rect(track, 0).size());
            assert!(track.contains_rect(rect));
            if i % COLS != 0 {
                assert!(cell_rect(track, i - 1).right() < rect.left());
            }
            if i >= COLS {
                assert!(cell_rect(track, i - COLS).bottom() < rect.top());
            }
            assert_eq!(label.galley.text(), items[i].title);
            assert!(clip.contains_rect(Rect::from_min_size(label.pos, label.galley.size())));
            // Glyph, gap and label are centred as one group.
            let face = KEY_GLYPH + KEY_GAP + label.galley.size().x;
            let middle = label.pos.x - KEY_GLYPH - KEY_GAP + face / 2.0;
            assert!((middle - rect.center().x).abs() <= 1.0);
        }
    }

    #[test]
    fn waking_a_command_moves_neither_its_glyph_nor_its_label() {
        let ctx = Context::default();
        crate::theme::install_fonts(&ctx);
        let track = Rect::from_min_size(Pos2::new(16.0, 16.0), Vec2::new(440.0, DEMO_TRACK_HEIGHT));
        let items = commands();
        let labels = |active| {
            let mut frame = ctx.run_ui(Default::default(), |ui| {
                let pal = crate::theme::main_palette(&ctx);
                show_demo(ui, track, &items, &pal, active, Id::unique("wake"), None);
            });
            frame.textures_delta.clear();
            let texts = frame.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((t.pos, t.galley.size())),
                _ => None,
            });
            texts.collect::<Vec<_>>()
        };
        assert_eq!(labels(false), labels(true));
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
        assert!(focus(7)); // skip 4, stay under 编辑
        assert_eq!(run(Some(ArrowRight), true), None);
        assert!(focus(8));
        assert_eq!(run(Some(ArrowRight), true), None);
        assert!(focus(6)); // wrap within the same row
        assert_eq!(run(Some(ArrowRight), true), None);
        assert!(focus(7));
        assert_eq!(run(Some(ArrowUp), true), None);
        assert!(focus(1));
        assert_eq!(run(Some(ArrowRight), true), None);
        assert!(focus(1)); // buttons 0 and 2 are disabled; never jump diagonally
        assert_eq!(run(Some(ArrowLeft), true), None);
        assert!(focus(1));
        assert_eq!(run(Some(Tab), true), None);
        assert!(focus(3));
        assert_eq!(run(Some(Space), true), Some(3));
        assert_eq!(run(Some(Enter), false), None);
        assert!(!focus(3));
    }

    #[test]
    fn focus_is_an_outline_and_disabled_ink_stays_legible_in_both_themes() {
        let track = Rect::from_min_size(Pos2::new(16.0, 16.0), Vec2::new(360.0, DEMO_TRACK_HEIGHT));
        let mut items = commands();
        items[1].enabled = false;
        let id = Id::unique("grid-contrast");
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let ctx = Context::default();
            ctx.set_theme(theme);
            crate::theme::install_fonts(&ctx);
            let pal = crate::theme::main_palette(&ctx);
            let mut frame = ctx.run_ui(Default::default(), |ui| {
                ui.memory_mut(|m| m.request_focus(id.with(0usize)));
                show_demo(ui, track, &items, &pal, true, id, None);
            });
            frame.textures_delta.clear();
            let cell = cell_rect(track, 0);
            let surfaces: Vec<_> = frame
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Rect(r)
                        if track.contains_rect(r.rect) && r.rect.width() > cell.width() / 2.0 =>
                    {
                        Some(r)
                    }
                    _ => None,
                })
                .collect();
            // Besides disabled recesses and contextual tints, focus is only an outline.
            let surfaces: Vec<_> = surfaces
                .into_iter()
                .filter(|r| r.fill != idle_key(&pal) && !is_lens(&items, track, r, &pal))
                .collect();
            assert_eq!(surfaces.len(), 1);
            assert_eq!(surfaces[0].rect, cell.shrink(0.5));
            assert_eq!(surfaces[0].fill, Color32::TRANSPARENT);
            assert_eq!(surfaces[0].stroke, Stroke::new(1.5, pal.accent));
            let ink = |index: usize| {
                frame
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == items[index].title => {
                            Some(t.galley.job.sections[0].format.color)
                        }
                        _ => None,
                    })
                    .unwrap()
            };
            let luminance = |color: Color32| {
                let c = egui::Rgba::from(color);
                0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b()
            };
            let contrast = |fg: Color32| {
                let a = luminance(fg);
                let b = luminance(pal.window_bg);
                (a.max(b) + 0.05) / (a.min(b) + 0.05)
            };
            assert_eq!(ink(0), pal.text);
            let disabled = contrast(ink(1));
            assert!(
                disabled >= 4.5 && contrast(ink(0)) > disabled * 1.5,
                "{theme:?}: disabled contrast = {disabled}"
            );
        }
    }

    #[test]
    fn hover_and_press_tint_only_the_current_hit_without_moving_it() {
        let ctx = Context::default();
        crate::theme::install_fonts(&ctx);
        let id = Id::unique("pointer-grid");
        let mut items = commands();
        items[2].enabled = false;
        let track = Rect::from_min_size(Pos2::new(20.0, 42.0), Vec2::new(510.0, DEMO_TRACK_HEIGHT));
        let a = cell_rect(track, 0);
        let b = cell_rect(track, 1);
        let disabled = cell_rect(track, 2).center();
        let gap = Pos2::new((a.right() + b.left()) * 0.5, a.center().y);
        let run = |time, pos, pressed: Option<bool>| {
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
                        None,
                    )
                    .clicked;
                },
            );
            frame.textures_delta.clear();
            // The glyph may depress; no label or hit rectangle follows it.
            for (index, item) in items.iter().enumerate() {
                let rect = cell_rect(track, index);
                assert_eq!(ctx.read_response(id.with(index)).unwrap().rect, rect);
                let text = frame
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == item.title => Some(t),
                        _ => None,
                    })
                    .unwrap();
                let face = KEY_GLYPH + KEY_GAP + text.galley.size().x;
                let expected_x = rect.center().x - face / 2.0 + KEY_GLYPH + KEY_GAP;
                assert!((text.pos.x - expected_x).abs() <= 0.51);
            }
            let tints: Vec<_> = frame
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Rect(r)
                        if track.contains_rect(r.rect)
                            && r.rect.width() > a.width() / 2.0
                            && r.fill != Color32::TRANSPARENT
                            && r.fill != idle_key(&crate::theme::main_palette(&ctx))
                            && !is_lens(&items, track, r, &crate::theme::main_palette(&ctx)) =>
                    {
                        Some((r.rect, r.fill))
                    }
                    _ => None,
                })
                .collect();
            (clicked, tints)
        };
        assert_eq!(run(0.0, gap, None), (None, vec![])); // resting keys carry no tint
        let pal = crate::theme::main_palette(&ctx);
        run(0.01, a.center(), None); // the wash leaves rest gently, not with a jump
        let (_, tints) = run(0.018, a.center(), None);
        assert_eq!(tints.len(), 1);
        assert_eq!(tints[0].0, a);
        let (clicked, tints) = run(0.02, b.center(), Some(true));
        assert_eq!(clicked, None);
        assert!(tints.contains(&(b, fade(pal.text, 0.11))));
        assert!(tints.iter().all(|(rect, _)| *rect == a || *rect == b)); // no sliding tint
        assert_eq!(run(0.03, b.center(), Some(false)).0, Some(1));
        assert_eq!(run(0.04, disabled, Some(true)).0, None);
        assert_eq!(run(0.05, disabled, Some(false)).0, None);
        for i in 1..=10 {
            run(0.05 + f64::from(i) * 0.02, gap, None);
        }
        assert_eq!(run(0.3, gap, None), (None, vec![]));
        let heading = column_title_rect(track, 1).center();
        assert_eq!(run(0.31, heading, Some(true)), (None, vec![]));
        assert_eq!(run(0.32, heading, Some(false)), (None, vec![]));
        // Dispatch uses the incoming row-major position, not an enum or a column-major index.
        for (index, item) in items.iter().enumerate() {
            let center = cell_rect(track, index).center();
            let t = 1.0 + index as f64;
            assert_eq!(run(t, center, Some(true)).0, None);
            assert_eq!(
                run(t + 0.01, center, Some(false)).0,
                item.enabled.then_some(index)
            );
        }
    }

    #[test]
    fn reduce_motion_snaps_an_in_flight_tint_both_ways() {
        let ctx = Context::default();
        let id = Id::unique("hover-alpha");
        let sample = |time, hovered, reduced| {
            let mut opacity = 0.0;
            let mut frame = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |_| {
                    opacity = hover_opacity(&ctx, id, hovered, reduced);
                },
            );
            frame.textures_delta.clear();
            opacity
        };
        assert_eq!(sample(0.0, false, false), 0.0);
        let mid = sample(0.016, true, false);
        assert!(mid > 0.0 && mid < 1.0);
        assert_eq!(sample(0.032, true, true), 1.0);
        assert_eq!(sample(0.048, false, true), 0.0);
    }

    #[test]
    fn narrow_chinese_labels_fit_and_only_copy_changes_then_restores() {
        let ctx = Context::default();
        crate::theme::install_fonts(&ctx);
        let items = commands();
        let copy = items
            .iter()
            .position(|i| matches!(i.glyph, Glyph::Copy))
            .unwrap();
        let track = Rect::from_min_size(Pos2::new(16.0, 16.0), Vec2::new(360.0, DEMO_TRACK_HEIGHT));
        let paint = |copied| {
            let mut frame = ctx.run_ui(Default::default(), |ui| {
                show_demo(
                    ui,
                    track,
                    &items,
                    &crate::theme::main_palette(&ctx),
                    true,
                    Id::unique("copied-test"),
                    copied,
                );
            });
            frame.textures_delta.clear();
            frame.shapes
        };
        let before = paint(None);
        let after = paint(Some(copy));
        let restored = paint(None);
        for (i, item) in items.iter().enumerate() {
            let cell = cell_rect(track, i);
            // Assign by the shape's own geometry: a clipped painter reports the
            // whole track as its clip rect, whose centre can land in any cell.
            let bounds = |shape: &egui::Shape| match shape {
                egui::Shape::Text(t) => Some(Rect::from_min_size(t.pos, t.galley.size())),
                egui::Shape::Rect(r) => Some(r.rect),
                egui::Shape::Path(p) => Some(Rect::from_points(&p.points)),
                _ => None,
            };
            let in_cell = |shapes: &[egui::epaint::ClippedShape]| {
                shapes
                    .iter()
                    .filter(|s| bounds(&s.shape).is_some_and(|r| cell.contains_rect(r)))
                    .map(|s| s.shape.clone())
                    .collect::<Vec<_>>()
            };
            let original = in_cell(&before);
            let copied = in_cell(&after);
            let label = |shapes: &[egui::Shape]| {
                shapes
                    .iter()
                    .find_map(|s| match s {
                        egui::Shape::Text(t) => Some((
                            t.galley.text().to_owned(),
                            Rect::from_min_size(t.pos, t.galley.size()),
                        )),
                        _ => None,
                    })
                    .unwrap()
            };
            let (title, rect) = label(&original);
            assert_eq!(title, item.title);
            assert!(cell.contains_rect(rect), "{title} exceeds its cell"); // includes 在访达中显示
            if i == copy {
                let (title, rect_after) = label(&copied);
                assert_eq!(title, "已拷贝");
                assert_eq!(rect.min, rect_after.min);
                assert!(cell.contains_rect(rect_after));
                assert!(copied
                    .iter()
                    .any(|s| matches!(s, egui::Shape::Path(p) if p.points.len() == 3)));
            } else {
                assert_eq!(original, copied, "unrelated command changed: {title}");
            }
            assert_eq!(original, in_cell(&restored));
        }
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
        assert!(!ctx.read_response(id.with(6usize)).unwrap().hovered());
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

    #[test]
    fn demo_glyphs_travel_by_meaning_and_reduce_motion_keeps_the_rest_pose() {
        let slot = Rect::from_min_size(Pos2::new(32.0, 24.0), Vec2::splat(16.0));
        let hover = |g| demo_icon_rect(slot, g, 1.0, 0.0, false).center() - slot.center();
        assert!(hover(Glyph::Search).x < 0.0 && hover(Glyph::Search).y < 0.0);
        assert!(hover(Glyph::Mail).x > 0.0 && hover(Glyph::Mail).y < 0.0);
        assert!(hover(Glyph::Paste).y > 0.0);
        for item in commands() {
            assert_eq!(demo_icon_rect(slot, item.glyph, 0.0, 0.0, false), slot);
            assert_eq!(demo_icon_rect(slot, item.glyph, 1.0, 1.0, true), slot);
            let down = demo_icon_rect(slot, item.glyph, 1.0, 1.0, false);
            assert!(down.width() < slot.width() && down.center().y > slot.center().y);
            assert_eq!(down.center().x, slot.center().x);
        }
    }

    #[test]
    fn context_lenses_follow_real_enabled_glyphs_even_when_reordered() {
        let ctx = Context::default();
        crate::theme::install_fonts(&ctx);
        let track = Rect::from_min_size(Pos2::new(16.0, 16.0), Vec2::new(360.0, DEMO_TRACK_HEIGHT));
        let paint = |items: &[BarItem], active, copied| {
            let mut frame = ctx.run_ui(Default::default(), |ui| {
                show_demo(
                    ui,
                    track,
                    items,
                    &crate::theme::main_palette(&ctx),
                    active,
                    Id::unique("context-lens"),
                    copied,
                );
            });
            frame.textures_delta.clear();
            let lenses: Vec<_> = frame
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Rect(r)
                        if is_lens(items, track, r, &crate::theme::main_palette(&ctx)) =>
                    {
                        (0..items.len()).find(|&i| cell_rect(track, i) == r.rect)
                    }
                    _ => None,
                })
                .collect();
            let check = frame
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "已拷贝"));
            (lenses, check)
        };
        let mut items = commands();
        items.rotate_left(2);
        let contextual: Vec<_> = items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                matches!(item.glyph, Glyph::Mail | Glyph::Folder | Glyph::Link).then_some(i)
            })
            .collect();
        assert_eq!(contextual.len(), 3);
        for &i in &contextual {
            items[i].enabled = false;
        }
        assert_eq!(paint(&items, true, None), (vec![], false)); // plain text
        for i in contextual {
            items[i].enabled = true;
            // A stale copy index must not replace the wrong glyph.
            assert_eq!(paint(&items, true, Some(i)), (vec![i], false));
            assert_eq!(paint(&items, false, None), (vec![], false));
            items[i].enabled = false;
        }
    }

    #[test]
    fn copy_trace_advances_once_then_sleeps_and_snaps_on_reduce_or_expiry() {
        let ctx = Context::default();
        let id = Id::unique("copy-trace-clock");
        let sample = |time, confirmed, reduced| {
            let mut value = 0.0;
            let mut frame = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |_| {
                    value = copy_stroke(&ctx, id, confirmed, reduced);
                },
            );
            frame.textures_delta.clear();
            (
                value,
                frame.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
            )
        };
        assert_eq!(sample(0.0, false, false).0, 0.0);
        let start = sample(0.016, true, false).0;
        let mid = sample(0.032, true, false).0;
        assert!(0.0 < start && start < mid && mid < 1.0);
        for i in 3..=14 {
            sample(f64::from(i) * 0.016, true, false);
        }
        assert_eq!(sample(0.25, true, false), (1.0, std::time::Duration::MAX));
        assert_eq!(sample(0.85, false, false).0, 0.0);
        assert_eq!(sample(0.87, true, true).0, 1.0);
        assert_eq!(sample(0.88, false, true).0, 0.0);
    }

    #[test]
    fn unavailable_context_shows_reason_only_inside_its_visible_hit() {
        let ctx = Context::default();
        crate::theme::install_fonts(&ctx);
        ctx.global_style_mut(|s| {
            s.interaction.tooltip_delay = 0.0;
            s.interaction.show_tooltips_only_when_still = false;
            s.animation_time = 0.0;
        });
        let track = Rect::from_min_size(Pos2::new(16.0, 16.0), Vec2::new(360.0, DEMO_TRACK_HEIGHT));
        let mut items = commands();
        let i = items
            .iter()
            .position(|item| matches!(item.glyph, Glyph::Mail))
            .unwrap();
        items[i].enabled = false;
        let mail = cell_rect(track, i);
        let run = |time, events, clip| {
            let mut frame = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_clip_rect(clip);
                    show_demo(
                        ui,
                        track,
                        &items,
                        &crate::theme::main_palette(&ctx),
                        true,
                        Id::unique("hint-clip"),
                        None,
                    );
                },
            );
            frame.textures_delta.clear();
            frame.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("邮箱地址")))
        };
        run(0.0, vec![], track);
        run(0.1, vec![egui::Event::PointerMoved(mail.center())], track);
        assert!(run(0.3, vec![], track));
        let clipped = Rect::from_min_max(track.min, Pos2::new(track.right(), mail.top() + 2.0));
        assert!(!run(0.4, vec![], clipped));
    }
}
