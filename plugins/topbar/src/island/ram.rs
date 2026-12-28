//! topbar: the programs that hold the most memory, under the open island in place of the volume and file rows. The RAM
//! button opens the list. "Close" asks for a second click and then only posts WM_CLOSE to the program's windows, as
//! their own X does, so unsaved work can still ask: no process is ever ended here. Read on a worker, only while the
//! list is open. And the one word when memory runs short (Opt::NoIslandRamWarning turns it off).

use super::*;
use super::feed::announce;
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

const MAX: usize = 5;
const EVERY_MS: u64 = 2000;
const SURE_MS: u64 = 3000;
const DOUBLE_MS: u64 = 500; // a double click is one click
const CLOSE_W: i32 = 66; // logical px
const LOOK_MS: u64 = 5000; // the free memory is looked at this often
const LOW: u64 = 600 << 20;
const LOW_FOR_MS: u64 = 30_000;
const AGAIN_MS: u64 = 15 * 60_000;
/// What the process list names and is no program.
const NO_PROGRAM: [&str; 4] = ["[system process]", "system", "registry", "memory compression"];
/// Never offered to be closed: the shell, the bar, and Windows' own. ApplicationFrameHost holds every Store app's window.
const KEEP: [&str; 23] = [
    "explorer.exe", "topbar.exe", "reshell.exe", "applicationframehost.exe", "csrss.exe", "dwm.exe", "wininit.exe", "winlogon.exe",
    "services.exe", "lsass.exe", "smss.exe", "svchost.exe", "sihost.exe", "taskhostw.exe", "fontdrvhost.exe", "ctfmon.exe",
    "conhost.exe", "runtimebroker.exe", "searchhost.exe", "startmenuexperiencehost.exe", "shellexperiencehost.exe", "shellhost.exe", "textinputhost.exe",
];

/// One program: all processes of one exe name.
#[derive(Clone)]
struct Program {
    exe: String, // lower case
    name: String,
    bytes: u64,
    path: String,   // lower case, of its biggest process: only windows of this very file are closed
    windows: usize, // on the taskbar, 0 for a program to keep
}

thread_local! {
    static OPEN: Cell<bool> = const { Cell::new(false) };
    static SHOWN: RefCell<Vec<Program>> = const { RefCell::new(Vec::new()) };
    static ASKED: Cell<u64> = const { Cell::new(0) };
    static ARMED: RefCell<Option<(String, u64)>> = const { RefCell::new(None) }; // the program asked "Sure?", and when
    static LOOKED: Cell<u64> = const { Cell::new(0) };
    static SHORT: Cell<Short> = const { Cell::new(Short { since: None, said: None }) };
    static WARN: Cell<bool> = const { Cell::new(false) }; // the next reading is for the warning
}
static BUSY: AtomicBool = AtomicBool::new(false);
static ANSWER: Mutex<Option<Vec<Program>>> = Mutex::new(None);

pub(super) fn open() -> bool {
    OPEN.get()
}

/// Short of memory for LOW_FOR_MS on end: the critter sweats. Not with the warning off, nothing looks then.
pub(super) fn short() -> bool {
    crate::opt(Opt::NoIslandRamWarning) == 0 && now().saturating_sub(LOOKED.get()) < 2 * LOOK_MS
        && SHORT.get().since.is_some_and(|since| now().saturating_sub(since) >= LOW_FOR_MS)
}

/// The RAM button, and the island closing.
pub(super) fn toggle() {
    OPEN.set(!OPEN.get());
    ARMED.set(None);
}

/// Rows under the open island: the list's own room while it is open, else `others`.
pub(super) fn count(others: usize) -> usize {
    if open() { MAX } else { others }
}

/// What hangs under Claude's block: the list, or the volume rows and the parked files.
pub(super) fn under(w: i32, top: i32, h: i32) -> Vec<(RECT, Btn)> {
    if !open() {
        let apps = mixer::count();
        return mixer::slots(w, top, h, apps).into_iter().chain(files::slots(w, top, h, apps, files::count(), files::phone::ready())).collect();
    }
    let closable: Vec<bool> = SHOWN.with_borrow(|v| v.iter().map(|p| p.windows > 0).collect());
    slots(w, top, h, &closable)
}

/// A row for each program, its "Close" button cut off its right end.
fn slots(w: i32, top: i32, h: i32, closable: &[bool]) -> Vec<(RECT, Btn)> {
    mixer::slots(w, top, h, closable.len()).into_iter().enumerate().flat_map(|(i, (r, _))| {
        let x = r.right - sc(CLOSE_W);
        if closable[i] {
            vec![(RECT { right: x, ..r }, Btn::Program(i)), (RECT { left: x, ..r }, Btn::Close(i))]
        } else {
            vec![(r, Btn::Program(i))]
        }
    }).collect()
}

/// From the island's timer. `free_screen`: nothing is fullscreen.
pub(super) unsafe fn tick(t: u64, free_screen: bool) {
    let (island_open, drawn) = ST.with_borrow(|s| (s.hover || s.pinned, s.h > (COMPACT.1 + EXPANDED_IDLE.1) / 2.0));
    if open() {
        if island_open {
            if t.saturating_sub(ASKED.get()) >= EVERY_MS {
                ASKED.set(t);
                read();
            }
        } else if !drawn {
            toggle(); // kept while the open content is still drawn on the way down
        }
        if ARMED.with_borrow_mut(|a| a.take_if(|(_, at)| t.saturating_sub(*at) >= SURE_MS).is_some()) {
            ST.with_borrow_mut(|s| s.dirty = true);
        }
    }
    if crate::opt(Opt::NoIslandRamWarning) == 0 && t.saturating_sub(LOOKED.get()) >= LOOK_MS {
        LOOKED.set(t);
        let mut m: MEMORYSTATUSEX = zeroed();
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut m) != 0 {
            let mut short = SHORT.get();
            if warn(&mut short, m.ullAvailPhys, t, free_screen && !island_open && alerting() && agent::lock().card.is_none()) {
                WARN.set(true);
                read();
            }
            SHORT.set(short);
        }
    }
}

#[derive(Clone, Copy)]
struct Short {
    since: Option<u64>, // free memory has been low since
    said: Option<u64>,
}

/// Is it time to say that memory runs short? Low for LOW_FOR_MS on end, at most every AGAIN_MS; while it cannot be shown
/// (`can_show`) it waits.
fn warn(s: &mut Short, free: u64, now: u64, can_show: bool) -> bool {
    if free >= LOW {
        s.since = None;
        return false;
    }
    let since = *s.since.get_or_insert(now);
    if !can_show || now.saturating_sub(since) < LOW_FOR_MS || s.said.is_some_and(|at| now.saturating_sub(at) < AGAIN_MS) {
        return false;
    }
    s.said = Some(now);
    true
}

fn read() {
    crate::shared::spawn_one(&BUSY, || {
        *ANSWER.lock().unwrap() = Some(top());
        unsafe { PostMessageW(HWND_ISL.load(Relaxed) as HWND, WM_RAM, 0, 0) };
    });
}

/// The worker's answer has come.
pub(super) unsafe fn take(h: HWND) {
    let Some(mut read) = ANSWER.lock().unwrap().take() else { return };
    if WARN.replace(false) && let Some(p) = read.first() {
        let low = t!("Мало памяти", "Low on RAM", de: "RAM knapp", es: "Poca RAM", fr: "RAM presque pleine", uk: "Мало пам’яті", pl: "Mało pamięci RAM", zh: "内存不足", tw: "記憶體不足", ja: "メモリ不足");
        announce(G_RAM, &format!("{low}: {} {}", p.name, amount(p.bytes, winrust_common::numbers::decimal_comma())), 5000);
    }
    // under a "Sure?" the rows stay put: the second click must land on the same program
    if !open() || !ST.with_borrow(|s| s.hover || s.pinned) || ARMED.with_borrow(Option::is_some) {
        return;
    }
    let windows = app_windows();
    for p in &mut read {
        p.windows = if may_close(&p.exe) { windows.iter().filter(|w| !w.1.is_empty() && w.1 == p.path).count() } else { 0 };
    }
    SHOWN.set(read);
    ST.with_borrow_mut(|s| s.dirty = true);
    SetTimer(h, TIMER, FRAME_MS, None);
}

/// The windows the taskbar lists, each with its program's path (lower case).
unsafe fn app_windows() -> Vec<(HWND, String)> {
    let mut v: Vec<HWND> = Vec::new();
    EnumWindows(Some(crate::apps::collect), &mut v as *mut _ as LPARAM);
    v.into_iter().map(|w| (w, crate::exe_of(w))).collect()
}

fn may_close(exe: &str) -> bool {
    exe.ends_with(".exe") && !KEEP.contains(&exe)
}

/// A click on "Close": the first one asks, the second one asks the program's windows to close.
pub(super) unsafe fn close(i: usize) {
    let Some(p) = SHOWN.with_borrow(|v| v.get(i).filter(|p| p.windows > 0).cloned()) else { return };
    if ARMED.with_borrow_mut(|a| sure(a, &p.exe, now())) {
        for (w, _) in app_windows().into_iter().filter(|w| w.1 == p.path) {
            PostMessageW(w, WM_CLOSE, 0, 0);
        }
    }
}

/// True on the second click on the same program after DOUBLE_MS and within SURE_MS; a click on another one arms that.
fn sure(armed: &mut Option<(String, u64)>, exe: &str, now: u64) -> bool {
    match armed.as_ref().filter(|a| a.0 == exe).map(|a| now.saturating_sub(a.1)) {
        Some(ms) if ms < DOUBLE_MS => false,
        Some(ms) if ms < SURE_MS => {
            *armed = None;
            true
        }
        _ => {
            *armed = Some((exe.to_string(), now));
            false
        }
    }
}

/// The private working set of every process by PID, bytes: what Task Manager calls memory (as rtaskmgr's sys/usage.rs
/// reads it, from one call into the kernel). Empty: it did not answer.
fn private_ws() -> HashMap<u32, u64> {
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQuerySystemInformation(class: u32, info: *mut std::ffi::c_void, len: u32, ret: *mut u32) -> i32;
    }
    /// The start of SYSTEM_PROCESS_INFORMATION (64-bit).
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Head {
        next: u32,
        threads: u32,
        private_ws: u64,
        skipped: [u64; 8],
        pid: usize,
    }
    let mut buf = vec![0u64; 1 << 16];
    let mut out = HashMap::new();
    for _ in 0..4 {
        let (len, mut need) = (buf.len() * 8, 0u32);
        let st = unsafe { NtQuerySystemInformation(5 /*SystemProcessInformation*/, buf.as_mut_ptr().cast(), len as u32, &mut need) };
        if st as u32 == 0xC000_0004 /*STATUS_INFO_LENGTH_MISMATCH*/ {
            buf = vec![0; need as usize / 8 + (1 << 13)]; // more may start before the next try
            continue;
        }
        let mut at = 0;
        while st >= 0 && at + size_of::<Head>() <= len {
            let p = unsafe { buf.as_ptr().cast::<u8>().add(at).cast::<Head>().read_unaligned() };
            out.insert(p.pid as u32, p.private_ws);
            if p.next == 0 {
                break;
            }
            at += p.next as usize;
        }
        break;
    }
    out
}

/// Processes added up by exe name, the biggest first: (exe, the PID of its biggest process, bytes).
fn group(processes: &[(u32, String)], memory: &HashMap<u32, u64>) -> Vec<(String, u32, u64)> {
    let mut by: HashMap<String, (u64, u64, u32)> = HashMap::new(); // sum, biggest, its PID
    for (pid, exe) in processes {
        let exe = exe.to_lowercase();
        if NO_PROGRAM.contains(&exe.as_str()) {
            continue;
        }
        let bytes = memory.get(pid).copied().unwrap_or(0);
        let e = by.entry(exe).or_insert((0, 0, *pid));
        e.0 += bytes;
        if bytes > e.1 {
            (e.1, e.2) = (bytes, *pid);
        }
    }
    let mut v: Vec<_> = by.into_iter().map(|(exe, (sum, _, pid))| (exe, pid, sum)).collect();
    v.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    v
}

fn top() -> Vec<Program> {
    let memory = private_ws();
    group(&winrust_common::proc::list(), &memory).into_iter().take(MAX).map(|(exe, pid, bytes)| {
        let path = winrust_common::proc::exe_path(pid).unwrap_or_default();
        let name = if path.is_empty() { exe.strip_suffix(".exe").unwrap_or(&exe).to_string() } else { unsafe { crate::mac::app_name(&path) } };
        Program { exe, name, bytes, path: path.to_lowercase(), windows: 0 }
    }).collect()
}

/// "420 MB", "1,9 GB".
fn amount(bytes: u64, comma: bool) -> String {
    let mb = (bytes + (1 << 19)) >> 20;
    if mb < 1000 {
        return format!("{mb} MB");
    }
    let gb = format!("{:.1} GB", bytes as f64 / (1u64 << 30) as f64);
    if comma { gb.replace('.', ",") } else { gb }
}

/// A row's name and memory, or its "Close" button.
pub(super) unsafe fn paint(dc: HDC, r: RECT, b: Btn, hot: bool, font: HFONT, [bg, white, dim, accent]: [u32; 4]) {
    let (Btn::Program(i) | Btn::Close(i)) = b else { return };
    let Some(p) = SHOWN.with_borrow(|v| v.get(i).cloned()) else { return };
    SelectObject(dc, font);
    if b == Btn::Close(i) {
        let armed = ARMED.with_borrow(|a| a.as_ref().is_some_and(|a| a.0 == p.exe));
        let pill = RECT { top: r.top + sc(2), bottom: r.bottom - sc(2), ..r };
        let fill = if armed { mix(bg, accent, if hot { 0.65 } else { 0.5 }) } else { mix(bg, white, if hot { 0.22 } else { 0.11 }) };
        round_fill(dc, pill, fill, (pill.bottom - pill.top) as f32);
        let all; // more than one window would go: say so
        let label = if armed && p.windows > 1 {
            all = format!("{} {}?", t!("Все", "All", de: "Alle", es: "Las", fr: "Les", pt: "As", uk: "Усі", pl: "Wszystkie", zh: "全部", tw: "全部", ja: "全部"), p.windows);
            all.as_str()
        } else if armed {
            t!("Точно?", "Sure?", de: "Sicher?", es: "¿Seguro?", fr: "Sûr ?", pt: "Certeza?", uk: "Точно?", pl: "Na pewno?", zh: "确定？", tw: "確定？", ja: "本当に？")
        } else {
            t!("Закрыть", "Close", de: "Schließen", es: "Cerrar", fr: "Fermer", pt: "Fechar", uk: "Закрити", pl: "Zamknij", zh: "关闭", tw: "關閉", ja: "閉じる")
        };
        text(dc, label, pill, white, DT_CENTER);
        return;
    }
    // the memory stands in one column, with and without a button beside it
    let end = if p.windows > 0 { r.right } else { r.right - sc(CLOSE_W) };
    text(dc, &p.name, RECT { left: r.left + sc(6), right: end - sc(62), ..r }, white, DT_LEFT);
    text(dc, &amount(p.bytes, winrust_common::numbers::decimal_comma()), RECT { left: end - sc(60), right: end - sc(6), ..r }, dim, DT_RIGHT);
}

#[cfg(test)]
#[path = "ram_tests.rs"]
mod tests;
