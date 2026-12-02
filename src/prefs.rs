use crate::bar;
use crate::extensions::Extension;
use crate::icons::{paint_app_mark, paint_glyph, Glyph};
use crate::model::{ColorMode, Settings};
use crate::theme::{fade, mix, Palette};
use crate::widgets;
use egui::ecolor::Hsva;
use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Layout, Margin, RichText, Sense,
    Stroke, StrokeKind, Ui, UiBuilder, Vec2,
};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    General,
    Actions,
    App,
}

pub struct Prefs {
    pub open: bool,
    pub tab: Tab,
    pub tab_changed_at: Option<f64>,
    pub update_checked_at: Option<f64>,
    pub login_note: Option<String>,
    /// Which custom colour (0 background, 1 text, 2 highlight) is being
    /// edited below the swatches; the picker is drawn in the card itself.
    color_expanded: Option<usize>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            open: false,
            tab: Tab::General,
            tab_changed_at: None,
            update_checked_at: None,
            login_note: None,
            color_expanded: None,
        }
    }
}

/// Draws the settings sheet. Returns true when anything changed.
pub fn show(
    ctx: &egui::Context,
    prefs: &mut Prefs,
    settings: &mut Settings,
    extensions: &[Extension],
    status: &Arc<Mutex<Option<(String, bool)>>>,
    selection_authorized: bool,
    status_available: bool,
) -> bool {
    let linear = if crate::mac::reduce_motion() {
        f32::from(prefs.open)
    } else {
        ctx.animate_bool_with_time(Id::unique("popbar-prefs-open"), prefs.open, 0.26)
    };
    if linear <= 0.002 {
        return false;
    }
    let t = crate::anim::cubic_out(linear);
    let pal = crate::theme::palette(ctx);
    let screen = ctx.viewport_rect();
    let card_w = 660.0_f32.min(screen.width() - 48.0);
    let card_h = 600.0_f32.min(screen.height() - 56.0);
    // Cards rise from just below their resting place and settle with a light
    // overshoot, the way a macOS sheet arrives.
    let settle = -(1.0 - crate::anim::spring_out(linear)) * 14.0;
    let card_rect = egui::Rect::from_center_size(
        egui::pos2(screen.center().x, screen.center().y - settle),
        Vec2::new(card_w, card_h),
    );

    let mut changed = false;
    let mut close_from_dim = false;

    egui::Area::new(Id::unique("popbar-prefs-dim"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .interactable(true)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            let alpha = if pal.dark { 120.0 } else { 80.0 } * t;
            ui.painter().rect_filled(
                rect,
                CornerRadius::ZERO,
                Color32::from_black_alpha(alpha as u8),
            );
            if resp.clicked() {
                close_from_dim = true;
            }
        });

    egui::Area::new(Id::unique("popbar-prefs-card"))
        .order(egui::Order::Tooltip)
        .fixed_pos(card_rect.min)
        .interactable(true)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(card_rect.size(), Sense::hover());
            // Soft window shadow.
            for (spread, strength) in [(4.0, 0.10), (10.0, 0.07), (18.0, 0.05)] {
                let r = rect.translate(Vec2::new(0.0, 10.0)).expand(spread);
                ui.painter().rect_filled(
                    r,
                    CornerRadius::same((14.0 + spread).round() as u8),
                    fade(Color32::from_black_alpha(140), strength * t),
                );
            }
            ui.painter()
                .rect_filled(rect, CornerRadius::same(14), fade(pal.card_bg, t));
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(14),
                Stroke::new(0.7, fade(pal.card_stroke, t)),
                StrokeKind::Inside,
            );
            // Absorb clicks on the card's empty space.
            let _ = ui.interact(rect, ui.scope_id().with("prefs-backdrop"), Sense::click());

            // Toolbar
            let toolbar_rect = egui::Rect::from_min_max(
                egui::pos2(rect.left() + 14.0, rect.top() + 12.0),
                egui::pos2(rect.right() - 14.0, rect.top() + 46.0),
            );
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(toolbar_rect)
                    .layout(Layout::left_to_right(Align::Center)),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (tab, glyph, label) in [
                        (Tab::General, Glyph::Gear, "通用"),
                        (Tab::Actions, Glyph::Scissors, "操作"),
                        (Tab::App, Glyph::Book, "软件"),
                    ] {
                        if tab_button(ui, glyph, label, prefs.tab == tab, &pal, t).clicked()
                            && prefs.tab != tab
                        {
                            prefs.tab = tab;
                            prefs.tab_changed_at = Some(ui.ctx().input(|i| i.time));
                        }
                    }
                },
            );

            let sep_y = rect.top() + 54.0;
            ui.painter().hline(
                rect.left() + 1.0..=rect.right() - 1.0,
                sep_y,
                Stroke::new(0.7, fade(pal.separator, t)),
            );

            // Content
            let content_rect = egui::Rect::from_min_max(
                egui::pos2(rect.left() + 1.0, sep_y + 1.0),
                egui::pos2(rect.right() - 1.0, rect.bottom() - 55.0),
            );
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(content_rect)
                    .layout(Layout::top_down(Align::Min)),
                |ui| {
                    let side_margin = if matches!(prefs.tab, Tab::Actions) {
                        36
                    } else {
                        22
                    };
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .max_height(content_rect.height())
                        .show(ui, |ui| {
                            egui::Frame::new()
                                .inner_margin(Margin {
                                    left: side_margin,
                                    right: side_margin,
                                    top: 16,
                                    bottom: 20,
                                })
                                .show(ui, |ui| {
                                    let enter = prefs.tab_changed_at.map_or(1.0, |at| {
                                        if crate::mac::reduce_motion() {
                                            1.0
                                        } else {
                                            let elapsed = (ui.ctx().input(|i| i.time) - at) as f32;
                                            crate::anim::cubic_out((elapsed / 0.2).clamp(0.0, 1.0))
                                        }
                                    });
                                    if enter < 1.0 {
                                        ui.ctx().request_repaint();
                                        ui.set_opacity(enter);
                                        let rise = prefs.tab_changed_at.map_or(0.0, |at| {
                                            if crate::mac::reduce_motion() {
                                                0.0
                                            } else {
                                                let elapsed =
                                                    (ui.ctx().input(|i| i.time) - at) as f32;
                                                (1.0 - crate::anim::spring_out(
                                                    (elapsed / 0.26).clamp(0.0, 1.0),
                                                ))
                                                .max(0.0)
                                                    * 8.0
                                            }
                                        });
                                        ui.add_space(rise);
                                    }
                                    ui.set_width(ui.available_width());
                                    ui.spacing_mut().item_spacing.y = 8.0;
                                    match prefs.tab {
                                        Tab::General => {
                                            changed |= general_pane(
                                                ui,
                                                settings,
                                                prefs,
                                                extensions,
                                                selection_authorized,
                                                status_available,
                                                &pal,
                                            );
                                        }
                                        Tab::Actions => {
                                            changed |= actions_pane(
                                                ui, settings, extensions, status, &pal,
                                            );
                                        }
                                        Tab::App => {
                                            changed |= app_pane(ui, settings, prefs, &pal);
                                        }
                                    }
                                });
                        });
                },
            );

            let footer_sep = rect.bottom() - 54.0;
            ui.painter().hline(
                rect.left() + 1.0..=rect.right() - 1.0,
                footer_sep,
                Stroke::new(0.7, fade(pal.separator, t)),
            );
            let footer_rect = egui::Rect::from_min_max(
                egui::pos2(rect.left() + 20.0, footer_sep + 1.0),
                egui::pos2(rect.right() - 20.0, rect.bottom()),
            );
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(footer_rect)
                    .layout(Layout::left_to_right(Align::Center)),
                |ui| {
                    ui.label(
                        RichText::new(format!("PopBar {}", env!("CARGO_PKG_VERSION")))
                            .size(10.5)
                            .color(pal.weak),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(ui, "完成", true, &pal).clicked() {
                            prefs.open = false;
                        }
                    });
                },
            );
        });

    if close_from_dim {
        prefs.open = false;
    }
    if !prefs.open {
        changed = true;
    }
    changed
}

fn tab_button(
    ui: &mut Ui,
    glyph: Glyph,
    label: &str,
    selected: bool,
    pal: &Palette,
    alpha: f32,
) -> egui::Response {
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_owned(), FontId::proportional(12.5), pal.text)
        .size()
        .x;
    let size = Vec2::new(text_w + 15.0 + 7.0 + 20.0, 30.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let sel = ui.ctx().animate_bool_with_time_and_easing(
        resp.id,
        selected,
        0.18,
        egui::emath::easing::cubic_out,
    );
    let hover = ui.ctx().animate_bool_with_time_and_easing(
        resp.id.with("hover"),
        resp.hovered(),
        0.12,
        egui::emath::easing::cubic_out,
    );
    if hover > 0.01 || sel > 0.01 {
        let fill = mix(
            fade(pal.hover_bg, hover),
            Color32::from_rgba_unmultiplied(
                pal.accent.r(),
                pal.accent.g(),
                pal.accent.b(),
                (36.0 * sel * alpha) as u8,
            ),
            1.0,
        );
        ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
    }
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 17.5, rect.center().y),
        Vec2::splat(15.0),
    );
    paint_glyph(
        ui.painter(),
        icon_rect,
        glyph,
        mix(pal.weak, pal.accent, sel),
    );
    ui.painter().text(
        egui::pos2(icon_rect.right() + 7.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.5),
        mix(pal.weak, pal.text, sel),
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

fn general_pane(
    ui: &mut Ui,
    settings: &mut Settings,
    prefs: &mut Prefs,
    extensions: &[Extension],
    selection_authorized: bool,
    status_available: bool,
    pal: &Palette,
) -> bool {
    let mut changed = false;

    widgets::group(ui, "显示方式", pal, |ui| {
        widgets::setting_row(
            ui,
            "仅在菜单栏显示",
            Some(if status_available {
                "隐藏 Dock 图标和主窗口。关闭窗口后，点按菜单栏的 PopBar 图标即可重新打开"
            } else {
                "暂时无法使用菜单栏入口，Dock 图标和主窗口会保留"
            }),
            pal,
            |ui| {
                ui.add_enabled_ui(status_available, |ui| {
                    changed |= widgets::switch(ui, &mut settings.menu_bar_only, pal).changed();
                });
            },
        );
    });

    widgets::group(ui, "激活", pal, |ui| {
        widgets::setting_row(
            ui,
            "在 PopBar 里选中即弹出",
            Some("选中本窗口的文字时显示操作栏"),
            pal,
            |ui| changed |= widgets::switch(ui, &mut settings.auto_show, pal).changed(),
        );
        ui.add_space(6.0);
        ui.separator();
        ui.add_space(6.0);
        let selection_hint = match (settings.external_selection, selection_authorized) {
            (true, true) => "已授权 · 在支持的 App 中选中文字即可弹出",
            (true, false) => "待授权 · 请在系统设置中允许 PopBar",
            (false, _) => "需要 macOS 辅助功能权限；仅选中文本不会改动剪贴板",
        };
        widgets::setting_row(
            ui,
            "在其他 App 里选中即弹出",
            Some(selection_hint),
            pal,
            |ui| changed |= widgets::switch(ui, &mut settings.external_selection, pal).changed(),
        );
        if settings.external_selection && !selection_authorized {
            ui.horizontal(|ui| {
                if widgets::button(ui, "请求授权…", true, pal).clicked() {
                    crate::mac::prompt_accessibility();
                }
                if widgets::button(ui, "打开系统设置…", false, pal).clicked() {
                    crate::mac::open_accessibility_settings();
                }
            });
            ui.label(
                RichText::new(
                    "找不到 PopBar，或更新后仍显示待授权时，请从「应用程序」重新添加 PopBar。",
                )
                .size(10.8)
                .color(pal.weak),
            );
        }
        ui.add_space(6.0);
        ui.separator();
        ui.add_space(6.0);
        widgets::setting_row(
            ui,
            "复制时弹出（⌘C）",
            Some("不需要辅助功能权限，也可用于不支持选区的 App"),
            pal,
            |ui| changed |= widgets::switch(ui, &mut settings.external_clipboard, pal).changed(),
        );
    });

    widgets::group(ui, "外观", pal, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("大小").size(13.0).color(pal.text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{:.0}%", settings.popup_size * 100.0))
                        .size(11.0)
                        .color(pal.weak),
                );
            });
        });
        ui.add_space(4.0);
        if widgets::slider(ui, &mut settings.popup_size, 0.0..=1.0, pal).changed() {
            changed = true;
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("小").size(10.0).color(pal.faint));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new("大").size(10.0).color(pal.faint));
            });
        });

        ui.add_space(12.0);
        ui.label(RichText::new("颜色").size(13.0).color(pal.text));
        ui.add_space(5.0);
        let modes = [
            ColorMode::Auto,
            ColorMode::AutoInverse,
            ColorMode::Light,
            ColorMode::Dark,
            ColorMode::Custom,
        ];
        let labels: Vec<&str> = modes.iter().map(|m| m.label()).collect();
        let mut selected = modes
            .iter()
            .position(|m| *m == settings.color_mode)
            .unwrap_or(0);
        if widgets::segmented(ui, "popbar-colors", &mut selected, &labels, pal) {
            settings.color_mode = modes[selected];
            changed = true;
        }

        if settings.color_mode == ColorMode::Custom {
            ui.add_space(10.0);
            let previous = prefs.color_expanded;
            ui.horizontal(|ui| {
                custom_swatch(
                    ui,
                    "背景",
                    0,
                    &mut prefs.color_expanded,
                    &mut settings.custom_bg,
                    pal,
                );
                ui.add_space(14.0);
                custom_swatch(
                    ui,
                    "文字",
                    1,
                    &mut prefs.color_expanded,
                    &mut settings.custom_fg,
                    pal,
                );
                ui.add_space(14.0);
                custom_swatch(
                    ui,
                    "高亮",
                    2,
                    &mut prefs.color_expanded,
                    &mut settings.custom_accent,
                    pal,
                );
            });
            // The picker lives inside the sheet: an egui popup would open
            // beneath this Tooltip-order card and look like nothing happened.
            if let Some(index) = prefs.color_expanded {
                let just_opened = previous != Some(index);
                ui.add_space(10.0);
                let (edited, done) = match index {
                    0 => color_editor(ui, index, just_opened, &mut settings.custom_bg, pal),
                    1 => color_editor(ui, index, just_opened, &mut settings.custom_fg, pal),
                    _ => color_editor(ui, index, just_opened, &mut settings.custom_accent, pal),
                };
                changed |= edited;
                if done {
                    prefs.color_expanded = None;
                }
            }
        } else {
            prefs.color_expanded = None;
        }

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("不透明度").size(13.0).color(pal.text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{:.0}%", settings.popup_opacity * 100.0))
                        .size(11.0)
                        .color(pal.weak),
                );
            });
        });
        if widgets::slider(ui, &mut settings.popup_opacity, 0.35..=1.0, pal).changed() {
            changed = true;
        }

        ui.add_space(12.0);
        ui.label(RichText::new("位置").size(13.0).color(pal.text));
        ui.add_space(5.0);
        let mut position = usize::from(settings.popup_under);
        if widgets::segmented(
            ui,
            "popbar-position",
            &mut position,
            &["文本上方", "文本下方"],
            pal,
        ) {
            settings.popup_under = position == 1;
            changed = true;
        }

        ui.add_space(12.0);
        widgets::setting_row(
            ui,
            "显示动作名称",
            Some("在图标旁边显示操作的名字"),
            pal,
            |ui| {
                if widgets::switch(ui, &mut settings.show_labels, pal).changed() {
                    changed = true;
                }
            },
        );

        ui.add_space(14.0);
        ui.label(RichText::new("预览").size(12.0).color(pal.weak));
        ui.add_space(6.0);
        preview_well(ui, settings, extensions, pal);
    });

    widgets::group(ui, "权限", pal, |ui| {
        ui.label(
            RichText::new("授权只用于跨 App 读取选区")
                .size(13.0)
                .color(pal.text),
        );
        ui.add_space(3.0);
        ui.label(
            RichText::new(
                "选中触发开启并获准后，PopBar 只读取前台 App 提供的选区，不记录选中文字。\
                 没授权时还可以用 ⌘C 弹出。Bob 等扩展第一次使用时可能另需系统的「自动化」许可。",
            )
            .size(11.0)
            .color(pal.weak),
        );
    });

    changed
}

/// A colour well that opens the editor below the row instead of a popup.
/// Popups sit in egui's Foreground layer, underneath this sheet's Tooltip
/// card, so the old button appeared to do nothing.
fn custom_swatch(
    ui: &mut Ui,
    label: &str,
    index: usize,
    expanded: &mut Option<usize>,
    rgb: &mut [u8; 4],
    pal: &Palette,
) {
    ui.vertical(|ui| {
        ui.label(RichText::new(label).size(11.0).color(pal.weak));
        ui.add_space(4.0);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(52.0, 24.0), Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let open = *expanded == Some(index);
        let body = rect.shrink(1.0);
        ui.painter().rect_filled(
            body,
            CornerRadius::same(6),
            Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
        );
        ui.painter().rect_stroke(
            body,
            CornerRadius::same(6),
            Stroke::new(0.7, Color32::from_black_alpha(40)),
            StrokeKind::Inside,
        );
        if open {
            ui.painter().rect_stroke(
                rect.expand(3.0),
                CornerRadius::same(9),
                Stroke::new(2.0, pal.accent),
                StrokeKind::Outside,
            );
        }
        if resp.clicked() {
            *expanded = if open { None } else { Some(index) };
        }
        resp.on_hover_text(format!("选择{label}颜色"));
    });
}

/// Apple system colours, offered above the full picker for quick changes.
const COLOR_PRESETS: [(&str, [u8; 3]); 10] = [
    ("蓝色", [0, 122, 255]),
    ("青色", [50, 173, 230]),
    ("绿色", [52, 199, 89]),
    ("黄色", [255, 204, 0]),
    ("橙色", [255, 149, 0]),
    ("红色", [255, 59, 48]),
    ("粉色", [255, 45, 85]),
    ("紫色", [175, 82, 222]),
    ("石墨", [99, 99, 102]),
    ("白色", [255, 255, 255]),
];

/// Draws the picker inside the settings card and returns (edited, done).
fn color_editor(
    ui: &mut Ui,
    index: usize,
    reveal: bool,
    rgb: &mut [u8; 4],
    pal: &Palette,
) -> (bool, bool) {
    let mut changed = false;
    let mut done = false;
    let title = match index {
        0 => "背景颜色",
        1 => "文字颜色",
        _ => "高亮颜色",
    };
    let frame = egui::Frame::new()
        .fill(pal.group_bg)
        .stroke(Stroke::new(0.6, pal.group_stroke))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).size(12.0).color(pal.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::button(ui, "收起", false, pal).clicked() {
                        done = true;
                    }
                });
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (name, preset) in COLOR_PRESETS {
                    let selected = rgb[..3] == preset[..];
                    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                    let center = rect.center();
                    ui.painter().circle_filled(
                        center,
                        9.0,
                        Color32::from_rgb(preset[0], preset[1], preset[2]),
                    );
                    ui.painter().circle_stroke(
                        center,
                        9.0,
                        Stroke::new(0.7, Color32::from_black_alpha(45)),
                    );
                    if selected {
                        ui.painter()
                            .circle_stroke(center, 11.0, Stroke::new(2.0, pal.accent));
                    }
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        *rgb = [preset[0], preset[1], preset[2], 255];
                        changed = true;
                    }
                    resp.on_hover_text(name);
                }
            });
            ui.add_space(10.0);
            let current = [rgb[0], rgb[1], rgb[2]];
            let key = Id::unique(("popbar-color-hsv", index));
            let mut state = ui
                .data_mut(|data| data.get_temp::<PickerState>(key))
                .unwrap_or(PickerState {
                    rgb: current,
                    hsva: Hsva::from_srgb(current),
                });
            if state.rgb != current {
                state = PickerState {
                    rgb: current,
                    hsva: Hsva::from_srgb(current),
                };
            }
            let width = ui.available_width().min(260.0);
            let square = color_square(ui, width, &mut state.hsva);
            ui.add_space(8.0);
            let hue = color_hue_bar(ui, width, &mut state.hsva);
            if square || hue {
                let color = Color32::from(state.hsva);
                state.rgb = [color.r(), color.g(), color.b()];
                *rgb = [color.r(), color.g(), color.b(), 255];
                changed = true;
            }
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "#{:02X}{:02X}{:02X}",
                    state.rgb[0], state.rgb[1], state.rgb[2]
                ))
                .monospace()
                .size(10.0)
                .color(pal.weak),
            );
            ui.data_mut(|data| data.insert_temp(key, state));
        });
    if reveal {
        // Bring the freshly opened editor fully into view.
        ui.scroll_to_rect(frame.response.rect, Some(Align::Min));
    }
    (changed, done)
}

/// Keeps the full hue/saturation while the chosen colour passes through
/// grey or black, where the RGB value alone can no longer recover the hue.
#[derive(Clone, Copy)]
struct PickerState {
    rgb: [u8; 3],
    hsva: Hsva,
}

/// Saturation/value square painted as one smoothly blended mesh.
fn color_square(ui: &mut Ui, width: f32, hsva: &mut Hsva) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 150.0), Sense::click_and_drag());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if let Some(pos) = resp.interact_pointer_pos() {
        hsva.s = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
        hsva.v = 1.0 - ((pos.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
    }
    let hue = Color32::from(Hsva {
        h: hsva.h,
        s: 1.0,
        v: 1.0,
        a: 1.0,
    });
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), Color32::WHITE);
    mesh.colored_vertex(rect.right_top(), hue);
    mesh.colored_vertex(rect.left_bottom(), Color32::BLACK);
    mesh.colored_vertex(rect.right_bottom(), Color32::BLACK);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    let painter = ui.painter();
    painter.add(egui::Shape::mesh(mesh));
    painter.rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(0.6, Color32::from_black_alpha(45)),
        StrokeKind::Inside,
    );
    let knob = egui::pos2(
        rect.left() + hsva.s * rect.width(),
        rect.top() + (1.0 - hsva.v) * rect.height(),
    );
    painter.circle_stroke(knob, 6.0, Stroke::new(2.0, Color32::WHITE));
    painter.circle_stroke(knob, 7.0, Stroke::new(0.8, Color32::from_black_alpha(90)));
    resp.dragged() || resp.clicked()
}

/// A rounded rainbow strip: drag or click to choose the hue.
fn color_hue_bar(ui: &mut Ui, width: f32, hsva: &mut Hsva) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 12.0), Sense::click_and_drag());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if let Some(pos) = resp.interact_pointer_pos() {
        hsva.h = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
    }
    let painter = ui.painter();
    let radius = rect.height() / 2.0;
    let rainbow = |h: f32| {
        Color32::from(Hsva {
            h,
            s: 1.0,
            v: 1.0,
            a: 1.0,
        })
    };
    painter.circle_filled(
        egui::pos2(rect.left() + radius, rect.center().y),
        radius,
        rainbow(0.0),
    );
    painter.circle_filled(
        egui::pos2(rect.right() - radius, rect.center().y),
        radius,
        rainbow(1.0),
    );
    let inner = egui::Rect::from_min_max(
        egui::pos2(rect.left() + radius, rect.top()),
        egui::pos2(rect.right() - radius, rect.bottom()),
    );
    let steps = 64;
    for i in 0..steps {
        let x0 = inner.left() + inner.width() * (i as f32 / steps as f32);
        let x1 = inner.left() + inner.width() * ((i + 1) as f32 / steps as f32);
        let hue = (x0 - rect.left()) / rect.width();
        painter.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(x0, inner.top()),
                egui::pos2(x1 + 0.5, inner.bottom()),
            ),
            CornerRadius::ZERO,
            rainbow(hue),
        );
    }
    let center = egui::pos2(rect.left() + hsva.h * rect.width(), rect.center().y);
    painter.circle_filled(center, 7.0, rainbow(hsva.h));
    painter.circle_stroke(center, 7.0, Stroke::new(2.0, Color32::WHITE));
    painter.circle_stroke(center, 7.8, Stroke::new(0.7, Color32::from_black_alpha(70)));
    resp.dragged() || resp.clicked()
}

fn preview_well(ui: &mut Ui, settings: &Settings, extensions: &[Extension], pal: &Palette) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 84.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(9), pal.control_bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(9),
        Stroke::new(0.6, pal.control_stroke),
        StrokeKind::Inside,
    );
    // A faint line of "text" to show where the bar would float.
    let line_y = rect.center().y + 22.0;
    painter.line_segment(
        [
            egui::pos2(rect.left() + rect.width() * 0.22, line_y),
            egui::pos2(rect.right() - rect.width() * 0.22, line_y),
        ],
        Stroke::new(5.0, Color32::from_rgba_unmultiplied(120, 120, 130, 60)),
    );

    let mut items: Vec<bar::BarItem> = settings
        .ordered_actions()
        .into_iter()
        .filter(|(_, enabled)| *enabled)
        .map(|(id, _)| bar::BarItem {
            title: id.title().to_owned(),
            glyph: Glyph::from(id),
            enabled: true,
            shortcut: None,
        })
        .collect();
    for extension in extensions {
        if settings.extension_enabled(&extension.identifier) {
            items.push(bar::BarItem {
                title: extension.name.clone(),
                glyph: Glyph::extension(&extension.identifier),
                enabled: extension.runnable(),
                shortcut: None,
            });
        }
    }
    if items.is_empty() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "没有启用的操作",
            FontId::proportional(11.5),
            pal.weak,
        );
        return;
    }
    bar::paint_preview(
        painter,
        rect.translate(egui::vec2(0.0, -8.0)),
        settings,
        &items,
        pal.dark,
    );
}

fn enabled_bar_items(settings: &Settings, extensions: &[Extension]) -> Vec<bar::BarItem> {
    let mut items: Vec<bar::BarItem> = settings
        .ordered_actions()
        .into_iter()
        .filter(|(_, enabled)| *enabled)
        .map(|(id, _)| bar::BarItem {
            title: id.title().to_owned(),
            glyph: Glyph::from(id),
            enabled: true,
            shortcut: None,
        })
        .collect();
    for extension in extensions {
        if settings.extension_enabled(&extension.identifier) {
            items.push(bar::BarItem {
                title: extension.name.clone(),
                glyph: Glyph::extension(&extension.identifier),
                enabled: extension.runnable(),
                shortcut: None,
            });
        }
    }
    items
}

fn actions_pane(
    ui: &mut Ui,
    settings: &mut Settings,
    extensions: &[Extension],
    status: &Arc<Mutex<Option<(String, bool)>>>,
    pal: &Palette,
) -> bool {
    let mut changed = false;
    ui.label(
        RichText::new("选择要显示在操作栏里的操作，用箭头调整顺序。")
            .size(11.0)
            .color(pal.weak),
    );
    ui.add_space(6.0);

    // A live copy of the bar, so every switch shows its effect at once.
    let preview_items = enabled_bar_items(settings, extensions);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 58.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(8), pal.control_bg);
    if preview_items.is_empty() {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            "操作栏还是空的",
            FontId::proportional(11.5),
            pal.weak,
        );
    } else {
        bar::paint_preview(ui.painter(), rect, settings, &preview_items, pal.dark);
    }
    ui.add_space(5.0);
    let count = preview_items.len();
    ui.label(
        RichText::new(if count == 0 {
            "开启下面的操作，它们就会出现在这里。".to_owned()
        } else {
            format!("当前显示 {count} 个操作，改动会立即生效。")
        })
        .size(10.5)
        .color(pal.weak),
    );
    ui.add_space(10.0);

    let mut pending_move: Option<(usize, isize)> = None;
    let count = settings.actions.len();
    for index in 0..count {
        let (id, mut enabled) = {
            let a = &settings.actions[index];
            (a.id, a.enabled)
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let on = if crate::mac::reduce_motion() {
                f32::from(enabled)
            } else {
                ui.ctx().animate_bool_with_time_and_easing(
                    ui.scope_id().with("popbar-action-on"),
                    enabled,
                    0.18,
                    egui::emath::easing::cubic_out,
                )
            };
            // A fixed slot the height of title + subtitle keeps the glyph on
            // the title's optical line instead of the whole block's centre.
            ui.vertical(|ui| {
                let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                paint_glyph(
                    ui.painter(),
                    egui::Rect::from_center_size(
                        icon_rect.center() - Vec2::new(0.0, 1.0),
                        icon_rect.size(),
                    ),
                    Glyph::from(id),
                    mix(pal.faint, pal.text, on),
                );
                ui.add_space(14.0);
            });
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(id.title())
                        .size(13.0)
                        .color(mix(pal.weak, pal.text, on)),
                );
                ui.label(RichText::new(id.subtitle()).size(10.5).color(pal.weak));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::switch(ui, &mut enabled, pal).changed() {
                    changed = true;
                }
                ui.add_space(6.0);
                if chevron_button(ui, false, index + 1 < count, pal).clicked() {
                    pending_move = Some((index, 1));
                }
                if chevron_button(ui, true, index > 0, pal).clicked() {
                    pending_move = Some((index, -1));
                }
            });
        });
        settings.actions[index].enabled = enabled;
        if index + 1 < count {
            ui.add_space(6.0);
            let y = ui.cursor().top();
            ui.painter().hline(
                ui.max_rect().x_range(),
                y,
                Stroke::new(0.6, Color32::from_rgba_unmultiplied(128, 128, 128, 50)),
            );
            ui.add_space(6.0);
        }
    }
    if let Some((index, delta)) = pending_move {
        settings.move_action(index, delta);
        changed = true;
    }

    ui.add_space(12.0);
    ui.label(RichText::new("扩展").size(11.5).color(pal.weak));
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if widgets::button(ui, "添加扩展…", false, pal).clicked() {
            if let Ok(mut slot) = status.lock() {
                *slot = Some(("正在选择扩展…".to_owned(), true));
            }
            let slot = Arc::clone(status);
            std::thread::spawn(move || {
                let outcome = crate::extensions::pick_and_install();
                if let Ok(mut slot) = slot.lock() {
                    *slot = Some(outcome);
                }
            });
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new("也可以把 .popclipext 或 .popclipextz 拖进窗口")
                .size(10.0)
                .color(pal.faint),
        );
    });
    ui.add_space(7.0);

    if extensions.is_empty() {
        ui.label(
            RichText::new(
                "还没有找到扩展。PopClip 的扩展目录会自动读取；添加后 Bob 之类\
                 的操作会直接出现在这里和操作栏里。",
            )
            .size(10.5)
            .color(pal.weak),
        );
    } else {
        for (index, extension) in extensions.iter().enumerate() {
            let mut enabled = settings.extension_enabled(&extension.identifier);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let on = if crate::mac::reduce_motion() {
                    f32::from(enabled)
                } else {
                    ui.ctx().animate_bool_with_time_and_easing(
                        ui.scope_id().with("popbar-extension-on"),
                        enabled,
                        0.18,
                        egui::emath::easing::cubic_out,
                    )
                };
                ui.vertical(|ui| {
                    let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                    paint_glyph(
                        ui.painter(),
                        egui::Rect::from_center_size(
                            icon_rect.center() - Vec2::new(0.0, 1.0),
                            icon_rect.size(),
                        ),
                        Glyph::Puzzle,
                        mix(pal.faint, pal.text, on),
                    );
                    ui.add_space(14.0);
                });
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(&extension.name)
                            .size(13.0)
                            .color(mix(pal.weak, pal.text, on)),
                    );
                    let subtitle = if !extension.available {
                        format!(
                            "需要安装 {}",
                            extension.requirement.as_deref().unwrap_or("它的 App")
                        )
                    } else if !extension.runnable() {
                        match &extension.script {
                            crate::extensions::ScriptKind::Unsupported(reason) => reason.clone(),
                            _ => "这个扩展暂时不可用".to_owned(),
                        }
                    } else {
                        extension.description.clone()
                    };
                    ui.label(RichText::new(subtitle).size(10.5).color(pal.weak));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::switch(ui, &mut enabled, pal).changed() {
                        changed = true;
                    }
                });
            });
            if enabled != settings.extension_enabled(&extension.identifier) {
                settings.set_extension_enabled(&extension.identifier, enabled);
            }
            if index + 1 < extensions.len() {
                ui.add_space(6.0);
                let y = ui.cursor().top();
                ui.painter().hline(
                    ui.max_rect().x_range(),
                    y,
                    Stroke::new(0.6, Color32::from_rgba_unmultiplied(128, 128, 128, 50)),
                );
                ui.add_space(6.0);
            }
        }
    }

    ui.add_space(12.0);
    widgets::group(ui, "键盘快捷键", pal, |ui| {
        ui.label(
            RichText::new("⌘C 拷贝   ⌘X 剪切   ⌘V 粘贴")
                .size(11.0)
                .color(pal.weak),
        );
    });
    changed
}

fn chevron_button(ui: &mut Ui, up: bool, enabled: bool, pal: &Palette) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(24.0, 24.0), Sense::click());
    let hover = ui.ctx().animate_bool_with_time_and_easing(
        resp.id,
        resp.hovered() && enabled,
        0.12,
        egui::emath::easing::cubic_out,
    );
    if hover > 0.01 {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), fade(pal.hover_bg, hover));
    }
    let c = if enabled {
        mix(pal.weak, pal.text, 0.28 + 0.72 * hover)
    } else {
        Color32::from_rgba_unmultiplied(128, 128, 128, 60)
    };
    let stroke = Stroke::new(1.5, c);
    let p = |x: f32, y: f32| egui::pos2(x, y);
    let cx = rect.center().x;
    let cy = rect.center().y;
    if up {
        ui.painter()
            .line_segment([p(cx - 4.0, cy + 2.0), p(cx, cy - 3.0)], stroke);
        ui.painter()
            .line_segment([p(cx, cy - 3.0), p(cx + 4.0, cy + 2.0)], stroke);
    } else {
        ui.painter()
            .line_segment([p(cx - 4.0, cy - 2.0), p(cx, cy + 3.0)], stroke);
        ui.painter()
            .line_segment([p(cx, cy + 3.0), p(cx + 4.0, cy - 2.0)], stroke);
    }
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

fn app_pane(ui: &mut Ui, settings: &mut Settings, prefs: &mut Prefs, pal: &Palette) -> bool {
    let mut changed = false;
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
        paint_app_mark(ui.painter(), rect);
        ui.add_space(8.0);
        ui.label(RichText::new("PopBar").size(17.0).color(pal.text));
        ui.label(
            RichText::new("为 macOS 设计的选中即用操作栏")
                .size(11.0)
                .color(pal.weak),
        );
        ui.add_space(2.0);
        ui.label(
            RichText::new(format!("版本 {}", env!("CARGO_PKG_VERSION")))
                .size(10.5)
                .color(pal.faint),
        );
    });
    ui.add_space(14.0);

    widgets::group(ui, "软件设置", pal, |ui| {
        widgets::setting_row(
            ui,
            "自动检查更新",
            Some("启动时检查是否有新版本"),
            pal,
            |ui| {
                if widgets::switch(ui, &mut settings.auto_update, pal).changed() {
                    changed = true;
                }
            },
        );
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(10.0);
        let mut at_login = crate::login::is_enabled();
        widgets::setting_row(
            ui,
            "登录时自动打开",
            Some("登录这台 Mac 后自动启动，下次登录生效"),
            pal,
            |ui| {
                if widgets::switch(ui, &mut at_login, pal).changed() {
                    match crate::login::set_enabled(at_login) {
                        Ok(()) => prefs.login_note = None,
                        Err(err) => prefs.login_note = Some(err),
                    }
                    changed = true;
                }
            },
        );
        if let Some(note) = &prefs.login_note {
            ui.add_space(6.0);
            ui.label(
                RichText::new(note)
                    .size(10.5)
                    .color(Color32::from_rgb(214, 84, 77)),
            );
        }
    });

    widgets::group(ui, "关于 PopBar", pal, |ui| {
        ui.label(
            RichText::new(
                "PopBar 让常用操作跟着选区出现：搜索、翻译、拷贝，都在手边。\
                 操作栏的大小、配色和按钮顺序，也可以按自己的习惯调整。",
            )
            .size(11.2)
            .color(pal.weak),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "允许辅助功能后，在支持的 App 里选中文字即可显示操作栏；\
                 其他 App 仍可按 ⌘C 唤起。PopClip 扩展（例如 Bob）可以在“操作”页添加，\
                 脚本只会在你点按操作时运行。",
            )
            .size(11.2)
            .color(pal.weak),
        );
    });

    widgets::group(ui, "更新", pal, |ui| {
        ui.horizontal(|ui| {
            if widgets::button(ui, "检查更新", false, pal).clicked() {
                prefs.update_checked_at = Some(ui.ctx().input(|i| i.time));
            }
            if let Some(at) = prefs.update_checked_at {
                let now = ui.ctx().input(|i| i.time);
                if now - at < 4.0 {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("已是最新版本")
                            .size(11.0)
                            .color(Color32::from_rgb(48, 168, 90)),
                    );
                }
            }
        });
    });

    widgets::group(ui, "其他", pal, |ui| {
        ui.horizontal(|ui| {
            if widgets::button(ui, "恢复默认设置", false, pal).clicked() {
                *settings = Settings::default();
                changed = true;
            }
            ui.add_space(8.0);
            ui.label(
                RichText::new("外观和操作栏里的所有操作都会恢复默认")
                    .size(10.5)
                    .color(pal.weak),
            );
        });
    });

    changed
}
