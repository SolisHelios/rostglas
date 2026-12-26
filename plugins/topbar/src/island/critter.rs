//! topbar: the pixel critter, on the bar and in the open island: what the Claude Code sessions are at.
use super::*;
use crate::agent::sessions::Mood;

/// 20 x 12 cells: o body, k eye, g check, q question mark, l laptop, s a spark off its keys.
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

pub(super) fn art(mood: Mood, frame: usize) -> &'static Art {
    match mood {
        Mood::Idle => &SITS,
        Mood::Done => &DONE,
        Mood::Asking => &ASKS,
        Mood::Working => [&TYPES_UP, &TYPES_DOWN, &TYPES_UP, &TYPES_HARD][frame % 4],
    }
}

/// Only work moves: four steps of hammering on the laptop, a new one every 200 ms.
pub(super) fn pose(t: u64) -> (Mood, usize) {
    let mood = crate::agent::mood(t);
    let moves = mood == Mood::Working && winrust_common::motion::enabled();
    (mood, if moves { (t / 200 % 4) as usize } else { 0 })
}

/// From the island's step: another picture is drawn at once. Only a pinned open island is not drawn anyway.
pub(super) fn tick(t: u64) {
    thread_local! { static LAST: Cell<(Mood, usize)> = const { Cell::new((Mood::Idle, 0)) }; }
    let new = pose(t);
    if LAST.replace(new) != new {
        ST.with_borrow_mut(|s| s.dirty |= s.pinned);
    }
}

/// Claude's block under the open island's content: the critter, and right of it the quota.
pub(super) unsafe fn block(dc: HDC, r: RECT, font: HFONT, dim: u32, ink: u32) {
    let d = (sc(mixer::BLOCK_H as i32) / 12).max(1); // whole px per cell: the pixels stay square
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
    let (mood, frame) = pose(now());
    let brush = GetStockObject(DC_BRUSH);
    for (row, line) in art(mood, frame).iter().enumerate() {
        for (col, part) in line.bytes().enumerate() {
            let color = match part {
                b'o' => rgb(217, 119, 87),
                b'k' => rgb(40, 24, 18),
                b'g' => rgb(48, 209, 88),
                b'q' => ink,
                b'l' => rgb(174, 174, 178),
                b's' => rgb(255, 214, 10),
                _ => continue,
            };
            let (left, top) = (x + col as i32 * d, mid - 6 * d + row as i32 * d);
            SetDCBrushColor(dc, color);
            FillRect(dc, &RECT { left, top, right: left + d, bottom: top + d }, brush);
        }
    }
}
