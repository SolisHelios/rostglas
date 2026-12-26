//! topbar: the island's pixel critter, before the Claude quota: what the Claude Code sessions are at.
use super::*;
use crate::agent::sessions::Mood;

/// 16 x 12 cells: o body, k eye, g check, q question mark, h hammer head, s its stick (or a spark).
type Art = [&'static str; 12];

const SITS: Art = [
    "................",
    "...o....o.......",
    "....o..o........",
    "...oooooo.......",
    "..oooooooo......",
    "..okooooko......",
    "..okooooko......",
    "..oooooooo......",
    "..oooooooo......",
    "...oooooo.......",
    "...oo..oo.......",
    "................",
];
const RAISES: Art = [
    "..........hhhhh.",
    "...o....o.hhhhh.",
    "....o..o....s...",
    "...oooooo...s...",
    "..oooooooo..s...",
    "..okooooko..s...",
    "..okooooko..o...",
    "..ooooooooooo...",
    "..oooooooo......",
    "...oooooo.......",
    "...oo..oo.......",
    "................",
];
const SWINGS: Art = [
    "................",
    "...o....o.......",
    "....o..o.....hh.",
    "...oooooo...hhhh",
    "..oooooooo....hh",
    "..okooooko...s..",
    "..okooooko..s...",
    "..ooooooooooo...",
    "..oooooooo......",
    "...oooooo.......",
    "...oo..oo.......",
    "................",
];
const STRIKES: Art = [
    "................",
    "...o....o.......",
    "....o..o........",
    "...oooooo.......",
    "..oooooooo......",
    "..okooooko......",
    "..okooooko...hh.",
    "..oooooooooosshh",
    "..oooooooo...hh.",
    "...oooooo....hh.",
    "...oo..oo...s..s",
    "................",
];
const DONE: Art = [
    "................",
    "...o....o......g",
    "....o..o......gg",
    "...oooooo..g.gg.",
    "..oooooooo.ggg..",
    "..okooooko..g...",
    "..okooooko..o...",
    "..ooooooooooo...",
    "..oooooooo......",
    "...oooooo.......",
    "...oo..oo.......",
    "................",
];
const ASKS: Art = [
    "...........qqq..",
    "...o....o.q...q.",
    "....o..o......q.",
    "...oooooo....q..",
    "..oooooooo..q...",
    "..okooooko......",
    "..okooooko..q...",
    "..oooooooo..o...",
    "..ooooooooooo...",
    "...oooooo.......",
    "...oo..oo.......",
    "................",
];

pub(super) fn art(mood: Mood, frame: usize) -> &'static Art {
    match mood {
        Mood::Idle => &SITS,
        Mood::Done => &DONE,
        Mood::Asking => &ASKS,
        Mood::Working => [&RAISES, &SWINGS, &STRIKES][frame % 3],
    }
}

/// Only work moves: three pictures, a new one every 300 ms.
fn pose(t: u64) -> (Mood, usize) {
    let mood = crate::agent::mood(t);
    let moves = mood == Mood::Working && winrust_common::motion::enabled();
    (mood, if moves { (t / 300 % 3) as usize } else { 0 })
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
    16 * cell()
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
                b'h' => rgb(174, 174, 178),
                b's' => rgb(160, 112, 72),
                _ => continue,
            };
            let (left, top) = (x + col as i32 * d, mid - 6 * d + row as i32 * d);
            SetDCBrushColor(dc, color);
            FillRect(dc, &RECT { left, top, right: left + d, bottom: top + d }, brush);
        }
    }
}
