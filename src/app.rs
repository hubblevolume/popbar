use crate::access::{Access, Restarted};
use crate::ai;
use crate::anim::{self, SpringConfig};
use crate::assist::{self, Assist};
use crate::bar;
use crate::borrow;
use crate::clipwatch::{self, PointerInfo};
use crate::extensions::{self, Extension};
use crate::icons::Glyph;
use crate::lens::{self, Kind, Sample};
use crate::mac::{
    self, GlobalHotkey, Guess, Hotkey, Look, Panel, PanelContent, StatusCommand, StatusItem, Word,
};
use crate::model::{self, applies, ActionId, ActionKey, HotkeyPreset, Settings};
use crate::prefs::{self, Prefs, Section};
use crate::selectionwatch::{self, Change as SelectionChange, EditAction, Source};
use crate::textops::{self, Count, TextOp};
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

/// Height of the transparent title bar strip above the content.
pub const TITLE_BAR: f32 = 28.0;
/// The window as first opened: every settings page but the picker fits without scrolling.
pub const DEFAULT_SIZE: [f32; 2] = [560.0, 404.0 + TITLE_BAR];

type ActionStatus = Arc<Mutex<Option<(String, bool)>>>;

fn doc_id() -> Id {
    Id::unique("popbar-document")
}

#[cfg(test)]
const SAMPLE_SELECTION: &str = Sample::Words.content().1;

// Changes to the examples are session drafts, never preferences or disk data.
struct PageDraft {
    text: String,
    range: (usize, usize),
}

// egui cursors count Unicode scalar values, not UTF-8 bytes.
fn selection_range(document: &str, word: &str) -> Option<(usize, usize)> {
    let byte = document.find(word)?;
    let start = document[..byte].chars().count();
    Some((start, start + word.chars().count()))
}

#[derive(Clone, Copy)]
pub enum AiShot {
    Presets,
    Form,
}

pub struct Screenshot {
    pub ai: Option<AiShot>,
    pub path: PathBuf,
    pub select_text: bool,
    pub sample: Sample,
    pub spectrum: bool,
    pub section: Option<Section>,
}

#[derive(Clone)]
struct Selection {
    start: usize,
    end: usize,
    text: String,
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
    TextOp(TextOp),
    AiCommand(ai::Command),
    Undo,
}

/// What AI, Text or Spelling has to offer for a selection.
enum SecondRow {
    Open(Vec<Word>, Vec<Option<FloatChoice>>),
    /// There is only one thing to choose, so a click does it.
    Run(ai::Command),
    /// No interface has been added yet.
    Settings,
    Say(&'static str),
}

/// A second row that is open beside the bar.
struct Flyout {
    /// The item of the bar it belongs to.
    parent: usize,
    choices: Vec<Option<FloatChoice>>,
}

/// How a changed text reached the person.
enum Delivery {
    /// The source app was asked to take it; its reply comes later.
    Queued,
    Copied,
    Failed(String),
}

/// The window shows one page at a time: the home specimen, or one settings section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Home,
    Settings(Section),
}

/// A short fade for a page that has just replaced another. `None` starts it on the next
/// frame; it asks for repaints only while it runs.
fn fade_in(since: &mut Option<f64>, now: f64, instant: bool) -> f32 {
    const SECONDS: f64 = 0.16;
    let age = now - *since.get_or_insert(now);
    if instant || age >= SECONDS {
        return 1.0;
    }
    anim::cubic_out((age / SECONDS) as f32)
}

/// The last text the person copied, and what tells whether it is still there.
struct RecentCopy {
    text: String,
    count: i64,
    at: Instant,
}

/// What to do once the selection is confirmed.
enum AfterCheck {
    Ask(ai::Command),
    /// Put this on the clipboard and paste it over `expected`.
    Paste {
        expected: String,
        text: String,
    },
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
    /// The middle of each item on screen.
    centers: Vec<f32>,
    /// The bar sits below the text and grows downwards.
    below: bool,
    flyout: Option<Flyout>,
    /// The item that was chosen, where a tick gathers the bar.
    clicked: Option<usize>,
    /// It offers to take a replacement back.
    undo: bool,
    pending_edit: bool,
    /// The replacement on its way, to copy instead if the source app cannot take it.
    replacement: Option<String>,
    action_status: Option<ActionStatus>,
    pressed: u32,
    key_presses: u32,
    outside_since: Option<Instant>,
    starting_pointer: Option<Pos2>,
    shown: Instant,
}

impl FloatBar {
    /// A bar that a copy brought up can appear while the keys of that copy are still down or
    /// pressed again, above all when the text comes from a remote desktop. That is no typing.
    /// The first moment covers a key that came down just before the bar did.
    fn still_copying(&self, copy_keys_down: bool, now: Instant) -> bool {
        self.source.is_none()
            && self.flyout.is_none()
            && (copy_keys_down || now < self.shown + Duration::from_millis(250))
    }

    fn new(
        text: String,
        pid: u32,
        source: Option<Source>,
        anchor: Pos2,
        screen: Option<Rect>,
        now: Instant,
    ) -> Self {
        Self {
            text,
            pid,
            source,
            anchor,
            screen,
            bounds: Rect::NOTHING,
            expires: now + Duration::from_secs(8),
            choices: Vec::new(),
            centers: Vec::new(),
            below: false,
            flyout: None,
            clicked: None,
            undo: false,
            pending_edit: false,
            replacement: None,
            action_status: None,
            pressed: clipwatch::mouse_presses(),
            key_presses: clipwatch::key_presses(),
            outside_since: None,
            starting_pointer: clipwatch::pointer().map(pointer_pos),
            shown: now,
        }
    }

    /// Whether a click here belongs to the bar, its second row or a swollen icon.
    fn takes_click(&self, at: Pos2, row: Option<Rect>) -> bool {
        let mut bar = self.bounds;
        if self.below {
            bar.max.y += rise(bar.height());
        } else {
            bar.min.y -= rise(bar.height());
        }
        bar.contains(at) || row.is_some_and(|row| row.contains(at))
    }

    /// Whether the pointer is still about the bar: near it, its second row, the way between
    /// them, or the text.
    fn keeps(&self, at: Pos2, row: Option<Rect>) -> bool {
        let mut reach = self.bounds;
        reach.extend_with(self.anchor);
        if let Some(row) = row {
            reach = reach.union(row);
        }
        reach.expand(40.0).contains(at)
            || self.starting_pointer.is_some_and(|p| p.distance(at) < 16.0)
    }
}

pub struct PopBarApp {
    settings: Settings,
    prefs: Prefs,
    document: String,
    sample: Sample,
    drafts: [Option<PageDraft>; 3],
    reveal: lens::Reveal,
    selection: Option<Selection>,
    bar_items: Vec<bar::BarItem>,
    bar_keys: Vec<ActionKey>,
    demo_feedback: Option<(String, bool)>,
    demo_keyboard: bool,
    page: Page,
    /// The settings section to come back to.
    last_section: Section,
    page_from_right: bool,
    page_since: Option<f64>,
    nav_since: Option<f64>,
    /// A settings control had the keyboard on the previous frame, so Escape is for it.
    editing_setting: bool,
    glass: Option<mac::Glass>,
    styled_dark: bool,
    permission_check: Option<Instant>,
    window_focused: bool,
    copied_until: f64,
    manual_commands: bool,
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
    row_panel: Option<Panel>,
    float: Option<FloatBar>,
    assist: Assist,
    selection_watch: Option<selectionwatch::Watcher>,
    selection_authorized: bool,
    access: Access,
    /// Restarted after a press of the permission button, so return to that page.
    show_permission: bool,
    hotkey: Option<GlobalHotkey>,
    hotkey_applied: Option<(bool, HotkeyPreset)>,
    command_keys: usize,
    /// What is selected in the app in front, while it stays selected.
    live_selection: Option<(String, Source)>,
    /// The last text copied by the person, for the keys that send straight away.
    recent_copy: Option<RecentCopy>,
    /// What waits until the watcher confirms that the same text is still selected.
    after_check: Option<(Source, AfterCheck)>,
    /// The clipboard as it was when a replacement was asked for.
    clipboard_before_edit: i64,
    /// The result went onto the clipboard, for an app that can only paste.
    result_on_clipboard: bool,
    status_item: Option<StatusItem>,
    // Effective AppKit mode, not the saved preference. They can differ if a
    // native entry point could not be created on this launch.
    menu_bar_active: bool,
    menu_window_hidden: bool,
    quitting: bool,
    /// The user was told that the settings could not be saved; quitting again goes ahead.
    warned_unsaved: bool,
}

impl PopBarApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        mut settings: Settings,
        screenshot: Option<Screenshot>,
        restarted: Option<Restarted>,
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
            // Keep the requested mode for the next launch.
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

        let sample = screenshot.as_ref().map_or(Sample::Words, |s| s.sample);
        let (document, needle) = sample.content();
        let mut prefs = Prefs::default();
        if screenshot.as_ref().is_some_and(|shot| shot.spectrum) {
            prefs.open_spectrum(&settings);
        }
        match screenshot.as_ref().and_then(|shot| shot.ai) {
            Some(AiShot::Form) => prefs.ai.open_first(&settings),
            Some(AiShot::Presets) => prefs.ai.pick(),
            None => {}
        }
        if screenshot.is_none() {
            prefs.check_on_launch(&cc.egui_ctx, &settings);
        }
        // Captures can start on a settings page instead of the home page.
        let section = screenshot.as_ref().and_then(|shot| shot.section);
        let hotkey = screenshot
            .is_none()
            .then(|| GlobalHotkey::new(cc.egui_ctx.clone()));
        let mut app = Self {
            settings,
            prefs,
            document: document.to_owned(),
            sample,
            drafts: Default::default(),
            reveal: lens::Reveal::default(),
            selection: None,
            bar_items: Vec::new(),
            bar_keys: Vec::new(),
            demo_feedback: None,
            demo_keyboard: false,
            page: section.map_or(Page::Home, Page::Settings),
            last_section: section.unwrap_or(Section::Actions),
            page_from_right: false,
            page_since: Some(f64::NEG_INFINITY),
            nav_since: Some(f64::NEG_INFINITY),
            editing_setting: false,
            glass: screenshot.is_none().then(|| mac::Glass::new(cc)).flatten(),
            styled_dark: cc.egui_ctx.theme() == egui::Theme::Dark,
            permission_check: None,
            window_focused: false,
            copied_until: 0.0,
            manual_commands: false,
            demo_scroll_reset: false,
            dismissed: false,
            toast: None,
            pending_caret: None,
            pending_restore: if screenshot.is_none() {
                selection_range(document, needle)
            } else {
                None
            },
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
            row_panel: None,
            float: None,
            assist: Assist::default(),
            selection_watch: None,
            selection_authorized: false,
            access: Access::new(restarted.is_some()),
            show_permission: restarted == Some(Restarted::FromSettings),
            hotkey,
            hotkey_applied: None,
            command_keys: 0,
            live_selection: None,
            recent_copy: None,
            after_check: None,
            clipboard_before_edit: 0,
            result_on_clipboard: false,
            status_item,
            menu_bar_active: menu_window_hidden,
            menu_window_hidden,
            quitting: false,
            warned_unsaved: false,
        };
        app.sync_hotkey(&cc.egui_ctx);
        app
    }

    fn sync_hotkey(&mut self, ctx: &Context) {
        let Some(hotkey) = &self.hotkey else {
            return;
        };
        let commands = self.settings.ai.hotkey_count();
        if commands != self.command_keys {
            self.command_keys = commands;
            let taken = hotkey.set_commands(commands);
            if !taken.is_empty() {
                let keys: Vec<_> = taken.iter().map(|n| format!("⌃⌥{n}")).collect();
                self.toast = Some(Toast {
                    text: format!("{} 已被其他 App 占用", keys.join("、")),
                    at: ctx.input(|i| i.time),
                    ok: false,
                });
            }
        }
        let target = (
            self.settings.global_hotkey_enabled,
            self.settings.global_hotkey_preset,
        );
        if self.hotkey_applied == Some(target) {
            return;
        }
        self.hotkey_applied = Some(target);
        if target.0 {
            let (code, mods) = target.1.carbon_binding();
            if !hotkey.set(code, mods) {
                self.toast = Some(Toast {
                    text: format!(
                        "全局快捷键 {} 已被占用，请在触发设置中更换组合",
                        target.1.label()
                    ),
                    at: ctx.input(|i| i.time),
                    ok: false,
                });
            }
        } else {
            hotkey.clear();
        }
    }

    fn go(&mut self, page: Page) {
        if self.page == page {
            return;
        }
        self.prefs.cancel_reorder();
        if let Page::Settings(section) = page {
            self.last_section = section;
            if self.page == Page::Home {
                self.nav_since = None;
            }
        }
        // Pages lie side by side in the order of their tabs, home first.
        let place = |page: Page| match page {
            Page::Home => 0,
            Page::Settings(section) => 1 + section as usize,
        };
        self.page_from_right = place(page) > place(self.page);
        self.page = page;
        self.page_since = None;
        self.editing_setting = false;
    }

    /// See `access`: this process can be wrong about a permission the app does have.
    fn update_access(&mut self, ctx: &Context) {
        let missing = !self.selection_authorized && !selectionwatch::authorized();
        let Some(answer) = self
            .access
            .poll(ctx, missing && self.settings.external_selection)
        else {
            return;
        };
        if !missing {
            return;
        }
        if !answer.granted {
            if answer.asked {
                // macOS stays silent if the person has said no before, so always open the list.
                mac::prompt_accessibility();
                mac::open_accessibility_settings();
                self.toast = Some(Toast {
                    text: if mac::signing_is_adhoc() {
                        "请打开「拾字」的开关；若已打开，请移除后重新添加"
                    } else {
                        "请在列表中打开「拾字」的开关"
                    }
                    .to_owned(),
                    at: ctx.input(|i| i.time),
                    ok: true,
                });
            }
            return;
        }
        // Without being asked, only restart while nobody is using the app.
        let in_use = self.float.is_some()
            || self.assist.is_open()
            || !self.menu_window_hidden && ctx.input(|i| i.focused);
        if !answer.asked && in_use {
            return;
        }
        if self.prefs.ai.finish_saving(&mut self.settings) {
            self.settings.save();
        }
        if model::flush_settings() && crate::access::restart(answer.asked) {
            self.quitting = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else if answer.asked {
            self.toast = Some(Toast {
                text: "已授权，请退出拾字再重新打开".to_owned(),
                at: ctx.input(|i| i.time),
                ok: false,
            });
        }
    }

    fn open_window(&mut self, ctx: &Context) {
        self.menu_window_hidden = false;
        // Opening a window must not bring the Dock icon back in menu-bar mode.
        if self.menu_bar_active {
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
        let applied = match &self.status_item {
            Some(item) => item.set_mode(only),
            None => !only && !self.menu_bar_active,
        };
        if !applied {
            self.toast = Some(Toast {
                text: "暂时无法使用菜单栏入口，窗口和 Dock 图标会保留".to_owned(),
                at: ctx.input(|input| input.time),
                ok: false,
            });
            return false;
        }
        self.settings.menu_bar_only = only;
        self.menu_bar_active = only;
        if only {
            self.menu_window_hidden = true;
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        } else {
            self.open_window(ctx);
        }
        true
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
        let needle = self.sample.content().1;
        if let Some((start, end)) = selection_range(&self.document, needle) {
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

    fn set_page(&mut self, ctx: &Context, draft: PageDraft) {
        self.document = draft.text;
        let end = self.document.chars().count();
        let (a, b) = (draft.range.0.min(end), draft.range.1.min(end));
        self.pending_restore = (a != b).then_some((a.min(b), a.max(b)));
        self.pending_caret = (a == b).then_some(b);
        self.selection = None;
        self.spelling = None;
        self.demo_feedback = None;
        self.dismissed = false;
        self.manual_commands = false;
        self.demo_scroll_reset = true;
        self.copied_until = 0.0;
        egui::TextEdit::store_state(ctx, doc_id(), egui::text_edit::TextEditState::default());
        ctx.request_repaint();
    }

    fn fresh_draft(sample: Sample) -> PageDraft {
        let (doc, needle) = sample.content();
        PageDraft {
            text: doc.to_owned(),
            range: selection_range(doc, needle).unwrap_or((0, 0)),
        }
    }

    fn restore_demo(&mut self, ctx: &Context) {
        self.set_page(ctx, Self::fresh_draft(self.sample));
    }

    fn switch_sample(&mut self, ctx: &Context, next: Sample) {
        if next == self.sample {
            return;
        }
        let range = self
            .selection
            .as_ref()
            .map(|s| (s.start, s.end))
            .or_else(|| {
                let r = egui::TextEdit::load_state(ctx, doc_id())?
                    .cursor
                    .char_range()?
                    .as_sorted_char_range();
                Some((r.start.0, r.end.0))
            })
            .unwrap_or((0, 0));
        self.drafts[self.sample.index()] = Some(PageDraft {
            text: std::mem::take(&mut self.document),
            range,
        });
        let next_page = self.drafts[next.index()]
            .take()
            .unwrap_or_else(|| Self::fresh_draft(next));
        self.sample = next;
        self.set_page(ctx, next_page);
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
                            self.copied_until = ctx.input(|i| i.time) + 0.85;
                            // The grid has already been painted for this input event.
                            ctx.request_repaint();
                            ctx.request_repaint_after(Duration::from_millis(850));
                        }
                        if edit.is_none() {
                            message = Some(("已拷贝".to_owned(), true));
                        }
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
                    let url = self
                        .settings
                        .search_engine
                        .url(&query, &self.settings.custom_search_url);
                    match open_argv(&[url.as_str()]) {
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
                // These open a second row in the popup presenters.
                ActionId::Spelling | ActionId::Text | ActionId::Ai => return None,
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

    /// The settings strip: a way back on the left, one tab per page in the middle.
    fn draw_nav(&mut self, ui: &mut Ui, pal: &Palette, rect: Rect, section: Section) {
        let nav = ui.new_child(
            UiBuilder::new()
                .id_salt("settings-nav")
                .max_rect(rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        nav.painter().hline(
            rect.x_range(),
            rect.bottom() - 0.5,
            Stroke::new(0.5, pal.separator),
        );
        let tabs = [
            (Section::Actions, "操作"),
            (Section::Extensions, "扩展"),
            (Section::Ai, "AI"),
            (Section::Trigger, "触发与权限"),
            (Section::Appearance, "外观"),
            (Section::Software, "软件"),
        ];
        // One face for every tab: only the capsule and the ink move.
        let font = theme::label_font(theme::TEXT_LABEL);
        let widths: Vec<f32> = tabs
            .iter()
            .map(|(_, label)| {
                nav.painter()
                    .layout_no_wrap(label.to_string(), font.clone(), pal.text)
                    .size()
                    .x
            })
            .collect();
        // Centred, but never over the back arrow: a zoomed-in strip gives up padding first.
        let gap = 4.0;
        let first = rect.left() + 16.0 + 30.0 + 4.0;
        let labels = widths.iter().sum::<f32>() + gap * (tabs.len() - 1) as f32;
        let padding = ((rect.right() - 8.0 - first - labels) / tabs.len() as f32).clamp(8.0, 24.0);
        let total = labels + padding * tabs.len() as f32;
        let mut left = (rect.center().x - total / 2.0).max(first);
        let slots: Vec<Rect> = widths
            .iter()
            .map(|width| {
                let slot = Rect::from_min_size(
                    egui::pos2(left, rect.top()),
                    egui::vec2(*width + padding, rect.height()),
                );
                left += width + padding + gap;
                slot
            })
            .collect();
        let body = |slot: Rect| slot.shrink2(egui::vec2(0.0, 5.0));
        let instant = mac::reduce_motion() || self.screenshot.is_some();
        let back = body(Rect::from_min_size(
            egui::pos2(rect.left() + 16.0, rect.top()),
            egui::vec2(30.0, rect.height()),
        ));
        if lens::icon_button(&nav, back, Glyph::Back, "返回首页", pal, instant)
            .on_hover_text("返回首页（Esc）")
            .clicked()
        {
            self.go(Page::Home);
        }
        let current = tabs
            .iter()
            .position(|(tab, _)| *tab == section)
            .unwrap_or_default();
        // Animate offsets within the bar, not screen coordinates: scrolling, resizes
        // and reanchoring never make the capsule trail the window itself.
        let origin = rect.center().x;
        let edge = |name: &'static str, x: f32| {
            origin
                + anim::spring_value(
                    nav.ctx(),
                    Id::unique(name),
                    x - origin,
                    SpringConfig::SNAPPY,
                    instant,
                )
        };
        let capsule = Rect::from_x_y_ranges(
            edge("lens-nav-leading", slots[current].left())
                ..=edge("lens-nav-trailing", slots[current].right()),
            body(rect).y_range(),
        );
        widgets::capsule(nav.painter(), capsule, theme::RADIUS_CONTROL, pal);
        for (index, ((tab, label), &slot)) in tabs.iter().zip(&slots).enumerate() {
            let selected = index == current;
            let resp = nav.interact(slot, nav.scope_id().with(("tab", index)), Sense::click());
            resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, nav.is_enabled(), selected, label)
            });
            if resp.hovered() {
                nav.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let hover = anim::spring_value(
                nav.ctx(),
                resp.id.with("hover"),
                f32::from(resp.hovered() && !selected),
                SpringConfig::SNAPPY,
                instant,
            )
            .clamp(0.0, 1.0);
            if hover > 0.0 {
                nav.painter()
                    .rect_filled(body(slot), 8, fade(pal.text, 0.06 * hover));
            }
            if self.demo_keyboard && resp.has_focus() {
                nav.painter().rect_stroke(
                    body(slot),
                    8,
                    Stroke::new(1.5, pal.accent),
                    StrokeKind::Inside,
                );
            }
            // Ink follows the capsule, so colour and shape arrive together.
            let covered = (capsule.right().min(slot.right()) - capsule.left().max(slot.left()))
                .max(0.0)
                / slot.width();
            nav.painter().text(
                slot.center(),
                Align2::CENTER_CENTER,
                label,
                font.clone(),
                theme::mix(pal.weak, pal.text, covered.min(1.0)),
            );
            if resp.clicked() {
                self.go(Page::Settings(*tab));
            }
        }
    }

    fn draw_document(&mut self, ui: &mut Ui, pal: &Palette, height: f32) {
        let bottom = ui.cursor().top() + height;
        let instant = mac::reduce_motion() || self.screenshot.is_some();
        let header = lens::header(ui, pal, self.sample, instant);
        // A real header release is also an outside click for TextEdit. Keep the
        // range for this render; the next pass installs it in the native editor
        // state after that click has finished, not during focus-loss handling.
        if let Some(sample) = header.sample {
            self.switch_sample(ui.ctx(), sample);
        } else if header.reset {
            self.restore_demo(ui.ctx());
        }
        if header.settings {
            self.go(Page::Settings(self.last_section));
        }
        // Home never scrolls: the command keys grow to a comfortable height first, then
        // the text area takes what the window still has to spare.
        const GAP: f32 = 12.0;
        ui.add_space(GAP);
        let suggestions = if self.spelling.is_some() { 32.0 } else { 0.0 };
        let spare = (bottom
            - ui.cursor().top()
            - lens::CARD_HEIGHT
            - GAP
            - bar::DEMO_TRACK_HEIGHT
            - suggestions)
            .max(0.0);
        let relaxed = (spare * 0.5).min(bar::DEMO_TRACK_GROWTH);
        let field = ui
            .allocate_space(egui::vec2(
                ui.available_width(),
                lens::CARD_HEIGHT + (spare - relaxed).min(140.0),
            ))
            .1;
        lens::card(ui.painter(), field, pal);
        // The editor owns its true character geometry; neither pointer nor caret follows a visual transform.
        let edit_box = Rect::from_min_max(
            field.min + egui::vec2(14.0, 8.0),
            field.right_bottom() - egui::vec2(14.0, 34.0),
        );
        let mut editor = ui.new_child(UiBuilder::new().max_rect(edit_box));
        editor.set_clip_rect(ui.clip_rect().intersect(edit_box));
        let dragging = self.draw_editor(&mut editor, pal);
        let selected = self.selection.as_ref().map_or("", |s| s.text.as_str());
        let kind = Kind::of(selected);
        let count = self.selection.as_ref().map_or(0, |s| s.end - s.start);
        let now = ui.input(|i| i.time);
        let shown = self.reveal.alpha(kind, now, instant);
        if shown < 1.0 && ui.is_rect_visible(field) {
            ui.ctx().request_repaint();
        }
        let footer = Rect::from_min_max(
            egui::pos2(edit_box.left(), field.bottom() - 32.0),
            egui::pos2(edit_box.right(), field.bottom() - 8.0),
        );
        let paused = self.selection.is_some()
            && ((!self.settings.auto_show && !self.manual_commands) || self.dismissed);
        let caption = if paused {
            "命令已暂停".to_owned()
        } else if let Some((message, _)) = &self.demo_feedback {
            message.clone()
        } else {
            kind.caption(count)
        };
        // The kind of selection lights its corner of the card.
        if self.selection.is_some() && !paused {
            let light = fade(pal.accent, shown * if pal.dark { 0.13 } else { 0.09 });
            let at = egui::pos2(field.left() + 34.0, field.bottom());
            let inside = field.shrink(1.0);
            let corner = f32::from(theme::RADIUS_CARD) - 1.0;
            let reach = egui::vec2(190.0, 74.0);
            ui.painter()
                .add(theme::glow_in(inside, corner, at, reach, light));
        }
        let badge_width = 46.0;
        let available = (if paused {
            footer.width() - 90.0
        } else {
            footer.width()
        } - badge_width
            - 6.0)
            .max(16.0);
        let badge = Rect::from_min_size(
            egui::pos2(footer.left(), footer.center().y - 9.0),
            Vec2::new(badge_width, 18.0),
        );
        lens::kind_mark(ui.painter(), badge.left_center(), kind, pal, shown);
        let status = Rect::from_min_size(
            egui::pos2(badge.right() + 6.0, footer.top()),
            Vec2::new(available, footer.height()),
        );
        let mut status_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(status)
                .layout(Layout::left_to_right(Align::Center)),
        );
        status_ui.set_clip_rect(ui.clip_rect().intersect(status));
        status_ui
            .add(
                egui::Label::new(
                    RichText::new(&caption)
                        .size(theme::TEXT_CAPTION)
                        .color(fade(pal.weak, shown)),
                )
                .truncate(),
            )
            .on_hover_text(&caption);
        if paused {
            let chip = Rect::from_min_size(
                egui::pos2(footer.right() - 80.0, footer.top()),
                Vec2::new(80.0, 24.0),
            );
            let r = ui.interact(chip, Id::unique("lens-resume-actions"), Sense::click());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "激活命令"));
            ui.painter().rect_filled(
                chip,
                theme::RADIUS_CONTROL,
                fade(pal.text, if r.hovered() { 0.14 } else { 0.08 }),
            );
            if r.has_focus() {
                ui.painter().rect_stroke(
                    chip,
                    theme::RADIUS_CONTROL,
                    Stroke::new(1.5, pal.accent),
                    StrokeKind::Inside,
                );
            }
            ui.painter().text(
                chip.center(),
                Align2::CENTER_CENTER,
                "激活命令",
                theme::label_font(theme::TEXT_LABEL),
                pal.text,
            );
            if r.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if r.clicked() {
                self.manual_commands = true;
                self.dismissed = false;
                ui.ctx().request_repaint();
            }
        }
        ui.add_space(GAP);
        let commands = ui
            .allocate_space(egui::vec2(
                ui.available_width(),
                bar::DEMO_TRACK_HEIGHT + relaxed,
            ))
            .1;
        self.draw_demo_bar(ui, commands, dragging, pal);
        if let Some(spelling) = &self.spelling {
            let start = spelling.selection.start;
            let end = spelling.selection.end;
            ui.spacing_mut().interact_size.y = 24.0;
            let clicked = ui
                .horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("拼写建议")
                            .size(theme::TEXT_CAPTION)
                            .color(pal.weak),
                    );
                    let mut picked = None;
                    for guess in &spelling.guesses {
                        if widgets::button(ui, &guess.word, false, pal).clicked() {
                            picked = Some(guess.replacement.clone());
                        }
                    }
                    picked
                })
                .inner;
            if let Some(word) = clicked {
                self.replace_selection(start, end, &word);
                self.spelling = None;
            }
        }
    }

    fn draw_editor(&mut self, ui: &mut Ui, pal: &Palette) -> bool {
        let height = ui.available_height();
        let mut doc_scroll = egui::ScrollArea::vertical()
            .id_salt("popbar-doc-scroll")
            .animated(false)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .auto_shrink([false, false])
            // The card is shorter than the default minimum in the smallest window.
            .min_scrolled_height(0.0)
            .max_height(height);
        if std::mem::take(&mut self.demo_scroll_reset) {
            doc_scroll = doc_scroll.vertical_scroll_offset(0.0);
        }
        // The highlight goes underneath the text once this frame's selection is known.
        let highlight = ui.painter().add(egui::Shape::Noop);
        let scroll = doc_scroll.show(ui, |ui| {
            ui.visuals_mut().selection.bg_fill = Color32::TRANSPARENT;
            ui.visuals_mut().selection.stroke.color = pal.text;
            ui.visuals_mut().text_cursor.stroke.color = pal.accent;
            egui::TextEdit::multiline(&mut self.document)
                .id(doc_id())
                .desired_rows(2)
                .font(FontId::proportional(theme::TEXT_HERO))
                .text_color(pal.text)
                .hint_text(RichText::new("输入一段文字试试").color(pal.weak))
                .frame(egui::Frame::NONE)
                .margin(Margin::ZERO)
                .desired_width(ui.available_width())
                .min_size(Vec2::new(0.0, height))
                // A line or two rests in the middle; longer text fills from the top.
                .align(Align2::LEFT_CENTER)
                .show(ui)
        });
        let output = scroll.inner;
        let focused = ui.memory(|mem| mem.has_focus(doc_id()));
        let clip = output
            .text_clip_rect
            .intersect(scroll.inner_rect)
            .intersect(ui.clip_rect());
        let range = if let Some(requested) = self.pending_restore {
            // Already show the incoming page's actual selection and commands on
            // release, even before TextEdit regains focus on the next frame.
            Some(requested)
        } else if self.pending_caret.is_some() {
            None
        } else if focused {
            // The editor stores a drag after it reports `cursor_range`; read what it stored,
            // or the highlight trails the pointer by a frame.
            let stored = output.state.cursor.range(&output.galley);
            stored.or(output.cursor_range).map(|range| {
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
            Some(Selection { start, end, text })
        });
        if !same_selection(self.selection.as_ref(), new_selection.as_ref()) {
            self.dismissed = false;
            self.manual_commands = false;
            self.spelling = None;
            if new_selection.is_some() {
                self.demo_feedback = None;
            }
        }
        if output.response.changed() {
            self.demo_feedback = None;
        }
        if let Some((start, end)) = range.filter(|(start, end)| start < end) {
            let ink = lens::selection(pal, focused);
            let shapes = model::selection_rects(&output.galley, output.galley_pos, start, end)
                .into_iter()
                .map(|rect| egui::Shape::rect_filled(rect.shrink2(Vec2::new(0.0, 1.0)), 4, ink))
                .collect();
            ui.painter()
                .with_clip_rect(clip)
                .set(highlight, egui::Shape::Vec(shapes));
        }
        self.selection = new_selection;
        output.response.is_pointer_button_down_on()
    }

    fn build_bar(&self, text: &str, editable: bool) -> (Vec<ActionKey>, Vec<bar::BarItem>) {
        let mut keys = Vec::new();
        let mut items = Vec::new();
        for (id, enabled) in self.settings.ordered_actions() {
            // Only what suits the selection, in the order chosen in the settings: Open Link
            // appears for a link and stays out of the way otherwise.
            if !enabled || !applies(id, text, editable) {
                continue;
            }
            keys.push(ActionKey::Builtin(id));
            items.push(bar::BarItem {
                title: id.title().to_owned(),
                glyph: Glyph::from(id),
                enabled: true,
                shortcut: id.shortcut(),
            });
        }
        if !text.trim().is_empty() {
            for extension in &self.extensions {
                if !self.settings.extension_enabled(&extension.identifier) || !extension.runnable()
                {
                    continue;
                }
                keys.push(ActionKey::Extension(extension.identifier.clone()));
                items.push(bar::BarItem {
                    title: extension.name.clone(),
                    glyph: Glyph::extension(&extension.identifier),
                    enabled: true,
                    shortcut: None,
                });
            }
        }
        (keys, items)
    }

    fn build_demo_actions(&self, text: &str) -> (Vec<ActionKey>, Vec<bar::BarItem>) {
        [
            ActionId::Search,
            ActionId::Cut,
            ActionId::OpenLink,
            ActionId::Lookup,
            ActionId::Copy,
            ActionId::RevealFile,
            ActionId::Spelling,
            ActionId::Paste,
            ActionId::Mail,
        ]
        .into_iter()
        .map(|id| {
            (
                ActionKey::Builtin(id),
                bar::BarItem {
                    title: id.title().into(),
                    glyph: Glyph::from(id),
                    enabled: !text.trim().is_empty() && applies(id, text, true),
                    shortcut: id.shortcut(),
                },
            )
        })
        .unzip()
    }

    fn draw_demo_bar(&mut self, ui: &mut Ui, lane: Rect, dragging: bool, pal: &Palette) {
        let text = self.selection.as_ref().map_or("", |s| s.text.as_str());
        (self.bar_keys, self.bar_items) = self.build_demo_actions(text);
        let active = (self.settings.auto_show || self.manual_commands)
            && !dragging
            && !self.dismissed
            && !text.is_empty();
        let left = self.copied_until - ui.input(|input| input.time);
        if left > 0.0 {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(left));
        }
        let copied = (left > 0.0)
            .then(|| {
                self.bar_keys
                    .iter()
                    .position(|k| *k == ActionKey::Builtin(ActionId::Copy))
            })
            .flatten();
        let outcome = bar::show_demo(
            ui,
            lane,
            &self.bar_items,
            pal,
            active,
            Id::unique("home-commands"),
            copied,
        );
        if self.screenshot.is_none() {
            if let Some(key) = outcome.clicked.and_then(|i| self.bar_keys.get(i).cloned()) {
                self.perform_action(ui.ctx(), key);
            }
        }
    }

    fn update_external_bar(&mut self, ctx: &Context, active_pid: Option<u32>, now: Instant) {
        let update = self
            .selection_watch
            .as_ref()
            .map(|w| w.poll())
            .unwrap_or_default();
        if self.selection_watch.is_some() {
            self.selection_authorized = update.authorized;
        }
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
        let settled = self.panel.as_mut().and_then(Panel::take_settled);
        let click = self.panel.as_mut().and_then(Panel::take_click);
        let row_click = self.row_panel.as_mut().and_then(Panel::take_click);
        let choice = self.float.as_mut().and_then(|float| {
            if let Some(index) = click {
                float.clicked = Some(index);
                return float.choices.get(index).cloned().flatten();
            }
            let row = float.flyout.as_ref()?;
            let choice = row.choices.get(row_click?).cloned().flatten();
            float.clicked = Some(row.parent);
            choice
        });
        if let Some(choice) = choice {
            self.perform_external(ctx, choice, now);
        } else if let Some(index) = settled {
            self.pointer_settled(ctx, index, now);
        }
        if let Some(reply) = update.reply {
            self.edit_replied(ctx, &reply, now);
        }
        if let Some((token, outcome)) = update.checked {
            self.selection_checked(ctx, token, outcome, now);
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

        // The keys that run a command send at once, so they must never pick up a selection
        // that is gone or belongs to another app.
        match &update.change {
            Some(SelectionChange::Selected { text, source, .. }) => {
                self.live_selection = Some((text.clone(), *source));
            }
            Some(SelectionChange::Cleared) => self.live_selection = None,
            None => {}
        }
        if secure
            || !self.settings.external_selection
            || !self.selection_authorized
            || self
                .live_selection
                .as_ref()
                .is_some_and(|(_, source)| foreground.is_some_and(|pid| pid != source.pid))
        {
            self.live_selection = None;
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
                if self.float.as_ref().is_some_and(|float| {
                    float.source.is_some() && !float.choices.is_empty() && !float.undo
                }) =>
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
                self.recent_copy = Some(RecentCopy {
                    text: copy.text.clone(),
                    count: copy.count,
                    at: now,
                });
                self.summon_float(ctx, copy.text, copy.anchor, source_pid, None, now);
                return;
            }
        }

        let hotkey = self.hotkey.as_ref().and_then(GlobalHotkey::take_triggered);
        if let Some(Hotkey::Command(index)) = hotkey {
            self.run_command_key(ctx, index, foreground, now);
            return;
        }
        if hotkey == Some(Hotkey::Summon) {
            if self.assist.is_open() {
                self.assist.close();
                return;
            }
            if self.float.as_ref().is_some_and(|f| !f.choices.is_empty()) {
                self.close_float();
                return;
            }
            if let Some(anchor) = clipwatch::pointer() {
                let clipboard_ok =
                    mac::clipboard_has_public_text() || (vm && mac::clipboard_has_bridged_text());
                let text = if clipboard_ok && (!secure || vm) {
                    get_clipboard().ok().filter(|t| {
                        let trimmed = t.trim();
                        !trimmed.is_empty() && t.len() <= 3 * 51_200 && !t.contains('\0')
                    })
                } else {
                    None
                };
                if let Some(text) = text {
                    let pid = foreground.unwrap_or(0);
                    self.summon_float(ctx, text, anchor, pid, None, now);
                    return;
                }
                let anchor_pos = pointer_pos(anchor);
                let screen = mac::work_area(anchor_pos).or_else(|| {
                    anchor.display.map(|(x, y, w, h)| {
                        Rect::from_min_size(
                            Pos2::new(x as f32, y as f32),
                            Vec2::new(w as f32, h as f32),
                        )
                    })
                });
                let pid = foreground.unwrap_or(0);
                let float = FloatBar::new(String::new(), pid, None, anchor_pos, screen, now);
                self.replace_float(float);
                let mut look = self.look(ctx);
                look.colors.material_mode = 2;
                let content =
                    PanelContent::notice("先复制或选中一段文字", &look, max_width(screen));
                self.present_float(ctx, content, &look, now + Duration::from_millis(1600));
                return;
            }
        }

        let open = self.float.as_ref().is_some_and(|f| f.flyout.is_some());
        let row = self
            .row_panel
            .as_ref()
            .filter(|_| open)
            .and_then(Panel::frame);
        let dismiss = self.float.as_mut().is_some_and(|float| {
            if float.choices.is_empty() {
                return false;
            }
            let keys = clipwatch::key_presses();
            if keys != float.key_presses {
                if !float.still_copying(borrow::copy_keys_down(), now) {
                    return true;
                }
                float.key_presses = keys;
                float.expires = float.expires.max(now + Duration::from_secs(6));
            }
            let Some(pointer) = clipwatch::pointer().map(pointer_pos) else {
                return false;
            };
            let presses = clipwatch::mouse_presses();
            let on_bar = float.takes_click(pointer, row);
            let clicked_away = presses != float.pressed && !on_bar;
            float.pressed = presses;
            if clicked_away {
                return true;
            }
            if on_bar {
                // It never goes away under the pointer.
                let stay = now + Duration::from_secs(2);
                // Except when what it offers is about to run out.
                let last = float.shown + Duration::from_secs(10);
                let stay = if float.undo { stay.min(last) } else { stay };
                float.expires = float.expires.max(stay);
            }
            if float.undo || float.keeps(pointer, row) {
                float.outside_since = None;
                false
            } else {
                now.duration_since(*float.outside_since.get_or_insert(now))
                    >= Duration::from_millis(500)
            }
        });
        if dismiss {
            self.close_float();
        }
    }

    fn look(&self, ctx: &Context) -> Look {
        Look {
            cfg: model::PopupConfig::update(self.settings.popup_size),
            colors: bar::colors(&self.settings, matches!(ctx.theme(), egui::Theme::Dark)),
            labels: self.settings.show_labels,
            magnify: self.settings.magnify,
            glow: self.settings.glow,
            below: self.settings.popup_under,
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
        let look = self.look(ctx);
        let content = PanelContent::actions(&items, &look, max_width(screen));
        let mut float = FloatBar::new(text, pid, source, anchor, screen, now);
        float.choices = keys
            .into_iter()
            .map(|key| Some(FloatChoice::Action(key)))
            .collect();
        self.replace_float(float);
        self.present_float(ctx, content, &look, now + Duration::from_secs(8));
    }

    fn present_float(
        &mut self,
        ctx: &Context,
        mut content: PanelContent,
        look: &Look,
        expires: Instant,
    ) {
        self.close_second_row();
        let Some(float) = &mut self.float else { return };
        let pos = float_window_pos(
            float.anchor,
            content.size,
            float.screen,
            look.below,
            look.cfg.pointer_distance,
        );
        float.expires = expires;
        float.bounds = Rect::from_min_size(pos, content.size);
        float.below = float.bounds.center().y > float.anchor.y;
        float.centers = content.centers().iter().map(|x| pos.x + x).collect();
        content.set_below(float.below);
        if self.panel.is_none() {
            self.panel = Panel::new(ctx.clone());
        }
        if let Some(panel) = &mut self.panel {
            panel.show(pos, &content);
        } else {
            self.float = None;
        }
    }

    /// Start another bar. The second row of the last one goes with it: nothing else would
    /// close it, and it would go on taking clicks.
    fn replace_float(&mut self, float: FloatBar) {
        self.close_second_row();
        self.float = Some(float);
    }

    fn close_float(&mut self) {
        self.close_second_row();
        self.float = None;
        if let Some(panel) = &mut self.panel {
            panel.dismiss();
        }
    }

    /// Fold the bar into a tick where the chosen item was. Whatever it did speaks for itself.
    fn show_tick(&mut self, ctx: &Context, message: &str, now: Instant) {
        self.close_second_row();
        let look = self.look(ctx);
        let Some(float) = &mut self.float else { return };
        let mut content = PanelContent::tick(message, &look);
        let middle = float
            .clicked
            .and_then(|index| float.centers.get(index).copied())
            .unwrap_or(float.bounds.center().x);
        // The frame stays within the bar, so it only ever gets smaller.
        let left = float.bounds.left();
        let right = (float.bounds.right() - content.size.x).max(left);
        let x = (middle - content.size.x / 2.0).clamp(left, right);
        let pos = Pos2::new(x, float.bounds.top());
        float.choices.clear();
        float.expires = now + Duration::from_millis(900);
        float.bounds = Rect::from_min_size(pos, content.size);
        content.set_below(float.below);
        if let Some(panel) = &mut self.panel {
            panel.show(pos, &content);
        }
    }

    /// The pointer has come to rest on an item: open its second row, or close another's.
    fn pointer_settled(&mut self, ctx: &Context, index: usize, now: Instant) {
        let Some(float) = &self.float else { return };
        if float.pending_edit || float.flyout.as_ref().is_some_and(|row| row.parent == index) {
            return;
        }
        let row = match float.choices.get(index) {
            Some(Some(FloatChoice::Action(ActionKey::Builtin(action)))) => self.second_row(*action),
            _ => None,
        };
        // Resting never sends anything, opens a window or complains.
        match row {
            Some(SecondRow::Open(words, choices)) => {
                self.open_second_row(ctx, index, &words, choices, now)
            }
            _ => self.close_second_row(),
        }
    }

    /// What a command that has a second row offers for the current text.
    fn second_row(&self, action: ActionId) -> Option<SecondRow> {
        let float = self.float.as_ref()?;
        Some(match action {
            ActionId::Text => {
                let mut words = Vec::new();
                let mut choices = Vec::new();
                for op in TextOp::ALL {
                    let result = op.apply(&float.text);
                    if result != float.text {
                        words.push(Word {
                            detail: textops::preview(&float.text, &result),
                            ..Word::button(op.label())
                        });
                        choices.push(Some(FloatChoice::TextOp(op)));
                    }
                }
                words.push(Word {
                    button: false,
                    ..Word::button(Count::of(&float.text).label())
                });
                choices.push(None);
                SecondRow::Open(words, choices)
            }
            ActionId::Ai => {
                if !self.settings.ai.active().is_some_and(ai::Provider::ready) {
                    return Some(SecondRow::Settings);
                }
                match self.settings.ai.commands.as_slice() {
                    [] => SecondRow::Say("请先在设置里添加一条 AI 命令"),
                    [only] => SecondRow::Run(only.clone()),
                    commands => SecondRow::Open(
                        commands.iter().map(|c| Word::button(&c.name)).collect(),
                        commands
                            .iter()
                            .map(|c| Some(FloatChoice::AiCommand(c.clone())))
                            .collect(),
                    ),
                }
            }
            ActionId::Spelling => {
                let guesses = mac::spelling_guesses(&float.text);
                if guesses.is_empty() {
                    return Some(SecondRow::Say("没有拼写建议"));
                }
                let replace = float.source.is_some_and(can_replace);
                let verb = if replace { "替换为" } else { "拷贝" };
                let word = |guess: &Guess| Word::button(format!("{verb} {}", guess.word));
                SecondRow::Open(
                    guesses.iter().map(word).collect(),
                    guesses
                        .into_iter()
                        .map(|guess| Some(FloatChoice::Suggestion(guess)))
                        .collect(),
                )
            }
            _ => return None,
        })
    }

    fn open_second_row(
        &mut self,
        ctx: &Context,
        parent: usize,
        words: &[Word],
        choices: Vec<Option<FloatChoice>>,
        now: Instant,
    ) {
        let look = self.look(ctx);
        let Some(float) = &mut self.float else { return };
        let Some(center) = float.centers.get(parent).copied() else {
            return;
        };
        let mut content = PanelContent::second_row(words, &look, max_width(float.screen));
        let (pos, below) = second_row_pos(
            float.bounds,
            center,
            content.size,
            float.screen,
            float.below,
        );
        content.set_below(below);
        float.flyout = Some(Flyout { parent, choices });
        float.expires = now + Duration::from_secs(12);
        float.outside_since = None;
        if self.row_panel.is_none() {
            self.row_panel = Panel::new(ctx.clone());
        }
        if let Some(panel) = &mut self.row_panel {
            panel.show(pos, &content);
        } else {
            float.flyout = None;
            return;
        }
        if let Some(panel) = &mut self.panel {
            panel.hold(Some(parent));
        }
    }

    fn close_second_row(&mut self) {
        let row = self.float.as_mut().and_then(|float| float.flyout.take());
        if row.is_none() {
            return;
        }
        if let Some(panel) = &mut self.row_panel {
            panel.dismiss();
        }
        if let Some(panel) = &mut self.panel {
            panel.hold(None);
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
        let mut look = self.look(ctx);
        let Some(float) = &mut self.float else { return };
        float.choices.clear();
        float.undo = false;
        if !ok {
            look.colors.fill = theme::palette(ctx).danger;
            look.colors.fg = Color32::WHITE;
            look.colors.material_mode = 2;
        }
        // “正在…” is still under way; only what has happened gets the tick.
        let make = if ok && message.starts_with('已') {
            PanelContent::done
        } else {
            PanelContent::notice
        };
        let content = make(&message, &look, max_width(float.screen));
        self.present_float(ctx, content, &look, now + duration);
    }

    /// Say that a text was replaced, with a button that takes it back.
    fn offer_undo(&mut self, ctx: &Context, message: &str, now: Instant) {
        let look = self.look(ctx);
        let Some(float) = &mut self.float else { return };
        float.choices = vec![None, Some(FloatChoice::Undo)];
        float.undo = true;
        float.shown = now;
        float.pending_edit = false;
        // Whatever was pressed to get here is not a reason to go away.
        float.pressed = clipwatch::mouse_presses();
        float.key_presses = clipwatch::key_presses();
        let content = PanelContent::undo(message, &look, max_width(float.screen));
        self.present_float(ctx, content, &look, now + Duration::from_secs(5));
    }

    fn take_back(&mut self, ctx: &Context, now: Instant) {
        let source = self.float.as_ref().and_then(|float| float.source);
        let queued = source
            .zip(self.selection_watch.as_ref())
            .is_some_and(|(source, watcher)| watcher.edit(source, String::new(), EditAction::Undo));
        let (message, wait) = if queued {
            ("正在撤销…", 3000)
        } else {
            ("没有准备好，可按 ⌘Z 撤销", 2400)
        };
        let wait = Duration::from_millis(wait);
        self.show_float_notice(ctx, message.into(), queued, now, wait);
        if let Some(float) = &mut self.float {
            float.pending_edit = queued;
        }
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

    /// Put a changed text where the original was, or on the clipboard if that cannot work and
    /// `or_copy` allows it. The watcher checks the app, the selection and the text again
    /// before anything is written.
    fn deliver(
        &mut self,
        source: Option<Source>,
        expected: &str,
        text: &str,
        or_copy: bool,
    ) -> Delivery {
        self.clipboard_before_edit = mac::clipboard_count();
        self.result_on_clipboard = false;
        let target = source
            .filter(|source| can_replace(*source))
            .zip(self.selection_watch.as_ref());
        if let Some((source, watcher)) = target {
            let expected = expected.to_owned();
            if source.replaceable {
                if watcher.edit(source, expected, EditAction::Replace(text.to_owned())) {
                    return Delivery::Queued;
                }
            } else if watcher.edit(source, String::new(), EditAction::Check) {
                // Some browsers and editors only take text through their Paste command. The
                // clipboard stays as it is until the selection is known to be right.
                let text = text.to_owned();
                self.after_check = Some((source, AfterCheck::Paste { expected, text }));
                return Delivery::Queued;
            }
        }
        if !or_copy {
            return Delivery::Failed("未替换：选区已变化，可点“拷贝”".into());
        }
        match set_clipboard(text) {
            Ok(count) => {
                self.own_clipboard = Some(count);
                Delivery::Copied
            }
            Err(err) => Delivery::Failed(format!("无法访问剪贴板：{err}")),
        }
    }

    /// The watcher has looked at the selection again for something that was waiting for it.
    fn selection_checked(
        &mut self,
        ctx: &Context,
        token: u64,
        outcome: Result<(), &'static str>,
        now: Instant,
    ) {
        let waiting = self
            .after_check
            .take_if(|(source, _)| source.token == token);
        match waiting {
            None => {}
            Some((_, AfterCheck::Ask(command))) => {
                let current = self.float.as_ref().is_some_and(|float| {
                    float.source.is_some_and(|source| source.token == token)
                        && float.choices.is_empty()
                });
                match outcome {
                    Ok(()) if current => self.ask_ai(ctx, command, false, now),
                    Err(message) if current => {
                        let wait = Duration::from_millis(1600);
                        self.show_float_notice(ctx, message.to_owned(), false, now, wait);
                    }
                    _ => {}
                }
            }
            Some((source, AfterCheck::Paste { expected, text })) => {
                if let Err(message) =
                    outcome.and_then(|()| self.paste_over(source, expected, &text))
                {
                    let reply = selectionwatch::Reply {
                        token,
                        message,
                        ok: false,
                        undo: false,
                    };
                    self.edit_replied(ctx, &reply, now);
                }
            }
        }
    }

    fn paste_over(
        &mut self,
        source: Source,
        expected: String,
        text: &str,
    ) -> Result<(), &'static str> {
        if mac::clipboard_count() != self.clipboard_before_edit {
            return Err("剪贴板已变化，请重试");
        }
        let count = set_clipboard(text).map_err(|_| "无法访问剪贴板")?;
        self.own_clipboard = Some(count);
        self.clipboard_before_edit = count;
        self.result_on_clipboard = true;
        self.selection_watch
            .as_ref()
            .is_some_and(|watcher| watcher.edit(source, expected, EditAction::PasteResult))
            .then_some(())
            .ok_or("没有准备好，请重试")
    }

    fn edit_replied(&mut self, ctx: &Context, reply: &selectionwatch::Reply, now: Instant) {
        let (token, message, ok) = (reply.token, reply.message, reply.ok);
        if self.assist.expects(token) {
            if reply.undo {
                // The answer is in the text now. Its window makes way for a small bar at the
                // pointer that can still take it back.
                let source = self.assist.source();
                self.assist.close();
                if let (Some(source), Some(pointer)) = (source, clipwatch::pointer()) {
                    let anchor = pointer_pos(pointer);
                    let screen = mac::work_area(anchor);
                    let text = String::new();
                    self.replace_float(FloatBar::new(
                        text,
                        source.pid,
                        Some(source),
                        anchor,
                        screen,
                        now,
                    ));
                    self.offer_undo(ctx, message, now);
                }
                return;
            }
            // The result stays in its window, so nothing needs to go to the clipboard.
            let (message, report) = if ok {
                (message.to_owned(), assist::Report::Replaced)
            } else if self.result_on_clipboard {
                let message = format!("未替换，结果已拷贝：{message}");
                (message, assist::Report::Failed)
            } else {
                (format!("未替换：{message}"), assist::Report::Failed)
            };
            self.assist.report(&message, report, now);
        } else if self.float.as_ref().is_some_and(|float| {
            float.pending_edit && float.source.is_some_and(|source| source.token == token)
        }) {
            let replacement = self.float.as_mut().and_then(|f| f.replacement.take());
            if reply.undo {
                self.offer_undo(ctx, message, now);
                return;
            }
            let message = self.settle_edit(message, ok, replacement);
            self.show_float_notice(ctx, message, ok, now, Duration::from_millis(2400));
            if let Some(float) = &mut self.float {
                float.pending_edit = false;
            }
        }
    }

    /// The message for a finished replacement. One that failed is copied instead, unless
    /// the person has copied something else in the meantime.
    fn settle_edit(&mut self, message: &str, ok: bool, replacement: Option<String>) -> String {
        match replacement {
            Some(_) if !ok && mac::clipboard_count() != self.clipboard_before_edit => {
                format!("未替换，已保留你刚拷贝的内容：{message}")
            }
            Some(text) if !ok => match set_clipboard(&text) {
                Ok(count) => {
                    self.own_clipboard = Some(count);
                    format!("未替换，结果已拷贝：{message}")
                }
                Err(_) => message.to_owned(),
            },
            _ => message.to_owned(),
        }
    }

    fn finish_float(&mut self, ctx: &Context, text: String, copied: &str, now: Instant) {
        let Some(float) = &self.float else { return };
        let (source, expected) = (float.source, float.text.clone());
        let (message, ok, wait) = match self.deliver(source, &expected, &text, true) {
            Delivery::Queued => {
                if let Some(float) = &mut self.float {
                    float.pending_edit = true;
                    float.replacement = Some(text);
                }
                ("正在替换…".to_owned(), true, 3000)
            }
            Delivery::Copied => (copied.to_owned(), true, 2400),
            Delivery::Failed(error) => (error, false, 2400),
        };
        self.show_float_notice(ctx, message, ok, now, Duration::from_millis(wait));
    }

    fn ask_ai(&mut self, ctx: &Context, command: ai::Command, unseen: bool, now: Instant) {
        let Some(provider) = self.settings.ai.active().cloned() else {
            return;
        };
        let Some(float) = &self.float else { return };
        let (anchor, screen) = (float.anchor, float.screen);
        let job = assist::Job {
            provider,
            command,
            commands: self.settings.ai.commands.clone(),
            text: float.text.clone(),
            source: float.source,
            unseen,
        };
        let cfg = model::PopupConfig::update(self.settings.popup_size);
        let colors = bar::colors(&self.settings, matches!(ctx.theme(), egui::Theme::Dark));
        if self
            .assist
            .open(ctx, job, colors, anchor, screen, cfg.pointer_distance)
        {
            self.close_float();
        } else {
            self.show_float_notice(
                ctx,
                "无法打开结果窗".into(),
                false,
                now,
                Duration::from_millis(2400),
            );
        }
    }

    /// Run an AI command on what is selected now. Text copied a moment ago works too, but the
    /// window shows it and asks before sending.
    fn run_command_key(
        &mut self,
        ctx: &Context,
        index: usize,
        foreground: Option<u32>,
        now: Instant,
    ) {
        let Some(command) = self.settings.ai.commands.get(index).cloned() else {
            return;
        };
        let Some(pointer) = clipwatch::pointer() else {
            return;
        };
        // A replacement is still being made; its text must not be sent as if it were current.
        if self.float.as_ref().is_some_and(|float| float.pending_edit) {
            return;
        }
        // Without the Accessibility permission only a copy says what is meant.
        let copied = self.recent_copy.as_ref().filter(|copy| {
            copy.at.elapsed() < Duration::from_secs(60) && mac::clipboard_count() == copy.count
        });
        let picked = match (&self.live_selection, copied) {
            (Some((text, source)), _) => Some((text.clone(), Some(*source))),
            (None, Some(copy)) => Some((copy.text.clone(), None)),
            (None, None) => None,
        };
        if picked
            .as_ref()
            .and_then(|(_, source)| *source)
            .is_some_and(|source| self.assist.expects(source.token))
        {
            return;
        }
        let anchor = pointer_pos(pointer);
        let screen = mac::work_area(anchor);
        let missing = picked.is_none();
        let (text, source) = picked.unwrap_or_default();
        let pid = foreground.or(source.map(|s| s.pid)).unwrap_or(0);
        let mut float = FloatBar::new(text, pid, source, anchor, screen, now);
        float.expires = now + Duration::from_secs(2);
        self.replace_float(float);
        if missing {
            self.show_float_notice(
                ctx,
                "先选中或复制一段文字".into(),
                false,
                now,
                Duration::from_millis(1600),
            );
        } else if let Some(source) = source {
            // What was read last can be a moment old, and this sends without another look.
            let watcher = self.selection_watch.as_ref();
            if watcher.is_some_and(|w| w.edit(source, String::new(), EditAction::Check)) {
                self.after_check = Some((source, AfterCheck::Ask(command)));
            } else {
                let wait = Duration::from_millis(1600);
                self.show_float_notice(ctx, "没有准备好，请再按一次".into(), false, now, wait);
            }
        } else {
            self.ask_ai(ctx, command, true, now);
        }
    }

    fn update_assist(&mut self, ctx: &Context, now: Instant) {
        match self.assist.poll(ctx, now) {
            Some(assist::Request::Settings(id)) => {
                self.go(Page::Settings(Section::Ai));
                self.prefs.ai.open(&self.settings, &id);
                self.open_window(ctx);
            }
            Some(assist::Request::Copy(text)) => {
                let (message, report) = match set_clipboard(&text) {
                    Ok(count) => {
                        self.own_clipboard = Some(count);
                        ("已拷贝".to_owned(), assist::Report::Copied)
                    }
                    Err(err) => (format!("无法访问剪贴板：{err}"), assist::Report::Failed),
                };
                self.assist.report(&message, report, now);
            }
            Some(assist::Request::Replace {
                source,
                expected,
                text,
            }) => match self.deliver(Some(source), &expected, &text, false) {
                Delivery::Queued => {}
                Delivery::Copied => {}
                Delivery::Failed(error) => self.assist.report(&error, assist::Report::Failed, now),
            },
            None => {}
        }
    }

    fn perform_external(&mut self, ctx: &Context, choice: FloatChoice, now: Instant) {
        use ActionId::{Ai, Cut, Paste, Spelling, Text};
        let wait = Duration::from_millis(2400);
        match choice {
            FloatChoice::Action(ActionKey::Builtin(Cut)) => {
                self.start_external_edit(ctx, EditAction::Cut, now)
            }
            FloatChoice::Action(ActionKey::Builtin(Paste)) => {
                self.start_external_edit(ctx, EditAction::Paste, now)
            }
            FloatChoice::Suggestion(guess) => {
                self.finish_float(ctx, guess.replacement, "已拷贝拼写建议", now)
            }
            FloatChoice::TextOp(op) => {
                let Some(float) = &self.float else { return };
                let result = op.apply(&float.text);
                self.finish_float(ctx, result, "已处理并拷贝，可直接粘贴", now);
            }
            FloatChoice::AiCommand(command) => self.ask_ai(ctx, command, false, now),
            FloatChoice::Undo => self.take_back(ctx, now),
            FloatChoice::Action(ActionKey::Builtin(action @ (Text | Ai | Spelling))) => {
                let Some(float) = &self.float else { return };
                let Some(index) = float.clicked else { return };
                if float.flyout.as_ref().is_some_and(|row| row.parent == index) {
                    return;
                }
                match self.second_row(action) {
                    Some(SecondRow::Open(words, choices)) => {
                        self.open_second_row(ctx, index, &words, choices, now)
                    }
                    Some(SecondRow::Run(command)) => self.ask_ai(ctx, command, false, now),
                    Some(SecondRow::Settings) => {
                        // Nothing to ask yet: go straight to where an interface is added.
                        self.close_float();
                        self.go(Page::Settings(Section::Ai));
                        self.open_window(ctx);
                    }
                    Some(SecondRow::Say(message)) => {
                        let ok = action == Spelling;
                        self.show_float_notice(ctx, message.into(), ok, now, wait)
                    }
                    None => {}
                }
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
                        float.flyout = None;
                        float.expires = now + Duration::from_secs(6);
                        if let Some(panel) = &mut self.row_panel {
                            panel.hide();
                        }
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
                    if ok && !is_extension {
                        self.show_tick(ctx, &message, now);
                        return;
                    }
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

    fn draw_toast(&mut self, ctx: &Context, pal: &Palette) {
        let Some(toast) = &self.toast else { return };
        let now = ctx.input(|i| i.time);
        let age = (now - toast.at) as f32;
        if age > 2.5 {
            self.toast = None;
            return;
        }
        let reduce = mac::reduce_motion();
        let enter = if reduce || age >= 0.16 {
            1.0
        } else {
            anim::cubic_out(age / 0.16)
        };
        let exit = if reduce || age < 2.38 {
            1.0
        } else {
            anim::cubic_out((2.5 - age) / 0.12)
        };
        let alpha = enter.min(exit);
        if alpha <= 0.01 {
            return;
        }

        let font = FontId::proportional(theme::TEXT_LABEL);
        let galley =
            ctx.fonts_mut(|f| f.layout_no_wrap(toast.text.clone(), font.clone(), Color32::WHITE));
        let size = Vec2::new(galley.size().x + 42.0, 30.0);
        let screen = ctx.viewport_rect();
        let y_shift = if reduce { 0.0 } else { (1.0 - enter) * 8.0 };
        let center = Pos2::new(screen.center().x, screen.bottom() - 62.0 + y_shift);
        let (fill, dot) = if toast.ok {
            (pal.notice, theme::LEAF)
        } else {
            (pal.danger, Color32::WHITE)
        };
        egui::Area::new(Id::unique("popbar-toast"))
            .order(egui::Order::Tooltip)
            .fixed_pos(Pos2::new(center.x - size.x / 2.0, center.y - size.y / 2.0))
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
                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::same(15),
                    Stroke::new(0.6, fade(Color32::from_white_alpha(38), alpha)),
                    StrokeKind::Inside,
                );
                ui.painter().circle_filled(
                    Pos2::new(rect.left() + 14.0, rect.center().y),
                    3.2,
                    fade(dot, alpha),
                );
                ui.painter().galley_with_override_text_color(
                    Pos2::new(rect.left() + 24.0, rect.center().y - galley.size().y / 2.0),
                    galley,
                    fade(Color32::WHITE, alpha),
                );
            });
        if !reduce && age < 0.16 {
            ctx.request_repaint();
        } else if age < 2.38 {
            ctx.request_repaint_after(Duration::from_secs_f32(2.38 - age));
        } else {
            ctx.request_repaint();
        }
    }

    fn maybe_screenshot(&mut self, ctx: &Context) {
        let Some(path) = self.screenshot.as_ref().map(|shot| shot.path.clone()) else {
            return;
        };
        ctx.request_repaint(); // Captures intentionally wait for a settled native frame.
        if !self.screenshot_requested && self.frames >= 260 {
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
        if self.frames > 1200 {
            eprintln!("popbar: screenshot timed out");
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

impl eframe::App for PopBarApp {
    fn on_exit(&mut self) {
        if self.prefs.ai.finish_saving(&mut self.settings) {
            self.settings.save();
        }
        if !model::flush_settings() {
            eprintln!("popbar: the latest settings could not be written");
        }
    }

    /// The window surface is painted by `ui`; anything left over is the blur behind it.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    /// macOS can order the native panel from this main-thread pass even when
    /// eframe is not painting the minimized demo window.
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if self.screenshot.is_some() {
            return;
        }
        if let Some(command) = self.status_item.as_ref().and_then(StatusItem::take_command) {
            match command {
                StatusCommand::Open => {
                    self.go(Page::Home);
                    self.open_window(ctx);
                }
                StatusCommand::Settings => {
                    self.go(Page::Settings(self.last_section));
                    self.open_window(ctx);
                }
                StatusCommand::ToggleMode => {
                    if self.apply_display_mode(ctx, !self.settings.menu_bar_only) {
                        self.settings.save();
                    }
                }
                StatusCommand::Quit => {
                    if self.prefs.ai.finish_saving(&mut self.settings) {
                        self.settings.save();
                    }
                    if model::flush_settings() || self.warned_unsaved {
                        self.quitting = true;
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    } else {
                        self.warned_unsaved = true;
                        self.open_window(ctx);
                        self.toast = Some(Toast {
                            text: "设置没能写入磁盘；再次退出将放弃更改".to_owned(),
                            at: ctx.input(|i| i.time),
                            ok: false,
                        });
                    }
                }
            }
        }
        if self.quitting {
            return;
        }
        if std::mem::take(&mut self.show_permission) {
            self.go(Page::Settings(Section::Trigger));
            self.open_window(ctx);
        }
        // An off-screen status item is normal under AppKit. Its geometry
        // is not user input and must never change the activation policy.
        // While only the status item is visible, keep a low-frequency fallback
        // heartbeat (menu clicks and hotkeys wake immediately via callbacks).
        if self.menu_window_hidden {
            ctx.request_repaint_after(Duration::from_millis(2000));
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            if self.menu_bar_active {
                self.menu_window_hidden = true;
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            } else {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            }
        }
        if self.settings.external_selection {
            self.selection_watch
                .get_or_insert_with(|| selectionwatch::Watcher::spawn(ctx.clone()))
                .allow_borrowing(self.settings.borrow_clipboard, self.settings.cage_selection);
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
        self.update_assist(ctx, Instant::now());
        self.update_access(ctx);
        // A key can finish saving after the person has left the settings.
        if self.prefs.ai.poll(&mut self.settings) {
            self.settings.save();
        }
        if let Some(float) = &self.float {
            // Often enough to tell a second Command-C from typing.
            let step = if float.source.is_none() { 30 } else { 55 };
            ctx.request_repaint_after(Duration::from_millis(step));
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        if self.menu_window_hidden || self.quitting {
            // This command is applied after any first-frame show by eframe.
            if self.menu_window_hidden {
                ui.ctx().send_viewport_cmd(ViewportCommand::Visible(false));
                ui.ctx().request_repaint_after(Duration::from_millis(2000));
            }
            return;
        }
        let ctx = ui.ctx().clone();
        let dark = ctx.theme() == egui::Theme::Dark;
        let glass = self.glass.as_mut().is_some_and(|g| g.update(dark));
        theme::set_glass(&ctx, glass);
        if dark != self.styled_dark {
            configure_style(&ctx);
            self.styled_dark = dark;
        }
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
        // The editor only exists on the home page; elsewhere the request has to wait.
        if self.page == Page::Home {
            self.arm_pending_cursor(&ctx);
        }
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
            self.go(Page::Settings(self.last_section));
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            match self.page {
                Page::Home => {
                    self.spelling = None;
                    self.toast = None;
                    self.dismissed = true;
                }
                // Innermost first: a drag, an open colour draft, a focused control, the page.
                Page::Settings(section) => {
                    let handled = self.prefs.cancel_reorder()
                        || section == Section::Appearance && self.prefs.cancel_spectrum()
                        || self.editing_setting
                        || section == Section::Ai && self.prefs.ai.cancel();
                    if !handled {
                        self.go(Page::Home);
                    }
                }
            }
        }
        let pal = theme::main_palette(&ctx);
        let focused = ctx.input(|i| i.focused);
        if self.screenshot.is_none()
            && self.selection_watch.is_none()
            && (self.permission_check.is_none()
                || focused && !self.window_focused
                || self.page == Page::Settings(Section::Trigger)
                    && self
                        .permission_check
                        .is_some_and(|t| t.elapsed() > Duration::from_secs(2)))
        {
            self.selection_authorized = selectionwatch::authorized();
            self.permission_check = Some(Instant::now());
        }
        self.window_focused = focused;
        let previous_mode = self.settings.menu_bar_only;
        ui.painter()
            .rect_filled(ctx.viewport_rect(), 0.0, pal.glass_window);
        ui.painter().add(theme::ambient(ctx.viewport_rect(), &pal));
        ui.add_space(TITLE_BAR);
        ui.spacing_mut().item_spacing.y = 0.0;
        let content = ui.available_rect_before_wrap();
        let instant = mac::reduce_motion() || self.screenshot.is_some();
        let shown = fade_in(&mut self.page_since, now, instant);
        let nav_shown = fade_in(&mut self.nav_since, now, instant);
        // A page comes in from the side its tab is on, over a few points only.
        let side = if self.page_from_right { 14.0 } else { -14.0 };
        let travel = egui::vec2(side * (1.0 - shown), 0.0);
        if shown.min(nav_shown) < 1.0 {
            ctx.request_repaint();
        }
        let response = match self.page {
            Page::Home => {
                let page = Rect::from_min_max(
                    content.min + egui::vec2(20.0, 4.0),
                    content.max - egui::vec2(20.0, 16.0),
                )
                .translate(travel);
                let mut home = ui.new_child(UiBuilder::new().id_salt("home").max_rect(page));
                home.spacing_mut().item_spacing.y = 0.0;
                home.multiply_opacity(shown);
                // Everything fits at every window size; only a zoomed-in interface scrolls.
                egui::ScrollArea::vertical()
                    .id_salt("home-overflow")
                    .auto_shrink([false, false])
                    .show(&mut home, |ui| {
                        ui.set_width(ui.available_width());
                        // The last row's shade falls into the page margin.
                        ui.set_clip_rect(ui.clip_rect().expand(8.0));
                        self.draw_document(ui, &pal, page.height());
                    });
                prefs::InlineResponse::default()
            }
            Page::Settings(section) => {
                let strip = Rect::from_min_size(content.min, egui::vec2(content.width(), 36.0));
                let mut nav = ui.new_child(UiBuilder::new().id_salt("strip").max_rect(strip));
                nav.multiply_opacity(nav_shown);
                self.draw_nav(&mut nav, &pal, strip, section);
                let below = Rect::from_min_max(strip.left_bottom(), content.max).translate(travel);
                let mut body = ui.new_child(
                    UiBuilder::new()
                        .id_salt(("settings", section as u8))
                        .max_rect(below),
                );
                body.multiply_opacity(shown);
                let response = self
                    .prefs
                    .page_scroll(&body, section)
                    .show(&mut body, |ui| {
                        egui::Frame::new()
                            .inner_margin(Margin::symmetric(20, 10))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                prefs::page(
                                    ui,
                                    section,
                                    &mut self.prefs,
                                    &mut self.settings,
                                    &self.extensions,
                                    self.selection_authorized,
                                    self.status_item.is_some(),
                                    self.selection.is_some(),
                                    &pal,
                                )
                            })
                            .inner
                    })
                    .inner;
                self.editing_setting = ctx.memory(|m| m.focused().is_some());
                response
            }
        };
        if self.screenshot.is_none() {
            if response.changed {
                let requested = self.settings.menu_bar_only;
                if requested != previous_mode {
                    self.settings.menu_bar_only = previous_mode;
                    self.apply_display_mode(&ctx, requested);
                }
                self.sync_hotkey(&ctx);
                self.settings.save();
            }
            if let Some(key) = response.run {
                self.perform_action(&ctx, key);
            }
            if response.refresh_extensions {
                self.refresh_extensions();
                self.toast = Some(Toast {
                    text: format!("已刷新，共发现 {} 个扩展", self.extensions.len()),
                    at: now,
                    ok: true,
                });
            }
            if response.request_access {
                self.access.ask(&ctx);
            }
            if response.open_extensions_dir {
                if let Err(err) = extensions::open_install_dir() {
                    self.toast = Some(Toast {
                        text: err,
                        at: now,
                        ok: false,
                    });
                }
            }
            if response.add_extension {
                let status = self.action_status.clone();
                let wake = ctx.clone();
                std::thread::spawn(move || {
                    let result = extensions::pick_and_install();
                    if let Ok(mut slot) = status.lock() {
                        *slot = Some(result);
                    }
                    wake.request_repaint_of(egui::ViewportId::ROOT);
                });
            }
        }
        self.draw_toast(&ctx, &pal);

        self.maybe_screenshot(&ctx);

        // Watchers, animation deadlines and native input drive subsequent frames.
    }
}

fn pointer_pos(pointer: PointerInfo) -> Pos2 {
    Pos2::new(pointer.x as f32, pointer.y as f32)
}

fn max_width(screen: Option<Rect>) -> f32 {
    screen.map_or(960.0, |screen| (screen.width() - 12.0).max(20.0))
}

/// How far a swollen icon leaves the glass; as in bar_lens.m.
fn rise(height: f32) -> f32 {
    (height * 0.25).round()
}

/// Where the second row of a bar goes: over its item and on the side away from the text,
/// with room for a preview, or on the other side at the edge of the screen.
fn second_row_pos(
    bar: Rect,
    center: f32,
    size: Vec2,
    screen: Option<Rect>,
    below: bool,
) -> (Pos2, bool) {
    const PREVIEW: f32 = 74.0;
    let gap = rise(bar.height()) + 5.0;
    let top = |below: bool| {
        if below {
            bar.bottom() + gap
        } else {
            bar.top() - gap - size.y
        }
    };
    let left = center - size.x / 2.0;
    let Some(screen) = screen.map(|screen| screen.shrink(6.0)) else {
        return (Pos2::new(left, top(below)), below);
    };
    let fits = |below: bool| {
        if below {
            top(true) + size.y + PREVIEW <= screen.bottom()
        } else {
            top(false) - PREVIEW >= screen.top()
        }
    };
    let below = if fits(below) || !fits(!below) {
        below
    } else {
        !below
    };
    let right = (screen.right() - size.x).max(screen.left());
    (
        Pos2::new(left.clamp(screen.left(), right), top(below)),
        below,
    )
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

fn can_replace(source: Source) -> bool {
    source.replaceable || source.editable
}

fn same_selection(a: Option<&Selection>, b: Option<&Selection>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.start == b.start && a.end == b.end && a.text == b.text,
        (None, None) => true,
        _ => false,
    }
}

fn configure_style(ctx: &Context) {
    let pal = theme::palette(ctx);
    let selected_text = if matches!(ctx.theme(), egui::Theme::Dark) {
        Color32::WHITE
    } else {
        pal.text
    };
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = Vec2::new(8.0, 7.0);
        style.visuals.selection.bg_fill = pal.accent.gamma_multiply(0.30);
        // Stock text fields (percent and Hex) sit on the same surface as the
        // bespoke colour roles; egui's near-black default read as a hole.
        style.visuals.extreme_bg_color = pal.field_bg;
        // Tooltips float above the glass on the solid tone of the same ramp.
        style.visuals.window_fill = pal.window_bg;
        style.visuals.window_stroke = Stroke::new(0.75, pal.control_stroke);
        style.visuals.selection.stroke = Stroke::new(1.0, selected_text);
        // One control radius and one neutral ramp for every stock egui
        // control; bespoke widgets paint with the same numbers.
        style.visuals.widgets.noninteractive.corner_radius = CornerRadius::same(7);
        style.visuals.widgets.inactive.corner_radius = CornerRadius::same(7);
        style.visuals.widgets.hovered.corner_radius = CornerRadius::same(7);
        style.visuals.widgets.active.corner_radius = CornerRadius::same(7);
        style.visuals.widgets.inactive.bg_fill = pal.control_bg;
        style.visuals.widgets.inactive.weak_bg_fill = pal.control_bg;
        style.visuals.widgets.inactive.bg_stroke = Stroke::new(0.5, pal.control_stroke);
        style.visuals.widgets.hovered.bg_fill = theme::mix(pal.control_bg, pal.text, 0.06);
        style.visuals.widgets.hovered.weak_bg_fill = theme::mix(pal.control_bg, pal.text, 0.06);
        style.visuals.widgets.hovered.bg_stroke = Stroke::new(0.5, pal.control_stroke);
        style.visuals.widgets.active.bg_fill = theme::mix(pal.control_bg, pal.text, 0.10);
        style.visuals.widgets.active.weak_bg_fill = theme::mix(pal.control_bg, pal.text, 0.10);
        style.visuals.widgets.active.bg_stroke = Stroke::new(0.5, pal.control_stroke);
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
    use super::{float_window_pos, ActionId};
    use crate::model::applies;
    use egui::{pos2, vec2, Pos2, Rect};

    fn wide_bar(now: std::time::Instant, source: Option<super::Source>) -> super::FloatBar {
        let screen = Some(Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0)));
        let anchor = pos2(500.0, 400.0);
        let mut float = super::FloatBar::new("text".into(), 1, source, anchor, screen, now);
        float.bounds = Rect::from_min_size(pos2(300.0, 350.0), vec2(400.0, 32.0));
        float.starting_pointer = None;
        float.choices = vec![None];
        float
    }

    #[test]
    fn a_second_row_opens_over_its_item_and_away_from_the_text() {
        use super::second_row_pos;
        let float = wide_bar(std::time::Instant::now(), None);
        let size = vec2(180.0, 32.0);
        let place = |center, below| {
            let (pos, side) = second_row_pos(float.bounds, center, size, float.screen, below);
            (Rect::from_min_size(pos, size), side)
        };
        // Clear of the bar and of an icon that has swollen past its edge.
        let (row, below) = place(690.0, false);
        assert!(!below && row.bottom() <= float.bounds.top() - super::rise(32.0));
        assert_eq!(row.center().x, 690.0);
        let (row, below) = place(310.0, true);
        assert!(below && row.top() >= float.bounds.bottom() + super::rise(32.0));
        // At the edges it stays on screen, and keeps room for a preview.
        assert_eq!(place(20.0, false).0.left(), 6.0);
        assert_eq!(place(1430.0, false).0.right(), 1434.0);
        let high = Rect::from_min_size(pos2(300.0, 40.0), vec2(400.0, 32.0));
        let (pos, below) = second_row_pos(high, 500.0, size, float.screen, false);
        assert!(below && pos.y > high.bottom());
    }

    #[test]
    fn the_way_to_a_second_row_belongs_to_the_bar() {
        let float = wide_bar(std::time::Instant::now(), None);
        let row = Some(Rect::from_min_size(pos2(600.0, 230.0), vec2(300.0, 100.0)));
        // Between the two rows a click is a click elsewhere, but the pointer may pass.
        let between = pos2(700.0, 335.0);
        assert!(!float.takes_click(between, row) && float.keeps(between, row));
        assert!(float.takes_click(pos2(850.0, 240.0), row));
        assert!(!float.takes_click(pos2(850.0, 240.0), None));
        assert!(!float.keeps(pos2(850.0, 240.0), None));
        // The part of a swollen icon outside the glass counts, on that side only.
        assert!(float.takes_click(pos2(400.0, 343.0), None));
        assert!(!float.takes_click(pos2(400.0, 389.0), None));
    }

    #[test]
    fn the_bar_holds_only_what_suits_the_selection() {
        let shown = |text: &str, editable: bool| -> Vec<ActionId> {
            ActionId::ALL
                .into_iter()
                .filter(|action| applies(*action, text, editable))
                .collect()
        };
        use ActionId::*;
        assert_eq!(
            shown("周末看海", false),
            [Search, Copy, Lookup, Spelling, Text, Ai]
        );
        assert_eq!(
            shown("周末看海", true),
            [Search, Cut, Copy, Paste, Lookup, Spelling, Text, Ai]
        );
        assert!(shown("https://example.com/a", false).contains(&OpenLink));
        assert!(!shown("https://example.com/a", false).contains(&Mail));
        assert!(shown("me@example.com", false).contains(&Mail));
        assert!(!shown("me@example.com", false).contains(&OpenLink));
        assert!(shown("~/Desktop/a.txt", false).contains(&RevealFile));
    }

    #[test]
    fn the_keys_of_the_copy_itself_do_not_close_the_bar() {
        use std::time::Duration;
        let now = std::time::Instant::now();
        let float = wide_bar(now, None);
        let later = now + Duration::from_secs(2);
        assert!(float.still_copying(false, now + Duration::from_millis(100)));
        assert!(float.still_copying(true, later));
        assert!(!float.still_copying(false, later));
    }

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
                ai: None,
                path: Default::default(),
                select_text: false,
                sample: super::Sample::Words,
                spectrum: false,
                section: None,
            }),
            None,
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
        app.restore_demo(&ctx);
        run(&mut app, None, Modifiers::NONE);
        assert_eq!(
            app.selection.as_ref().unwrap().text,
            super::SAMPLE_SELECTION
        );
        assert!(ctx.memory(|mem| mem.has_focus(doc_id())));
        assert_eq!(app.bar_items.len(), 9);
        let link = app
            .bar_keys
            .iter()
            .position(|key| *key == super::ActionKey::Builtin(ActionId::OpenLink))
            .unwrap();
        assert!(!app.bar_items[link].enabled);
        let (_, url_items) = app.build_demo_actions("https://example.com");
        assert!(url_items[link].enabled && url_items[0].enabled);
        let (external_keys, external_items) = app.build_bar(super::SAMPLE_SELECTION, false);
        let open_link = super::ActionKey::Builtin(ActionId::OpenLink);
        assert!(!external_keys.contains(&open_link));
        assert!(external_items.iter().all(|item| item.enabled));
        let (external_keys, _) = app.build_bar("https://example.com", false);
        assert!(external_keys.contains(&open_link));
        // The customization list belongs to the cross-app popup, not this grid.
        let copy = super::ActionKey::Builtin(ActionId::Copy);
        let home_order = app.bar_keys.clone();
        let before = app.settings.ordered_actions();
        let copy_index = before
            .iter()
            .position(|(id, _)| *id == ActionId::Copy)
            .unwrap();
        app.settings.move_action(copy_index, -(copy_index as isize));
        assert_eq!(
            app.build_bar(super::SAMPLE_SELECTION, false).0.first(),
            Some(&copy)
        );
        assert_eq!(
            app.build_demo_actions(super::SAMPLE_SELECTION).0,
            home_order
        );
        run(&mut app, Some(Key::Tab), Modifiers::NONE);
        assert!(!ctx.memory(|mem| mem.has_focus(doc_id())));
        assert_eq!(
            app.selection.as_ref().unwrap().text,
            super::SAMPLE_SELECTION
        );
        run(&mut app, Some(Key::Escape), Modifiers::NONE);
        assert!(app.dismissed);
        run(&mut app, Some(Key::Comma), Modifiers::COMMAND);
        assert_eq!(app.page, super::Page::Settings(super::Section::Actions));
        run(&mut app, None, Modifiers::NONE);
        run(&mut app, Some(Key::Escape), Modifiers::NONE);
        assert_eq!(app.page, super::Page::Home);
        assert_eq!(
            app.selection.as_ref().unwrap().text,
            super::SAMPLE_SELECTION
        );
        assert_eq!(
            app.build_demo_actions("")
                .1
                .iter()
                .filter(|i| i.enabled)
                .count(),
            0
        );
    }

    #[test]
    fn sample_switches_preserve_real_unicode_drafts_and_only_reset_one_example() {
        use super::{ActionKey, Kind, PopBarApp, Sample, Screenshot, Settings};
        use eframe::App as _;
        use egui::{Context, RawInput};
        let ctx = Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = PopBarApp::new(
            &cc,
            Settings::fresh(),
            Some(Screenshot {
                ai: None,
                path: Default::default(),
                select_text: false,
                sample: Sample::Words,
                spectrum: false,
                section: None,
            }),
            None,
        );
        app.screenshot = None;
        let mut frame = eframe::Frame::_new_kittest();
        let mut paint = |app: &mut PopBarApp| {
            ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480.0, 310.0))),
                    ..Default::default()
                },
                |ui| app.ui(ui, &mut frame),
            )
            .textures_delta
            .clear();
        };
        app.document = String::from("甲🪷第三页");
        app.pending_restore = Some((2, 4));
        paint(&mut app);
        assert_eq!(app.selection.as_ref().unwrap().text, "第三");
        let order = app.bar_keys.clone();
        for (sample, kind, command) in [
            (Sample::Link, Kind::Link, ActionId::OpenLink),
            (Sample::Email, Kind::Email, ActionId::Mail),
        ] {
            app.switch_sample(&ctx, sample);
            paint(&mut app);
            assert_eq!(app.bar_keys, order);
            assert_eq!(Kind::of(&app.selection.as_ref().unwrap().text), kind);
            assert!(
                app.bar_items[app
                    .bar_keys
                    .iter()
                    .position(|k| *k == ActionKey::Builtin(command))
                    .unwrap()]
                .enabled
            );
        }
        app.document.push('!');
        app.restore_demo(&ctx);
        paint(&mut app);
        assert_eq!(app.document, Sample::Email.content().0);
        app.switch_sample(&ctx, Sample::Words);
        paint(&mut app);
        assert_eq!(app.document, "甲🪷第三页");
        assert_eq!(app.selection.unwrap().text, "第三");
        assert_eq!(app.copied_until, 0.0);
    }

    #[test]
    fn clicking_sample_selectors_restores_the_range_on_release_and_after_idle() {
        use super::{ActionKey, PopBarApp, Sample, Screenshot, Settings};
        use eframe::App as _;
        use egui::{Context, Event, Id, Modifiers, PointerButton, RawInput};

        let ctx = Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = PopBarApp::new(
            &cc,
            Settings::fresh(),
            Some(Screenshot {
                ai: None,
                path: Default::default(),
                select_text: false,
                sample: Sample::Words,
                spectrum: false,
                section: None,
            }),
            None,
        );
        app.screenshot = None;
        app.restore_demo(&ctx);
        let mut frame = eframe::Frame::_new_kittest();
        let mut tick = 0;
        let mut paint = |app: &mut PopBarApp, events: Vec<Event>| {
            tick += 1;
            ctx.run_ui(
                RawInput {
                    time: Some(f64::from(tick) / 60.0),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(520.0, 332.0))),
                    events,
                    ..Default::default()
                },
                |ui| app.ui(ui, &mut frame),
            )
            .textures_delta
            .clear();
        };
        for _ in 0..4 {
            paint(&mut app, vec![]);
        }
        assert_eq!(app.selection.as_ref().unwrap().text, "书店");
        for (sample, action) in [
            (Sample::Link, ActionId::OpenLink),
            (Sample::Email, ActionId::Mail),
            (Sample::Words, ActionId::Copy),
        ] {
            let target = ctx
                .read_response(Id::unique(("lens-sample", sample.index())))
                .unwrap()
                .interact_rect
                .center();
            let button = |pressed| Event::PointerButton {
                pos: target,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            paint(&mut app, vec![Event::PointerMoved(target)]);
            paint(&mut app, vec![button(true)]);
            paint(&mut app, vec![]);
            paint(&mut app, vec![button(false)]);
            assert_eq!(app.sample, sample, "the actual selector must have been hit");
            for _ in 0..3 {
                assert_eq!(
                    app.selection.as_ref().map(|s| s.text.as_str()),
                    Some(sample.content().1),
                    "selection on release or a following frame: {sample:?}"
                );
                let i = app
                    .bar_keys
                    .iter()
                    .position(|k| *k == ActionKey::Builtin(action))
                    .unwrap();
                assert!(app.bar_items[i].enabled, "contextual action: {sample:?}");
                paint(&mut app, vec![]);
            }
        }
    }

    #[test]
    fn gear_tabs_and_back_show_exactly_one_page_at_the_minimum_size() {
        use super::{Page, PopBarApp, Screenshot, Section, Settings, TITLE_BAR};
        use eframe::App as _;
        use egui::{Context, Event, Modifiers, PointerButton, RawInput, Shape};
        let ctx = Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = PopBarApp::new(
            &cc,
            Settings::fresh(),
            Some(Screenshot {
                ai: None,
                path: Default::default(),
                select_text: false,
                sample: super::Sample::Words,
                spectrum: false,
                section: None,
            }),
            None,
        );
        app.screenshot_requested = true;
        let window = std::cell::Cell::new(Rect::from_min_size(
            Pos2::ZERO,
            vec2(480.0, 310.0 + TITLE_BAR),
        ));
        let mut frame = eframe::Frame::_new_kittest();
        let mut n = 0;
        // Every text on screen, with whether it is completely visible.
        let mut paint = |app: &mut PopBarApp, events: Vec<Event>| {
            n += 1;
            let mut output = ctx.run_ui(
                RawInput {
                    time: Some(f64::from(n) / 60.0),
                    screen_rect: Some(window.get()),
                    events,
                    ..Default::default()
                },
                |ui| app.ui(ui, &mut frame),
            );
            output.textures_delta.clear();
            output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Text(t) => {
                        let rect = t.galley.rect.translate(t.pos.to_vec2());
                        let whole =
                            s.clip_rect.contains_rect(rect) && window.get().contains_rect(rect);
                        Some((t.galley.text().to_owned(), rect, whole))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let click = |pos| {
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            vec![Event::PointerMoved(pos), button(true), button(false)]
        };
        let icon = |name| {
            ctx.read_response(egui::Id::unique(("lens-icon", name)))
                .unwrap()
                .rect
                .center()
        };
        let find = |texts: &[(String, Rect, bool)], name: &str| {
            texts.iter().find(|t| t.0 == name).map(|t| (t.1, t.2))
        };
        paint(&mut app, vec![]);
        let home = paint(&mut app, vec![]);
        let whole = |texts: &[(String, Rect, bool)], names: &[&str]| {
            for name in names {
                assert!(find(texts, name).unwrap().1, "{name} is cut off");
            }
        };
        let every = ActionId::ALL.map(ActionId::title);
        // The text tools and AI live on the bar; home keeps its nine.
        let commands = &every[..9];
        assert!(find(&home, "文本").is_none() && find(&home, "AI").is_none());
        whole(&home, &["划词试验台"]);
        whole(&home, commands);
        // Spelling suggestions take their own row and still leave all nine in view.
        app.spelling = Some(super::DemoSpelling {
            selection: super::Selection {
                start: 0,
                end: 2,
                text: "周末".into(),
            },
            guesses: vec![super::mac::Guess {
                word: "建议".into(),
                replacement: "建议".into(),
            }],
        });
        paint(&mut app, vec![]);
        let home = paint(&mut app, vec![]);
        whole(&home, &["建议"]);
        whole(&home, commands);
        app.spelling = None;
        assert!(find(&home, "触发与权限").is_none(), "home has no settings");

        paint(&mut app, click(icon("设置")));
        assert_eq!(app.page, Page::Settings(Section::Actions));
        for (tab, section, content) in [
            ("扩展", Section::Extensions, "添加扩展…"),
            ("AI", Section::Ai, "添加接口"),
            ("触发与权限", Section::Trigger, "跨 App 选中即弹出"),
            ("外观", Section::Appearance, "配色模式"),
            ("软件", Section::Software, "恢复默认设置"),
            ("操作", Section::Actions, "搜索"),
        ] {
            let texts = paint(&mut app, vec![]);
            let at = find(&texts, tab).unwrap().0.center();
            paint(&mut app, click(at));
            assert_eq!(app.page, Page::Settings(section));
            paint(&mut app, vec![]);
            let texts = paint(&mut app, vec![]);
            assert!(find(&texts, content).unwrap().1, "{tab}: {content}");
            assert!(find(&texts, "划词试验台").is_none());
        }
        paint(&mut app, click(icon("返回首页")));
        assert_eq!(app.page, Page::Home);
        assert!(find(&paint(&mut app, vec![]), "划词试验台").is_some());

        // At the size it first opens in, the long pages need no scrolling, and every
        // title starts on the same line as its caption.
        window.set(Rect::from_min_size(Pos2::ZERO, super::DEFAULT_SIZE.into()));
        app.go(Page::Settings(Section::Actions));
        paint(&mut app, vec![]);
        let page = paint(&mut app, vec![]);
        whole(&page, commands);
        // The two newest are one short scroll away.
        assert!(every[9..].iter().all(|name| find(&page, name).is_some()));
        app.go(Page::Settings(Section::Trigger));
        paint(&mut app, vec![]);
        let page = paint(&mut app, vec![]);
        whole(&page, &["辅助功能权限", "默认搜索引擎", "DuckDuckGo"]);
        let left = |name| find(&page, name).unwrap().0.left();
        for name in ["跨 App 选中即弹出", "无需辅助功能权限", "默认搜索引擎"] {
            assert!((left(name) - left("辅助功能权限")).abs() < 0.6, "{name}");
        }

        // At 150% zoom the strip is 320 pt wide; the back arrow must still be its own target.
        window.set(Rect::from_min_size(Pos2::ZERO, vec2(320.0, 226.0)));
        app.go(Page::Settings(Section::Trigger));
        paint(&mut app, vec![]);
        let strip = paint(&mut app, vec![]);
        assert!(find(&strip, "软件").unwrap().1, "the last tab is cut off");
        paint(&mut app, click(icon("返回首页")));
        assert_eq!(app.page, Page::Home);

        // Zoomed in, the last row starts below the edge and scrolling reaches it.
        window.set(Rect::from_min_size(Pos2::ZERO, vec2(480.0, 240.0)));
        paint(&mut app, vec![]);
        assert!(find(&paint(&mut app, vec![]), "拼写").is_none_or(|t| !t.1));
        for _ in 0..30 {
            let over = Event::PointerMoved(Pos2::new(240.0, 200.0));
            let wheel = Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -40.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Trackpad,
                modifiers: Modifiers::NONE,
            };
            paint(&mut app, vec![over, wheel]);
        }
        assert!(find(&paint(&mut app, vec![]), "拼写").unwrap().1);
    }

    #[test]
    fn opening_on_settings_first_keeps_the_default_selection_for_home() {
        use super::{Page, PopBarApp, Screenshot, Section, Settings};
        use eframe::App as _;
        use egui::{Context, RawInput};
        let ctx = Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = PopBarApp::new(
            &cc,
            Settings::fresh(),
            Some(Screenshot {
                ai: None,
                path: Default::default(),
                select_text: false,
                sample: super::Sample::Words,
                spectrum: false,
                section: Some(Section::Trigger),
            }),
            None,
        );
        app.screenshot = None;
        app.restore_demo(&ctx);
        let mut frame = eframe::Frame::_new_kittest();
        let mut paint = |app: &mut PopBarApp| {
            for _ in 0..4 {
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(560.0, 460.0))),
                    ..Default::default()
                };
                ctx.run_ui(input, |ui| app.ui(ui, &mut frame))
                    .textures_delta
                    .clear();
            }
        };
        paint(&mut app);
        app.go(Page::Home);
        paint(&mut app);
        assert_eq!(app.selection.as_ref().unwrap().text, "书店");
    }

    #[test]
    fn a_new_page_fades_in_once_and_never_under_reduced_motion() {
        let mut since = None;
        assert_eq!(super::fade_in(&mut since, 5.0, false), 0.0);
        let mid = super::fade_in(&mut since, 5.05, false);
        assert!(mid > 0.0 && mid < 1.0);
        assert_eq!(super::fade_in(&mut since, 5.2, false), 1.0);
        assert_eq!(super::fade_in(&mut None, 5.0, true), 1.0);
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
