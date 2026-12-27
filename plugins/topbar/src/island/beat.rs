//! The island's rim glows to the music (Opt::NoIslandBeat turns it off). The default output's peak meter is read on a
//! thread of its own while frames ask for it; the glow is laid over a kept copy of the finished frame, so the glass
//! under it is neither made anew nor looked for again.

use super::*;
use std::sync::atomic::{AtomicU32, AtomicU64};
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

pub(super) const BEAT_MS: u32 = 40; // about 25 frames a second
const STEPS: f32 = 20.0; // strengths told apart: a smaller change is not drawn
const EDGE: f32 = 220.0; // how much of the pixel on the very edge the strongest glow takes, of 255

/// The rim's strength from the sound's peaks: how far the level is above its running mean (loud music has an almost
/// even level). Up fast, down softly.
#[derive(Default)]
struct Beat {
    mean: f32,
    out: f32,
}

impl Beat {
    fn step(&mut self, peak: f32, dt: f32) -> f32 {
        let peak = if peak.is_finite() { peak.clamp(0.0, 1.0) } else { 0.0 };
        let to = ((peak - self.mean) / self.mean.max(0.1) * 4.0).clamp(0.0, 1.0);
        self.mean += (peak - self.mean) * (1.0 - (-dt * 1.5).exp());
        let rate = if to > self.out { 30.0 } else { 7.0 };
        self.out += (to - self.out) * (1.0 - (-dt * rate).exp());
        self.out
    }
}

#[derive(Default)]
struct Rim {
    beat: Beat,
    at: Option<Instant>,
    on: bool,
    level: u8, // of STEPS
    /// The last finished frame without the glow, its size, corner diameter and gap to the screen's edge.
    frame: Vec<u32>,
    w: i32,
    h: i32,
    d: f32,
    gap: i32,
}

impl Rim {
    fn lay(&self, px: &mut [u32]) {
        if self.level == 0 {
            return;
        }
        let colour = crate::liquid::hue::bright(winrust_common::style::glass_cfg().color);
        let r = (self.d / 2.0).min(self.w.min(self.h) as f32 / 2.0);
        glow(px, self.w, r, notch(), sc(7).max(2) as f32, colour, f32::from(self.level) / STEPS * EDGE);
    }
}

thread_local! {
    static RIM: RefCell<Rim> = RefCell::default();
}
static PEAK: AtomicU32 = AtomicU32::new(0); // f32 bits
static ASKED: AtomicU64 = AtomicU64::new(0); // when a frame last wanted the level
static READING: AtomicBool = AtomicBool::new(false);

/// A tick of the island's timer, `on` while music plays and the island is there to show it. True when the glow's
/// strength changed and has to be drawn (once more without it after the end).
pub(super) fn tick(on: bool) -> bool {
    RIM.with_borrow_mut(|r| {
        let level = if on {
            ASKED.store(now(), Relaxed);
            crate::shared::spawn_one(&READING, || unsafe { read() });
            let at = Instant::now();
            let dt = r.at.replace(at).map_or(0.04, |was| (at - was).as_secs_f32().min(0.1));
            (r.beat.step(f32::from_bits(PEAK.load(Relaxed)), dt) * STEPS).round() as u8
        } else {
            (r.beat, r.at) = (Beat::default(), None);
            0
        };
        r.on = on;
        std::mem::replace(&mut r.level, level) != level
    })
}

pub(super) fn on() -> bool {
    RIM.with_borrow(|r| r.on)
}

/// Keeps the finished frame (premultiplied) for the glow's own frames and lays the glow over this one.
pub(super) fn over(px: &mut [u32], w: i32, h: i32, d: f32, gap: i32) {
    RIM.with_borrow_mut(|r| {
        r.frame.clear();
        r.frame.extend_from_slice(px);
        (r.w, r.h, r.d, r.gap) = (w, h, d, gap);
        r.lay(px);
    });
}

/// A frame for the glow alone: the kept one with the glow as strong as it is now.
pub(super) unsafe fn redraw(hwnd: HWND) {
    let (w, h, gap) = RIM.with_borrow(|r| (r.w, r.h, r.gap));
    if w <= 0 || h <= 0 {
        return;
    }
    let screen = GetDC(null_mut());
    let dc = CreateCompatibleDC(screen);
    let (bmp, bits) = crate::mac::dib(screen, w, h);
    if !dc.is_null() && !bmp.is_null() && !bits.is_null() {
        let old = SelectObject(dc, bmp);
        let px = std::slice::from_raw_parts_mut(bits, (w * h) as usize);
        RIM.with_borrow(|r| {
            px.copy_from_slice(&r.frame);
            r.lay(px);
        });
        super::draw::show(hwnd, screen, dc, w, h, gap);
        SelectObject(dc, old);
    }
    DeleteObject(bmp);
    DeleteDC(dc);
    ReleaseDC(null_mut(), screen);
}

/// Lays a soft light along the inside of the shape of a premultiplied frame `w` wide: `colour` (0x00RRGGBB), `strength`
/// of 255 on the edge, gone `band` px inside; alpha stays. `r`: the corner radius; a notch's upper corners lie above
/// the frame, so it has no light on top (as in `glass::rim`).
fn glow(px: &mut [u32], w: i32, r: f32, notched: bool, band: f32, colour: u32, strength: f32) {
    let h = px.len() as i32 / w;
    let up = if notched { r } else { 0.0 };
    let (hw, hh, cy) = (w as f32 / 2.0, (h as f32 + up) / 2.0, (h as f32 - up) / 2.0);
    for (y, row) in px.chunks_exact_mut(w as usize).enumerate() {
        let qy = (y as f32 + 0.5 - cy).abs();
        // a row away from the top, the bottom and the corners has light at its two ends only
        let len = row.len();
        let ends = if hh - qy >= r.max(band) { (band.ceil() as usize).min(len) } else { len };
        for x in (0..ends).chain(ends.max(len - ends)..len) {
            let (ex, ey) = ((x as f32 + 0.5 - hw).abs() - hw, qy - hh);
            let (cx, cz) = (ex + r, ey + r);
            let depth = -(if cx > 0.0 && cz > 0.0 { cx.hypot(cz) - r } else { ex.max(ey) });
            if depth >= band {
                continue;
            }
            let k = 1.0 - depth.max(0.0) / band;
            let f = (strength * k * k).min(255.0) as u32;
            let old = row[x];
            let a = old >> 24;
            let mix = |s: u32| (((old >> s & 255) * (255 - f) + (colour >> s & 255) * a / 255 * f) / 255) << s;
            row[x] = a << 24 | mix(16) | mix(8) | mix(0);
        }
    }
}

/// The reading thread: ends half a second after the last frame asked.
unsafe fn read() {
    let com = CoInitializeEx(None, COINIT_MULTITHREADED);
    let mut meter: Option<(String, IAudioMeterInformation)> = None;
    let mut looks = 0u32;
    while now().saturating_sub(ASKED.load(Relaxed)) < 500 {
        // once a second: Windows may play on another device now
        if looks.is_multiple_of(25) {
            let device = winrust_common::audio::default_device(false);
            let id = device.as_ref().and_then(winrust_common::audio::dev_id);
            if meter.as_ref().map(|m| &m.0) != id.as_ref() {
                meter = device.zip(id).and_then(|(d, id)| d.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None).ok().map(|m| (id, m)));
            }
        }
        looks = looks.wrapping_add(1);
        let peak = meter.as_ref().and_then(|m| m.1.GetPeakValue().ok());
        if peak.is_none() {
            meter = None; // the device is gone: looked for again within a second
        }
        PEAK.store(peak.unwrap_or(0.0).to_bits(), Relaxed);
        std::thread::sleep(Duration::from_millis(u64::from(BEAT_MS)));
    }
    PEAK.store(0, Relaxed);
    drop(meter);
    if com.is_ok() {
        CoUninitialize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_even_level_fades_out_and_a_hit_lights_up() {
        let mut beat = Beat::default();
        for _ in 0..200 {
            beat.step(0.6, 0.04);
        }
        assert!(beat.out < 0.01, "{}", beat.out);
        let hit = beat.step(1.0, 0.04);
        assert!(hit > 0.5 && hit <= 1.0, "{hit}");
        for _ in 0..20 {
            beat.step(0.6, 0.04);
        }
        assert!(beat.out < 0.1, "{}", beat.out);
        for peak in [9.0, -1.0, f32::NAN, 1.0] {
            assert!((0.0..=1.0).contains(&beat.step(peak, 0.04)));
        }
    }

    #[test]
    fn the_glow_stays_at_the_edge_and_inside_the_alpha() {
        for notched in [false, true] {
            let mut px = vec![0x8040_4040u32; 100 * 40];
            glow(&mut px, 100, 12.0, notched, 6.0, 0xFF_FFFF, 255.0);
            let at = |x: usize, y: usize| px[y * 100 + x];
            assert_eq!(at(50, 20), 0x8040_4040);
            assert!(at(50, 39) > 0x8040_4040);
            assert_eq!(at(50, 0) == 0x8040_4040, notched, "a notch has no light on top");
            assert!(px.iter().all(|&p| p >> 24 == 0x80 && [16, 8, 0].iter().all(|&s| p >> s & 255 <= 0x80)));
        }
    }
}
