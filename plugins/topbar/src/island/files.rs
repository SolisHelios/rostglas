//! topbar: files parked in the island. Only their paths are kept, never a file is touched: one per line in
//! `%APPDATA%\topbar-island-files.txt`. Dropped on the island; a click on a row puts the file on the clipboard,
//! its x forgets it. A closed pill names how many there are. With the pointer on the open island Ctrl+V parks the files
//! on the clipboard and Ctrl+C over a row is the click (files/clip.rs).
//! With a folder for the phone named, each row has a button that copies its file there (files/phone.rs).

use super::*;
use std::io::Read;

mod clip;
pub(super) mod phone;
pub(crate) use clip::clip_key;
pub(super) use clip::{copy, message};

const MAX: usize = 5;
const LONGEST: usize = 1024; // bytes of a path
pub(super) const ROWS_H: f32 = MAX as f32 * mixer::ROW_H;
pub(super) const ROOM: f32 = 28.0; // the pill at rest is this much wider for the number, logical px

#[derive(Clone)]
pub(super) struct Parked {
    path: String,
    gone: bool, // the original was not there at the last look
}

#[derive(PartialEq, Debug)]
enum Put {
    New,
    Known,
    Full,
    Bad,
}

thread_local! {
    static LIST: RefCell<Vec<Parked>> = RefCell::new(parse(&read()));
    static ASKED: Cell<bool> = const { Cell::new(false) }; // the originals were looked for since it opened
    static BEGAN_ON: Cell<Option<bool>> = const { Cell::new(None) }; // the button is down: did it go down on the island
    static SHOWN: Cell<usize> = const { Cell::new(0) }; // the number on the island as it is now
}
static MISSING: Mutex<Option<Vec<String>>> = Mutex::new(None); // the looker's answer
static LOOKING: AtomicBool = AtomicBool::new(false);

fn file() -> std::path::PathBuf {
    crate::appdata_file("topbar-island-files.txt")
}

/// The saved list's text. The file is the user's and this process may be elevated: only so much of it is read.
fn read() -> String {
    let mut bytes = Vec::new();
    if let Ok(f) = std::fs::File::open(file()) {
        let _ = f.take(64 * 1024).read_to_end(&mut bytes);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// A path into the list. It is text only, never opened or run.
fn put(list: &mut Vec<Parked>, path: &str) -> Put {
    if path.len() > LONGEST || path.chars().any(char::is_control) || !std::path::Path::new(path).is_absolute() {
        return Put::Bad;
    }
    let low = path.to_lowercase();
    if let Some(p) = list.iter_mut().find(|p| p.path.to_lowercase() == low) {
        p.gone = false;
        return Put::Known;
    }
    if list.len() >= MAX {
        return Put::Full;
    }
    list.push(Parked { path: path.to_string(), gone: false });
    Put::New
}

fn parse(text: &str) -> Vec<Parked> {
    let mut list = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        put(&mut list, line);
    }
    list
}

fn serialize(list: &[Parked]) -> String {
    list.iter().map(|p| format!("{}\n", p.path)).collect()
}

fn save(list: &[Parked]) {
    let _ = winrust_common::style::write_atomic_bytes(&file(), serialize(list).as_bytes());
}

/// Files dropped on `h` arrive as WM_DROPFILES: the elevated bar never hears an OLE drag of an ordinary program, and
/// this message only once it is let through the integrity filter (as drop_target::install does for the bar).
pub(super) unsafe fn accept(h: HWND) {
    DragAcceptFiles(h, 1);
    for msg in [WM_DROPFILES, 0x49 /* WM_COPYGLOBALDATA */] {
        ChangeWindowMessageFilterEx(h, msg, MSGFLT_ALLOW, null_mut());
    }
}

/// Something was dropped on the island.
pub(super) unsafe fn dropped(hd: HDROP) {
    let paths = crate::pins::dropped_files(hd);
    DragFinish(hd);
    park(&paths);
}

/// Paths into the list, from a drop or a paste. Nothing usable among them: nothing happens.
fn park(paths: &[String]) {
    if agent::lock().card.is_some() {
        return; // it asks: the card is all there is
    }
    let (usable, full) = LIST.with_borrow_mut(|l| {
        let (before, mut usable, mut full) = (l.len(), false, false);
        for p in paths {
            let put = put(l, p);
            usable |= put != Put::Bad;
            full |= put == Put::Full;
        }
        if l.len() != before {
            save(l);
        }
        (usable, full)
    });
    if !usable {
        return;
    }
    if full {
        say(t!("Полка заполнена", "Shelf full", ar: "الرف ممتلئ", tw: "暫存區已滿", zh: "暂存区已满", ja: "置き場がいっぱいです", pt: "Prateleira cheia", cs: "Odkladiště je plné", es: "Bandeja llena", de: "Ablage voll", fr: "Étagère pleine", tr: "Raf dolu", ko: "보관함이 가득 찼습니다", uk: "Полиця заповнена"));
    }
    // long enough to see the new row, also when the pointer goes right on
    ST.with_borrow_mut(|s| (s.keep, s.dirty) = (now() + 1500, true));
}

/// Is something on its way onto the island? An elevated window hears of a drag only at the drop, so it is told from
/// the mouse: the button went down somewhere else, no slider is held and no window is being moved (one dragged to the
/// screen's top edge must find the island as click-through as ever).
fn carried(down: bool, began_on: bool, slider: bool, moving: bool) -> bool {
    down && !began_on && !slider && !moving
}

/// `carried`, asked of Windows at each tick. `on_it`: the pointer is in the island's zone.
pub(super) unsafe fn held_over(on_it: bool, slider: bool) -> bool {
    // the primary button, whichever side the user made it
    let key = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
    let down = GetAsyncKeyState(key as i32) < 0;
    let began_on = down.then(|| BEGAN_ON.get().unwrap_or(on_it));
    BEGAN_ON.set(began_on);
    on_it && down && carried(down, began_on == Some(true), slider, crate::snapview::moving(GetForegroundWindow()))
}

pub(super) fn count() -> usize {
    LIST.with_borrow(Vec::len)
}

pub(super) fn rows() -> Vec<Parked> {
    LIST.with_borrow(Clone::clone)
}

/// The island takes `size` now: says which number it carries. Only the pill at rest has one.
pub(super) fn place(size: Size) -> usize {
    let n = if size == Size::Compact { count() } else { 0 };
    SHOWN.set(n);
    n
}

pub(super) fn shown() -> usize {
    SHOWN.get()
}

/// The file symbol and the number, from `x` on, centred on `mid`.
pub(super) unsafe fn badge(dc: HDC, x: i32, mid: i32, n: usize, fonts: &Fonts, ink: u32) {
    let at = |left: i32, w: i32| RECT { left, top: mid - sc(10), right: left + w, bottom: mid + sc(10) };
    SelectObject(dc, fonts.glyph);
    text(dc, G_FILE, at(x, sc(14)), ink, DT_CENTER);
    SelectObject(dc, fonts.small);
    text(dc, &n.to_string(), at(x + sc(16), sc(12)), ink, DT_LEFT);
}

/// The rows that fit whole into `h`, under `above` volume rows which start as `mixer::slots` has them under `top`:
/// each row left of its x, and the x. With `phone` its button for the phone stands between them.
pub(super) fn slots(w: i32, top: i32, h: i32, above: usize, rows: usize, phone: bool) -> Vec<(RECT, Btn)> {
    let top = top + above as i32 * sc(mixer::ROW_H as i32);
    mixer::slots(w, top, h, rows).into_iter().enumerate().flat_map(|(i, (r, _))| {
        let x = r.right - sc(26);
        let p = if phone { x - sc(26) } else { x };
        let button = phone.then_some((RECT { left: p, right: x, ..r }, Btn::Phone(i)));
        [Some((RECT { right: p, ..r }, Btn::File(i))), button, Some((RECT { left: x, ..r }, Btn::Unfile(i)))].into_iter().flatten()
    }).collect()
}

fn name(path: &str) -> &str {
    path.trim_end_matches('\\').rsplit('\\').next().unwrap_or(path)
}

/// Where a name's ending (".pdf") starts, to keep it in sight when the name is cut; the length: it has none.
fn ending(name: &str) -> usize {
    name.rfind('.').filter(|&i| i > 0 && name.len() - i <= 8).unwrap_or(name.len())
}

/// A row's name (grey once the original is not there), its button for the phone, or its x. The caller has the symbol
/// font selected.
pub(super) unsafe fn paint(dc: HDC, r: RECT, p: &Parked, b: Btn, hot: bool, font: HFONT, [bg, white, dim]: [u32; 3]) {
    let x = matches!(b, Btn::Unfile(_));
    if hot {
        round_fill(dc, r, mix(bg, white, 0.11), (r.bottom - r.top) as f32);
    }
    let ink = if p.gone { mix(bg, white, 0.4) } else { white };
    if matches!(b, Btn::Phone(_)) {
        text(dc, G_PHONE, r, ink, DT_CENTER);
        return;
    }
    SelectObject(dc, font);
    if x {
        text(dc, "×", r, if hot { white } else { dim }, DT_CENTER);
        return;
    }
    let at = RECT { left: r.left + sc(6), right: r.right - sc(6), ..r };
    let name = name(&p.path);
    let (stem, end) = name.split_at(ending(name));
    if !end.is_empty() && text_size(dc, font, name).0 > at.right - at.left {
        let cut = at.right - text_size(dc, font, end).0;
        text(dc, stem, RECT { right: cut, ..at }, ink, DT_LEFT);
        text(dc, end, RECT { left: cut, ..at }, ink, DT_LEFT);
    } else {
        text(dc, name, at, ink, DT_LEFT);
    }
}

/// A short word about the files: in the open island's second line, and as a change once it closes.
fn say(what: &str) {
    ST.with_borrow_mut(|s| s.flash(G_FILE, what.to_string(), -1, 2400));
}

/// The x of a row: the entry goes, the file stays.
pub(super) fn remove(i: usize) {
    LIST.with_borrow_mut(|l| {
        if i < l.len() {
            l.remove(i);
            save(l);
        }
    });
    // the island gets shorter under the pointer: time to go on to the next x
    ST.with_borrow_mut(|s| s.keep = now() + 1500);
}

/// The original is not there. A drive letter the user mapped does not exist for the elevated bar: that says nothing.
fn gone(path: &str) -> bool {
    !std::path::Path::new(path).exists()
        && !(path.get(1..2) == Some(":") && winrust_common::reg::subkeys(r"HKCU\Network").iter().any(|d| d.eq_ignore_ascii_case(&path[..1])))
}

/// From the island's timer (and when it is switched off): `on_it`, the pointer is really on it, not only pinned open;
/// `hot` is the button under it. Leaves the keyboard hook what it may take. Each time it opens, a worker looks which
/// originals are still there (a network drive can take seconds to say so).
pub(super) fn tick(on_it: bool, hot: Option<Btn>) {
    let open = ST.with_borrow(|s| s.hover || s.pinned);
    let row = match hot {
        Some(Btn::File(i) | Btn::Phone(i) | Btn::Unfile(i)) => LIST.with_borrow(|l| l.get(i).filter(|p| !p.gone).map(|_| i)),
        _ => None,
    };
    clip::leave(open && on_it, row);
    if ASKED.replace(open) || !open {
        return;
    }
    let paths: Vec<String> = LIST.with_borrow(|l| l.iter().map(|p| p.path.clone()).collect());
    crate::shared::spawn_one(&LOOKING, move || {
        phone::look(); // first: a path on a network drive may take long below
        let missing = paths.into_iter().filter(|p| gone(p)).collect::<Vec<_>>();
        *MISSING.lock().unwrap() = Some(missing);
        unsafe { PostMessageW(HWND_ISL.load(Relaxed) as HWND, WM_FILES, 0, 0) };
    });
}

/// A worker's answer has come.
fn take() {
    if let Some(missing) = MISSING.lock().unwrap().take() {
        LIST.with_borrow_mut(|l| l.iter_mut().for_each(|p| p.gone = missing.contains(&p.path)));
        ST.with_borrow_mut(|s| s.dirty = true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(list: &[Parked]) -> Vec<&str> {
        list.iter().map(|p| p.path.as_str()).collect()
    }

    #[test]
    fn only_something_held_from_elsewhere_opens_the_island() {
        assert!(carried(true, false, false, false));
        assert!(!carried(false, false, false, false)); // no button down
        assert!(!carried(true, true, false, false)); // a press on the island or on what lies under it
        assert!(!carried(true, false, true, false)); // a volume slider
        assert!(!carried(true, false, false, true)); // a window on its way to the top edge
    }

    #[test]
    fn a_file_is_parked_once_and_a_full_list_pushes_nothing_out() {
        let mut list = vec![];
        assert_eq!(put(&mut list, r"C:\a\b.txt"), Put::New);
        assert_eq!(put(&mut list, r"c:\A\B.TXT"), Put::Known);
        for i in 1..MAX {
            assert_eq!(put(&mut list, &format!(r"C:\a\{i}.txt")), Put::New);
        }
        assert_eq!(put(&mut list, r"C:\a\late.txt"), Put::Full);
        assert_eq!(put(&mut list, r"C:\a\b.txt"), Put::Known);
        assert_eq!((list.len(), list[0].path.as_str()), (MAX, r"C:\a\b.txt"));
    }

    #[test]
    fn the_saved_list_skips_what_is_no_full_path() {
        let text = format!("\u{feff}C:\\a\\b.txt\r\n\nb.txt\n\\a\\c.txt\nC:d.txt\nC:\\a\0.txt\nC:\\{}\n\\\\host\\share\\ö.pdf\n", "x".repeat(LONGEST));
        let list = parse(&text);
        assert_eq!(paths(&list), [r"C:\a\b.txt", r"\\host\share\ö.pdf"]);
        assert_eq!(paths(&parse(&serialize(&list))), paths(&list));
        let many: String = (0..20).map(|i| format!("C:\\a\\{i}\n")).collect();
        assert_eq!(parse(&many).len(), MAX);
    }

    #[test]
    fn a_long_name_keeps_its_ending() {
        assert_eq!(name(r"C:\a\b.txt"), "b.txt");
        assert_eq!(name("C:\\a\\"), "a");
        assert_eq!(&"report.pdf"[ending("report.pdf")..], ".pdf");
        assert_eq!((ending(".gitignore"), ending("folder"), ending("v1. the long rest")), (10, 6, 17));
    }

    #[test]
    fn file_rows_and_their_x_sit_under_the_volume_rows_and_apart() {
        let (w, bh) = (sc(EXPANDED.0 as i32), sc(EXPANDED.1 as i32));
        let top = bh + sc(mixer::BLOCK_H as i32);
        let h = sc((EXPANDED.1 + mixer::BLOCK_H + mixer::ROWS_H + ROWS_H) as i32);
        let rows = slots(w, top, h, 4, MAX, false);
        assert_eq!(rows.len(), 2 * MAX);
        let with_phone = slots(w, top, h, 4, MAX, true);
        assert_eq!(with_phone.len(), 3 * MAX);
        let volume = mixer::slots(w, top, h, 4);
        assert!(rows.iter().all(|(r, _)| r.left >= 0 && r.right <= w && r.top >= volume[3].0.bottom && r.bottom <= h && r.left < r.right));
        for rows in [&rows, &with_phone] {
            for (i, (a, _)) in rows.iter().enumerate() {
                assert!(a.left < a.right);
                for (c, _) in &rows[i + 1..] {
                    assert!(a.right <= c.left || c.right <= a.left || a.bottom <= c.top || c.bottom <= a.top);
                }
            }
        }
    }
}
