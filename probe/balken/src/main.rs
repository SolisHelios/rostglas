// Throwaway probe: how glassy can other programs' title bars get with documented DWM attributes only?
// No injection, no hooks into other processes, no admin rights. Window titles are never read.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::core::{Result, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, GetSystemMetricsForDpi, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::*;

const HELP: &str = "Aufruf: balken.exe liste | probe [Sekunden 1-60, Standard 20] | zurueck";

// COLORREF is 0x00BBGGRR.
const BORDER: u32 = 0x0080_6E5A;
const CAPTION: u32 = 0x0034_2A22;
const TEXT: u32 = 0x00F0_F0F0;

type Call = (DWMWINDOWATTRIBUTE, &'static str, u32);

// A caption colour would paint over the backdrop, so the colours get their own, last phase.
const PHASES: [(&str, &[Call]); 4] = [
    ("Mica", &[
        (DWMWA_SYSTEMBACKDROP_TYPE, "Mica", DWMSBT_MAINWINDOW.0 as u32),
        (DWMWA_BORDER_COLOR, "Randfarbe", BORDER),
    ]),
    ("Acrylic", &[(DWMWA_SYSTEMBACKDROP_TYPE, "Acrylic", DWMSBT_TRANSIENTWINDOW.0 as u32)]),
    ("Tabbed", &[(DWMWA_SYSTEMBACKDROP_TYPE, "Tabbed", DWMSBT_TABBEDWINDOW.0 as u32)]),
    ("Balkenfarbe", &[(DWMWA_CAPTION_COLOR, "Balkenfarbe", CAPTION), (DWMWA_TEXT_COLOR, "Textfarbe", TEXT)]),
];

static STOP: AtomicBool = AtomicBool::new(false);

#[derive(Debug, PartialEq)]
enum Command {
    List,
    Probe(u64),
    Reset,
}

fn parse(args: &[&str]) -> Option<Command> {
    match args {
        ["liste"] => Some(Command::List),
        ["probe"] => Some(Command::Probe(20)),
        ["probe", s] => s.parse::<u64>().ok().map(|s| Command::Probe(s.clamp(1, 60))),
        ["zurueck"] => Some(Command::Reset),
        _ => None,
    }
}

// A standard frame leaves at least the caption height above the client area; own WM_NCCALCSIZE handling removes it.
// shortcut: judged by the top edge only, so a menu under a thin own frame counts as standard; check the style if so.
fn kind(window_top: i32, client_top: i32, caption: i32) -> &'static str {
    if client_top - window_top < caption { "selbst gezeichnet" } else { "normal" }
}

unsafe fn kind_of(hwnd: HWND) -> &'static str {
    let mut window = RECT::default();
    let mut client = POINT::default();
    let _ = GetWindowRect(hwnd, &mut window);
    let _ = ClientToScreen(hwnd, &mut client);
    kind(window.top, client.y, GetSystemMetricsForDpi(SM_CYCAPTION, GetDpiForWindow(hwnd)))
}

unsafe extern "system" fn collect(hwnd: HWND, list: LPARAM) -> BOOL {
    (*(list.0 as *mut Vec<HWND>)).push(hwnd);
    true.into()
}

unsafe fn program_name(hwnd: HWND) -> String {
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    let mut name = [0u16; 1024];
    let mut len = name.len() as u32;
    if let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut len);
        let _ = CloseHandle(process);
        if ok.is_ok() {
            let path = String::from_utf16_lossy(&name[..len as usize]);
            return path.rsplit('\\').next().unwrap_or_default().to_string();
        }
    }
    "unbekannt".into()
}

/// Main windows we may touch, with their program. `on_screen` also leaves out minimised and cloaked ones.
unsafe fn main_windows(on_screen: bool) -> Result<Vec<(HWND, String)>> {
    let mut all: Vec<HWND> = Vec::new();
    EnumWindows(Some(collect), LPARAM(&mut all as *mut Vec<HWND> as isize))?;
    let mut found = Vec::new();
    for hwnd in all {
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut c_void, 4);
        let mut class = [0u16; 256];
        let len = GetClassNameW(hwnd, &mut class) as usize;
        if !IsWindowVisible(hwnd).as_bool()
            || (on_screen && (IsIconic(hwnd).as_bool() || cloaked != 0))
            || GetWindowTextLengthW(hwnd) == 0
            || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0
            || GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.is_invalid())
            || String::from_utf16_lossy(&class[..len]) == "Shell_TrayWnd"
        {
            continue;
        }
        let program = program_name(hwnd);
        // The bar and its island are both topbar.exe.
        if !program.eq_ignore_ascii_case("topbar.exe") {
            found.push((hwnd, program));
        }
    }
    Ok(found)
}

/// HRESULT of the call, 0 is success.
unsafe fn set(hwnd: HWND, attribute: DWMWINDOWATTRIBUTE, value: u32) -> i32 {
    DwmSetWindowAttribute(hwnd, attribute, &value as *const u32 as *const c_void, 4)
        .map_or_else(|e| e.code().0, |()| 0)
}

unsafe fn reset(hwnd: HWND, backdrop: u32) {
    set(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, backdrop);
    for colour in [DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR] {
        set(hwnd, colour, DWMWA_COLOR_DEFAULT);
    }
}

/// Restores on every way out, panics included. Holds each window's old backdrop; the colours are write-only.
struct Restore(Vec<(HWND, u32)>);

impl Drop for Restore {
    fn drop(&mut self) {
        for &(hwnd, backdrop) in &self.0 {
            unsafe { reset(hwnd, backdrop) };
        }
    }
}

unsafe extern "system" fn on_ctrl(_: u32) -> BOOL {
    STOP.store(true, SeqCst);
    // On console close the process dies once this returns: give main the time to restore and exit.
    sleep(Duration::from_secs(4));
    true.into()
}

unsafe fn probe(seconds: u64) -> Result<()> {
    SetConsoleCtrlHandler(Some(on_ctrl), true)?;
    let found = main_windows(true)?;
    let mut kinds = BTreeMap::new();
    let mut guard = Restore(Vec::new());
    for (hwnd, program) in &found {
        *kinds.entry((kind_of(*hwnd), program.as_str())).or_insert(0) += 1;
        let mut old = 0u32;
        let read = DwmGetWindowAttribute(*hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &mut old as *mut u32 as *mut c_void, 4);
        guard.0.push((*hwnd, if read.is_ok() { old } else { DWMSBT_AUTO.0 as u32 }));
    }
    let mut results = BTreeMap::new();
    for (phase, calls) in PHASES {
        if STOP.load(SeqCst) {
            break;
        }
        println!("Jetzt: {phase}");
        for (hwnd, program) in &found {
            for &(attribute, call, value) in calls {
                *results.entry((program.as_str(), call, set(*hwnd, attribute, value))).or_insert(0) += 1;
            }
        }
        let end = Instant::now() + Duration::from_millis(seconds * 1000 / PHASES.len() as u64);
        while Instant::now() < end && !STOP.load(SeqCst) {
            sleep(Duration::from_millis(100));
        }
    }
    drop(guard);
    println!("Zurückgestellt.");

    let count = |k: &str| kinds.iter().filter(|((kind, _), _)| *kind == k).map(|(_, n)| n).sum::<i32>();
    let mut text = format!("Fenster: {} normal, {} selbst gezeichnet\n\n", count("normal"), count("selbst gezeichnet"));
    for ((kind, program), n) in &kinds {
        text += &format!("{program}  {kind}  {n}x\n");
    }
    text += "\nProgramm  Aufruf  HRESULT  Anzahl\n";
    for ((program, call, hresult), n) in &results {
        text += &format!("{program}  {call}  0x{:08X}  {n}x\n", *hresult as u32);
    }
    let file = std::env::current_exe()?.with_file_name("messung.txt");
    std::fs::write(&file, text)?;
    println!("Messung: {}", file.display());
    Ok(())
}

unsafe fn run(command: Command) -> Result<()> {
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    match command {
        Command::List => {
            for (hwnd, program) in main_windows(true)? {
                println!("{program}  {}", kind_of(hwnd));
            }
        }
        Command::Probe(seconds) => probe(seconds)?,
        Command::Reset => {
            for (hwnd, _) in main_windows(false)? {
                reset(hwnd, DWMSBT_AUTO.0 as u32);
            }
            println!("Alle Fenster auf Windows-Standard gesetzt.");
        }
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let Some(command) = parse(&args) else {
        eprintln!("{HELP}");
        std::process::exit(2);
    };
    if let Err(e) = unsafe { run(command) } {
        eprintln!("Fehler: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_and_seconds() {
        assert_eq!(parse(&["liste"]), Some(Command::List));
        assert_eq!(parse(&["zurueck"]), Some(Command::Reset));
        assert_eq!(parse(&["probe"]), Some(Command::Probe(20)));
        assert_eq!(parse(&["probe", "0"]), Some(Command::Probe(1)));
        assert_eq!(parse(&["probe", "999"]), Some(Command::Probe(60)));
        assert_eq!(parse(&["probe", "-5"]), None);
        assert_eq!(parse(&[]), None);
    }

    #[test]
    fn standard_or_self_drawn() {
        assert_eq!(kind(100, 131, 23), "normal");
        assert_eq!(kind(100, 100, 23), "selbst gezeichnet");
        assert_eq!(kind(-8, 0, 23), "selbst gezeichnet");
    }
}
