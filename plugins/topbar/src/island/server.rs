//! topbar: the island's dot for a server of the user's own, named as `host:port` in `%APPDATA%\topbar-server.txt`:
//! blue (green is the camera's) when it takes a TCP connection, red when it does not, grey before that is known. Nothing is sent.

use super::*;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Mutex;
use std::time::Duration;

pub(super) const ROOM: f32 = 12.0; // the pill at rest is this much wider for it, logical px
const EVERY: Duration = Duration::from_secs(60);
const SOON: Duration = Duration::from_secs(10); // after a first failure: the PC may just have woken up
const WAIT: Duration = Duration::from_secs(2);
const LONGEST: usize = 255; // of the address

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Dot {
    Unknown,
    Up,
    Down,
}

static FOUND: Mutex<Option<Dot>> = Mutex::new(None); // what the thread found last; None: no address, no dot
static STARTED: AtomicBool = AtomicBool::new(false);

thread_local! {
    static SEEN: Cell<Option<Dot>> = const { Cell::new(None) }; // FOUND as the island last took it
    static SHOWN: Cell<Option<Dot>> = const { Cell::new(None) }; // the dot of the island as it is now
}

/// The file's text as an address: one line of `host:port`, at most 255 characters. Anything else counts as no file.
fn address(text: &str) -> Option<&str> {
    let line = text.strip_prefix('\u{feff}').unwrap_or(text).trim_end_matches(['\r', '\n']);
    let (host, port) = line.rsplit_once(':')?;
    let ok = line.len() <= LONGEST && line.bytes().all(|b| b.is_ascii_graphic()) && !host.is_empty() && port.parse::<u16>().is_ok_and(|p| p != 0);
    ok.then_some(line)
}

/// The address from the file. Its size is looked at first: the bar runs as administrator and reads no more than that.
fn read() -> Option<String> {
    let file = crate::options::appdata_file("topbar-server.txt");
    if !std::fs::metadata(&file).is_ok_and(|m| m.is_file() && m.len() <= LONGEST as u64 + 5) {
        return None; // the 5: a BOM and a line end
    }
    address(&std::fs::read_to_string(&file).ok()?).map(str::to_string)
}

/// The dot after one more try. `fails`: how many failed in a row, red from the second on.
fn after(dot: Dot, fails: &mut u32, reached: bool) -> Dot {
    *fails = if reached { 0 } else { fails.saturating_add(1) };
    match *fails {
        0 => Dot::Up,
        1 => dot,
        _ => Dot::Down,
    }
}

/// One connection, closed at once. The name is looked up here too, so this stays off the bar's thread.
fn reaches(at: &str) -> bool {
    at.to_socket_addrs().is_ok_and(|mut all| all.any(|a| TcpStream::connect_timeout(&a, WAIT).is_ok()))
}

/// The thread, for as long as the bar runs: the file, one try, a minute's rest.
fn keep_trying() {
    let (mut at, mut dot, mut fails) = (None, Dot::Unknown, 0);
    loop {
        let new = if on() { read() } else { None };
        if new != at {
            (at, dot, fails) = (new, Dot::Unknown, 0);
            *FOUND.lock().unwrap() = at.is_some().then_some(dot);
        }
        if let Some(a) = &at {
            dot = after(dot, &mut fails, reaches(a));
            *FOUND.lock().unwrap() = Some(dot);
        }
        std::thread::sleep(if fails == 1 { SOON } else { EVERY });
    }
}

/// From the island's timer: starts the thread once; a change is drawn at the next step.
pub(super) fn tick() {
    if !on() {
        return;
    }
    crate::shared::spawn_one(&STARTED, keep_trying);
    let new = *FOUND.lock().unwrap();
    if SEEN.replace(new) != new {
        ST.with_borrow_mut(|s| s.dirty = true);
    }
}

/// The island takes `size` now: says which dot it carries. Only the pill at rest has one.
pub(super) fn place(size: Size) -> Option<Dot> {
    let dot = SEEN.get().filter(|_| size == Size::Compact);
    SHOWN.set(dot);
    dot
}

pub(super) fn shown() -> Option<Dot> {
    SHOWN.get()
}

pub(super) unsafe fn paint(dc: HDC, cx: i32, cy: i32, dot: Dot) {
    let d = sc(6);
    let c = match dot {
        Dot::Unknown => rgb(142, 142, 147),
        Dot::Up => rgb(10, 132, 255),
        Dot::Down => rgb(255, 69, 58),
    };
    round_fill(dc, RECT { left: cx - d / 2, top: cy - d / 2, right: cx - d / 2 + d, bottom: cy - d / 2 + d }, c, d as f32);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_one_short_line_of_host_and_port() {
        assert_eq!(address("example.test:80"), Some("example.test:80"));
        assert_eq!(address("\u{feff}example.test:80\r\n"), Some("example.test:80"));
        let long = format!("{}:80", "a".repeat(253));
        for bad in ["", "example.test", ":80", "example.test:0", "example.test:70000", "example.test:80 x", "example.test:80\nexample.test:80", long.as_str()] {
            assert_eq!(address(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn red_only_after_two_failures_in_a_row() {
        let (mut dot, mut fails) = (Dot::Unknown, 0);
        for (reached, want) in [(false, Dot::Unknown), (false, Dot::Down), (true, Dot::Up), (false, Dot::Up), (true, Dot::Up), (false, Dot::Up), (false, Dot::Down)] {
            dot = after(dot, &mut fails, reached);
            assert_eq!(dot, want);
        }
    }
}
