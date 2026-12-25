//! Opt-in foreground selection through macOS Accessibility. The worker holds
//! AX objects locally. Only a click on a current, validated selection can edit it.

use crate::borrow::{self, Gesture, Release, Rules};
use crate::clipwatch::{self, PointerInfo};
use crate::mac;
use core_foundation::array::{CFArray, CFArrayRef};
use core_foundation::base::{Boolean, CFRange, CFType, CFTypeID, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::number::CFNumber;
use core_foundation::string::{
    kCFStringEncodingUTF8, CFString, CFStringGetBytes, CFStringGetCharacters, CFStringRef,
};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SAMPLE_INTERVAL: Duration = Duration::from_millis(95);
const IDLE_MEDIUM_INTERVAL: Duration = Duration::from_millis(320);
const IDLE_DEEP_INTERVAL: Duration = Duration::from_millis(800);
const PERMISSION_INTERVAL: Duration = Duration::from_millis(650);
const MAX_UTF16: isize = 51_200;
/// A released button is given this long before the selection is read, in seconds.
const SETTLE: f64 = 0.040;
/// The second look that confirms the first.
const RECHECK: Duration = Duration::from_millis(35);
/// How long a replacement can be taken back.
const UNDO_FOR: Duration = Duration::from_secs(20);
/// How much text on either side of a replacement has to be the same to take it back.
const BESIDE: isize = 64;
const AX_VALUE_RECT: u32 = 3;
const AX_VALUE_RANGE: u32 = 4;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> Boolean;
    fn AXUIElementCreateSystemWide() -> CFTypeRef;
    fn AXUIElementCreateApplication(pid: i32) -> CFTypeRef;
    fn AXUIElementGetTypeID() -> CFTypeID;
    fn AXUIElementGetPid(element: CFTypeRef, pid: *mut i32) -> i32;
    fn AXUIElementSetMessagingTimeout(element: CFTypeRef, seconds: f32) -> i32;
    fn AXUIElementCopyAttributeValue(
        element: CFTypeRef,
        attribute: CFStringRef,
        value: *mut CFTypeRef,
    ) -> i32;
    fn AXUIElementCopyMultipleAttributeValues(
        element: CFTypeRef,
        names: CFArrayRef,
        options: u32,
        values: *mut CFArrayRef,
    ) -> i32;
    fn AXUIElementCopyAttributeValues(
        element: CFTypeRef,
        attribute: CFStringRef,
        start: isize,
        count: isize,
        values: *mut CFArrayRef,
    ) -> i32;
    fn AXUIElementCopyParameterizedAttributeValue(
        element: CFTypeRef,
        attribute: CFStringRef,
        parameter: CFTypeRef,
        value: *mut CFTypeRef,
    ) -> i32;
    fn AXUIElementCopyElementAtPosition(
        app: CFTypeRef,
        x: f32,
        y: f32,
        element: *mut CFTypeRef,
    ) -> i32;
    fn AXUIElementIsAttributeSettable(
        element: CFTypeRef,
        attribute: CFStringRef,
        settable: *mut Boolean,
    ) -> i32;
    fn AXUIElementSetAttributeValue(
        element: CFTypeRef,
        attribute: CFStringRef,
        value: CFTypeRef,
    ) -> i32;
    fn AXUIElementPerformAction(element: CFTypeRef, action: CFStringRef) -> i32;
    fn AXValueGetTypeID() -> CFTypeID;
    fn AXValueCreate(kind: u32, value: *const std::ffi::c_void) -> CFTypeRef;
    fn AXValueGetValue(value: CFTypeRef, kind: u32, out: *mut std::ffi::c_void) -> Boolean;
}

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn IsSecureEventInputEnabled() -> Boolean;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source {
    pub pid: u32,
    pub token: u64,
    pub editable: bool,
    pub replaceable: bool,
}

pub enum Change {
    Selected {
        text: String,
        anchor: PointerInfo,
        source: Source,
        at: Instant,
    },
    Cleared,
}

pub enum EditAction {
    Cut,
    Paste,
    /// Paste a result that PopBar has just put on the clipboard.
    PasteResult,
    Replace(String),
    /// Take back the replacement that was just made.
    Undo,
    /// Change nothing; only confirm that this is still exactly what is selected.
    Check,
}

impl EditAction {
    fn menu_key(&self) -> Option<usize> {
        match self {
            Self::Cut => Some(0),
            Self::Paste | Self::PasteResult => Some(2),
            Self::Replace(_) | Self::Undo | Self::Check => None,
        }
    }

    fn success(&self) -> &'static str {
        match self {
            Self::Cut => "已剪切",
            Self::Paste => "已粘贴",
            Self::Replace(_) => "已替换",
            Self::Undo => "已撤销",
            Self::PasteResult => "已替换，结果也在剪贴板",
            Self::Check => "",
        }
    }
}

struct Request {
    source: Source,
    expected: String,
    action: EditAction,
    deadline: Instant,
    mouse_presses: u32,
    key_presses: u32,
    clipboard_count: Option<i64>,
}

/// How an edit went.
pub struct Reply {
    pub token: u64,
    pub message: &'static str,
    pub ok: bool,
    /// It can be taken back with `EditAction::Undo`.
    pub undo: bool,
}

/// What a replacement changed. It stays on the worker thread and in memory only.
struct Undo {
    token: u64,
    pid: u32,
    element: Element,
    old: String,
    new: String,
    place: Place,
    made: Instant,
}

/// Where a replacement stands: its offset, how long the whole text is with it, and what is on
/// either side.
#[derive(Debug, PartialEq)]
struct Place {
    at: isize,
    total: isize,
    before: Vec<u16>,
    after: Vec<u16>,
}

/// The texts of an edit that has just been made. An app may leave them selected, which is
/// not the person selecting something.
struct Echo {
    texts: [String; 2],
    until: Instant,
}

#[derive(Default)]
pub struct Update {
    pub authorized: bool,
    pub change: Option<Change>,
    pub reply: Option<Reply>,
    /// The answer to a `Check`. Apart from edits, whose success says nothing about what is
    /// selected now.
    pub checked: Option<(u64, Result<(), &'static str>)>,
}

pub struct Watcher {
    // Drop disconnects the command channel; at most one edit can be queued.
    requests: SyncSender<Request>,
    state: Arc<Mutex<Update>>,
    may_borrow: Arc<Permission>,
}

/// Which apps may be asked to copy a selection they do not report.
#[derive(Default)]
struct Permission {
    apps: AtomicBool,
    remote: AtomicBool,
}

impl Permission {
    fn covers(&self, rules: Rules) -> bool {
        self.apps.load(Ordering::Relaxed) && (!rules.remote || self.remote.load(Ordering::Relaxed))
    }
}

impl Watcher {
    pub fn spawn(ctx: egui::Context) -> Self {
        let (requests, rx) = sync_channel(1);
        let state = Arc::new(Mutex::new(Update::default()));
        let worker_state = Arc::clone(&state);
        let may_borrow = Arc::new(Permission::default());
        let borrowing = Arc::clone(&may_borrow);
        std::thread::spawn(move || watch(ctx, &worker_state, rx, &borrowing));
        Self {
            requests,
            state,
            may_borrow,
        }
    }

    /// Whether apps that do not report a selection may be asked to copy it, and Cage too.
    pub fn allow_borrowing(&self, apps: bool, remote: bool) {
        self.may_borrow.apps.store(apps, Ordering::Relaxed);
        self.may_borrow.remote.store(remote, Ordering::Relaxed);
    }

    pub fn poll(&self) -> Update {
        self.state
            .lock()
            .map(|mut state| Update {
                authorized: state.authorized,
                change: state.change.take(),
                reply: state.reply.take(),
                checked: state.checked.take(),
            })
            .unwrap_or_default()
    }

    pub fn edit(&self, source: Source, expected: String, action: EditAction) -> bool {
        let clipboard_count = action.menu_key().map(|_| mac::clipboard_count());
        self.requests
            .try_send(Request {
                source,
                expected,
                action,
                deadline: Instant::now() + Duration::from_millis(1500),
                mouse_presses: clipwatch::mouse_presses(),
                key_presses: clipwatch::key_presses(),
                clipboard_count,
            })
            .is_ok()
    }
}

pub fn authorized() -> bool {
    // The preview build can act out the outdated answer that `access` recovers from.
    #[cfg(feature = "preview-b")]
    if std::env::var_os("SHIZI_PREVIEW_STALE_ACCESS").is_some() {
        return std::env::args().any(|arg| arg == crate::access::STATUS_ARG);
    }
    unsafe { AXIsProcessTrusted() != 0 }
}

pub fn secure_input() -> bool {
    unsafe { IsSecureEventInputEnabled() != 0 }
}

fn watch(
    ctx: egui::Context,
    state: &Mutex<Update>,
    requests: Receiver<Request>,
    may_borrow: &Permission,
) {
    let mut gesture = Gesture::default();
    let mut rules = Rules::default();
    let mut borrow_at: Option<Instant> = None;
    // Text an app had to copy for us. It counts as selected until the next click.
    let mut borrowed: Option<Sample> = None;
    let mut app = None;
    let mut system = None;
    let mut pid = None;
    let mut tracker = Settled::default();
    let mut token = 0u64;
    let mut source = None;
    let mut releases = clipwatch::left_releases();
    // Keep the location where a gesture finished, not wherever the pointer
    // happens to move while the user reaches for a button or reads the page.
    let mut hit_point = None;
    let mut undo: Option<Undo> = None;
    let mut echo: Option<Echo> = None;
    loop {
        undo = undo.filter(|undo| undo.made.elapsed() < UNDO_FOR);
        echo = echo.filter(|echo| Instant::now() < echo.until);
        let allowed = authorized();
        let next_pid = mac::foreground_pid().filter(|pid| *pid != std::process::id());
        let interactive = allowed && next_pid.is_some() && !secure_input();
        let mut change = None;
        if !interactive || pid != next_pid {
            if tracker.clear() {
                change = Some(Change::Cleared);
            }
            app = None;
            source = None;
            hit_point = None;
            gesture = Gesture::default();
            borrow_at = None;
            borrowed = None;
            rules = next_pid.map(borrow::rules).unwrap_or_default();
            undo = None;
            echo = None;
        }
        if !allowed {
            system = None;
        }
        pid = next_pid;
        let now_releases = clipwatch::left_releases();
        if interactive && releases != now_releases {
            let pointer = clipwatch::pointer();
            let window = pointer.and_then(|p| borrow::window_at(p.x, p.y));
            // A click on PopBar's own bar says nothing about the app underneath. Looking
            // there for the selection would lose it and close the bar.
            if window.is_some_and(|window| window.own()) {
                gesture = Gesture::default();
            } else {
                hit_point = pointer;
                echo = None;
                tracker.interrupt();
                if borrowed.take().is_some() && tracker.clear() {
                    source = None;
                    change = Some(Change::Cleared);
                }
                borrow_at = pointer.zip(next_pid).and_then(|(p, pid)| {
                    let release = Release {
                        at: (p.x, p.y),
                        window,
                        over_text: borrow::text_pointer(),
                    };
                    gesture.released(release, pid, rules, Instant::now())
                });
            }
        } else if interactive && clipwatch::left_down() {
            if let Some(p) = clipwatch::pointer() {
                let at = (p.x, p.y);
                gesture.pressed(at, || borrow::window_at(p.x, p.y), borrow::text_pointer());
            }
        }
        releases = now_releases;
        if interactive && !clipwatch::is_selecting() && clipwatch::left_release_age() >= SETTLE {
            let foreground = next_pid.expect("interactive means a known PID");
            if system.is_none() {
                system = Element::system_wide();
            }
            if app.is_none() {
                app = Element::application(foreground);
            }
            let reading = app.as_ref().map_or(Reading::Nothing, |app| {
                selected_text(app, system.as_ref(), foreground, hit_point)
            });
            // What Cage's own page says is not about the desktop it shows.
            let reading = match reading {
                Reading::Nothing if rules.remote => Reading::Unknown,
                other => other,
            };
            let sample = match reading {
                Reading::Selected(sample) => {
                    borrow_at = None;
                    borrowed = None;
                    Some(sample)
                }
                Reading::Refused | Reading::Nothing => {
                    borrow_at = None;
                    borrowed = None;
                    None
                }
                Reading::Unknown => {
                    if borrow_at.is_some_and(|at| Instant::now() >= at) {
                        borrow_at = None;
                        if may_borrow.covers(rules) {
                            borrowed =
                                app.as_ref().zip(system.as_ref()).and_then(|(app, system)| {
                                    borrow_selection(app, system, foreground, rules, hit_point)
                                });
                            // It has just been read, so one more look is enough.
                            if let Some(sample) = &borrowed {
                                tracker.interrupt();
                                tracker.observe(Some(sample.key()));
                            }
                        }
                    }
                    borrowed.clone()
                }
            };
            if secure_input() || mac::foreground_pid() != Some(foreground) {
                if tracker.clear() {
                    change = Some(Change::Cleared);
                }
                source = None;
            } else if clipwatch::is_selecting() || releases != clipwatch::left_releases() {
                tracker.interrupt();
            } else if tracker.observe(sample.as_ref().map(Sample::key)) {
                source = None;
                change = Some(Change::Cleared);
                let own = |sample: &Sample| {
                    let texts = echo.as_ref().map(|echo| &echo.texts);
                    texts.is_some_and(|texts| texts.contains(&sample.text))
                };
                if let Some(sample) = sample.filter(|sample| !own(sample)) {
                    if let Some(anchor) = sample.anchor(clipwatch::pointer(), hit_point) {
                        token = token.wrapping_add(1);
                        let single_range = sample.focused
                            && exact_range(sample.range, &sample.text)
                            && !multiple_selection(&sample.element);
                        let replaceable = single_range && sample.element.settable("AXSelectedText");
                        let editable = single_range
                            && (replaceable
                                || sample.element.flag("AXEditable").unwrap_or(false)
                                || sample.element.settable("AXValue"));
                        let captured = Source {
                            pid: foreground,
                            token,
                            editable,
                            replaceable,
                        };
                        source = Some(captured);
                        change = Some(Change::Selected {
                            text: sample.text,
                            anchor,
                            source: captured,
                            at: Instant::now(),
                        });
                    }
                }
            }
        } else {
            tracker.interrupt();
        }

        let repaint = if let Ok(mut state) = state.lock() {
            let repaint = state.authorized != allowed || change.is_some();
            state.authorized = allowed;
            if change.is_some() {
                state.change = change;
            }
            repaint
        } else {
            break;
        };
        if repaint {
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
        let interval = if !interactive {
            PERMISSION_INTERVAL
        } else {
            let waiting = tracker.candidate.is_some();
            pace(
                clipwatch::left_release_age(),
                waiting,
                clipwatch::idle_seconds(),
            )
        };
        match wait_for_request(&requests, interval, releases) {
            Ok(request) => {
                let outcome = match (&app, &system, &tracker.last) {
                    (Some(app), Some(system), Some(last))
                        if source == Some(request.source)
                            && matches!(request.action, EditAction::Check) =>
                    {
                        let pid = request.source.pid;
                        let same = match selected_text(app, Some(system), pid, hit_point) {
                            Reading::Selected(sample) if sample.key() == *last => true,
                            Reading::Selected(_) | Reading::Refused => false,
                            _ if borrowed.is_some() => {
                                // The keys that started the command may still be down.
                                let started = Instant::now();
                                while borrow::modifiers_down()
                                    && started.elapsed() < Duration::from_millis(900)
                                {
                                    std::thread::sleep(Duration::from_millis(10));
                                }
                                may_borrow.covers(rules)
                                    && borrow_selection(app, system, pid, rules, hit_point)
                                        .is_some_and(|sample| sample.key() == *last)
                            }
                            _ => false,
                        };
                        if same && still_active(system, &request) {
                            Ok(())
                        } else {
                            Err("选区已变化，请重新选择文字")
                        }
                    }
                    (Some(app), Some(system), _) if matches!(request.action, EditAction::Undo) => {
                        undo.take()
                            .filter(|undo| undo.token == request.source.token)
                            .ok_or(NOT_UNDONE)
                            .and_then(|undo| {
                                take_back(app, system, &undo, &request)?;
                                echo = Some(Echo::new(undo.old, undo.new));
                                Ok(())
                            })
                    }
                    (Some(app), Some(system), Some(last)) if source == Some(request.source) => {
                        apply_edit(app, system, last, &request).map(|made| {
                            undo = made;
                            echo = undo
                                .as_ref()
                                .map(|undo| Echo::new(undo.old.clone(), undo.new.clone()));
                        })
                    }
                    _ => Err("选区已变化，请重新选择文字"),
                };
                if let Ok(mut state) = state.lock() {
                    let token = request.source.token;
                    if matches!(request.action, EditAction::Check) {
                        state.checked = Some((token, outcome));
                    } else {
                        let (message, success) = match outcome {
                            Ok(()) => (request.action.success(), true),
                            Err(message) => (message, false),
                        };
                        state.reply = Some(Reply {
                            token,
                            message,
                            ok: success,
                            undo: success && undo.as_ref().is_some_and(|undo| undo.token == token),
                        });
                    }
                }
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

/// The wait before the next look. The first moments after the button comes up are quick, so
/// the bar appears while the gesture is still fresh; otherwise the idle time sets the pace.
fn pace(release_age: f64, waiting: bool, idle: f64) -> Duration {
    let since = |limit: f64| (0.0..limit).contains(&release_age);
    if since(SETTLE) {
        Duration::from_secs_f64(SETTLE - release_age + 0.002)
    } else if waiting && since(1.0) {
        RECHECK
    } else if since(0.3) {
        Duration::from_millis(50)
    } else if idle < 3.0 {
        SAMPLE_INTERVAL
    } else if idle < 15.0 {
        IDLE_MEDIUM_INTERVAL
    } else {
        IDLE_DEEP_INTERVAL
    }
}

/// Sleep between looks, but wake for the mouse: a gesture must be seen from its start.
fn wait_for_request(
    requests: &Receiver<Request>,
    interval: Duration,
    releases: u32,
) -> Result<Request, RecvTimeoutError> {
    let until = Instant::now() + interval;
    let dragging = clipwatch::left_down();
    loop {
        let left = until.saturating_duration_since(Instant::now());
        let slice = left.min(Duration::from_millis(if dragging { 45 } else { 100 }));
        match requests.recv_timeout(slice) {
            Err(RecvTimeoutError::Timeout)
                if left > slice
                    && !dragging
                    && !clipwatch::left_down()
                    && clipwatch::left_releases() == releases => {}
            other => return other,
        }
    }
}

/// Require two matching observations, including clearing. Keep only a text
/// fingerprint, not a history of what has been selected.
struct Settled<K> {
    last: Option<K>,
    candidate: Option<Option<K>>,
}

impl<K> Default for Settled<K> {
    fn default() -> Self {
        Self {
            last: None,
            candidate: None,
        }
    }
}

impl<K: PartialEq> Settled<K> {
    fn observe(&mut self, key: Option<K>) -> bool {
        if self.last == key {
            self.candidate = None;
            false
        } else if self.candidate.as_ref() == Some(&key) {
            self.last = key;
            self.candidate = None;
            true
        } else {
            self.candidate = Some(key);
            false
        }
    }

    fn interrupt(&mut self) {
        self.candidate = None;
    }

    fn clear(&mut self) -> bool {
        self.interrupt();
        self.last.take().is_some()
    }
}

#[derive(Clone, PartialEq)]
struct Element(CFType);

impl Element {
    fn is_secure(&self) -> bool {
        self.attrs(["AXRole", "AXSubrole"])
            .into_iter()
            .flatten()
            .filter_map(CFType::downcast_into::<CFString>)
            .any(|value| value == "AXSecureTextField")
    }

    /// A password field, or something inside one.
    fn within_secure(self) -> bool {
        let mut next = Some(self);
        for _ in 0..6 {
            let Some(element) = next else { break };
            if element.is_secure() {
                return true;
            }
            next = element.element("AXParent");
        }
        false
    }

    fn from_value(value: CFType) -> Option<Self> {
        (value.type_of() == unsafe { AXUIElementGetTypeID() }).then_some(Self(value))
    }

    fn system_wide() -> Option<Self> {
        let system = Self::from_value(retained(unsafe { AXUIElementCreateSystemWide() })?)?;
        // On the system object, this sets this client's default AX timeout.
        unsafe { AXUIElementSetMessagingTimeout(system.raw(), 0.20) };
        Some(system)
    }

    fn application(pid: u32) -> Option<Self> {
        Self::from_value(retained(unsafe {
            AXUIElementCreateApplication(pid as i32)
        })?)
    }

    fn raw(&self) -> CFTypeRef {
        self.0.as_CFTypeRef()
    }

    fn pid(&self) -> Option<u32> {
        let mut pid = 0;
        (unsafe { AXUIElementGetPid(self.raw(), &mut pid) } == 0 && pid > 0).then_some(pid as u32)
    }

    fn attr(&self, name: &str) -> Option<CFType> {
        let name = CFString::new(name);
        let mut value = ptr::null();
        (unsafe {
            AXUIElementCopyAttributeValue(self.raw(), name.as_concrete_TypeRef(), &mut value)
        } == 0)
            .then(|| retained(value))?
    }

    fn attrs<const N: usize>(&self, names: [&str; N]) -> [Option<CFType>; N] {
        let strings = names.map(CFString::new);
        let names_array = CFArray::from_CFTypes(&strings);
        let mut values = ptr::null();
        let status = unsafe {
            AXUIElementCopyMultipleAttributeValues(
                self.raw(),
                names_array.as_concrete_TypeRef(),
                0,
                &mut values,
            )
        };
        if status != 0 || values.is_null() {
            return names.map(|name| self.attr(name));
        }
        let array: CFArray<CFTypeRef> = unsafe { CFArray::wrap_under_create_rule(values) };
        std::array::from_fn(|index| {
            array
                .get(index as isize)
                .map(|v| unsafe { CFType::wrap_under_get_rule(*v) })
        })
    }

    fn element(&self, name: &str) -> Option<Self> {
        Self::from_value(self.attr(name)?)
    }

    fn children(&self, count: isize) -> Vec<Self> {
        let name = CFString::new("AXChildren");
        let mut values = ptr::null();
        let status = unsafe {
            AXUIElementCopyAttributeValues(
                self.raw(),
                name.as_concrete_TypeRef(),
                0,
                count,
                &mut values,
            )
        };
        if status != 0 || values.is_null() {
            return Vec::new();
        }
        let array: CFArray<CFTypeRef> = unsafe { CFArray::wrap_under_create_rule(values) };
        array
            .iter()
            .take(count as usize)
            .filter_map(|v| Self::from_value(unsafe { CFType::wrap_under_get_rule(*v) }))
            .collect()
    }

    fn parameterized(&self, name: &str, parameter: &CFType) -> Option<CFType> {
        let name = CFString::new(name);
        let mut value = ptr::null();
        let status = unsafe {
            AXUIElementCopyParameterizedAttributeValue(
                self.raw(),
                name.as_concrete_TypeRef(),
                parameter.as_CFTypeRef(),
                &mut value,
            )
        };
        (status == 0).then(|| retained(value))?
    }

    fn flag(&self, name: &str) -> Option<bool> {
        flag(self.attr(name)?)
    }

    fn settable(&self, name: &str) -> bool {
        let name = CFString::new(name);
        let mut settable = 0;
        let status = unsafe {
            AXUIElementIsAttributeSettable(self.raw(), name.as_concrete_TypeRef(), &mut settable)
        };
        status == 0 && settable != 0
    }

    fn set(&self, name: &str, value: &CFType) -> i32 {
        let name = CFString::new(name);
        unsafe {
            AXUIElementSetAttributeValue(
                self.raw(),
                name.as_concrete_TypeRef(),
                value.as_CFTypeRef(),
            )
        }
    }

    fn hit_test(&self, point: PointerInfo) -> Option<Self> {
        let mut value = ptr::null();
        let status = unsafe {
            AXUIElementCopyElementAtPosition(self.raw(), point.x as f32, point.y as f32, &mut value)
        };
        (status == 0).then(|| Self::from_value(retained(value)?))?
    }
}

fn retained(value: CFTypeRef) -> Option<CFType> {
    (!value.is_null()).then(|| unsafe { CFType::wrap_under_create_rule(value) })
}

fn flag(value: CFType) -> Option<bool> {
    value.downcast_into::<CFBoolean>().map(bool::from)
}

fn focused_el(app: &Element, system: Option<&Element>, pid: u32) -> Option<Element> {
    app.element("AXFocusedUIElement")
        .or_else(|| system?.element("AXFocusedUIElement"))
        .filter(|element| element.pid() == Some(pid))
}

enum Reading {
    Selected(Sample),
    /// A password field, or something that does not say what it is.
    Refused,
    /// The app says that nothing is selected.
    Nothing,
    /// The app does not say.
    Unknown,
}

/// Ask an app that does not report its selection to copy it. See borrow.rs.
fn borrow_selection(
    app: &Element,
    system: &Element,
    pid: u32,
    rules: Rules,
    hit: Option<PointerInfo>,
) -> Option<Sample> {
    if !rules.allowed
        || secure_input()
        || (mac::vm_host_active() && !rules.remote)
        || clipwatch::is_selecting()
        || borrow::modifiers_down()
        || mac::foreground_pid() != Some(pid)
    {
        return None;
    }
    if hit
        .and_then(|hit| app.hit_test(hit))
        .is_some_and(Element::within_secure)
    {
        return None;
    }
    // Asks the system itself; the process id kept for quick checks can lag behind.
    let in_front = || {
        !secure_input()
            && !clipwatch::is_selecting()
            && system
                .element("AXFocusedApplication")
                .and_then(|app| app.pid())
                == Some(pid)
    };
    let deadline = Instant::now() + Duration::from_millis(600);
    // Cage's menu acts on its own page; only the key reaches the desktop inside.
    let item = if rules.remote {
        None
    } else {
        find_edit_item(app, pid, 1, deadline)
    };
    let press = |item: &Element| {
        let press = CFString::new("AXPress");
        unsafe { AXUIElementPerformAction(item.raw(), press.as_concrete_TypeRef()) == 0 }
    };
    let text = match &item {
        Some((item, true)) => borrow::selection(
            borrow::Command::Menu(&|| press(item)),
            pid,
            rules,
            &in_front,
        ),
        // The menu knows better, except in apps that never update it.
        Some((_, false)) if !rules.eager => None,
        _ => borrow::selection(borrow::Command::Key, pid, rules, &in_front),
    }?;
    let length = text.encode_utf16().count() as isize;
    if length > MAX_UTF16 || text.trim().is_empty() || mac::foreground_pid() != Some(pid) {
        return None;
    }
    Some(Sample {
        element: app.clone(),
        range: None,
        bounds_parameter: None,
        text,
        focused: false,
    })
}

fn selected_text(
    app: &Element,
    system: Option<&Element>,
    pid: u32,
    hit: Option<PointerInfo>,
) -> Reading {
    if let Some(focused) = focused_el(app, system, pid) {
        // Secure or unknown focused roles fail closed.
        let Some(role) = safe_role(&focused) else {
            return Reading::Refused;
        };
        if let Some(sample) = read_selection(&focused, &role, true) {
            return Reading::Selected(sample);
        }
        if is_text_editor(&role) || role == "AXWebArea" {
            // An active editor with no selection must not resurrect an
            // unrelated selection in the surrounding page.
            let reports = focused
                .attr("AXSelectedTextRange")
                .is_some_and(|range| read_range(&range).is_some());
            // A chat keeps the focus in its input box while its messages are selected.
            let elsewhere = hit.is_some_and(|hit| {
                focused
                    .attr("AXFrame")
                    .and_then(read_bounds)
                    .is_some_and(|frame| !frame.contains(&hit))
            });
            return if is_text_editor(&role) && reports && !elsewhere {
                Reading::Nothing
            } else {
                Reading::Unknown
            };
        }
        if let Some(sample) = focused
            .element("AXParent")
            .and_then(|p| probe_ancestors(p, pid))
        {
            return Reading::Selected(sample);
        }
    }
    // Some apps focus the window, not the selected element. Only inspect
    // beneath the last mouse-up, in the same active app; never crawl the tree.
    let Some(under) = hit.and_then(|hit| app.hit_test(hit)) else {
        return Reading::Unknown;
    };
    probe_ancestors(under, pid).map_or(Reading::Unknown, Reading::Selected)
}

fn safe_role(element: &Element) -> Option<CFString> {
    let [role, subrole] = element.attrs(["AXRole", "AXSubrole"]);
    let role = role?.downcast_into::<CFString>()?;
    let secure = role == "AXSecureTextField"
        || subrole
            .and_then(CFType::downcast_into::<CFString>)
            .is_some_and(|value| value == "AXSecureTextField");
    (!secure).then_some(role)
}

fn is_text_editor(role: &CFString) -> bool {
    *role == "AXTextField"
        || *role == "AXTextArea"
        || *role == "AXComboBox"
        || *role == "AXSearchField"
}

fn probe_ancestors(mut element: Element, pid: u32) -> Option<Sample> {
    for _ in 0..5 {
        if element.pid() != Some(pid) {
            return None;
        }
        let role = safe_role(&element)?;
        if role == "AXWindow" || role == "AXApplication" {
            return None;
        }
        if let Some(sample) = read_selection(&element, &role, false) {
            return Some(sample);
        }
        if is_text_editor(&role) || role == "AXWebArea" {
            break;
        }
        element = element.element("AXParent")?;
    }
    None
}

#[derive(PartialEq)]
struct SelectionKey {
    element: Element,
    range: Option<CFRange>,
    text_hash: u64,
}

#[derive(Clone)]
struct Sample {
    element: Element,
    range: Option<CFRange>,
    bounds_parameter: Option<(&'static str, CFType)>,
    text: String,
    focused: bool,
}

impl Sample {
    fn key(&self) -> SelectionKey {
        let mut hash = DefaultHasher::new();
        self.text.hash(&mut hash);
        SelectionKey {
            element: self.element.clone(),
            range: self.range,
            text_hash: hash.finish(),
        }
    }

    fn anchor(
        &self,
        pointer: Option<PointerInfo>,
        hit: Option<PointerInfo>,
    ) -> Option<PointerInfo> {
        let pointer = if self.focused {
            pointer.or(hit)
        } else {
            hit.or(pointer)
        };
        if let Some((attribute, parameter)) = &self.bounds_parameter {
            if let Some(bounds) = self
                .element
                .parameterized(attribute, parameter)
                .and_then(read_bounds)
            {
                if pointer.is_some_and(|p| {
                    (bounds.x - 24.0..=bounds.x + bounds.width + 24.0).contains(&p.x)
                        && (bounds.y - 24.0..=bounds.y + bounds.height + 24.0).contains(&p.y)
                }) {
                    return pointer;
                }
                return clipwatch::point_at(bounds.x + bounds.width / 2.0, bounds.y)
                    .filter(|point| point.display.is_some())
                    .or(pointer);
            }
        }
        pointer
    }
}

fn read_selection(element: &Element, role: &CFString, focused: bool) -> Option<Sample> {
    let [text, range] = element.attrs(["AXSelectedText", "AXSelectedTextRange"]);
    let range = range.and_then(|value| Some((read_range(&value)?, value)));
    if range
        .as_ref()
        .is_some_and(|(range, _)| range.length > MAX_UTF16)
    {
        return None;
    }
    let range = range.filter(|(range, _)| range.length > 0);
    // Some providers expose AXSelectedText but don't supply a useful range.
    let direct = text
        .and_then(read_text)
        .or_else(|| read_text(element.parameterized("AXStringForRange", &range.as_ref()?.1)?));
    if let Some(text) = direct {
        let (range, bounds_parameter) = match range {
            Some((range, value)) => (Some(range), Some(("AXBoundsForRange", value))),
            None => (None, None),
        };
        return Some(Sample {
            element: element.clone(),
            range,
            bounds_parameter,
            text,
            focused,
        });
    }
    if *role != "AXWebArea" {
        return None;
    }
    let markers = element.attr("AXSelectedTextMarkerRange")?;
    let text = read_text(element.parameterized("AXStringForTextMarkerRange", &markers)?)?;
    Some(Sample {
        element: element.clone(),
        range: None,
        bounds_parameter: Some(("AXBoundsForTextMarkerRange", markers)),
        text,
        focused,
    })
}

fn read_range(value: &CFType) -> Option<CFRange> {
    let range: CFRange = ax_value(
        value,
        AX_VALUE_RANGE,
        CFRange {
            location: 0,
            length: 0,
        },
    )?;
    (range.location >= 0 && range.length >= 0 && range.location.checked_add(range.length).is_some())
        .then_some(range)
}

fn ax_value<T>(value: &CFType, kind: u32, mut out: T) -> Option<T> {
    (value.type_of() == unsafe { AXValueGetTypeID() }
        && unsafe { AXValueGetValue(value.as_CFTypeRef(), kind, (&mut out as *mut T).cast()) != 0 })
    .then_some(out)
}

fn read_text(value: CFType) -> Option<String> {
    let text = value.downcast_into::<CFString>()?;
    let length = text.char_len();
    if !(1..=MAX_UTF16).contains(&length) {
        return None;
    }
    // Refuse ill-formed UTF-16 from a foreign app rather than altering it.
    let mut bytes = vec![0; length as usize * 3];
    let mut written = 0;
    let converted = unsafe {
        CFStringGetBytes(
            text.as_concrete_TypeRef(),
            CFRange {
                location: 0,
                length,
            },
            kCFStringEncodingUTF8,
            0,
            0,
            bytes.as_mut_ptr(),
            bytes.len() as isize,
            &mut written,
        )
    };
    if converted != length || !(0..=bytes.len() as isize).contains(&written) {
        return None;
    }
    bytes.truncate(written as usize);
    let text = String::from_utf8(bytes).ok()?;
    (!text.trim().is_empty() && !text.contains('\0')).then_some(text)
}

#[repr(C)]
#[derive(Default)]
struct Bounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Bounds {
    fn contains(&self, point: &PointerInfo) -> bool {
        (self.x..=self.x + self.width).contains(&point.x)
            && (self.y..=self.y + self.height).contains(&point.y)
    }
}

fn read_bounds(value: CFType) -> Option<Bounds> {
    let bounds = ax_value(&value, AX_VALUE_RECT, Bounds::default())?;
    ([bounds.x, bounds.y, bounds.width, bounds.height]
        .iter()
        .all(|n| n.is_finite())
        && bounds.width > 0.0
        && bounds.height > 0.0)
        .then_some(bounds)
}

fn exact_range(range: Option<CFRange>, text: &str) -> bool {
    range.is_some_and(|range| {
        range.length > 0 && range.length as usize == text.encode_utf16().count()
    })
}

fn multiple_selection(element: &Element) -> bool {
    element
        .attr("AXSelectedTextRanges")
        .and_then(CFType::downcast_into::<CFArray>)
        .is_some_and(|ranges| ranges.len() > 1)
}

fn still_active(system: &Element, request: &Request) -> bool {
    Instant::now() < request.deadline
        && authorized()
        && !secure_input()
        && !clipwatch::is_selecting()
        && clipwatch::mouse_presses() == request.mouse_presses
        && mac::foreground_pid() == Some(request.source.pid)
        && system
            .element("AXFocusedApplication")
            .and_then(|app| app.pid())
            == Some(request.source.pid)
}

fn apply_edit(
    app: &Element,
    system: &Element,
    last: &SelectionKey,
    request: &Request,
) -> Result<Option<Undo>, &'static str> {
    const STALE: &str = "选区已变化，请重新选择文字";
    const UNAVAILABLE: &str = "原应用未提供可用的编辑操作";
    if !request.source.editable || last.range.is_none() || !still_active(system, request) {
        return Err(STALE);
    }
    let focused = focused_el(app, Some(system), request.source.pid)
        .filter(|e| e == &last.element)
        .ok_or(STALE)?;
    let role = safe_role(&focused).ok_or(STALE)?;
    let item = match request.action.menu_key() {
        Some(key) => Some(
            edit_menu_item(app, request.source.pid, key, request.deadline).ok_or(UNAVAILABLE)?,
        ),
        None if request.source.replaceable && focused.settable("AXSelectedText") => None,
        None => return Err(UNAVAILABLE),
    };
    // Everything that taking it back needs is read before the last check, so that nothing slow
    // stands between that check and the edit.
    let place = match (&request.action, last.range) {
        (EditAction::Replace(new), Some(range))
            if !new.is_empty() && focused.settable("AXSelectedTextRange") =>
        {
            Place::read(&focused, range.location, range.length).map(|place| Place {
                total: place.total - range.length + utf16_len(new),
                ..place
            })
        }
        _ => None,
    };
    // The menu lookup can block. Verify exact text, nonempty range, focus and
    // process again immediately before doing anything to the source app.
    let current = read_selection(&focused, &role, true).ok_or(STALE)?;
    if current.range != last.range
        || current.text != request.expected
        || multiple_selection(&focused)
        || focused_el(app, Some(system), request.source.pid).as_ref() != Some(&focused)
        || !still_active(system, request)
        || Instant::now() >= request.deadline
        || clipwatch::mouse_presses() != request.mouse_presses
    {
        return Err(STALE);
    }
    if request
        .clipboard_count
        .is_some_and(|count| mac::clipboard_count() != count)
    {
        return Err("剪贴板已变化，请重试");
    }
    let result = if let Some(item) = item {
        let press = CFString::new("AXPress");
        unsafe { AXUIElementPerformAction(item.raw(), press.as_concrete_TypeRef()) }
    } else if let EditAction::Replace(text) = &request.action {
        focused.set("AXSelectedText", &CFString::new(text).into_CFType())
    } else {
        return Err(UNAVAILABLE);
    };
    if result != 0 {
        return Err("原应用未完成操作，请在原应用里重试");
    }
    let EditAction::Replace(new) = &request.action else {
        return Ok(None);
    };
    // Without knowing the place, or in an app that does not allow selecting it again, it
    // cannot be taken back.
    Ok(place.map(|place| Undo {
        token: request.source.token,
        pid: request.source.pid,
        element: focused,
        old: current.text,
        new: new.clone(),
        place,
        made: Instant::now(),
    }))
}

const NOT_UNDONE: &str = "文字已改动，未撤销";

impl Echo {
    fn new(old: String, new: String) -> Self {
        Self {
            texts: [old, new],
            until: Instant::now() + Duration::from_millis(1500),
        }
    }
}

impl Place {
    fn read(field: &impl Field, at: isize, length: isize) -> Option<Self> {
        let total = field.length()?;
        let end = at.checked_add(length)?;
        let start = (at - BESIDE).max(0);
        let stop = (end + BESIDE).min(total);
        (end <= total).then_some(())?;
        Some(Self {
            at,
            total,
            before: field.units(start, at - start)?,
            after: field.units(end, stop - end)?,
        })
    }
}

/// The input box a replacement went into, as far as taking it back needs it.
trait Field {
    /// The UTF-16 units at this place, if the box can tell without selecting it.
    fn units(&self, at: isize, length: isize) -> Option<Vec<u16>>;
    fn selection(&self) -> Option<(CFRange, String)>;
    fn caret(&self) -> Option<CFRange>;
    /// The length of the whole text.
    fn length(&self) -> Option<isize>;
    fn select(&self, range: CFRange) -> bool;
    fn overwrite(&self, text: &str) -> bool;
}

impl Field for Element {
    fn units(&self, at: isize, length: isize) -> Option<Vec<u16>> {
        if length == 0 {
            return Some(Vec::new());
        }
        let range = range_value(CFRange {
            location: at,
            length,
        })?;
        let text = self
            .parameterized("AXStringForRange", &range)?
            .downcast_into::<CFString>()?;
        // The edges may cut a character in half, so this is not read as a `String`.
        if text.char_len() != length {
            return None;
        }
        let mut units = vec![0; usize::try_from(length).ok()?];
        let whole = CFRange {
            location: 0,
            length,
        };
        unsafe { CFStringGetCharacters(text.as_concrete_TypeRef(), whole, units.as_mut_ptr()) };
        Some(units)
    }

    fn selection(&self) -> Option<(CFRange, String)> {
        let [text, range] = self.attrs(["AXSelectedText", "AXSelectedTextRange"]);
        Some((read_range(&range?)?, read_text(text?)?))
    }

    fn caret(&self) -> Option<CFRange> {
        read_range(&self.attr("AXSelectedTextRange")?)
    }

    fn length(&self) -> Option<isize> {
        let count = self.attr("AXNumberOfCharacters")?;
        isize::try_from(count.downcast_into::<CFNumber>()?.to_i64()?).ok()
    }

    fn select(&self, range: CFRange) -> bool {
        range_value(range).is_some_and(|range| self.set("AXSelectedTextRange", &range) == 0)
    }

    fn overwrite(&self, text: &str) -> bool {
        self.set("AXSelectedText", &CFString::new(text).into_CFType()) == 0
    }
}

fn take_back(
    app: &Element,
    system: &Element,
    undo: &Undo,
    request: &Request,
) -> Result<(), &'static str> {
    let still_there = || {
        undo.pid == request.source.pid
            && still_active(system, request)
            && focused_el(app, Some(system), undo.pid).is_some_and(|e| e == undo.element)
    };
    if !still_there() || safe_role(&undo.element).is_none() {
        return Err(NOT_UNDONE);
    }
    let untouched = || {
        clipwatch::key_presses() == request.key_presses
            && clipwatch::mouse_presses() == request.mouse_presses
    };
    put_back(&undo.element, undo, still_there, untouched)
}

fn utf16_len(text: &str) -> isize {
    text.encode_utf16().count() as isize
}

/// Write `old` over `new`, but only if `new` is still exactly where it was put, with the same
/// text beside it and the same length altogether. Otherwise the selection returns to where it was and no text
/// changes.
fn put_back(
    field: &impl Field,
    Undo {
        old, new, place, ..
    }: &Undo,
    still_there: impl Fn() -> bool,
    untouched: impl Fn() -> bool,
) -> Result<(), &'static str> {
    let range = CFRange {
        location: place.at,
        length: utf16_len(new),
    };
    let stands = || {
        Place::read(field, range.location, range.length).as_ref() == Some(place)
            && field
                .units(range.location, range.length)
                .is_some_and(|units| units.iter().copied().eq(new.encode_utf16()))
    };
    if !stands() {
        return Err(NOT_UNDONE);
    }
    let before = field.caret();
    if !field.select(range) {
        return Err("原应用不支持撤销，可按 ⌘Z");
    }
    let exact = || {
        field
            .selection()
            .is_some_and(|(there, text)| there == range && text == *new)
    };
    // Some apps move the selection a moment later.
    let arrived = (0..12).any(|look| {
        if look > 0 {
            std::thread::sleep(Duration::from_millis(12));
        }
        exact()
    });
    // Asking who is in front takes a while, in which the person may select something else. So
    // the selection is looked at once more, last of all.
    let safe = arrived && still_there() && stands() && exact() && untouched();
    if !safe {
        if let Some(before) = before {
            field.select(before);
        }
        return Err(NOT_UNDONE);
    }
    field
        .overwrite(old)
        .then_some(())
        .ok_or("原应用未完成撤销，可按 ⌘Z")
}

fn range_value(range: CFRange) -> Option<CFType> {
    retained(unsafe { AXValueCreate(AX_VALUE_RANGE, (&range as *const CFRange).cast()) })
}

fn menu_key(value: &CFString, modifiers: i32) -> Option<usize> {
    // AX reports zero bits for Command alone, not for an unmodified key.
    if modifiers != 0 {
        return None;
    }
    [["x", "X"], ["c", "C"], ["v", "V"]]
        .iter()
        .position(|[lower, upper]| *value == *lower || *value == *upper)
}

fn edit_menu_item(app: &Element, pid: u32, desired: usize, deadline: Instant) -> Option<Element> {
    find_edit_item(app, pid, desired, deadline)
        .filter(|(_, enabled)| *enabled)
        .map(|(item, _)| item)
}

/// A Cut, Copy or Paste menu item and whether it is enabled.
fn find_edit_item(
    app: &Element,
    pid: u32,
    desired: usize,
    deadline: Instant,
) -> Option<(Element, bool)> {
    let bar = app.element("AXMenuBar")?;
    let mut menus = bar.children(16);
    // Try the normal Edit position before searching the other menus. Use the
    // standard Cut/Copy/Paste group, not localized text or arbitrary submenus.
    if menus.len() > 2 {
        menus.swap(0, 2);
    }
    for heading in menus {
        if Instant::now() >= deadline || mac::foreground_pid() != Some(pid) {
            return None;
        }
        let Some(menu) = heading.children(1).into_iter().next() else {
            continue;
        };
        let mut count = [0u8; 3];
        let mut found = None;
        for item in menu.children(48) {
            if Instant::now() >= deadline {
                return None;
            }
            let [key, modifiers, enabled] =
                item.attrs(["AXMenuItemCmdChar", "AXMenuItemCmdModifiers", "AXEnabled"]);
            let Some(key) = key.and_then(CFType::downcast_into::<CFString>) else {
                continue;
            };
            let Some(modifiers) = modifiers
                .and_then(CFType::downcast_into::<CFNumber>)
                .and_then(|n| n.to_i32())
            else {
                continue;
            };
            let Some(index) = menu_key(&key, modifiers) else {
                continue;
            };
            count[index] += 1;
            if index == desired && item.pid() == Some(pid) {
                found = Some((item, enabled.and_then(flag) == Some(true)));
            }
        }
        if count == [1, 1, 1] {
            return found;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_waits_for_the_selection_to_settle_and_does_not_repeat() {
        let mut tracker = Settled::default();
        assert!(!tracker.observe(Some("hel")));
        assert!(!tracker.observe(Some("hello")));
        tracker.interrupt();
        assert!(!tracker.observe(Some("hello")));
        assert!(tracker.observe(Some("hello")));
        assert!(!tracker.observe(Some("hello")));
    }

    #[test]
    fn a_clear_allows_reselecting_the_same_text() {
        let mut tracker = Settled::default();
        assert!(!tracker.observe(Some(1)));
        assert!(tracker.observe(Some(1)));
        assert!(!tracker.observe(None));
        assert!(tracker.observe(None));
        assert!(!tracker.observe(Some(1)));
        assert!(tracker.observe(Some(1)));
    }

    #[test]
    fn clearing_access_drops_the_active_selection_and_pending_sample() {
        let mut tracker = Settled::default();
        tracker.observe(Some(1));
        tracker.observe(Some(1));
        tracker.observe(Some(2));
        assert!(tracker.clear());
        assert!(!tracker.observe(Some(2)));
        assert!(!tracker.clear());
        assert!(!tracker.observe(Some(2)));
    }

    #[test]
    fn looks_are_quick_only_right_after_the_button_comes_up() {
        let ms = |age, waiting, idle| pace(age, waiting, idle).as_millis();
        assert!((39..=42).contains(&ms(0.0, false, 0.0)));
        assert_eq!(ms(0.041, true, 0.0), 35);
        assert_eq!(ms(0.2, false, 0.2), 50);
        assert_eq!(ms(0.5, false, 0.5), 95);
        assert_eq!(ms(5.0, true, 5.0), 320);
        assert_eq!(ms(60.0, false, 60.0), 800);
        assert_eq!(ms(f64::INFINITY, false, 60.0), 800);
    }

    /// An input box that keeps its text here instead of in another app.
    struct Page {
        text: std::cell::RefCell<Vec<u16>>,
        selected: std::cell::Cell<(usize, usize)>,
        tells: bool,
    }

    impl Page {
        fn new(text: &str, caret: usize, tells: bool) -> Self {
            Self {
                text: std::cell::RefCell::new(text.encode_utf16().collect()),
                selected: std::cell::Cell::new((caret, 0)),
                tells,
            }
        }

        fn part(&self, at: usize, length: usize) -> Option<String> {
            String::from_utf16(self.text.borrow().get(at..at + length)?).ok()
        }

        fn text(&self) -> String {
            String::from_utf16(&self.text.borrow()).unwrap()
        }
    }

    impl Field for Page {
        fn units(&self, at: isize, length: isize) -> Option<Vec<u16>> {
            let (at, length) = (at as usize, length as usize);
            let units = self.text.borrow().get(at..at + length)?.to_vec();
            self.tells.then_some(units)
        }

        fn selection(&self) -> Option<(CFRange, String)> {
            let (at, length) = self.selected.get();
            Some((self.caret()?, self.part(at, length)?))
        }

        fn caret(&self) -> Option<CFRange> {
            let (at, length) = self.selected.get();
            Some(CFRange {
                location: at as isize,
                length: length as isize,
            })
        }

        fn length(&self) -> Option<isize> {
            Some(self.text.borrow().len() as isize)
        }

        fn select(&self, range: CFRange) -> bool {
            self.selected
                .set((range.location as usize, range.length as usize));
            true
        }

        fn overwrite(&self, text: &str) -> bool {
            let (at, length) = self.selected.get();
            let text: Vec<u16> = text.encode_utf16().collect();
            self.text.borrow_mut().splice(at..at + length, text);
            true
        }
    }

    /// What is kept after a "hello" at `at` became "HELLO" in this text.
    fn made(text: &str, at: isize) -> Undo {
        Undo {
            token: 1,
            pid: 1,
            element: Element(CFString::new("").into_CFType()),
            old: "hello".into(),
            new: "HELLO".into(),
            place: Place::read(&Page::new(text, 0, true), at, 5).unwrap(),
            made: Instant::now(),
        }
    }

    #[test]
    fn a_replacement_is_taken_back_only_where_it_still_stands() {
        const TEXT: &str = "前🍎 HELLO 后";
        let undo = made(TEXT, 4);
        let yes = || true;
        let page = Page::new(TEXT, 0, true);
        assert_eq!(put_back(&page, &undo, yes, yes), Ok(()));
        assert_eq!(page.text(), "前🍎 hello 后");

        // Edited since, moved by text typed before it, shortened past its end, or changed
        // beside it.
        for changed in [
            "前🍎 HELPO 后",
            "再前🍎 HELLO 后",
            "前🍎 HE",
            "前🍎 HELLO 右",
        ] {
            let page = Page::new(changed, 1, true);
            assert_eq!(put_back(&page, &undo, yes, yes), Err(NOT_UNDONE));
            let after = (page.text(), page.selected.get());
            assert_eq!(after, (changed.to_owned(), (1, 0)));
        }

        // The app or the input box changed, or a key was pressed, while looking.
        for (there, untouched) in [(false, true), (true, false)] {
            let page = Page::new(TEXT, 2, true);
            assert_eq!(
                put_back(&page, &undo, || there, || untouched),
                Err(NOT_UNDONE)
            );
            let after = (page.text(), page.selected.get());
            assert_eq!(after, (TEXT.to_owned(), (2, 0)));
        }

        // Everything was selected while looking.
        let page = Page::new(TEXT, 2, true);
        let select_all = || {
            page.selected.set((0, 11));
            true
        };
        assert_eq!(put_back(&page, &undo, select_all, yes), Err(NOT_UNDONE));
        assert_eq!(page.text(), TEXT);
    }

    #[test]
    fn the_same_word_from_elsewhere_is_not_taken_for_the_replacement() {
        let yes = || true;
        let undo = made("ab HELLO HELLO", 3);
        // The first one is gone. The second has moved into its place, once in a shorter text
        // and once in one that was filled up to the same length.
        for moved in ["ab HELLO", "ab HELLO tail!"] {
            let page = Page::new(moved, 0, true);
            assert_eq!(put_back(&page, &undo, yes, yes), Err(NOT_UNDONE));
            assert_eq!(page.text(), moved);
        }
        // Without a look at the text beside it there is nothing to go by.
        assert_eq!(Place::read(&Page::new("ab HELLO", 0, false), 3, 5), None);
        // The text beside it may begin or end inside a character.
        let long = format!(
            "{}HELLO{}",
            "🍎".repeat(40) + "a",
            "b".to_owned() + &"🍎".repeat(40)
        );
        let undo = made(&long, 81);
        let page = Page::new(&long, 0, true);
        assert_eq!(put_back(&page, &undo, yes, yes), Ok(()));
        assert_eq!(page.text(), long.replace("HELLO", "hello"));
    }

    #[test]
    fn selected_text_conversion_preserves_unicode_and_refuses_invalid_payloads() {
        let convert = |text: &str| read_text(CFString::new(text).into_CFType());
        assert_eq!(
            convert("选中文字 🍎\n next"),
            Some("选中文字 🍎\n next".into())
        );
        assert_eq!(convert(" \t\n"), None);
        assert_eq!(convert("foo\0bar"), None);
        assert_eq!(convert(&"x".repeat(MAX_UTF16 as usize + 1)), None);
        assert_eq!(read_text(CFBoolean::true_value().into_CFType()), None);
    }

    #[test]
    fn external_edits_require_a_range_matching_utf16_length() {
        let range = |length| {
            Some(CFRange {
                location: 9,
                length,
            })
        };
        assert!(exact_range(range(3), "字🍎"));
        assert!(!exact_range(range(2), "字🍎"));
        assert!(!exact_range(range(0), ""));
        assert!(!exact_range(None, "text"));
    }

    #[test]
    fn menu_matching_refuses_paste_special_and_alt_shortcuts() {
        assert_eq!(menu_key(&CFString::new("X"), 0), Some(0));
        assert_eq!(menu_key(&CFString::new("v"), 0), Some(2));
        assert_eq!(menu_key(&CFString::new("V"), 1), None);
        assert_eq!(menu_key(&CFString::new("cc"), 0), None);
    }
}
