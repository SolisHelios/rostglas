//! The island's Liquid Glass (Oxid): the dock's own glass in the island's shape, with the same bend, rim and light at
//! its edge. At rest it is rendered for the very shape on screen. On the way to another size every frame is cut from one
//! sheet larger than any island, at the very place on the screen: a render for each made the frames wait for the GPU.
//! Nothing here waits for the GPU: until a render is there, the last glass that came through stands in.

use super::*;
use crate::liquid;

/// Glass that came through: where it lies on the screen, its size and corner radius (`w` 0: none yet).
#[derive(Default)]
struct Pic {
    px: Vec<u32>,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    r: i32,
}

#[derive(Default)]
struct Glass {
    own: Pic,       // the shape itself, at rest
    sheet: Pic,     // the sheet of this (or the last) way to another size
    work: Vec<u32>, // the next render
    looked: u64,    // when it last looked behind itself
    painted: u64,   // when it was last painted, and whether on the way
    moving: bool,
}

thread_local! {
    static GLASS: RefCell<Glass> = RefCell::default();
}

/// Something else is behind the island now: its next frame looks again.
pub(crate) unsafe fn behind_changed() {
    GLASS.with_borrow_mut(|g| g.looked = 0);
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

/// The sheet: wider and lower than the largest island (`lw` x `lh`) by its own corner radius `gr`, so no island ever
/// reaches its corners, sides or bottom. `gup`: a notch's sheet starts that much above the screen's edge.
fn sheet_size(lw: i32, lh: i32, gr: i32, gup: i32) -> (i32, i32) {
    (lw + 2 * gr, lh + gr + gup)
}

/// Fills `out` (`w` wide, its top left at `at` on the screen) with what `pic` shows at the very same screen places, kept
/// `inset` px inside the picture's edges (never more than a quarter of its side).
fn sample(out: &mut [u32], w: i32, at: (i32, i32), pic: &Pic, inset: i32) {
    let (ix, iy) = (inset.min(pic.w / 4), inset.min(pic.h / 4));
    for (y, row) in out.chunks_exact_mut(w as usize).enumerate() {
        let sy = (at.1 + y as i32 - pic.y).clamp(iy, pic.h - 1 - iy);
        let from = &pic.px[(sy * pic.w) as usize..][..pic.w as usize];
        for (x, o) in row.iter_mut().enumerate() {
            let sx = (at.0 + x as i32 - pic.x).clamp(ix, pic.w - 1 - ix);
            let mut p = from[sx as usize];
            if p >> 24 == 0 {
                // a cut corner, where the island's own mask may reach a little further: the row's straight part
                let mid = pic.w / 2;
                p = from[sx.clamp(pic.r.min(mid), (pic.w - 1 - pic.r).max(mid)) as usize];
            }
            *o = full(p);
        }
    }
}

/// A thin light line along the island's rounded shape, so cut-out glass still reads as glass (a notch: none on top).
fn rim(px: &mut [u32], w: i32, h: i32, r: i32, wide: f32, notched: bool) {
    let r = r as f32;
    for (y, row) in px.chunks_exact_mut(w as usize).enumerate() {
        let y = y as f32 + 0.5;
        let end = if notched { h as f32 - y } else { y.min(h as f32 - y) };
        for (x, p) in row.iter_mut().enumerate() {
            let x = x as f32 + 0.5;
            let side = x.min(w as f32 - x);
            // how far inside the edge: in a corner from its circle, else from the nearer straight side
            let inside = if side < r && end < r { r - (r - side).hypot(r - end) } else { side.min(end) };
            if inside < wide {
                let v = *p;
                let ch = |s: u32| {
                    let c = v >> s & 255;
                    (c + (255 - c) * 3 / 10) << s
                };
                *p = ch(16) | ch(8) | ch(0);
            }
        }
    }
}

/// Fills the frame (`w` x `h`, corners `d` across) with the glass; `gap`: how far it hangs below the screen's edge.
/// Without any glass yet the frame stays as it is.
pub(super) unsafe fn paint(hwnd: HWND, px: &mut [u32], w: i32, h: i32, d: f32, gap: i32) {
    let cfg = winrust_common::style::glass_cfg();
    if !cfg.liquid {
        return; // glass switched off: no remembered picture either
    }
    let moving = ST.with_borrow(|s| s.vw != 0.0 || s.vh != 0.0);
    let (lw, lh) = (sc(largest().0.ceil() as i32), sc(largest().1.ceil() as i32));
    let r = ((d / 2.0).round() as i32).clamp(1, (w.min(h) / 2).max(1));
    let gr = sc(if notch() { 20 } else { 26 });
    let (up, gup) = if notch() { (r, gr) } else { (0, 0) }; // a notch's upper corners lie above the screen's edge
    let area = crate::barmon::rect();
    let at = screens::origin(area, w, gap);
    let (sw, sh) = sheet_size(lw, lh, gr, gup);
    let to = screens::origin(area, sw, gap - gup);
    // the glass that is rendered: the sheet, or the shape itself
    let (x, y, bw, bh, br) = if moving { (to.x, to.y, sw, sh, gr) } else { (at.x, at.y - up, w, h + up, r) };
    GLASS.with_borrow_mut(|g| {
        // the sheet of the last way shows what was behind it then (a way into the line ends without a frame at rest)
        let t = now();
        if moving && (!g.moving || t.saturating_sub(g.painted) > 100) {
            g.sheet.w = 0;
        }
        (g.painted, g.moving) = (t, moving);
        // what is behind it moves: looked at as often as the dock's glass does (0: only when the window in front changes)
        let every = cfg.look as u64 * 1000;
        if !moving && (g.looked == 0 || (every > 0 && t.saturating_sub(g.looked) >= every)) {
            g.looked = t;
            liquid::refresh(hwnd);
        }
        g.work.resize((bw * bh) as usize, 0);
        liquid::home(Some((x, y)));
        liquid::room(Some([to.x, to.y, to.x + sw, to.y + sh]));
        let got = liquid::try_base(hwnd, g.work.as_mut_ptr(), bw, bh, br, liquid::Mat::Bar, true);
        liquid::room(None);
        liquid::home(None);
        // on screen from now on, with glass or without: its next copy leaves the island out
        liquid::finish(hwnd, g.work.as_mut_ptr(), bw, bh);
        if got {
            let pic = if moving { &mut g.sheet } else { &mut g.own };
            std::mem::swap(&mut pic.px, &mut g.work);
            (pic.x, pic.y, pic.w, pic.h, pic.r) = (x, y, bw, bh, br);
        }
        if !moving && (g.own.x, g.own.y, g.own.w, g.own.h) == (x, y, bw, bh) {
            sample(px, w, (at.x, at.y), &g.own, 0); // the very shape: as it is
        } else if let Some((pic, inset)) = [(&g.sheet, 0), (&g.own, sc(4))].into_iter().find(|p| p.0.w > 0) {
            sample(px, w, (at.x, at.y), pic, inset);
            rim(px, w, h, r, sc(1).max(1) as f32, notch());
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

    /// A picture of `w` x `h` whose top left is at (`x`, `y`), each pixel as `at` says.
    fn pic(x: i32, y: i32, w: i32, h: i32, r: i32, at: impl Fn(i32, i32) -> u32) -> Pic {
        Pic { px: (0..h).flat_map(|py| (0..w).map(move |px| (px, py))).map(|(px, py)| at(px, py)).collect(), x, y, w, h, r }
    }

    const AREA: [i32; 4] = [0, 0, 1920, 1080];

    /// The island's frames on the way between two sizes, at a screen scale of `f`: size, place and its cut of the sheet.
    fn way(from: (f32, f32), to: (f32, f32), f: f32, sheet: impl Fn(i32, i32) -> u32) -> Vec<(i32, i32, i32, Vec<u32>)> {
        let s = |v: f32| (v * f) as i32;
        let (lw, lh, gr) = (s(largest().0.ceil()), s(largest().1.ceil()), s(26.0));
        let (sw, sh) = sheet_size(lw, lh, gr, 0);
        let o = screens::origin(AREA, sw, 5);
        let sheet = pic(o.x, o.y, sw, sh, gr, sheet);
        (0..=20)
            .map(|k| {
                let lerp = |a: f32, b: f32| s((a + (b - a) * k as f32 / 20.0).round());
                let (w, h) = (lerp(from.0, to.0), lerp(from.1, to.1));
                let at = screens::origin(AREA, w, 5);
                let mut out = vec![0; (w * h) as usize];
                sample(&mut out, w, (at.x, at.y), &sheet, 0);
                (w, h, at.x - o.x, out)
            })
            .collect()
    }

    const WAYS: [((f32, f32), (f32, f32)); 2] = [(COMPACT_STATS, EXPANDED_IDLE), (COMPACT_ALL, EXPANDED)];

    #[test]
    fn every_row_shows_what_is_behind_it() {
        let (light, dark) = (0xFFE0_E0E0, 0xFF05_0505);
        for f in [1.0, 1.25] {
            for (from, to) in WAYS {
                for (w, h, _, out) in way(from, to, f, |_, y| if y < 60 { light } else { dark }) {
                    for (y, row) in out.chunks_exact(w as usize).enumerate() {
                        let want = full(if y < 60 { light } else { dark });
                        assert!(row.iter().all(|&p| p == want), "{w}x{h} at {f}: row {y}");
                    }
                }
            }
        }
    }

    #[test]
    fn nothing_is_shifted_sideways() {
        for f in [1.0, 1.25] {
            for (from, to) in WAYS {
                for (w, h, left, out) in way(from, to, f, |x, _| 0xFF00_0000 | x as u32) {
                    for row in out.chunks_exact(w as usize) {
                        assert!(row.iter().enumerate().all(|(x, &p)| p == left as u32 + x as u32), "{w}x{h} at {f}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_small_glass_stands_in_without_black() {
        let (w, h) = (COMPACT_STATS.0 as i32, COMPACT_STATS.1 as i32);
        let r = h / 2;
        let o = screens::origin(AREA, w, 5);
        // its own shape, the corners cut as `base` leaves them
        let own = pic(o.x, o.y, w, h, r, |x, y| {
            let (dx, dy) = ((r - x).max(x - (w - 1 - r)).max(0), (r - y).max(y - (h - 1 - r)).max(0));
            if dx * dx + dy * dy > r * r { 0 } else { 0xFF20_4060 }
        });
        let (bw, bh) = (EXPANDED.0 as i32, EXPANDED.1 as i32);
        let at = screens::origin(AREA, bw, 5);
        for inset in [0, 4] {
            let mut out = vec![0; (bw * bh) as usize];
            sample(&mut out, bw, (at.x, at.y), &own, inset);
            assert!(out.iter().all(|&p| p == 0x20_4060), "inset {inset}");
        }
    }

    #[test]
    fn the_rim_runs_along_the_edge_only() {
        let (mut round, mut notched) = ([0u32; 100], [0u32; 100]);
        rim(&mut round, 10, 10, 3, 1.0, false);
        rim(&mut notched, 10, 10, 3, 1.0, true);
        assert_eq!((round[5], round[50], round[55], round[95]), (0x4C_4C4C, 0x4C_4C4C, 0, 0x4C_4C4C));
        assert_eq!((notched[5], notched[50], notched[95]), (0, 0x4C_4C4C, 0x4C_4C4C));
    }

    #[test]
    fn a_soft_corner_keeps_its_colour() {
        assert_eq!(full(0xFF12_3456), 0x12_3456);
        assert_eq!(full(0x8040_2010), 0x7F_3F1F);
        assert_eq!(full(0), 0);
    }
}
