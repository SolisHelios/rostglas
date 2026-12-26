//! topbar: the Claude quota a status line script leaves in %APPDATA%, shown by the island.

/// What `topbar-claude-limits.json` says; what the script left out (all of it in a broken file) is None.
#[derive(Clone, Copy)]
pub(super) struct Quota {
    five: Option<f64>,
    five_reset: Option<u64>,
    week: Option<f64>,
    week_reset: Option<u64>,
    at: Option<u64>,
}

pub(super) fn parse(text: &str) -> Quota {
    let v: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
    let n = |key: &str| v[key].as_f64();
    let secs = |key: &str| n(key).map(|s| s as u64);
    Quota { five: n("five"), five_reset: secs("five_reset"), week: n("week"), week_reset: secs("week_reset"), at: secs("at") }
}

/// The file, looked at every 5 s at most and read again only when it was written anew; None without one.
pub(super) fn quota() -> Option<Quota> {
    type Seen = (std::time::Instant, Option<(std::time::SystemTime, Quota)>);
    static SEEN: std::sync::Mutex<Option<Seen>> = std::sync::Mutex::new(None);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let now = std::time::Instant::now();
    if let Some(s) = seen.as_ref().filter(|s| now.duration_since(s.0).as_secs() < 5) {
        return s.1.map(|f| f.1);
    }
    let path = crate::appdata_file("topbar-claude-limits.json");
    let file = std::fs::metadata(&path).and_then(|m| m.modified()).ok().map(|written| {
        let same = seen.as_ref().and_then(|s| s.1).filter(|f| f.0 == written);
        same.unwrap_or_else(|| (written, parse(&std::fs::read_to_string(&path).unwrap_or_default())))
    });
    *seen = Some((now, file));
    file.map(|f| f.1)
}

/// Unix seconds, as in the file.
pub(super) fn unix() -> u64 {
    crate::quick::wall_ms() / 1000
}

/// The percent used, while its window has not run out.
fn used(pct: Option<f64>, reset: Option<u64>, now: u64) -> Option<i64> {
    pct.filter(|_| reset.is_none_or(|r| r > now)).map(|p| p.round() as i64)
}

/// The compact pill's "Claude 34%".
pub(super) fn short(q: Option<Quota>, now: u64) -> String {
    q.and_then(|q| used(q.five, q.five_reset, now)).map_or_else(|| "Claude –".into(), |p| format!("Claude {p}%"))
}

/// The open island's line: both windows and how old the figures are.
pub(super) fn long(q: Quota, now: u64) -> String {
    let show = |p: Option<i64>| p.map_or_else(|| "–".into(), |p| format!("{p} %"));
    let (five, week) = (show(used(q.five, q.five_reset, now)), show(used(q.week, q.week_reset, now)));
    let (hours, days) = (t!("5 ч", "5 h", de: "5 Std.", tw: "5 小時"), t!("неделя", "week", de: "Woche", tw: "週"));
    let mut text = format!("Claude  {hours} {five} · {days} {week}");
    if let Some(at) = q.at {
        let min = now.saturating_sub(at) / 60;
        text += " · ";
        text += &if min < 60 { tf!("{} мин назад", "{} min ago", de: "vor {} Min.", tw: "{} 分鐘前", min) } else { tf!("{} ч назад", "{} h ago", de: "vor {} Std.", tw: "{} 小時前", min / 60) };
    }
    text
}
