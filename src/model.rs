use crate::ai::AiSettings;
use egui::Pos2;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

// ---------------------------------------------------------------------------
// Actions
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActionId {
    Search,
    OpenLink,
    Cut,
    Copy,
    Paste,
    RevealFile,
    Lookup,
    Mail,
    Spelling,
    Text,
    Ai,
}

impl ActionId {
    pub const ALL: [ActionId; 11] = [
        ActionId::Search,
        ActionId::OpenLink,
        ActionId::Cut,
        ActionId::Copy,
        ActionId::Paste,
        ActionId::RevealFile,
        ActionId::Lookup,
        ActionId::Mail,
        ActionId::Spelling,
        ActionId::Text,
        ActionId::Ai,
    ];

    pub fn title(self) -> &'static str {
        match self {
            ActionId::Search => "搜索",
            ActionId::OpenLink => "打开链接",
            ActionId::Cut => "剪切",
            ActionId::Copy => "拷贝",
            ActionId::Paste => "粘贴",
            ActionId::RevealFile => "在访达中显示",
            ActionId::Lookup => "词典",
            ActionId::Mail => "电子邮件",
            ActionId::Spelling => "拼写",
            ActionId::Text => "文本",
            ActionId::Ai => "AI",
        }
    }

    #[allow(dead_code)]
    pub fn english(self) -> &'static str {
        match self {
            ActionId::Search => "Search",
            ActionId::OpenLink => "Open Link",
            ActionId::Cut => "Cut",
            ActionId::Copy => "Copy",
            ActionId::Paste => "Paste",
            ActionId::RevealFile => "Reveal in Finder",
            ActionId::Lookup => "Dictionary",
            ActionId::Mail => "Email",
            ActionId::Spelling => "Spelling",
            ActionId::Text => "Text Tools",
            ActionId::Ai => "AI",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            ActionId::Search => "用浏览器搜索选中的文字",
            ActionId::OpenLink => "在浏览器中打开选中的链接",
            ActionId::Cut => "剪切选中文字并放入剪贴板",
            ActionId::Copy => "把选中文字拷进剪贴板",
            ActionId::Paste => "用剪贴板内容替换选中文字",
            ActionId::RevealFile => "在访达中显示选中的文件路径",
            ActionId::Lookup => "在系统词典中查询选中的词语",
            ActionId::Mail => "用邮件 App 给选中的地址写信",
            ActionId::Spelling => "用 macOS 词典检查拼写并给出修改建议",
            ActionId::Text => "合并换行、整理空格、转换大小写并统计字数，全在本机处理",
            ActionId::Ai => "用自己的接口翻译、改写、总结或解释选中的文字",
        }
    }

    pub fn shortcut(self) -> Option<&'static str> {
        match self {
            ActionId::Cut => Some("⌘X"),
            ActionId::Copy => Some("⌘C"),
            ActionId::Paste => Some("⌘V"),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ActionSetting {
    pub id: ActionId,
    pub enabled: bool,
}

/// One entry of the operation bar: a built-in action or an extension the
/// person installed (for example the Bob translation extension).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionKey {
    Builtin(ActionId),
    Extension(String),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExtensionSetting {
    pub id: String,
    pub enabled: bool,
}

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ColorMode {
    #[default]
    Auto,
    AutoInverse,
    Light,
    Dark,
    Custom,
}

impl ColorMode {
    pub fn label(self) -> &'static str {
        match self {
            ColorMode::Auto => "自动",
            ColorMode::AutoInverse => "自动（反向）",
            ColorMode::Light => "浅色",
            ColorMode::Dark => "深色",
            ColorMode::Custom => "自定义",
        }
    }
}

/// Light that runs once round the edge of a bar as it appears.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Glow {
    Off,
    #[default]
    Orange,
    Rainbow,
    Aurora,
    Neon,
    Gold,
}

impl Glow {
    pub const ALL: [Self; 6] = [
        Self::Off,
        Self::Orange,
        Self::Rainbow,
        Self::Aurora,
        Self::Neon,
        Self::Gold,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "关闭",
            Self::Orange => "晚霞",
            Self::Rainbow => "虹彩",
            Self::Aurora => "极光",
            Self::Neon => "霓虹",
            Self::Gold => "鎏金",
        }
    }

    /// From the tail to the head, at most six. They have to show on light and dark glass.
    pub fn colors(self) -> &'static [[u8; 3]] {
        match self {
            Self::Off => &[],
            Self::Orange => &[[193, 95, 60], [217, 119, 87], [255, 150, 105]],
            Self::Rainbow => &[
                [255, 77, 77],
                [255, 159, 45],
                [245, 208, 32],
                [56, 200, 110],
                [58, 134, 255],
                [165, 90, 255],
            ],
            Self::Aurora => &[[62, 110, 255], [150, 90, 255], [40, 205, 200]],
            Self::Neon => &[[255, 70, 160], [178, 77, 255], [60, 140, 255]],
            Self::Gold => &[[150, 98, 20], [205, 148, 40], [255, 196, 50]],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SearchEngine {
    #[default]
    Google,
    Bing,
    Baidu,
    DuckDuckGo,
    Custom,
}

impl SearchEngine {
    pub const ALL: [Self; 5] = [
        Self::Google,
        Self::Bing,
        Self::Baidu,
        Self::DuckDuckGo,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::Bing => "Bing",
            Self::Baidu => "百度",
            Self::DuckDuckGo => "DuckDuckGo",
            Self::Custom => "自定义",
        }
    }

    pub fn url(self, encoded_query: &str, custom_template: &str) -> String {
        match self {
            Self::Google => format!("https://www.google.com/search?q={encoded_query}"),
            Self::Bing => format!("https://www.bing.com/search?q={encoded_query}"),
            Self::Baidu => format!("https://www.baidu.com/s?wd={encoded_query}"),
            Self::DuckDuckGo => format!("https://duckduckgo.com/?q={encoded_query}"),
            Self::Custom => {
                let tpl = custom_template.trim();
                let lower = tpl.to_ascii_lowercase();
                if (lower.starts_with("https://") || lower.starts_with("http://"))
                    && tpl.contains("{q}")
                {
                    tpl.replace("{q}", encoded_query)
                } else {
                    format!("https://www.google.com/search?q={encoded_query}")
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum HotkeyPreset {
    #[default]
    OptionP,
    OptionSpace,
    CtrlOptionP,
    CmdShiftP,
}

impl HotkeyPreset {
    pub const ALL: [Self; 4] = [
        Self::OptionP,
        Self::OptionSpace,
        Self::CtrlOptionP,
        Self::CmdShiftP,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::OptionP => "⌥P",
            Self::OptionSpace => "⌥Space",
            Self::CtrlOptionP => "⌃⌥P",
            Self::CmdShiftP => "⌘⇧P",
        }
    }

    /// Returns `(virtual_key_code, modifier_mask)` matching `mac::GlobalHotkey`.
    /// Modifier mask: `1=Cmd, 2=Opt, 4=Ctrl, 8=Shift`.
    pub fn carbon_binding(self) -> (u32, u32) {
        const KV_ANSI_P: u32 = 35;
        const KV_SPACE: u32 = 49;
        match self {
            Self::OptionP => (KV_ANSI_P, 2),
            Self::OptionSpace => (KV_SPACE, 2),
            Self::CtrlOptionP => (KV_ANSI_P, 2 | 4),
            Self::CmdShiftP => (KV_ANSI_P, 1 | 8),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub auto_show: bool,
    pub popup_size: f32,
    pub color_mode: ColorMode,
    pub custom_bg: [u8; 4],
    pub custom_fg: [u8; 4],
    pub custom_accent: [u8; 4],
    pub popup_opacity: f32,
    pub popup_under: bool,
    pub show_labels: bool,
    /// Icons swell under the pointer, as in the Dock.
    pub magnify: bool,
    pub glow: Glow,
    /// Keep the status item, but hide the Dock icon and start without a window.
    pub menu_bar_only: bool,
    #[serde(deserialize_with = "known_actions")]
    pub actions: Vec<ActionSetting>,
    pub extensions: Vec<ExtensionSetting>,
    pub auto_update: bool,
    /// Show the bar for text copied in other apps (watched through the
    /// clipboard, which needs no Accessibility permission).
    pub external_clipboard: bool,
    /// Opt in to reading selected text through macOS Accessibility.
    pub external_selection: bool,
    /// Where an app reports no selection, let it copy the text and put the clipboard back.
    pub borrow_clipboard: bool,
    /// Do the same in Cage, where the copy reaches the Linux desktop inside.
    pub cage_selection: bool,
    pub search_engine: SearchEngine,
    pub custom_search_url: String,
    pub global_hotkey_enabled: bool,
    pub global_hotkey_preset: HotkeyPreset,
    pub ai: AiSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            auto_show: true,
            popup_size: 1.0 / 3.0,
            color_mode: ColorMode::Auto,
            custom_bg: [250, 249, 245, 255],
            custom_fg: [31, 30, 29, 255],
            custom_accent: [217, 119, 87, 255],
            popup_opacity: 0.97,
            popup_under: false,
            show_labels: false,
            magnify: true,
            glow: Glow::default(),
            menu_bar_only: false,
            actions: ActionId::ALL
                .iter()
                .map(|id| ActionSetting {
                    id: *id,
                    enabled: *id != ActionId::Ai,
                })
                .collect(),
            extensions: Vec::new(),
            auto_update: true,
            external_clipboard: true,
            external_selection: false,
            borrow_clipboard: true,
            cage_selection: false,
            search_engine: SearchEngine::default(),
            custom_search_url: String::new(),
            global_hotkey_enabled: false,
            global_hotkey_preset: HotkeyPreset::default(),
            ai: AiSettings::default(),
        }
    }
}

/// A newer build's commands are skipped, instead of losing every other setting with them.
fn known_actions<'de, D: serde::Deserializer<'de>>(
    source: D,
) -> Result<Vec<ActionSetting>, D::Error> {
    let all = Vec::<serde_json::Value>::deserialize(source)?;
    Ok(all
        .into_iter()
        .filter_map(|action| serde_json::from_value(action).ok())
        .collect())
}

/// Keep every field that can be read when the file as a whole cannot.
fn salvage(text: &str) -> Option<Settings> {
    let serde_json::Value::Object(fields) = serde_json::from_str(text).ok()? else {
        return None;
    };
    let mut kept = serde_json::to_value(Settings::fresh()).ok()?;
    for (name, value) in fields {
        let mut next = kept.clone();
        next[&name] = value;
        if serde_json::from_value::<Settings>(next.clone()).is_ok() {
            kept = next;
        }
    }
    serde_json::from_value(kept).ok()
}

/// 0.5 and older reset everything when they meet a command they do not know. Leave them a
/// copy from before the first upgrade.
fn keep_old_copy(path: &Path, text: &str) {
    let copy = path.with_file_name("settings-0.5.json");
    let old = serde_json::from_str::<serde_json::Value>(text).is_ok_and(|saved| {
        saved["actions"]
            .as_array()
            .is_some_and(|actions| !actions.iter().any(|action| action["id"] == "Text"))
    });
    if old && !copy.exists() {
        let _ = std::fs::write(copy, text);
    }
}

impl Settings {
    pub fn fresh() -> Self {
        if crate::PREVIEW_BUILD {
            Self {
                external_clipboard: false,
                auto_update: false,
                ..Self::default()
            }
        } else {
            Self::default()
        }
    }

    pub fn load() -> Self {
        settings_path().map_or_else(Self::fresh, |path| Self::load_from(&path))
    }

    fn load_from(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Self::fresh();
        };
        keep_old_copy(path, &text);
        let mut settings: Self = serde_json::from_str(&text)
            .ok()
            .or_else(|| salvage(&text))
            .unwrap_or_else(Self::fresh);
        settings.sanitize();
        settings
    }

    /// Queue the current settings for the background writer. The interface thread only
    /// serializes: `sync_all` waits for the disk and would stall the animation that the
    /// very same click just started. Call [`flush_settings`] before the process exits.
    pub fn save(&self) {
        if let Some(path) = settings_path() {
            self.save_to(path);
        }
    }

    fn save_to(&self, path: PathBuf) {
        let Ok(text) = serde_json::to_string_pretty(self) else {
            return;
        };
        WRITER.submit(path, text);
    }

    fn sanitize(&mut self) {
        self.popup_size = self.popup_size.clamp(0.0, 1.0);
        self.popup_opacity = self.popup_opacity.clamp(0.35, 1.0);
        // Keep every built-in action exactly once, in the saved order, then
        // append any that a newer build knows about.
        let mut seen = Vec::new();
        self.actions.retain(|a| {
            if seen.contains(&a.id) {
                false
            } else {
                seen.push(a.id);
                true
            }
        });
        for id in ActionId::ALL {
            if !seen.contains(&id) {
                self.actions.push(ActionSetting {
                    id,
                    enabled: matches!(id, ActionId::Spelling | ActionId::Text),
                });
            }
        }
        self.ai.sanitize();
        // Extensions keep their saved switch state; make sure every
        // discovered extension has an entry, and drop duplicates.
        let mut seen_extensions: Vec<String> = Vec::new();
        self.extensions.retain(|e| {
            if e.id.is_empty() || seen_extensions.contains(&e.id) {
                false
            } else {
                seen_extensions.push(e.id.clone());
                true
            }
        });
    }

    /// Save an interface and switch to it. The first one also puts the AI command in the bar.
    pub fn put_provider(&mut self, provider: crate::ai::Provider) {
        if self.ai.providers.is_empty() {
            self.set_action_enabled(ActionId::Ai, true);
        }
        self.ai.put(provider);
    }

    fn set_action_enabled(&mut self, id: ActionId, enabled: bool) {
        if let Some(action) = self.actions.iter_mut().find(|action| action.id == id) {
            action.enabled = enabled;
        }
    }

    /// Adds a saved on/off entry for each newly discovered extension.
    /// Returns true when anything was added.
    pub fn sync_extensions(&mut self, ids: &[String]) -> bool {
        let mut changed = false;
        for id in ids {
            if !self.extensions.iter().any(|e| &e.id == id) {
                self.extensions.push(ExtensionSetting {
                    id: id.clone(),
                    enabled: true,
                });
                changed = true;
            }
        }
        changed
    }

    pub fn extension_enabled(&self, id: &str) -> bool {
        self.extensions
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.enabled)
            .unwrap_or(false)
    }

    pub fn set_extension_enabled(&mut self, id: &str, enabled: bool) {
        if let Some(entry) = self.extensions.iter_mut().find(|e| e.id == id) {
            entry.enabled = enabled;
        } else {
            self.extensions.push(ExtensionSetting {
                id: id.to_owned(),
                enabled,
            });
        }
    }

    pub fn ordered_actions(&self) -> Vec<(ActionId, bool)> {
        self.actions.iter().map(|a| (a.id, a.enabled)).collect()
    }

    /// Move one complete record, keeping all other commands in their relative order.
    pub fn move_action(&mut self, from: usize, delta: isize) -> bool {
        let Some(to) = from.checked_add_signed(delta) else {
            return false;
        };
        if from >= self.actions.len() || to >= self.actions.len() || from == to {
            return false;
        }
        let action = self.actions.remove(from);
        self.actions.insert(to, action);
        true
    }

    /// `slot` is a gap in the original list (0 = before first, len = after last).
    pub fn drop_action(&mut self, id: ActionId, slot: usize) -> bool {
        let Some(from) = self.actions.iter().position(|action| action.id == id) else {
            return false;
        };
        if slot > self.actions.len() {
            return false;
        }
        let to = slot - usize::from(slot > from);
        self.move_action(from, to as isize - from as isize)
    }
}

pub fn support_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join(crate::DATA_DIR),
    )
}

fn settings_path() -> Option<PathBuf> {
    // Tests run in parallel inside the developer's own account, and swapping HOME is
    // process-wide. They get no default path at all, so none can reach real settings.
    if cfg!(test) {
        return None;
    }
    Some(support_dir()?.join("settings.json"))
}

/// Replace the settings file atomically, so a crash leaves the old or the new one.
fn write_settings(path: &Path, text: &str) -> bool {
    use std::io::Write as _;

    let Some(dir) = path.parent() else {
        return false;
    };
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let tmp = dir.join(format!("settings.json.tmp.{}", std::process::id()));
    let write_ok = std::fs::File::create(&tmp).and_then(|mut file| {
        file.write_all(text.as_bytes())?;
        let _ = file.sync_all();
        Ok(())
    });
    let saved = write_ok.is_ok() && std::fs::rename(&tmp, path).is_ok();
    if !saved {
        let _ = std::fs::remove_file(&tmp);
    }
    saved
}

/// One background thread owns the settings file. Only the newest snapshot is kept, so a
/// burst of changes costs one write and an older one can never land last.
struct Writer {
    state: Mutex<WriterState>,
    changed: Condvar,
}

struct WriterState {
    pending: Option<(PathBuf, String)>,
    /// The newest snapshot, if writing it failed; the next flush tries it again.
    unsaved: Option<(PathBuf, String)>,
    writing: bool,
    running: bool,
}

static WRITER: Writer = Writer {
    state: Mutex::new(WriterState {
        pending: None,
        unsaved: None,
        writing: false,
        running: false,
    }),
    changed: Condvar::new(),
};

impl Writer {
    fn lock(&self) -> MutexGuard<'_, WriterState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn submit(&'static self, path: PathBuf, text: String) {
        let mut state = self.lock();
        if !state.running {
            state.running = std::thread::Builder::new()
                .name("popbar-settings".into())
                .spawn(move || self.run())
                .is_ok();
        }
        if state.running {
            state.pending = Some((path, text));
            state.unsaved = None;
            self.changed.notify_all();
        } else {
            // No thread available: slow, but never lost.
            state.unsaved = (!write_settings(&path, &text)).then_some((path, text));
        }
    }

    fn run(&self) {
        let mut state = self.lock();
        loop {
            if let Some((path, text)) = state.pending.take() {
                state.writing = true;
                drop(state);
                let saved = write_settings(&path, &text);
                state = self.lock();
                state.writing = false;
                // A newer snapshot is already waiting: that one is what must be saved.
                if !saved && state.pending.is_none() {
                    state.unsaved = Some((path, text));
                }
                self.changed.notify_all();
            } else {
                state = self
                    .changed
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        }
    }

    fn flush(&self, limit: Duration) -> bool {
        let mut state = self.lock();
        if state.running && state.pending.is_none() {
            state.pending = state.unsaved.take();
            self.changed.notify_all();
        }
        let (state, _) = self
            .changed
            .wait_timeout_while(state, limit, |s| s.pending.is_some() || s.writing)
            .unwrap_or_else(PoisonError::into_inner);
        state.pending.is_none() && !state.writing && state.unsaved.is_none()
    }
}

/// Wait until every queued change is on disk, retrying one that failed. Returns whether
/// the newest settings really were written.
pub fn flush_settings() -> bool {
    WRITER.flush(Duration::from_secs(5))
}

// ---------------------------------------------------------------------------
// Popup geometry shared by the native panel and in-app preview.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct PopupConfig {
    pub button_height: f32,
    pub corner_radius: f32,
    pub pointer_distance: f32,
    pub font_size: f32,
    pub icon_side: f32,
    pub padding: f32,
    pub label_gap: f32,
}

impl PopupConfig {
    pub fn update(size: f32) -> Self {
        let (button_height, corner_radius, pointer_distance, font_size, icon_side, padding) =
            if size > 0.9 {
                (42.0, 13.0, 23.0, 16.0, 22.0, 11.0)
            } else if size > 0.6 {
                (37.0, 11.5, 19.5, 14.0, 20.0, 9.0)
            } else if size > 0.3 {
                (32.0, 10.0, 15.5, 12.5, 17.0, 7.0)
            } else {
                (26.0, 8.5, 14.0, 11.0, 14.0, 6.0)
            };
        Self {
            button_height,
            corner_radius,
            pointer_distance,
            font_size,
            icon_side,
            padding,
            label_gap: padding.min(6.0),
        }
    }

    pub fn scaled(&self, k: f32) -> Self {
        Self {
            button_height: self.button_height * k,
            corner_radius: self.corner_radius * k,
            pointer_distance: self.pointer_distance,
            font_size: self.font_size * k,
            icon_side: self.icon_side * k,
            padding: self.padding * k,
            label_gap: self.label_gap * k,
        }
    }
}

// ---------------------------------------------------------------------------
// Tiny text helpers used by the actions
// ---------------------------------------------------------------------------

/// Whether a command has something to do with this text.
pub fn applies(action: ActionId, text: &str, editable: bool) -> bool {
    let trimmed = text.trim();
    match action {
        ActionId::Search => !trimmed.is_empty(),
        ActionId::OpenLink => looks_like_url(trimmed) && !looks_like_email(trimmed),
        ActionId::Cut | ActionId::Paste => editable,
        ActionId::Copy => true,
        ActionId::RevealFile => looks_like_path(trimmed),
        ActionId::Lookup => !trimmed.is_empty() && trimmed.chars().count() <= 120,
        ActionId::Text | ActionId::Ai => !trimmed.is_empty(),
        ActionId::Mail => looks_like_email(trimmed),
        ActionId::Spelling => {
            trimmed.chars().count() <= 120
                && trimmed.chars().any(char::is_alphabetic)
                && !looks_like_url(trimmed)
                && !looks_like_email(trimmed)
                && !looks_like_path(trimmed)
        }
    }
}

pub fn looks_like_url(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() || t.chars().any(char::is_whitespace) {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("www.")
        || lower.starts_with("mailto:")
        || lower.starts_with("file://")
    {
        return true;
    }
    // A bare domain such as example.com
    let Some((_, rest)) = t.split_once('.') else {
        return false;
    };
    let tld = rest.rsplit('.').next().unwrap_or("");
    (2..=24).contains(&tld.len()) && tld.chars().all(|c| c.is_ascii_alphabetic()) && t.contains('.')
}

pub fn looks_like_email(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() || t.chars().any(char::is_whitespace) {
        return false;
    }
    let Some((local, domain)) = t.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains('@')
}

pub fn looks_like_path(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() || t.lines().count() > 1 {
        return false;
    }
    if let Some(rest) = t.strip_prefix("file://") {
        return !rest.is_empty();
    }
    let expanded = expand_tilde(t);
    expanded.starts_with('/') && expanded.len() > 1
}

pub fn expand_tilde(text: &str) -> String {
    if let Some(rest) = text.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            let mut p = PathBuf::from(home);
            p.push(rest);
            return p.to_string_lossy().into_owned();
        }
    }
    text.to_owned()
}

pub fn percent_encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char)
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn char_to_byte(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map(|(b, _)| b)
        .unwrap_or(text.len())
}

pub fn selected_text(text: &str, start: usize, end: usize) -> String {
    text.chars()
        .skip(start)
        .take(end.saturating_sub(start))
        .collect()
}

/// Rects (in screen coordinates) covering a character range of a laid-out galley.
pub fn selection_rects(
    galley: &egui::Galley,
    galley_pos: Pos2,
    start: usize,
    end: usize,
) -> Vec<egui::Rect> {
    let mut rects = Vec::new();
    if start >= end {
        return rects;
    }
    let mut row_start = 0usize;
    for placed in &galley.rows {
        let glyphs = &placed.row.glyphs;
        let row_end = row_start + glyphs.len();
        let lo = start.max(row_start);
        let hi = end.min(row_end);
        if lo < hi {
            let first = &glyphs[lo - row_start];
            let last = &glyphs[hi - row_start - 1];
            let x0 = galley_pos.x + placed.pos.x + first.pos.x;
            let x1 = galley_pos.x + placed.pos.x + last.pos.x + last.advance_width;
            let y0 = galley_pos.y + placed.pos.y;
            let y1 = y0 + placed.row.size.y;
            rects.push(egui::Rect::from_min_max(
                Pos2::new(x0, y0),
                Pos2::new(x1.max(x0 + 1.0), y1),
            ));
        } else if start <= row_end && end > row_end && placed.ends_with_newline {
            // Only the line break of this row is selected.
            let x = galley_pos.x + placed.pos.x + placed.row.size.x;
            let y0 = galley_pos.y + placed.pos.y;
            let y1 = y0 + placed.row.size.y;
            rects.push(egui::Rect::from_min_max(
                Pos2::new(x, y0),
                Pos2::new(x + 6.0, y1),
            ));
        }
        row_start = row_end + usize::from(placed.ends_with_newline);
    }
    rects
}

#[cfg(test)]
mod tests {
    use super::{ActionId, HotkeyPreset, SearchEngine, Settings};

    #[test]
    fn every_selected_range_is_visible_even_a_lone_line_break() {
        let ctx = egui::Context::default();
        ctx.run_ui(Default::default(), |_| {})
            .textures_delta
            .clear();
        let galley = ctx.fonts_mut(|f| {
            let font = egui::FontId::proportional(20.0);
            f.layout_no_wrap("ab\n\ncd".into(), font, egui::Color32::WHITE)
        });
        for start in 0..6 {
            for end in start + 1..=6 {
                let rects = super::selection_rects(&galley, egui::Pos2::ZERO, start, end);
                assert!(!rects.is_empty(), "{start}..{end}");
                assert!(rects.iter().all(|r| r.is_positive()), "{start}..{end}");
            }
        }
        assert!(super::selection_rects(&galley, egui::Pos2::ZERO, 2, 2).is_empty());
    }

    #[test]
    fn older_settings_keep_copy_mode_without_opting_in_to_accessibility() {
        let settings: Settings = serde_json::from_str(r#"{"external_clipboard":true}"#).unwrap();
        assert!(settings.external_clipboard);
        assert!(!settings.external_selection);
        assert_eq!(settings.search_engine, SearchEngine::Google);
        assert!(!settings.global_hotkey_enabled);
        assert_eq!(settings.global_hotkey_preset, HotkeyPreset::OptionP);
    }

    #[test]
    fn unknown_commands_and_values_never_reset_the_other_settings() {
        let dir = std::env::temp_dir().join(format!("popbar-upgrade-{}", crate::ai::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let copy = dir.join("settings-0.5.json");
        let old = r#"{"popup_size":0.8,"actions":[{"id":"Mail","enabled":false},
            {"id":"Teleport","enabled":true},{"id":"Search","enabled":true}]}"#;
        std::fs::write(&path, old).unwrap();

        let settings = Settings::load_from(&path);
        assert_eq!(settings.popup_size, 0.8);
        assert_eq!(settings.actions.len(), ActionId::ALL.len());
        assert_eq!(settings.actions[0].id, ActionId::Mail);
        assert!(!settings.actions[0].enabled);
        assert_eq!(settings.actions[1].id, ActionId::Search);
        let on = |id| settings.actions.iter().any(|a| a.id == id && a.enabled);
        assert!(on(ActionId::Text) && !on(ActionId::Ai));
        assert_eq!(settings.ai.commands[0].name, "翻译");
        assert_eq!(settings.ai.commands.len(), 4);
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), old);

        // The copy is from before the upgrade; later starts leave it alone.
        // Written directly: the shared writer only keeps the newest of parallel tests' saves.
        let saved = serde_json::to_string(&settings).unwrap();
        assert!(super::write_settings(&path, &saved));
        std::fs::remove_file(&copy).unwrap();
        let again = Settings::load_from(&path);
        assert!(!copy.exists());
        assert_eq!(again.actions[0].id, ActionId::Mail);

        let newer = r#"{"popup_size":0.8,"color_mode":"Sepia","show_labels":true}"#;
        std::fs::write(&path, newer).unwrap();
        let settings = Settings::load_from(&path);
        assert!(settings.show_labels && settings.magnify && settings.popup_size == 0.8);
        assert_eq!(settings.glow, super::Glow::Orange);
        assert_eq!(settings.color_mode, super::ColorMode::Auto);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_first_interface_turns_the_ai_command_on_once() {
        let mut settings = Settings::fresh();
        let on = |s: &Settings| s.actions.iter().any(|a| a.id == ActionId::Ai && a.enabled);
        assert!(!on(&settings));
        let provider = |id: &str| crate::ai::Provider {
            id: id.into(),
            ..Default::default()
        };
        settings.put_provider(provider("a"));
        assert!(on(&settings));
        settings.set_action_enabled(ActionId::Ai, false);
        settings.put_provider(provider("b"));
        assert!(!on(&settings));
        assert_eq!(settings.ai.active().unwrap().id, "b");
        settings.ai.remove("b");
        assert_eq!(settings.ai.active().unwrap().id, "a");
    }

    #[test]
    fn search_engine_urls_format_and_validate_custom_templates() {
        assert_eq!(
            SearchEngine::Google.url("hello", ""),
            "https://www.google.com/search?q=hello"
        );
        assert_eq!(
            SearchEngine::Baidu.url("popbar", ""),
            "https://www.baidu.com/s?wd=popbar"
        );
        assert_eq!(
            SearchEngine::Custom.url("rust", "https://kagi.com/search?q={q}"),
            "https://kagi.com/search?q=rust"
        );
        assert_eq!(
            SearchEngine::Custom.url("rust", "javascript:alert('{q}')"),
            "https://www.google.com/search?q=rust"
        );
        assert_eq!(
            SearchEngine::Custom.url("rust", "https://example.com/no-placeholder"),
            "https://www.google.com/search?q=rust"
        );
    }

    #[test]
    fn settings_save_atomically_and_reload_from_an_explicit_path() {
        let dir = std::env::temp_dir().join(format!(
            "popbar-settings-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let path = dir.join("settings.json");
        assert!(super::settings_path().is_none(), "tests have no real path");

        let mut settings = Settings::fresh();
        settings.search_engine = SearchEngine::DuckDuckGo;
        settings.global_hotkey_enabled = true;
        settings.global_hotkey_preset = HotkeyPreset::OptionSpace;
        settings.save_to(path.clone());
        assert!(super::flush_settings());

        // A burst must end with the newest snapshot, whatever the writer coalesced.
        for step in 0..=40 {
            settings.popup_size = step as f32 / 40.0;
            settings.save_to(path.clone());
        }
        assert!(super::flush_settings());

        let reloaded = Settings::load_from(&path);
        assert_eq!(reloaded.popup_size, 1.0);
        assert_eq!(reloaded.search_engine, SearchEngine::DuckDuckGo);
        assert!(reloaded.global_hotkey_enabled);
        assert_eq!(reloaded.global_hotkey_preset, HotkeyPreset::OptionSpace);
        assert!(!dir
            .join(format!("settings.json.tmp.{}", std::process::id()))
            .exists());

        // A write that cannot succeed is reported, then retried once the way is clear.
        let blocker = dir.join("blocked");
        std::fs::write(&blocker, "a file where a folder is needed").unwrap();
        let nested = blocker.join("settings.json");
        settings.save_to(nested.clone());
        assert!(!super::flush_settings());
        std::fs::remove_file(&blocker).unwrap();
        assert!(super::flush_settings());
        assert!(nested.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
