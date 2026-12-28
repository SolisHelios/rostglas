//! topbar: the parked files and the clipboard: a row's click and Ctrl+C put its file there, Ctrl+V parks the files that
//! are on it. run/hook.rs asks `clip_key` about V and C.

use super::*;
use std::sync::atomic::{AtomicU32, AtomicUsize};
use winrust_common::shortcuts::MOD_CONTROL;
use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, IsClipboardFormatAvailable};

const CF_HDROP: u32 = 15;
// WM_FILES' wp: 0 a worker has answered, PASTE and from ROW (+ the row) on what the keyboard hook asks for
const PASTE: usize = 1;
const ROW: usize = 2;
static PASTED: Mutex<Vec<String>> = Mutex::new(Vec::new()); // the paths read off the clipboard
static PASTING: AtomicBool = AtomicBool::new(false);
static KEYS: AtomicUsize = AtomicUsize::new(0); // what the keyboard hook may take now (`state`)

/// The CF_HDROP block of one file: a DROPFILES header (20 bytes, wide), the path, and two zeros.
fn drop_block(path: &str) -> Vec<u8> {
    let mut b = Vec::new();
    for word in [20u32, 0, 0, 0, 1] {
        b.extend(word.to_le_bytes()); // pFiles, pt.x, pt.y, fNC, fWide
    }
    b.extend(path.encode_utf16().chain([0, 0]).flat_map(u16::to_le_bytes));
    b
}

/// A click on a row: the file goes to the clipboard, Ctrl+V in Explorer then copies it.
pub(in crate::island) unsafe fn copy(h: HWND, i: usize) {
    let Some(path) = LIST.with_borrow(|l| l.get(i).filter(|p| !p.gone).map(|p| p.path.clone())) else { return };
    if crate::hist::set_bytes(h, CF_HDROP, &drop_block(&path)) {
        say(t!("Скопировано", "Copied", ar: "تم النسخ", tw: "已複製", zh: "已复制", ja: "コピーしました", pt: "Copiado", cs: "Zkopírováno", es: "Copiado", de: "Kopiert", fr: "Copié", tr: "Kopyalandı", ko: "복사됨", uk: "Скопійовано"));
    }
}

/// WM_FILES: a worker has answered (0), or the keyboard hook asks for a paste or a row's copy.
pub(in crate::island) unsafe fn message(h: HWND, wp: usize) {
    match wp {
        0 => {
            take(); // the looker's
            park(&std::mem::take(&mut *PASTED.lock().unwrap())); // the paste's
            phone::answer(); // the copy's for the phone
        }
        PASTE => paste(),
        _ => copy(h, wp - ROW),
    }
}

/// The clipboard's files into the list. Explorer renders them only when asked and may take its time: on a thread of
/// its own, as `hist::on_update` reads.
fn paste() {
    crate::shared::spawn_one(&PASTING, || unsafe {
        if !crate::hist::open_clipboard(null_mut()) {
            return;
        }
        let hd = GetClipboardData(CF_HDROP);
        let paths = if hd.is_null() { Vec::new() } else { crate::pins::dropped_files(hd as _) };
        CloseClipboard(); // the memory stays the clipboard's: no DragFinish
        *PASTED.lock().unwrap() = paths;
        PostMessageW(HWND_ISL.load(Relaxed) as HWND, WM_FILES, 0, 0);
    });
}

/// What the timer leaves for the hook: 0 the keys are not the island's, PASTE the pointer is on the open island, ROW + i
/// it is on the row of a file that is there.
fn state(on_it: bool, row: Option<usize>) -> usize {
    match (on_it, row) {
        (false, _) => 0,
        (true, None) => PASTE,
        (true, Some(i)) => ROW + i,
    }
}

/// From the island's timer: what the hook may take from now on.
pub(super) fn leave(on_it: bool, row: Option<usize>) {
    KEYS.store(state(on_it, row), Relaxed);
}

/// What a key means to the island, as WM_FILES' wp: V over a copied file or C over a row, with Ctrl and nothing else.
fn claim(state: usize, vk: u32, mods: u32, file_copied: bool) -> Option<usize> {
    match u8::try_from(vk) {
        _ if state == 0 || mods != MOD_CONTROL => None,
        Ok(b'V') if file_copied => Some(PASTE),
        Ok(b'C') if state >= ROW => Some(state),
        _ => None,
    }
}

/// One event of V or C: is it swallowed, and what is posted. `taken` is the key swallowed until it is let go, `held`
/// says it was down already (a repeat of one that went to the program). A release always goes on.
fn step(taken: &mut u32, vk: u32, down: bool, held: bool, claim: Option<usize>) -> (bool, Option<usize>) {
    if !down {
        if *taken == vk {
            *taken = 0;
        }
        return (false, None);
    }
    if *taken == vk {
        return (true, None); // its repeats do nothing more
    }
    match claim {
        Some(wp) if !held => {
            *taken = vk;
            (true, Some(wp))
        }
        _ => (false, None),
    }
}

/// The keyboard hook asks about V and C; true: the key is the island's. Runs on the hook's thread: nothing slow here,
/// the clipboard is only asked what it holds.
pub(crate) unsafe fn clip_key(vk: u32, down: bool, mods: u32) -> bool {
    static TAKEN: AtomicU32 = AtomicU32::new(0);
    let state = KEYS.load(Relaxed);
    let file = state != 0 && vk == u32::from(b'V') && IsClipboardFormatAvailable(CF_HDROP) != 0;
    let mut taken = TAKEN.load(Relaxed);
    // a swallowed key never counts as held: the async state only sees what got through
    let (swallow, post) = step(&mut taken, vk, down, GetAsyncKeyState(vk as i32) < 0, claim(state, vk, mods, file));
    TAKEN.store(taken, Relaxed);
    if let Some(wp) = post {
        PostMessageW(HWND_ISL.load(Relaxed) as HWND, WM_FILES, wp, 0);
    }
    swallow
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_on_the_clipboard_is_a_wide_drop_block() {
        let b = drop_block(r"C:\ä");
        assert_eq!(&b[..20], [20u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0]);
        let wide: Vec<u16> = b[20..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        assert_eq!(wide, "C:\\ä\0\0".encode_utf16().collect::<Vec<_>>());
    }

    #[test]
    fn only_ctrl_v_with_a_file_and_ctrl_c_on_a_row_are_taken() {
        use winrust_common::shortcuts::{MOD_ALT, MOD_SHIFT, MOD_WIN};
        let (v, c) = (u32::from(b'V'), u32::from(b'C'));
        let (on, row) = (state(true, None), state(true, Some(3)));
        assert_eq!(claim(on, v, MOD_CONTROL, true), Some(PASTE));
        assert_eq!(claim(row, v, MOD_CONTROL, true), Some(PASTE));
        assert_eq!(claim(on, v, MOD_CONTROL, false), None); // text on the clipboard
        assert_eq!(claim(on, c, MOD_CONTROL, false), None); // beside the rows, or on a file that is gone
        assert_eq!(claim(state(false, Some(3)), c, MOD_CONTROL, false), None); // the pointer is elsewhere
        assert_eq!(claim(state(false, None), v, MOD_CONTROL, true), None);
        for mods in [0, MOD_CONTROL | MOD_ALT, MOD_CONTROL | MOD_SHIFT, MOD_CONTROL | MOD_WIN] {
            assert_eq!((claim(on, v, mods, true), claim(row, c, mods, false)), (None, None), "{mods}");
        }
    }

    #[test]
    fn the_row_under_the_pointer_comes_back_from_the_state() {
        for i in 0..MAX {
            let wp = claim(state(true, Some(i)), u32::from(b'C'), MOD_CONTROL, false);
            assert_eq!(wp.map(|wp| wp - ROW), Some(i));
        }
        assert_eq!((state(false, None), state(true, None)), (0, PASTE));
    }

    #[test]
    fn a_taken_key_stays_taken_until_let_go_and_fires_once() {
        let v = u32::from(b'V');
        let mut taken = 0;
        assert_eq!(step(&mut taken, v, true, false, Some(PASTE)), (true, Some(PASTE)));
        assert_eq!(step(&mut taken, v, true, false, Some(PASTE)), (true, None));
        assert_eq!(step(&mut taken, v, true, false, None), (true, None)); // the pointer has left meanwhile
        assert_eq!(step(&mut taken, v, false, false, None), (false, None));
        assert_eq!(step(&mut taken, v, true, false, None), (false, None));
        // held down in the program, then the pointer comes onto the island
        assert_eq!(step(&mut taken, v, true, true, Some(PASTE)), (false, None));
    }
}
