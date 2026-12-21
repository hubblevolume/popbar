//! The entire three-color edit is transient. Only `commit` can change real settings.
use super::{label, minor, parse_rgb};
use crate::{
    anim::{self, SpringConfig},
    bar,
    icons::{paint_glyph, Glyph},
    model::{ColorMode, PopupConfig, Settings},
    theme::Palette,
    widgets,
};
use egui::{
    pos2, vec2, Align2, Color32, CursorIcon, EventFilter, Id, Key, Mesh, Modifiers, Painter, Pos2,
    Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use std::f32::consts::TAU;

const NAMES: [&str; 3] = ["背景", "文字", "高亮"];
// Four points around the actual 120pt ring keep the keyboard focus outline unclipped.
const PICKER_SIDE: f32 = 128.0;

struct ThemePreset {
    name: &'static str,
    bg: [u8; 3],
    fg: [u8; 3],
    accent: [u8; 3],
}

const PRESETS: [ThemePreset; 6] = [
    ThemePreset {
        name: "雪松白",
        bg: [250, 251, 248],
        fg: [28, 34, 31],
        accent: [17, 114, 79],
    },
    ThemePreset {
        name: "黑曜石",
        bg: [31, 36, 34],
        fg: [241, 245, 242],
        accent: [47, 110, 86],
    },
    ThemePreset {
        name: "玉墨",
        bg: [26, 58, 47],
        fg: [239, 248, 242],
        accent: [72, 184, 134],
    },
    ThemePreset {
        name: "暖砂",
        bg: [247, 242, 232],
        fg: [46, 38, 30],
        accent: [196, 120, 58],
    },
    ThemePreset {
        name: "雾蓝",
        bg: [33, 43, 56],
        fg: [237, 243, 250],
        accent: [61, 124, 201],
    },
    ThemePreset {
        name: "极夜",
        bg: [20, 21, 23],
        fg: [245, 246, 248],
        accent: [59, 130, 246],
    },
];

#[derive(Clone, Copy, Debug)]
struct Hsv {
    h: f32,
    s: f32,
    v: f32,
}
impl Hsv {
    // UI coordinates are ordinary sRGB HSV, not the linear-light color space used for contrast.
    fn from_rgb([r, g, b]: [u8; 3], previous: Self) -> Self {
        let [r, g, b] = [r, g, b].map(|c| f32::from(c) / 255.0);
        let v = r.max(g).max(b);
        let chroma = v - r.min(g).min(b);
        if chroma == 0.0 {
            return Self {
                h: previous.h,
                s: if v == 0.0 { previous.s } else { 0.0 },
                v,
            };
        }
        let sector = if v == r {
            (g - b) / chroma
        } else if v == g {
            2.0 + (b - r) / chroma
        } else {
            4.0 + (r - g) / chroma
        };
        Self {
            h: (sector / 6.0).rem_euclid(1.0),
            s: chroma / v,
            v,
        }
    }
    fn rgb(self) -> [u8; 3] {
        let t = self.h.rem_euclid(1.0) * 6.0;
        let c = self.v * self.s;
        let x = c * (1.0 - (t.rem_euclid(2.0) - 1.0).abs());
        let rgb = match t.floor() as i32 {
            0 => [c, x, 0.0],
            1 => [x, c, 0.0],
            2 => [0.0, c, x],
            3 => [0.0, x, c],
            4 => [x, 0.0, c],
            _ => [c, 0.0, x],
        };
        rgb.map(|n| ((n + self.v - c).clamp(0.0, 1.0) * 255.0).round() as u8)
    }
}
fn color([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}
fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}
fn current(settings: &Settings) -> [[u8; 4]; 3] {
    [
        settings.custom_bg,
        settings.custom_fg,
        settings.custom_accent,
    ]
}

struct Slot {
    rgba: [u8; 4],
    hsv: Hsv,
    hex: String,
}
impl Slot {
    fn new(rgba: [u8; 4]) -> Self {
        let rgb = [rgba[0], rgba[1], rgba[2]];
        Self {
            rgba,
            hsv: Hsv::from_rgb(
                rgb,
                Hsv {
                    h: 0.0,
                    s: 0.0,
                    v: 0.0,
                },
            ),
            hex: hex(rgb),
        }
    }
    fn sync_from_hex(&mut self) {
        if let Some(rgb) = parse_rgb(&self.hex) {
            self.hsv = Hsv::from_rgb(rgb, self.hsv);
            self.rgba[..3].copy_from_slice(&rgb);
        }
    }
    fn sync_from_picker(&mut self) {
        let rgb = self.hsv.rgb();
        self.rgba[..3].copy_from_slice(&rgb);
        self.hex = hex(rgb);
    }
    fn set_rgb(&mut self, rgb: [u8; 3]) {
        self.rgba[..3].copy_from_slice(&rgb);
        self.hsv = Hsv::from_rgb(rgb, self.hsv);
        self.hex = hex(rgb);
    }
}
pub(super) struct Draft {
    slots: [Slot; 3],
    active: usize,
}
impl Draft {
    pub(super) fn new(settings: &Settings) -> Self {
        Self {
            slots: current(settings).map(Slot::new),
            active: 0,
        }
    }
    fn apply_preset(&mut self, preset: &ThemePreset) {
        self.slots[0].set_rgb(preset.bg);
        self.slots[1].set_rgb(preset.fg);
        self.slots[2].set_rgb(preset.accent);
    }
    fn values(&self) -> [[u8; 4]; 3] {
        self.slots.each_ref().map(|slot| slot.rgba)
    }
    fn valid(&self) -> bool {
        self.slots.iter().all(|slot| parse_rgb(&slot.hex).is_some())
    }
    fn set_palette(&self, settings: &mut Settings) {
        [
            settings.custom_bg,
            settings.custom_fg,
            settings.custom_accent,
        ] = self.values();
        settings.color_mode = ColorMode::Custom;
    }
    fn commit(&self, settings: &mut Settings) -> bool {
        if !self.valid()
            || (current(settings) == self.values() && settings.color_mode == ColorMode::Custom)
        {
            return false;
        }
        self.set_palette(settings);
        true
    }
}

fn swatches(ui: &mut Ui, editor: &mut Option<Draft>, settings: &Settings, pal: &Palette) {
    let values = editor
        .as_ref()
        .map_or_else(|| current(settings), Draft::values);
    ui.columns(3, |columns| {
        for (idx, ui) in columns.iter_mut().enumerate() {
            let selected = editor.as_ref().is_some_and(|d| d.active == idx);
            let (rect, resp) =
                ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
            let p = ui.painter();
            p.rect_filled(
                rect,
                crate::theme::RADIUS_CONTROL,
                if selected {
                    pal.hover_bg
                } else {
                    pal.control_bg
                },
            );
            p.rect_stroke(
                rect,
                crate::theme::RADIUS_CONTROL,
                Stroke::new(
                    if selected || resp.has_focus() {
                        1.5
                    } else {
                        0.7
                    },
                    if selected || resp.has_focus() {
                        pal.accent
                    } else {
                        pal.control_stroke
                    },
                ),
                StrokeKind::Inside,
            );
            let chip = Rect::from_center_size(
                pos2(rect.left() + 15.0, rect.center().y),
                Vec2::splat(15.0),
            );
            let [r, g, b, _] = values[idx];
            p.rect_filled(chip, 4, Color32::from_rgb(r, g, b));
            p.rect_stroke(
                chip,
                4,
                Stroke::new(
                    0.9,
                    if pal.dark {
                        Color32::from_white_alpha(68)
                    } else {
                        Color32::from_black_alpha(46)
                    },
                ),
                StrokeKind::Inside,
            );
            let invalid = editor
                .as_ref()
                .is_some_and(|d| parse_rgb(&d.slots[idx].hex).is_none());
            let title = if invalid {
                format!("{} !", NAMES[idx])
            } else {
                NAMES[idx].to_owned()
            };
            p.text(
                pos2(chip.right() + 6.0, rect.center().y),
                Align2::LEFT_CENTER,
                title,
                crate::theme::label_font(crate::theme::TEXT_LABEL),
                pal.text,
            );
            resp.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::Role::ColorWell,
                    true,
                    selected,
                    format!("{}色 {}", NAMES[idx], hex([r, g, b])),
                )
            });
            if resp
                .on_hover_text(format!("编辑{}色", NAMES[idx]))
                .clicked()
            {
                editor.get_or_insert_with(|| Draft::new(settings)).active = idx;
            }
        }
    });
}

fn marker(p: &Painter, at: Pos2, r: f32) {
    p.circle_stroke(at, r, Stroke::new(3.5, Color32::BLACK));
    p.circle_stroke(at, r, Stroke::new(1.7, Color32::WHITE));
}
fn dir(turn: f32) -> Vec2 {
    Vec2::angled(turn * TAU - TAU / 4.0)
}
fn hue_at(v: Vec2) -> f32 {
    ((v.y.atan2(v.x) + TAU / 4.0) / TAU).rem_euclid(1.0)
}
fn ring_mesh(center: Pos2, inner: f32, outer: f32) -> Mesh {
    const COUNT: u32 = 96;
    let mut mesh = Mesh::default();
    for i in 0..=COUNT {
        let h = i as f32 / COUNT as f32;
        let col = color(Hsv { h, s: 1.0, v: 1.0 }.rgb());
        let d = dir(h);
        mesh.colored_vertex(center + d * outer, col);
        mesh.colored_vertex(center + d * inner, col);
        if i != 0 {
            let j = i * 2;
            mesh.add_triangle(j - 2, j - 1, j);
            mesh.add_triangle(j, j - 1, j + 1);
        }
    }
    mesh
}
fn sv_mesh(rect: Rect, h: f32) -> Mesh {
    // HSV's S*V term is bilinear. Tessellate rather than using two diagonal triangles.
    const GRID: u32 = 12;
    let mut mesh = Mesh::default();
    for y in 0..=GRID {
        for x in 0..=GRID {
            let s = x as f32 / GRID as f32;
            let t = y as f32 / GRID as f32;
            mesh.colored_vertex(
                rect.min + vec2(s * rect.width(), t * rect.height()),
                color(Hsv { h, s, v: 1.0 - t }.rgb()),
            );
            if x > 0 && y > 0 {
                let i = y * (GRID + 1) + x;
                mesh.add_triangle(i - GRID - 2, i - GRID - 1, i);
                mesh.add_triangle(i, i - 1, i - GRID - 2);
            }
        }
    }
    mesh
}
fn arrow_input(ui: &Ui, resp: &Response) -> (f32, f32) {
    if !resp.has_focus() {
        return (0.0, 0.0);
    }
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(
            resp.id,
            EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..Default::default()
            },
        )
    });
    ui.input_mut(|input| {
        let mut axis = |down: Key, up: Key| {
            f32::from(u8::from(input.consume_key(Modifiers::NONE, up)))
                - f32::from(u8::from(input.consume_key(Modifiers::NONE, down)))
        };
        (
            axis(Key::ArrowLeft, Key::ArrowRight),
            axis(Key::ArrowDown, Key::ArrowUp),
        )
    })
}
fn picker(ui: &mut Ui, slot: &mut Slot, pal: &Palette) {
    let size = ui.available_width().min(PICKER_SIDE);
    let (_, rect) = ui.allocate_space(Vec2::splat(size));
    let c = rect.center();
    let outer = size * 0.5 - 4.0;
    let inner = outer * 0.78;
    let square = Rect::from_center_size(c, Vec2::splat(inner * 1.24));
    // Inner square registered last: it takes priority over the ring's bounding rect.
    let ring = ui.interact(
        rect,
        ui.make_persistent_id("hue-ring"),
        Sense::click_and_drag(),
    );
    let sv = ui.interact(
        square,
        ui.make_persistent_id("sv-square"),
        Sense::click_and_drag(),
    );
    let mut modified = false;
    let mut direct_drag = false;
    let origin = ui.input(|i| i.pointer.press_origin());
    if ring.is_pointer_button_down_on() || ring.clicked_by(egui::PointerButton::Primary) {
        if let Some(at) = ring.interact_pointer_pos() {
            // On a fast press + release in a single frame `press_origin` is already cleared.
            if ((inner - 2.0)..=(outer + 2.0)).contains(&origin.unwrap_or(at).distance(c)) {
                ring.request_focus();
                slot.hsv.h = hue_at(at - c);
                modified = true;
                direct_drag = ring.is_pointer_button_down_on();
            }
        }
    }
    if sv.is_pointer_button_down_on() || sv.clicked_by(egui::PointerButton::Primary) {
        if let Some(at) = sv.interact_pointer_pos() {
            sv.request_focus();
            slot.hsv.s = ((at.x - square.left()) / square.width()).clamp(0.0, 1.0);
            slot.hsv.v = (1.0 - (at.y - square.top()) / square.height()).clamp(0.0, 1.0);
            modified = true;
            direct_drag = sv.is_pointer_button_down_on();
        }
    }
    let (x, y) = arrow_input(ui, &ring);
    if x + y != 0.0 {
        slot.hsv.h = (slot.hsv.h + (x + y) / 360.0).rem_euclid(1.0);
        modified = true;
    }
    let (x, y) = arrow_input(ui, &sv);
    if x != 0.0 || y != 0.0 {
        slot.hsv.s = (slot.hsv.s + x * 0.01).clamp(0.0, 1.0);
        slot.hsv.v = (slot.hsv.v + y * 0.01).clamp(0.0, 1.0);
        modified = true;
    }
    if modified {
        slot.sync_from_picker();
    }
    ring.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Slider,
            true,
            format!("色相 {:.0} 度，方向键调整", slot.hsv.h * 360.0),
        )
    });
    sv.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::ColorWell,
            true,
            format!(
                "饱和度 {:.0}%，明度 {:.0}%，方向键调整",
                slot.hsv.s * 100.0,
                slot.hsv.v * 100.0
            ),
        )
    });
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = ui.painter();
    p.add(ring_mesh(c, inner, outer));
    p.add(sv_mesh(square, slot.hsv.h));
    if ring.has_focus() {
        p.circle_stroke(c, outer + 2.0, Stroke::new(1.6, pal.accent));
    }
    if sv.has_focus() {
        p.rect_stroke(
            square.expand(2.0),
            1,
            Stroke::new(1.6, pal.accent),
            StrokeKind::Outside,
        );
    }
    let instant = crate::mac::reduce_motion() || direct_drag;
    let ring_target = c + dir(slot.hsv.h) * ((inner + outer) * 0.5);
    let sv_target = square.min
        + vec2(
            slot.hsv.s * square.width(),
            (1.0 - slot.hsv.v) * square.height(),
        );
    let marker_pos = |tag: &str, target: Pos2| {
        Pos2::new(
            anim::spring_value(
                ui.ctx(),
                Id::unique((tag, "x")),
                target.x,
                SpringConfig::SNAPPY,
                instant,
            ),
            anim::spring_value(
                ui.ctx(),
                Id::unique((tag, "y")),
                target.y,
                SpringConfig::SNAPPY,
                instant,
            ),
        )
    };
    marker(p, marker_pos("spectrum-ring", ring_target), 4.4);
    marker(p, marker_pos("spectrum-sv", sv_target), 4.4);
}

fn contrast(a: [u8; 3], b: [u8; 3]) -> f32 {
    let lum = |c: [u8; 3]| {
        let [r, g, b] = c.map(|n| {
            let x = f32::from(n) / 255.0;
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        });
        r * 0.2126 + g * 0.7152 + b * 0.0722
    };
    let (a, b) = (lum(a), lum(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
fn sample(ui: &mut Ui, draft: &Draft, settings: &Settings, pal: &Palette) -> f32 {
    let mut temp = settings.clone();
    draft.set_palette(&mut temp);
    let colors = bar::colors(&temp, pal.dark);
    let cfg = PopupConfig::update(settings.popup_size);
    label(ui, "浮条样张", pal);
    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), cfg.button_height + 6.0),
        Sense::hover(),
    );
    if ui.is_rect_visible(rect) {
        let p = ui.painter_at(rect);
        // Opaque on purpose: the contrast warning is computed against this very tone.
        p.rect_filled(rect, crate::theme::RADIUS_CONTROL, pal.group_bg);
        let width = (rect.width() - 10.0).clamp(24.0, 230.0);
        let bar = Rect::from_center_size(rect.center(), vec2(width, cfg.button_height));
        p.rect_filled(bar, cfg.corner_radius, colors.fill);
        p.rect_stroke(
            bar,
            cfg.corner_radius,
            Stroke::new(1.0, colors.stroke),
            StrokeKind::Inside,
        );
        for (i, (name, glyph)) in [
            ("搜索", Glyph::Search),
            ("拷贝", Glyph::Copy),
            ("粘贴", Glyph::Paste),
        ]
        .into_iter()
        .enumerate()
        {
            let w = bar.width() / 3.0;
            let cell =
                Rect::from_min_size(bar.min + vec2(i as f32 * w, 0.0), vec2(w, bar.height()))
                    .shrink(2.0);
            let ink = if i == 1 {
                p.rect_filled(cell, (cfg.corner_radius - 2.0).max(2.0), colors.accent);
                colors.hover_fg
            } else {
                colors.fg
            };
            let named =
                temp.show_labels && cell.width() >= cfg.icon_side + 2.0 * cfg.font_size + 7.0;
            let gap = 3.0;
            let span = cfg.icon_side
                + if named {
                    2.0 * cfg.font_size + gap
                } else {
                    0.0
                };
            let icon = Rect::from_center_size(
                cell.center() - vec2((span - cfg.icon_side) * 0.5, 0.0),
                Vec2::splat(cfg.icon_side.min(cell.width())),
            );
            paint_glyph(&p, icon, glyph, ink);
            if named {
                p.text(
                    icon.right_center() + vec2(gap, 0.0),
                    Align2::LEFT_CENTER,
                    name,
                    crate::theme::label_font(cfg.font_size),
                    ink,
                );
            }
        }
    }
    let rgb = |c: Color32| [c.r(), c.g(), c.b()];
    let bg = rgb(pal.group_bg);
    let opacity = temp.popup_opacity.clamp(0.35, 1.0);
    let surface = std::array::from_fn(|i| {
        (temp.custom_bg[i] as f32 * opacity + bg[i] as f32 * (1.0 - opacity)).round() as u8
    });
    contrast(rgb(colors.fg), surface)
}

pub(super) fn show(
    ui: &mut Ui,
    editor: &mut Option<Draft>,
    settings: &mut Settings,
    pal: &Palette,
) -> bool {
    swatches(ui, editor, settings, pal);
    let Some(draft) = editor.as_mut() else {
        return false;
    };
    if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        *editor = None;
        return false;
    }
    let mut apply = false;
    let mut cancel = false;
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(6, 4))
        .fill(pal.glass_group)
        .corner_radius(8)
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    Vec2::splat(PICKER_SIDE),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        picker(ui, &mut draft.slots[draft.active], pal);
                    },
                );
                let right_width = ui.available_width();
                ui.vertical(|ui| {
                    ui.set_width(right_width);
                    ui.spacing_mut().item_spacing = vec2(4.0, 3.0);
                    // This entire row fits beside the ring at 480pt; wrapped is a fallback
                    // for nonstandard fonts. No inspector subpage or second scroll area.
                    ui.horizontal_wrapped(|ui| {
                        let hex_label = minor(ui, "Hex", pal);
                        let slot = &mut draft.slots[draft.active];
                        let edit = ui.add(
                            egui::TextEdit::singleline(&mut slot.hex)
                                .id_salt(("hex", draft.active))
                                .desired_width(70.0)
                                .font(egui::TextStyle::Monospace)
                                .align(egui::Align2::LEFT_CENTER)
                                .char_limit(24),
                        );
                        if edit.changed() {
                            slot.sync_from_hex();
                        }
                        edit.labelled_by(hex_label.id)
                            .on_hover_text("六位十六进制色值，如 #3377CC");
                        apply = ui
                            .add_enabled_ui(draft.valid(), |ui| {
                                widgets::button(ui, "应用", true, pal)
                            })
                            .inner
                            .on_disabled_hover_text("请先修正无效色值")
                            .clicked();
                        cancel = widgets::button(ui, "取消", false, pal).clicked();
                    });
                    let ratio = sample(ui, draft, settings, pal);
                    if let Some(i) = draft.slots.iter().position(|s| parse_rgb(&s.hex).is_none()) {
                        minor(ui, format!("{}色需要六位 Hex，如 #3377CC", NAMES[i]), pal);
                    }
                    if ratio < 4.5 {
                        minor(ui, format!("文字对比偏低（{ratio:.1}:1）"), pal);
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        minor(ui, "预设", pal).on_hover_text("一键套用精选浮条配色；仍可继续微调");
                        for (idx, preset) in PRESETS.iter().enumerate() {
                            let (dot_rect, resp) =
                                ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                            if resp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            }
                            let active = draft.slots[0].rgba[..3] == preset.bg
                                && draft.slots[1].rgba[..3] == preset.fg
                                && draft.slots[2].rgba[..3] == preset.accent;
                            let p = ui.painter();
                            p.circle_filled(dot_rect.center(), 6.5, color(preset.bg));
                            p.circle_filled(
                                dot_rect.center() + vec2(2.0, 2.0),
                                2.4,
                                color(preset.accent),
                            );
                            p.circle_stroke(
                                dot_rect.center(),
                                6.8,
                                Stroke::new(
                                    if active || resp.hovered() || resp.has_focus() {
                                        1.4
                                    } else {
                                        0.7
                                    },
                                    if active || resp.has_focus() {
                                        pal.accent
                                    } else {
                                        pal.control_stroke
                                    },
                                ),
                            );
                            resp.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::Button,
                                    true,
                                    format!("预设配色 {}", preset.name),
                                )
                            });
                            if resp.on_hover_text(preset.name).clicked() {
                                let _ = idx;
                                draft.apply_preset(preset);
                            }
                        }
                    });
                });
            });
        });
    let changed = apply && draft.commit(settings);
    if apply || cancel {
        *editor = None;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn swatches_pointer_keyboard_and_apply_or_discard_at_minimum_width() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut settings = Settings::fresh();
        let original = current(&settings);
        let mode = settings.color_mode;
        let mut editor = None;
        let draw = |editor: &mut Option<Draft>, settings: &mut Settings, events| {
            let mut changed = false;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(510.0, 500.0))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let pal = crate::theme::main_palette(ui.ctx());
                    egui::Frame::new()
                        .inner_margin(18.0)
                        .show(ui, |ui| changed = show(ui, editor, settings, &pal));
                },
            );
            output.textures_delta.clear();
            (changed, output)
        };
        let name = |output: &egui::FullOutput, name: &str| {
            output
                .shapes
                .iter()
                .find_map(|item| {
                    if let egui::Shape::Text(t) = &item.shape {
                        if t.galley.text() == name {
                            return Some(t.visual_bounding_rect().center());
                        }
                    }
                    None
                })
                .unwrap_or_else(|| panic!("missing {name}"))
        };
        let click = |pos| {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        let key = |key| {
            vec![
                egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
                egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: false,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        let (_, output) = draw(&mut editor, &mut settings, vec![]);
        let accent = name(&output, "高亮");
        let (changed, output) = draw(&mut editor, &mut settings, click(accent));
        assert!(!changed);
        assert_eq!(editor.as_ref().unwrap().active, 2);
        let mesh_bounds: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| {
                if let egui::Shape::Mesh(m) = &s.shape {
                    Some(m.calc_bounds())
                } else {
                    None
                }
            })
            .collect();
        let ring = mesh_bounds[0];
        let square = mesh_bounds[1];
        assert!(name(&output, "浮条样张").x > ring.right() && ring.contains_rect(square));
        let _ = draw(
            &mut editor,
            &mut settings,
            click(ring.right_center() - vec2(8.0, 0.0)),
        );
        assert!((editor.as_ref().unwrap().slots[2].hsv.h - 0.25).abs() < 0.001);
        let _ = draw(&mut editor, &mut settings, vec![]);
        let _ = draw(&mut editor, &mut settings, key(Key::ArrowRight));
        assert!(editor.as_ref().unwrap().slots[2].hsv.h > 0.251);
        let _ = draw(&mut editor, &mut settings, key(Key::Tab));
        let _ = draw(&mut editor, &mut settings, click(square.center()));
        let s0 = editor.as_ref().unwrap().slots[2].hsv.s;
        assert!((s0 - 0.5).abs() < 0.01);
        let _ = draw(&mut editor, &mut settings, vec![]);
        let _ = draw(&mut editor, &mut settings, key(Key::ArrowRight));
        assert!((editor.as_ref().unwrap().slots[2].hsv.s - s0 - 0.01).abs() < 0.001);
        let (_, output) = draw(&mut editor, &mut settings, click(accent));
        assert!(!draw(&mut editor, &mut settings, click(name(&output, "取消"))).0);
        assert!(editor.is_none());
        assert_eq!(current(&settings), original);
        assert_eq!(settings.color_mode, mode);
        let _ = draw(&mut editor, &mut settings, click(accent));
        assert!(!draw(&mut editor, &mut settings, key(Key::Escape)).0);
        assert!(editor.is_none());
        let _ = draw(&mut editor, &mut settings, click(accent));
        let (_, output) = draw(&mut editor, &mut settings, click(square.center()));
        let staged = editor.as_ref().unwrap().values();
        assert_ne!(staged, original);
        assert_eq!(current(&settings), original);
        assert!(draw(&mut editor, &mut settings, click(name(&output, "应用"))).0);
        assert!(editor.is_none());
        assert_eq!(settings.color_mode, ColorMode::Custom);
        assert_eq!(current(&settings), staged);
    }
    #[test]
    fn three_color_transaction_validates_every_slot_and_preserves_alpha_and_opacity() {
        let mut s = Settings::fresh();
        s.custom_bg[3] = 12;
        s.custom_fg[3] = 34;
        s.custom_accent[3] = 56;
        s.popup_opacity = 0.63;
        let before = current(&s);
        let mode = s.color_mode;
        let mut d = Draft::new(&s);
        for (slot, text) in d.slots.iter_mut().zip(["#ff0000", "123456", "0000ff"]) {
            slot.hex = text.into();
            slot.sync_from_hex();
        }
        assert_eq!(current(&s), before);
        assert_eq!(s.color_mode, mode);
        d.slots[1].hex = "123".into();
        d.active = 2;
        assert!(!d.commit(&mut s));
        assert_eq!(current(&s), before);
        d.slots[1].hex = "123456".into();
        d.slots[1].sync_from_hex();
        assert!(d.commit(&mut s));
        assert!(!d.commit(&mut s));
        assert_eq!(
            current(&s),
            [[255, 0, 0, 12], [0x12, 0x34, 0x56, 34], [0, 0, 255, 56]]
        );
        assert_eq!(s.color_mode, ColorMode::Custom);
        assert_eq!(s.popup_opacity, 0.63);
    }
    #[test]
    fn achromatic_values_retain_last_hue_and_picker_keeps_hex_in_sync() {
        let mut slot = Slot::new([0, 0, 255, 41]);
        let blue = slot.hsv.h;
        for s in ["000000", "808080", "FFFFFF"] {
            slot.hex = s.into();
            slot.sync_from_hex();
            assert_eq!(slot.hsv.h, blue);
        }
        slot.hsv.s = 1.0;
        slot.hsv.v = 1.0;
        slot.sync_from_picker();
        assert_eq!(slot.hex, "#0000FF");
        assert_eq!(slot.rgba, [0, 0, 255, 41]);
        for i in 0..360 {
            let h = i as f32 / 360.0;
            let delta = (hue_at(dir(h)) - h).abs();
            assert!(delta.min(1.0 - delta) < 1e-5);
        }
        assert!((contrast([0; 3], [255; 3]) - 21.0).abs() < 0.01);
        assert_eq!(contrast([128; 3], [128; 3]), 1.0);
    }
}
