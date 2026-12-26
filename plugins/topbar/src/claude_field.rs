//! topbar: the Claude field. The Oxid dock's search pill opens it: one line that starts Claude Code in a folder or a
//! new chat in the app, both with the user's own rights (the bar itself is elevated).

use super::*;
use crate::settings::Line;
use std::path::{Path, PathBuf};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;

const CLASS: &str = "WinRustClaudeField";
const AUMID: &str = "Claude_pzs8sxrjxfjjc!Claude";
const LIMIT: usize = 600;

struct Field {
    hwnd: HWND,
    line: Line,
    /// Where Claude Code would start; None: there is only the chat.
    folder: Option<PathBuf>,
    chat: bool,
}

impl Field {
    fn target(&self) -> Option<&Path> {
        self.folder.as_deref().filter(|_| !self.chat)
    }
}

thread_local! {
    static FIELD: RefCell<Option<Field>> = const { RefCell::new(None) };
    static FRAME: Cell<FrameBuf> = const { Cell::new(FrameBuf::EMPTY) };
}

/// Claude's own icon from the installed app, an orange dot without it.
pub(crate) unsafe fn logo(dc: HDC, cx: i32, cy: i32) {
    let s = sc(16);
    let icon = app_aumid_icon(AUMID);
    if icon.is_null() {
        fill(dc, RECT { left: cx - s / 4, top: cy - s / 4, right: cx + s / 4, bottom: cy + s / 4 }, rgb(217, 119, 87), s / 2);
    } else {
        mac::draw_icon(dc, icon, (cx - s / 2) as f32, (cy - s / 2) as f32, s as f32, 0.0);
    }
}

/// The field, over the pill of the dock under the pointer.
pub(crate) unsafe fn open() {
    close();
    fly::close_now();
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    let (mut bar, mut pid) = (WindowFromPoint(pt), 0);
    GetWindowThreadProcessId(bar, &mut pid);
    if pid != GetCurrentProcessId() || crate::island::is_island(bar) { // opened from the island: over the main dock
        bar = BAR.load(Relaxed) as HWND;
    }
    let mut r: RECT = zeroed();
    GetWindowRect(bar, &mut r);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(MonitorFromWindow(bar, MONITOR_DEFAULTTONEAREST), &mut mi);
    let (w, h) = (sc(420), r.bottom - r.top - sc(12));
    let x = (r.left + mac::search().0).min(mi.rcMonitor.right - w - sc(8)).max(mi.rcMonitor.left);
    let (hi, class) = (GetModuleHandleW(null()), wide(CLASS));
    RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_IBEAM), lpszClassName: class.as_ptr(), ..zeroed() });
    let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED;
    let hwnd = CreateWindowExW(ex, class.as_ptr(), null(), WS_POPUP, x, r.top + sc(6), w, h, null_mut(), null_mut(), hi, null());
    if hwnd.is_null() {
        return;
    }
    let folder = folder();
    FIELD.set(Some(Field { hwnd, line: Line::default(), chat: folder.is_none(), folder }));
    liquid::aside(hwnd, true); // the dock's glass does not see it
    ShowWindow(hwnd, SW_SHOW);
    InvalidateRect(hwnd, null(), 0);
    winrust_common::fg::force(hwnd);
}

unsafe fn close() {
    // taken first: destroying it sends WM_ACTIVATE, which closes again
    if let Some(f) = FIELD.take() {
        liquid::forget(f.hwnd);
        DestroyWindow(f.hwnd);
    }
}

fn edit(change: impl FnOnce(&mut Field)) {
    FIELD.with_borrow_mut(|f| {
        if let Some(f) = f {
            change(f);
        }
    });
}

fn toggle(f: &mut Field) {
    f.chat = !f.chat || f.folder.is_none();
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = (lp & 0xffff) as i16 as i32;
    match msg {
        WM_PAINT => {
            paint_field(h);
            return 0;
        }
        // a click beside it: gone, and the text with it
        WM_ACTIVATE if (wp & 0xffff) as u32 == WA_INACTIVE => {
            close();
            return 0;
        }
        WM_KEYDOWN => match wp as u16 {
            VK_ESCAPE => {
                close();
                return 0;
            }
            VK_RETURN => {
                enter();
                return 0;
            }
            VK_TAB => edit(toggle),
            vk => edit(|f| {
                f.line.key(h, vk, None, LIMIT);
            }),
        },
        WM_CHAR if wp >= 32 && wp != 127 => edit(|f| f.line.character(wp as u16, LIMIT)),
        WM_LBUTTONDOWN if x < sc(34) => edit(toggle), // the logo
        WM_LBUTTONDOWN => {
            SetCapture(h);
            edit(|f| f.line.point(x, GetKeyState(VK_SHIFT as i32) < 0));
        }
        WM_MOUSEMOVE if GetCapture() == h => edit(|f| f.line.point(x, true)),
        WM_LBUTTONUP => {
            ReleaseCapture();
            return 0;
        }
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    InvalidateRect(h, null(), 0);
    0
}

/// The dock's glass in the field's own shape, the logo, the text or what to type.
unsafe fn paint_field(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let wdc = BeginPaint(hwnd, &mut ps);
    let mut cr: RECT = zeroed();
    GetClientRect(hwnd, &mut cr);
    let (w, h) = (cr.right, cr.bottom);
    let (dc, bits) = FRAME.with(|f| frame_buffer(f, wdc, w, h, true));
    if !dc.is_null() && !bits.is_null() {
        std::slice::from_raw_parts_mut(bits, (w * h) as usize).fill(0);
        let _frame = liquid::frame(dc, bits, w, h);
        liquid::base(hwnd, bits, w, h, h / 2, liquid::Mat::Bar, true);
        SetBkMode(dc, TRANSPARENT as i32);
        mac::field(dc, cr, 0.0, h / 2);
        logo(dc, sc(19), h / 2);
        let old = SelectObject(dc, bar_fonts()[0]);
        edit(|f| {
            let r = RECT { left: sc(34), right: w - sc(16), ..cr };
            if f.line.text.is_empty() {
                let hint = match f.target() {
                    Some(dir) => tf!("Спросить Claude в {}", "Ask Claude in {}", de: "Claude in {} fragen", tw: "在 {} 詢問 Claude", dir.file_name().unwrap_or(dir.as_os_str()).to_string_lossy()),
                    None => t!("Новый чат с Claude", "New chat with Claude", de: "Neuer Chat mit Claude", tw: "與 Claude 開始新對話").to_string(),
                };
                text(dc, &hint, RECT { left: r.left + sc(4), ..r }, pal().dim, DT_LEFT);
            }
            f.line.draw(dc, r);
        });
        SelectObject(dc, old);
        liquid::present(hwnd, dc, bits, w, h);
    }
    EndPaint(hwnd, &ps);
}

unsafe fn enter() {
    let Some((typed, folder)) = FIELD.with_borrow(|f| f.as_ref().map(|f| (f.line.text.trim().to_string(), f.target().map(Path::to_path_buf)))) else { return };
    // nothing started (no token of the user to borrow, no claude.exe): the field stays, the text with it
    if !typed.is_empty() && send(folder.as_deref(), &typed) {
        close();
    }
}

/// Claude Code in `folder`, else a new chat in the app: never with the bar's admin rights.
unsafe fn send(folder: Option<&Path>, typed: &str) -> bool {
    use winrust_common::launch::executable_args_as_user;
    AllowSetForegroundWindow(u32::MAX); // the new window may come to the front
    match folder {
        Some(dir) => claude_exe().is_some_and(|exe| executable_args_as_user(&exe, &[&prompt(typed)], Some(dir))),
        None => std::env::current_exe().is_ok_and(|me| executable_args_as_user(&me, &["--claude-chat", &chat_url(typed)], None)),
    }
}

/// `topbar --claude-chat <address>`: the short-lived helper that runs with the user's rights. True when `argv` was that.
pub(crate) unsafe fn command_line(argv: &[String]) -> bool {
    if argv.get(1).is_none_or(|a| a != "--claude-chat") {
        return false;
    }
    if let Some(url) = argv.get(2).filter(|u| u.starts_with("claude://")) {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(url).as_ptr(), null(), null(), SW_SHOWNORMAL);
    }
    true
}

/// The folder named in `%APPDATA%\topbar-claude-dir.txt`, if it is there.
fn folder() -> Option<PathBuf> {
    let text = std::fs::read_to_string(crate::appdata_file("topbar-claude-dir.txt")).ok()?;
    let dir = PathBuf::from(text.trim_start_matches('\u{feff}').trim());
    (dir.is_absolute() && dir.is_dir()).then_some(dir)
}

/// The installer's place first, then PATH.
fn claude_exe() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join(r".local\bin\claude.exe"));
    let path = std::env::var_os("PATH").unwrap_or_default();
    home.into_iter().chain(std::env::split_paths(&path).map(|d| d.join("claude.exe"))).find(|p| p.is_absolute() && p.is_file())
}

/// The text as claude.exe's one argument: a leading "-" would be a switch and a single word may be a command
/// ("update"), a space in front makes both plain text.
fn prompt(typed: &str) -> String {
    let plain = typed.starts_with('/') || (typed.contains(' ') && !typed.starts_with('-')); // "/x": a slash command
    if plain { typed.to_string() } else { format!(" {typed}") }
}

/// A new chat with `typed` in it: everything but letters and digits percent-encoded (UTF-8).
fn chat_url(typed: &str) -> String {
    let mut url = String::from("claude://claude.ai/new?surface=chat&q=");
    for b in typed.bytes() {
        if b.is_ascii_alphanumeric() {
            url.push(b as char);
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    url
}

#[cfg(test)]
mod tests {
    use super::{chat_url, prompt};

    #[test]
    fn the_chat_address_encodes_all_but_letters_and_digits() {
        assert_eq!(chat_url("ä & \"100%\""), "claude://claude.ai/new?surface=chat&q=%C3%A4%20%26%20%22100%25%22");
    }

    #[test]
    fn a_prompt_reads_as_neither_switch_nor_command() {
        assert_eq!(prompt("-p alles"), " -p alles");
        assert_eq!(prompt("update"), " update");
        assert_eq!(prompt("/clear"), "/clear");
        assert_eq!(prompt("was ist \"neu\"?"), "was ist \"neu\"?");
    }
}
