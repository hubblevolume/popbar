//! Recovering from an outdated answer about the Accessibility permission.
//!
//! macOS remembers its first answer inside each process. If the permission service was
//! overloaded when the app started, as can happen right after login, that answer is "no" and
//! stays "no" until the app restarts, although the switch in System Settings is on. macOS then
//! does not show its prompt either. A new process gets a fresh answer, so ask through one, and
//! start the app again if only this process is wrong.

use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};

/// Makes the program answer with its exit code and do nothing else.
pub const STATUS_ARG: &str = "--accessibility-status";
/// Not zero: a copy that does not know the argument must not count as a yes.
const GRANTED: i32 = 73;
const RESTARTED: &str = "--access-restart";
const RESTARTED_SHOWN: &str = "--access-restart=settings";

/// When to look without being asked, counted from the start of the app.
const LOOKS: [u64; 4] = [5, 20, 60, 180];

/// How this process was started by `restart`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Restarted {
    /// By itself.
    Quietly,
    /// The person had asked for the permission in the settings.
    FromSettings,
}

pub fn restarted(arg: &str) -> Option<Restarted> {
    match arg {
        RESTARTED => Some(Restarted::Quietly),
        RESTARTED_SHOWN => Some(Restarted::FromSettings),
        _ => None,
    }
}

pub fn answer_and_exit() -> ! {
    std::process::exit(if crate::selectionwatch::authorized() {
        GRANTED
    } else {
        1
    })
}

fn granted_to_a_new_process() -> bool {
    std::env::current_exe()
        .and_then(|exe| {
            Command::new(exe)
                .arg(STATUS_ARG)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
        })
        .is_ok_and(|status| status.code() == Some(GRANTED))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Answer {
    pub granted: bool,
    /// The person pressed the button, so something has to happen.
    pub asked: bool,
}

pub struct Access {
    since: Instant,
    /// Looks already made without being asked.
    looks: usize,
    asked: bool,
    running: Option<Receiver<bool>>,
}

impl Access {
    /// A copy that was restarted for this does not look again by itself, so it cannot loop.
    pub fn new(restarted: bool) -> Self {
        Self {
            since: Instant::now(),
            looks: if restarted { LOOKS.len() } else { 0 },
            asked: false,
            running: None,
        }
    }

    pub fn ask(&mut self, ctx: &egui::Context) {
        self.asked = true;
        self.look(ctx);
    }

    fn look(&mut self, ctx: &egui::Context) {
        if self.running.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        self.running = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(granted_to_a_new_process());
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        });
    }

    /// `wanted` is whether the permission is needed and this process believes it is missing.
    pub fn poll(&mut self, ctx: &egui::Context, wanted: bool) -> Option<Answer> {
        if let Some(running) = &self.running {
            let granted = match running.try_recv() {
                Ok(granted) => granted,
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => false,
            };
            self.running = None;
            let asked = std::mem::take(&mut self.asked);
            return Some(Answer { granted, asked });
        }
        if wanted {
            if let Some(wait) = self.due(self.since.elapsed()) {
                if wait.is_zero() {
                    self.looks += 1;
                    self.look(ctx);
                } else {
                    ctx.request_repaint_after(wait);
                }
            }
        }
        None
    }

    /// How long until the next look; none when all have been made.
    fn due(&self, elapsed: Duration) -> Option<Duration> {
        let next = LOOKS.get(self.looks)?;
        Some(Duration::from_secs(*next).saturating_sub(elapsed))
    }
}

fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    (macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && bundle.extension()? == "app")
        .then(|| bundle.to_path_buf())
}

/// Have the app opened again once this process has gone. The caller then quits. False when
/// this is not an app bundle, or the helper did not start.
pub fn restart(shown: bool) -> bool {
    let Some(bundle) = std::env::current_exe().ok().as_deref().and_then(bundle_of) else {
        return false;
    };
    // The paths are arguments, never part of the script. It gives up after a minute, so a copy
    // that could not quit is not brought to the front later on.
    const SCRIPT: &str = "n=0; while kill -0 \"$1\" 2>/dev/null; do \
        n=$((n+1)); [ $n -gt 300 ] && exit 1; sleep 0.2; done; \
        if [ \"$3\" = \"--access-restart\" ]; then exec /usr/bin/open -g \"$2\" --args \"$3\"; \
        else exec /usr/bin/open \"$2\" --args \"$3\"; fi";
    Command::new("/bin/sh")
        .args(["-c", SCRIPT, "sh"])
        .arg(std::process::id().to_string())
        .arg(bundle)
        .arg(if shown { RESTARTED_SHOWN } else { RESTARTED })
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // Its own group: the system ends the group of an app that quits.
        .process_group(0)
        .spawn()
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_are_spread_out_and_end() {
        let mut access = Access::new(false);
        assert_eq!(access.due(Duration::ZERO), Some(Duration::from_secs(5)));
        assert_eq!(access.due(Duration::from_secs(9)), Some(Duration::ZERO));
        access.looks = 1;
        assert_eq!(
            access.due(Duration::from_secs(9)),
            Some(Duration::from_secs(11))
        );
        access.looks = LOOKS.len();
        assert_eq!(access.due(Duration::from_secs(9999)), None);
    }

    #[test]
    fn a_restarted_copy_only_looks_when_asked() {
        let access = Access::new(true);
        assert_eq!(access.due(Duration::from_secs(9999)), None);
        assert_eq!(restarted(RESTARTED), Some(Restarted::Quietly));
        assert_eq!(restarted(RESTARTED_SHOWN), Some(Restarted::FromSettings));
        assert_eq!(restarted("--screenshot"), None);
    }

    #[test]
    fn an_answer_says_whether_the_person_asked() {
        let ctx = egui::Context::default();
        let mut access = Access::new(false);
        for (asked, granted) in [(false, true), (true, false)] {
            let (tx, rx) = channel();
            access.running = Some(rx);
            access.asked = asked;
            assert_eq!(access.poll(&ctx, true), None);
            tx.send(granted).unwrap();
            assert_eq!(access.poll(&ctx, true), Some(Answer { granted, asked }));
            assert!(!access.asked);
        }
    }

    #[test]
    fn only_a_real_bundle_can_be_opened_again() {
        assert_eq!(
            bundle_of(Path::new("/Applications/Shizi.app/Contents/MacOS/Shizi")),
            Some(PathBuf::from("/Applications/Shizi.app"))
        );
        assert_eq!(bundle_of(Path::new("/x/target/debug/popbar")), None);
    }
}
