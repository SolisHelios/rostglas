//! The island's Liquid Glass (Oxid): the dock's own glass in the island's shape, with the same bend, rim and light at
//! its edge. At rest it is rendered for the very shape on screen. On the way to another size one sheet of the largest
//! size is fitted to every frame: a render for each made the frames wait for the GPU.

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

/// The rows of the rounded corners (`r`) go on in their edge's colour past it: the island's own mask cuts them, and where
/// it reaches a little further than the glass there was black.
fn bleed(px: &mut [u32], w: i32, h: i32, r: i32) {
    let w = w as usize;
    for y in (0..r.min(h)).chain((h - r).max(0)..h) {
        let row = &mut px[y as usize * w..(y as usize + 1) * w];
        let solid = |p: &u32| p >> 24 >= 128;
        if let (Some(a), Some(b)) = (row.iter().position(solid), row.iter().rposition(solid)) {
            let (left, right) = (0xFF00_0000 | full(row[a]), 0xFF00_0000 | full(row[b]));
            row[..a].fill(left);
            row[b + 1..].fill(right);
        }
    }
}

/// Where pixel `v` of a side `len` long lies in the sheet's side `src`: the corners (`r`, in the sheet `rs`) stay at the
/// ends, and between them the glass shows what is really behind it (`off`: the sheet starts that much earlier).
fn fit(v: i32, len: i32, r: i32, src: i32, rs: i32, off: i32) -> i32 {
    if v < r {
        v * rs / r
    } else if v >= len - r {
        src - 1 - (len - 1 - v) * rs / r
    } else {
        (v + off).clamp(rs, src - rs - 1)
    }
}

/// Fills the frame (`w` x `h`, corners `d` across) with the glass; `gap`: how far it hangs below the screen's edge.
pub(super) unsafe fn paint(hwnd: HWND, px: &mut [u32], w: i32, h: i32, d: f32, gap: i32) {
    let moving = ST.with_borrow(|s| s.vw != 0.0 || s.vh != 0.0);
    let (lw, lh) = (sc(largest().0.ceil() as i32), sc(largest().1.ceil() as i32));
    let r = ((d / 2.0).round() as i32).clamp(1, (w.min(h) / 2).max(1));
    // the glass that is rendered: the sheet, or the shape itself
    let (gw, gh, gr) = if moving { (lw, lh, sc(if notch() { 20 } else { 26 })) } else { (w, h, r) };
    let (up, gup) = if notch() { (r, gr) } else { (0, 0) }; // a notch's upper corners lie above the screen's edge
    let gh = gh + gup;
    BUF.with_borrow_mut(|(buf, looked)| {
        buf.resize((gw * gh) as usize, 0);
        // what is behind it moves: looked at as often as the dock's glass does (0: only when the window in front changes)
        let every = winrust_common::style::glass_cfg().look as u64 * 1000;
        if !moving && (*looked == 0 || (every > 0 && now().saturating_sub(*looked) >= every)) {
            *looked = now();
            liquid::refresh(hwnd);
        }
        let room = screens::origin(crate::barmon::rect(), lw, gap);
        let at = screens::origin(crate::barmon::rect(), gw, gap - gup);
        liquid::home(Some((at.x, at.y)));
        liquid::room(Some([room.x, room.y, room.x + lw, room.y + lh]));
        liquid::base(hwnd, buf.as_mut_ptr(), gw, gh, gr, liquid::Mat::Bar, true);
        liquid::room(None);
        liquid::home(None);
        liquid::finish(hwnd, buf.as_mut_ptr(), gw, gh); // on screen from now on: its next copy leaves the island out
        bleed(buf, gw, gh, gr);
        let xs: Vec<usize> = (0..w).map(|x| fit(x, w, r, gw, gr, (gw - w) / 2) as usize).collect();
        for (y, row) in px.chunks_exact_mut(w as usize).enumerate() {
            let from = (fit(y as i32 + up, h + up, r, gh, gr, gup - up) * gw) as usize;
            for (o, &x) in row.iter_mut().zip(&xs) {
                *o = full(buf[from + x]);
            }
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
    fn the_sheet_fits_every_size() {
        for len in [2, 30, 65, 132, 400] {
            let r = (len / 2).min(32);
            let at: Vec<i32> = (0..len).map(|v| fit(v, len, r, 400, 32, (400 - len) / 2)).collect();
            assert!(at.windows(2).all(|p| p[0] <= p[1]), "{len}: in order");
            assert_eq!((at[0], at[len as usize - 1]), (0, 399), "{len}: edge on edge");
        }
        assert!((0..400).all(|v| fit(v, 400, 32, 400, 32, 0) == v), "its own size: as it is");
    }

    #[test]
    fn no_corner_is_left_black() {
        let (e, i) = (0x8040_2010, 0xFF12_3456);
        let mut px = [0, e, i, 0, i, i, i, i, i, i, 0, 0];
        bleed(&mut px, 4, 3, 1);
        assert_eq!(px, [0xFF7F_3F1F, e, i, i, i, i, i, i, i, i, i, i]);
    }

    #[test]
    fn a_soft_corner_keeps_its_colour() {
        assert_eq!(full(0xFF12_3456), 0x12_3456);
        assert_eq!(full(0x8040_2010), 0x7F_3F1F);
        assert_eq!(full(0), 0);
    }
}
