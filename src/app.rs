use crate::bar;
use crate::clipwatch::{self, PointerInfo};
use crate::extensions::{self, Extension};
use crate::icons::{paint_app_mark, Glyph};
use crate::mac::{self, Guess, Panel, PanelContent, StatusCommand, StatusItem};
use crate::model::{self, ActionId, ActionKey, Settings};
use crate::prefs::{self, Prefs};
use crate::selectionwatch::{self, Change as SelectionChange, EditAction, Source};
use crate::theme::{self, fade, Palette};
use crate::widgets;
use crate::word;
use eframe::egui::{
    self, Align, Align2, Color32, Context, CornerRadius, FontId, Id, Key, Layout, Margin,
    Modifiers, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
    ViewportCommand,
};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type ActionStatus = Arc<Mutex<Option<(String, bool)>>>;

fn doc_id() -> Id {
    Id::unique("popbar-document")
}

const SAMPLE: &str = "选中下面任意一段文字试试看——操作栏会在指针旁边浮出来。

https://example.com

PopBar 是一个 macOS 桌面小工具：选中文字，搜索、打开链接、拷贝、剪切或粘贴就出现在手边，不必先去找菜单命令。大小、圆角、动画和颜色都可以按自己的习惯调整。

在设置里可以调整操作栏的大小、颜色和不透明度，也可以决定哪些操作出现、以什么顺序出现。装好的 PopClip 扩展（比如 Bob）也会出现在操作列表里。";

#[derive(Clone)]
struct Selection {
    start: usize,
    end: usize,
    text: String,
    rects: Vec<Rect>,
    anchor: Pos2,
}

struct Toast {
    text: String,
    at: f64,
    ok: bool,
}

struct DemoSpelling {
    selection: Selection,
    guesses: Vec<Guess>,
}

#[derive(Clone)]
enum FloatChoice {
    Action(ActionKey),
    Suggestion(Guess),
}

/// Keep the exact choices used to draw this panel, not live action indices.
struct FloatBar {
    text: String,
    pid: u32,
    source: Option<Source>,
    anchor: Pos2,
    screen: Option<Rect>,
    bounds: Rect,
    expires: Instant,
    choices: Vec<Option<FloatChoice>>,
    pending_edit: bool,
    action_status: Option<ActionStatus>,
    pressed: u32,
    outside_since: Option<Instant>,
    starting_pointer: Option<Pos2>,
}

pub struct PopBarApp {
    settings: Settings,
    prefs: Prefs,
    document: String,
    selection: Option<Selection>,
    bar_items: Vec<bar::BarItem>,
    bar_keys: Vec<ActionKey>,
    bar_anchor: Pos2,
    dismissed: bool,
    toast: Option<Toast>,
    pending_caret: Option<usize>,
    pending_restore: Option<(usize, usize)>,
    started_at: Option<f64>,
    screenshot_path: Option<PathBuf>,
    frames: u64,
    screenshot_requested: bool,
    screenshot_selection_armed: bool,
    action_status: ActionStatus,
    extensions: Vec<Extension>,
    bar_was_visible: bool,
    bar_transition_at: f64,
    bar_hovered: bool,
    spelling: Option<DemoSpelling>,
    clip_watch: Option<clipwatch::Watcher>,
    own_clipboard: Option<i64>,
    panel: Option<Panel>,
    float: Option<FloatBar>,
    selection_watch: Option<selectionwatch::Watcher>,
    selection_authorized: bool,
    status_item: Option<StatusItem>,
    status_checked_at: Option<Instant>,
    status_unplaced: u32,
    menu_window_hidden: bool,
    quitting: bool,
}

impl PopBarApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        mut settings: Settings,
        screenshot_path: Option<PathBuf>,
    ) -> Self {
        theme::install_fonts(&cc.egui_ctx);
        configure_style(&cc.egui_ctx);

        let status_item = if screenshot_path.is_none() {
            mac::track_foreground();
            StatusItem::new(cc)
        } else {
            None
        };
        let menu_window_hidden = settings.menu_bar_only
            && status_item.as_ref().is_some_and(|item| {
                if !item.set_mode(true) {
                    return false;
                }
                item.prepare_hidden_start();
                true
            });
        if settings.menu_bar_only && !menu_window_hidden && screenshot_path.is_none() {
            // Never leave the user with neither a status item nor a Dock icon.
            mac::restore_regular_activation();
            settings.menu_bar_only = false;
            settings.save();
        }

        // Pick up installed PopClip-style extensions and remember their switches.
        let extensions = extensions::discover();
        let ids: Vec<String> = extensions
            .iter()
            .map(|extension| extension.identifier.clone())
            .collect();
        if settings.sync_extensions(&ids) {
            settings.save();
        }

        // Seed the one-shot animations at zero so they can fade in later.
        cc.egui_ctx.animate_bool_with_time_and_easing(
            Id::unique("popbar-bar-alpha"),
            false,
            0.2,
            egui::emath::easing::cubic_out,
        );
        cc.egui_ctx.animate_bool_with_time_and_easing(
            Id::unique("popbar-prefs-open"),
            false,
            0.2,
            egui::emath::easing::cubic_out,
        );

        Self {
            settings,
            prefs: Prefs::default(),
            document: SAMPLE.to_owned(),
            selection: None,
            bar_items: Vec::new(),
            bar_keys: Vec::new(),
            bar_anchor: Pos2::ZERO,
            dismissed: false,
            toast: None,
            pending_caret: None,
            pending_restore: None,
            started_at: None,
            screenshot_path,
            frames: 0,
            screenshot_requested: false,
            screenshot_selection_armed: false,
            action_status: Arc::new(Mutex::new(None)),
            extensions,
            bar_was_visible: false,
            bar_transition_at: 0.0,
            bar_hovered: false,
            spelling: None,
            clip_watch: None,
            own_clipboard: None,
            panel: None,
            float: None,
            selection_watch: None,
            selection_authorized: false,
            status_item,
            status_checked_at: None,
            status_unplaced: 0,
            menu_window_hidden,
            quitting: false,
        }
    }

    fn open_window(&mut self, ctx: &Context, settings: bool) {
        self.prefs.open = settings;
        self.menu_window_hidden = false;
        // Opening a window must not bring the Dock icon back in menu-bar mode.
        if self.settings.menu_bar_only {
            if let Some(item) = &self.status_item {
                item.set_mode(true);
            }
        }
        if let Some(item) = &self.status_item {
            item.open_window();
        }
        // The root window may be hidden at the winit level. Tell eframe to
        // make it visible again, otherwise it would keep running logic-only
        // and never paint the window we just ordered front.
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        ctx.request_repaint();
    }

    fn apply_display_mode(&mut self, ctx: &Context, only: bool) -> bool {
        if !self
            .status_item
            .as_ref()
            .is_some_and(|item| item.set_mode(only))
        {
            self.toast = Some(Toast {
                text: "暂时无法使用菜单栏入口，窗口和 Dock 图标会保留".to_owned(),
                at: ctx.input(|input| input.time),
                ok: false,
            });
            return false;
        }
        self.settings.menu_bar_only = only;
        // Layout is asynchronous; let the item settle before checking that the
        // system actually placed it in the bar.
        self.status_checked_at = Some(Instant::now());
        self.status_unplaced = 0;
        if only {
            self.prefs.open = false;
            self.menu_window_hidden = true;
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        } else {
            self.open_window(ctx, self.prefs.open);
        }
        true
    }

    /// macOS silently parks status items it cannot fit (with a full menu bar
    /// they never appear). Without this, menu-bar-only mode can leave the app
    /// with no visible entry point at all. Restore the Dock icon and the window.
    fn fall_back_from_hidden_status_item(&mut self, ctx: &Context) {
        if let Some(item) = &self.status_item {
            item.set_mode(false);
        } else {
            mac::restore_regular_activation();
        }
        self.settings.menu_bar_only = false;
        self.settings.save();
        self.menu_window_hidden = false;
        self.open_window(ctx, false);
        self.toast = Some(Toast {
            text: "菜单栏已满，PopBar 图标被系统隐藏了；已恢复 Dock 图标".to_owned(),
            at: ctx.input(|input| input.time),
            ok: false,
        });
    }

    fn refresh_extensions(&mut self) {
        self.extensions = extensions::discover();
        let ids: Vec<String> = self
            .extensions
            .iter()
            .map(|extension| extension.identifier.clone())
            .collect();
        if self.settings.sync_extensions(&ids) {
            self.settings.save();
        }
    }

    fn arm_pending_cursor(&mut self, ctx: &Context) {
        if let Some(caret) = self.pending_caret.take() {
            let mut state = egui::TextEdit::load_state(ctx, doc_id()).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(
                    egui::text::CCursor::new(caret),
                )));
            egui::TextEdit::store_state(ctx, doc_id(), state);
            ctx.memory_mut(|m| m.request_focus(doc_id()));
            self.selection = None;
        }
        if let Some((start, end)) = self.pending_restore.take() {
            let mut state = egui::TextEdit::load_state(ctx, doc_id()).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(start),
                    egui::text::CCursor::new(end),
                )));
            egui::TextEdit::store_state(ctx, doc_id(), state);
            ctx.memory_mut(|m| m.request_focus(doc_id()));
        }
    }

    fn arm_screenshot_selection(&mut self, ctx: &Context) {
        if self.screenshot_path.is_none() || self.screenshot_selection_armed {
            return;
        }
        if self.frames < 4 {
            return;
        }
        let needle = "https://example.com";
        if let Some(byte) = self.document.find(needle) {
            let start = self.document[..byte].chars().count();
            let end = start + needle.chars().count();
            let mut state = egui::TextEdit::load_state(ctx, doc_id()).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(start),
                    egui::text::CCursor::new(end),
                )));
            egui::TextEdit::store_state(ctx, doc_id(), state);
            ctx.memory_mut(|m| m.request_focus(doc_id()));
            self.dismissed = false;
        }
        self.screenshot_selection_armed = true;
    }

    fn replace_selection(&mut self, start: usize, end: usize, insert: &str) {
        let start = start.min(self.document.chars().count());
        let end = end.min(self.document.chars().count()).max(start);
        let bs = model::char_to_byte(&self.document, start);
        let be = model::char_to_byte(&self.document, end);
        let caret = start + insert.chars().count();
        let mut next = String::with_capacity(self.document.len() + insert.len());
        next.push_str(&self.document[..bs]);
        next.push_str(insert);
        next.push_str(&self.document[be..]);
        self.document = next;
        self.pending_caret = Some(caret);
        self.selection = None;
    }

    fn perform_action(&mut self, ctx: &Context, key: ActionKey) {
        let Some(selection) = self.selection.clone() else {
            return;
        };
        if key == ActionKey::Builtin(ActionId::Spelling) {
            let guesses = mac::spelling_guesses(&selection.text);
            if guesses.is_empty() {
                self.toast = Some(Toast {
                    text: "没有拼写建议".into(),
                    at: ctx.input(|i| i.time),
                    ok: true,
                });
            } else {
                self.spelling = Some(DemoSpelling { selection, guesses });
            }
            return;
        }
        let message = self.perform_on(
            key,
            selection.text.clone(),
            Some((selection.start, selection.end)),
            Arc::clone(&self.action_status),
            ctx,
        );
        self.dismissed = true;
        if let Some((text, ok)) = message {
            self.toast = Some(Toast {
                text,
                at: ctx.input(|i| i.time),
                ok,
            });
        }
    }

    /// Handle text-only actions and edits to the demo. External mutations
    /// use a verified source token and never go through this local editor.
    fn perform_on(
        &mut self,
        key: ActionKey,
        text: String,
        edit: Option<(usize, usize)>,
        status: ActionStatus,
        ctx: &Context,
    ) -> Option<(String, bool)> {
        let mut message: Option<(String, bool)> = None;

        match key {
            ActionKey::Builtin(action) => match action {
                ActionId::Copy => match set_clipboard(&text) {
                    Ok(count) => {
                        self.own_clipboard = Some(count);
                        if let Some((start, end)) = edit {
                            self.pending_restore = Some((start, end));
                        }
                        message = Some(("已拷贝".to_owned(), true));
                    }
                    Err(err) => message = Some((format!("无法访问剪贴板：{err}"), false)),
                },
                ActionId::Cut => match edit {
                    Some((start, end)) => match set_clipboard(&text) {
                        Ok(count) => {
                            self.own_clipboard = Some(count);
                            self.replace_selection(start, end, "");
                            message = Some(("已剪切".to_owned(), true));
                        }
                        Err(err) => message = Some((format!("无法访问剪贴板：{err}"), false)),
                    },
                    None => message = Some(("剪切需要在本窗口里选择文字".to_owned(), false)),
                },
                ActionId::Paste => match edit {
                    Some((start, end)) => match get_clipboard() {
                        Ok(pasted) if !pasted.is_empty() => {
                            self.replace_selection(start, end, &pasted);
                            message = Some(("已粘贴".to_owned(), true));
                        }
                        Ok(_) => message = Some(("剪贴板里没有文字".to_owned(), false)),
                        Err(err) => message = Some((format!("无法访问剪贴板：{err}"), false)),
                    },
                    None => message = Some(("粘贴需要在本窗口里选择文字".to_owned(), false)),
                },
                ActionId::Search => {
                    let query = percent(text.trim());
                    match open_argv(&[format!("https://www.google.com/search?q={query}").as_str()])
                    {
                        Ok(()) => message = Some(("已在浏览器中搜索".to_owned(), true)),
                        Err(err) => message = Some((format!("无法打开浏览器：{err}"), false)),
                    }
                }
                ActionId::OpenLink => {
                    let url = normalize_url(&text);
                    match open_argv(&[url.as_str()]) {
                        Ok(()) => message = Some(("已在浏览器中打开".to_owned(), true)),
                        Err(err) => message = Some((format!("无法打开链接：{err}"), false)),
                    }
                }
                ActionId::RevealFile => {
                    let path = model::expand_tilde(
                        text.trim().strip_prefix("file://").unwrap_or(text.trim()),
                    );
                    match std::process::Command::new("open")
                        .arg("-R")
                        .arg(&path)
                        .spawn()
                    {
                        Ok(_) => message = Some(("已在访达中显示".to_owned(), true)),
                        Err(err) => message = Some((format!("无法打开访达：{err}"), false)),
                    }
                }
                ActionId::Lookup => {
                    let uri = format!("dict://{}", percent(text.trim()));
                    match open_argv(&[uri.as_str()]) {
                        Ok(()) => message = Some(("已在词典中查询".to_owned(), true)),
                        Err(err) => message = Some((format!("无法打开词典：{err}"), false)),
                    }
                }
                ActionId::Spelling => return None, // handled by the two popup presenters
                ActionId::Mail => {
                    let uri = format!("mailto:{}", percent(text.trim()));
                    match open_argv(&[uri.as_str()]) {
                        Ok(()) => message = Some(("已在邮件中打开".to_owned(), true)),
                        Err(err) => message = Some((format!("无法打开邮件：{err}"), false)),
                    }
                }
            },
            ActionKey::Extension(id) => {
                let extension = self
                    .extensions
                    .iter()
                    .find(|extension| extension.identifier == id)
                    .cloned();
                match extension {
                    Some(extension) if extension.runnable() => {
                        // Extensions run on a worker thread so Bob can take
                        // its time without freezing the window. Their scripts
                        // use PopClip's text placeholder convention.
                        let name = extension.name.clone();
                        if !extensions::is_bob(&extension.identifier) {
                            message = Some((format!("正在交给 {name}…"), true));
                        }
                        let ctx = ctx.clone();
                        std::thread::spawn(move || {
                            let outcome = extensions::execute(&extension, &text);
                            if let Ok(mut slot) = status.lock() {
                                *slot = Some(outcome);
                            }
                            ctx.request_repaint_of(egui::ViewportId::ROOT);
                        });
                    }
                    Some(extension) => {
                        let reason = match &extension.script {
                            extensions::ScriptKind::Unsupported(reason) => reason.clone(),
                            _ => extension
                                .requirement
                                .clone()
                                .map(|app| format!("{app} 还没有安装"))
                                .unwrap_or_else(|| "这个扩展暂时不可用".to_owned()),
                        };
                        message = Some((reason, false));
                    }
                    None => message = Some(("找不到这个扩展，可能已被移除".to_owned(), false)),
                }
            }
        }

        message
    }

    fn draw_header(&mut self, ui: &mut Ui, pal: &Palette) {
        ui.horizontal(|ui| {
            let (mark_rect, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
            paint_app_mark(ui.painter(), mark_rect);
            ui.add_space(9.0);
            ui.vertical(|ui| {
                ui.add_space(1.0);
                ui.label(RichText::new("PopBar").size(14.5).strong().color(pal.text));
                ui.label(RichText::new("选中即用").size(10.0).color(pal.weak));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::icon_button(ui, Glyph::Gear, "设置  ⌘,", pal).clicked() {
                    self.prefs.open = true;
                }
                ui.add_space(2.0);
                ui.label(RichText::new("设置").size(11.0).color(pal.weak));
            });
        });
    }

    fn draw_document(&mut self, ui: &mut Ui, pal: &Palette) {
        ui.label(RichText::new("示例文稿").size(11.0).color(pal.weak));
        ui.add_space(5.0);

        let frame = egui::Frame::new()
            .fill(pal.card_bg)
            .stroke(Stroke::new(0.7, pal.card_stroke))
            .corner_radius(CornerRadius::same(13))
            .inner_margin(Margin::symmetric(24, 18));

        let mut doc_output: Option<egui::text_edit::TextEditOutput> = None;
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            let width = ui.available_width();
            egui::ScrollArea::vertical()
                .id_salt("popbar-doc-scroll")
                .auto_shrink([false, false])
                .max_height(200.0)
                .show(ui, |ui| {
                    let output = egui::TextEdit::multiline(&mut self.document)
                        .id(doc_id())
                        .font(theme::reading_font(16.0))
                        .text_color(pal.text)
                        .frame(egui::Frame::NONE)
                        .margin(Margin::ZERO)
                        .desired_width(width)
                        .min_size(Vec2::new(0.0, 200.0))
                        .align(Align2::LEFT_TOP)
                        .lock_focus(true)
                        .show(ui);
                    doc_output = Some(output);
                });
        });

        let focused = ui.memory(|m| m.has_focus(doc_id()));
        let mut new_selection: Option<Selection> = None;

        if let Some(output) = &doc_output {
            if let Some(range) = output.cursor_range {
                let sorted = range.as_sorted_char_range();
                let char_count = self.document.chars().count();
                let start = sorted.start.0.min(char_count);
                let end = sorted.end.0.min(char_count);
                if start < end {
                    let text = model::selected_text(&self.document, start, end);
                    if !text.trim().is_empty() {
                        let rects =
                            model::selection_rects(&output.galley, output.galley_pos, start, end);
                        if let Some(last) = rects.last().copied() {
                            let range_changed = self
                                .selection
                                .as_ref()
                                .is_none_or(|s| s.start != start || s.end != end);
                            let pointer_released = ui.input(|i| i.pointer.any_released());
                            let pointer_pos = ui.input(|i| i.pointer.interact_pos());
                            let screen = ui.ctx().viewport_rect();
                            let in_window = pointer_pos.filter(|p| screen.contains(*p));
                            let anchor = if (range_changed || pointer_released)
                                && !self.screenshot_selection_armed
                            {
                                in_window.unwrap_or(Pos2::new(last.right(), last.top()))
                            } else {
                                self.selection
                                    .as_ref()
                                    .map(|s| s.anchor)
                                    .unwrap_or(Pos2::new(last.right(), last.top()))
                            };
                            if range_changed {
                                self.dismissed = false;
                            }
                            new_selection = Some(Selection {
                                start,
                                end,
                                text,
                                rects,
                                anchor,
                            });
                        }
                    } else if focused {
                        new_selection = None;
                        self.selection = None;
                    }
                } else if focused {
                    self.selection = None;
                    self.dismissed = false;
                }
            }
        }

        if let Some(selection) = new_selection {
            self.selection = Some(selection);
        }

        // While the editor keeps focus egui paints the selection itself; when
        // it doesn't (for instance after clicking the bar) we draw it here so
        // the selection stays visible.
        if !focused {
            if let Some(selection) = &self.selection {
                for rect in &selection.rects {
                    ui.painter().rect_filled(
                        rect.expand2(Vec2::new(0.5, 0.0)),
                        CornerRadius::same(2),
                        Color32::from_rgba_unmultiplied(0, 122, 255, 86),
                    );
                }
            }
        }
    }

    fn build_bar(&self, text: &str, editable: bool) -> (Vec<ActionKey>, Vec<bar::BarItem>) {
        let mut keys = Vec::new();
        let mut items = Vec::new();
        for (id, enabled) in self.settings.ordered_actions() {
            if !enabled {
                continue;
            }
            // Every enabled action keeps its place in the bar; when the
            // selection doesn't suit it (Open Link without a link, Reveal in
            // Finder without a path) it is drawn disabled instead of being
            // dropped, so the bar always matches the settings preview.
            keys.push(ActionKey::Builtin(id));
            items.push(bar::BarItem {
                title: id.title().to_owned(),
                glyph: Glyph::from(id),
                enabled: applies(id, text, editable),
                shortcut: id.shortcut(),
            });
        }
        if !text.trim().is_empty() {
            for extension in &self.extensions {
                if !self.settings.extension_enabled(&extension.identifier) {
                    continue;
                }
                keys.push(ActionKey::Extension(extension.identifier.clone()));
                items.push(bar::BarItem {
                    title: extension.name.clone(),
                    glyph: Glyph::extension(&extension.identifier),
                    enabled: extension.runnable(),
                    shortcut: None,
                });
            }
        }
        (keys, items)
    }

    fn draw_bar(
        &mut self,
        ctx: &Context,
        keys: Vec<ActionKey>,
        items: Vec<bar::BarItem>,
        pal: &Palette,
    ) {
        let dark = pal.dark;
        if let Some(selection) = &self.selection {
            if !items.is_empty() {
                self.bar_items = items;
                self.bar_keys = keys;
                self.bar_anchor = selection.anchor;
            }
        }
        let pointer_down = ctx.input(|i| i.pointer.any_down());
        let visible = !self.prefs.open
            && self.settings.auto_show
            && self.selection.is_some()
            && !self.dismissed
            && (!pointer_down || self.bar_hovered)
            && !self.bar_items.is_empty();

        let now = ctx.input(|i| i.time);
        if visible != self.bar_was_visible {
            self.bar_was_visible = visible;
            self.bar_transition_at = now;
        }
        let elapsed = (now - self.bar_transition_at).max(0.0) as f32;
        let reduce_motion = mac::reduce_motion();
        let mut lift = 0.0;
        let (scale, alpha) = if reduce_motion {
            (1.0, if visible { 1.0 } else { 0.0 })
        } else if visible {
            // A short spring: the bar grows through 100% and settles back, so
            // it lands with a little life instead of just fading in.
            if elapsed < 0.3 {
                ctx.request_repaint();
            }
            let enter = crate::anim::spring_out(elapsed / 0.28);
            lift = (1.0 - crate::anim::cubic_out((elapsed / 0.2).min(1.0))) * 8.0;
            (
                0.84 + 0.16 * enter,
                0.08 + 0.92 * crate::anim::cubic_out((elapsed / 0.13).min(1.0)),
            )
        } else {
            let t = (elapsed / 0.12).min(1.0);
            if t < 1.0 && !self.bar_items.is_empty() {
                ctx.request_repaint();
            }
            (1.0 - 0.03 * crate::anim::cubic_out(t), 1.0 - t)
        };

        if alpha > 0.004 && !self.bar_items.is_empty() {
            let outcome = bar::show(
                ctx,
                Pos2::new(self.bar_anchor.x, self.bar_anchor.y + lift),
                &self.settings,
                &self.bar_items,
                dark,
                alpha,
                scale,
                visible,
            );
            self.bar_hovered = outcome.hovered;
            if let Some(index) = outcome.clicked {
                if let Some(key) = self.bar_keys.get(index).cloned() {
                    self.perform_action(ctx, key);
                }
            }
        } else {
            self.bar_hovered = false;
            if !visible {
                self.bar_items.clear();
                self.bar_keys.clear();
            }
        }
    }

    fn draw_demo_spelling(&mut self, ctx: &Context, pal: &Palette) {
        let Some(spelling) = &self.spelling else {
            return;
        };
        if self.prefs.open
            || !self.selection.as_ref().is_some_and(|selection| {
                selection.start == spelling.selection.start
                    && selection.end == spelling.selection.end
                    && selection.text == spelling.selection.text
            })
        {
            self.spelling = None;
            return;
        }
        let mut settings = self.settings.clone();
        settings.show_labels = true;
        let items: Vec<_> = spelling
            .guesses
            .iter()
            .map(|guess| bar::BarItem {
                title: guess.word.clone(),
                glyph: Glyph::Spelling,
                enabled: true,
                shortcut: None,
            })
            .collect();
        let outcome = bar::show(
            ctx,
            spelling.selection.anchor,
            &settings,
            &items,
            pal.dark,
            1.0,
            1.0,
            true,
        );
        if let Some(guess) = outcome
            .clicked
            .and_then(|index| spelling.guesses.get(index))
        {
            let (start, end) = (spelling.selection.start, spelling.selection.end);
            let replacement = guess.replacement.clone();
            self.spelling = None;
            self.replace_selection(start, end, &replacement);
            self.dismissed = true;
        }
    }

    fn update_external_bar(&mut self, ctx: &Context, active_pid: Option<u32>, now: Instant) {
        let update = self
            .selection_watch
            .as_ref()
            .map(|w| w.poll())
            .unwrap_or_default();
        self.selection_authorized = update.authorized;
        let copied = self.clip_watch.as_ref().and_then(|w| w.poll());
        // Secure input (a password field, or a VM capturing the keyboard) only
        // rules out the Accessibility selection route; an explicit copy is
        // still a valid trigger, and the only one available inside a VM.
        let secure = selectionwatch::secure_input();
        let vm = mac::vm_host_active();
        let foreground = active_pid;
        if self.float.as_ref().is_some_and(|float| {
            foreground.is_some_and(|pid| float.pid != pid)
                || now >= float.expires
                || match float.source {
                    Some(_) => {
                        !self.settings.external_selection || !self.selection_authorized || secure
                    }
                    None => !self.settings.external_clipboard || (secure && !vm),
                }
        }) {
            self.close_float();
        }

        // Consume the click from the exact button list displayed by the panel
        // before processing a new selection. Edits still revalidate on the worker.
        let click = self.panel.as_mut().and_then(Panel::take_click);
        let choice = self
            .float
            .as_ref()
            .and_then(|float| float.choices.get(click?))
            .cloned()
            .flatten();
        if let Some(choice) = choice {
            self.perform_external(ctx, choice, now);
        }
        if let Some((token, message, ok)) = update.reply {
            if self.float.as_ref().is_some_and(|float| {
                float.pending_edit && float.source.is_some_and(|source| source.token == token)
            }) {
                self.show_float_notice(
                    ctx,
                    message.to_owned(),
                    ok,
                    now,
                    Duration::from_millis(2400),
                );
                if let Some(float) = &mut self.float {
                    float.pending_edit = false;
                }
            }
        }
        let finished = self
            .float
            .as_ref()
            .and_then(|float| float.action_status.as_ref())
            .and_then(|slot| slot.lock().ok()?.take());
        if let Some((message, ok)) = finished {
            if !message.is_empty() {
                self.show_float_notice(ctx, message, ok, now, Duration::from_millis(2400));
            }
        }

        match update.change {
            Some(SelectionChange::Selected {
                text,
                anchor,
                source,
                at,
            }) if self.selection_authorized
                && !secure
                && foreground == Some(source.pid)
                && source.pid != std::process::id()
                && at.elapsed() < Duration::from_secs(1) =>
            {
                self.summon_float(ctx, text, anchor, source.pid, Some(source), now);
                return;
            }
            Some(SelectionChange::Cleared)
                if self
                    .float
                    .as_ref()
                    .is_some_and(|float| float.source.is_some() && !float.choices.is_empty()) =>
            {
                self.close_float()
            }
            _ => {}
        }

        if let Some(copy) = copied {
            let duplicate = self.float.as_ref().is_some_and(|float| {
                float.source.is_some() && (float.pending_edit || float.text == copy.text)
            });
            // The watcher records the app that was frontmost when the
            // pasteboard changed. That identity can lag (VM activation,
            // PopBar being opened), so don't also require it to equal the
            // current foreground app.
            let source_pid = if copy.pid != 0 && copy.pid != std::process::id() {
                copy.pid
            } else {
                foreground.unwrap_or(copy.pid)
            };
            if !duplicate
                && self.own_clipboard != Some(copy.count)
                && copy.at.elapsed() < Duration::from_secs(1)
                && mac::clipboard_count() == copy.count
                && (!secure || vm)
            {
                self.summon_float(ctx, copy.text, copy.anchor, source_pid, None, now);
                return;
            }
        }

        let dismiss = self.float.as_mut().is_some_and(|float| {
            if float.choices.is_empty() {
                return false;
            }
            let Some(pointer) = clipwatch::pointer().map(pointer_pos) else {
                return false;
            };
            let presses = clipwatch::mouse_presses();
            let clicked_away = presses != float.pressed && !float.bounds.contains(pointer);
            float.pressed = presses;
            if clicked_away {
                return true;
            }
            let mut reach = float.bounds;
            reach.extend_with(float.anchor);
            if reach.expand(40.0).contains(pointer)
                || float
                    .starting_pointer
                    .is_some_and(|p| p.distance(pointer) < 16.0)
            {
                float.outside_since = None;
                false
            } else {
                now.duration_since(*float.outside_since.get_or_insert(now))
                    >= Duration::from_millis(500)
            }
        });
        if dismiss {
            self.float = None;
            if let Some(panel) = &mut self.panel {
                panel.dismiss();
            }
        }
    }

    fn summon_float(
        &mut self,
        ctx: &Context,
        text: String,
        pointer: PointerInfo,
        pid: u32,
        source: Option<Source>,
        now: Instant,
    ) {
        let (keys, items) = self.build_bar(&text, source.is_some_and(|target| target.editable));
        if items.is_empty() || !items.iter().any(|item| item.enabled) {
            self.close_float();
            return;
        }
        let anchor = pointer_pos(pointer);
        let screen = mac::work_area(anchor).or_else(|| {
            pointer.display.map(|(x, y, w, h)| {
                Rect::from_min_size(Pos2::new(x as f32, y as f32), Vec2::new(w as f32, h as f32))
            })
        });
        let cfg = model::PopupConfig::update(self.settings.popup_size);
        let colors = bar::colors(&self.settings, matches!(ctx.theme(), egui::Theme::Dark));
        let content = PanelContent::actions(
            &items,
            &cfg,
            colors,
            self.settings.show_labels,
            max_width(screen),
        );
        self.float = Some(FloatBar {
            text,
            pid,
            source,
            anchor,
            screen,
            bounds: Rect::NOTHING,
            expires: now + Duration::from_secs(8),
            choices: keys
                .into_iter()
                .zip(items)
                .map(|(key, item)| item.enabled.then_some(FloatChoice::Action(key)))
                .collect(),
            pending_edit: false,
            action_status: None,
            pressed: clipwatch::mouse_presses(),
            outside_since: None,
            starting_pointer: clipwatch::pointer().map(pointer_pos),
        });
        self.present_float(&content, cfg.pointer_distance);
    }

    fn present_float(&mut self, content: &PanelContent, gap: f32) {
        let Some(float) = &mut self.float else { return };
        let pos = float_window_pos(
            float.anchor,
            content.size,
            float.screen,
            self.settings.popup_under,
            gap,
        );
        float.bounds = Rect::from_min_size(pos, content.size);
        if self.panel.is_none() {
            self.panel = Panel::new();
        }
        if let Some(panel) = &mut self.panel {
            panel.show(pos, content);
        } else {
            self.float = None;
        }
    }

    fn close_float(&mut self) {
        self.float = None;
        if let Some(panel) = &mut self.panel {
            panel.hide();
        }
    }

    fn show_float_notice(
        &mut self,
        ctx: &Context,
        message: String,
        ok: bool,
        now: Instant,
        duration: Duration,
    ) {
        let Some(float) = &mut self.float else { return };
        float.choices.clear();
        float.expires = now + duration;
        let cfg = model::PopupConfig::update(self.settings.popup_size);
        let mut colors = bar::colors(&self.settings, matches!(ctx.theme(), egui::Theme::Dark));
        if !ok {
            colors.fill = Color32::from_rgb(133, 44, 49);
            colors.fg = Color32::WHITE;
        }
        let content = PanelContent::words(
            std::iter::once((message, false)),
            &cfg,
            colors,
            max_width(float.screen),
            true,
        );
        self.present_float(&content, cfg.pointer_distance);
    }

    fn start_external_edit(&mut self, ctx: &Context, action: EditAction, now: Instant) {
        let queued = self.float.as_ref().is_some_and(|float| {
            float
                .source
                .zip(self.selection_watch.as_ref())
                .is_some_and(|(source, watcher)| watcher.edit(source, float.text.clone(), action))
        });
        if queued {
            if let Some(float) = &mut self.float {
                float.pending_edit = true;
            }
            self.show_float_notice(
                ctx,
                "正在原应用中编辑…".into(),
                true,
                now,
                Duration::from_secs(3),
            );
        } else {
            self.show_float_notice(
                ctx,
                "选区已变化，请重新选择文字".into(),
                false,
                now,
                Duration::from_millis(2400),
            );
        }
    }

    fn perform_external(&mut self, ctx: &Context, choice: FloatChoice, now: Instant) {
        use ActionId::{Cut, Paste, Spelling};
        match choice {
            FloatChoice::Action(ActionKey::Builtin(Cut)) => {
                self.start_external_edit(ctx, EditAction::Cut, now)
            }
            FloatChoice::Action(ActionKey::Builtin(Paste)) => {
                self.start_external_edit(ctx, EditAction::Paste, now)
            }
            FloatChoice::Suggestion(guess) => {
                if self
                    .float
                    .as_ref()
                    .and_then(|float| float.source)
                    .is_some_and(|source| source.replaceable)
                {
                    self.start_external_edit(ctx, EditAction::Replace(guess.replacement), now);
                } else {
                    let (message, ok) = match set_clipboard(&guess.replacement) {
                        Ok(count) => {
                            self.own_clipboard = Some(count);
                            ("已拷贝拼写建议".into(), true)
                        }
                        Err(err) => (format!("无法访问剪贴板：{err}"), false),
                    };
                    self.show_float_notice(ctx, message, ok, now, Duration::from_millis(2400));
                }
            }
            FloatChoice::Action(ActionKey::Builtin(Spelling)) => {
                let Some(float) = &mut self.float else { return };
                let guesses = mac::spelling_guesses(&float.text);
                if guesses.is_empty() {
                    self.show_float_notice(
                        ctx,
                        "没有拼写建议".into(),
                        true,
                        now,
                        Duration::from_millis(2400),
                    );
                    return;
                }
                let replace = float.source.is_some_and(|source| source.replaceable);
                let cfg = model::PopupConfig::update(self.settings.popup_size);
                let colors = bar::colors(&self.settings, matches!(ctx.theme(), egui::Theme::Dark));
                let words = guesses.iter().map(|guess| {
                    (
                        format!("{} {}", if replace { "替换为" } else { "拷贝" }, guess.word),
                        true,
                    )
                });
                let content =
                    PanelContent::words(words, &cfg, colors, max_width(float.screen), false);
                float.choices = guesses
                    .into_iter()
                    .map(|guess| Some(FloatChoice::Suggestion(guess)))
                    .collect();
                float.expires = now + Duration::from_secs(12);
                self.present_float(&content, cfg.pointer_distance);
            }
            FloatChoice::Action(key) => {
                let Some(float) = &mut self.float else { return };
                let text = float.text.clone();
                let pid = float.pid;
                let from_selection = float.source.is_some();
                let is_extension = matches!(key, ActionKey::Extension(_));
                let status = Arc::new(Mutex::new(None));
                if is_extension {
                    float.action_status = Some(Arc::clone(&status));
                }
                // Accessibility can stop a Word selection at the page break.
                // Ask Word for the complete selection before translating.
                if let ActionKey::Extension(id) = &key {
                    let extension = self
                        .extensions
                        .iter()
                        .find(|extension| extension.identifier == *id && extension.runnable())
                        .cloned();
                    if let Some(extension) = extension
                        .filter(|_| from_selection && extensions::is_bob(id) && mac::is_word(pid))
                    {
                        self.show_float_notice(
                            ctx,
                            "正在读取 Word 的完整选区…".into(),
                            true,
                            now,
                            Duration::from_secs(6),
                        );
                        let ctx = ctx.clone();
                        std::thread::spawn(move || {
                            let outcome = match word::full_selection() {
                                Ok(text) => extensions::execute(&extension, &text),
                                Err(error) => (word::recovery(error), false),
                            };
                            if let Ok(mut slot) = status.lock() {
                                *slot = Some(outcome);
                            }
                            ctx.request_repaint_of(egui::ViewportId::ROOT);
                        });
                        return;
                    }
                }
                if let Some((message, ok)) = self.perform_on(key, text, None, status, ctx) {
                    let duration = if is_extension && ok {
                        Duration::from_secs(8)
                    } else {
                        Duration::from_millis(2400)
                    };
                    self.show_float_notice(ctx, message, ok, now, duration);
                } else {
                    self.close_float();
                }
            }
        }
    }

    fn draw_selection_setup(&mut self, ui: &mut Ui, pal: &Palette) {
        let ready = self.settings.external_selection && self.selection_authorized;
        let hint = if ready {
            "已开启 · 在其他 App 中选中文字即可试用"
        } else if self.settings.external_selection {
            "等待 macOS 授权 · 请在辅助功能列表中允许 PopBar"
        } else {
            "未开启 · 需要在 macOS 辅助功能中允许 PopBar"
        };
        egui::Frame::new()
            .fill(pal.group_bg)
            .stroke(Stroke::new(0.7, pal.group_stroke))
            .corner_radius(CornerRadius::same(11))
            .inner_margin(Margin::symmetric(13, 9))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                widgets::setting_row(
                    ui,
                    "在其他 App 里选中即弹出",
                    Some(hint),
                    pal,
                    |ui| {
                        if ready {
                            ui.label(RichText::new("已授权").size(11.0).color(pal.accent));
                        } else {
                            if widgets::button(ui, "授权并开启…", true, pal).clicked() {
                                self.settings.external_selection = true;
                                self.settings.save();
                                mac::prompt_accessibility();
                            }
                            if self.settings.external_selection
                                && widgets::button(ui, "系统设置…", false, pal).clicked()
                            {
                                mac::open_accessibility_settings();
                            }
                        }
                    },
                );
            });
    }

    fn draw_toast(&mut self, ctx: &Context, pal: &Palette) {
        let Some(toast) = &self.toast else { return };
        let now = ctx.input(|i| i.time);
        let age = (now - toast.at) as f32;
        if age > 2.5 {
            self.toast = None;
            return;
        }
        let alpha = if age < 0.18 {
            egui::emath::easing::cubic_out((age / 0.18).clamp(0.0, 1.0))
        } else if age > 1.9 {
            egui::emath::easing::cubic_out(((2.5 - age) / 0.6).clamp(0.0, 1.0))
        } else {
            1.0
        };
        if alpha <= 0.01 {
            return;
        }
        // Rise the last few points while fading in, the way macOS banners do.
        let rise = (1.0 - alpha) * 6.0;

        let font = FontId::proportional(12.0);
        let galley =
            ctx.fonts_mut(|f| f.layout_no_wrap(toast.text.clone(), font.clone(), Color32::WHITE));
        let size = Vec2::new(galley.size().x + 28.0, 30.0);
        let screen = ctx.viewport_rect();
        let center = Pos2::new(screen.center().x, screen.bottom() - 62.0);
        let fill = if toast.ok {
            if pal.dark {
                Color32::from_rgb(58, 58, 60)
            } else {
                Color32::from_rgb(40, 40, 43)
            }
        } else if pal.dark {
            Color32::from_rgb(94, 44, 46)
        } else {
            Color32::from_rgb(158, 52, 56)
        };
        egui::Area::new(Id::unique("popbar-toast"))
            .order(egui::Order::Tooltip)
            .fixed_pos(Pos2::new(
                center.x - size.x / 2.0,
                center.y - size.y / 2.0 + rise,
            ))
            .interactable(false)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                for (spread, strength) in [(2.0, 0.18), (6.0, 0.10)] {
                    ui.painter().rect_filled(
                        rect.translate(Vec2::new(0.0, 2.0)).expand(spread),
                        CornerRadius::same((15.0 + spread) as u8),
                        fade(Color32::from_black_alpha(120), strength * alpha),
                    );
                }
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(15), fade(fill, alpha));
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    &toast.text,
                    font,
                    fade(Color32::WHITE, alpha),
                );
            });
        ctx.request_repaint();
    }

    fn maybe_screenshot(&mut self, ctx: &Context) {
        let Some(path) = self.screenshot_path.clone() else {
            return;
        };
        if !self.screenshot_requested && self.frames >= 110 {
            self.screenshot_requested = true;
            let ctx_after = ctx.clone();
            ctx.request_screenshot(move |shot| {
                let [w, h] = shot.size;
                let mut rgba = Vec::with_capacity(w * h * 4);
                for pixel in &shot.pixels {
                    rgba.extend_from_slice(&pixel.to_array());
                }
                match image::save_buffer(
                    &path,
                    &rgba,
                    w as u32,
                    h as u32,
                    image::ExtendedColorType::Rgba8,
                ) {
                    Ok(()) => eprintln!("popbar: saved screenshot to {}", path.display()),
                    Err(err) => eprintln!("popbar: could not save screenshot: {err}"),
                }
                ctx_after.send_viewport_cmd(ViewportCommand::Close);
            });
        }
        if self.frames > 900 {
            eprintln!("popbar: screenshot timed out");
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

impl eframe::App for PopBarApp {
    /// macOS can order the native panel from this main-thread pass even when
    /// eframe is not painting the minimized demo window.
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if self.screenshot_path.is_some() {
            return;
        }
        if let Some(command) = self.status_item.as_ref().and_then(StatusItem::take_command) {
            match command {
                StatusCommand::Open => self.open_window(ctx, false),
                StatusCommand::Settings => self.open_window(ctx, true),
                StatusCommand::ToggleMode => {
                    if self.apply_display_mode(ctx, !self.settings.menu_bar_only) {
                        self.settings.save();
                    }
                }
                StatusCommand::Quit => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
        if self.quitting {
            return;
        }
        // Keep the Dock icon away for as long as menu-bar mode is on, even
        // when a window (or the settings sheet) is open. AppKit only changes
        // the policy when it differs, so this is a cheap property check.
        if self.settings.menu_bar_only {
            let due = match self.status_checked_at {
                None => {
                    self.status_checked_at = Some(Instant::now());
                    false
                }
                Some(at) => at.elapsed() >= Duration::from_millis(900),
            };
            if due {
                self.status_checked_at = Some(Instant::now());
                if self.status_item.as_ref().is_some_and(StatusItem::placed) {
                    self.status_unplaced = 0;
                } else {
                    // Two misses in a row, so a menu bar still laying itself
                    // out at login is not mistaken for a full one.
                    self.status_unplaced += 1;
                    if self.status_unplaced >= 2 {
                        self.fall_back_from_hidden_status_item(ctx);
                    }
                }
            }
        }
        if self.settings.menu_bar_only {
            if let Some(item) = &self.status_item {
                if item.placed() {
                    item.set_mode(true);
                }
            }
        }
        // While only the status item is visible, keep a slow heartbeat so a
        // menu-bar command is handled even if the wake-only repaint is missed.
        if self.menu_window_hidden {
            ctx.request_repaint_after(Duration::from_millis(350));
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            if self.settings.menu_bar_only {
                self.prefs.open = false;
                self.menu_window_hidden = true;
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            } else {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            }
        }
        if self.settings.external_selection {
            self.selection_watch
                .get_or_insert_with(|| selectionwatch::Watcher::spawn(ctx.clone()));
        } else {
            self.selection_watch = None;
        }
        if self.settings.external_clipboard {
            self.clip_watch
                .get_or_insert_with(|| clipwatch::Watcher::spawn(ctx.clone()));
        } else {
            self.clip_watch = None;
        }
        let active = mac::foreground_pid().filter(|pid| *pid != std::process::id());
        self.update_external_bar(ctx, active, Instant::now());
        if self.float.is_some() {
            ctx.request_repaint_after(Duration::from_millis(28));
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        if self.menu_window_hidden || self.quitting {
            // This command is applied after any first-frame show by eframe.
            if self.menu_window_hidden {
                ui.ctx().send_viewport_cmd(ViewportCommand::Visible(false));
                ui.ctx().request_repaint_after(Duration::from_millis(350));
            }
            return;
        }
        let ctx = ui.ctx().clone();
        configure_style(&ctx);
        let now = ctx.input(|i| i.time);
        let started = *self.started_at.get_or_insert(now);
        self.frames += 1;

        // A Bob (or other extension) call finishes on a background thread;
        // show its outcome here and pick up extensions it may have added.
        let finished = self
            .action_status
            .lock()
            .ok()
            .and_then(|mut slot| slot.take());
        if let Some((text, ok)) = finished {
            if !text.is_empty() {
                self.toast = Some(Toast { text, at: now, ok });
            }
            self.refresh_extensions();
        }

        // Dropping a .popclipext folder on the window adds it.
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for file in dropped {
            let path = file.path().to_path_buf();
            match extensions::install(&path) {
                Ok(name) => {
                    self.refresh_extensions();
                    self.toast = Some(Toast {
                        text: format!("已添加扩展：{name}"),
                        at: now,
                        ok: true,
                    });
                }
                Err(err) => {
                    self.toast = Some(Toast {
                        text: err,
                        at: now,
                        ok: false,
                    });
                }
            }
        }

        self.arm_screenshot_selection(&ctx);
        self.arm_pending_cursor(&ctx);

        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Comma)) {
            self.prefs.open = !self.prefs.open;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            if self.spelling.take().is_some() {
                self.dismissed = true;
            } else if self.prefs.open {
                self.prefs.open = false;
            } else if self.selection.is_some() {
                self.dismissed = true;
                self.toast = None;
            }
        }

        let pal = theme::palette(&ctx);
        let screen = ctx.viewport_rect();

        // A quiet neutral backdrop keeps the document and popup in focus.
        ui.painter()
            .rect_filled(screen, CornerRadius::ZERO, pal.window_bg);
        let enter = if mac::reduce_motion() {
            1.0
        } else {
            egui::emath::easing::cubic_out((((now - started) as f32) / 0.22).clamp(0.0, 1.0))
        };
        let slide = (1.0 - enter) * 4.0;

        // Header
        egui::Frame::new()
            .inner_margin(Margin {
                left: 26,
                right: 20,
                top: 12,
                bottom: 10,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.draw_header(ui, &pal);
            });
        let header_line_y = ui.cursor().top() + 1.0;
        ui.painter().hline(
            screen.left()..=screen.right(),
            header_line_y,
            Stroke::new(0.7, pal.separator),
        );

        // Main column
        let col_w = ui.available_width().min(720.0);
        let col_left = screen.center().x - col_w / 2.0;
        let col_top = ui.cursor().top() + 24.0 + slide;
        let col_bottom = screen.bottom() - 52.0;
        let col_rect = Rect::from_min_size(
            Pos2::new(col_left, col_top),
            Vec2::new(col_w, (col_bottom - col_top).max(260.0)),
        );

        ui.scope_builder(
            UiBuilder::new()
                .max_rect(col_rect)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                ui.label(
                    RichText::new("选中文字，操作栏立刻出现")
                        .font(theme::display_font(28.0))
                        .color(pal.text),
                );
                ui.add_space(7.0);
                ui.label(
                    RichText::new("在下面选一段文字，试试搜索、拷贝或翻译。")
                        .size(12.5)
                        .color(pal.weak),
                );
                ui.add_space(22.0);

                self.draw_document(ui, &pal);

                ui.add_space(13.0);
                ui.horizontal(|ui| {
                    key_pill(ui, "⌘C", "拷贝", &pal);
                    key_pill(ui, "⌘X", "剪切", &pal);
                    key_pill(ui, "⌘V", "粘贴", &pal);
                    key_pill(ui, "esc", "收起", &pal);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(ui, "打开设置…", false, &pal).clicked() {
                            self.prefs.open = true;
                        }
                    });
                });

                ui.add_space(13.0);
                self.draw_selection_setup(ui, &pal);
            },
        );

        // Footer
        let footer_y = screen.bottom() - 22.0;
        let footer = if self.settings.external_selection && self.selection_authorized {
            "在支持的 App 中选中文字即可唤起"
        } else if self.settings.external_clipboard {
            "在其他 App 里按 ⌘C 唤起操作栏"
        } else {
            "跨 App 触发可在设置中开启"
        };
        ui.painter().text(
            Pos2::new(screen.center().x, footer_y),
            Align2::CENTER_CENTER,
            footer,
            FontId::proportional(10.0),
            pal.faint,
        );

        // Bar sits above the page, below the settings sheet.
        if self.spelling.is_some() {
            self.draw_demo_spelling(&ctx, &pal);
        } else {
            let (keys, items) = match &self.selection {
                Some(selection) => self.build_bar(&selection.text, true),
                None => (Vec::new(), Vec::new()),
            };
            self.draw_bar(&ctx, keys, items, &pal);
        }

        // Settings sheet
        let previous_mode = self.settings.menu_bar_only;
        if prefs::show(
            &ctx,
            &mut self.prefs,
            &mut self.settings,
            &self.extensions,
            &self.action_status,
            self.selection_authorized,
            self.status_item.is_some(),
        ) {
            let requested = self.settings.menu_bar_only;
            if requested != previous_mode {
                self.settings.menu_bar_only = previous_mode;
                self.apply_display_mode(&ctx, requested);
            }
            self.settings.save();
        }

        self.draw_toast(&ctx, &pal);

        self.maybe_screenshot(&ctx);

        // Keep drawing even when the app is not the active application.
        ctx.request_repaint_after(Duration::from_millis(16));
    }
}

fn pointer_pos(pointer: PointerInfo) -> Pos2 {
    Pos2::new(pointer.x as f32, pointer.y as f32)
}

fn max_width(screen: Option<Rect>) -> f32 {
    screen.map_or(960.0, |screen| (screen.width() - 12.0).max(20.0))
}

fn float_window_pos(at: Pos2, win: Vec2, screen: Option<Rect>, below: bool, gap: f32) -> Pos2 {
    let left = at.x - win.x / 2.0;
    let above = at.y - gap - win.y;
    let under = at.y + gap;
    let mut y = if below { under } else { above };
    let Some(screen) = screen else {
        return Pos2::new(left, y);
    };
    let margin = 6.0;
    let top = screen.top() + margin;
    let bottom = (screen.bottom() - win.y - margin).max(top);
    if y < top || y > bottom {
        let opposite = if below { above } else { under };
        if (top..=bottom).contains(&opposite) {
            y = opposite;
        }
    }
    let min_x = screen.left() + margin;
    let max_x = (screen.right() - win.x - margin).max(min_x);
    Pos2::new(left.clamp(min_x, max_x), y.clamp(top, bottom))
}

fn applies(action: ActionId, text: &str, editable: bool) -> bool {
    let trimmed = text.trim();
    match action {
        ActionId::Search => !trimmed.is_empty(),
        ActionId::OpenLink => model::looks_like_url(trimmed) && !model::looks_like_email(trimmed),
        ActionId::Cut | ActionId::Paste => editable,
        ActionId::Copy => true,
        ActionId::RevealFile => model::looks_like_path(trimmed),
        ActionId::Lookup => !trimmed.is_empty() && trimmed.chars().count() <= 120,
        ActionId::Mail => model::looks_like_email(trimmed),
        ActionId::Spelling => {
            trimmed.chars().count() <= 120
                && trimmed.chars().any(char::is_alphabetic)
                && !model::looks_like_url(trimmed)
                && !model::looks_like_email(trimmed)
                && !model::looks_like_path(trimmed)
        }
    }
}

fn key_pill(ui: &mut Ui, key: &str, label: &str, pal: &Palette) {
    let key_font = theme::keycap_font(10.0);
    let label_font = FontId::proportional(10.0);
    let key_w = ui
        .painter()
        .layout_no_wrap(key.to_owned(), key_font.clone(), pal.weak)
        .size()
        .x;
    let label_w = ui
        .painter()
        .layout_no_wrap(label.to_owned(), label_font.clone(), pal.weak)
        .size()
        .x;
    // Keep the same 24 pt height as the buttons and switches beside it.
    let size = Vec2::new(18.0 + key_w + 5.0 + label_w, 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let hover = if crate::mac::reduce_motion() {
        f32::from(resp.hovered())
    } else {
        ui.ctx().animate_bool_with_time_and_easing(
            resp.id,
            resp.hovered(),
            0.14,
            egui::emath::easing::cubic_out,
        )
    };
    let pill = rect.translate(Vec2::new(0.0, -hover * 0.6));
    ui.painter().rect_filled(
        pill,
        CornerRadius::same(6),
        crate::theme::mix(pal.control_bg, pal.text, hover * 0.06),
    );
    ui.painter().rect_stroke(
        pill,
        CornerRadius::same(6),
        Stroke::new(
            0.5,
            crate::theme::mix(pal.control_stroke, pal.text, hover * 0.18),
        ),
        StrokeKind::Inside,
    );
    ui.painter().text(
        Pos2::new(pill.left() + 8.0, pill.center().y),
        Align2::LEFT_CENTER,
        key,
        key_font,
        pal.text,
    );
    ui.painter().text(
        Pos2::new(pill.left() + 8.0 + key_w + 5.0, pill.center().y),
        Align2::LEFT_CENTER,
        label,
        label_font,
        crate::theme::mix(pal.weak, pal.text, hover * 0.45),
    );
}

fn configure_style(ctx: &Context) {
    let selected_text = if matches!(ctx.theme(), egui::Theme::Dark) {
        Color32::WHITE
    } else {
        Color32::from_rgb(29, 29, 31)
    };
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = Vec2::new(8.0, 7.0);
        style.visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(0, 122, 255, 92);
        style.visuals.selection.stroke = Stroke::new(1.0, selected_text);
    });
}

fn set_clipboard(text: &str) -> Result<i64, String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    clipboard
        .set_text(text.to_owned())
        .map_err(|e| e.to_string())?;
    Ok(mac::clipboard_count())
}

fn get_clipboard() -> Result<String, String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    clipboard.get_text().map_err(|e| e.to_string())
}

fn percent(text: &str) -> String {
    model::percent_encode(text)
}

fn normalize_url(text: &str) -> String {
    let trimmed = text.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:")
        || lower.starts_with("file://")
    {
        trimmed.to_owned()
    } else {
        format!("https://{trimmed}")
    }
}

fn open_argv(args: &[&str]) -> Result<(), String> {
    let mut command = std::process::Command::new("open");
    for arg in args {
        command.arg(arg);
    }
    command.spawn().map(|_| ()).map_err(|e| e.to_string())
}
#[cfg(test)]
mod tests {
    use super::{applies, float_window_pos, ActionId};
    use egui::{pos2, vec2, Pos2, Rect};

    fn screen() -> Rect {
        Rect::from_min_max(pos2(0.0, 32.0), pos2(1440.0, 860.0))
    }

    #[test]
    fn bar_prefers_above_and_can_be_set_below() {
        let size = vec2(200.0, 28.0);
        let at = pos2(500.0, 500.0);
        assert_eq!(
            float_window_pos(at, size, Some(screen()), false, 15.5),
            pos2(400.0, 456.5)
        );
        assert_eq!(
            float_window_pos(at, size, Some(screen()), true, 15.5),
            pos2(400.0, 515.5)
        );
    }

    #[test]
    fn bar_flips_when_it_would_hit_the_menu_or_dock() {
        let size = vec2(200.0, 28.0);
        assert_eq!(
            float_window_pos(pos2(500.0, 42.0), size, Some(screen()), false, 10.0),
            pos2(400.0, 52.0)
        );
        assert_eq!(
            float_window_pos(pos2(500.0, 850.0), size, Some(screen()), true, 10.0),
            pos2(400.0, 812.0)
        );
    }

    #[test]
    fn bar_stays_on_a_display_with_a_negative_origin() {
        let screen = screen().translate(vec2(-1440.0, -860.0));
        let size = vec2(200.0, 28.0);
        let at = Pos2::new(-1410.0, -360.0);
        assert_eq!(
            float_window_pos(at, size, Some(screen), false, 10.0),
            pos2(-1434.0, -398.0)
        );
    }

    #[test]
    fn edits_require_an_editable_source_but_spelling_does_not() {
        assert!(!applies(ActionId::Cut, "hello", false));
        assert!(!applies(ActionId::Paste, "hello", false));
        assert!(applies(ActionId::Paste, "hello", true));
        assert!(applies(ActionId::Spelling, "helo", false));
        assert!(!applies(ActionId::Spelling, "https://example.com", true));
    }
}
