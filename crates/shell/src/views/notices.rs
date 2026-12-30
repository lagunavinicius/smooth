//! The island of the notifications: at rest, with the one that has just come, and with the list. What a message says is only
//! taken from `State::notices`, which leaves out what is not to be read.
use super::bar::Flow;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::{Align, TextStyle};
use smooth_core::config::Island;
use smooth_core::i18n::{plural, tr};
use smooth_core::notices::{Notice, Shown};
use smooth_core::toast::callers;
use smooth_core::{rect, Rect};

/// So many apps have their icon on the island.
const APPS: usize = 3;

/// What is new, in words.
fn new(n: usize) -> String {
    if n > 1 {
        plural(n as u64, "new message", "new messages")
    } else {
        tr("New message").into()
    }
}

/// All of the island, or what is left of it at the edge: from whom, and how many.
pub(super) fn at_rest(f: &mut Flow, st: &State, small: bool) {
    let c = f.c;
    let (icon, font) = if small { (16.0, 12.0) } else { (20.0, 13.0) };
    let mut apps: Vec<String> = vec![];
    for g in st.notices.groups() {
        if !apps.contains(&g[0].app) {
            apps.push(g[0].app.clone());
        }
    }
    apps.truncate(APPS);
    if apps.is_empty() {
        return f.icon(g::BELL, if small { 13.0 } else { 16.0 }, c.dim);
    }
    let (down, step) = (f.down, (icon * 0.9_f32).round());
    f.add(icon + step * (apps.len() - 1) as f32, |ui, r| {
        // The newest lies on top.
        for (i, app) in apps.into_iter().enumerate().rev() {
            let at = i as f32 * step;
            let r = if down { rect(r.cx() - icon / 2.0, r.y + at, icon, icon) } else { rect(r.x + at, r.cy() - icon / 2.0, icon, icon) };
            ui.picture(&IconRef::App(app), r);
        }
    });
    f.gap(match (down, small) {
        (true, _) => 3.0,
        (_, true) => 6.0,
        _ => 8.0,
    });
    let n = st.notices.count();
    let n = if n > 99 { "99+".to_string() } else { n.to_string() };
    f.sized(&n, if n.len() > 1 { &n } else { "8" }, font, 600, c.text);
}
/// The same for those who cannot see it. A name is all it tells of a message.
pub fn detail(st: &State) -> String {
    if st.notes_denied {
        return tr("Windows is not sharing notifications").into();
    }
    let groups = st.notices.groups();
    let from: Vec<&str> = groups.iter().flatten().map(|n| n.from.as_str()).collect();
    if from.is_empty() {
        tr("No notifications").into()
    } else {
        callers(&from)
    }
}

/// What a message is called and what it says, as far as that may be read.
fn words(n: &Notice, count: usize) -> (String, String) {
    match &n.words {
        Some(w) if w.title.is_empty() => (n.from.clone(), w.body.clone()),
        Some(w) => (w.title.clone(), w.body.clone()),
        None => (n.from.clone(), new(count)),
    }
}
/// All of it in one sentence, for a screen reader.
pub fn spoken(s: &Shown) -> String {
    match s {
        Shown::Message { newest: n, count } => {
            let more = if *count > 1 && n.words.is_some() { format!("{}: ", new(*count)) } else { String::new() };
            more + &read(n, *count)
        }
        Shown::More { count, from } => format!("{}: {from}", new(*count)),
    }
}
fn read(n: &Notice, count: usize) -> String {
    let (title, body) = words(n, count);
    if title == n.from {
        format!("{title}: {body}")
    } else {
        format!("{}: {title}. {body}", n.from)
    }
}

// The one that has just come.

const W: f32 = 340.0;
const X: f32 = 70.0;
const WORDS: f32 = W - X - 18.0;
const TOP: f32 = 51.0;
/// Four lines.
const MOST: f32 = 68.0;

/// The head, the title, and what it says.
fn card(st: &State, monitor: isize) -> Option<(String, String, String)> {
    Some(match st.arrived(monitor)? {
        Shown::Message { newest: n, count } => {
            let (title, body) = words(&n, count);
            let head = match (&n.words, count) {
                (Some(_), 2..) => format!("{} · {}", n.from, new(count)),
                (None, _) => tr("Notifications").into(),
                _ => n.from.clone(),
            };
            (head, title, body)
        }
        Shown::More { count, from } => (tr("Notifications").into(), new(count), from),
    })
}
pub fn card_size(st: &State, sh: &Shared, ctx: Ctx) -> (f32, f32) {
    let body = card(st, ctx.monitor).map_or(String::new(), |c| c.2);
    let h = if body.is_empty() { 0.0 } else { sh.measure(&body, 12.5, 400, Some(WORDS)).1.min(MOST).ceil() + 1.0 };
    (W, TOP + h + 15.0)
}
pub fn draw_card(ui: &mut Ui) {
    let (st, c, a) = (ui.st, ui.c, ui.p.area());
    let (Some(shown), Some((head, title, body))) = (st.arrived(ui.ctx.monitor), card(st, ui.ctx.monitor)) else { return };
    let act = match &shown {
        Shown::Message { newest, .. } => Act::NoteOpen(newest.id),
        Shown::More { .. } => Act::Open(What::Widget(Island::Notifications)),
    };
    let s = ui.spot(a, &spoken(&shown), super::radius(st, &What::Arrival, (a.w, a.h)), act);
    s.alt = match &shown {
        Shown::Message { newest, .. } if !newest.app.is_empty() => Act::Open(What::Menu(Menu::Sender(newest.app.clone(), false))),
        _ => Act::Open(What::Menu(Menu::Island(Island::Notifications))),
    };
    let face = rect(16.0, 16.0, 40.0, 40.0);
    match &shown {
        Shown::Message { newest: n, .. } => ui.from(&icon(n), n.words.as_ref().and_then(|w| w.face.as_ref()), face),
        Shown::More { .. } => ui.p.icon(g::BELL, face, 22.0, c.dim),
    }
    ui.text(&head, rect(X, 12.0, WORDS - 24.0, 17.0), 11.5, 400, c.dim);
    ui.text(&title, rect(X, 29.0, WORDS, 20.0), 13.5, 600, c.text);
    ui.p.text(&body, rect(X, TOP, WORDS, a.h - TOP - 14.0), TextStyle { size: 12.5, weight: 400, align: Align::Left, color: c.text.alpha(0.86), wrap: true });
    // Several are more than anybody should throw away unread.
    if let Shown::Message { newest, .. } = shown {
        ui.icon_button(rect(a.w - 38.0, 8.0, 28.0, 28.0), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(newest.id));
    }
}
fn icon(n: &Notice) -> IconRef {
    if n.app.is_empty() {
        IconRef::Glyph(g::BELL)
    } else {
        IconRef::App(n.app.clone())
    }
}

// The list.

const LIST: f32 = 372.0;
const PAD: f32 = 16.0;
const HEAD: f32 = 34.0;
/// The name of an app, and a message with one line.
const APP: f32 = 34.0;
const ROW: f32 = 38.0;
const GAP: f32 = 6.0;
/// What stands to the right of the words: when that was, and the cross.
const WHEN: f32 = 58.0;
const CROSS: f32 = 32.0;
/// How many lines a message has at the most.
const LINES: f32 = 3.0;

/// Beside the title if it fits there, below it otherwise: how wide the title is then, and how high the words below are.
fn fits(sh: &Shared, w: f32, title: &str, body: &str) -> (f32, f32) {
    let t = sh.measure(title, 13.0, 600, None).0.ceil() + 1.0;
    let flat = body.replace('\n', " ");
    if body.is_empty() || t + 8.0 + sh.measure(&flat, 12.5, 400, None).0 <= w - WHEN {
        return (t, 0.0);
    }
    let line = sh.measure("0", 12.5, 400, None).1;
    (w - WHEN, sh.measure(&flat, 12.5, 400, Some(w)).1.min(line * LINES).ceil())
}
fn row_words(n: &Notice) -> (String, String) {
    match n.words {
        Some(_) => words(n, 1),
        // The name stands above.
        None => (String::new(), new(1)),
    }
}
/// How wide the words of a message are.
fn room(w: f32) -> f32 {
    w - 12.0 - CROSS
}
fn row_height(sh: &Shared, w: f32, n: &Notice) -> f32 {
    let (title, body) = row_words(n);
    match fits(sh, room(w), &title, &body).1 {
        0.0 => ROW,
        below => 30.0 + below + 9.0,
    }
}
fn height(st: &State, sh: &Shared) -> f32 {
    let w = LIST - 2.0 * PAD;
    st.notices.groups().iter().map(|g| APP + g.iter().map(|n| row_height(sh, w, n) + GAP).sum::<f32>()).sum()
}
pub fn size(st: &State, sh: &Shared, ctx: Ctx) -> (f32, f32) {
    let h = match st.notices.count() {
        _ if st.notes_denied => 150.0,
        0 => 110.0,
        _ => height(st, sh),
    };
    (LIST, (PAD + HEAD + h + PAD - GAP).min(ctx.h - 90.0).min(620.0))
}
pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut head = a.cut_top(HEAD);
    head.h = 24.0;
    if st.notes_denied {
        ui.text(tr("Notifications"), head, 15.0, 600, c.text);
        ui.empty(rect(a.x - 18.0, a.y, a.w + 36.0, a.h - 40.0), g::BELL, tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"));
        ui.button(rect(a.cx() - 80.0, a.bottom() - 36.0, 160.0, 32.0), None, tr("Open settings"), Kind::Normal, Act::Url(ACCESS.into()));
        return;
    }
    if st.notices.count() == 0 {
        ui.text(tr("Notifications"), head, 15.0, 600, c.text);
        return ui.empty(a, g::BELL, tr("No notifications"), tr("Enjoy the quiet"));
    }
    let label = tr("Clear everything");
    let w = ui.p.measure(label, 12.5, 400).ceil() + 2.0;
    let clear = head.cut_right(w);
    ui.text(label, clear, 12.5, 400, c.accent);
    ui.spot(rect(clear.x - 8.0, clear.y - 1.0, clear.w + 16.0, 26.0), label, 10.0, Act::NotesClear);
    ui.text(tr("Notifications"), head, 15.0, 600, c.text);
    // The last gap is where the panel ends.
    let list = rect(a.x, a.y, a.w, a.h + GAP);
    ui.out.body = Some((list, height(st, ui.p.shared())));
}
/// Where Windows can be told to share them.
pub const ACCESS: &str = "ms-settings:privacy-notifications";
pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    for g in st.notices.groups() {
        let mut head = a.cut_top(APP);
        ui.picture(&icon(&g[0]), rect(head.x + 1.0, head.y + 6.0, 20.0, 20.0));
        head.cut_left(30.0);
        let cross = head.cut_right(CROSS);
        ui.text(&g[0].from, rect(head.x, head.y, head.w, 32.0), 12.5, 400, c.dim);
        if g.len() > 1 {
            let ids = g.iter().map(|n| n.id).collect();
            ui.icon_button(rect(cross.x, head.y + 3.0, 26.0, 26.0), g::CLOSE, tr("Dismiss all"), Act::NotesDismiss(ids)).detail = g[0].from.clone();
        }
        for n in &g {
            let r = a.cut_top(row_height(ui.p.shared(), a.w, n) + GAP);
            row(ui, rect(r.x, r.y, r.w, r.h - GAP), n);
        }
    }
}
fn row(ui: &mut Ui, r: Rect, n: &Notice) {
    let (st, c) = (ui.st, ui.c);
    let (title, body) = row_words(n);
    let when = super::home::ago(st, n.at);
    ui.plate(r, 13.0, c.card);
    let s = ui.spot(r, &read(n, 1), 13.0, Act::NoteOpen(n.id));
    s.detail = when.clone();
    if !n.app.is_empty() {
        s.alt = Act::Open(What::Menu(Menu::Sender(n.app.clone(), false)));
    }
    let w = room(r.w);
    let (wide, below) = fits(ui.p.shared(), w, &title, &body);
    let x = r.x + 12.0;
    let line = rect(x, r.y + 9.0, w - WHEN, 20.0);
    ui.right(&when, rect(x + w - WHEN, line.y, WHEN - 4.0, 20.0), 11.5, 400, c.dim);
    ui.icon_button(rect(r.right() - 32.0, line.y - 4.0, 28.0, 28.0), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
    ui.text(&title, rect(x, line.y, line.w.min(wide), 20.0), 13.0, 600, c.text);
    let body = body.replace('\n', " ");
    if below == 0.0 {
        let from = if title.is_empty() { 0.0 } else { wide + 8.0 };
        ui.text(&body, rect(x + from, line.y, line.w - from, 20.0), 12.5, 400, c.dim);
    } else {
        ui.p.text(&body, rect(x, r.y + 30.0, w, below), TextStyle { size: 12.5, weight: 400, align: Align::Left, color: c.dim, wrap: true });
    }
}
