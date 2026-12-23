use crate::bar::{BarColors, BarItem, RowLayout};
use crate::model::{Glow, PopupConfig};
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
    detail: *const c_char,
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
    magnify: u32,
    second_row: u32,
    glow: [u32; 6],
    glow_count: u32,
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
    fn pb_panel_take_settled(handle: *mut c_void) -> i32;
    fn pb_panel_hold(handle: *mut c_void, index: i32);
    fn pb_panel_frame(handle: *mut c_void, frame: *mut f64) -> u32;
    fn pb_lens_weight(slots: f64) -> f64;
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

/// One item of a bar as AppKit gets it. `state` is 0 for unavailable, 1 for a button and 2
/// for words that are not a button.
struct Cell {
    title: CString,
    symbol: &'static CStr,
    width: f32,
    state: u32,
    detail: CString,
}

impl Cell {
    fn words(title: &str, state: u32, font_size: f32) -> Self {
        let title = cstring(title);
        let width = (label_width(&title, font_size) + 28.0).clamp(48.0, 540.0);
        Self {
            title,
            symbol: c"",
            width,
            state,
            detail: CString::default(),
        }
    }
}

/// An item of a second row.
#[derive(Debug, PartialEq, Eq)]
pub struct Word {
    pub title: String,
    /// Plain words, such as a count, are not a button.
    pub button: bool,
    /// What choosing it would give, shown while the pointer is on it.
    pub detail: String,
}

impl Word {
    pub fn button(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            button: true,
            detail: String::new(),
        }
    }
}

/// How a bar looks, apart from what is in it.
#[derive(Clone, Copy)]
pub struct Look {
    pub cfg: PopupConfig,
    pub colors: BarColors,
    pub labels: bool,
    pub magnify: bool,
    pub glow: Glow,
    /// The bar sits below the text and grows downwards.
    pub below: bool,
}

pub struct PanelContent {
    cells: Vec<Cell>,
    style: Style,
    pub size: Vec2,
}

impl PanelContent {
    pub fn actions(items: &[BarItem], look: &Look, max_width: f32) -> Self {
        let titles: Vec<_> = items.iter().map(|item| cstring(&item.title)).collect();
        let layout = RowLayout::new(&look.cfg, items.len(), look.labels, max_width, |i| {
            label_width(&titles[i], look.cfg.font_size)
        });
        let mut style = style(look);
        style.show_labels = u32::from(layout.labels);
        style.magnify = u32::from(look.magnify);
        for (slot, [r, g, b]) in style.glow.iter_mut().zip(look.glow.colors()) {
            *slot = u32::from_be_bytes([*r, *g, *b, 255]);
            style.glow_count += 1;
        }
        let cells = items
            .iter()
            .zip(titles)
            .zip(layout.widths)
            .map(|((item, title), width)| Cell {
                title,
                symbol: item.glyph.symbol(),
                width,
                state: u32::from(item.enabled),
                detail: CString::default(),
            })
            .collect();
        Self {
            cells,
            style,
            size: layout.size,
        }
    }

    /// Worded choices that open beside the bar.
    pub fn second_row(words: &[Word], look: &Look, max_width: f32) -> Self {
        const PREVIEW_WIDTH: f32 = 250.0;
        let mut style = style(look);
        style.second_row = 1;
        let mut cells: Vec<_> = words
            .iter()
            .map(|word| Cell {
                detail: CString::new(word.detail.replace('\0', "")).unwrap_or_default(),
                ..Cell::words(&word.title, 2 - u32::from(word.button), look.cfg.font_size)
            })
            .collect();
        // Two short words would leave no room to read a result.
        let width: f32 = cells.iter().map(|cell| cell.width).sum();
        if words.iter().any(|word| !word.detail.is_empty()) && width < PREVIEW_WIDTH {
            let extra = (PREVIEW_WIDTH - width) / cells.len() as f32;
            cells.iter_mut().for_each(|cell| cell.width += extra);
        }
        Self::fit(cells, style, max_width)
    }

    /// A passing message.
    pub fn notice(message: &str, look: &Look, max_width: f32) -> Self {
        let mut style = style(look);
        style.passive = 1;
        let cells = vec![Cell::words(message, 0, look.cfg.font_size)];
        Self::fit(cells, style, max_width)
    }

    /// A passing message about something done; it starts with a tick that draws itself.
    pub fn done(message: &str, look: &Look, max_width: f32) -> Self {
        let mut content = Self::notice(message, look, f32::INFINITY);
        content.cells[0].symbol = c"checkmark";
        content.cells[0].width += 14.0;
        Self::fit(content.cells, content.style, max_width)
    }

    /// Only the tick; the message is for VoiceOver.
    pub fn tick(message: &str, look: &Look) -> Self {
        let mut style = style(look);
        style.passive = 2;
        let mut cell = Cell::words(message, 0, look.cfg.font_size);
        cell.width = (look.cfg.button_height * 1.35).round();
        Self::fit(vec![cell], style, f32::INFINITY)
    }

    /// Something done that one button takes back.
    pub fn undo(message: &str, look: &Look, max_width: f32) -> Self {
        let mut done = Cell::words(message, 2, look.cfg.font_size);
        done.symbol = c"checkmark";
        done.width += 6.0;
        let cells = vec![done, Cell::words("撤销", 1, look.cfg.font_size)];
        Self::fit(cells, style(look), max_width)
    }

    /// Where the middle of each item is, from the left edge.
    pub fn centers(&self) -> Vec<f32> {
        let mut left = 0.0;
        let center = |cell: &Cell| {
            left += cell.width;
            left - cell.width / 2.0
        };
        self.cells.iter().map(center).collect()
    }

    /// Which side of the text the bar ended up on, and so which way it grows.
    pub fn set_below(&mut self, below: bool) {
        self.style.popup_under = u32::from(below);
    }

    fn fit(mut cells: Vec<Cell>, style: Style, max_width: f32) -> Self {
        let width: f32 = cells.iter().map(|cell| cell.width).sum();
        if width > max_width {
            for cell in &mut cells {
                cell.width *= max_width / width;
            }
        }
        Self {
            cells,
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
            .cells
            .iter()
            .map(|cell| Item {
                title: cell.title.as_ptr(),
                symbol: cell.symbol.as_ptr(),
                width: f64::from(cell.width),
                enabled: cell.state,
                detail: cell.detail.as_ptr(),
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

    /// The item the pointer has just come to rest on.
    pub fn take_settled(&mut self) -> Option<usize> {
        usize::try_from(unsafe { pb_panel_take_settled(self.handle.as_ptr()) }).ok()
    }

    /// Keep an item lit while its second row is open.
    pub fn hold(&mut self, index: Option<usize>) {
        let index = index.map_or(-1, |index| index as i32);
        unsafe { pb_panel_hold(self.handle.as_ptr(), index) }
    }

    /// Where the panel is now, on the same scale as the pointer.
    pub fn frame(&self) -> Option<Rect> {
        let mut frame = [0.0; 4];
        if unsafe { pb_panel_frame(self.handle.as_ptr(), frame.as_mut_ptr()) } == 0 {
            return None;
        }
        let [x, y, w, h] = frame.map(|n| n as f32);
        Some(Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h)))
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

fn style(look: &Look) -> Style {
    let Look { cfg, colors, .. } = look;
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
        show_labels: 1,
        passive: 0,
        material_mode: colors.material_mode,
        popup_under: u32::from(look.below),
        opacity: f64::from(colors.opacity),
        magnify: 0,
        second_row: 0,
        glow: [0; 6],
        glow_count: 0,
    }
}

/// How much an icon swells when the pointer is this many slots away, from 0 to 1.
pub fn lens_weight(slots: f32) -> f32 {
    unsafe { pb_lens_weight(f64::from(slots)) as f32 }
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
