use crate::bar::{BarColors, BarItem, RowLayout};
use crate::model::PopupConfig;
use core_foundation::array::{CFArray, CFArrayRef};
use core_foundation::base::TCFType;
use core_foundation::string::CFString;
use egui::{Color32, Pos2, Rect, Vec2};
use std::ffi::{c_char, c_void, CStr, CString};
use std::marker::PhantomData;
use std::ptr::NonNull;
use std::rc::Rc;

#[repr(C)]
struct Item {
    title: *const c_char,
    symbol: *const c_char,
    width: f64,
    enabled: u32,
}

#[repr(C)]
struct Style {
    height: f64,
    radius: f64,
    font_size: f64,
    icon_side: f64,
    label_gap: f64,
    padding: f64,
    background: u32,
    border: u32,
    foreground: u32,
    highlight: u32,
    highlight_text: u32,
    show_labels: u32,
    passive: u32,
    material_mode: u32,
    popup_under: u32,
    opacity: f64,
}

extern "C" {
    fn pb_track_frontmost_app();
    fn pb_foreground_pid() -> i32;
    fn pb_pid_is_word(pid: u32) -> u32;
    fn pb_prompt_accessibility();
    fn pb_clipboard_count() -> i64;
    fn pb_clipboard_has_public_text() -> u32;
    fn pb_clipboard_has_bridged_text() -> u32;
    fn pb_vm_host_active() -> u32;
    fn pb_label_width(title: *const c_char, points: f64) -> f64;
    fn pb_visible_frame(x: f64, y: f64, frame: *mut f64) -> u32;
    fn pb_copy_spelling_guesses(utf8: *const c_char) -> CFArrayRef;
    fn pb_reduce_motion() -> u32;
    fn pb_reduce_transparency() -> u32;
    fn pb_window_set_glass(view: *mut c_void, mode: u32) -> u32;
    fn pb_login_item_supported() -> u32;
    fn pb_login_item_status() -> i32;
    fn pb_login_item_set_enabled(enabled: u32, err_buf: *mut c_char, err_len: usize) -> u32;
    fn pb_open_login_items_settings();
    fn pb_activate_existing_instance() -> u32;
    fn pb_signing_is_adhoc() -> u32;
    fn pb_hotkey_set_callback(wake: extern "C" fn(*mut c_void), context: *mut c_void);
    fn pb_hotkey_register(key_code: u32, modifiers: u32) -> u32;
    fn pb_hotkey_unregister();
    fn pb_hotkey_commands(count: u32) -> u32;
    fn pb_hotkey_take_triggered() -> u32;
    fn pb_status_create(
        view: *mut c_void,
        wake: extern "C" fn(*mut c_void),
        context: *mut c_void,
    ) -> *mut c_void;
    fn pb_status_destroy(handle: *mut c_void);
    fn pb_status_set_mode(handle: *mut c_void, only: u32) -> u32;
    fn pb_status_take_command(handle: *mut c_void) -> i32;
    fn pb_status_prepare_hidden_start(handle: *mut c_void);
    fn pb_status_open_window(handle: *mut c_void);
    fn pb_restore_regular_activation();
    fn pb_panel_create() -> *mut c_void;
    fn pb_panel_set_wake(
        handle: *mut c_void,
        wake: extern "C" fn(*mut c_void),
        context: *mut c_void,
    );
    fn pb_panel_destroy(handle: *mut c_void);
    fn pb_panel_hide(handle: *mut c_void);
    fn pb_panel_dismiss(handle: *mut c_void);
    fn pb_symbol_rgba_at_size(
        symbol: *const c_char,
        rgba: *mut u8,
        pixels: usize,
        points: f64,
    ) -> u32;
    fn pb_panel_show(
        handle: *mut c_void,
        x: f64,
        y: f64,
        style: *const Style,
        items: *const Item,
        count: usize,
    );
    fn pb_panel_take_click(handle: *mut c_void) -> i32;
}

pub extern "C" fn wake_egui(context: *mut c_void) {
    if context.is_null() {
        return;
    }
    let context = unsafe { &*context.cast::<egui::Context>() };
    context.request_repaint_of(egui::ViewportId::ROOT);
}

pub fn track_foreground() {
    // AppKit observer is installed once, on the application thread.
    unsafe { pb_track_frontmost_app() }
}

pub fn foreground_pid() -> Option<u32> {
    let pid = unsafe { pb_foreground_pid() };
    (pid > 0).then_some(pid as u32)
}

pub fn is_word(pid: u32) -> bool {
    unsafe { pb_pid_is_word(pid) != 0 }
}

pub fn prompt_accessibility() {
    unsafe { pb_prompt_accessibility() }
}

pub fn open_accessibility_settings() {
    let _ = std::process::Command::new("/usr/bin/open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
        .spawn();
}

pub fn open_login_items_settings() {
    unsafe { pb_open_login_items_settings() }
}

pub fn login_item_supported() -> bool {
    unsafe { pb_login_item_supported() != 0 }
}

pub fn login_item_status() -> i32 {
    unsafe { pb_login_item_status() }
}

pub fn login_item_set_enabled(enabled: bool) -> Result<(), String> {
    let mut buf = [0u8; 256];
    let ok = unsafe {
        pb_login_item_set_enabled(u32::from(enabled), buf.as_mut_ptr().cast(), buf.len())
    };
    if ok != 0 {
        return Ok(());
    }
    let msg = CStr::from_bytes_until_nul(&buf)
        .ok()
        .and_then(|s| s.to_str().ok())
        .filter(|s| !s.is_empty())
        .unwrap_or("无法更新系统登录项");
    Err(format!("无法更新开机自启：{msg}"))
}

pub fn activate_existing_instance() -> bool {
    unsafe { pb_activate_existing_instance() != 0 }
}

pub fn signing_is_adhoc() -> bool {
    unsafe { pb_signing_is_adhoc() != 0 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hotkey {
    Summon,
    /// Position in the list of AI commands.
    Command(usize),
}

pub struct GlobalHotkey {
    _context: Box<egui::Context>,
    _main_thread: PhantomData<Rc<()>>,
}

impl GlobalHotkey {
    pub fn new(ctx: egui::Context) -> Self {
        let mut context = Box::new(ctx);
        let ptr = std::ptr::from_mut(context.as_mut()).cast();
        unsafe { pb_hotkey_set_callback(wake_egui, ptr) };
        Self {
            _context: context,
            _main_thread: PhantomData,
        }
    }

    pub fn set(&self, key_code: u32, modifiers: u32) -> bool {
        unsafe { pb_hotkey_register(key_code, modifiers) != 0 }
    }

    pub fn clear(&self) {
        unsafe { pb_hotkey_unregister() }
    }

    /// Give the first `count` AI commands ⌃⌥1 and up. Returns the positions, counted from
    /// one, whose keys another app already holds.
    pub fn set_commands(&self, count: usize) -> Vec<usize> {
        let taken = unsafe { pb_hotkey_commands(count.min(8) as u32) };
        (0..8)
            .filter(|i| taken >> i & 1 == 1)
            .map(|i| i + 1)
            .collect()
    }

    pub fn take_triggered(&self) -> Option<Hotkey> {
        match unsafe { pb_hotkey_take_triggered() } {
            0 => None,
            1 => Some(Hotkey::Summon),
            id => Some(Hotkey::Command(id as usize - 2)),
        }
    }
}

impl Drop for GlobalHotkey {
    fn drop(&mut self) {
        unsafe {
            pb_hotkey_unregister();
            pb_hotkey_commands(0);
            pb_hotkey_set_callback(wake_egui, std::ptr::null_mut());
        }
    }
}

pub fn clipboard_count() -> i64 {
    unsafe { pb_clipboard_count() }
}

pub fn clipboard_has_public_text() -> bool {
    unsafe { pb_clipboard_has_public_text() != 0 }
}

/// Text marked transient or auto-generated, as VM clipboard bridges often do.
pub fn clipboard_has_bridged_text() -> bool {
    unsafe { pb_clipboard_has_bridged_text() != 0 }
}

/// Whether a VM or remote-desktop window is frontmost.
pub fn vm_host_active() -> bool {
    unsafe { pb_vm_host_active() != 0 }
}

#[derive(Clone)]
pub struct Guess {
    pub word: String,
    pub replacement: String,
}

pub fn spelling_guesses(text: &str) -> Vec<Guess> {
    let Ok(text) = CString::new(text) else {
        return Vec::new();
    };
    let result = unsafe { pb_copy_spelling_guesses(text.as_ptr()) };
    if result.is_null() {
        return Vec::new();
    }
    // mac.m returns a retained array of NSStrings (toll-free CFStrings).
    let pairs: CFArray = unsafe { CFArray::wrap_under_create_rule(result) };
    let strings: Vec<String> = pairs
        .iter()
        .map(|value| unsafe { CFString::wrap_under_get_rule((*value).cast()) }.to_string())
        .collect();
    strings
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| Guess {
            word: pair[0].clone(),
            replacement: pair[1].clone(),
        })
        .collect()
}

pub fn work_area(at: Pos2) -> Option<Rect> {
    let mut frame = [0.0f64; 4];
    if unsafe { pb_visible_frame(f64::from(at.x), f64::from(at.y), frame.as_mut_ptr()) } == 0 {
        return None;
    }
    Some(Rect::from_min_size(
        Pos2::new(frame[0] as f32, frame[1] as f32),
        Vec2::new(frame[2] as f32, frame[3] as f32),
    ))
}

#[cfg(feature = "preview-b")]
static PREVIEW_REDUCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(feature = "preview-b")]
pub fn enable_preview_reduced_motion() {
    PREVIEW_REDUCE.store(true, std::sync::atomic::Ordering::Relaxed);
    eprintln!("PopBar Lens Preview: Reduce Motion forced for this process");
}

pub fn reduce_motion() -> bool {
    #[cfg(feature = "preview-b")]
    if PREVIEW_REDUCE.load(std::sync::atomic::Ordering::Relaxed) {
        return true;
    }
    unsafe { pb_reduce_motion() != 0 }
}

/// The blurred desktop behind the main window.
pub struct Glass {
    view: NonNull<c_void>,
    applied: Option<u32>,
    _main_thread: PhantomData<Rc<()>>,
}

impl Glass {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Option<Self> {
        use winit::raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
        let RawWindowHandle::AppKit(window) = cc.window_handle().ok()?.as_raw() else {
            return None;
        };
        Some(Self {
            view: window.ns_view,
            applied: None,
            _main_thread: PhantomData,
        })
    }

    /// Match the appearance and "Reduce transparency". Cheap when nothing changed.
    /// Returns whether a blur is showing; without one the caller paints opaque.
    pub fn update(&mut self, dark: bool) -> bool {
        let mode = if unsafe { pb_reduce_transparency() } != 0 {
            0
        } else {
            1 + u32::from(dark)
        };
        if self.applied != Some(mode) {
            // SAFETY: winit's view outlives the app that eframe drops before the window.
            if unsafe { pb_window_set_glass(self.view.as_ptr(), mode) } == 0 {
                return false;
            }
            self.applied = Some(mode);
        }
        mode != 0
    }
}

#[derive(Clone, Copy)]
pub enum StatusCommand {
    Open,
    Settings,
    ToggleMode,
    Quit,
}

pub struct StatusItem {
    handle: NonNull<c_void>,
    _context: Box<egui::Context>,
    _main_thread: PhantomData<Rc<()>>,
}

impl StatusItem {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Option<Self> {
        use winit::raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
        let RawWindowHandle::AppKit(window) = cc.window_handle().ok()?.as_raw() else {
            return None;
        };
        let mut context = Box::new(cc.egui_ctx.clone());
        let context_ptr = std::ptr::from_mut(context.as_mut()).cast();
        let handle = NonNull::new(unsafe {
            pb_status_create(window.ns_view.as_ptr(), wake_egui, context_ptr)
        })?;
        Some(Self {
            handle,
            _context: context,
            _main_thread: PhantomData,
        })
    }

    pub fn set_mode(&self, only: bool) -> bool {
        unsafe { pb_status_set_mode(self.handle.as_ptr(), u32::from(only)) != 0 }
    }

    pub fn prepare_hidden_start(&self) {
        unsafe { pb_status_prepare_hidden_start(self.handle.as_ptr()) }
    }

    pub fn open_window(&self) {
        unsafe { pb_status_open_window(self.handle.as_ptr()) }
    }

    pub fn take_command(&self) -> Option<StatusCommand> {
        match unsafe { pb_status_take_command(self.handle.as_ptr()) } {
            1 => Some(StatusCommand::Open),
            2 => Some(StatusCommand::Settings),
            3 => Some(StatusCommand::ToggleMode),
            4 => Some(StatusCommand::Quit),
            _ => None,
        }
    }
}

impl Drop for StatusItem {
    fn drop(&mut self) {
        unsafe { pb_status_destroy(self.handle.as_ptr()) }
    }
}

pub fn restore_regular_activation() {
    unsafe { pb_restore_regular_activation() }
}

pub struct Panel {
    handle: NonNull<c_void>,
    _context: Box<egui::Context>,
    _main_thread: PhantomData<Rc<()>>,
}

pub struct PanelContent {
    items: Vec<(CString, &'static std::ffi::CStr, f32, bool)>,
    style: Style,
    pub size: Vec2,
}

impl PanelContent {
    pub fn actions(
        items: &[BarItem],
        cfg: &PopupConfig,
        colors: BarColors,
        labels: bool,
        max_width: f32,
        popup_under: bool,
    ) -> Self {
        let titles: Vec<_> = items.iter().map(|item| cstring(&item.title)).collect();
        let layout = RowLayout::new(cfg, items.len(), labels, max_width, |i| {
            label_width(&titles[i], cfg.font_size)
        });
        let style = style(cfg, colors, layout.labels, false, popup_under);
        let items = items
            .iter()
            .zip(titles)
            .zip(layout.widths)
            .map(|((item, title), width)| (title, item.glyph.symbol(), width, item.enabled))
            .collect();
        Self {
            items,
            style,
            size: layout.size,
        }
    }

    pub fn words(
        words: impl Iterator<Item = (String, bool)>,
        cfg: &PopupConfig,
        colors: BarColors,
        max_width: f32,
        passive: bool,
        popup_under: bool,
    ) -> Self {
        let style = style(cfg, colors, true, passive, popup_under);
        let items = words
            .map(|(word, enabled)| {
                let title = cstring(&word);
                let width = (label_width(&title, cfg.font_size) + 28.0).clamp(48.0, 540.0);
                (title, c"", width, enabled)
            })
            .collect();
        Self::fit(items, style, max_width)
    }

    /// A passing message; a finished one starts with a tick that draws itself.
    pub fn notice(
        message: String,
        done: bool,
        cfg: &PopupConfig,
        colors: BarColors,
        max_width: f32,
        popup_under: bool,
    ) -> Self {
        let words = std::iter::once((message, false));
        let mut content = Self::words(words, cfg, colors, f32::INFINITY, true, popup_under);
        if done {
            content.items[0].1 = c"checkmark";
            content.items[0].2 += 14.0;
        }
        Self::fit(content.items, content.style, max_width)
    }

    fn fit(
        mut items: Vec<(CString, &'static std::ffi::CStr, f32, bool)>,
        style: Style,
        max_width: f32,
    ) -> Self {
        let width: f32 = items.iter().map(|item| item.2).sum();
        if width > max_width {
            for item in &mut items {
                item.2 *= max_width / width;
            }
        }
        Self {
            items,
            size: Vec2::new(width.min(max_width), style.height as f32),
            style,
        }
    }
}

impl Panel {
    pub fn new(ctx: egui::Context) -> Option<Self> {
        let handle = NonNull::new(unsafe { pb_panel_create() })?;
        let mut context = Box::new(ctx);
        let ptr = std::ptr::from_mut(context.as_mut()).cast();
        unsafe { pb_panel_set_wake(handle.as_ptr(), wake_egui, ptr) };
        Some(Self {
            handle,
            _context: context,
            _main_thread: PhantomData,
        })
    }

    pub fn show(&mut self, at: Pos2, content: &PanelContent) {
        let items: Vec<_> = content
            .items
            .iter()
            .map(|(title, symbol, width, enabled)| Item {
                title: title.as_ptr(),
                symbol: symbol.as_ptr(),
                width: f64::from(*width),
                enabled: u32::from(*enabled),
            })
            .collect();
        // The native view copies all labels and style values during this call.
        unsafe {
            pb_panel_show(
                self.handle.as_ptr(),
                f64::from(at.x),
                f64::from(at.y),
                &content.style,
                items.as_ptr(),
                items.len(),
            )
        }
    }

    pub fn hide(&mut self) {
        unsafe { pb_panel_hide(self.handle.as_ptr()) }
    }

    pub fn dismiss(&mut self) {
        unsafe { pb_panel_dismiss(self.handle.as_ptr()) }
    }

    pub fn take_click(&mut self) -> Option<usize> {
        usize::try_from(unsafe { pb_panel_take_click(self.handle.as_ptr()) }).ok()
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            pb_panel_set_wake(self.handle.as_ptr(), wake_egui, std::ptr::null_mut());
            pb_panel_destroy(self.handle.as_ptr());
        }
    }
}

fn style(
    cfg: &PopupConfig,
    colors: BarColors,
    labels: bool,
    passive: bool,
    popup_under: bool,
) -> Style {
    Style {
        height: f64::from(cfg.button_height),
        radius: f64::from(cfg.corner_radius),
        font_size: f64::from(cfg.font_size),
        icon_side: f64::from(cfg.icon_side),
        label_gap: f64::from(cfg.label_gap),
        padding: f64::from(cfg.padding),
        background: rgba(colors.fill),
        border: rgba(colors.stroke),
        foreground: rgba(colors.fg),
        highlight: rgba(colors.accent),
        highlight_text: rgba(colors.hover_fg),
        show_labels: u32::from(labels),
        passive: u32::from(passive),
        material_mode: colors.material_mode,
        popup_under: u32::from(popup_under),
        opacity: f64::from(colors.opacity),
    }
}

fn label_width(label: &CString, points: f32) -> f32 {
    unsafe { pb_label_width(label.as_ptr(), f64::from(points)) as f32 }
}

pub fn symbol_pixels(symbol: &std::ffi::CStr, side: usize, points: f32) -> Option<Vec<u8>> {
    if !(2..=128).contains(&side) || !points.is_finite() || points <= 0.0 {
        return None;
    }
    let mut pixels = vec![0; side * side * 4];
    (unsafe {
        pb_symbol_rgba_at_size(
            symbol.as_ptr(),
            pixels.as_mut_ptr(),
            side,
            f64::from(points),
        )
    } != 0)
        .then_some(pixels)
}

fn cstring(text: &str) -> CString {
    CString::new(text.replace(['\0', '\n', '\r'], " ")).unwrap_or_default()
}

pub fn rgba(color: Color32) -> u32 {
    u32::from_be_bytes(color.to_srgba_unmultiplied())
}
