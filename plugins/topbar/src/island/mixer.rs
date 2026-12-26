//! topbar: a volume slider for every app that makes a sound, under the open island (Core Audio sessions, after
//! rust-settings' audio.rs). A worker that stays does all the COM, as for the bar's own volume (status::poll_volume),
//! so none of it runs while the window procedure holds a borrow. It reads only while the island is open.

use super::*;
use super::wnd::button_at;
use std::sync::atomic::AtomicU32;
use std::sync::mpsc::{Sender, channel};
use windows::Win32::{
    Media::Audio::{AudioSessionStateActive, DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eRender},
    System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
};
use windows::core::Interface;
use winrust_common::audio::{default_device, dev_id};

const MAX_ROWS: usize = 4;
pub(super) const ROW_H: f32 = 26.0; // logical px
pub(super) const ROWS_H: f32 = MAX_ROWS as f32 * ROW_H;
pub(super) const BLOCK_H: f32 = 44.0; // Claude's critter and quota, between the content and the rows

/// One program file that has audio sessions.
#[derive(Clone, PartialEq)]
pub(super) struct App {
    pub(super) key: String, // the exe's path, lower case
    pub(super) name: String,
    pub(super) pct: i32,
    pub(super) active: bool, // it is playing now
}

enum Ask {
    Read(u32),
    Set(String, f32),
    Close,
}

thread_local! {
    static SHOWN: RefCell<Vec<App>> = const { RefCell::new(Vec::new()) };
    static DRAG: Cell<Option<usize>> = const { Cell::new(None) };
    static ASKED: Cell<u64> = const { Cell::new(0) }; // when the sessions were last asked for, 0: not since it opened
}
/// Moves on with every volume set by hand: a reading asked for before that is out of date.
static TURN: AtomicU32 = AtomicU32::new(0);
static ANSWER: Mutex<Option<(u32, Vec<App>)>> = Mutex::new(None);

/// The rows under the open island.
pub(super) fn rows() -> Vec<App> {
    SHOWN.with_borrow(Clone::clone)
}

pub(super) fn count() -> usize {
    SHOWN.with_borrow(Vec::len)
}

/// Where the content of an open island `h` tall ends (no lower than the open island without what hangs under it), and
/// where its volume rows hang: Claude's block lies between.
pub(super) fn split(h: i32, has_media: bool) -> (i32, i32) {
    let base = if has_media { EXPANDED.1 } else { EXPANDED_IDLE.1 };
    let bh = h.min(sc((base + if notch() { NOTCH_EXTRA } else { 0.0 }) as i32));
    (bh, bh + sc(BLOCK_H as i32))
}

/// Claude's block, under content `bh` tall.
pub(super) fn block(w: i32, bh: i32) -> RECT {
    let r = row(w, bh - sc(4));
    RECT { bottom: r.top + sc(BLOCK_H as i32), ..r }
}

pub(super) fn row(w: i32, top: i32) -> RECT {
    RECT { left: sc(10), top, right: w - sc(10), bottom: top + sc(ROW_H as i32) }
}

/// The rows that fit whole into `h`, hanging under the content (`bh` tall).
pub(super) fn slots(w: i32, bh: i32, h: i32, rows: usize) -> Vec<(RECT, Btn)> {
    (0..rows).map(|i| (row(w, bh - sc(4) + i as i32 * sc(ROW_H as i32)), Btn::App(i))).take_while(|(r, _)| r.bottom <= h).collect()
}

/// The slider's stretch of a row: the name is left of it, the percent right.
fn track(r: &RECT) -> RECT {
    RECT { left: r.left + sc(94), right: r.right - sc(46), ..*r }
}

/// The volume a pointer at `x` asks for.
pub(super) fn percent(r: &RECT, x: i32) -> i32 {
    let t = track(r);
    (((x - t.left) as f32 / (t.right - t.left).max(1) as f32).clamp(0.0, 1.0) * 100.0).round() as i32
}

/// A new reading: rows stay where they are until the island closes, apps that start to play are added.
pub(super) fn merge(rows: &mut Vec<App>, read: &[App]) {
    for row in rows.iter_mut() {
        if let Some(a) = read.iter().find(|a| a.key == row.key) {
            row.pct = a.pct;
        }
    }
    for a in read.iter().filter(|a| a.active) {
        if rows.len() < MAX_ROWS && !rows.iter().any(|r| r.key == a.key) {
            rows.push(a.clone());
        }
    }
}

/// From the island's timer: asks about once a second while it is open, and lets go of everything after.
pub(super) unsafe fn tick(t: u64) {
    let (open, drawn) = ST.with_borrow(|s| (s.hover || s.pinned, s.h > (COMPACT.1 + EXPANDED_IDLE.1) / 2.0));
    if open {
        if t.saturating_sub(ASKED.get()) >= 1000 {
            ASKED.set(t);
            ask(Ask::Read(TURN.load(Relaxed)));
        }
    } else {
        if ASKED.replace(0) != 0 {
            ask(Ask::Close);
        }
        if !drawn {
            SHOWN.with_borrow_mut(Vec::clear); // kept while the open content is still drawn on the way down
        }
    }
}

/// The worker's answer has come.
pub(super) unsafe fn take(h: HWND) {
    let Some((turn, read)) = ANSWER.lock().unwrap().take() else { return };
    if turn != TURN.load(Relaxed) || !ST.with_borrow(|s| s.hover || s.pinned) {
        return;
    }
    let changed = SHOWN.with_borrow_mut(|rows| {
        let before = rows.clone();
        merge(rows, &read);
        *rows != before
    });
    if changed {
        ST.with_borrow_mut(|s| s.dirty = true);
        SetTimer(h, TIMER, FRAME_MS, None);
    }
}

unsafe fn set(i: usize, pct: i32) {
    let pct = pct.clamp(0, 100);
    let key = SHOWN.with_borrow_mut(|rows| {
        rows.get_mut(i).map(|a| {
            a.pct = pct;
            a.key.clone()
        })
    });
    if let Some(key) = key {
        TURN.fetch_add(1, Relaxed);
        ask(Ask::Set(key, pct as f32 / 100.0));
        ST.with_borrow_mut(|s| s.dirty = true);
    }
}

/// A click on a row: on the slider it sets the volume and starts a drag, beside it nothing happens.
pub(super) unsafe fn press(h: HWND, i: usize, r: &RECT, x: i32) {
    let t = track(r);
    if (t.left - sc(6)..t.right + sc(6)).contains(&x) {
        SetCapture(h); // before DRAG: a WM_CAPTURECHANGED it sends must not undo it
        DRAG.set(Some(i));
        set(i, percent(r, x));
    }
}

/// The row being dragged while a mouse button is down: it holds the island open.
pub(super) unsafe fn dragging(pressed: bool) -> Option<usize> {
    if !pressed && DRAG.take().is_some() {
        ReleaseCapture(); // the button came up where no message reached us
    }
    DRAG.get()
}

/// The drag and the wheel over the rows; false: not ours.
pub(super) unsafe fn mouse(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
    let mut p = POINT { x: (lp & 0xFFFF) as i16 as i32, y: (lp >> 16 & 0xFFFF) as i16 as i32 };
    match msg {
        WM_MOUSEMOVE => {
            let Some(i) = DRAG.get().filter(|_| wp & 1 != 0) else { return false }; // 1: the left button is down
            let w = ST.with_borrow(|s| sc(s.w as i32));
            set(i, percent(&row(w, 0), p.x));
            true
        }
        WM_LBUTTONUP => {
            let held = DRAG.take().is_some();
            if held {
                ReleaseCapture();
            }
            held
        }
        WM_CAPTURECHANGED => {
            DRAG.set(None);
            false
        }
        WM_MOUSEWHEEL => {
            ScreenToClient(h, &mut p); // the wheel alone comes in screen coordinates
            let Some((_, Btn::App(i))) = button_at(p.x, p.y) else { return false };
            let steps = crate::bar_input::wheel_notches(-100 - i as i32, wp); // a remainder of its own for each row
            let pct = SHOWN.with_borrow(|rows| rows.get(i).map(|a| a.pct));
            if let Some(pct) = pct.filter(|_| steps != 0) {
                set(i, pct + 5 * steps);
                SetTimer(h, TIMER, FRAME_MS, None);
            }
            true
        }
        _ => false,
    }
}

/// A row: the name, a line like the track's position, the percent.
pub(super) unsafe fn paint(dc: HDC, r: RECT, a: &App, hot: bool, font: HFONT, [bg, white, dim, accent]: [u32; 4]) {
    let t = track(&r);
    SelectObject(dc, font);
    text(dc, &a.name, RECT { left: r.left + sc(6), right: t.left - sc(8), ..r }, white, DT_LEFT);
    let (cy, th) = ((r.top + r.bottom) / 2, sc(if hot { 5 } else { 3 }).max(2));
    let bar = RECT { left: t.left, top: cy - th / 2, right: t.right, bottom: cy - th / 2 + th };
    round_fill(dc, bar, mix(bg, white, 0.18), th as f32);
    if a.pct > 0 {
        let x = t.left + (t.right - t.left) * a.pct / 100;
        round_fill(dc, RECT { right: x.max(t.left + th), ..bar }, if hot { accent } else { mix(bg, white, 0.85) }, th as f32);
    }
    text(dc, &format!("{}%", a.pct), RECT { left: t.right + sc(4), right: r.right - sc(6), ..r }, dim, DT_RIGHT);
}

unsafe fn ask(a: Ask) {
    thread_local!(static TX: RefCell<Option<Sender<Ask>>> = const { RefCell::new(None) });
    if TX.with_borrow(Option::is_none) {
        let (tx, rx) = channel::<Ask>();
        let started = crate::shared::spawn(move || {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let mut held: Vec<(String, ISimpleAudioVolume)> = vec![];
            for a in rx {
                match a {
                    Ask::Read(turn) => {
                        let (apps, volumes) = sessions();
                        held = volumes;
                        *ANSWER.lock().unwrap() = Some((turn, apps));
                        PostMessageW(HWND_ISL.load(Relaxed) as HWND, WM_MIXER, 0, 0);
                    }
                    Ask::Set(key, v) => held.iter().filter(|s| s.0 == key).for_each(|s| {
                        let _ = s.1.SetMasterVolume(v, null());
                    }),
                    Ask::Close => held.clear(),
                }
            }
        });
        if !started {
            return;
        }
        TX.set(Some(tx));
    }
    TX.with_borrow(|tx| tx.as_ref().map(|tx| tx.send(a)));
}

/// Every app's sessions on every playback device (an app can have a device of its own), one entry per program file.
unsafe fn sessions() -> (Vec<App>, Vec<(String, ISimpleAudioVolume)>) {
    let mut apps: Vec<App> = vec![];
    let mut volumes = vec![];
    let default = default_device(false);
    let used = default.as_ref().and_then(dev_id);
    let mut devices: Vec<IMMDevice> = default.into_iter().collect();
    if let Ok(all) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL).and_then(|e| e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)) {
        devices.extend((0..all.GetCount().unwrap_or(0)).filter_map(|i| all.Item(i).ok()).filter(|d| dev_id(d) != used));
    }
    for d in devices {
        let Ok(list) = d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None).and_then(|m| m.GetSessionEnumerator()) else { continue };
        for s in (0..list.GetCount().unwrap_or(0)).filter_map(|i| list.GetSession(i).ok()).filter_map(|s| s.cast::<IAudioSessionControl2>().ok()) {
            if s.IsSystemSoundsSession().0 == 0 {
                continue; // S_OK: the system sounds
            }
            let Some(exe) = s.GetProcessId().ok().filter(|&p| p != 0).and_then(winrust_common::proc::exe_path) else { continue };
            let Ok(v) = s.cast::<ISimpleAudioVolume>() else { continue };
            let Ok(level) = v.GetMasterVolume() else { continue };
            let pct = (level * 100.0).round() as i32;
            let active = s.GetState().is_ok_and(|x| x == AudioSessionStateActive);
            let key = exe.to_lowercase();
            match apps.iter_mut().find(|a| a.key == key) {
                Some(a) => {
                    if active && !a.active {
                        (a.active, a.pct) = (true, pct);
                    }
                }
                None => apps.push(App { key: key.clone(), name: crate::mac::app_name(&exe), pct, active }),
            }
            volumes.push((key, v));
        }
    }
    (apps, volumes)
}

/// The sound goes to the next output in the list (with two of them: to the other one).
pub(super) fn next_output() {
    let d = winrust_common::audio::devices(false);
    if d.len() > 1 {
        let cur = d.iter().position(|x| x.default).unwrap_or(0);
        winrust_common::audio::set_default(&d[(cur + 1) % d.len()].id);
    }
}
