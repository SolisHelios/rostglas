use super::*;

#[test]
fn processes_of_one_exe_add_up_and_the_biggest_comes_first() {
    let procs: Vec<(u32, String)> = [(1u32, "a.exe"), (2, "B.exe"), (3, "b.exe"), (4, "System"), (5, "Memory Compression")].map(|(p, n)| (p, n.to_string())).into();
    let memory = HashMap::from([(1, 50), (2, 30), (3, 40), (4, 999), (5, 999)]);
    assert_eq!(group(&procs, &memory), [("b.exe".to_string(), 3, 70), ("a.exe".to_string(), 1, 50)]);
}

#[test]
fn the_kernel_names_our_own_memory() {
    assert!(private_ws().get(&std::process::id()).is_some_and(|&b| b > 0));
}

#[test]
fn memory_reads_in_megabytes_then_gigabytes() {
    assert_eq!(amount(420 << 20, true), "420 MB");
    assert_eq!(amount(1945 << 20, true), "1,9 GB");
    assert_eq!(amount(1945 << 20, false), "1.9 GB");
    assert_eq!(amount(1000 << 20, false), "1.0 GB");
}

#[test]
fn the_shell_the_bar_and_windows_are_never_closed() {
    assert!(may_close("chrome.exe"));
    assert!(["explorer.exe", "topbar.exe", "reshell.exe", "svchost.exe", "applicationframehost.exe", "vmmem"].iter().all(|e| !may_close(e)));
}

#[test]
fn closing_takes_two_clicks_on_one_program_within_three_seconds() {
    let mut armed = None;
    assert!(!sure(&mut armed, "a.exe", 1000));
    assert!(!sure(&mut armed, "b.exe", 1100)); // another row only asks
    assert!(!sure(&mut armed, "b.exe", 1100 + DOUBLE_MS - 1)); // a double click is one click
    assert!(sure(&mut armed, "b.exe", 1100 + DOUBLE_MS) && armed.is_none());
    assert!(!sure(&mut armed, "a.exe", 2000));
    assert!(!sure(&mut armed, "a.exe", 2000 + SURE_MS)); // too late: asked anew
}

#[test]
fn short_memory_is_said_after_half_a_minute_and_then_rarely() {
    let mut s = Short { since: None, said: None };
    assert!(!warn(&mut s, LOW - 1, 0, true));
    assert!(!warn(&mut s, LOW - 1, LOW_FOR_MS - 1, true));
    assert!(!warn(&mut s, LOW, LOW_FOR_MS, true)); // free again: the half minute starts over
    assert!(!warn(&mut s, 0, 40_000, true));
    assert!(!warn(&mut s, 0, 40_000 + LOW_FOR_MS, false)); // it cannot be shown now
    assert!(warn(&mut s, 0, 40_000 + LOW_FOR_MS, true));
    assert!(!warn(&mut s, 0, 40_000 + AGAIN_MS, true));
    assert!(warn(&mut s, 0, 40_000 + LOW_FOR_MS + AGAIN_MS, true));
}

#[test]
fn rows_and_their_close_buttons_sit_apart() {
    let (w, top) = (sc(EXPANDED.0 as i32), sc((EXPANDED.1 + mixer::BLOCK_H) as i32));
    let h = top + MAX as i32 * sc(mixer::ROW_H as i32);
    let v = slots(w, top, h, &[true, false, true, true, true]);
    assert_eq!(v.len(), 9);
    for (i, (a, _)) in v.iter().enumerate() {
        assert!(a.left >= 0 && a.right <= w && a.left < a.right && a.bottom <= h);
        for (c, _) in &v[i + 1..] {
            assert!(a.right <= c.left || c.right <= a.left || a.bottom <= c.top || c.bottom <= a.top);
        }
    }
}
