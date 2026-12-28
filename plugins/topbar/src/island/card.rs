//! The island's permission card for Claude Code (crate::agent): who asks, the whole call, and three buttons.
//! The card grows with the call; what does not fit the tallest one is scrolled to with the wheel.
use super::*;
use crate::agent::event;

pub(super) const SIZE: (f32, f32) = (380.0, 160.0);
pub(super) const TALLEST: (f32, f32) = (SIZE.0, 384.0); // no taller than the open island with all its rows (glass::largest)
const TEXT_W: i32 = 348; // the width of the call, logical px
const AROUND: i32 = 48; // above the call and again below it: who asks, the buttons
const HINT: i32 = 16; // the line that says there is more
const LIMIT: usize = 20_000; // characters; a longer call is not allowed from here

thread_local! {
    static VIEW: Cell<(u64, i32, i32)> = const { Cell::new((0, SIZE.1 as i32, 0)) }; // the card: id, height (logical px), scroll (window px)
}

/// For a call `text` logical px tall: the card's height, and whether part of it has to be scrolled to.
fn height(text: i32) -> (i32, bool) {
    let need = text + 2 * AROUND;
    (need.clamp(SIZE.1 as i32, TALLEST.1 as i32), need > TALLEST.1 as i32)
}

/// The scroll kept inside a call `text` tall, seen through a box `view` tall.
fn clamped(scroll: i32, text: i32, view: i32) -> i32 {
    scroll.clamp(0, (text - view).max(0))
}

/// The height the card wants now, logical px.
pub(super) fn tall() -> f32 {
    VIEW.get().1 as f32
}

/// No card: the next one starts small and at its top.
pub(super) fn forget() {
    VIEW.set((0, SIZE.1 as i32, 0));
}

/// The wheel over a card scrolls its call and does nothing else; false: there is no card.
pub(super) unsafe fn wheel(wp: WPARAM) -> bool {
    if agent::lock().card.is_none() {
        return false;
    }
    let steps = crate::bar_input::wheel_notches(i32::MIN + 2, wp); // a remainder of its own
    if steps != 0 {
        let (id, tall, scroll) = VIEW.get();
        VIEW.set((id, tall, (scroll - steps * sc(48)).max(0))); // `draw` holds it at the end
        SetTimer(HWND_ISL.load(Relaxed) as HWND, TIMER, FRAME_MS, None);
    }
    true
}

/// Allow, Deny and "In terminal" along the bottom; Allow takes half the width.
pub(super) fn buttons(w: i32, h: i32) -> [(RECT, Btn); 3] {
    let gap = sc(8);
    let all = w - sc(32) - 2 * gap;
    let (bw, rest) = (all / 4, all - 2 * (all / 4));
    let at = |left: i32, width: i32| RECT { left, top: h - sc(40), right: left + width, bottom: h - sc(12) };
    let deny = sc(16) + rest + gap;
    [(at(sc(16), rest), Btn::Allow), (at(deny, bw), Btn::Deny), (at(deny + bw + gap, bw), Btn::Term)]
}

pub(super) struct Colors {
    pub bg: u32,
    pub white: u32,
    pub dim: u32,
    pub accent: u32,
}

pub(super) unsafe fn draw(dc: HDC, w: i32, h: i32, top: i32, hot: Option<Btn>, title: HFONT, small: HFONT, c: Colors) {
    let mut a = agent::lock();
    let Some(card) = a.card.as_mut() else { return };
    let y = |v: i32| top + sc(v);
    let row = |t: i32, b: i32| RECT { left: sc(16), top: y(t), right: w - sc(16), bottom: y(b) };
    SelectObject(dc, title);
    text(dc, &format!("Claude · {}", card.ask.project), row(10, 28), c.white, DT_LEFT);
    SelectObject(dc, small);
    text(dc, &card.ask.tool, row(28, 44), mix(c.accent, c.white, 0.35), DT_LEFT); // some accents are too dark on black
    let what = event::detail(&card.ask.input);
    let mut wide: Vec<u16> = what.chars().take(LIMIT).collect::<String>().encode_utf16().collect();
    let flags = DT_WORDBREAK | DT_EDITCONTROL | DT_NOPREFIX | DT_EXPANDTABS;
    let mut size = RECT { left: 0, top: 0, right: sc(TEXT_W), bottom: 0 };
    if !wide.is_empty() {
        DrawTextW(dc, wide.as_ptr(), wide.len() as i32, &mut size, flags | DT_CALCRECT);
    }
    let (tall, scrolls) = height((size.bottom as f32 * 100.0 / sc(100) as f32).ceil() as i32 + 1); // 1 spare for rounding
    // judged on the whole call, not on what is shown of it; DrawTextW cuts a line that is wider than the box
    let hidden = event::deceptive(&what);
    let long = what.chars().count() > LIMIT || size.right > sc(TEXT_W);
    // the full size: while it grows nothing can be allowed anyway
    let grown = w >= sc(SIZE.0 as i32) - 2 && h - top >= sc(tall) - 2;
    card.allowable = grown && !hidden && !long;
    let bottom = h - sc(AROUND) - if scrolls { sc(HINT) } else { 0 };
    let view = RECT { left: sc(16), top: y(AROUND), right: w - sc(16), bottom: bottom.max(y(AROUND)) }; // never inside out
    let (id, _, scroll) = VIEW.get();
    let scroll = clamped(if id == card.id { scroll } else { 0 }, size.bottom, view.bottom - view.top);
    VIEW.set((card.id, tall, scroll));
    SetTextColor(dc, c.white);
    if !wide.is_empty() {
        let mut at = RECT { left: view.left, top: view.top - scroll, right: view.left + sc(TEXT_W), bottom: view.top - scroll + size.bottom };
        let saved = SaveDC(dc);
        IntersectClipRect(dc, view.left, view.top, view.right, view.bottom); // never over the head or the buttons
        DrawTextW(dc, wide.as_mut_ptr(), wide.len() as i32, &mut at, flags);
        RestoreDC(dc, saved);
    }
    if scrolls && grown && scroll < size.bottom - (view.bottom - view.top) {
        SelectObject(dc, title);
        let under = RECT { left: view.left, top: view.bottom, right: view.right, bottom: view.bottom + sc(HINT) };
        text(dc, t!("▼ Ещё — прокрутите", "▼ More – scroll", de: "▼ Mehr – scrollen", ar: "▼ المزيد – مرّر", zh: "▼ 更多 – 滚动查看", tw: "▼ 更多 – 捲動查看", es: "▼ Más – desplázate", uk: "▼ Ще — прокрутіть"), under, mix(c.accent, c.white, 0.35), DT_CENTER);
    }
    if grown && card.shown == 0 {
        card.shown = now();
    }
    let ready = card.allowable && now() >= card.shown + agent::ARM_MS;
    drop(a);
    if h < sc(SIZE.1 as i32) - 2 {
        return;
    }
    SelectObject(dc, title);
    for (r, b) in buttons(w, h) {
        let is_hot = hot == Some(b);
        let (label, fill, ink) = match b {
            Btn::Deny => (t!("Отклонить", "Deny", de: "Ablehnen", ar: "رفض", zh: "拒绝", tw: "拒絕", es: "Denegar", uk: "Відхилити", pl: "Odmów"), mix(c.bg, c.white, if is_hot { 0.22 } else { 0.11 }), c.white),
            Btn::Term => (t!("В терминале", "In terminal", de: "Im Terminal", ar: "في الطرفية", zh: "在终端中", tw: "在終端機中", es: "En la terminal", uk: "У терміналі", pl: "W terminalu"), mix(c.bg, c.white, if is_hot { 0.22 } else { 0.11 }), c.white),
            _ if hidden => (t!("Скрытые символы", "Hidden characters", de: "Versteckte Zeichen", ar: "أحرف مخفية", zh: "隐藏字符", tw: "隱藏字元", es: "Caracteres ocultos", uk: "Приховані символи", pl: "Ukryte znaki"), mix(c.bg, c.white, 0.05), c.dim),
            _ if long => (t!("Не помещается", "Too long", de: "Zu lang", ar: "طويل جدًا", zh: "内容过长", tw: "內容過長", es: "Demasiado largo", uk: "Не вміщується", pl: "Za długie"), mix(c.bg, c.white, 0.05), c.dim),
            _ => (t!("Разрешить", "Allow", de: "Erlauben", ar: "سماح", zh: "允许", tw: "允許", es: "Permitir", uk: "Дозволити", pl: "Zezwól"), mix(c.bg, c.accent, if !ready { 0.25 } else if is_hot { 0.85 } else { 0.65 }), if ready { c.white } else { c.dim }),
        };
        round_fill(dc, r, fill, (r.bottom - r.top) as f32);
        text(dc, label, r, ink, DT_CENTER);
    }
}

/// From the pipe's threads.
pub(super) fn changed() {
    let h = HWND_ISL.load(Relaxed) as HWND;
    if !h.is_null() {
        unsafe { PostMessageW(h, WM_AGENT, 0, 0) };
        unsafe { PostMessageW(BAR.load(Relaxed) as HWND, WM_TIMER, CRITTER_TIMER, 0) }; // the bar's critter at once
    }
}

/// A session finished, or a new state to draw.
pub(super) fn notice() {
    let notice = agent::lock().notice.take();
    ST.with_borrow_mut(|s| {
        if let Some(n) = notice.filter(|_| hud_on()) {
            s.flash("\u{E73E}", n, -1, 4000);
        }
        s.dirty = true;
    });
}

/// While a card is up its buttons are the only ones.
pub(super) unsafe fn button_at(x: i32, y: i32) -> Option<Option<(RECT, Btn)>> {
    agent::lock().card.as_ref()?;
    let (w, h) = ST.with_borrow(|s| (sc(s.w as i32), sc(s.h as i32)));
    Some(buttons(w, h).into_iter().find(|(r, _)| hit(r, x, y)))
}

pub(super) fn click(b: Btn) {
    agent::answer(match b { Btn::Deny => "deny", Btn::Allow => "allow", _ => "" }, now());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_call_grows_the_card_and_then_scrolls() {
        assert_eq!(height(0), (160, false));
        assert_eq!(height(64), (160, false));
        assert_eq!(height(200), (296, false));
        assert_eq!(height(5000), (TALLEST.1 as i32, true));
        assert_eq!((clamped(-10, 500, 300), clamped(90, 500, 300), clamped(999, 500, 300), clamped(50, 40, 64)), (0, 90, 200, 0));
    }
}
