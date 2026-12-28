//! Claude Code in the island: its hooks run `topbar --hook`, which hands the event to the running bar through a named
//! pipe. The bar shows what the session does, and a card for a permission request; the answer goes back the same way.
//! No answer (no bar, a full screen game, "In terminal", a timeout) leaves the question to Claude Code's own dialog,
//! which is on screen all along: the first of the two to be answered wins.
pub(crate) mod event;
pub(crate) mod hooks;
pub(crate) mod pipe;
pub(crate) mod sessions;

use std::sync::{Mutex, atomic::AtomicBool, mpsc::Sender};

/// A permission request waiting for a click.
pub(crate) struct Card {
    pub id: u64,
    pub ask: event::Event,
    /// Tick it appeared on screen (0: not drawn yet). "Allow" works only a moment later.
    pub shown: u64,
    /// The card has its full size and the call is neither deceptive nor too long: without that there is no "Allow".
    pub allowable: bool,
    pub reply: Sender<&'static str>,
}

pub(crate) struct Agent {
    pub card: Option<Card>,
    pub sessions: Vec<sessions::Session>,
    /// A line to flash once: "project · done".
    pub notice: Option<String>,
    /// Tick of the last hook event (0: none yet, and nobody asked).
    pub active: u64,
}

pub(crate) static AGENT: Mutex<Agent> = Mutex::new(Agent { card: None, sessions: Vec::new(), notice: None, active: 0 });
/// The island is on and no full screen program has the display: a card can be seen.
pub(crate) static CAN_SHOW: AtomicBool = AtomicBool::new(false);
/// An interrupted session sends no "Stop": its status goes away by itself.
pub(crate) const STALE_MS: u64 = 600_000;
/// A click sooner than this after the card appeared was meant for something else.
pub(crate) const ARM_MS: u64 = 600;

pub(crate) fn lock() -> std::sync::MutexGuard<'static, Agent> {
    AGENT.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the island's critter shows at `now`, over all sessions.
pub(crate) fn mood(now: u64) -> sessions::Mood {
    sessions::mood(&lock().sessions, now)
}

/// How long no session has said anything. Without one yet, from the first time this is asked.
pub(crate) fn quiet(now: u64) -> u64 {
    let mut a = lock();
    if a.active == 0 {
        a.active = now;
    }
    now.saturating_sub(a.active)
}

/// The window a click on the critter goes to (0: none); a finished session it goes to counts as seen.
pub(crate) fn visit(now: u64) -> isize {
    sessions::visit(&mut lock().sessions, now).unwrap_or(0)
}

/// The click on the card: `allow`, `deny`, or "" for the terminal.
pub(crate) fn answer(decision: &'static str, now: u64) {
    let mut a = lock();
    if decision == "allow" && !a.card.as_ref().is_some_and(|c| c.allowable && c.shown != 0 && now >= c.shown + ARM_MS) {
        return;
    }
    if let Some(c) = a.card.take() {
        if !decision.is_empty() {
            sessions::answered(&mut a.sessions, &c.ask, now);
        }
        let _ = c.reply.send(decision);
    }
}

/// Has an unelevated copy write the hooks, and waits a moment so the switch shows what came of it.
pub(crate) fn switch(on: bool) {
    let Ok(exe) = std::env::current_exe() else { return };
    if winrust_common::launch::executable_args(&exe, &["--claude-hooks", if on { "on" } else { "off" }]) {
        for _ in 0..40 {
            if hooks::installed() == on {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}

/// The command lines of the hooks; true when `argv` was one of them and there is no bar to start.
pub(crate) fn command_line(argv: &[String]) -> bool {
    // `topbar --hook`: Claude Code's hook, run for every event: first, and nothing else
    if argv.get(1).is_some_and(|a| a == "--hook") {
        pipe::hook();
        return true;
    }
    // `topbar --claude-hooks on|off`: run with the user's rights by the settings window and the uninstaller
    if argv.get(1).is_some_and(|a| a == "--claude-hooks") {
        let exe = std::env::current_exe().ok().filter(|_| argv.get(2).is_some_and(|a| a == "on"));
        let done = hooks::path().ok_or_else(|| "USERPROFILE is not set".to_string()).and_then(|p| hooks::write(&p, exe.as_deref().and_then(|e| e.to_str())));
        if let Err(e) = done {
            unsafe { crate::MessageBoxW(std::ptr::null_mut(), crate::wide(&e).as_ptr(), crate::wide("topbar").as_ptr(), 0x30) };
            std::process::exit(1);
        }
        return true;
    }
    false
}
