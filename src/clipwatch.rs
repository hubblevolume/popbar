//! The permission-free clipboard trigger and shared pointer helpers.
//! Copying text in another app can show the bar even if automatic selection
//! is off or the user hasn't granted Accessibility access.

use crate::{borrow, mac, selectionwatch};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const COMBINED_SESSION: i32 = 0;
const LEFT_DOWN: u32 = 1;
const LEFT_UP: u32 = 2;
const RIGHT_DOWN: u32 = 3;
const MOUSE_MOVED: u32 = 5;
const KEY_DOWN: u32 = 10;
const SCROLL_WHEEL: u32 = 22;

#[repr(C)]
#[derive(Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGSize {
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventCreate(source: *const std::ffi::c_void) -> *mut std::ffi::c_void;
    fn CGEventGetLocation(event: *mut std::ffi::c_void) -> CGPoint;
    fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
    fn CGEventSourceCounterForEventType(state: i32, kind: u32) -> u32;
    fn CGEventSourceSecondsSinceLastEventType(state: i32, kind: u32) -> f64;
    fn CGGetDisplaysWithPoint(
        point: CGPoint,
        max_displays: u32,
        displays: *mut u32,
        count: *mut u32,
    ) -> i32;
    fn CGDisplayBounds(display: u32) -> CGRect;
    fn CFRelease(cf: *const std::ffi::c_void);
}

/// Where the pointer is, and the frame of the display it is on
/// (x, y, width, height in global points). The frame lets the floating bar
/// stay on screen when the copy happens near an edge.
#[derive(Clone, Copy, Debug)]
pub struct PointerInfo {
    pub x: f64,
    pub y: f64,
    pub display: Option<(f64, f64, f64, f64)>,
}

/// Wait until a drag or click ends before sampling the selection. This only
/// queries current button state; it doesn't install a global event monitor.
pub fn is_selecting() -> bool {
    unsafe {
        CGEventSourceButtonState(COMBINED_SESSION, 0)
            || CGEventSourceButtonState(COMBINED_SESSION, 1)
    }
}

pub fn left_down() -> bool {
    unsafe { CGEventSourceButtonState(COMBINED_SESSION, 0) }
}

pub fn left_releases() -> u32 {
    unsafe { CGEventSourceCounterForEventType(COMBINED_SESSION, LEFT_UP) }
}

pub fn left_release_age() -> f64 {
    unsafe { CGEventSourceSecondsSinceLastEventType(COMBINED_SESSION, LEFT_UP) }
}

/// Seconds since a key or button last moved on the hardware itself.
pub fn hardware_input_age() -> f64 {
    const HARDWARE: i32 = 1;
    [LEFT_DOWN, LEFT_UP, RIGHT_DOWN, KEY_DOWN]
        .into_iter()
        .map(|kind| unsafe { CGEventSourceSecondsSinceLastEventType(HARDWARE, kind) })
        .filter(|age| age.is_finite() && *age >= 0.0)
        .fold(f64::INFINITY, f64::min)
}

pub fn mouse_presses() -> u32 {
    unsafe {
        CGEventSourceCounterForEventType(COMBINED_SESSION, LEFT_DOWN).wrapping_add(
            CGEventSourceCounterForEventType(COMBINED_SESSION, RIGHT_DOWN),
        )
    }
}

pub fn key_presses() -> u32 {
    unsafe { CGEventSourceCounterForEventType(COMBINED_SESSION, KEY_DOWN) }
}

pub fn idle_seconds() -> f64 {
    let mut min_idle = f64::INFINITY;
    for kind in [
        LEFT_DOWN,
        LEFT_UP,
        RIGHT_DOWN,
        MOUSE_MOVED,
        KEY_DOWN,
        SCROLL_WHEEL,
    ] {
        let age = unsafe { CGEventSourceSecondsSinceLastEventType(COMBINED_SESSION, kind) };
        if age.is_finite() && age >= 0.0 {
            min_idle = min_idle.min(age);
        }
    }
    if min_idle.is_finite() {
        min_idle
    } else {
        0.0
    }
}

pub fn pointer() -> Option<PointerInfo> {
    let point = unsafe {
        let event = CGEventCreate(std::ptr::null());
        if event.is_null() {
            return None;
        }
        let point = CGEventGetLocation(event);
        CFRelease(event as *const _);
        point
    };
    point_at(point.x, point.y)
}

pub fn point_at(x: f64, y: f64) -> Option<PointerInfo> {
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    let point = CGPoint { x, y };
    unsafe {
        let mut display: u32 = 0;
        let mut count: u32 = 0;
        let display =
            if CGGetDisplaysWithPoint(point, 1, &mut display, &mut count) == 0 && count > 0 {
                let bounds = CGDisplayBounds(display);
                let (x, y) = (bounds.origin.x, bounds.origin.y);
                let (w, h) = (bounds.size.width, bounds.size.height);
                if w > 0.0 && h > 0.0 && x.is_finite() && y.is_finite() {
                    Some((x, y, w, h))
                } else {
                    None
                }
            } else {
                None
            };
        Some(PointerInfo { x, y, display })
    }
}

pub struct CopyEvent {
    pub count: i64,
    pub pid: u32,
    pub text: String,
    pub anchor: PointerInfo,
    pub at: Instant,
}

pub struct Watcher {
    _stop: Sender<()>,
    latest: Arc<Mutex<Option<CopyEvent>>>,
}

impl Watcher {
    pub fn spawn(ctx: egui::Context) -> Self {
        let (stop, until_stopped) = channel();
        let latest = Arc::new(Mutex::new(None));
        let worker_latest = latest.clone();
        // Reading the generation first avoids ever fetching the initial pasteboard.
        let count = mac::clipboard_count();
        std::thread::spawn(move || watch(ctx, count, until_stopped, &worker_latest));
        Self {
            _stop: stop,
            latest,
        }
    }

    pub fn poll(&self) -> Option<CopyEvent> {
        self.latest.lock().ok()?.take()
    }
}

fn watch(
    ctx: egui::Context,
    mut last: i64,
    until_stopped: Receiver<()>,
    latest: &Mutex<Option<CopyEvent>>,
) {
    let Ok(mut clipboard) = arboard::Clipboard::new() else {
        return;
    };
    while matches!(
        until_stopped.recv_timeout(Duration::from_millis(240)),
        Err(RecvTimeoutError::Timeout)
    ) {
        let count = mac::clipboard_count();
        // While PopBar borrows the clipboard to read a selection, wait: the person may have
        // copied something in the meantime.
        if count == last || borrow::active() {
            continue;
        }
        last = count;
        if borrow::put_back(count) {
            continue;
        }
        // VM and remote-desktop windows need the manual copy trigger: their
        // guest text is not in the host Accessibility tree, and their
        // clipboard bridges may mark synced text transient or enable Secure
        // Event Input while the guest has the keyboard. Concealed text (a
        // password manager's copy) is still never read.
        let vm = mac::vm_host_active();
        if (selectionwatch::secure_input() && !vm)
            || !(mac::clipboard_has_public_text() || (vm && mac::clipboard_has_bridged_text()))
        {
            continue;
        }
        let Ok(text) = clipboard.get_text() else {
            continue;
        };
        if text.len() > 3 * 51_200
            || text.trim().is_empty()
            || text.contains('\0')
            || mac::clipboard_count() != count
        {
            continue;
        }
        // The frontmost application is briefly unreliable when a VM activates
        // or when PopBar itself has just been opened. Keep the copy with
        // whatever identity is known; the app matches it loosely.
        let pid = mac::foreground_pid().unwrap_or(0);
        let Some(anchor) = pointer() else { continue };
        let Ok(mut slot) = latest.lock() else { break };
        *slot = Some(CopyEvent {
            count,
            pid,
            text,
            anchor,
            at: Instant::now(),
        });
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
}
