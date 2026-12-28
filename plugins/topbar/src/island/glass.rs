//! The island's Liquid Glass (Oxid): the dock's own glass in the island's shape, with the same bend, rim and light at
//! its edge. At rest it is rendered for the very shape on screen. On the way to another size every frame is cut from one
//! sheet larger than any island, at the very place on the screen: a render for each made the frames wait for the GPU.
//! Nothing here waits for the GPU: until a render is there, the last glass that came through stands in. A cut frame
//! gets the glass's light at its edge from `rim`, and goes over to the render of its own shape in a moment.

use super::*;
use crate::liquid;
use rust_glass::Material;
use std::time::Instant;

/// How long a cut frame takes to become the glass of its own shape.
const FADE_MS: u32 = 150;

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
    cut: bool,             // the last frame was cut from the sheet
    fade: Option<Instant>, // since when the frames go over from that to `own`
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
pub(super) fn largest() -> (f32, f32) {
    let zoom = SIZES.iter().map(|&(_, percent)| percent).max().unwrap_or(100) as f32 / 100.0;
    [(COMPACT_ALL.0 + privacy::ROOM + server::ROOM + files::ROOM, COMPACT_ALL.1), (EXPANDED.0, EXPANDED.1 + mixer::BLOCK_H + mixer::ROWS_H + files::ROWS_H), EXPANDED_IDLE, card::TALLEST, alert_dims(zoom, true)]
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

/// The light of the glass at its edge (shade() of rust-glass's glass.wgsl), put on a frame cut from the sheet, so it
/// stays on while the island moves. `ppp`: screen pixels per point, as the bar's glass is rendered; `dark`: 1 dark
/// glass, 0 light. The light comes straight from above: rust-glass turns it only on a tilted device or while scrolling
/// (Context::end_frame gives [sin a, -cos a], a = 0 here), so an edge faces it by how far its normal points up: the
/// bottom, turned away, gets the glow, the halo and the full rim. A notch's shape goes `r` above the screen's edge.
fn rim(px: &mut [u32], w: i32, h: i32, r: i32, notched: bool, ppp: f32, dark: f32, m: &Material) {
    let up = if notched { r } else { 0 };
    let (hw, hh, cy, r) = (w as f32 / 2.0, (h + up) as f32 / 2.0, (h - up) as f32 / 2.0, r as f32);
    let half = hw.min(hh);
    let body = (half * 0.95).min(34.0 * ppp).max(1.0); // no light deeper inside than this
    let rw = (m.rim_width * ppp.max(1.0)).max(0.9);
    let band_w = ((m.depth * ppp).min(half * 0.98) * 0.55).min(half * 0.5).max(2.0 * ppp);
    let (strength, glow) = ((m.rim * (1.0 - 0.28 * dark)).min(1.0), m.inner_glow * (1.0 - 0.4 * dark));
    let smooth = |a: f32, b: f32, x: f32| ease(((x - a) / (b - a)).clamp(0.0, 1.0));
    let gauss = |x: f32| (-x * x).exp();
    // by depth, in quarter pixels: inner light, dark line, band, the rim's profile, halo
    let at_depth: Vec<[f32; 5]> = (0..=(body * 4.0) as usize)
        .map(|i| {
            let sd = i as f32 / 4.0;
            let e = 1.0 - smooth(0.0, body, sd);
            let edge = gauss((sd - 0.18 * ppp).max(0.0) / (0.40 * ppp).max(0.7));
            let band = 1.0 - smooth(0.0, band_w, sd);
            let profile = 0.55 * gauss((sd - rw * 0.55) / (rw * 0.68)) + 0.45 * (-sd / (rw * 3.2)).exp() * (1.0 - 0.5 * dark);
            let halo = (-sd / (2.0 * ppp).max(0.8)).exp() * (glow * 2.4).min(0.6);
            [e * e, m.dark_edge * edge, band * band * 0.05 * (1.0 - dark), profile, halo]
        })
        .collect();
    // by how much the edge faces the light, -1..1: near, far, the rim's key and direction, what the far side does to
    // the halo and to the dark line
    let at_facing: Vec<[f32; 6]> = (0..=128)
        .map(|i| {
            let facing = i as f32 / 64.0 - 1.0;
            let (near, far) = (facing.max(0.0), (-facing).max(0.0));
            let dir = (1.0 - 0.9 * m.dark_edge) * near.powf(1.6) + far.powf(1.2);
            [near, far, m.rim_base + (1.0 - m.rim_base) * dir.min(1.0), dir, smooth(0.0, 0.5, far), 1.0 - 0.92 * smooth(0.1, 0.8, far)]
        })
        .collect();
    for (y, row) in px.chunks_exact_mut(w as usize).enumerate() {
        let qy = y as f32 + 0.5 - cy;
        // a row away from the top and the bottom has light at its two ends only
        let len = row.len();
        let ends = if hh - qy.abs() >= body { (body.ceil() as usize).min(len) } else { len };
        for x in (0..ends).chain(ends.max(len - ends)..len) {
            let qx = x as f32 + 0.5 - hw;
            let (ex, ey) = (qx.abs() - hw, qy.abs() - hh);
            let (cx, cz) = (ex + r, ey + r);
            // signed distance to the rounded shape, and how much of its normal is vertical
            let (d, ny) = if cx > 0.0 && cz > 0.0 {
                let l = cx.hypot(cz);
                (l - r, cz / l)
            } else if ex > ey {
                (ex, 0.0)
            } else {
                (ey, 1.0)
            };
            let sd = (-d).max(0.0);
            if sd >= body {
                continue;
            }
            let facing = -ny * qy.signum();
            let [inner, line, band, profile, halo] = at_depth[(sd * 4.0) as usize];
            let [near, far, key, dir, halo_side, line_side] = at_facing[((facing + 1.0) * 64.0).round() as usize];
            let (shade, lit, keep) = (1.0 - m.inner_shadow * inner * near, glow * inner * far, 1.0 - 0.5 * line * line_side);
            let p = &mut row[x];
            let mut c = [16, 8, 0].map(|s| (*p >> s & 255) as f32 / 255.0);
            for v in &mut c {
                *v *= shade;
                *v += (1.0 - *v) * lit;
                *v *= keep; // the dark line, its colour taken as half the pixel's own
                *v += (dark - *v) * band;
            }
            let luma = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
            let a = (strength * (key * profile + dir * halo * halo_side)).clamp(0.0, 1.0);
            for v in &mut c {
                let own = ((luma + (*v - luma) * 1.4).max(0.0) * 1.5 + 0.15).min(1.0);
                *v += (0.75 + 0.25 * own - *v) * a;
            }
            let [cr, cg, cb] = c.map(|v| (v * 255.0 + 0.5) as u32);
            *p = cr << 16 | cg << 8 | cb;
        }
    }
}

/// The frame `ms` after the glass of this very shape came: from the cut one in `px` over to `own`.
fn blend(px: &mut [u32], own: &[u32], ms: u32) {
    let from = px.to_vec();
    crate::fade::mix(&from, own, px, crate::fade::part(ms, FADE_MS));
}

/// The frames are on their way to the island's own glass: keep drawing (a little past the end, for the last step).
pub(super) fn fading() -> bool {
    GLASS.with_borrow(|g| g.fade.is_some_and(|t0| t0.elapsed().as_millis() < u128::from(FADE_MS) + 100))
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
    // a notch's upper corners lie above the screen's edge; the sheet starts above the island, so that the light along
    // its own top never shows in a cut frame (rim puts the island's there)
    let (up, gup) = (if notch() { r } else { 0 }, gr);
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
            (g.sheet.w, g.cut) = (0, false); // nothing to go over from until a frame is cut from the new one
        }
        // no way over from a frame long gone, nor while it moves again
        let long_gone = t.saturating_sub(g.painted) > 1000;
        g.cut &= !long_gone;
        if moving || long_gone {
            g.fade = None;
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
        // the light of a cut frame, as the worker would render it
        let (ppp, dark) = (SCALE.get().max(0.5), if winrust_common::style::mac_light() { 0.0 } else { 1.0 });
        let mat = liquid::bar_material(cfg.clarity as f32 / 100.0);
        let light = |px: &mut [u32]| rim(px, w, h, r, notch(), ppp, dark, &mat);
        if !moving && (g.own.x, g.own.y, g.own.w, g.own.h) == (x, y, bw, bh) {
            // the very shape: as it is, after a short way over from the cut frame on screen
            if std::mem::take(&mut g.cut) && winrust_common::motion::enabled() {
                g.fade = Some(Instant::now());
            }
            match g.fade.map(|t0| t0.elapsed().as_millis() as u32).filter(|&ms| ms < FADE_MS) {
                Some(ms) => {
                    sample(px, w, (at.x, at.y), &g.sheet, 0);
                    light(px);
                    g.work.resize(px.len(), 0);
                    sample(&mut g.work, w, (at.x, at.y), &g.own, 0);
                    blend(px, &g.work, ms);
                }
                None => {
                    g.fade = None;
                    sample(px, w, (at.x, at.y), &g.own, 0);
                }
            }
        } else if let Some((pic, inset)) = [(&g.sheet, 0), (&g.own, sc(4))].into_iter().find(|p| p.0.w > 0) {
            sample(px, w, (at.x, at.y), pic, inset);
            light(px);
            g.cut = g.sheet.w > 0;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_copy_covers_every_island() {
        let (w, h) = largest();
        for s in [NUB, COMPACT, COMPACT_WIDE, COMPACT_STATS, COMPACT_ALL, HUD, EXPANDED, EXPANDED_IDLE, card::SIZE, card::TALLEST] {
            assert!(s.0 <= w && s.1 + NOTCH_EXTRA <= h, "{s:?}");
        }
        let rows = EXPANDED.1 + mixer::BLOCK_H + mixer::ROWS_H + files::ROWS_H;
        assert!(rows + NOTCH_EXTRA <= h, "the volume and the file rows");
        assert!(COMPACT_ALL.0 + privacy::ROOM + server::ROOM + files::ROOM <= w, "the pill with both dots and the number");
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
        // one grey channel at the top, the left side, the middle and the bottom of a large island
        let lit = |notched| {
            let (w, h) = (200, 100);
            let mut px = vec![0x40_4040u32; w * h];
            rim(&mut px, w as i32, h as i32, 20, notched, 1.0, 1.0, &liquid::bar_material(0.35));
            let at = |x: usize, y: usize| px[y * w + x] & 255;
            (at(w / 2, 0), at(0, h / 2), at(w / 2, h / 2), at(w / 2, h - 1))
        };
        let (top, side, middle, bottom) = lit(false);
        assert!(bottom > top && top > middle && side > middle, "{top} {side} {middle} {bottom}");
        assert_eq!(middle, 0x40);
        let (top, _, middle, bottom) = lit(true);
        assert!(top <= 0x40 && middle == 0x40 && bottom > 0x40, "a notch has no rim on top: {top} {middle} {bottom}");
    }

    #[test]
    fn the_glass_of_its_own_shape_fades_in() {
        let at = |ms| {
            let mut px = [0x10_1010];
            blend(&mut px, &[0xC8_C8C8], ms);
            px[0]
        };
        assert_eq!((at(0), at(FADE_MS)), (0x10_1010, 0xC8_C8C8));
        assert!(at(FADE_MS / 2) > 0x10_1010 && at(FADE_MS / 2) < 0xC8_C8C8);
    }

    #[test]
    fn a_soft_corner_keeps_its_colour() {
        assert_eq!(full(0xFF12_3456), 0x12_3456);
        assert_eq!(full(0x8040_2010), 0x7F_3F1F);
        assert_eq!(full(0), 0);
    }
}
