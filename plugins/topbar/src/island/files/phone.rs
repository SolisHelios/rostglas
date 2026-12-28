//! topbar: a parked file for the phone: a row's button copies it into the folder named in
//! `%APPDATA%\topbar-phone-folder.txt`; Syncthing, if the user set it up, takes it from there. No file, no button.

use super::*;
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, MoveFileExW};

const MOST: u64 = 2 << 30; // bytes of one file
const SPARE: u64 = 1 << 30; // stays free on the drive

#[derive(PartialEq, Debug)]
enum Why {
    TooBig,
    NoRoom,
    Failed,
}

static READY: AtomicBool = AtomicBool::new(false); // the folder was there at the last look
static SENDING: AtomicBool = AtomicBool::new(false);
static SENT: Mutex<Option<Result<(), Why>>> = Mutex::new(None); // the copier's answer

/// The file's text as a folder: one line, a full path with a drive letter, at most 1024 bytes. Anything else counts
/// as no file.
fn line(text: &str) -> Option<&str> {
    let line = text.strip_prefix('\u{feff}').unwrap_or(text).trim_end_matches(['\r', '\n']);
    let b = line.as_bytes();
    let ok = line.len() <= LONGEST && b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1..3] == *b":\\" && !line.chars().any(char::is_control);
    ok.then_some(line)
}

/// The folder from the file, if it is there on a drive of this PC. It is never made here.
fn folder() -> Option<PathBuf> {
    let file = crate::options::appdata_file("topbar-phone-folder.txt");
    if !std::fs::metadata(&file).is_ok_and(|m| m.is_file() && m.len() <= LONGEST as u64 + 5) {
        return None; // the 5: a BOM and a line end
    }
    let text = std::fs::read_to_string(&file).ok()?;
    let at = line(&text)?;
    let root: Vec<u16> = at[..3].encode_utf16().chain([0]).collect();
    let local = matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3); // removable or fixed
    (local && Path::new(at).is_dir()).then(|| PathBuf::from(at))
}

/// On the worker that looks at the parked files each time the island opens.
pub(super) fn look() {
    READY.store(folder().is_some(), Relaxed);
}

/// The rows carry the button.
pub(in crate::island) fn ready() -> bool {
    READY.load(Relaxed)
}

/// Does a file of `size` bytes go onto a drive with `free` bytes left?
fn room(size: u64, free: u64) -> Result<(), Why> {
    if size > MOST {
        Err(Why::TooBig)
    } else if free.saturating_sub(size) < SPARE {
        Err(Why::NoRoom)
    } else {
        Ok(())
    }
}

/// "name.pdf", "name (2).pdf", …
fn numbered(name: &str, n: u32) -> String {
    let path = Path::new(name);
    match (path.file_stem().and_then(|s| s.to_str()), path.extension().and_then(|e| e.to_str())) {
        _ if n < 2 => name.to_string(),
        (Some(stem), Some(end)) => format!("{stem} ({n}).{end}"),
        _ => format!("{name} ({n})"),
    }
}

/// The first of those names that `takes` accepts; it says AlreadyExists for one in use. False: it failed otherwise.
fn first_free(name: &str, mut takes: impl FnMut(&str) -> std::io::Result<()>) -> bool {
    for n in 1..1000 {
        match takes(&numbered(name, n)) {
            Ok(()) => return true,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(_) => break,
        }
    }
    false
}

/// A rename that never replaces (`std::fs::rename` does).
fn rename_new(from: &Path, to: &Path) -> std::io::Result<()> {
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    if unsafe { MoveFileExW(wide(from).as_ptr(), wide(to).as_ptr(), 0) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// A copy of `from` in `dir`, under a name of its own. It is written under a name Syncthing leaves alone and renamed
/// when it is whole; only that half file of its own is ever removed.
fn copy_into(from: &Path, dir: &Path) -> Result<(), Why> {
    let failed = |_| Why::Failed;
    // asked before opening: opening a pipe or a device can hang
    if !std::fs::metadata(from).is_ok_and(|m| m.is_file()) {
        return Err(Why::Failed);
    }
    let name = from.file_name().and_then(|n| n.to_str()).ok_or(Why::Failed)?;
    let src = File::open(from).map_err(failed)?;
    let size = src.metadata().map_err(failed)?.len();
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    if unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, null_mut(), null_mut()) } == 0 {
        return Err(Why::Failed);
    }
    room(size, free)?;
    let mut made = None;
    first_free(name, |n| {
        let at = dir.join(format!(".syncthing.{n}.tmp"));
        let file = OpenOptions::new().write(true).create_new(true).open(&at)?;
        made = Some((at, file));
        Ok(())
    });
    let (half, mut to) = made.ok_or(Why::Failed)?;
    let whole = std::io::copy(&mut src.take(size), &mut to).is_ok_and(|n| n == size);
    drop(to);
    if whole && first_free(name, |n| rename_new(&half, &dir.join(n))) {
        return Ok(());
    }
    let _ = std::fs::remove_file(&half);
    Err(Why::Failed)
}

/// A click on a row's button. One file at a time, on a thread of its own.
pub(in crate::island) fn send(i: usize) {
    let Some(from) = LIST.with_borrow(|l| l.get(i).filter(|p| !p.gone).map(|p| p.path.clone())) else { return };
    if SENDING.load(Relaxed) {
        say(t!("Ещё копируется", "Still copying", de: "Kopiert noch", zh: "仍在复制", tw: "仍在複製"));
        return;
    }
    crate::shared::spawn_one(&SENDING, move || {
        // with the user's rights: the bar's own would read and write what the user may not (the list and the folder
        // are both named in files of theirs)
        let sent = winrust_common::launch::as_user(|| folder().ok_or(Why::Failed).and_then(|dir| copy_into(Path::new(&from), &dir)));
        *SENT.lock().unwrap() = Some(sent.unwrap_or(Err(Why::Failed)));
        unsafe { PostMessageW(HWND_ISL.load(Relaxed) as HWND, WM_FILES, 0, 0) };
    });
}

/// The copier has answered. "Ready", not "sent": the bar does not know whether the phone has it.
pub(super) fn answer() {
    let Some(sent) = SENT.lock().unwrap().take() else { return };
    say(match sent {
        Ok(()) => t!("Копия готова", "Copy is ready", de: "Kopie liegt bereit", zh: "副本已就绪", tw: "副本已就緒"),
        Err(Why::TooBig) => t!("Слишком большой", "Too big", de: "Zu groß", zh: "文件过大", tw: "檔案過大"),
        Err(Why::NoRoom) => t!("Нет места", "No room", de: "Kein Platz", zh: "空间不足", tw: "空間不足"),
        Err(Why::Failed) => t!("Не получилось", "Did not work", de: "Ging nicht", zh: "操作失败", tw: "操作失敗"),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_one_line_with_a_full_path() {
        assert_eq!(line(r"C:\a\b"), Some(r"C:\a\b"));
        assert_eq!(line("\u{feff}C:\\a\r\n"), Some(r"C:\a"));
        let long = format!(r"C:\{}", "a".repeat(LONGEST));
        for bad in ["", "a", r"a\b", r"\a", "C:a", r"\\host\share", "C:\\a\nC:\\b", "C:\\a\0", long.as_str()] {
            assert_eq!(line(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_name_in_use_gets_a_number() {
        assert_eq!(numbered("a.pdf", 1), "a.pdf");
        assert_eq!((numbered("a.b.pdf", 2), numbered("a", 2), numbered(".a", 3)), ("a.b (2).pdf".into(), "a (2)".into(), ".a (3)".into()));
        let mut asked = Vec::new();
        assert!(first_free("a.pdf", |n| {
            asked.push(n.to_string());
            if asked.len() < 3 { Err(ErrorKind::AlreadyExists.into()) } else { Ok(()) }
        }));
        assert_eq!(asked, ["a.pdf", "a (2).pdf", "a (3).pdf"]);
        let mut tries = 0;
        assert!(!first_free("a", |_| {
            tries += 1;
            Err(ErrorKind::PermissionDenied.into())
        }));
        assert_eq!(tries, 1);
    }

    #[test]
    fn two_gigabytes_at_most_and_one_stays_free() {
        assert_eq!(room(MOST, MOST + SPARE), Ok(()));
        assert_eq!(room(MOST + 1, u64::MAX), Err(Why::TooBig));
        assert_eq!(room(10, SPARE + 9), Err(Why::NoRoom));
        assert_eq!(room(10, 5), Err(Why::NoRoom));
    }

    #[test]
    fn a_copy_never_replaces_and_leaves_no_half_file() {
        let dir = std::env::temp_dir().join(format!("topbar-phone-test-{}", std::process::id()));
        let to = dir.join("to");
        std::fs::create_dir_all(&to).unwrap();
        let from = dir.join("a.txt");
        std::fs::write(&from, "new").unwrap();
        std::fs::write(to.join("a.txt"), "old").unwrap();
        assert_eq!(copy_into(&from, &to), Ok(()));
        assert_eq!(copy_into(&to, &to), Err(Why::Failed)); // a folder
        let read = |p: PathBuf| std::fs::read_to_string(p).unwrap();
        assert_eq!((read(from), read(to.join("a.txt")), read(to.join("a (2).txt"))), ("new".into(), "old".into(), "new".into()));
        assert_eq!(std::fs::read_dir(&to).unwrap().count(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
