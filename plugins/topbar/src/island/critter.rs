//! topbar: the island's pixel critter, before the Claude quota: what the Claude Code sessions are at.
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
fn pose(t: u64) -> (Mood, usize) {
    let mood = crate::agent::mood(t);
    let moves = mood == Mood::Working && winrust_common::motion::enabled();
    (mood, if moves { (t / 200 % 4) as usize } else { 0 })
}

/// From the island's step: another picture is drawn at once.
pub(super) fn tick(t: u64) {
    thread_local! { static LAST: Cell<(Mood, usize)> = const { Cell::new((Mood::Idle, 0)) }; }
    let new = pose(t);
    if LAST.replace(new) != new {
        ST.with_borrow_mut(|s| s.dirty = true);
    }
}

/// One cell, device px: whole ones keep the pixels square, 12 of them fill about four fifths of the pill.
fn cell() -> i32 {
    (sc(COMPACT.1 as i32) * 4 / 5 / 12).max(1)
}

pub(super) fn width() -> i32 {
    20 * cell()
}

/// What the critter adds to the stats line, its gaps included.
pub(super) fn room() -> i32 {
    sc(10) + width() + sc(5)
}

/// Its left edge at `x`, centred on `mid`; `ink` is the text's colour.
pub(super) unsafe fn paint(dc: HDC, x: i32, mid: i32, ink: u32) {
    let (mood, frame) = pose(now());
    let (d, brush) = (cell(), GetStockObject(DC_BRUSH));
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
