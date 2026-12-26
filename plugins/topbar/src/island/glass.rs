//! The island's Liquid Glass (Oxid): one sheet as big as the island ever gets, made for the place it hangs at. Every
//! frame is cut from its middle, so the island grows and shrinks without a new render for each size.

use super::*;
use crate::liquid;

thread_local! {
    static SHEET: RefCell<(Vec<u32>, u64)> = const { RefCell::new((Vec::new(), 0)) }; // the pixels, when it last looked
}

/// The sheet's size in logical px: no island is wider or taller.
fn sheet() -> (f32, f32) {
    let zoom = SIZES.iter().map(|&(_, percent)| percent).max().unwrap_or(100) as f32 / 100.0;
    [COMPACT_ALL, EXPANDED, EXPANDED_IDLE, card::SIZE, alert_dims(zoom, true)]
        .iter()
        .fold((0.0, 0.0), |(w, h): (f32, f32), s| (w.max(s.0), h.max(s.1 + NOTCH_EXTRA)))
}

/// The outermost pixels of the shape: they catch the light. A notch has none under the screen's edge.
fn rim(mask: &[u8], w: i32, h: i32, x: i32, y: i32, notch: bool) -> bool {
    let solid = |x: i32, y: i32| if y < 0 { notch } else { x >= 0 && x < w && y < h && mask[(y * w + x) as usize] == 255 };
    !(solid(x - 1, y) && solid(x + 1, y) && solid(x, y - 1) && solid(x, y + 1))
}

/// Fills the frame (`w` x `h`, its shape in `mask`) with the glass; `gap`: how far it hangs below the screen's edge.
pub(super) unsafe fn paint(hwnd: HWND, px: &mut [u32], mask: &[u8], w: i32, h: i32, gap: i32) {
    let (sw, sh) = (sc(sheet().0.ceil() as i32).max(1), sc(sheet().1.ceil() as i32).max(1));
    SHEET.with_borrow_mut(|(buf, looked)| {
        buf.resize((sw * sh) as usize, 0);
        // what is behind it moves: looked at as often as the dock's glass does (0: never again)
        let every = winrust_common::style::glass_cfg().look as u64 * 1000;
        if every > 0 && now().saturating_sub(*looked) >= every {
            *looked = now();
            liquid::refresh(hwnd);
        }
        let at = screens::origin(crate::barmon::rect(), sw, gap);
        liquid::home(Some((at.x, at.y)));
        liquid::base(hwnd, buf.as_mut_ptr(), sw, sh, 0, liquid::Mat::Bar, true);
        liquid::home(None);
        liquid::finish(hwnd, buf.as_mut_ptr(), sw, sh); // on screen from now on: its next copy leaves the island out
        for y in 0..h {
            for x in 0..w {
                let (sx, sy) = ((x + (sw - w) / 2).clamp(0, sw - 1), y.min(sh - 1)); // the spring may overshoot the sheet
                let c = buf[(sy * sw + sx) as usize] & 0xFF_FFFF;
                px[(y * w + x) as usize] = if rim(mask, w, h, x, y, notch()) { crate::mix(c, 0xFF_FFFF, 0.25) } else { c };
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sheet_covers_every_island() {
        let (w, h) = sheet();
        for s in [NUB, COMPACT, COMPACT_WIDE, COMPACT_STATS, COMPACT_ALL, HUD, EXPANDED, EXPANDED_IDLE, card::SIZE] {
            assert!(s.0 <= w && s.1 + NOTCH_EXTRA <= h, "{s:?}");
        }
        for (_, percent) in SIZES {
            let a = alert_dims(percent as f32 / 100.0, true);
            assert!(a.0 <= w && a.1 <= h, "{percent}%");
        }
    }

    #[test]
    fn the_rim_runs_around_a_pill_and_not_along_a_notch_s_top() {
        let mask = [255u8; 25];
        assert!(!rim(&mask, 5, 5, 2, 2, false));
        assert!(rim(&mask, 5, 5, 0, 2, false) && rim(&mask, 5, 5, 4, 2, false) && rim(&mask, 5, 5, 2, 4, false));
        assert!(rim(&mask, 5, 5, 2, 0, false) && !rim(&mask, 5, 5, 2, 0, true));
    }
}
