//! The last resort for apps that do not report their selection: let the app copy it and
//! put the clipboard back. Chat apps and many web-based apps can only be read this way.

use crate::{clipwatch, mac};
use std::ffi::{c_char, c_void, CStr};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// How long an app may take to copy.
const PATIENCE: Duration = Duration::from_millis(700);
/// The text comes back over a connection.
const REMOTE_PATIENCE: Duration = Duration::from_millis(1200);

/// How long a copy that is overdue is still put right.
const LATE: Duration = Duration::from_secs(3);

static TURN: AtomicU32 = AtomicU32::new(0);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static RESTORED: AtomicI64 = AtomicI64::new(-1);

/// Whether the clipboard is lent to an app right now. Look at it again afterwards.
pub fn active() -> bool {
    ACTIVE.load(Ordering::SeqCst)
}

/// Whether this clipboard content is what PopBar put back, not a copy by the person.
pub fn put_back(count: i64) -> bool {
    RESTORED.load(Ordering::SeqCst) == count
}

/// What may be tried in an app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    pub allowed: bool,
    /// Try even without a text pointer, and when the menu says there is nothing to copy.
    pub eager: bool,
    /// Copies the whole line when nothing is selected.
    lines: bool,
    /// A remote desktop. Command-C reaches whatever runs in there, so it is asked for
    /// separately: in a terminal it stops the running command.
    pub remote: bool,
}

pub fn rules(pid: u32) -> Rules {
    let bits = unsafe { pb_borrow_rules(pid as i32) };
    Rules {
        allowed: bits & 1 != 0,
        eager: bits & 2 != 0,
        lines: bits & 4 != 0,
        remote: bits & 8 != 0,
    }
}

pub fn text_pointer() -> bool {
    unsafe { pb_cursor_is_text() != 0 }
}

pub fn copy_keys_down() -> bool {
    unsafe { pb_copy_keys_down() != 0 }
}

pub fn modifiers_down() -> bool {
    unsafe { pb_modifiers_down() != 0 }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    pub pid: u32,
    number: u32,
    bounds: [f64; 4],
}

impl Window {
    pub fn own(&self) -> bool {
        self.pid == std::process::id()
    }
}

/// The window under a point, PopBar's own ones first.
pub fn window_at(x: f64, y: f64) -> Option<Window> {
    let (mut pid, mut number, mut bounds) = (0, 0, [0.0; 4]);
    let found = unsafe { pb_window_at(x, y, &mut pid, &mut number, bounds.as_mut_ptr()) };
    (found != 0).then_some(Window {
        pid: pid as u32,
        number,
        bounds,
    })
}

/// The left button coming up.
pub struct Release {
    pub at: (f64, f64),
    pub window: Option<Window>,
    pub over_text: bool,
}

/// A left-button gesture, watched by polling.
#[derive(Default)]
pub struct Gesture {
    start: Option<((f64, f64), Option<Window>)>,
    over_text: bool,
    last_release: Option<(Instant, (f64, f64))>,
}

impl Gesture {
    pub fn pressed(&mut self, at: (f64, f64), window: impl FnOnce() -> Option<Window>, text: bool) {
        if self.start.is_none() {
            self.start = Some((at, window()));
            self.over_text = false;
        }
        self.over_text |= text;
    }

    /// When to try, if this gesture can have selected text in `pid`: a drag that did not move
    /// its window, or a double click.
    pub fn released(
        &mut self,
        release: Release,
        pid: u32,
        rules: Rules,
        now: Instant,
    ) -> Option<Instant> {
        let at = release.at;
        let start = self.start.take();
        let over_text = std::mem::take(&mut self.over_text) || release.over_text;
        let previous = self.last_release.replace((now, at));
        let near = |a: (f64, f64), b: (f64, f64), by: f64| (a.0 - b.0).hypot(a.1 - b.1) < by;
        let window = release.window.filter(|w| w.pid == pid)?;
        if !rules.allowed || !(over_text || rules.eager) {
            return None;
        }
        if let Some((from, first)) = start {
            if !near(from, at, 6.0) {
                // The window it began in is still where it was; the drag may end outside.
                return (first == Some(window)).then(|| now + Duration::from_millis(160));
            }
        }
        let again = previous.is_some_and(|(then, there)| {
            now.duration_since(then) < Duration::from_millis(500) && near(there, at, 6.0)
        });
        // A third click may follow and select more.
        again.then(|| now + Duration::from_millis(330))
    }
}

/// How to make the app copy.
pub enum Command<'a> {
    Menu(&'a dyn Fn() -> bool),
    Key,
}

/// The clipboard's content while an app copies over it.
struct Saved(*mut c_void);

// The pointer is an immutable, retained array that only one thread holds at a time.
unsafe impl Send for Saved {}

impl Saved {
    fn take() -> Option<Self> {
        let saved = unsafe { pb_borrow_begin() };
        (!saved.is_null()).then_some(Self(saved))
    }

    /// Read what was copied and put the old content back. With `copied == before` nothing
    /// is touched.
    fn finish(self, before: i64, copied: i64) -> Option<String> {
        let mut restored = -1;
        let text = unsafe { pb_borrow_end(self.0, before, copied, &mut restored) };
        if restored >= 0 {
            RESTORED.store(restored, Ordering::SeqCst);
        }
        if text.is_null() {
            return None;
        }
        let owned = unsafe { CStr::from_ptr(text) }
            .to_str()
            .ok()
            .map(str::to_owned);
        unsafe { pb_borrow_free(text) };
        owned
    }
}

/// Copy, read and put back. `None` if nothing was copied or the clipboard could not be saved.
/// `in_front` says whether the app still has the keyboard.
pub fn selection(
    command: Command,
    pid: u32,
    rules: Rules,
    in_front: &dyn Fn() -> bool,
) -> Option<String> {
    // An earlier copy that is still on its way must not be waited for twice.
    let turn = TURN.fetch_add(1, Ordering::SeqCst) + 1;
    let before = mac::clipboard_count();
    let saved = Saved::take()?;
    // Saving can take a moment: the person may have copied something or gone elsewhere.
    if mac::clipboard_count() != before || copy_keys_down() || !in_front() {
        saved.finish(before, before);
        return None;
    }
    ACTIVE.store(true, Ordering::SeqCst);
    let asked = Instant::now();
    match command {
        Command::Menu(press) => {
            press();
        }
        Command::Key => unsafe { pb_borrow_press_copy(pid as i32) },
    }
    let patience = if rules.remote {
        REMOTE_PATIENCE
    } else {
        PATIENCE
    };
    let text = match wait(before, asked, patience, &|| false) {
        Some(copied) => saved.finish(before, copied),
        None => {
            // Usually nothing was selected. If the text does arrive late, it still must not
            // stay on the clipboard.
            std::thread::spawn(move || {
                let newer = move || TURN.load(Ordering::SeqCst) != turn;
                let copied = wait(before, asked, LATE, &newer).unwrap_or(before);
                saved.finish(before, copied);
            });
            None
        }
    };
    ACTIVE.store(false, Ordering::SeqCst);
    text.filter(|text| !rules.lines || !whole_line(text))
}

/// The change count once the app has copied. A change right after the person used the keyboard
/// or the mouse may be their own copy or screenshot, which stays: that gives `before`.
fn wait(before: i64, asked: Instant, patience: Duration, stop: &dyn Fn() -> bool) -> Option<i64> {
    let theirs = || {
        let age = clipwatch::hardware_input_age();
        copy_keys_down() || (age < 1.0 && age < asked.elapsed().as_secs_f64())
    };
    let mut copied = before;
    while copied == before {
        if asked.elapsed() >= patience || stop() {
            return None;
        }
        std::thread::sleep(Duration::from_millis(8));
        copied = mac::clipboard_count();
    }
    // Some apps write in several steps.
    let written = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(25));
        let count = mac::clipboard_count();
        if count == copied || written.elapsed() > PATIENCE {
            return Some(if theirs() { before } else { count });
        }
        copied = count;
    }
}

fn whole_line(text: &str) -> bool {
    text.trim_end_matches(['\r', '\n']).lines().count() <= 1 && text.ends_with('\n')
}

extern "C" {
    fn pb_borrow_rules(pid: i32) -> u32;
    fn pb_cursor_is_text() -> u32;
    fn pb_modifiers_down() -> u32;
    fn pb_copy_keys_down() -> u32;
    fn pb_window_at(x: f64, y: f64, pid: *mut i32, number: *mut u32, bounds: *mut f64) -> u32;
    fn pb_borrow_begin() -> *mut c_void;
    fn pb_borrow_press_copy(pid: i32);
    fn pb_borrow_end(
        handle: *mut c_void,
        before: i64,
        copied: i64,
        restored: *mut i64,
    ) -> *mut c_char;
    fn pb_borrow_free(text: *mut c_char);
}

#[cfg(test)]
mod tests {
    use super::*;

    const PID: u32 = 7;
    const ALLOWED: Rules = Rules {
        allowed: true,
        eager: false,
        lines: false,
        remote: false,
    };

    fn window(x: f64) -> Option<Window> {
        Some(Window {
            pid: PID,
            number: 1,
            bounds: [x, 0.0, 800.0, 600.0],
        })
    }

    fn drag(end: Option<Window>, text: bool, rules: Rules) -> bool {
        let mut gesture = Gesture::default();
        gesture.pressed((100.0, 100.0), || window(0.0), text);
        let release = Release {
            at: (220.0, 104.0),
            window: end,
            over_text: false,
        };
        gesture
            .released(release, PID, rules, Instant::now())
            .is_some()
    }

    #[test]
    fn only_a_drag_over_text_counts() {
        assert!(drag(window(0.0), true, ALLOWED));
        // A slider, a moved window, another app's window, or an app on the list.
        assert!(!drag(window(0.0), false, ALLOWED));
        assert!(!drag(window(120.0), true, ALLOWED));
        assert!(!drag(None, true, ALLOWED));
        let other = window(0.0).map(|w| Window { pid: 9, ..w });
        assert!(!drag(other, true, ALLOWED));
        assert!(!drag(window(0.0), true, Rules::default()));
        let eager = Rules {
            eager: true,
            ..ALLOWED
        };
        assert!(drag(window(0.0), false, eager));
    }

    #[test]
    fn a_double_click_counts_and_a_single_one_does_not() {
        let start = Instant::now();
        let mut gesture = Gesture::default();
        let mut click = |after| {
            let now = start + Duration::from_millis(after);
            let release = Release {
                at: (9.0, 9.0),
                window: window(0.0),
                over_text: true,
            };
            gesture.released(release, PID, ALLOWED, now).is_some()
        };
        assert!(!click(0));
        assert!(click(240));
        assert!(!click(2000));
    }

    #[test]
    fn a_line_copied_without_a_selection_is_recognised() {
        assert!(whole_line("let a = 1;\n") && whole_line("\r\n"));
        assert!(!whole_line("let a") && !whole_line("a\nb\n"));
    }
}
