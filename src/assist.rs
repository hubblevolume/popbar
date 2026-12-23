//! The answer to one AI command: its request, its native panel and the panel's buttons.

use crate::ai::{Command, Key, Outcome, Progress, Provider, Run, LONG_TEXT};
use crate::bar::BarColors;
use crate::selectionwatch::Source;
use crate::textops::Count;
use egui::{Pos2, Rect};
use std::ffi::{c_char, c_void, CString};
use std::marker::PhantomData;
use std::ptr::NonNull;
use std::rc::Rc;
use std::time::{Duration, Instant};

const WIDTH: f32 = 380.0;
const MAX_HEIGHT: f32 = 360.0;
/// About thirty updates a second read as steady typing.
const FRAME: Duration = Duration::from_millis(33);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Click {
    Close,
    Replace,
    Copy,
    Retry,
    Stop,
    Send,
    Settings,
    /// Another command for the same text, by its place in the job's list.
    Command(usize),
}

/// Codes from here on are commands.
const COMMANDS: i32 = 100;

impl Click {
    const ALL: [Self; 7] = [
        Self::Close,
        Self::Replace,
        Self::Copy,
        Self::Retry,
        Self::Stop,
        Self::Send,
        Self::Settings,
    ];

    fn code(self) -> i32 {
        match self {
            Self::Command(index) => COMMANDS + index as i32,
            _ => Self::ALL.iter().position(|c| *c == self).unwrap_or(0) as i32,
        }
    }

    fn from_code(code: i32) -> Option<Self> {
        if code >= COMMANDS {
            return Some(Self::Command((code - COMMANDS) as usize));
        }
        Self::ALL.get(usize::try_from(code).ok()?).copied()
    }
}

/// How a copy or replacement went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Report {
    Copied,
    Replaced,
    Failed,
}

/// Where an answer stands. Keep in sync with result_panel.h.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Asking,
    Waiting,
    Writing,
    Done,
    Problem,
}

/// What the app has to do with a finished answer.
#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    Copy(String),
    /// Show the interface with this id, where the failed answer came from, in the settings.
    Settings(String),
    Replace {
        source: Source,
        expected: String,
        text: String,
    },
}

/// Everything needed to ask, and to ask again.
pub struct Job {
    pub provider: Provider,
    pub command: Command,
    /// Every command, to switch between without selecting the text again.
    pub commands: Vec<Command>,
    pub text: String,
    pub source: Option<Source>,
    /// The text comes from the clipboard and has not been on screen: show it before sending.
    pub unseen: bool,
}

struct Session {
    job: Job,
    colors: BarColors,
    run: Option<Run>,
    shown: Progress,
    pushed: Option<Instant>,
    note: Option<String>,
    replacing: bool,
    closes: Option<Instant>,
}

#[derive(Default)]
pub struct Assist {
    panel: Option<Panel>,
    session: Option<Session>,
}

#[derive(Debug, PartialEq, Eq)]
struct Button {
    title: &'static str,
    click: Click,
    enabled: bool,
    primary: bool,
}

/// What the panel says in each state; separate from the window so it can be tested.
struct View {
    text: String,
    note: String,
    dim: bool,
    phase: Phase,
    buttons: Vec<Button>,
}

fn view(job: &Job, progress: &Progress, sent: bool, note: Option<&str>, replacing: bool) -> View {
    let button = |title, click, enabled, primary| Button {
        title,
        click,
        enabled,
        primary,
    };
    if !sent {
        let count = job.text.chars().count();
        if job.unseen && count <= LONG_TEXT {
            const PREVIEW: usize = 200;
            let mut start: String = job.text.trim().chars().take(PREVIEW).collect();
            if job.text.trim().chars().count() > PREVIEW {
                start.push('…');
            }
            return View {
                text: format!("要发送刚拷贝的这段文字吗？\n\n{start}"),
                note: format!("共 {count} 个字符"),
                dim: false,
                phase: Phase::Asking,
                buttons: vec![
                    button("取消", Click::Close, true, false),
                    button("发送", Click::Send, true, true),
                ],
            };
        }
        return View {
            text: format!(
                "选中的文字较长，共 {count} 个字符。\n会全部发送到 {}，可能产生较多费用。",
                job.provider.destination()
            ),
            note: String::new(),
            dim: true,
            phase: Phase::Asking,
            buttons: vec![
                button("取消", Click::Close, true, false),
                button("仍要发送", Click::Send, true, true),
            ],
        };
    }
    let running = progress.outcome.is_none();
    let has_text = !progress.text.is_empty();
    let problem = match &progress.outcome {
        Some(Outcome::Failed(error)) => Some(error.as_str()),
        Some(Outcome::Refused) => Some("服务商拒绝处理这段文字"),
        Some(Outcome::Truncated) => Some("结果不完整：达到了长度上限"),
        Some(Outcome::Interrupted) => Some("结果不完整：连接中断"),
        Some(Outcome::Cancelled) if !has_text => Some("已停止"),
        _ => None,
    };
    let mut text = progress.text.clone();
    if let Some(problem) = problem {
        if has_text {
            text.push_str("\n\n— ");
        }
        text.push_str(problem);
    }
    let note = match note {
        Some(note) => note.to_owned(),
        None if running && has_text => "正在生成…".into(),
        None if running && progress.thinking => "思考中…".into(),
        None if running => "等待回应…".into(),
        None if progress.outcome == Some(Outcome::Cancelled) && has_text => "已停止".into(),
        None if has_text => format!("{} 字", Count::of(&progress.text).words),
        None => String::new(),
    };
    // Half an answer must not overwrite the original.
    let whole = progress.outcome == Some(Outcome::Complete);
    let editable = job.source.is_some_and(|s| s.editable || s.replaceable);
    let failed = matches!(progress.outcome, Some(Outcome::Failed(_)));
    let mut buttons = if failed && !has_text {
        // Most failures are a key, a model name or an address: go straight there.
        vec![button("接口设置", Click::Settings, true, true)]
    } else {
        let replace = whole && editable && !replacing;
        vec![
            button("替换", Click::Replace, replace, true),
            button("拷贝", Click::Copy, has_text && !running, false),
        ]
    };
    buttons.push(if running {
        button("停止", Click::Stop, true, false)
    } else {
        button("重试", Click::Retry, !replacing, false)
    });
    View {
        text,
        note,
        dim: !has_text,
        phase: match (running, has_text) {
            (true, false) => Phase::Waiting,
            (true, true) => Phase::Writing,
            _ if whole || progress.outcome == Some(Outcome::Cancelled) => Phase::Done,
            _ => Phase::Problem,
        },
        buttons,
    }
}

impl Assist {
    pub fn is_open(&self) -> bool {
        self.session.is_some()
    }

    pub fn close(&mut self) {
        self.session = None; // Dropping the run stops the request.
        if let Some(panel) = &self.panel {
            panel.dismiss();
        }
    }

    /// Show the panel beside `anchor` and send, unless a long text needs a second look.
    pub fn open(
        &mut self,
        ctx: &egui::Context,
        job: Job,
        colors: BarColors,
        anchor: Pos2,
        screen: Option<Rect>,
        gap: f32,
    ) -> bool {
        self.session = None;
        if self.panel.is_none() {
            self.panel = Panel::new(ctx.clone());
        }
        let Some(panel) = &self.panel else {
            return false;
        };
        let ask = job.unseen || job.text.chars().count() > LONG_TEXT;
        let mut session = Session {
            job,
            colors,
            run: None,
            shown: Progress::default(),
            pushed: None,
            note: None,
            replacing: false,
            closes: None,
        };
        if !ask {
            session.send(ctx);
        }
        session.push(panel);
        let (x, edge, upward) = place(anchor, screen, gap);
        panel.show(x, edge, upward);
        self.session = Some(session);
        true
    }

    /// Whether this reply belongs to a replacement the panel asked for.
    pub fn expects(&self, token: u64) -> bool {
        self.session.as_ref().is_some_and(|s| {
            s.replacing && s.job.source.is_some_and(|source| source.token == token)
        })
    }

    /// Where the text of the open answer came from.
    pub fn source(&self) -> Option<Source> {
        self.session.as_ref()?.job.source
    }

    /// Say how a copy or replacement went. A replaced original closes the panel shortly after.
    pub fn report(&mut self, note: &str, report: Report, now: Instant) {
        if let (Some(session), Some(panel)) = (&mut self.session, &self.panel) {
            match report {
                Report::Copied => panel.confirm(Click::Copy),
                Report::Replaced => panel.confirm(Click::Replace),
                Report::Failed => {}
            }
            session.note = Some(note.to_owned());
            session.replacing = false;
            session.closes = (report == Report::Replaced).then(|| now + Duration::from_millis(900));
            session.pushed = None;
        }
    }

    pub fn poll(&mut self, ctx: &egui::Context, now: Instant) -> Option<Request> {
        let panel = self.panel.as_ref()?;
        let click = panel.take_click();
        let session = self.session.as_mut()?;
        if session.closes.is_some_and(|at| now >= at) || click == Some(Click::Close) {
            self.close();
            return None;
        }
        if let Some(at) = session.closes {
            ctx.request_repaint_after(at - now);
        }
        let mut request = None;
        match click {
            Some(Click::Send | Click::Retry) => session.send(ctx),
            Some(Click::Command(index)) if !session.replacing && session.closes.is_none() => {
                if let Some(command) = session.job.commands.get(index).cloned() {
                    let same = command.id == session.job.command.id;
                    session.job.command = command;
                    // A long text that has not been approved yet still waits for its answer.
                    if session.run.is_some() && !same {
                        session.send(ctx);
                    }
                    session.pushed = None;
                }
            }
            Some(Click::Settings) => {
                let id = session.job.provider.id.clone();
                self.close();
                return Some(Request::Settings(id));
            }
            Some(Click::Stop) => {
                if let Some(run) = &session.run {
                    run.cancel();
                }
            }
            Some(Click::Copy) => request = Some(Request::Copy(session.shown.text.clone())),
            Some(Click::Replace) => {
                if let Some(source) = session.job.source.filter(|_| !session.replacing) {
                    session.replacing = true;
                    session.pushed = None;
                    request = Some(Request::Replace {
                        source,
                        expected: session.job.text.clone(),
                        text: session.shown.text.clone(),
                    });
                }
            }
            _ => {}
        }
        let progress = session
            .run
            .as_ref()
            .map_or_else(Progress::default, Run::progress);
        if session.pushed.is_none() || progress != session.shown {
            let wait = session
                .pushed
                .map_or(Duration::ZERO, |at| FRAME.saturating_sub(now - at));
            if wait.is_zero() || progress.outcome.is_some() {
                session.shown = progress;
                session.push(panel);
                session.pushed = Some(now);
            } else {
                ctx.request_repaint_after(wait);
            }
        }
        request
    }
}

impl Session {
    fn send(&mut self, ctx: &egui::Context) {
        let ctx = ctx.clone();
        self.run = Some(Run::start(
            self.job.provider.clone(),
            Key::Saved,
            self.job.command.prompt.clone(),
            self.job.text.clone(),
            move || ctx.request_repaint_of(egui::ViewportId::ROOT),
        ));
        self.shown = Progress::default();
        self.note = None;
        self.replacing = false;
        self.pushed = None;
    }

    fn push(&self, panel: &Panel) {
        let view = view(
            &self.job,
            &self.shown,
            self.run.is_some(),
            self.note.as_deref(),
            self.replacing,
        );
        let provider = &self.job.provider;
        let destination = format!("发送到 {} · {}", provider.destination(), provider.model);
        panel.update(
            &self.job,
            &destination,
            &view,
            &self.colors,
            !self.replacing,
        );
    }
}

/// Below the selection when a full-height panel fits there, otherwise above it. The side
/// next to the selection is the one that stays put.
fn place(anchor: Pos2, screen: Option<Rect>, gap: f32) -> (f32, f32, bool) {
    let left = anchor.x - WIDTH / 2.0;
    let Some(screen) = screen else {
        return (left, anchor.y + gap, false);
    };
    let margin = 6.0;
    let x = left.clamp(
        screen.left() + margin,
        (screen.right() - WIDTH - margin).max(screen.left() + margin),
    );
    let below = screen.bottom() - margin - (anchor.y + gap);
    let above = anchor.y - gap - (screen.top() + margin);
    if below >= MAX_HEIGHT {
        (x, anchor.y + gap, false)
    } else if above >= MAX_HEIGHT {
        (x, anchor.y - gap, true)
    } else {
        let top = (screen.bottom() - margin - MAX_HEIGHT).max(screen.top() + margin);
        (x, top, false)
    }
}

// ---------------------------------------------------------------------------
// Native panel
// ---------------------------------------------------------------------------

#[repr(C)]
struct NativeButton {
    title: *const c_char,
    command: i32,
    enabled: u32,
    primary: u32,
}

#[repr(C)]
struct NativeContent {
    title: *const c_char,
    destination: *const c_char,
    text: *const c_char,
    note: *const c_char,
    background: u32,
    border: u32,
    foreground: u32,
    accent: u32,
    accent_text: u32,
    material_mode: u32,
    opacity: f64,
    dim: u32,
    phase: u32,
    tabs: *const NativeButton,
    tab_count: usize,
}

extern "C" {
    fn pb_result_create(wake: extern "C" fn(*mut c_void), context: *mut c_void) -> *mut c_void;
    fn pb_result_destroy(handle: *mut c_void);
    fn pb_result_show(handle: *mut c_void, x: f64, edge: f64, upward: u32);
    fn pb_result_update(
        handle: *mut c_void,
        content: *const NativeContent,
        buttons: *const NativeButton,
        count: usize,
    );
    fn pb_result_confirm(handle: *mut c_void, command: i32);
    fn pb_result_dismiss(handle: *mut c_void);
    fn pb_result_take_click(handle: *mut c_void) -> i32;
}

struct Panel {
    handle: NonNull<c_void>,
    _context: Box<egui::Context>,
    _main_thread: PhantomData<Rc<()>>,
}

fn c(text: &str) -> CString {
    CString::new(text.replace('\0', "")).unwrap_or_default()
}

impl Panel {
    fn new(ctx: egui::Context) -> Option<Self> {
        let mut context = Box::new(ctx);
        let pointer = std::ptr::from_mut(context.as_mut()).cast();
        let handle = NonNull::new(unsafe { pb_result_create(crate::mac::wake_egui, pointer) })?;
        Some(Self {
            handle,
            _context: context,
            _main_thread: PhantomData,
        })
    }

    fn update(
        &self,
        job: &Job,
        destination: &str,
        view: &View,
        colors: &BarColors,
        switchable: bool,
    ) {
        let (title, destination) = (c(&job.command.name), c(destination));
        let names: Vec<_> = job
            .commands
            .iter()
            .map(|command| c(&command.name))
            .collect();
        let tabs: Vec<_> = if job.commands.len() > 1 {
            job.commands
                .iter()
                .zip(&names)
                .enumerate()
                .map(|(index, (command, name))| NativeButton {
                    title: name.as_ptr(),
                    command: Click::Command(index).code(),
                    enabled: u32::from(switchable),
                    primary: u32::from(command.id == job.command.id),
                })
                .collect()
        } else {
            Vec::new()
        };
        let (text, note) = (c(&view.text), c(&view.note));
        let titles: Vec<_> = view.buttons.iter().map(|b| c(b.title)).collect();
        let buttons: Vec<_> = view
            .buttons
            .iter()
            .zip(&titles)
            .map(|(button, title)| NativeButton {
                title: title.as_ptr(),
                command: button.click.code(),
                enabled: u32::from(button.enabled),
                primary: u32::from(button.primary),
            })
            .collect();
        let rgba = crate::mac::rgba;
        let content = NativeContent {
            title: title.as_ptr(),
            destination: destination.as_ptr(),
            text: text.as_ptr(),
            note: note.as_ptr(),
            background: rgba(colors.fill),
            border: rgba(colors.stroke),
            foreground: rgba(colors.fg),
            accent: rgba(colors.accent),
            accent_text: rgba(colors.hover_fg),
            material_mode: colors.material_mode,
            opacity: f64::from(colors.opacity),
            dim: u32::from(view.dim),
            phase: view.phase as u32,
            tabs: tabs.as_ptr(),
            tab_count: tabs.len(),
        };
        // The panel copies every string during the call.
        unsafe {
            pb_result_update(
                self.handle.as_ptr(),
                &content,
                buttons.as_ptr(),
                buttons.len(),
            )
        }
    }

    fn show(&self, x: f32, edge: f32, upward: bool) {
        unsafe {
            pb_result_show(
                self.handle.as_ptr(),
                f64::from(x),
                f64::from(edge),
                u32::from(upward),
            )
        }
    }

    fn confirm(&self, click: Click) {
        unsafe { pb_result_confirm(self.handle.as_ptr(), click.code()) }
    }

    fn dismiss(&self) {
        unsafe { pb_result_dismiss(self.handle.as_ptr()) }
    }

    fn take_click(&self) -> Option<Click> {
        Click::from_code(unsafe { pb_result_take_click(self.handle.as_ptr()) })
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        unsafe { pb_result_destroy(self.handle.as_ptr()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(editable: bool) -> Job {
        Job {
            provider: Provider {
                base_url: "https://api.example.com/v1".into(),
                model: "m".into(),
                ..Default::default()
            },
            command: crate::ai::default_commands().remove(0),
            commands: crate::ai::default_commands(),
            text: "原文".into(),
            unseen: false,
            source: Some(Source {
                pid: 1,
                token: 7,
                editable,
                replaceable: false,
            }),
        }
    }

    fn enabled(view: &View) -> Vec<&'static str> {
        let on = view.buttons.iter().filter(|b| b.enabled);
        on.map(|b| b.title).collect()
    }

    #[test]
    fn only_a_whole_answer_may_replace_an_editable_original() {
        let at = |text: &str, outcome| Progress {
            text: text.into(),
            thinking: false,
            outcome,
        };
        let show =
            |editable, progress: &Progress| view(&job(editable), progress, true, None, false);
        let whole = at("好", Some(Outcome::Complete));
        assert_eq!(enabled(&show(true, &whole)), ["替换", "拷贝", "重试"]);
        assert_eq!(enabled(&show(false, &whole)), ["拷贝", "重试"]);
        assert_eq!(enabled(&show(true, &at("好", None))), ["停止"]);
        assert_eq!(show(true, &whole).phase, Phase::Done);
        assert_eq!(show(true, &at("", None)).phase, Phase::Waiting);
        assert_eq!(show(true, &at("好", None)).phase, Phase::Writing);
        for outcome in [
            Outcome::Truncated,
            Outcome::Interrupted,
            Outcome::Cancelled,
            Outcome::Refused,
            Outcome::Failed("出错".into()),
        ] {
            let partial = show(true, &at("好", Some(outcome.clone())));
            assert_eq!(enabled(&partial), ["拷贝", "重试"], "{outcome:?}");
            let failed = matches!(outcome, Outcome::Failed(_));
            let empty = show(true, &at("", Some(outcome)));
            if failed {
                assert_eq!(enabled(&empty), ["接口设置", "重试"]);
            } else {
                assert_eq!(enabled(&empty), ["重试"]);
            }
            assert!(empty.dim && !empty.text.is_empty());
        }
    }

    #[test]
    fn clicks_survive_the_trip_through_the_native_panel() {
        let commands = [Click::Command(0), Click::Command(7)];
        for click in Click::ALL.into_iter().chain(commands) {
            assert_eq!(Click::from_code(click.code()), Some(click));
        }
        assert_eq!(Click::Close.code(), 0);
        assert_eq!(Click::from_code(-1), None);
        assert_eq!(Click::from_code(50), None);
    }

    #[test]
    fn a_long_selection_names_its_destination_before_anything_is_sent() {
        let view = view(&job(true), &Progress::default(), false, None, false);
        assert!(view.text.contains("api.example.com"));
        assert_eq!(enabled(&view), ["取消", "仍要发送"]);
    }

    #[test]
    fn copied_text_is_shown_before_a_shortcut_sends_it() {
        let copied = Job {
            unseen: true,
            source: None,
            ..job(false)
        };
        let view = view(&copied, &Progress::default(), false, None, false);
        assert!(view.text.contains("原文"));
        assert_eq!(enabled(&view), ["取消", "发送"]);
    }

    #[test]
    fn the_panel_opens_on_the_side_with_room_and_stays_on_screen() {
        let screen = Rect::from_min_max(Pos2::new(0.0, 25.0), Pos2::new(1440.0, 900.0));
        let at = |x, y| place(Pos2::new(x, y), Some(screen), 16.0);
        assert_eq!(at(700.0, 200.0), (510.0, 216.0, false));
        assert_eq!(at(700.0, 800.0), (510.0, 784.0, true));
        assert_eq!(at(5.0, 200.0).0, 6.0);
        assert_eq!(at(1435.0, 200.0).0, 1440.0 - WIDTH - 6.0);
        let small = Rect::from_min_max(Pos2::ZERO, Pos2::new(800.0, 500.0));
        let (_, top, upward) = place(Pos2::new(400.0, 250.0), Some(small), 16.0);
        assert!(!upward && top >= 0.0 && top + MAX_HEIGHT <= 500.0);
    }
}
