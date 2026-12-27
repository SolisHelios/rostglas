//! A hint of the wallpaper's main colour in the glass (glass.txt `color`, 0 = off). The picture is read on a thread of
//! its own, at start and when Windows says the wallpaper changed; a grey picture leaves the glass neutral.

use super::*;
use super::capture::CACHE;
use std::os::windows::ffi::OsStringExt;

/// Posted to the bar: the colour changed.
pub(crate) const CHANGED: u32 = WM_APP + 33;
const SIDE: i32 = 64; // the picture is shrunk to this before its pixels are counted

/// 0: no colour, else 1 << 16 | hue in degrees << 7 | saturation in percent.
static HUE: AtomicU32 = AtomicU32::new(0);
static TURN: AtomicU32 = AtomicU32::new(0);

/// What the surfaces compare to see that the colour changed.
pub(crate) fn bits() -> u32 {
    HUE.load(Relaxed)
}

fn get() -> Option<(f32, f32)> {
    let v = bits();
    (v != 0).then(|| ((v >> 7 & 511) as f32, (v & 127) as f32 / 100.0))
}

fn pack((h, s): (f32, f32)) -> u32 {
    1 << 16 | (h.round() as u32 % 360) << 7 | (s * 100.0).round() as u32
}

/// The glass's tint: pale on light glass, deep on dark, so the text on it reads as before.
pub(super) fn tint(strength: u8, light: bool) -> Option<Color> {
    let (h, s) = get().filter(|_| strength > 0)?;
    let [r, g, b] = hsl(h, s, if light { 0.7 } else { 0.35 });
    Some(Color::rgba(r, g, b, strength as f32 / 100.0))
}

/// The same hue, stronger, as 0x00RRGGBB (the island's glow to the music); white without one.
pub(crate) fn bright(strength: u8) -> u32 {
    let Some((h, s)) = get().filter(|_| strength > 0) else { return 0xFF_FFFF };
    let [r, g, b] = hsl(h, s.max(0.8), 0.65).map(|v| (v * 255.0).round() as u32);
    r << 16 | g << 8 | b
}

/// Hue in degrees, saturation and lightness 0..1, as red, green and blue 0..1.
fn hsl(h: f32, s: f32, l: f32) -> [f32; 3] {
    let a = s * l.min(1.0 - l);
    [0.0, 8.0, 4.0].map(|n| {
        let k = (n + h / 30.0) % 12.0;
        l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    })
}

/// The main colour of a picture (0x00RRGGBB pixels) as (hue in degrees, saturation): the hue most of its colourful
/// pixels share, each counted by how colourful it is (a mean over all of them would be mud). None when hardly any is.
fn main_hue(px: &[u32]) -> Option<(f32, f32)> {
    // per 15 degrees of hue: weight, the hue as a vector, saturation
    let mut bins = [[0.0f32; 4]; 24];
    let mut colourful = 0;
    for &p in px {
        let [r, g, b] = [16, 8, 0].map(|s| (p >> s & 255) as f32);
        let max = r.max(g).max(b);
        let c = max - r.min(g).min(b);
        if c < 20.0 || c < max * 0.15 {
            continue;
        }
        let h = 60.0 * if max == r { ((g - b) / c).rem_euclid(6.0) } else if max == g { (b - r) / c + 2.0 } else { (r - g) / c + 4.0 };
        let (sin, cos) = h.to_radians().sin_cos();
        for (sum, v) in bins[(h / 15.0) as usize % 24].iter_mut().zip([c, c * cos, c * sin, c * c / max]) {
            *sum += v;
        }
        colourful += 1;
    }
    if colourful == 0 || colourful * 20 < px.len() {
        return None; // under 5 %: a grey picture
    }
    let around = |i: usize| [23, 0, 1].map(|d| bins[(i + d) % 24]).iter().fold([0.0f32; 4], |sum, bin| std::array::from_fn(|k| sum[k] + bin[k]));
    let [w, x, y, s] = (0..24).map(around).max_by(|a, b| a[0].total_cmp(&b[0]))?;
    Some((y.atan2(x).to_degrees().rem_euclid(360.0), (s / w).clamp(0.35, 0.75)))
}

/// The wallpaper, shrunk, as 0x00RRGGBB pixels; without one the desktop's own colour. None: missing or unreadable.
unsafe fn wallpaper() -> Option<Vec<u32>> {
    let mut path = [0u16; 1024];
    if SystemParametersInfoW(SPI_GETDESKWALLPAPER, path.len() as u32, path.as_mut_ptr().cast(), 0) == 0 {
        return None;
    }
    let n = path.iter().position(|&c| c == 0).unwrap_or(0);
    if n == 0 {
        let c = GetSysColor(COLOR_BACKGROUND); // 0x00BBGGRR
        return Some(vec![(c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255)]);
    }
    let file = std::path::PathBuf::from(std::ffi::OsString::from_wide(&path[..n]));
    let picture = winrust_common::wallpaper::bitmap(&file) as HBITMAP;
    if picture.is_null() {
        return None;
    }
    let px = shrink(picture);
    DeleteObject(picture);
    px
}

unsafe fn shrink(picture: HBITMAP) -> Option<Vec<u32>> {
    let mut size: BITMAP = std::mem::zeroed();
    if GetObjectW(picture, size_of::<BITMAP>() as i32, (&raw mut size).cast()) == 0 {
        return None;
    }
    let mut bi: BITMAPINFO = std::mem::zeroed();
    bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: SIDE, biHeight: -SIDE, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed() };
    let (from, to) = (CreateCompatibleDC(null_mut()), CreateCompatibleDC(null_mut()));
    let mut bits = null_mut();
    let small = CreateDIBSection(to, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    let mut px: Option<Vec<u32>> = None;
    if !from.is_null() && !to.is_null() && !small.is_null() && !bits.is_null() {
        let (was_from, was_to) = (SelectObject(from, picture), SelectObject(to, small));
        SetStretchBltMode(to, HALFTONE);
        SetBrushOrgEx(to, 0, 0, null_mut());
        if StretchBlt(to, 0, 0, SIDE, SIDE, from, 0, 0, size.bmWidth, size.bmHeight, SRCCOPY) != 0 {
            GdiFlush();
            px = Some(std::slice::from_raw_parts(bits as *const u32, (SIDE * SIDE) as usize).iter().map(|p| p & 0xFF_FFFF).collect());
        }
        SelectObject(from, was_from);
        SelectObject(to, was_to);
    }
    DeleteObject(small);
    DeleteDC(from);
    DeleteDC(to);
    px
}

/// Reads the wallpaper again; `CHANGED` is posted to the bar when its colour is another one.
pub(crate) fn reload() {
    let mine = TURN.fetch_add(1, Relaxed) + 1;
    crate::shared::spawn(move || unsafe {
        std::thread::sleep(Duration::from_millis(700)); // once the new picture is there; notices in a row make one read
        if TURN.load(Relaxed) != mine {
            return;
        }
        let new = wallpaper().and_then(|px| main_hue(&px)).map_or(0, pack);
        if TURN.load(Relaxed) == mine && HUE.swap(new, Relaxed) != new {
            PostMessageW(crate::BAR.load(Relaxed) as HWND, CHANGED, 0, 0);
        }
    });
}

/// Every surface with glass is painted again, and the island looks behind itself anew.
pub(crate) unsafe fn repaint() {
    let all: Vec<isize> = CACHE.with_borrow(|c| c.keys().copied().collect());
    for id in all {
        InvalidateRect(id as HWND, std::ptr::null(), 0);
    }
    crate::island::behind_changed();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grey_or_almost_black_picture_has_no_colour() {
        assert_eq!(main_hue(&[0x77_7777; 100]), None);
        assert_eq!(main_hue(&[[0x05_0508u32; 50], [0x0A_0A14; 50]].concat()), None);
        assert_eq!(main_hue(&[]), None);
    }

    #[test]
    fn blue_between_grey_areas_is_blue() {
        let px = [[0x80_8080u32; 60].as_slice(), &[0x20_60C0; 35], &[0xC0_3020; 5]].concat();
        let (h, s) = main_hue(&px).unwrap();
        assert!((h - 216.0).abs() < 1.0 && s == 0.75, "{h} {s}");
        let packed = pack((h, s));
        assert_eq!([packed >> 7 & 511, packed & 127], [216, 75]);
    }

    #[test]
    fn a_dull_cast_is_a_colour() {
        let px = [[0x46_4A4Au32; 60], [0x30_4848; 60]].concat();
        assert_eq!(main_hue(&px).map(|(h, s)| (h.round(), s)), Some((180.0, 0.35)));
    }

    #[test]
    fn hsl_gives_the_primaries() {
        assert_eq!(hsl(0.0, 1.0, 0.5), [1.0, 0.0, 0.0]);
        assert_eq!(hsl(240.0, 1.0, 0.5), [0.0, 0.0, 1.0]);
    }
}
