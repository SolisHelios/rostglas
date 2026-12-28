//! topbar: the critter on the Oxid dock itself, right of the Claude pill. The open island's one is critter::block.
use super::*;
use crate::agent::sessions::Mood;
use super::critter::Act;

/// One cell on the bar, device px: a whole number, 12 rows fill about 70 % of the bar.
fn cell() -> i32 {
    ((crate::mac::bar_height() * 7 / 10 + 6) / 12).max(1)
}

/// Its cell right of the search pill: left edge and width. Width 0 without the pill, and on another monitor's dock.
pub(crate) fn critter_slot() -> (i32, i32) {
    let (sx, sw, pill) = crate::mac::search();
    if pill && mac_dock() && !crate::second::lent() { (sx + sw + sc(6), 20 * cell() + sc(6)) } else { (sx + sw, 0) }
}

/// Paints the cell on a bar `h` tall, lit under the pointer. Everything stays inside the cell (paint::strip).
pub(crate) unsafe fn critter_bar(dc: HDC, h: i32, hot: i32) {
    let (x, w) = critter_slot();
    if w > 0 {
        let lit = hv(CRITTER, hot == CRITTER) * 0.1 + press_t(CRITTER) * 0.07;
        crate::mac::wash(dc, RECT { left: x, top: sc(3), right: x + w, bottom: h - sc(3) }, lit, sc(9));
        critter::paint(dc, x + sc(3), h / 2, cell(), pal().text);
    }
}

/// A click on the critter, here or in the open island: the most urgent session's terminal comes forward (a finished
/// one then counts as seen). Without one, or with its window gone, the Claude field opens.
pub(crate) unsafe fn critter_click() {
    // the number comes from a process with the user's rights: it is only ever brought forward
    let window = crate::agent::visit(now()) as HWND;
    if IsWindow(window) != 0 && IsWindowVisible(window) != 0 {
        if IsIconic(window) != 0 {
            ShowWindowAsync(window, SW_RESTORE); // never wait for a busy app on the bar's thread
        }
        winrust_common::fg::force(window);
    } else {
        crate::claude_field::open();
    }
    critter_tick(); // the check goes at once
}

/// Another picture: only the critter's cell is painted again. Its own timer runs only while it moves; the bar's 1 s
/// tick and every hook event come here too, so at rest nothing is drawn.
pub(crate) unsafe fn critter_tick() {
    thread_local! { static SHOWN: Cell<(Act, usize, Option<usize>)> = const { Cell::new((Act::At(Mood::Idle), 0, None)) }; }
    let bar = BAR.load(Relaxed) as HWND;
    let (x, w) = critter_slot();
    let new = critter::pose(now());
    if SHOWN.replace(new) != new && w > 0 {
        let mut c: RECT = zeroed();
        GetClientRect(bar, &mut c);
        InvalidateRect(bar, &RECT { left: x, right: x + w, ..c }, 0);
    }
    match critter::pace(new.0).filter(|_| w > 0) {
        Some((_, ms)) => {
            SetTimer(bar, CRITTER_TIMER, ms, None);
        }
        None => {
            KillTimer(bar, CRITTER_TIMER);
        }
    }
}
