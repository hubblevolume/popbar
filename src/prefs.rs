//! Inline preferences. The main window owns scrolling, persistence and action dispatch.
mod ai;
mod reorder;
#[cfg(test)]
mod reorder_tests;
mod spectrum;

use crate::anim::{self, SpringConfig};
use crate::bar::{self, BarItem};
use crate::extensions::{Extension, ScriptKind};
use crate::icons::{paint_glyph, Glyph};
use crate::login::{self, LoginStatus};
use crate::model::{ActionId, ActionKey, ColorMode, Glow, HotkeyPreset, SearchEngine, Settings};
use crate::theme::{self, fade, Palette};
use crate::widgets;
use egui::{
    Align, Align2, Context, FontId, Layout, Margin, Rect, Response, RichText, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};
use std::borrow::Cow;
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Actions,
    Extensions,
    Ai,
    Trigger,
    Appearance,
    Software,
}

#[derive(Default)]
pub struct InlineResponse {
    pub changed: bool,
    pub run: Option<ActionKey>,
    pub add_extension: bool,
    pub refresh_extensions: bool,
    pub open_extensions_dir: bool,
    pub request_access: bool,
}

#[derive(Default)]
pub struct Prefs {
    percent_drafts: [Option<String>; 2],
    spectrum: Option<spectrum::Draft>,
    selected_action: Option<ActionId>,
    dragging_action: Option<ActionId>,
    dropped_flash: Option<(ActionId, f64)>,
    login_status: Option<LoginStatus>,
    login_note: Option<String>,
    confirming_reset: bool,
    reset_note: bool,
    launch_checked: bool,
    update_rx: Option<Receiver<String>>,
    update_message: Option<String>,
    pub ai: ai::AiPage,
}

impl Prefs {
    /// Open the inline color editor without modifying the saved appearance. Capture mode uses
    /// this once, after constructing its isolated settings and before the first layout.
    pub fn open_spectrum(&mut self, settings: &Settings) {
        self.spectrum
            .get_or_insert_with(|| spectrum::Draft::new(settings));
    }

    /// Each page keeps its own scroll position. Edge scrolling is driven once per frame by
    /// the hand: queuing a scroll animation there would put layout a frame behind the
    /// pointer and could carry the last insertion slot past the viewport.
    pub fn page_scroll(&self, ui: &Ui, section: Section) -> egui::ScrollArea {
        let tracking = self.dragging_action.is_some() || ui.input(|i| i.pointer.primary_down());
        egui::ScrollArea::vertical()
            .id_salt(("settings-page", section as u8))
            .animated(!tracking && !crate::mac::reduce_motion())
            .auto_shrink([false, false])
    }

    /// No settings are mutated during the gesture, so cancellation is lossless.
    pub fn cancel_reorder(&mut self) -> bool {
        self.dragging_action.take().is_some()
    }

    /// Let the root Escape handler cancel a pending color transaction before dismissing anything.
    pub fn cancel_spectrum(&mut self) -> bool {
        self.spectrum.take().is_some()
    }

    /// Called by the app once during a normal (non-capture) launch.
    pub fn check_on_launch(&mut self, ctx: &Context, settings: &Settings) {
        if !self.launch_checked && !crate::PREVIEW_BUILD && settings.auto_update {
            self.start_check(ctx);
        }
        self.launch_checked = true;
    }

    fn start_check(&mut self, ctx: &Context) {
        if crate::PREVIEW_BUILD || self.update_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        match std::thread::Builder::new()
            .name("popbar-check-release".into())
            .spawn(move || {
                let message = latest_release().unwrap_or_else(|err| format!("检查失败：{err}"));
                let _ = tx.send(message);
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }) {
            Ok(_) => {
                self.update_rx = Some(rx);
                self.update_message = Some("正在查询 GitHub Releases…".into());
            }
            Err(_) => self.update_message = Some("无法启动检查，请重试。".into()),
        }
    }

    fn poll_check(&mut self) {
        let Some(rx) = &self.update_rx else {
            return;
        };
        self.update_message = Some(match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => "检查中断，未取得版本信息。".to_owned(),
        });
        self.update_rx = None;
    }
}

// Only compare fully understood stable versions. A malformed tag, a server error or a
// pre-release must never result in an unsupported “up to date” claim.
fn stable_version(tag: &str) -> Option<[u64; 3]> {
    let mut parts = tag.strip_prefix('v').unwrap_or(tag).split('.');
    let mut numbers = [0; 3];
    for number in &mut numbers {
        let s = parts.next()?;
        if s.is_empty()
            || !s.bytes().all(|b| b.is_ascii_digit())
            || (s.len() > 1 && s.starts_with('0'))
        {
            return None;
        }
        *number = s.parse().ok()?;
    }
    if parts.next().is_some() {
        return None;
    }
    Some(numbers)
}

fn release_message(data: &[u8], installed: &str) -> Result<String, &'static str> {
    #[derive(serde::Deserialize)]
    struct Release {
        tag_name: String,
        prerelease: bool,
        draft: bool,
    }
    let release: Release = serde_json::from_slice(data).map_err(|_| "服务返回了无效版本信息。")?;
    if release.prerelease || release.draft {
        return Err("未取得正式发布的版本。");
    }
    let published = stable_version(&release.tag_name).ok_or("无法比较发布版本号。")?;
    let local = stable_version(installed).ok_or("无法比较本机版本号。")?;
    Ok(match published.cmp(&local) {
        std::cmp::Ordering::Greater => {
            format!("有新版本 {}；本机为 {installed}。", release.tag_name)
        }
        std::cmp::Ordering::Equal => format!("已是最新正式版 {installed}。"),
        std::cmp::Ordering::Less => {
            format!("本机 {installed} 高于最新正式版 {}。", release.tag_name)
        }
    })
}

fn latest_release() -> Result<String, &'static str> {
    let repo = env!("CARGO_PKG_REPOSITORY")
        .strip_prefix("https://github.com/")
        .ok_or("未配置 GitHub 发布地址。")?;
    let result = std::process::Command::new("/usr/bin/curl")
        .args([
            "--disable",
            "--silent",
            "--fail",
            "--proto",
            "=https",
            // GitHub answers with a redirect once a repository has been renamed.
            "--location",
            "--proto-redir",
            "=https",
            "--max-redirs",
            "3",
            "--connect-timeout",
            "4",
            "--max-time",
            "10",
            "--max-filesize",
            "1048576",
            "--user-agent",
            concat!("Shizi/", env!("CARGO_PKG_VERSION")),
        ])
        .arg(format!(
            "https://api.github.com/repos/{repo}/releases/latest"
        ))
        .output()
        .map_err(|_| "无法连接版本服务。")?;
    if !result.status.success() {
        return Err("未取得 GitHub 发布信息，请稍后重试。");
    }
    release_message(&result.stdout, env!("CARGO_PKG_VERSION"))
}

/// One settings page. The tabs above already name it, so it starts with its content.
#[allow(clippy::too_many_arguments)]
pub fn page(
    ui: &mut Ui,
    section: Section,
    prefs: &mut Prefs,
    settings: &mut Settings,
    extensions: &[Extension],
    selection_authorized: bool,
    status_available: bool,
    has_text: bool,
    pal: &Palette,
) -> InlineResponse {
    prefs.poll_check();
    // Saving a key can finish after the person has moved to another page.
    let saved = prefs.ai.poll(settings);
    let mut out = InlineResponse::default();
    ui.push_id("inline-preferences", |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 4.0);
        match section {
            Section::Actions => out.changed = actions(ui, prefs, settings, pal),
            Section::Extensions => {
                let (changed, run, add, refresh, open_dir) =
                    extension_list(ui, settings, extensions, has_text, pal);
                out = InlineResponse {
                    changed,
                    run,
                    add_extension: add,
                    refresh_extensions: refresh,
                    open_extensions_dir: open_dir,
                    request_access: false,
                };
            }
            Section::Ai => out.changed = prefs.ai.show(ui, settings, pal),
            Section::Trigger => {
                (out.changed, out.request_access) =
                    trigger(ui, settings, selection_authorized, status_available, pal);
            }
            Section::Appearance => {
                out.changed = appearance(ui, prefs, settings, extensions, pal);
            }
            Section::Software => out.changed = software(ui, prefs, settings, extensions, pal),
        }
    });
    out.changed |= saved;
    out
}

fn card<R>(ui: &mut Ui, pal: &Palette, vpad: i8, body: impl FnOnce(&mut Ui) -> R) -> R {
    let pane = ui.painter().add(egui::Shape::Noop);
    let shown = egui::Frame::new()
        .inner_margin(Margin::symmetric(14, vpad))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 4.0);
            // A row starts as tall as its buttons, so its text is centred against them.
            ui.spacing_mut().interact_size.y = 24.0;
            body(ui)
        });
    let glass = theme::surface(
        shown.response.rect,
        theme::RADIUS_CARD,
        pal.glass_card,
        14.0,
        pal,
    );
    ui.painter().set(pane, glass);
    shown.inner
}

fn minor(ui: &mut Ui, text: impl Into<String>, pal: &Palette) -> Response {
    ui.label(
        RichText::new(text)
            .size(theme::TEXT_CAPTION)
            .color(pal.weak),
    )
}
fn label(ui: &mut Ui, text: &str, pal: &Palette) -> Response {
    ui.label(
        RichText::new(text)
            .font(crate::theme::label_font(crate::theme::TEXT_LABEL))
            .color(pal.text),
    )
}
/// A hairline midway between two rows. Tight cards pass a smaller breath.
fn rule_with(ui: &mut Ui, breath: f32, pal: &Palette) {
    ui.add_space((breath - ui.spacing().item_spacing.y).max(0.0));
    let y = ui.cursor().top();
    ui.painter()
        .hline(ui.max_rect().x_range(), y, Stroke::new(0.5, pal.separator));
    ui.add_space(breath);
}
fn rule(ui: &mut Ui, pal: &Palette) {
    rule_with(ui, 6.0, pal);
}

/// A one-sign stepper button, spoken by its full name.
fn small_button(
    ui: &mut Ui,
    sign: &str,
    name: &str,
    enabled: bool,
    hint: &str,
    pal: &Palette,
) -> bool {
    ui.add_enabled_ui(enabled, |ui| {
        widgets::named_button(ui, sign, name, 8.0, false, pal)
    })
    .inner
    .on_hover_text(name)
    .on_disabled_hover_text(hint)
    .clicked()
}

/// A glyph control with no chip: the reorder pair reads as a stepper and the
/// disabled direction still occupies the same slot, so the pair never shifts.
fn bare_button(
    ui: &mut Ui,
    glyph: Glyph,
    name: &str,
    enabled: bool,
    hint: &str,
    pal: &Palette,
) -> bool {
    let ink = if enabled { pal.text } else { pal.weak };
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(24.0, 24.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter()
            .rect_filled(rect, theme::RADIUS_CONTROL, pal.hover_bg);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            theme::RADIUS_CONTROL,
            Stroke::new(1.5, pal.accent),
            egui::StrokeKind::Inside,
        );
    }
    let mark = Rect::from_center_size(rect.center(), Vec2::splat(14.0));
    paint_glyph(ui.painter(), mark, glyph, ink);
    let resp = resp.on_hover_text(name);
    if enabled {
        resp.clicked()
    } else {
        resp.on_disabled_hover_text(hint);
        false
    }
}

/// Keep fixed control slots; long names never push switches out of the viewport.
fn row(ui: &mut Ui, right_width: f32, left: impl FnOnce(&mut Ui), right: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let left_width =
            (ui.available_width() - right_width - ui.spacing().item_spacing.x).max(1.0);
        ui.allocate_ui_with_layout(
            egui::vec2(left_width, 24.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_width(left_width);
                left(ui);
            },
        );
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
}

fn actions(ui: &mut Ui, prefs: &mut Prefs, settings: &mut Settings, pal: &Palette) -> bool {
    let n = settings.actions.len();
    let selected = settings
        .actions
        .iter()
        .position(|a| Some(a.id) == prefs.selected_action)
        .or_else(|| (n > 0).then_some(0));
    prefs.selected_action = selected.map(|i| settings.actions[i].id);
    let scope = ui.scope_id().with("float-command-list");
    let row_id = |id: ActionId| scope.with(id.english());
    let mut delta = 0;
    let enabled = settings.actions.iter().filter(|a| a.enabled).count();
    // One stationary inspector for the selected command; keep both buttons in
    // place when its name or rank changes so repeated moves never miss.
    ui.spacing_mut().interact_size.y = 24.0;
    ui.horizontal(|ui| {
        minor(
            ui,
            format!("拖动调整顺序 · 已启用 {enabled}/{n}，浮条只显示当前能用的"),
            pal,
        )
        .on_hover_text(
            "拖住左侧六点或名称，松开插入；Esc 取消。也可点选后用上/下按钮，或按 ⌥↑ / ⌥↓ 调整",
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if bare_button(
                ui,
                Glyph::Down,
                "下移选中的命令",
                selected.is_some_and(|i| i + 1 < n),
                "已是最后一项",
                pal,
            ) {
                delta = 1;
            }
            if bare_button(
                ui,
                Glyph::Up,
                "上移选中的命令",
                selected.is_some_and(|i| i > 0),
                "已是第一项",
                pal,
            ) {
                delta = -1;
            }
        });
    });
    let mut changed = false;
    if let Some(i) = selected.filter(|_| delta != 0) {
        changed |= settings.move_action(i, delta);
    }
    ui.add_space(3.0);
    let mut next = None;
    let mut keyboard_move = None;
    let mut rows = Vec::with_capacity(n);
    let mut stopped = None;
    let now = ui.input(|i| i.time);
    let instant = crate::mac::reduce_motion();
    card(ui, pal, 7, |ui| {
        for (i, action) in settings.actions.iter_mut().enumerate() {
            if i != 0 {
                rule_with(ui, 5.0, pal);
            }
            let key = row_id(action.id);
            ui.push_id(action.id.english(), |ui| {
                row(
                    ui,
                    38.0,
                    |ui| {
                        let (_, rect) = ui.allocate_space(egui::vec2(ui.available_width(), 24.0));
                        rows.push(rect);
                        let primary = egui::PointerButton::Primary;
                        let resp = ui.interact(rect, key, Sense::click_and_drag());
                        if resp.drag_started_by(primary) {
                            prefs.dragging_action = Some(action.id);
                            prefs.selected_action = Some(action.id);
                            resp.request_focus();
                        } else if resp.clicked() {
                            prefs.selected_action = Some(action.id);
                            resp.request_focus();
                        }
                        if resp.drag_stopped_by(primary) {
                            stopped = Some(action.id);
                        }
                        if resp.hovered() && prefs.dragging_action.is_none() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                        }
                        if resp.has_focus() && prefs.dragging_action.is_none() {
                            prefs.selected_action = Some(action.id);
                            ui.memory_mut(|m| {
                                m.set_focus_lock_filter(
                                    key,
                                    egui::EventFilter {
                                        vertical_arrows: true,
                                        ..Default::default()
                                    },
                                )
                            });
                            if ui.input_mut(|i| {
                                i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowUp)
                            }) {
                                keyboard_move = Some((i, -1));
                            } else if ui.input_mut(|i| {
                                i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowDown)
                            }) {
                                keyboard_move = Some((i, 1));
                            }
                            if ui.input_mut(|i| {
                                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)
                            }) {
                                next = Some(i.saturating_sub(1));
                            }
                            if ui.input_mut(|i| {
                                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)
                            }) {
                                next = Some((i + 1).min(n - 1));
                            }
                        }
                        let is_dragged_source = prefs.dragging_action == Some(action.id);
                        let chosen = prefs.selected_action == Some(action.id);
                        resp.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::Role::ListBoxOption,
                                true,
                                chosen,
                                action.id.title(),
                            )
                        });
                        let painter = ui.painter();
                        if is_dragged_source {
                            painter.rect_filled(rect, theme::RADIUS_CONTROL, pal.glass_group);
                            painter.rect_stroke(
                                rect,
                                theme::RADIUS_CONTROL,
                                Stroke::new(1.0, fade(pal.accent, 0.45)),
                                StrokeKind::Inside,
                            );
                        } else {
                            // Two independent washes, stepped on every frame: each can fade
                            // out after the pointer or the selection has already moved on.
                            let wash = |part: &str, on: bool| {
                                anim::spring_value(
                                    ui.ctx(),
                                    key.with(part),
                                    f32::from(on),
                                    SpringConfig::SNAPPY,
                                    instant,
                                )
                                .clamp(0.0, 1.0)
                            };
                            let hover = wash("hover", resp.hovered() && !chosen);
                            let pick = wash("chosen", chosen);
                            if hover > 0.0 {
                                painter.rect_filled(
                                    rect,
                                    theme::RADIUS_CONTROL,
                                    fade(pal.text, 0.07 * hover),
                                );
                            }
                            if pick > 0.0 {
                                let strength = if pal.dark { 0.16 } else { 0.10 };
                                painter.rect_filled(
                                    rect,
                                    theme::RADIUS_CONTROL,
                                    fade(pal.accent, strength * pick),
                                );
                            }
                        }
                        if let Some((flash_id, at)) = prefs.dropped_flash {
                            if flash_id == action.id {
                                let age = (now - at) as f32;
                                if !instant && age < 0.28 {
                                    let alpha = 1.0 - anim::cubic_out(age / 0.28);
                                    painter.rect_filled(
                                        rect,
                                        theme::RADIUS_CONTROL,
                                        fade(pal.accent, alpha * 0.24),
                                    );
                                    ui.ctx().request_repaint();
                                } else {
                                    prefs.dropped_flash = None;
                                }
                            }
                        }
                        if resp.has_focus() {
                            painter.rect_stroke(
                                rect,
                                theme::RADIUS_CONTROL,
                                Stroke::new(1.2, pal.accent),
                                StrokeKind::Inside,
                            );
                        }
                        let dim = if is_dragged_source { 0.38 } else { 1.0 };
                        reorder::grip(
                            ui,
                            rect,
                            fade(
                                if chosen || resp.hovered() {
                                    pal.accent
                                } else {
                                    pal.weak
                                },
                                dim,
                            ),
                        );
                        let mark = Rect::from_center_size(
                            rect.left_center() + egui::vec2(32.0, 0.0),
                            Vec2::splat(16.0),
                        );
                        paint_glyph(
                            painter,
                            mark,
                            Glyph::from(action.id),
                            fade(if chosen { pal.accent } else { pal.weak }, dim),
                        );
                        painter.text(
                            rect.left_center() + egui::vec2(48.0, 0.0),
                            Align2::LEFT_CENTER,
                            action.id.title(),
                            theme::label_font(theme::TEXT_LABEL),
                            fade(pal.text, dim),
                        );
                        if prefs.dragging_action.is_none() {
                            resp.on_hover_text(action.id.subtitle());
                        }
                    },
                    |ui| {
                        changed |= widgets::switch(ui, &mut action.enabled, action.id.title(), pal)
                            .changed();
                    },
                );
            });
        }
    });
    if let Some(id) = prefs.dragging_action {
        let (focused, held, point) =
            ui.input(|i| (i.focused, i.pointer.primary_down(), i.pointer.latest_pos()));
        if focused {
            if let Some(slot) = point.and_then(|p| reorder::drag_frame(ui, &rows, id, p, held, pal))
            {
                if !held && stopped == Some(id) {
                    if settings.drop_action(id, slot) {
                        changed = true;
                        if !instant {
                            prefs.dropped_flash = Some((id, now));
                        }
                    }
                    ui.memory_mut(|m| m.request_focus(row_id(id)));
                }
            }
        }
        if !held || !focused || point.is_none() {
            prefs.cancel_reorder();
            ui.ctx().request_repaint();
        }
    }
    if let Some((from, by)) = keyboard_move {
        if settings.move_action(from, by) {
            changed = true;
            // Keep the same command visible while keyboard-moving across the viewport.
            if let Some(to) = from.checked_add_signed(by) {
                ui.scroll_to_rect(rows[to], None);
            }
        }
    }
    if let Some(index) = next {
        let id = settings.actions[index].id;
        prefs.selected_action = Some(id);
        ui.memory_mut(|m| m.request_focus(row_id(id)));
    } else if delta != 0 {
        // A toolbar click is outside the row. egui surrenders its focus during
        // interaction registration, so restore the stable row ID *after* that.
        if let Some(id) = prefs.selected_action {
            ui.memory_mut(|m| m.request_focus(row_id(id)));
        }
    }
    changed
}

fn unavailable_reason(ext: &Extension, enabled: bool, has_text: bool) -> Option<Cow<'_, str>> {
    if !ext.available {
        Some(
            format!(
                "需要安装 {}",
                ext.requirement.as_deref().unwrap_or("配套 App")
            )
            .into(),
        )
    } else if let ScriptKind::Unsupported(reason) = &ext.script {
        Some(format!("不支持：{reason}").into())
    } else if !enabled {
        Some("已停用，开启后可执行".into())
    } else if !has_text {
        Some("请先在试用区选中文字".into())
    } else {
        None
    }
}

fn extension_list(
    ui: &mut Ui,
    settings: &mut Settings,
    extensions: &[Extension],
    has_text: bool,
    pal: &Palette,
) -> (bool, Option<ActionKey>, bool, bool, bool) {
    let mut changed = false;
    let mut run = None;
    let mut add = false;
    let mut refresh = false;
    let mut open_dir = false;
    card(ui, pal, 8, |ui| {
        row(
            ui,
            215.0,
            |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new("拖入 .popclipext / .popclipextz")
                                .size(theme::TEXT_CAPTION)
                                .color(pal.weak),
                        )
                        .truncate(),
                    )
                });
            },
            |ui| {
                add = widgets::button(ui, "添加扩展…", false, pal).clicked();
                open_dir = widgets::button(ui, "目录", false, pal)
                    .on_hover_text("在访达中打开扩展文件夹")
                    .clicked();
                refresh = widgets::button(ui, "刷新", false, pal)
                    .on_hover_text("重新扫描已安装的扩展")
                    .clicked();
            },
        );
        if extensions.is_empty() {
            minor(ui, "尚未发现扩展。添加后即可在这里启用和运行。", pal);
        }
        for ext in extensions {
            rule(ui, pal);
            ui.push_id(&ext.identifier, |ui| {
                let mut enabled = settings.extension_enabled(&ext.identifier);
                let reason = unavailable_reason(ext, enabled, has_text);
                row(
                    ui,
                    103.0,
                    |ui| {
                        ui.horizontal(|ui| {
                            let (rect, _) =
                                ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                            paint_glyph(
                                ui.painter(),
                                rect,
                                Glyph::extension(&ext.identifier),
                                pal.weak,
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&ext.name)
                                        .font(theme::label_font(theme::TEXT_LABEL))
                                        .color(pal.text),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&ext.name);
                        });
                        // A visible reason, not just a mouse-only tooltip.
                        minor(ui, reason.as_deref().unwrap_or(&ext.description), pal);
                    },
                    |ui| {
                        if widgets::switch(ui, &mut enabled, &ext.name, pal).changed() {
                            settings.set_extension_enabled(&ext.identifier, enabled);
                            changed = true;
                        }
                        let resp = ui
                            .add_enabled_ui(reason.is_none(), |ui| {
                                widgets::button(ui, "执行", false, pal)
                            })
                            .inner;
                        if resp
                            .on_hover_text(format!("使用所选文字执行{}", ext.name))
                            .on_disabled_hover_text(reason.as_deref().unwrap_or(""))
                            .clicked()
                        {
                            run = Some(ActionKey::Extension(ext.identifier.clone()));
                        }
                    },
                );
            });
        }
    });
    (changed, run, add, refresh, open_dir)
}

fn toggle(
    ui: &mut Ui,
    title: &str,
    description: &str,
    value: &mut bool,
    available: bool,
    pal: &Palette,
) -> bool {
    let mut changed = false;
    row(
        ui,
        36.0,
        |ui| {
            // The caption belongs to its own title, not to the next row's.
            ui.spacing_mut().item_spacing.y = 3.0;
            label(ui, title, pal);
            if !description.is_empty() {
                minor(ui, description, pal);
            }
        },
        |ui| {
            let resp = ui
                .add_enabled_ui(available, |ui| widgets::switch(ui, value, title, pal))
                .inner;
            changed = resp.on_disabled_hover_text(description).changed();
        },
    );
    changed
}

fn trigger(
    ui: &mut Ui,
    settings: &mut Settings,
    authorized: bool,
    status_available: bool,
    pal: &Palette,
) -> (bool, bool) {
    let mut changed = false;
    let mut request = false;
    let adhoc = !authorized && crate::mac::signing_is_adhoc();
    card(ui, pal, 8, |ui| {
        row(
            ui,
            188.0,
            |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                label(ui, "辅助功能权限", pal);
                let (light, state) = if authorized {
                    (pal.good, "已授权 · 支持跨 App 选区")
                } else if adhoc {
                    (pal.warn, "未授权 · 临时签名更新后需移除旧条目再重加")
                } else {
                    (pal.warn, "未授权 · 仍可使用 ⌘C 或快捷键触发")
                };
                // The light belongs to the state, so the title starts where every title does.
                let font = FontId::proportional(theme::TEXT_CAPTION);
                let line = ui.fonts_mut(|f| f.row_height(&font));
                let galley = ui.painter().layout(
                    state.to_owned(),
                    font,
                    pal.weak,
                    (ui.available_width() - 11.0).max(1.0),
                );
                let (rect, resp) =
                    ui.allocate_exact_size(galley.size() + egui::vec2(11.0, 0.0), Sense::hover());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, state));
                ui.painter()
                    .circle_filled(rect.min + egui::vec2(3.0, line / 2.0), 3.0, light);
                ui.painter()
                    .galley(rect.min + egui::vec2(11.0, 0.0), galley, pal.weak);
            },
            |ui| {
                if widgets::button(ui, "系统设置…", false, pal).clicked() {
                    crate::mac::open_accessibility_settings();
                }
                let req = ui
                    .add_enabled_ui(!authorized, |ui| {
                        widgets::button(ui, "请求授权…", false, pal)
                    })
                    .inner;
                if req.on_disabled_hover_text("辅助功能已授权").clicked() {
                    request = true;
                }
            },
        );
    });
    ui.add_space(12.0);
    card(ui, pal, 8, |ui| {
        changed |= toggle(
            ui,
            "跨 App 选中即弹出",
            "读取前台 App 选区，不改动剪贴板",
            &mut settings.external_selection,
            true,
            pal,
        );
        if settings.external_selection {
            rule(ui, pal);
            changed |= toggle(
                ui,
                "兼容取词",
                "微信等 App 读不到选区时，借用拷贝取词并还原剪贴板",
                &mut settings.borrow_clipboard,
                true,
                pal,
            );
            if settings.borrow_clipboard {
                rule(ui, pal);
                changed |= toggle(
                    ui,
                    "在 Cage 里也取词",
                    "松开鼠标后代按一次 ⌘C；在 Cage 的终端里会中断正在运行的命令",
                    &mut settings.cage_selection,
                    true,
                    pal,
                );
            }
        }
        rule(ui, pal);
        changed |= toggle(
            ui,
            "复制时弹出（⌘C）",
            "无需辅助功能权限",
            &mut settings.external_clipboard,
            true,
            pal,
        );
        rule(ui, pal);
        changed |= toggle(
            ui,
            "全局快捷键唤起",
            "无需辅助功能权限，随时呼出当前选区或剪贴板",
            &mut settings.global_hotkey_enabled,
            true,
            pal,
        );
        if settings.global_hotkey_enabled {
            let mut preset_idx = HotkeyPreset::ALL
                .iter()
                .position(|p| *p == settings.global_hotkey_preset)
                .unwrap_or(0);
            if widgets::segmented(
                ui,
                "hotkey-preset",
                &mut preset_idx,
                &HotkeyPreset::ALL.map(HotkeyPreset::label),
                pal,
            ) {
                settings.global_hotkey_preset = HotkeyPreset::ALL[preset_idx];
                changed = true;
            }
        }
        rule(ui, pal);
        changed |= toggle(
            ui,
            "自动激活命令",
            "主页选中文字后点亮九格命令",
            &mut settings.auto_show,
            true,
            pal,
        );
        rule(ui, pal);
        let menu_only_requested = settings.menu_bar_only;
        changed |= toggle(
            ui,
            "仅在菜单栏显示",
            if status_available {
                "隐藏 Dock 图标，可从访达重开"
            } else {
                "菜单栏入口不可用，保留 Dock 图标"
            },
            &mut settings.menu_bar_only,
            status_available || menu_only_requested,
            pal,
        );
    });
    ui.add_space(12.0);
    card(ui, pal, 8, |ui| {
        ui.spacing_mut().interact_size.y = 26.0;
        // Zoomed in, the choices need the whole width, so the title moves above them.
        let beside = ui.available_width() >= 390.0;
        let layout = if beside {
            Layout::left_to_right(Align::Center)
        } else {
            Layout::top_down(Align::Min)
        };
        let height = if beside { 26.0 } else { 0.0 };
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), height), layout, |ui| {
            label(ui, "默认搜索引擎", pal);
            if beside {
                ui.add_space(8.0);
            }
            let mut engine_idx = SearchEngine::ALL
                .iter()
                .position(|e| *e == settings.search_engine)
                .unwrap_or(0);
            if widgets::segmented(
                ui,
                "search-engine",
                &mut engine_idx,
                &SearchEngine::ALL.map(SearchEngine::label),
                pal,
            ) {
                settings.search_engine = SearchEngine::ALL[engine_idx];
                changed = true;
            }
        });
        if settings.search_engine == SearchEngine::Custom {
            ui.horizontal(|ui| {
                let tpl_label = minor(ui, "模板", pal);
                let edit = ui
                    .add(
                        egui::TextEdit::singleline(&mut settings.custom_search_url)
                            .desired_width((ui.available_width() - 40.0).max(120.0))
                            .hint_text("https://kagi.com/search?q={q}")
                            .align(Align2::LEFT_CENTER)
                            .char_limit(240),
                    )
                    .labelled_by(tpl_label.id);
                if edit.changed() {
                    changed = true;
                }
            });
            let trimmed = settings.custom_search_url.trim();
            let lower = trimmed.to_ascii_lowercase();
            let valid = (lower.starts_with("https://") || lower.starts_with("http://"))
                && trimmed.contains("{q}");
            if !valid {
                minor(
                    ui,
                    "需以 https:// 或 http:// 开头并包含 {q}，否则暂按 Google 打开",
                    pal,
                );
            }
        }
    });
    (changed, request)
}

fn parse_percent(text: &str, min: u8) -> Option<u8> {
    let raw = text.trim();
    let s = raw.strip_suffix('%').unwrap_or(raw).trim_end();
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse::<u8>().ok().filter(|v| (min..=100).contains(v))
}

fn percent_control(
    ui: &mut Ui,
    title: &str,
    min: u8,
    draft: &mut Option<String>,
    value: &mut f32,
    pal: &Palette,
) -> bool {
    let mut changed = false;
    ui.push_id(title, |ui| {
        let number = (*value * 100.0).round().clamp(f32::from(min), 100.0) as u8;
        let mut text = draft.take().unwrap_or_else(|| number.to_string());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let name = label(ui, title, pal);
            let mut step = 0i16;
            if small_button(
                ui,
                "−",
                &format!("减小{title} 5%"),
                number > min,
                "已是最小值",
                pal,
            ) {
                step = -5;
            }
            let edit = ui
                .add(
                    egui::TextEdit::singleline(&mut text)
                        .desired_width(40.0)
                        .align(Align2::LEFT_CENTER)
                        .char_limit(5),
                )
                .labelled_by(name.id);
            label(ui, "%", pal);
            if small_button(
                ui,
                "+",
                &format!("增大{title} 5%"),
                number < 100,
                "已是最大值",
                pal,
            ) {
                step = 5;
            }
            let parsed = parse_percent(&text, min);
            let result = if step != 0 {
                Some((i16::from(number) + step).clamp(i16::from(min), 100) as u8)
            } else if edit.changed() {
                parsed
            } else {
                None
            };
            if let Some(n) = result {
                let v = f32::from(n) / 100.0;
                if (*value - v).abs() > f32::EPSILON {
                    *value = v;
                    changed = true;
                }
            }
            let escape = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape));
            if step == 0 && !escape && (edit.has_focus() || parsed.is_none()) {
                *draft = Some(text);
            }
        });
        if draft
            .as_deref()
            .is_some_and(|s| parse_percent(s, min).is_none())
        {
            minor(ui, format!("请输入 {min}–100 的整数"), pal);
        }
    });
    changed
}

fn parse_rgb(input: &str) -> Option<[u8; 3]> {
    let s = input.trim();
    let hex = s.strip_prefix('#').unwrap_or(s);
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some([
        u8::from_str_radix(&hex[..2], 16).ok()?,
        u8::from_str_radix(&hex[2..4], 16).ok()?,
        u8::from_str_radix(&hex[4..], 16).ok()?,
    ])
}

fn appearance(
    ui: &mut Ui,
    prefs: &mut Prefs,
    settings: &mut Settings,
    extensions: &[Extension],
    pal: &Palette,
) -> bool {
    let mut changed = false;
    // The open colour editor has to fit the smallest window; otherwise breathe.
    let vpad = if prefs.spectrum.is_some() { 4 } else { 8 };
    card(ui, pal, vpad, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        // Keep role swatches in one place whether or not a draft is open. When opened,
        // its complete transaction (picker, sample, Hex, apply/cancel) comes first.
        let was_open = prefs.spectrum.is_some();
        changed |= spectrum::show(ui, &mut prefs.spectrum, settings, pal);
        if !was_open && prefs.spectrum.is_some() {
            ui.ctx().request_repaint();
        }
        rule(ui, pal);
        ui.columns(2, |cols| {
            changed |= percent_control(
                &mut cols[0],
                "大小",
                0,
                &mut prefs.percent_drafts[0],
                &mut settings.popup_size,
                pal,
            );
            changed |= percent_control(
                &mut cols[1],
                "不透明度",
                35,
                &mut prefs.percent_drafts[1],
                &mut settings.popup_opacity,
                pal,
            );
        });
        rule(ui, pal);
        label(ui, "配色模式", pal);
        const MODES: [ColorMode; 5] = [
            ColorMode::Auto,
            ColorMode::AutoInverse,
            ColorMode::Light,
            ColorMode::Dark,
            ColorMode::Custom,
        ];
        // Selecting Custom opens the editor. Even the mode switch stays transactional.
        let mut mode = if prefs.spectrum.is_some() {
            4
        } else {
            MODES
                .iter()
                .position(|m| *m == settings.color_mode)
                .unwrap_or_default()
        };
        if widgets::segmented(ui, "mode", &mut mode, &MODES.map(ColorMode::label), pal) {
            if MODES[mode] == ColorMode::Custom {
                prefs.open_spectrum(settings);
                ui.ctx().request_repaint();
            } else {
                prefs.cancel_spectrum();
                changed |= settings.color_mode != MODES[mode];
                settings.color_mode = MODES[mode];
            }
        }
        rule(ui, pal);
        ui.columns(2, |cols| {
            label(&mut cols[0], "弹出位置", pal);
            let mut location = usize::from(settings.popup_under);
            if widgets::segmented(
                &mut cols[0],
                "position",
                &mut location,
                &["选区上方", "选区下方"],
                pal,
            ) {
                settings.popup_under = location == 1;
                changed = true;
            }
            cols[0].add_space(6.0);
            label(&mut cols[0], "流光", pal);
            let mut glow = Glow::ALL
                .iter()
                .position(|glow| *glow == settings.glow)
                .unwrap_or_default();
            let names = Glow::ALL.map(Glow::label);
            if widgets::segmented(&mut cols[0], "glow", &mut glow, &names, pal) {
                settings.glow = Glow::ALL[glow];
                changed = true;
            }
            changed |= toggle(
                &mut cols[1],
                "显示操作名称",
                "图标旁显示文字",
                &mut settings.show_labels,
                true,
                pal,
            );
            cols[1].add_space(6.0);
            changed |= toggle(
                &mut cols[1],
                "指向时放大",
                "像 Dock 一样鼓起",
                &mut settings.magnify,
                true,
                pal,
            );
        });
        if prefs.spectrum.is_none() {
            rule(ui, pal);
            ui.horizontal(|ui| {
                label(ui, "实时预览", pal);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    minor(ui, "选中普通文字时 · 把指针移上去试试", pal);
                });
            });
            preview_well(ui, settings, extensions, pal);
        }
    });
    changed
}

fn preview_well(ui: &mut Ui, settings: &Settings, extensions: &[Extension], pal: &Palette) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 64.0), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, theme::RADIUS_CONTROL, pal.glass_group);
    painter.rect_stroke(
        rect,
        theme::RADIUS_CONTROL,
        Stroke::new(0.5, pal.control_stroke),
        StrokeKind::Inside,
    );
    let mut items: Vec<_> = settings
        .actions
        .iter()
        // As for a few ordinary words, which is what gets selected most.
        .filter(|a| a.enabled && crate::model::applies(a.id, "示例选区", false))
        .map(|a| BarItem {
            title: a.id.title().into(),
            glyph: Glyph::from(a.id),
            enabled: true,
            shortcut: a.id.shortcut(),
        })
        .collect();
    items.extend(
        extensions
            .iter()
            .filter(|ext| settings.extension_enabled(&ext.identifier) && ext.runnable())
            .map(|ext| BarItem {
                title: ext.name.clone(),
                glyph: Glyph::extension(&ext.identifier),
                enabled: true,
                shortcut: None,
            }),
    );
    if items.is_empty() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "选中普通文字时没有可用的操作",
            FontId::proportional(theme::TEXT_LABEL),
            pal.weak,
        );
        return;
    }
    let sign = if settings.popup_under { 1.0 } else { -1.0 };
    let sample = rect.center() - egui::vec2(0.0, sign * 20.0);
    painter.rect_filled(
        Rect::from_center_size(sample, egui::vec2(76.0, 15.0)),
        4,
        pal.hover_bg,
    );
    painter.text(
        sample,
        Align2::CENTER_CENTER,
        "示例选区",
        FontId::proportional(theme::TEXT_CAPTION),
        pal.weak,
    );
    bar::paint_preview_interactive(
        ui,
        rect.translate(egui::vec2(0.0, sign * 8.0)),
        settings,
        &items,
        pal.dark,
    );
}

fn software(
    ui: &mut Ui,
    prefs: &mut Prefs,
    settings: &mut Settings,
    extensions: &[Extension],
    pal: &Palette,
) -> bool {
    let mut changed = false;
    let preview = crate::PREVIEW_BUILD;
    card(ui, pal, 8, |ui| {
        row(
            ui,
            100.0,
            |ui| {
                label(ui, crate::APP_TITLE, pal);
                minor(
                    ui,
                    format!(
                        "版本 {} · {}",
                        env!("CARGO_PKG_VERSION"),
                        if preview { "预览版" } else { "正式版" }
                    ),
                    pal,
                );
            },
            |ui| {
                let busy = prefs.update_rx.is_some();
                let resp = ui
                    .add_enabled_ui(!preview && !busy, |ui| {
                        widgets::button(ui, "检查更新", false, pal)
                    })
                    .inner;
                if resp
                    .on_disabled_hover_text(if preview {
                        "预览版不检查更新"
                    } else {
                        "正在查询版本"
                    })
                    .clicked()
                {
                    prefs.start_check(ui.ctx());
                }
            },
        );
        if let Some(note) = &prefs.update_message {
            minor(ui, note, pal);
        }
        rule(ui, pal);
        let status = *prefs.login_status.get_or_insert_with(|| {
            if preview {
                LoginStatus::Disabled
            } else {
                login::status()
            }
        });
        {
            let mut auto = !preview && settings.auto_update;
            if toggle(
                ui,
                "自动检查更新",
                if preview {
                    "预览版不检查更新"
                } else {
                    "启动时查询公开发布版本"
                },
                &mut auto,
                !preview,
                pal,
            ) {
                settings.auto_update = auto;
                changed = true;
            }
            rule(ui, pal);
            let mut login_on = !matches!(status, LoginStatus::Disabled);
            let login_desc = if preview {
                "预览版不修改登录项"
            } else if status == LoginStatus::RequiresApproval {
                "请在系统设置 › 登录项中允许「拾字」"
            } else {
                "使用系统原生登录项启动"
            };
            if toggle(ui, "登录时启动", login_desc, &mut login_on, !preview, pal) {
                match login::set_enabled(login_on) {
                    Ok(next_status) => {
                        prefs.login_status = Some(next_status);
                        prefs.login_note = None;
                    }
                    Err(error) => prefs.login_note = Some(error),
                }
            }
        }
        if status == LoginStatus::RequiresApproval {
            ui.horizontal(|ui| {
                minor(ui, "需要在系统登录项设置中确认允许「拾字」", pal);
                if widgets::button(ui, "登录项设置…", false, pal).clicked() {
                    crate::mac::open_login_items_settings();
                }
            });
        }
        if let Some(note) = &prefs.login_note {
            minor(ui, note, pal);
        }
        rule(ui, pal);
        if prefs.confirming_reset {
            minor(
                ui,
                "恢复默认设置？将重置动作顺序、启停、触发和外观，并删除 AI 接口、密钥和自定义命令；保留扩展文件及系统登录项。",
                pal,
            );
            ui.horizontal(|ui| {
                if widgets::button(ui, "取消", false, pal).clicked() {
                    prefs.confirming_reset = false;
                }
                if widgets::button(ui, "确认恢复", true, pal).clicked() {
                    let keyed = settings.ai.providers.iter().any(|p| !p.key_tail.is_empty());
                    prefs.ai.reset(ui.ctx(), keyed);
                    *settings = Settings::fresh();
                    settings.sync_extensions(
                        &extensions
                            .iter()
                            .map(|e| e.identifier.clone())
                            .collect::<Vec<_>>(),
                    );
                    prefs.percent_drafts = Default::default();
                    prefs.cancel_spectrum();
                    prefs.selected_action = None;
                    prefs.confirming_reset = false;
                    prefs.reset_note = true;
                    changed = true;
                }
            });
        } else {
            let restored = prefs.reset_note;
            row(
                ui,
                120.0,
                |ui| {
                    let text = if restored {
                        "已恢复默认设置"
                    } else {
                        "重置偏好，不移除扩展"
                    };
                    ui.horizontal(|ui| minor(ui, text, pal));
                },
                |ui| {
                    if widgets::button(ui, "恢复默认设置", false, pal).clicked() {
                        prefs.confirming_reset = true;
                        prefs.reset_note = false;
                    }
                },
            );
        }
    });
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Margin;

    fn click(pos: egui::Pos2) -> Vec<egui::Event> {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        vec![egui::Event::PointerMoved(pos), button(true), button(false)]
    }

    // Check laid-out glyphs, not just the string: a truncated egui galley
    // retains its original text even after it replaces glyphs with an ellipsis.
    #[test]
    fn trigger_page_keeps_words_apart_when_zoomed_in() {
        let ctx = Context::default();
        crate::theme::install_fonts(&ctx);
        // The page is 280 pt wide at 150% zoom in the smallest window.
        for width in [280.0, 360.0, 440.0, 520.0] {
            let mut settings = Settings::fresh();
            settings.external_selection = true;
            let mut output = Default::default();
            for _ in 0..2 {
                output = ctx.run_ui(Default::default(), |ui| {
                    let pal = theme::main_palette(ui.ctx());
                    ui.set_max_width(width);
                    trigger(ui, &mut settings, false, true, &pal);
                });
                output.textures_delta.clear();
            }
            let texts: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some((
                        t.galley.text().to_owned(),
                        t.galley.rect.translate(t.pos.to_vec2()).shrink(0.5),
                    )),
                    _ => None,
                })
                .collect();
            assert!(texts.iter().any(|t| t.0 == "DuckDuckGo"));
            for (i, a) in texts.iter().enumerate() {
                for b in &texts[i + 1..] {
                    assert!(!a.1.intersects(b.1), "{width}: {a:?} over {b:?}");
                }
            }
        }
    }

    fn text_rects(output: &egui::FullOutput, name: &str) -> Vec<Rect> {
        output
            .shapes
            .iter()
            .filter_map(|shape| {
                let egui::Shape::Text(t) = &shape.shape else {
                    return None;
                };
                if t.galley.text() != name {
                    return None;
                }
                assert!(
                    !t.galley.elided && t.galley.rows.len() == 1,
                    "{name} did not fit on one line"
                );
                assert!(
                    shape.clip_rect.contains_rect(t.visual_bounding_rect()),
                    "{name} was clipped"
                );
                Some(t.galley.rect.translate(t.pos.to_vec2()))
            })
            .collect()
    }

    #[test]
    fn complete_color_draft_is_above_the_fold_in_both_small_windows() {
        // Reserve the real 36pt tab strip, 16pt gutters and the page's top padding.
        for (w, h) in [(520.0, 332.0), (480.0, 310.0)] {
            let ctx = Context::default();
            crate::theme::install_fonts(&ctx);
            let mut settings = Settings::fresh();
            settings.popup_size = 1.0; // widest/tallest sample
            settings.custom_bg = [0x77; 4];
            settings.custom_fg = [0x77; 4]; // also exercise the contrast warning
            let mut prefs = Prefs::default();
            prefs.open_spectrum(&settings);
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                    ..Default::default()
                },
                |ui| {
                    ui.add_space(36.0);
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        egui::Frame::new()
                            .inner_margin(Margin::symmetric(16, 0))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.spacing_mut().item_spacing = egui::vec2(8.0, 4.0);
                                let pal = crate::theme::main_palette(ui.ctx());
                                ui.add_space(10.0);
                                assert!(!appearance(ui, &mut prefs, &mut settings, &[], &pal));
                            });
                    });
                },
            );
            output.textures_delta.clear();
            let visible = Rect::from_min_max(egui::pos2(16.0, 36.0), egui::pos2(w - 16.0, h));
            let one = |name| {
                let r = text_rects(&output, name);
                assert_eq!(r.len(), 1, "{name} at {w} × {h}");
                assert!(
                    visible.contains_rect(r[0]),
                    "{name} outside the first screen: {:?}",
                    r[0]
                );
                r[0]
            };
            let swatches = [one("背景"), one("文字"), one("高亮")];
            let controls = [one("Hex"), one("#777777"), one("应用"), one("取消")];
            let sample = one("浮条样张");
            let ring = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Mesh(m) if (m.calc_bounds().width() - 120.0).abs() < 0.1 => {
                        let r = m.calc_bounds();
                        assert!(s.clip_rect.contains_rect(r));
                        Some(r)
                    }
                    _ => None,
                })
                .expect("complete 120pt hue ring");
            assert!(visible.contains_rect(ring));
            assert!(swatches
                .iter()
                .all(|r| r.top() > visible.top() && r.bottom() < ring.top()));
            assert!(controls
                .iter()
                .all(|r| r.left() > ring.right() && r.bottom() < sample.top()));
            assert!(controls
                .windows(2)
                .all(|pair| pair[0].right() < pair[1].left()));
            assert!(sample.left() > ring.right());
            // Check the painted three-cell sample too, not just its caption.
            let bar_height = crate::model::PopupConfig::update(settings.popup_size).button_height;
            let sample_bar = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Rect(r)
                        if r.rect.left() > ring.right()
                            && r.rect.top() > sample.bottom()
                            && r.rect.width() > 150.0
                            && (r.rect.height() - bar_height).abs() < 0.1 =>
                    {
                        assert!(s.clip_rect.contains_rect(r.rect));
                        Some(r.rect)
                    }
                    _ => None,
                })
                .expect("complete painted popup sample");
            assert!(visible.contains_rect(sample_bar));
            assert!(
                one("大小").top() > ring.bottom() && one("不透明度").top() > sample_bar.bottom()
            );
        }
    }

    #[test]
    fn row_hover_fades_in_and_out_instead_of_switching() {
        if crate::mac::reduce_motion() {
            return; // The system setting makes every transition instant by design.
        }
        let ctx = Context::default();
        crate::theme::install_fonts(&ctx);
        let mut settings = Settings::fresh();
        let mut prefs = Prefs::default();
        let mut frame = 0;
        let mut draw = |pos: egui::Pos2| {
            frame += 1;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    time: Some(f64::from(frame) / 120.0),
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(560.0, 700.0),
                    )),
                    events: vec![egui::Event::PointerMoved(pos)],
                    ..Default::default()
                },
                |ui| {
                    let pal = crate::theme::main_palette(ui.ctx());
                    actions(ui, &mut prefs, &mut settings, &pal);
                },
            );
            output.textures_delta.clear();
            output
        };
        let away = egui::pos2(300.0, 690.0);
        let row = text_rects(&draw(away), "拷贝")[0].center();
        let wash = |output: &egui::FullOutput| {
            output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Rect(r)
                        if r.rect.contains(row)
                            && r.rect.height() < 40.0
                            && r.stroke.width == 0.0 =>
                    {
                        Some(r.fill.a())
                    }
                    _ => None,
                })
                .max()
                .unwrap_or(0)
        };
        let entering: Vec<u8> = (0..60).map(|_| wash(&draw(row))).collect();
        let full = *entering.last().unwrap();
        assert!(full > 0, "the hovered row is washed");
        assert!(entering.iter().any(|a| (1..full).contains(a)));
        let leaving: Vec<u8> = (0..60).map(|_| wash(&draw(away))).collect();
        assert!(leaving.iter().any(|a| (1..full).contains(a)));
        assert_eq!(*leaving.last().unwrap(), 0);
    }

    #[test]
    fn chinese_action_names_fit_beside_working_reorder_and_visibility_controls() {
        use crate::model::ActionId;
        let ctx = Context::default();
        crate::theme::install_fonts(&ctx);
        // Also exercise a width below the main window's supported minimum.
        for width in [320.0, 560.0, 640.0] {
            let mut settings = Settings::fresh();
            let mut prefs = Prefs::default();
            let mut draw = |settings: &mut Settings, events| {
                let mut changed = false;
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 700.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        egui::Frame::new()
                            .inner_margin(Margin::symmetric(18, 10))
                            .show(ui, |ui| {
                                let pal = crate::theme::main_palette(ui.ctx());
                                changed = actions(ui, &mut prefs, settings, &pal);
                            });
                    },
                );
                output.textures_delta.clear(); // No GPU consumer in this test.
                (changed, output)
            };
            let (_, output) = draw(&mut settings, vec![]);
            // The header is painted first, so its arrows are the first two 14 pt marks.
            let mut arrows: Vec<_> = output
                .shapes
                .iter()
                .map(|shape| shape.shape.visual_bounding_rect())
                .filter(|r| (r.width() - 14.0).abs() < 0.1 && (r.height() - 14.0).abs() < 0.1)
                .collect();
            arrows.truncate(2);
            arrows.sort_by(|a, b| a.left().total_cmp(&b.left()));
            assert_eq!(arrows.len(), 2);
            assert!(
                text_rects(&output, "上移").is_empty() && text_rects(&output, "下移").is_empty(),
                "the reorder controls are icon-only; the words live in their accessible names"
            );
            let (up, down) = (arrows[0].center(), arrows[1].center());
            assert!(up.x < down.x && (up.y - down.y).abs() < 1.0);
            let mut last_bottom = up.y;
            for id in ActionId::ALL {
                let title = text_rects(&output, id.title());
                assert_eq!(title.len(), 1, "{width}: {}", id.title());
                let title = title[0];
                assert!(
                    title.top() > last_bottom,
                    "{width}: {} overlaps",
                    id.title()
                );
                assert!(title.left() > 18.0 + 20.0, "{width}: no glyph slot");
                assert!(title.right() < width - 18.0 - 36.0, "no room for switch");
                last_bottom = title.bottom();
            }
            let i = ActionId::ALL
                .iter()
                .position(|a| *a == ActionId::RevealFile)
                .unwrap();
            // With the first command selected, up is a disabled no-op.
            assert!(!draw(&mut settings, click(up)).0);
            let last = text_rects(&output, ActionId::ALL.last().unwrap().title())[0].center();
            assert!(!draw(&mut settings, click(last)).0);
            draw(&mut settings, vec![]);
            // The last command cannot move further down.
            assert!(!draw(&mut settings, click(down)).0);
            let target = text_rects(&output, ActionId::RevealFile.title())[0].center();
            assert!(!draw(&mut settings, click(target)).0);
            draw(&mut settings, vec![]);
            let focus = ctx.memory(|m| m.focused()).expect("row focus");
            assert!(draw(&mut settings, click(up)).0);
            assert_eq!(settings.actions[i - 1].id, ActionId::RevealFile);
            assert_eq!(ctx.memory(|m| m.focused()), Some(focus));
            draw(&mut settings, vec![]);
            assert!(draw(&mut settings, click(down)).0);
            assert_eq!(settings.actions[i].id, ActionId::RevealFile);
            assert_eq!(ctx.memory(|m| m.focused()), Some(focus));
            draw(&mut settings, vec![]);
            assert!(draw(&mut settings, click(egui::pos2(width - 36.0, target.y))).0);
            assert!(!settings.actions[i].enabled);
        }
    }

    #[test]
    fn every_settings_page_fits_the_minimum_width_and_reports_its_actions() {
        let ctx = Context::default();
        crate::theme::install_fonts(&ctx);
        let mut prefs = Prefs {
            login_status: Some(LoginStatus::Disabled),
            ..Default::default()
        };
        let mut settings = Settings::fresh();
        let extensions = [Extension {
            identifier: "example.id".into(),
            name: "长名称扩展".repeat(32),
            description: "Long extension description ".repeat(8),
            available: true,
            requirement: None,
            script: ScriptKind::AppleScriptString(String::new()),
        }];
        settings.set_extension_enabled("example.id", true);
        let mut frame = |section, events| {
            let mut result = InlineResponse::default();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(480.0, 900.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let pal = crate::theme::main_palette(ui.ctx());
                    let frame = egui::Frame::new()
                        .inner_margin(Margin::symmetric(18, 10))
                        .show(ui, |ui| {
                            result = page(
                                ui,
                                section,
                                &mut prefs,
                                &mut settings,
                                &extensions,
                                false,
                                true,
                                true,
                                &pal,
                            );
                        });
                    assert!(
                        frame.response.rect.width() <= 480.5,
                        "{section:?} overflow: {}pt",
                        frame.response.rect.width()
                    );
                },
            );
            output.textures_delta.clear(); // No GPU consumer in the headless test.
            (result, output)
        };
        let button = |output: &egui::FullOutput, name: &str| {
            output
                .shapes
                .iter()
                .find_map(|shape| {
                    if let egui::Shape::Text(t) = &shape.shape {
                        if t.galley.text() == name {
                            return Some(t.visual_bounding_rect().center());
                        }
                    }
                    None
                })
                .unwrap_or_else(|| panic!("missing inline control: {name}"))
        };
        for section in [
            Section::Actions,
            Section::Ai,
            Section::Trigger,
            Section::Appearance,
        ] {
            assert!(!frame(section, vec![]).0.changed);
        }
        let (_, output) = frame(Section::Extensions, vec![]);
        let (executed, _) = frame(Section::Extensions, click(button(&output, "执行")));
        assert_eq!(
            executed.run,
            Some(ActionKey::Extension("example.id".into()))
        );
        let page = Section::Software;
        let (_, output) = frame(page, vec![]);
        let (opened, _) = frame(page, click(button(&output, "恢复默认设置")));
        assert!(!opened.changed, "first click must not reset immediately");
        let (_, output) = frame(page, vec![]);
        let (restored, _) = frame(page, click(button(&output, "确认恢复")));
        assert!(restored.changed, "confirm must notify root to persist");
    }

    #[test]
    fn editable_values_validate_without_clamping_partial_input() {
        assert_eq!(parse_percent(" 68% ", 35), Some(68));
        for text in ["", "34", "101", "0.37", "1e2", "−1", "+40"] {
            assert_eq!(parse_percent(text, 35), None);
        }
        assert_eq!(parse_percent("0", 0), Some(0));
        assert_eq!(parse_percent("100", 35), Some(100));
        assert_eq!(parse_rgb("#a0B1c2"), Some([0xa0, 0xb1, 0xc2]));
        assert_eq!(parse_rgb("ffffff"), Some([255; 3]));
        for text in ["#", "fff", "汉字", "00-000", "0000000"] {
            assert_eq!(parse_rgb(text), None);
        }
    }
    #[cfg(feature = "preview-b")]
    #[test]
    fn preview_never_starts_an_update_even_with_an_old_enabled_setting() {
        let mut prefs = Prefs::default();
        let ctx = Context::default();
        let settings = Settings {
            auto_update: true,
            ..Settings::fresh()
        };
        prefs.check_on_launch(&ctx, &settings);
        prefs.start_check(&ctx);
        assert!(prefs.update_rx.is_none() && prefs.update_message.is_none());
    }

    #[test]
    fn update_needs_real_stable_result() {
        for data in [
            br#"{}"#.as_slice(),
            br#"{"tag_name":"bad","prerelease":false,"draft":false}"#,
            br#"{"tag_name":"v0.4.5","prerelease":true,"draft":false}"#,
        ] {
            assert!(release_message(data, "0.4.5").is_err());
        }
        let release = br#"{"tag_name":"v0.10.1","prerelease":false,"draft":false}"#;
        assert!(release_message(release, "0.9.9")
            .unwrap()
            .contains("有新版本"));
        assert!(release_message(release, "0.10.1")
            .unwrap()
            .contains("已是最新"));
        assert!(release_message(release, "0.11.0").unwrap().contains("高于"));
    }
    #[test]
    fn extension_reasons_distinguish_prerequisite_switch_and_text() {
        let mut ext = Extension {
            identifier: "id".into(),
            name: "Example".into(),
            description: String::new(),
            script: ScriptKind::AppleScriptString(String::new()),
            available: true,
            requirement: None,
        };
        assert!(unavailable_reason(&ext, true, true).is_none());
        assert!(unavailable_reason(&ext, false, true)
            .unwrap()
            .contains("停用"));
        assert!(unavailable_reason(&ext, true, false)
            .unwrap()
            .contains("选中文"));
        ext.available = false;
        ext.requirement = Some("Example.app".into());
        assert!(unavailable_reason(&ext, true, true)
            .unwrap()
            .contains("Example.app"));
        ext.available = true;
        ext.script = ScriptKind::Unsupported("JavaScript".into());
        assert!(unavailable_reason(&ext, true, true)
            .unwrap()
            .contains("JavaScript"));
    }
}
