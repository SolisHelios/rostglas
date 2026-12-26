//! What each Claude Code session is at, from its hooks: the island's critter shows the most urgent. No Windows calls.
use super::STALE_MS;
use super::event::{self, Event};
use serde_json::Value;

/// In rising order of what the critter shows when the sessions differ.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Mood {
    #[default]
    Idle,
    Done,
    Working,
    Asking,
}

const DONE_MS: u64 = 300_000;
/// An unanswered question.
const ASK_MS: u64 = 3_600_000;

pub(crate) struct Session {
    id: String,
    /// Tick of its last event.
    at: u64,
    done: bool,
    /// Its terminal's window (0: unknown).
    window: isize,
    /// The calls that wait for the user: tool and input.
    asks: Vec<(String, Value)>,
}

impl Session {
    fn mood(&self, now: u64) -> Mood {
        let (mood, life) = if !self.asks.is_empty() {
            (Mood::Asking, ASK_MS)
        } else if self.done {
            (Mood::Done, DONE_MS)
        } else {
            (Mood::Working, STALE_MS)
        };
        if now.saturating_sub(self.at) < life { mood } else { Mood::Idle }
    }

    /// The call ran or was answered. A question comes back with the answers in its input: its name alone tells it.
    fn settle(&mut self, tool: &str, input: &Value) {
        self.asks.retain(|(t, i)| t != tool || (event::answerable(tool) && i != input));
    }
}

pub(crate) fn mood(sessions: &[Session], now: u64) -> Mood {
    sessions.iter().map(|s| s.mood(now)).max().unwrap_or_default()
}

pub(crate) fn note(sessions: &mut Vec<Session>, e: &Event, now: u64) {
    sessions.retain(|s| s.mood(now) != Mood::Idle && !(e.name == "SessionEnd" && s.id == e.session));
    if !matches!(e.name.as_str(), "UserPromptSubmit" | "PreToolUse" | "PermissionRequest" | "PostToolUse" | "PostToolUseFailure" | "Stop") {
        return;
    }
    let i = sessions.iter().position(|s| s.id == e.session).unwrap_or_else(|| {
        sessions.push(Session { id: e.session.clone(), at: now, done: false, window: 0, asks: Vec::new() });
        sessions.len() - 1
    });
    let s = &mut sessions[i];
    (s.at, s.done) = (now, e.name == "Stop");
    if e.window != 0 {
        s.window = e.window;
    }
    match e.name.as_str() {
        "UserPromptSubmit" | "Stop" => s.asks.clear(),
        "PermissionRequest" => s.asks.push((e.tool.clone(), e.input.clone())),
        "PreToolUse" if !event::answerable(&e.tool) => s.asks.push((e.tool.clone(), e.input.clone())),
        "PostToolUse" | "PostToolUseFailure" => s.settle(&e.tool, &e.input),
        _ => {}
    }
}

/// The session a click on the critter goes to: one that asks before a finished one before one at work, among equals
/// the newest. Gives its window (0: unknown); a finished one then counts as seen. None without such a session.
pub(crate) fn visit(sessions: &mut Vec<Session>, now: u64) -> Option<isize> {
    let rank = |m: Mood| match m {
        Mood::Asking => 3,
        Mood::Done => 2,
        Mood::Working => 1,
        Mood::Idle => 0,
    };
    let (i, mood) = sessions.iter().map(|s| s.mood(now)).enumerate().filter(|&(_, m)| m != Mood::Idle).max_by_key(|&(i, m)| (rank(m), sessions[i].at))?;
    let window = sessions[i].window;
    if mood == Mood::Done {
        sessions.remove(i);
    }
    Some(window)
}

/// The card's "Allow" or "Deny": that call waits no more (a denied one sends no "PostToolUse").
pub(crate) fn answered(sessions: &mut [Session], call: &Event, now: u64) {
    if let Some(s) = sessions.iter_mut().find(|s| s.id == call.session) {
        s.settle(&call.tool, &call.input);
        s.at = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_beats_work_and_only_its_own_call_ends_it() {
        let e = |name: &str, session: &str, tool: &str, input: &str| Event { name: name.into(), session: session.into(), project: "p".into(), tool: tool.into(), input: serde_json::json!(input), window: 0 };
        let mut all = Vec::new();
        note(&mut all, &e("Stop", "a", "", ""), 0);
        assert_eq!((mood(&all, 1), mood(&all, DONE_MS)), (Mood::Done, Mood::Idle));
        note(&mut all, &e("UserPromptSubmit", "b", "", ""), 1);
        assert_eq!((mood(&all, 2), mood(&all, STALE_MS + 1)), (Mood::Working, Mood::Idle));
        note(&mut all, &e("PermissionRequest", "b", "Bash", "ls"), 2);
        note(&mut all, &e("PostToolUse", "b", "Read", "x"), 3); // a call running beside it
        note(&mut all, &e("PreToolUse", "a", "Bash", "y"), 3); // another session at work
        assert_eq!(mood(&all, 4), Mood::Asking);
        note(&mut all, &e("PostToolUse", "b", "Bash", "ls"), 4);
        assert_eq!(mood(&all, 5), Mood::Working);
        note(&mut all, &e("PreToolUse", "b", "AskUserQuestion", "which?"), 5);
        assert_eq!(mood(&all, 6), Mood::Asking);
        note(&mut all, &e("PostToolUse", "b", "AskUserQuestion", "which? this one"), 6);
        assert_eq!(mood(&all, 7), Mood::Working);
        let rm = e("PermissionRequest", "b", "Bash", "rm");
        note(&mut all, &rm, 7);
        assert_eq!((mood(&all, 8), mood(&all, 7 + ASK_MS)), (Mood::Asking, Mood::Idle));
        answered(&mut all, &rm, 8);
        assert_eq!(mood(&all, 9), Mood::Working);
        note(&mut all, &e("SessionEnd", "a", "", ""), 9);
        note(&mut all, &e("SessionEnd", "b", "", ""), 9);
        assert!(all.is_empty());
    }

    #[test]
    fn a_click_goes_to_the_question_then_the_finished_then_the_newest_at_work() {
        let e = |name: &str, session: &str, window: isize| Event { name: name.into(), session: session.into(), window, ..Event::default() };
        let mut all = Vec::new();
        assert_eq!(visit(&mut all, 0), None);
        for (at, (name, session, window)) in [("UserPromptSubmit", "a", 1), ("Stop", "b", 2), ("UserPromptSubmit", "c", 3), ("PermissionRequest", "d", 4)].into_iter().enumerate() {
            note(&mut all, &e(name, session, window), at as u64);
        }
        assert_eq!(visit(&mut all, 4), Some(4));
        note(&mut all, &e("SessionEnd", "d", 0), 5);
        assert_eq!(visit(&mut all, 6), Some(2));
        assert_eq!(visit(&mut all, 7), Some(3)); // the finished one is seen: now the newest at work
        assert_eq!(mood(&all, 7), Mood::Working);
    }
}
