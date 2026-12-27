//! topbar: the music button of the Oxid dock, between the critter and Task View: it is there while a media session
//! is, a click plays or pauses, the wheel skips (bar_input).
use super::*;

pub(crate) const MUSIC: i32 = -44; // its id on the bar, after the critter's -43

thread_local! {
    static SHOWN: Cell<Option<bool>> = const { Cell::new(None) }; // what the dock shows: a session, and is it playing
}

/// Its cell after the critter: left edge and width. Width 0 without a session, and on another monitor's dock.
pub(crate) fn music_slot() -> (i32, i32) {
    let (cx, cw) = critter_slot();
    let x = cx + cw + if crate::mac::search().2 { sc(6) } else { 0 };
    (x, if SHOWN.get().is_some() && mac_dock() && !crate::second::lent() { crate::mac::small() } else { 0 })
}

/// Playing (the button shows pause) or not (it shows play).
pub(crate) fn music_playing() -> bool {
    SHOWN.get() == Some(true)
}

/// The bar's 1 s tick. The island reads the media itself; without it (and its HUD) nobody does, so this does.
pub(crate) unsafe fn music_tick() {
    if !mac_dock() {
        return;
    }
    super::feed::watch_media();
    if !on() && !hud_on() {
        poll_media();
    }
    show_state();
}

/// The dock is painted (and, with another width, laid out) again only for a session that came or went, or play turning
/// into pause: never for the player's progress.
unsafe fn show_state() {
    let new = media().map(|m| m.playing);
    if SHOWN.replace(new) != new {
        if new.is_none() && HOT.get() == MUSIC {
            HOT.set(NONE); // the wheel there is the volume's again
        }
        InvalidateRect(BAR.load(Relaxed) as HWND, null(), 0);
    }
}

pub(crate) unsafe fn music_click() {
    crate::quick::media(1); // as the island's button
    show_state(); // the mark follows the click at once
}

pub(crate) fn music_tip() -> String {
    match media() {
        Some(m) if !m.title.is_empty() && !m.artist.is_empty() => format!("{} – {}", m.title, m.artist),
        Some(m) if !m.title.is_empty() => m.title,
        _ => t!("Музыка", "Music", ar: "الموسيقى", ja: "音楽", pt: "Música", cs: "Hudba", zh: "音乐", es: "Música", de: "Musik", fr: "Musique", tr: "Müzik", ko: "음악", tw: "音樂", uk: "Музика").into(),
    }
}
