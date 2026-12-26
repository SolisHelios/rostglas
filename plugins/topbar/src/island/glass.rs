//! The island's Liquid Glass (Oxid): the dock's own glass in the island's shape, with the same bend, rim and light at
//! its edge. It is rendered for every size on the way, so the edge is always that of the shape on screen.

use super::*;
use crate::liquid;

thread_local! {
    static BUF: RefCell<(Vec<u32>, u64)> = const { RefCell::new((Vec::new(), 0)) }; // the glass, when it last looked
}

/// Something else is behind the island now: its next frame looks again.
pub(crate) unsafe fn behind_changed() {
    BUF.with_borrow_mut(|b| b.1 = 0);
    ST.with_borrow_mut(|s| s.dirty = true);
    wake();
}

/// The largest island in logical px. The screen is copied for this size, so growing needs no copy of its own.
fn largest() -> (f32, f32) {
    let zoom = SIZES.iter().map(|&(_, percent)| percent).max().unwrap_or(100) as f32 / 100.0;
    [COMPACT_ALL, EXPANDED, EXPANDED_IDLE, card::SIZE, alert_dims(zoom, true)]
        .iter()
        .fold((0.0, 0.0), |(w, h): (f32, f32), s| (w.max(s.0), h.max(s.1 + NOTCH_EXTRA)))
}

/// A premultiplied pixel of a soft corner in full strength: the island's own mask fades it.
fn full(p: u32) -> u32 {
    let a = p >> 24;
    if a == 0 {
        return 0;
    }
    let ch = |s: u32| ((p >> s & 255) * 255 / a).min(255) << s;
    ch(16) | ch(8) | ch(0)
}

/// Fills the frame (`w` x `h`, corners `d` across) with the glass; `gap`: how far it hangs below the screen's edge.
pub(super) unsafe fn paint(hwnd: HWND, px: &mut [u32], w: i32, h: i32, d: f32, gap: i32) {
    let r = (d / 2.0).round() as i32;
    let up = if notch() { r } else { 0 }; // a notch's upper corners lie above the screen's edge
    let gh = h + up;
    BUF.with_borrow_mut(|(buf, looked)| {
        buf.resize((w * gh) as usize, 0);
        // what is behind it moves: looked at as often as the dock's glass does (0: only when the window in front changes)
        let every = winrust_common::style::glass_cfg().look as u64 * 1000;
        if *looked == 0 || (every > 0 && now().saturating_sub(*looked) >= every) {
            *looked = now();
            liquid::refresh(hwnd);
        }
        let (lw, lh) = (sc(largest().0.ceil() as i32), sc(largest().1.ceil() as i32));
        let room = screens::origin(crate::barmon::rect(), lw, gap);
        let at = screens::origin(crate::barmon::rect(), w, gap - up);
        liquid::home(Some((at.x, at.y)));
        liquid::room(Some([room.x, room.y, room.x + lw, room.y + lh]));
        liquid::base(hwnd, buf.as_mut_ptr(), w, gh, r, liquid::Mat::Bar, true);
        liquid::room(None);
        liquid::home(None);
        liquid::finish(hwnd, buf.as_mut_ptr(), w, gh); // on screen from now on: its next copy leaves the island out
        for (o, &p) in px.iter_mut().zip(&buf[(up * w) as usize..]) {
            *o = full(p);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_copy_covers_every_island() {
        let (w, h) = largest();
        for s in [NUB, COMPACT, COMPACT_WIDE, COMPACT_STATS, COMPACT_ALL, HUD, EXPANDED, EXPANDED_IDLE, card::SIZE] {
            assert!(s.0 <= w && s.1 + NOTCH_EXTRA <= h, "{s:?}");
        }
        for (_, percent) in SIZES {
            let a = alert_dims(percent as f32 / 100.0, true);
            assert!(a.0 <= w && a.1 <= h, "{percent}%");
        }
    }

    #[test]
    fn a_soft_corner_keeps_its_colour() {
        assert_eq!(full(0xFF12_3456), 0x12_3456);
        assert_eq!(full(0x8040_2010), 0x7F_3F1F);
        assert_eq!(full(0), 0);
    }
}
