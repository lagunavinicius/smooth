//! The island of the notifications: at rest, with the one that has just come, and with the list. What a message says is only
//! taken from `State::notices`, which leaves out what is not to be read.
use super::bar::Flow;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::{Align, TextStyle};
use smooth_core::config::{Island, Motif};
use smooth_core::i18n::{pair, plural, tr};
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
            let said = read(n, *count);
            if *count > 1 && n.words.is_some() {
                pair(new(*count), said)
            } else {
                said
            }
        }
        Shown::More { count, from } => pair(new(*count), from),
    }
}
fn read(n: &Notice, count: usize) -> String {
    let (title, body) = words(n, count);
    if title == n.from {
        pair(title, body)
    } else {
        pair(&n.from, format!("{title}. {body}"))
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
    if st.motif() != Motif::Off {
        let sh = ui.p.shared();
        let line = |t: &str, size, weight, y, w: f32, h| rect(X, y, sh.measure(t, size, weight, None).0.min(w), h);
        let mut taken = vec![face, rect(a.w - 38.0, 8.0, 28.0, 28.0), line(&head, 11.5, 400, 12.0, WORDS - 24.0, 17.0), line(&title, 13.5, 600, 29.0, WORDS, 20.0)];
        taken.extend(sh.taken(&body, 12.5, 400, WORDS).iter().map(|r| rect(X, TOP + r.y, r.w, r.h)));
        if let Some(at) = super::wings::corner(a, &taken) {
            super::wings::sign(ui.p, at, c.accent);
        }
    }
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
const WHEN: f32 = 70.0;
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

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::ui::tests::painter;
    use crate::views;
    use smooth_core::notices::Shows;
    use smooth_core::toast::Face;
    use smooth_platform::notify::Note;
    use std::time::{Duration, Instant};

    const HERE: Ctx = Ctx { apps: 0, monitor: 1, w: 1920.0, h: 1080.0 };
    const LIST: What = What::Widget(Island::Notifications);

    pub fn note(id: u32, app: &str, title: &str, body: &str) -> Note {
        let face = Some(Face { path: format!(r"C:\{title}.png"), round: true });
        let (app, title, body) = (app.to_string(), title.to_string(), body.to_string());
        Note { id, aumid: format!("{app}.id"), app, title, body, at: 1000 + id as i64, face, click: None, source: None, asks: false, tray: None, tag: None }
    }
    /// The island is on, and these have just come, the last one first in the list.
    pub fn with(new: Vec<Note>) -> State {
        let mut st = crate::ui::tests::state();
        assert!(st.cfg.bar.has(Island::Notifications), "new settings have it");
        let ids: Vec<u32> = new.iter().map(|n| n.id).collect();
        st.notes = new;
        st.file_notices(&ids, Instant::now());
        st
    }
    fn does(a: &Act) -> String {
        match a {
            Act::None => "nothing".into(),
            Act::NoteOpen(id) => format!("open {id}"),
            Act::NoteDismiss(id) => format!("dismiss {id}"),
            Act::NotesDismiss(ids) => format!("dismiss {ids:?}"),
            Act::NotesClear => "clear".into(),
            Act::Url(u) => u.clone(),
            Act::Open(w) | Act::Toggle(w) => format!("{w:?}"),
            Act::Unfold(k) => k.clone(),
            _ => "something else".into(),
        }
    }
    /// What it looks like, and all that is said about it.
    fn painted(gfx: &std::rc::Rc<smooth_compose::Gfx>, st: &State, what: &What) -> (Vec<u8>, Vec<Spot>, String) {
        let (w, h) = views::size(st, &gfx.shared, HERE, what);
        let mut spots = vec![];
        let px = gfx
            .offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
                p.inner(rect(0.0, 0.0, w, h), |p| {
                    let out = crate::render::view(p, st, HERE, what, rect(0.0, 0.0, w, h), 0.0);
                    spots.extend(out.spots);
                    if out.body.is_some() {
                        let mut ui = Ui::new(p, st, HERE);
                        views::body(&mut ui, what);
                        spots.extend(ui.out.spots);
                    }
                })
            })
            .unwrap();
        let said = spots.iter().map(|s| format!("{} {} {:?} {} {}\n", s.label, s.detail, s.tip, does(&s.act), does(&s.alt))).collect();
        (px, spots, said)
    }

    /// Every view that can show a notification.
    fn views_of(st: &mut State) -> Vec<What> {
        st.tab = Tab::Notes;
        let one = st.notes[0].clone();
        st.toast = Some(Toast { note: one, until: Instant::now() + Duration::from_secs(60), to: To::Sender });
        vec![What::Arrival, LIST, What::Island(Island::Notifications), What::Brief(Island::Notifications), What::Line(Island::Notifications), What::Note, What::Home]
    }
    #[test]
    fn only_who_leaves_nothing_of_a_message_to_be_seen_or_heard() {
        let (_queue, gfx) = painter();
        let make = |word: &str, shows| {
            let mut st = with(vec![note(1, "Chat", word, &format!("{word} says {word}")), note(2, "Mail", word, word)]);
            st.cfg.alerts.shows = shows;
            st.file_notices(&[], Instant::now());
            st
        };
        for shows in [Shows::All, Shows::Sender] {
            let (mut a, mut b) = (make("Zebra", shows), make("Quince and more", shows));
            let hidden = shows == Shows::Sender;
            for (what, _) in views_of(&mut a).into_iter().zip(views_of(&mut b)) {
                let ((px, _, said), (other, ..)) = (painted(&gfx, &a, &what), painted(&gfx, &b, &what));
                // At rest nobody reads anything anyway.
                let reads = !matches!(what, What::Island(_) | What::Brief(_) | What::Line(_));
                assert_eq!(px != other, reads && !hidden, "{what:?} looks the same whatever is written: {shows:?}");
                assert_eq!(said.contains("Zebra"), reads && !hidden, "{what:?}: {said}");
                assert_eq!(a.wanted.borrow().iter().any(|k| k.contains("Zebra")), !hidden && a.wanted.borrow().iter().any(|k| k.contains("Zebra")), "nor is there a face");
            }
            // The pill, where the island is left out, and the bar for those who cannot see it.
            a.cfg.bar.show(Island::Notifications, false);
            let (_, _, said) = painted(&gfx, &a, &What::Island(Island::Pill));
            assert_eq!(said.contains("Zebra"), !hidden, "{said}");
            let read = a.notices.shown().map(|s| spoken(&s)).unwrap_or_default() + &detail(&a);
            assert_eq!(read.contains("Zebra"), !hidden, "{read}");
        }
    }
    #[test]
    fn one_app_can_have_its_own_choice() {
        let mut st = with(vec![note(1, "Chat", "Zebra", "Zebra"), note(2, "Mail", "Letter", "Letter")]);
        st.cfg.alerts.shows_of.insert("Chat.id".into(), Shows::Sender);
        st.file_notices(&[], Instant::now());
        let all = format!("{:?}", st.notices.groups());
        assert!(!all.contains("Zebra") && all.contains("Letter"), "{all}");
        assert_eq!((st.seen(&st.notes[0]).title.as_str(), st.seen(&st.notes[1]).title.as_str()), ("Chat", "Letter"));
        // What Smooth itself says is never hidden.
        let own = Note { aumid: String::new(), ..note(3, "Smooth", "Time is up", "") };
        st.cfg.alerts.shows = Shows::Sender;
        assert_eq!(st.seen(&own).title, "Time is up");
    }
    #[test]
    fn a_card_opens_what_it_belongs_to_and_can_be_dismissed() {
        let (_queue, gfx) = painter();
        let st = with(vec![note(7, "Chat", "Ola", "Hello")]);
        let (_, spots, _) = painted(&gfx, &st, &What::Arrival);
        assert_eq!(spots.iter().map(|s| format!("{}: {}", s.label, does(&s.act))).collect::<Vec<_>>(), ["Chat: Ola. Hello: open 7", "Dismiss: dismiss 7"]);
        assert_eq!(does(&spots[0].alt), r#"Menu(Sender("Chat.id", false))"#);
        // Long words make it higher, but not without end.
        let high = |body: &str| card_size(&with(vec![note(7, "Chat", "Ola", body)]), &gfx.shared, HERE).1;
        assert!(high("") < high("Hello") && high("Hello") < high(&"Hello ".repeat(20)) && high(&"Hello ".repeat(100)) == high(&"Hello ".repeat(1000)));
        assert!(high(&"Hello ".repeat(1000)) < 140.0);
    }
    #[test]
    fn the_list_has_all_of_them_by_app() {
        let (_queue, gfx) = painter();
        let st = with(vec![note(1, "Chat", "Ola", "Hello"), note(2, "Mail", "Shop", "It is on its way"), note(3, "Chat", "Olek", "Hello")]);
        let (_, spots, _) = painted(&gfx, &st, &LIST);
        let acts: Vec<_> = spots.iter().map(|s| does(&s.act)).collect();
        assert_eq!(acts, ["clear", "dismiss [3, 1]", "open 3", "dismiss 3", "open 1", "dismiss 1", "open 2", "dismiss 2"]);
        assert!(spots.iter().all(|s| !s.label.is_empty()), "all of it can be heard");
        // Many of them scroll.
        let many = with((1..60).map(|i| note(i, "Chat", "Ola", "Hello")).collect());
        assert!(size(&many, &gfx.shared, HERE).1 <= 620.0 && height(&many, &gfx.shared) > 1000.0);
        // Without any there is nothing to press, and without access only the way to it.
        let mut none = with(vec![]);
        assert!(painted(&gfx, &none, &LIST).1.is_empty());
        none.notes_denied = true;
        assert_eq!(painted(&gfx, &none, &LIST).1.iter().map(|s| does(&s.act)).collect::<Vec<_>>(), [ACCESS]);
    }
    #[test]
    fn without_notifications_the_island_is_not_there() {
        let mut st = with(vec![note(1, "Chat", "Ola", "Hello")]);
        let there = |st: &State| st.islands_on(1).any(|i| i == Island::Notifications);
        assert!(there(&st));
        st.notes.clear();
        st.file_notices(&[], Instant::now());
        assert!(!there(&st) && st.arrived(1).is_none() && st.notices.next().is_none());
        // The same for one that lies by itself.
        st.cfg.bar.places.insert(Island::Notifications, smooth_core::place::Place::TOP);
        let apart = |st: &State| st.apart_on(1).any(|i| i == Island::Notifications);
        assert!(!apart(&st));
        st.notes_denied = true;
        assert!(apart(&st), "it says how to allow it");
    }
}
