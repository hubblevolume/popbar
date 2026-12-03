use crate::bar;
use crate::clipwatch::{self, PointerInfo};
use crate::extensions::{self, Extension};
use crate::icons::{paint_app_mark, paint_glyph, Glyph};
use crate::mac::{self, Guess, Panel, PanelContent, StatusCommand, StatusItem};
use crate::model::{self, ActionId, ActionKey, Settings};
use crate::prefs::{self, Prefs};
use crate::selectionwatch::{self, Change as SelectionChange, EditAction, Source};
use crate::theme::{self, fade, Palette};
use crate::word;
use eframe::egui::{
    self, Align, Align2, Color32, Context, CornerRadius, FontId, Id, Key, Layout, Margin,
    Modifiers, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, ViewportCommand,
};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type ActionStatus = Arc<Mutex<Option<(String, bool)>>>;

fn doc_id() -> Id {
    Id::unique("popbar-document")
}

const SAMPLE_SELECTION: &str = "选中几个字";
const SAMPLE: &str = "选中几个字，试试 PopBar。\nhttps://example.com";

pub struct Screenshot {
    pub path: PathBuf,
    pub select_text: bool,
}

#[derive(Clone)]
struct Selection {
    start: usize,
    end: usize,
    text: String,
    rects: Vec<Rect>,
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
    demo_anchor_x: Option<f32>,
    demo_feedback: Option<(String, bool)>,
    demo_keyboard: bool,
    demo_scroll_reset: bool,
    dismissed: bool,
    toast: Option<Toast>,
    pending_caret: Option<usize>,
    pending_restore: Option<(usize, usize)>,
    screenshot: Option<Screenshot>,
    frames: u64,
    screenshot_requested: bool,
    screenshot_selection_armed: bool,
    action_status: ActionStatus,
    extensions: Vec<Extension>,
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
        screenshot: Option<Screenshot>,
    ) -> Self {
        theme::install_fonts(&cc.egui_ctx);
        configure_style(&cc.egui_ctx);

        let status_item = if screenshot.is_none() {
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
        if settings.menu_bar_only && !menu_window_hidden && screenshot.is_none() {
            // Never leave the user with neither a status item nor a Dock icon.
            mac::restore_regular_activation();
            settings.menu_bar_only = false;
            settings.save();
        }

        let extensions = if screenshot.is_some() {
            Vec::new()
        } else {
            let extensions = extensions::discover();
            let ids: Vec<_> = extensions
                .iter()
                .map(|ext| ext.identifier.clone())
                .collect();
            if settings.sync_extensions(&ids) {
                settings.save();
            }
            extensions
        };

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
            demo_anchor_x: None,
            demo_feedback: None,
            demo_keyboard: false,
            demo_scroll_reset: false,
            dismissed: false,
            toast: None,
            pending_caret: None,
            pending_restore: None,
            screenshot,
            frames: 0,
            screenshot_requested: false,
            screenshot_selection_armed: false,
            action_status: Arc::new(Mutex::new(None)),
            extensions,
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
        if !self
            .screenshot
            .as_ref()
            .is_some_and(|shot| shot.select_text)
            || self.screenshot_selection_armed
        {
            return;
        }
        if self.frames < 4 {
            return;
        }
        let needle = SAMPLE_SELECTION;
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

    fn restore_demo(&mut self, ctx: &Context) {
        self.document = SAMPLE.to_owned();
        self.selection = None;
        self.spelling = None;
        self.pending_caret = None;
        self.pending_restore = None;
        self.demo_anchor_x = None;
        self.demo_scroll_reset = true;
        self.dismissed = true;
        egui::TextEdit::store_state(ctx, doc_id(), egui::text_edit::TextEditState::default());
        self.demo_feedback = Some(("已恢复示例。".into(), true));
        ctx.request_repaint();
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
                self.demo_feedback = Some(("没有拼写建议。".into(), true));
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
        self.demo_feedback = message;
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
        let chrome = egui::Frame::new()
            .fill(pal.card_bg)
            .inner_margin(Margin::symmetric(24, 0))
            .show(ui, |ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), 55.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        let (mark, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
                        paint_app_mark(ui.painter(), mark);
                        ui.label(main_emphasis("PopBar", 15.0, pal.text));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if main_button(ui, "设置", "⌘,", Some(Glyph::Gear), pal.text, pal)
                                .clicked()
                                && self.screenshot.is_none()
                            {
                                self.prefs.open = true;
                            }
                        });
                    },
                );
            });
        let bottom = chrome.response.rect;
        ui.painter().hline(
            bottom.x_range(),
            bottom.bottom(),
            Stroke::new(1.0, pal.card_stroke),
        );
    }

    fn draw_document(&mut self, ui: &mut Ui, pal: &Palette) {
        egui::Frame::new()
            .fill(pal.card_bg)
            .stroke(Stroke::new(1.0, pal.card_stroke))
            .corner_radius(CornerRadius::same(14))
            .shadow(egui::epaint::Shadow {
                offset: [0, 6],
                blur: 18,
                spread: 0,
                color: Color32::from_black_alpha(if pal.dark { 26 } else { 8 }),
            })
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let has_bar = egui::Frame::new()
                    .inner_margin(Margin::symmetric(24, 14))
                    .show(ui, |ui| self.draw_editor(ui, pal))
                    .inner;
                self.draw_demo_footer(ui, pal, has_bar);
            });
    }

    fn draw_editor(&mut self, ui: &mut Ui, pal: &Palette) -> bool {
        let width = ui.available_width();
        ui.set_width(width);
        let track = |ui: &mut Ui| {
            ui.allocate_exact_size(Vec2::new(width, bar::DEMO_TRACK_HEIGHT), Sense::hover())
                .0
        };
        let above = (!self.settings.popup_under).then(|| track(ui));
        let height = if ui.ctx().viewport_rect().height() >= 600.0 {
            96.0
        } else {
            84.0
        };
        let mut doc_scroll = egui::ScrollArea::vertical()
            .id_salt("popbar-doc-scroll")
            .auto_shrink([false, false])
            .max_height(height);
        if std::mem::take(&mut self.demo_scroll_reset) {
            doc_scroll = doc_scroll.vertical_scroll_offset(0.0);
        }
        let selected = if pal.dark {
            Color32::from_rgb(55, 91, 141)
        } else {
            Color32::from_rgb(195, 219, 255)
        };
        let scroll = doc_scroll.show(ui, |ui| {
            ui.visuals_mut().selection.bg_fill = selected;
            egui::TextEdit::multiline(&mut self.document)
                .id(doc_id())
                .font(FontId::proportional(24.0))
                .text_color(pal.text)
                .hint_text(RichText::new("输入一段文字试试").color(pal.weak))
                .frame(egui::Frame::NONE)
                .margin(Margin::symmetric(4, 3))
                .desired_width(ui.available_width())
                .min_size(Vec2::new(0.0, height))
                .align(Align2::LEFT_TOP)
                .show(ui)
        });
        let output = scroll.inner;
        let focused = ui.memory(|mem| mem.has_focus(doc_id()));
        let clip = output
            .text_clip_rect
            .intersect(scroll.inner_rect)
            .intersect(ui.clip_rect());
        let range = if focused {
            output.cursor_range.map(|range| {
                let sorted = range.as_sorted_char_range();
                (sorted.start.0, sorted.end.0)
            })
        } else if !output.response.changed() {
            // egui collapses the editor cursor on focus loss. Keep the
            // logical range for toolbar actions, not old screen rects.
            self.selection.as_ref().map(|s| (s.start, s.end))
        } else {
            None
        };
        let new_selection = range.and_then(|(start, end)| {
            if start >= end || end > self.document.chars().count() {
                return None;
            }
            let text = model::selected_text(&self.document, start, end);
            if text.trim().is_empty() {
                return None;
            }
            let rects = model::selection_rects(&output.galley, output.galley_pos, start, end);
            Some(Selection {
                start,
                end,
                text,
                rects,
            })
        });
        if !same_selection(self.selection.as_ref(), new_selection.as_ref()) {
            self.dismissed = false;
            self.spelling = None;
            if new_selection.is_some() {
                self.demo_feedback = None;
            }
        }
        if output.response.changed() {
            self.demo_feedback = None;
        }
        // After Tab or a click, repaint only the still-visible selection.
        if let Some(selection) = &new_selection {
            if !focused {
                let painter = ui.painter().with_clip_rect(clip);
                for rect in &selection.rects {
                    painter.rect_filled(
                        *rect,
                        CornerRadius::same(2),
                        selected.gamma_multiply(0.32),
                    );
                }
            }
        }
        let anchor_x = new_selection
            .as_ref()
            .and_then(|s| visible_anchor(&s.rects, clip));
        if self.demo_keyboard && output.response.has_focus() {
            ui.painter().rect_stroke(
                scroll.inner_rect,
                CornerRadius::same(5),
                Stroke::new(1.0, pal.accent),
                StrokeKind::Inside,
            );
        }
        self.selection = new_selection;
        let lane = above.unwrap_or_else(|| track(ui));
        self.draw_demo_bar(
            ui,
            lane,
            anchor_x,
            output.response.is_pointer_button_down_on(),
            pal,
        )
    }

    fn draw_demo_footer(&mut self, ui: &mut Ui, pal: &Palette, has_bar: bool) {
        let rect = ui.available_rect_before_wrap();
        ui.painter().hline(
            rect.x_range(),
            rect.top(),
            Stroke::new(1.0, pal.card_stroke),
        );
        egui::Frame::new()
            .inner_margin(Margin {
                left: 22,
                right: 12,
                top: 1,
                bottom: 1,
            })
            .show(ui, |ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), 44.0),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        if main_button(ui, "恢复示例", "", Some(Glyph::Restore), pal.weak, pal)
                            .clicked()
                            && self.screenshot.is_none()
                        {
                            self.restore_demo(ui.ctx());
                        }
                        let has_bar = has_bar && !self.dismissed;
                        let (label, ink) = match &self.demo_feedback {
                            Some((text, false)) => {
                                (text.as_str(), status_ink(TriggerBadge::Pending, pal))
                            }
                            Some((text, true)) => (text.as_str(), pal.weak),
                            None if self.spelling.is_some() && has_bar => {
                                ("选择一个拼写建议。", pal.weak)
                            }
                            None if self.selection.is_some() && has_bar => {
                                ("选择工具条里的一个操作。", pal.weak)
                            }
                            None if !self.settings.auto_show => {
                                ("可在设置中开启自动显示工具条。", pal.weak)
                            }
                            None => ("可在这里输入自己的文字。", pal.weak),
                        };
                        // Keep the message left-aligned, independently of the trailing button.
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(label).size(14.0).color(ink))
                                    .truncate(),
                            )
                            .on_hover_text(label);
                        });
                    },
                );
            });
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

    fn build_demo_actions(&self, text: &str) -> (Vec<ActionKey>, Vec<bar::BarItem>) {
        let (keys, items) = self.build_bar(text, true);
        // The practice surface teaches applicable actions first. Keep the
        // real cross-app bar's disabled slots and preferred ordering intact.
        keys.into_iter()
            .zip(items)
            .filter(|(_, item)| item.enabled)
            .unzip()
    }

    fn draw_demo_bar(
        &mut self,
        ui: &mut Ui,
        lane: Rect,
        anchor_x: Option<f32>,
        dragging: bool,
        pal: &Palette,
    ) -> bool {
        let ctx = ui.ctx().clone();
        let id = ui.scope_id().with("demo-bar");
        let may_show = !self.prefs.open
            && !self.dismissed
            && !dragging
            && anchor_x.is_some()
            && ui.clip_rect().intersects(lane);
        let visible = may_show && self.settings.auto_show;
        if visible {
            if let Some(selection) = &self.selection {
                (self.bar_keys, self.bar_items) = self.build_demo_actions(&selection.text);
                self.demo_anchor_x = anchor_x;
            }
        }
        let has_spelling = self.spelling.is_some();
        let show_actions = visible && !has_spelling && !self.bar_items.is_empty();
        let immediate =
            mac::reduce_motion() || has_spelling || self.prefs.open || anchor_x.is_none();
        let anim = ctx.animate_bool_with_time(id, show_actions, if immediate { 0.0 } else { 0.13 });
        let alpha = if immediate {
            f32::from(show_actions)
        } else {
            anim
        };
        if has_spelling && may_show {
            let Some(spelling) = self.spelling.as_ref() else {
                return false;
            };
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
            let outcome = bar::show_demo(
                ui,
                lane,
                anchor_x.unwrap_or(lane.center().x),
                &self.settings,
                &items,
                pal.dark,
                1.0,
                self.screenshot.is_none(),
                id.with("suggestions"),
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
        } else if alpha > 0.004 {
            let outcome = bar::show_demo(
                ui,
                lane,
                self.demo_anchor_x.unwrap_or(lane.center().x),
                &self.settings,
                &self.bar_items,
                pal.dark,
                alpha,
                show_actions && self.screenshot.is_none(),
                id.with("actions"),
            );
            if let Some(key) = outcome
                .clicked
                .and_then(|index| self.bar_keys.get(index).cloned())
            {
                self.perform_action(&ctx, key);
            }
        }
        (show_actions || has_spelling && may_show) && !self.dismissed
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
                        // Hide the toolbar without dropping the pending result:
                        // Bob shows successful translations; PopBar only needs
                        // to surface an error if reading or translation fails.
                        float.choices.clear();
                        float.expires = now + Duration::from_secs(6);
                        if let Some(panel) = &mut self.panel {
                            panel.hide();
                        }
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

    fn draw_cross_app(&mut self, ui: &mut Ui, pal: &Palette, authorized: bool) {
        ui.label(
            RichText::new("在其他 App 中使用")
                .size(14.0)
                .strong()
                .color(pal.text),
        );
        let copy = clipboard_status(self.settings.external_clipboard);
        let direct = DirectStatus::new(self.settings.external_selection, authorized);
        let (badge, hint, action) = direct.presentation();
        let mut open_copy_settings = false;
        let mut direct_clicked = false;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = 22.0;
            ui.columns(2, |columns| {
                let copy_hint = if copy.0 == TriggerBadge::On {
                    shortcut_text("按 ", "⌘C", "，无需辅助功能权限", 14.0, pal.weak)
                } else {
                    shortcut_text(copy.1, "", "", 14.0, pal.weak)
                };
                open_copy_settings = trigger_column(
                    &mut columns[0],
                    Glyph::Copy,
                    "复制触发",
                    copy.0,
                    copy_hint,
                    copy.2,
                    pal,
                );
                let hint = shortcut_text(hint, "", "", 14.0, pal.weak);
                direct_clicked = trigger_column(
                    &mut columns[1],
                    Glyph::TextSelection,
                    "直接划词",
                    badge,
                    hint,
                    action,
                    pal,
                );
            });
        });

        if self.screenshot.is_none() && open_copy_settings {
            self.prefs.tab = prefs::Tab::General;
            self.prefs.open = true;
        }
        if self.screenshot.is_none() && direct_clicked {
            match direct {
                DirectStatus::OffNeedsGrant | DirectStatus::OffAuthorized => {
                    self.settings.external_selection = true;
                    self.settings.save();
                    if direct == DirectStatus::OffNeedsGrant {
                        mac::prompt_accessibility();
                    }
                }
                DirectStatus::OnNeedsGrant => mac::open_accessibility_settings(),
                DirectStatus::OnAuthorized => {}
            }
        }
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
        let Some(path) = self.screenshot.as_ref().map(|shot| shot.path.clone()) else {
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
        if self.screenshot.is_some() {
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
        let dropped = if self.screenshot.is_none() {
            ctx.input(|i| i.raw.dropped_files.clone())
        } else {
            Vec::new()
        };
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
        if let Some(keyboard) = ctx.input(|i| {
            i.events.iter().rev().find_map(|event| match event {
                egui::Event::Key { pressed: true, .. } => Some(true),
                egui::Event::PointerButton { pressed: true, .. } => Some(false),
                _ => None,
            })
        }) {
            self.demo_keyboard = keyboard;
        }

        if self.screenshot.is_none()
            && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Comma))
        {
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

        let pal = theme::main_palette(&ctx);
        let authorized = self.screenshot.is_none() && selectionwatch::authorized();
        ui.painter()
            .rect_filled(ctx.viewport_rect(), CornerRadius::ZERO, pal.window_bg);
        ui.add_enabled_ui(!self.prefs.open, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            self.draw_header(ui, &pal);
            egui::ScrollArea::vertical()
                .id_salt("popbar-page-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let available = ui.available_width();
                    let width = (available - 48.0).clamp(1.0, 682.0);
                    let top = ((ui.available_height() - 384.0) * 0.34).clamp(34.0, 84.0);
                    ui.add_space(top);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space((available - width) / 2.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(width, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(width);
                                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 14.0;
                                    ui.label(main_emphasis("试一下划词", 20.0, pal.text));
                                    let (divider, _) = ui
                                        .allocate_exact_size(Vec2::new(1.0, 21.0), Sense::hover());
                                    ui.painter().vline(
                                        divider.center().x,
                                        divider.y_range(),
                                        Stroke::new(1.0, pal.card_stroke),
                                    );
                                    ui.label(
                                        RichText::new("拖选一段文字，工具条就会出现。")
                                            .size(14.0)
                                            .color(pal.weak),
                                    );
                                });
                                ui.add_space(9.0);
                                self.draw_document(ui, &pal);
                                ui.add_space(18.0);
                                self.draw_cross_app(ui, &pal, authorized);
                            },
                        );
                    });
                    ui.add_space(16.0);
                });
        });

        // Settings sheet
        let previous_mode = self.settings.menu_bar_only;
        if self.screenshot.is_none()
            && prefs::show(
                &ctx,
                &mut self.prefs,
                &mut self.settings,
                &self.extensions,
                &self.action_status,
                authorized,
                self.status_item.is_some(),
            )
        {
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

fn same_selection(a: Option<&Selection>, b: Option<&Selection>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.start == b.start && a.end == b.end && a.text == b.text,
        (None, None) => true,
        _ => false,
    }
}

fn visible_anchor(rects: &[Rect], clip: Rect) -> Option<f32> {
    rects
        .iter()
        .rev()
        .map(|rect| rect.intersect(clip))
        .find(|rect| rect.is_positive())
        .map(|rect| rect.center().x)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DirectStatus {
    OffNeedsGrant,
    OffAuthorized,
    OnNeedsGrant,
    OnAuthorized,
}

impl DirectStatus {
    fn new(enabled: bool, authorized: bool) -> Self {
        match (enabled, authorized) {
            (false, false) => Self::OffNeedsGrant,
            (false, true) => Self::OffAuthorized,
            (true, false) => Self::OnNeedsGrant,
            (true, true) => Self::OnAuthorized,
        }
    }

    fn presentation(self) -> TriggerPresentation {
        match self {
            Self::OffNeedsGrant => (
                TriggerBadge::Off,
                "开启时需要辅助功能权限",
                Some("授权并开启…"),
            ),
            Self::OffAuthorized => (TriggerBadge::Off, "已获得辅助功能权限", Some("开启")),
            Self::OnNeedsGrant => (
                TriggerBadge::Pending,
                "请在系统设置中允许 PopBar",
                Some("打开系统设置…"),
            ),
            Self::OnAuthorized => (TriggerBadge::On, "选中文字即可呼出工具条", None),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TriggerBadge {
    On,
    Off,
    Pending,
}

impl TriggerBadge {
    fn label(self) -> &'static str {
        match self {
            Self::On => "已开启",
            Self::Off => "已关闭",
            Self::Pending => "待授权",
        }
    }
}

type TriggerPresentation = (TriggerBadge, &'static str, Option<&'static str>);

fn clipboard_status(enabled: bool) -> TriggerPresentation {
    if enabled {
        (TriggerBadge::On, "按 ⌘C，无需辅助功能权限", None)
    } else {
        (TriggerBadge::Off, "可在设置中重新开启", Some("去设置"))
    }
}

fn status_ink(badge: TriggerBadge, pal: &Palette) -> Color32 {
    match (badge, pal.dark) {
        (TriggerBadge::On, false) => Color32::from_rgb(27, 96, 74),
        (TriggerBadge::On, true) => Color32::from_rgb(145, 220, 190),
        (TriggerBadge::Pending, false) => Color32::from_rgb(130, 68, 10),
        (TriggerBadge::Pending, true) => Color32::from_rgb(248, 192, 126),
        (TriggerBadge::Off, _) => pal.weak,
    }
}

fn main_emphasis(label: &str, size: f32, color: Color32) -> RichText {
    RichText::new(label)
        .font(theme::main_emphasis_font(size))
        .color(color)
}

fn shortcut_text(
    prefix: &str,
    key: &str,
    suffix: &str,
    size: f32,
    ink: Color32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    for (part, font_id) in [
        (prefix, FontId::proportional(size)),
        (key, theme::keycap_font(size)),
        (suffix, FontId::proportional(size)),
    ] {
        job.append(part, 0.0, egui::TextFormat::simple(font_id, ink));
    }
    job
}

fn main_button(
    ui: &mut Ui,
    label: &str,
    shortcut: &str,
    glyph: Option<Glyph>,
    ink: Color32,
    pal: &Palette,
) -> egui::Response {
    let prefix = if shortcut.is_empty() {
        label.to_owned()
    } else {
        format!("{label}  ")
    };
    let galley = ui
        .painter()
        .layout_job(shortcut_text(&prefix, shortcut, "", 13.0, ink));
    let icon_space = if glyph.is_some() { 22.0 } else { 0.0 };
    let size = Vec2::new((galley.size().x + icon_space + 16.0).max(44.0), 44.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let paint_rect = rect.shrink2(Vec2::new(0.0, 4.0));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter()
            .rect_filled(paint_rect, CornerRadius::same(7), pal.hover_bg);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            paint_rect,
            CornerRadius::same(7),
            Stroke::new(1.5, pal.accent),
            StrokeKind::Inside,
        );
    }
    let left = rect.center().x - (galley.size().x + icon_space) / 2.0;
    if let Some(glyph) = glyph {
        let mark =
            Rect::from_center_size(Pos2::new(left + 7.5, rect.center().y), Vec2::splat(15.0));
        paint_glyph(ui.painter(), mark, glyph, ink);
    }
    let pos = Pos2::new(left + icon_space, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(pos, galley, ink);
    resp
}

fn trigger_column(
    ui: &mut Ui,
    glyph: Glyph,
    title: &str,
    badge: TriggerBadge,
    hint: egui::text::LayoutJob,
    action: Option<&str>,
    pal: &Palette,
) -> bool {
    let rect = ui.available_rect_before_wrap();
    ui.painter().hline(
        rect.x_range(),
        rect.top(),
        Stroke::new(1.0, pal.card_stroke),
    );
    ui.add_space(10.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (tile, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
        ui.painter().rect_stroke(
            tile,
            CornerRadius::same(8),
            Stroke::new(1.0, pal.card_stroke),
            StrokeKind::Inside,
        );
        paint_glyph(ui.painter(), tile.shrink(7.0), glyph, pal.accent);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal(|ui| {
                ui.label(main_emphasis(title, 14.0, pal.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    egui::Frame::new()
                        .stroke(Stroke::new(1.0, pal.card_stroke))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(7, 3))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(badge.label())
                                    .size(12.0)
                                    .strong()
                                    .color(status_ink(badge, pal)),
                            );
                        });
                });
            });
            ui.label(hint);
            action.is_some_and(|label| main_button(ui, label, "", None, pal.accent, pal).clicked())
        })
        .inner
    })
    .inner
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
    use super::{
        applies, clipboard_status, float_window_pos, visible_anchor, ActionId, DirectStatus,
        TriggerBadge,
    };
    use egui::{pos2, vec2, Pos2, Rect};

    #[test]
    fn demo_selection_survives_tab_and_escape_dismisses_actions() {
        use super::{doc_id, PopBarApp, Screenshot, Settings};
        use eframe::App as _;
        use egui::{Context, Event, Key, Modifiers, RawInput};

        let ctx = Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = PopBarApp::new(
            &cc,
            Settings::default(),
            Some(Screenshot {
                path: Default::default(),
                select_text: false,
            }),
        );
        // Skip native setup and watchers; run the actual interactive UI.
        app.screenshot = None;
        let mut frame = eframe::Frame::_new_kittest();
        let mut run = |app: &mut PopBarApp, key: Option<Key>, modifiers| {
            let events = key
                .into_iter()
                .map(|key| Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                })
                .collect();
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(980.0, 640.0))),
                events,
                ..Default::default()
            };
            ctx.run_ui(input, |ui| app.ui(ui, &mut frame))
                .textures_delta
                .clear();
        };
        run(&mut app, None, Modifiers::NONE);
        app.pending_restore = Some((0, super::SAMPLE_SELECTION.chars().count()));
        run(&mut app, None, Modifiers::NONE);
        assert_eq!(
            app.selection.as_ref().unwrap().text,
            super::SAMPLE_SELECTION
        );
        assert!(ctx.memory(|mem| mem.has_focus(doc_id())));
        assert!(!app.bar_items.is_empty());
        assert!(app.bar_items.iter().all(|item| item.enabled));
        assert!(!app
            .bar_keys
            .contains(&super::ActionKey::Builtin(ActionId::OpenLink)));
        let (url_keys, url_items) = app.build_demo_actions("https://example.com");
        let link = url_keys
            .iter()
            .position(|key| *key == super::ActionKey::Builtin(ActionId::OpenLink))
            .unwrap();
        assert_eq!(url_items[link].title, ActionId::OpenLink.title());
        let (external_keys, external_items) = app.build_bar(super::SAMPLE_SELECTION, false);
        let external_link = external_keys
            .iter()
            .position(|key| *key == super::ActionKey::Builtin(ActionId::OpenLink))
            .unwrap();
        assert!(!external_items[external_link].enabled);
        run(&mut app, Some(Key::Tab), Modifiers::NONE);
        assert!(!ctx.memory(|mem| mem.has_focus(doc_id())));
        assert_eq!(
            app.selection.as_ref().unwrap().text,
            super::SAMPLE_SELECTION
        );
        run(&mut app, Some(Key::Escape), Modifiers::NONE);
        assert!(app.dismissed);
        run(&mut app, Some(Key::Comma), Modifiers::COMMAND);
        assert!(app.prefs.open);
        run(&mut app, Some(Key::Escape), Modifiers::NONE);
        assert!(!app.prefs.open);
    }

    #[test]
    fn trigger_statuses_distinguish_setting_from_permission() {
        for (enabled, authorized, state, action) in [
            (
                false,
                false,
                DirectStatus::OffNeedsGrant,
                Some("授权并开启…"),
            ),
            (false, true, DirectStatus::OffAuthorized, Some("开启")),
            (
                true,
                false,
                DirectStatus::OnNeedsGrant,
                Some("打开系统设置…"),
            ),
            (true, true, DirectStatus::OnAuthorized, None),
        ] {
            assert_eq!(DirectStatus::new(enabled, authorized), state);
            let (badge, _, control) = state.presentation();
            assert_eq!(control, action);
            let expected = match (enabled, authorized) {
                (false, _) => TriggerBadge::Off,
                (true, false) => TriggerBadge::Pending,
                (true, true) => TriggerBadge::On,
            };
            assert_eq!(badge, expected);
        }
        assert_eq!(clipboard_status(true).0, TriggerBadge::On);
        assert!(clipboard_status(true).1.contains("无需辅助功能权限"));
        assert_eq!(clipboard_status(true).2, None);
        assert_eq!(clipboard_status(false).0, TriggerBadge::Off);
        assert_eq!(clipboard_status(false).2, Some("去设置"));
    }

    #[test]
    fn selection_anchor_follows_only_the_last_visible_part() {
        let clip = Rect::from_min_max(pos2(20.0, 10.0), pos2(90.0, 50.0));
        let rows = [
            Rect::from_min_max(pos2(25.0, 15.0), pos2(55.0, 25.0)),
            Rect::from_min_max(pos2(60.0, 45.0), pos2(110.0, 55.0)),
            Rect::from_min_max(pos2(54.0, 59.0), pos2(60.0, 66.0)),
        ];
        assert_eq!(visible_anchor(&rows, clip), Some(75.0));
        assert_eq!(visible_anchor(&rows[2..], clip), None);
    }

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
