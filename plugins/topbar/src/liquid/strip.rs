//! Repainting one strip of a glass surface, and writing a frame to a file.

use super::*;
use super::capture::CACHE;
use super::tilt_fill::{TILT, tilted};

/// Restore a strip of steady, opaque glass. A fade, tilt or cut corner needs the full compositor.
pub(crate) unsafe fn repaint_strip(hwnd: HWND, bits: *mut u32, w: i32, strip: RECT, draw: impl FnOnce()) -> bool {
    let (id, h) = (hwnd as isize, strip.bottom);
    if bits.is_null() || PICTURE.get().is_some() || tilted(hwnd) {
        return false;
    }
    CACHE.with_borrow_mut(|c| {
        let Some(e) = c.get_mut(&id) else { return false };
        let len = (w * h) as usize;
        if (e.stale && e.key.gpu) || e.fade.is_some() || (e.key.w, e.key.h) != (w, h) || e.baked.len() != len || e.last.len() != len
            || e.spans.iter().any(|&(a, b)| strip.left < a || strip.right > b) {
            return false;
        }
        let rows = || (0..h).map(|y| (y * w + strip.left) as usize..(y * w + strip.right) as usize);
        GdiFlush();
        let frame = std::slice::from_raw_parts_mut(bits, len);
        for r in rows() {
            frame[r.clone()].copy_from_slice(&e.baked[r]);
        }
        draw();
        GdiFlush();
        let frame = std::slice::from_raw_parts_mut(bits, len);
        TILT.with_borrow_mut(|m| {
            let mut t = m.get_mut(&id);
            for r in rows() {
                let px = &mut frame[r.clone()];
                px.iter_mut().for_each(|p| *p |= 0xFF00_0000);
                e.last[r.clone()].copy_from_slice(px);
                if let Some(t) = &mut t && t.frame.len() == len {
                    t.frame[r].copy_from_slice(px);
                }
            }
        });
        true
    })
}

/// A frame as a 32-bit BMP, top row first (the alpha is the glass's own): what `present` writes to `PICTURE`.
pub(super) fn picture(file: &std::path::Path, frame: &[u32], w: i32, h: i32) {
    let bytes = frame.len() as u32 * 4;
    let mut out = Vec::with_capacity(54 + bytes as usize);
    out.extend_from_slice(b"BM");
    for v in [54 + bytes, 0, 54, 40, w as u32, (-h) as u32] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&[1, 0, 32, 0]); // one plane, 32 bits
    for v in [0u32, bytes, 2835, 2835, 0, 0] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend(frame.iter().flat_map(|p| p.to_le_bytes()));
    let _ = std::fs::write(file, out);
}
