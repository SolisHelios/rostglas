//! topbar: the island's dot while an app uses the camera (green) or the microphone (orange), from what Windows itself
//! notes down for its privacy settings (CapabilityAccessManager\ConsentStore). Only read.

use super::*;
use winrust_common::reg;

pub(super) const ROOM: f32 = 12.0; // the pill at rest is this much wider for it, logical px

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Dot {
    Camera,
    Mic,
}

thread_local! {
    static SEEN: Cell<(u64, Option<Dot>)> = const { Cell::new((0, None)) }; // when it was last read, and what
    static SHOWN: Cell<Option<Dot>> = const { Cell::new(None) }; // the dot of the island as it is now
}

/// A REG_QWORD (type 11) among a key's values.
fn qword(values: &[(String, u32, Vec<u8>)], name: &str) -> Option<u64> {
    let v = values.iter().find(|v| v.1 == 11 && v.0.eq_ignore_ascii_case(name))?;
    <[u8; 8]>::try_from(v.2.as_slice()).ok().map(u64::from_le_bytes)
}

/// Started and not stopped yet.
pub(super) fn in_use(values: &[(String, u32, Vec<u8>)]) -> bool {
    qword(values, "LastUsedTimeStart").is_some_and(|t| t != 0) && qword(values, "LastUsedTimeStop") == Some(0)
}

/// Is any app on it: the store apps' keys, and one level further down those of ordinary programs.
fn used(capability: &str) -> bool {
    let root = format!(r"HKCU\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\{capability}");
    let plain = format!(r"{root}\NonPackaged");
    let store = reg::subkeys(&root).into_iter().filter(|k| k != "NonPackaged").map(|k| format!(r"{root}\{k}"));
    let others = reg::subkeys(&plain).into_iter().map(|k| format!(r"{plain}\{k}"));
    store.chain(others).any(|k| in_use(&reg::values(&k)))
}

/// From the island's timer: looks at most every two seconds; a change is drawn at the next step.
pub(super) fn tick(t: u64) {
    let (at, old) = SEEN.get();
    if !on() || (at != 0 && t.saturating_sub(at) < 2000) {
        return;
    }
    let new = if used("webcam") {
        Some(Dot::Camera)
    } else if used("microphone") {
        Some(Dot::Mic)
    } else {
        None
    };
    SEEN.set((t, new));
    if new != old {
        ST.with_borrow_mut(|s| s.dirty = true);
    }
}

/// The island takes `size` now: says which dot it carries. Changes, cards and Claude Code's line have none.
pub(super) fn place(size: Size) -> Option<Dot> {
    let dot = SEEN.get().1.filter(|_| !matches!(size, Size::Hud | Size::Agent | Size::Card));
    SHOWN.set(dot);
    dot
}

pub(super) fn shown() -> Option<Dot> {
    SHOWN.get()
}

pub(super) unsafe fn paint(dc: HDC, cx: i32, cy: i32, dot: Dot) {
    let d = sc(6);
    let c = match dot {
        Dot::Camera => rgb(48, 209, 88),
        Dot::Mic => rgb(255, 159, 10),
    };
    round_fill(dc, RECT { left: cx - d / 2, top: cy - d / 2, right: cx - d / 2 + d, bottom: cy - d / 2 + d }, c, d as f32);
}
