//! topbar: the pixel critter, on the bar and in the open island: what the Claude Code sessions are at.
use super::*;
use crate::agent::sessions::Mood;

/// 20 x 12 cells: o body, k eye, g check, q question mark, note or z (the text's colour), l laptop, s a spark off its keys,
/// w a sweat drop (laid over a picture, see drops).
type Art = [&'static str; 12];

const SITS: Art = [
    "....................",
    "....................",
    "...oooooooooo.......",
    "...oooooooooo.......",
    "...ookooookoo.......",
    ".ooookooookoooo.....",
    ".oooooooooooooo.....",
    "...oooooooooo.......",
    "...oooooooooo.......",
    "....o.o..o.o........",
    "....o.o..o.o........",
    "....................",
];
const TYPES_UP: Art = [
    "....................",
    "....................",
    "oooooooooo.........l",
    "oooooooooo........ll",
    "ooookoooko..oo....l.",
    "ooookoooko.ooo...ll.",
    "oooooooooooo.....l..",
    "oooooooooo......ll..",
    "oooooooooo......l...",
    ".o.o..o.o..lllllll..",
    ".o.o..o.o..lllllll..",
    "....................",
];
const TYPES_DOWN: Art = [
    "....................",
    "....................",
    "oooooooooo.........l",
    "oooooooooo........ll",
    "ooookoooko........l.",
    "ooookoooko.......ll.",
    "oooooooooo.......l..",
    "oooooooooooo....ll..",
    "oooooooooo.ooo..l...",
    ".o.o..o.o..lllllll..",
    ".o.o..o.o..lllllll..",
    "....................",
];
const TYPES_HARD: Art = [
    "....................",
    "....................",
    "oooooooooo.........l",
    "oooooooooo........ll",
    "ooookoooko...s....l.",
    "ooookoooko.s...s.ll.",
    "oooooooooo.......l..",
    "oooooooooooooo..ll..",
    "oooooooooo...oo.l...",
    ".o.o..o.o..lllllll..",
    ".o.o..o.o..lllllll..",
    "....................",
];
const DONE: Art = [
    "...................g",
    "..................gg",
    "...oooooooooo.g..gg.",
    "...oooooooooo.ggg...",
    "...ookooookoo..g....",
    ".ooookooookoo.oo....",
    ".oooooooooooooo.....",
    "...oooooooooo.......",
    "...oooooooooo.......",
    "....o.o..o.o........",
    "....o.o..o.o........",
    "....................",
];
const ASKS: Art = [
    "...............qqq..",
    "..............q...q.",
    "...oooooooooo.....q.",
    "...oooooooooo....q..",
    "...ookooookoo...q...",
    ".ooookooookoo.......",
    ".oooooooooooo...q...",
    "...ooooooooooooo....",
    "...oooooooooo.......",
    "....o.o..o.o........",
    "....o.o..o.o........",
    "....................",
];

const DANCES_LEFT: Art = [
    "................qq..",
    "................q...",
    ".o.oooooooooo.qq....",
    ".o.oooooooooo.......",
    ".ooookooookoo.......",
    "...ookooookoo.......",
    "...oooooooooooo.....",
    "...oooooooooooo.....",
    "...oooooooooo.......",
    "....o.o..o.o........",
    "....o.o..o.o........",
    "....................",
];
const DANCES_RIGHT: Art = [
    "....................",
    "................qq..",
    "...oooooooooo.o.q...",
    "...oooooooooo.oqq...",
    "...ookooookoooo.....",
    "...ookooookoo.......",
    ".oooooooooooo.......",
    ".oooooooooooo.......",
    "...oooooooooo.......",
    "....o.o..o.o........",
    "....o.o..o.o........",
    "....................",
];
const SLEEPS: Art = [
    "...............qqqq.",
    ".................q..",
    "...oooooooooo...q...",
    "...oooooooooo..qqqq.",
    "...oooooooooo.......",
    ".oookkooookkooo.....",
    ".oooooooooooooo.....",
    "...oooooooooo.......",
    "...oooooooooo.......",
    "....o.o..o.o........",
    "....o.o..o.o........",
    "....................",
];

const SLEEP_MS: u64 = 600_000;

/// What the critter does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Act {
    At(Mood),
    Dances,
    Sleeps,
}

/// The sessions come first. With none of them at anything, music makes it dance and ten quiet minutes send it to sleep.
pub(super) fn act(mood: Mood, music: bool, quiet_ms: u64) -> Act {
    match mood {
        Mood::Idle if music => Act::Dances,
        Mood::Idle if quiet_ms >= SLEEP_MS => Act::Sleeps,
        mood => Act::At(mood),
    }
}

pub(super) fn art(act: Act, frame: usize) -> &'static Art {
    match act {
        Act::At(Mood::Idle) => &SITS,
        Act::At(Mood::Done) => &DONE,
        Act::At(Mood::Asking) => &ASKS,
        Act::At(Mood::Working) => [&TYPES_UP, &TYPES_DOWN, &TYPES_UP, &TYPES_HARD][frame % 4],
        Act::Dances => [&DANCES_LEFT, &DANCES_RIGHT][frame % 2],
        Act::Sleeps => &SLEEPS,
    }
}

/// How many pictures it runs through and how long each stays, in ms, while it moves at all: hammering or dancing.
pub(super) fn pace(act: Act) -> Option<(u64, u32)> {
    let pace = match act {
        Act::At(Mood::Working) => (4, 200),
        Act::Dances => (2, 500),
        _ => return None,
    };
    winrust_common::motion::enabled().then_some(pace)
}

/// Asking and done have their own sign, which matters more than the sweat.
fn sweats(act: Act) -> bool {
    !matches!(act, Act::At(Mood::Asking | Mood::Done))
}

/// Two sweat drops beside the head as (column, row), a row lower in the second picture (`step` 1). Only on empty cells,
/// so notes and z stay readable.
pub(super) fn drops(act: Act, frame: usize, step: usize) -> Vec<(usize, usize)> {
    if !sweats(act) {
        return Vec::new();
    }
    let left = if act == Act::At(Mood::Working) { 11 } else { 1 }; // typing, its head is at the left edge: both drops go right of it
    let art = art(act, frame);
    let cells = [(left, 1), (left, 2), (14, 2), (14, 3)].into_iter().map(|(x, y)| (x, y + step));
    cells.filter(|&(x, y)| art[y].as_bytes()[x] == b'.').collect()
}

/// The act, its picture, and the drops' one while it sweats.
pub(super) fn pose(t: u64) -> (Act, usize, Option<usize>) {
    let music = crate::quick::MEDIA.lock().ok().is_some_and(|m| m.as_ref().is_some_and(|m| m.playing));
    let act = act(crate::agent::mood(t), music, crate::agent::quiet(t));
    // the drops step once a second, as often as the bar looks at rest; without motion they stand still
    let sweat = (sweats(act) && super::ram::short()).then(|| if winrust_common::motion::enabled() { (t / 1000 % 2) as usize } else { 0 });
    (act, pace(act).map_or(0, |(frames, ms)| (t / u64::from(ms) % frames) as usize), sweat)
}

/// From the island's step: another picture is drawn at once. Only a pinned open island is not drawn anyway.
pub(super) fn tick(t: u64) {
    thread_local! { static LAST: Cell<(Act, usize, Option<usize>)> = const { Cell::new((Act::At(Mood::Idle), 0, None)) }; }
    let new = pose(t);
    if LAST.replace(new) != new {
        ST.with_borrow_mut(|s| s.dirty |= s.pinned);
    }
}

/// One cell in the open island, device px: a whole number, so the pixels stay square.
fn block_cell() -> i32 {
    (sc(mixer::BLOCK_H as i32) / 12).max(1)
}

/// Where a click on the critter of the open island counts: the content is `bh` tall, the window `h`.
pub(super) fn slot(w: i32, bh: i32, h: i32) -> Option<(RECT, Btn)> {
    let r = mixer::block(w, bh);
    (r.bottom <= h).then(|| (RECT { right: r.left + sc(12) + 20 * block_cell(), ..r }, Btn::Critter))
}

/// Claude's block under the open island's content: the critter, and right of it the quota.
pub(super) unsafe fn block(dc: HDC, r: RECT, font: HFONT, dim: u32, ink: u32) {
    let d = block_cell();
    paint(dc, r.left + sc(6), (r.top + r.bottom) / 2, d, ink);
    SelectObject(dc, font);
    let at = RECT { left: r.left + sc(16) + 20 * d, right: r.right - sc(6), ..r };
    let Some(q) = quota::quota() else {
        text(dc, "Claude –", at, dim, DT_LEFT);
        return;
    };
    let (mid, [five, week]) = ((r.top + r.bottom) / 2, quota::lines(q, quota::unix()));
    text(dc, &five.0, RECT { top: r.top + sc(4), bottom: mid, ..at }, five.1.unwrap_or(dim), DT_LEFT);
    text(dc, &week.0, RECT { top: mid, bottom: r.bottom - sc(4), ..at }, week.1.unwrap_or(dim), DT_LEFT);
}

/// 20 x 12 cells of `d` px, the left edge at `x`, centred on `mid`; `ink` is the text's colour.
pub(super) unsafe fn paint(dc: HDC, x: i32, mid: i32, d: i32, ink: u32) {
    let (act, frame, sweat) = pose(now());
    let brush = GetStockObject(DC_BRUSH);
    let wet = sweat.map_or_else(Vec::new, |step| drops(act, frame, step));
    let wet = wet.into_iter().map(|(col, row)| (col, row, b'w'));
    let cells = art(act, frame).iter().enumerate().flat_map(|(row, line)| line.bytes().enumerate().map(move |(col, part)| (col, row, part)));
    for (col, row, part) in cells.chain(wet) {
        let color = match part {
            b'o' => rgb(217, 119, 87),
            b'k' => rgb(40, 24, 18),
            b'g' => rgb(48, 209, 88),
            b'q' => ink,
            b'l' => rgb(174, 174, 178),
            b's' => rgb(255, 214, 10),
            b'w' => rgb(90, 200, 250), // sweat
            _ => continue,
        };
        let (left, top) = (x + col as i32 * d, mid - 6 * d + row as i32 * d);
        SetDCBrushColor(dc, color);
        FillRect(dc, &RECT { left, top, right: left + d, bottom: top + d }, brush);
    }
}
