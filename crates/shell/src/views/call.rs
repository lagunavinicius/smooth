//! The island of a call: the program it goes on in and the first of the buttons that offers, and all of them in its panel. Their
//! pictures are those of the program as they are now. What they mean is only known to that.
use super::bar::Flow;
use super::widgets::{thumb_sign, thumb_spot};
use crate::state::*;
use crate::ui::*;
use smooth_compose::Align;
use smooth_core::calls::Call;
use smooth_core::config::Island;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::thumbs::Button;

/// So many of them have a place on the island.
pub const FIRST: usize = 2;
/// The most room for the name of the program.
const NAME: f32 = 130.0;

/// All of the island, or what is left of it at the edge.
pub(super) fn at_rest(f: &mut Flow, st: &State, small: bool) {
    let c = f.c;
    let Some(call) = st.calls.newest() else { return example(f, small) };
    let (app, side) = (st.call_app(call), if small { 16.0 } else { 22.0 });
    let name = st.app_name(&app);
    f.add(side, |ui, r| ui.picture(&IconRef::App(app), r.center(side, side)));
    if !small && !f.down {
        f.gap(9.0);
        let w = f.wide(&name, 13.0, 600).ceil() + 1.0;
        f.add(w.min(NAME), |ui, r| ui.text(&name, r, 13.0, 600, c.text));
    }
    // One that is only away for a moment keeps its place.
    for n in 0..call.seats.min(FIRST) {
        place(f, small, n, |ui, r| {
            let Some(b) = st.buttons.get(&call.window).and_then(|row| row.shown().nth(n)) else { return };
            if small {
                return thumb_sign(ui, call.window, n, b, r, 14.0);
            }
            if !b.bare && !b.still {
                ui.plate(r, ROUND, c.track);
            }
            thumb_sign(ui, call.window, n, b, r, 16.0);
            let s = thumb_spot(ui, r, ROUND, &named(&name, n, b), call.window, b);
            s.alt = Act::Open(What::Menu(Menu::Island(Island::Call)));
        });
    }
}
const ROUND: f32 = 11.0;
fn place<'a, 'p>(f: &mut Flow<'_, 'a, 'p>, small: bool, n: usize, draw: impl FnOnce(&mut Ui<'a, 'p>, Rect)) {
    let (gap, w, h) = match (small, f.down) {
        (true, down) => (if down { 6.0 } else { 8.0 }, 14.0, 14.0),
        (_, true) => (if n > 0 { 5.0 } else { 7.0 }, 32.0, 30.0),
        _ => (if n > 0 { 6.0 } else { 10.0 }, 32.0, 30.0),
    };
    f.gap(gap);
    f.add(if f.down { h } else { w }, |ui, r| draw(ui, r.center(w, h)));
}
/// Without a call it is only seen while the islands are arranged. This is what one would look like.
fn example(f: &mut Flow, small: bool) {
    let c = f.c;
    f.icon(g::CALL, if small { 13.0 } else { 16.0 }, c.dim);
    if !small && !f.down {
        f.gap(8.0);
        f.text(tr("Call"), 13.0, 400, c.dim);
    }
    for (n, glyph) in [g::MIC, g::HEADPHONES].into_iter().enumerate() {
        place(f, small, n, |ui, r| {
            if !small {
                ui.plate(r, ROUND, c.card);
            }
            ui.sign(glyph, r, if small { 12.0 } else { 14.0 }, c.faint);
        });
    }
}

/// What a button is called: by its tip, and by the program if that says nothing.
fn named(app: &str, n: usize, b: &Button) -> String {
    if b.tip.is_empty() {
        format!("{app} {}", n + 1)
    } else {
        b.tip.clone()
    }
}
/// Where somebody is in a call, for those who cannot see it.
pub fn detail(st: &State) -> String {
    let all: Vec<String> = st.calls.all().iter().map(|c| st.app_name(&st.call_app(c))).collect();
    if all.is_empty() {
        String::new()
    } else {
        format!("{}: {}", tr("In a call"), all.join(", "))
    }
}

// The panel.

const W: f32 = 324.0;
const PAD: f32 = 16.0;
const HEAD: f32 = 44.0;
/// Room for a sign and two rows of a name, so that nothing moves when a button gets another one.
const TILE: f32 = 68.0;
const GAP: f32 = 8.0;
/// Between two calls.
const NEXT: f32 = 20.0;

/// How many tiles are next to each other. There can be seven, and their names want room.
fn across(n: usize) -> usize {
    match n {
        5 | 6 => 3,
        n => n.clamp(1, 4),
    }
}
fn height(call: &Call) -> f32 {
    HEAD + 12.0 + call.seats.div_ceil(across(call.seats)) as f32 * (TILE + GAP) - GAP
}
/// As many of them as there is room for, and how high that is.
fn fits(st: &State, ctx: Ctx) -> (usize, f32) {
    let (mut n, mut h) = (0, 2.0 * PAD);
    for c in st.calls.all() {
        let more = height(c) + if n > 0 { NEXT } else { 0.0 };
        if n > 0 && h + more > ctx.h - 90.0 {
            break;
        }
        (n, h) = (n + 1, h + more);
    }
    (n, h)
}
pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    (W, fits(st, ctx).1.max(80.0))
}
pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    for (i, call) in st.calls.all().iter().take(fits(st, ui.ctx).0).enumerate() {
        if i > 0 {
            let gap = a.cut_top(NEXT);
            ui.p.fill(rect(gap.x, gap.cy().floor(), gap.w, 1.0), 0.0, c.track);
        }
        one(ui, a.cut_top(height(call)), call);
    }
}
fn one(ui: &mut Ui, mut a: Rect, call: &Call) {
    let (st, c) = (ui.st, ui.c);
    let app = st.call_app(call);
    let name = st.app_name(&app);
    let mut head = a.cut_top(HEAD);
    // Put away next to the clock, a program has no window to bring back, but it knows itself what to do when it is started again.
    let act = if st.wins.iter().any(|w| w.hwnd == call.window) { Act::Window(call.window) } else { Act::App(app.clone()) };
    let s = ui.spot(rect(head.x - 6.0, head.y - 4.0, head.w + 12.0, HEAD + 8.0), &format!("{name}: {}", tr("Bring to the front")), 14.0, act);
    s.detail = tr("In a call").into();
    s.tip = Some(tr("Bring to the front").into());
    ui.picture(&IconRef::App(app), head.cut_left(40.0).center(40.0, 40.0));
    head.cut_left(12.0);
    ui.p.icon(g::WINDOW, head.cut_right(28.0), 14.0, c.dim);
    ui.text(&name, rect(head.x, head.y + 3.0, head.w, 20.0), 15.0, 600, c.text);
    ui.text(tr("In a call"), rect(head.x, head.y + 23.0, head.w, 17.0), 12.5, 400, c.dim);
    a.cut_top(12.0);
    let Some(row) = st.buttons.get(&call.window) else { return };
    let across = across(call.seats);
    let w = ((a.w - (across - 1) as f32 * GAP) / across as f32).floor();
    for (n, b) in row.shown().enumerate().take(call.seats) {
        let r = rect(a.x + (n % across) as f32 * (w + GAP), a.y + (n / across) as f32 * (TILE + GAP), w, TILE);
        if !b.bare && !b.still {
            ui.plate(r, 14.0, c.track);
        }
        let label = named(&name, n, b);
        thumb_sign(ui, call.window, n, b, rect(r.x, r.y + 9.0, r.w, 22.0), 20.0);
        let ink = if b.enabled { c.text } else { c.faint };
        // A long word is smaller rather than broken.
        let room = r.w - 8.0;
        let size = [12.0, 11.5, 11.0, 10.5].into_iter().find(|s| label.split(' ').all(|w| ui.p.measure(w, *s, 400) <= room)).unwrap_or(10.5);
        let high = ui.p.shared().rows(&label, size, 400, room).0.min(32.5).ceil();
        ui.p.verse(&label, rect(r.x + 4.0, (r.y + 48.0 - high / 2.0).round(), room, high), Ui::style(size, 400, ink, Align::Center), (0, ink));
        thumb_spot(ui, r, 14.0, &label, call.window, b);
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::ui::tests::{state, Easel};
    use crate::views;
    use smooth_core::calls::GRACE;
    use smooth_core::config::Edge;
    use smooth_core::place::{Anchor, Place};
    use smooth_core::stand::Rest;
    use smooth_platform::thumbs::Row;
    use smooth_platform::wins::Win;
    use std::time::Instant;

    const HERE: Ctx = Ctx { apps: 0, monitor: 1, w: 1920.0, h: 1080.0 };
    const PANEL: What = What::Widget(Island::Call);
    /// No process has this number, so whoever is asked about it knows nothing.
    const PID: u32 = 1;

    fn path(app: &str) -> String {
        format!(r"C:\Apps\{app}.exe")
    }
    pub fn buttons(tips: &[&str]) -> Vec<Button> {
        tips.iter().enumerate().map(|(n, t)| Button { id: n as u32 + 1, tip: t.to_string(), enabled: true, ..Default::default() }).collect()
    }
    /// A window of a program with such buttons, whether it has the microphone or not.
    pub fn call(st: &mut State, window: isize, app: &str, tips: &[&str], listens: bool) {
        st.wins.retain(|w| w.hwnd != window);
        st.wins.push(Win { hwnd: window, title: app.into(), aumid: String::new(), exe: path(app), pid: PID, minimized: false, monitor: 1 });
        st.owner.insert(window, app.into());
        st.names.insert(app.into(), app.into());
        let mut all = st.buttons.clone();
        all.insert(window, Row::new(window, PID, buttons(tips)));
        st.take_buttons(all, false);
        st.in_use.microphone.retain(|m| *m != path(app));
        st.in_use.microphone.extend(listens.then(|| path(app)));
        st.mind_calls(Instant::now());
    }
    fn drawn(st: &State, what: &What) -> Vec<Spot> {
        let easel = Easel::new();
        let size = views::size(st, &easel.shared(), HERE, what);
        easel.draw(st, HERE, size, |ui| views::draw(ui, what)).spots
    }
    fn presses(spots: &[Spot]) -> Vec<(isize, u32, &str)> {
        spots.iter().filter_map(|s| if let Act::Thumb(w, id) = s.act { Some((w, id, s.label.as_str())) } else { None }).collect()
    }
    fn there(st: &State) -> bool {
        st.islands_on(1).any(|i| i == Island::Call)
    }

    #[test]
    fn the_island_is_there_from_the_first_word_to_the_last() {
        let mut st = state();
        assert!(st.cfg.bar.has(Island::Call) && !there(&st), "new settings have it, but nobody is in a call");
        call(&mut st, 5, "Chat", &["Mute", "Deafen", "Leave"], true);
        assert!(there(&st));
        // Muted, the program has let go of the microphone.
        call(&mut st, 5, "Chat", &["Unmute", "Deafen", "Leave"], false);
        assert!(there(&st));
        // Its buttons go, and a moment later the island.
        call(&mut st, 5, "Chat", &[], false);
        let t = st.calls.next().unwrap();
        assert!(there(&st) && t <= Instant::now() + GRACE);
        assert!(st.mind_calls(t) && !there(&st) && st.calls.next().is_none());
        // By itself it is the same, and killed it goes at once.
        st.cfg.bar.places.insert(Island::Call, Place { anchor: Anchor::Left, x: 0.0, y: 0.0 });
        let apart = |st: &State| st.apart_on(1).any(|i| i == Island::Call);
        assert!(!apart(&st));
        call(&mut st, 5, "Chat", &["Mute"], true);
        assert!(apart(&st) && !there(&st));
        st.wins.clear();
        assert!(st.mind_calls(Instant::now()) && !apart(&st));
    }
    #[test]
    fn neither_a_player_nor_a_recorder_is_a_call() {
        let mut st = state();
        call(&mut st, 6, "Player", &["Back", "Play", "Next"], false);
        call(&mut st, 7, "Recorder", &[], true);
        assert!(!there(&st) && drawn(&st, &PANEL).is_empty());
        // What is hidden is not offered.
        let hidden = buttons(&["Mute"]).into_iter().map(|b| Button { hidden: true, ..b }).collect();
        st.take_buttons([(7, Row::new(7, PID, hidden))].into(), false);
        assert!(!st.mind_calls(Instant::now()) && !there(&st));
    }
    #[test]
    fn whoever_does_not_want_it_sees_nothing_of_it() {
        let mut st = state();
        st.cfg.bar.show(Island::Call, false);
        let islands = |st: &State| st.islands_on(1).chain(st.apart_on(1)).collect::<Vec<_>>();
        let was = islands(&st);
        call(&mut st, 5, "Chat", &["Mute", "Deafen"], true);
        assert_eq!(islands(&st), was);
        // Switched on in the middle of it, it is there.
        st.cfg.bar.show(Island::Call, true);
        assert!(there(&st));
    }
    #[test]
    fn the_first_buttons_are_on_the_island_and_all_of_them_in_the_panel() {
        let mut st = state();
        call(&mut st, 5, "Chat", &["Mute", "Deafen", "Leave", ""], true);
        let island = drawn(&st, &What::Island(Island::Call));
        assert!(matches!(&island[0].act, Act::Toggle(w) if *w == PANEL) && island[0].detail == "In a call: Chat", "{}", island[0].detail);
        assert_eq!(presses(&island), [(5, 1, "Mute"), (5, 2, "Deafen")]);
        assert!(island[1..].iter().all(|s| s.tip.is_some() && !s.idle && matches!(&s.alt, Act::Open(What::Menu(Menu::Island(Island::Call))))));
        let panel = drawn(&st, &PANEL);
        assert!(matches!(panel[0].act, Act::Window(5)) && panel[0].label == "Chat: Bring to the front");
        assert_eq!(presses(&panel), [(5, 1, "Mute"), (5, 2, "Deafen"), (5, 3, "Leave"), (5, 4, "Chat 4")]);
        // As something small it is one button, which opens the panel.
        for what in [What::Brief(Island::Call), What::Line(Island::Call)] {
            let spots = drawn(&st, &what);
            assert!(spots.len() == 1 && matches!(&spots[0].act, Act::Toggle(w) if *w == PANEL), "{what:?}");
        }
        // One that is put away has no window to bring forward.
        st.wins.clear();
        assert!(matches!(&drawn(&st, &PANEL)[0].act, Act::App(a) if a == "Chat"));
    }
    #[test]
    fn a_button_is_what_it_is_now_or_not_there() {
        let mut st = state();
        call(&mut st, 5, "Chat", &["Mute", "Deafen", "Leave"], true);
        let what = What::Island(Island::Call);
        let size = |st: &State| views::size(st, &Easel::new().shared(), HERE, &what);
        let whole = size(&st);
        // One moves up. It keeps its number, and nobody presses it for the one that was there.
        let mut left = buttons(&["Mute", "Deafen", "Leave"]);
        (left[0].hidden, left[1].enabled) = (true, false);
        st.take_buttons([(5, Row::new(5, PID, left))].into(), false);
        st.mind_calls(Instant::now());
        let spots = drawn(&st, &what);
        assert_eq!(presses(&spots), [(5, 2, "Deafen"), (5, 3, "Leave")]);
        assert_eq!(presses(&drawn(&st, &PANEL)), [(5, 2, "Deafen"), (5, 3, "Leave")]);
        assert!(spots[1].idle && spots[1].glow.is_none() && !spots[2].idle);
        assert_eq!((st.press_button(5, 1), st.press_button(5, 2)), (None, None));
        // Without any for a moment there is nothing to press, and the island stays as large as it is.
        st.take_buttons(Default::default(), false);
        st.mind_calls(Instant::now());
        assert!(there(&st) && presses(&drawn(&st, &what)).is_empty() && presses(&drawn(&st, &PANEL)).is_empty());
        assert_eq!(size(&st), whole);
        for what in [What::Island(Island::Call), What::Brief(Island::Call), PANEL] {
            assert!(views::topics(&what) & views::topic::CALLS != 0, "{what:?} is painted again when one of them changes");
        }
    }
    #[test]
    fn of_two_calls_the_last_one_is_on_the_island_and_both_in_the_panel() {
        let mut st = state();
        call(&mut st, 5, "Chat", &["Mute", "Leave"], true);
        let one = views::size(&st, &Easel::new().shared(), HERE, &PANEL).1;
        let was = views::key(&st, &What::Island(Island::Call), 1);
        call(&mut st, 6, "Meet", &["Mute", "Camera", "Leave"], true);
        assert_eq!(presses(&drawn(&st, &What::Island(Island::Call))), [(6, 1, "Mute"), (6, 2, "Camera")]);
        assert_ne!(views::change(&was, &views::key(&st, &What::Island(Island::Call), 1)), views::Change::InPlace, "one gives way to the other");
        let panel = drawn(&st, &PANEL);
        assert_eq!(presses(&panel).iter().map(|p| p.0).collect::<Vec<_>>(), [6, 6, 6, 5, 5]);
        let both = views::size(&st, &Easel::new().shared(), HERE, &PANEL).1;
        assert!(both > one * 1.8 && panel.iter().all(|s| s.r.bottom() <= both), "{one} {both}");
        assert_eq!(detail(&st), "In a call: Meet, Chat");
        // On a low screen it ends where the screen does.
        let low = Ctx { h: 300.0, ..HERE };
        assert_eq!(fits(&st, low).0, 1);
        call(&mut st, 6, "Meet", &["Mute", "Camera", "Leave"], false);
        st.wins.retain(|w| w.hwnd != 6);
        st.mind_calls(Instant::now());
        assert_eq!(presses(&drawn(&st, &What::Island(Island::Call))), [(5, 1, "Mute"), (5, 2, "Leave")]);
    }
    #[test]
    fn all_of_seven_buttons_fit_and_a_long_name_does_not_push_them_out() {
        let mut st = state();
        let long = "Chat for everybody in the house and the garden";
        for n in 1..=7 {
            call(&mut st, 5, long, &["Mute"; 7][..n], true);
            let (w, h) = size(&st, HERE);
            let spots = drawn(&st, &PANEL);
            let tiles: Vec<_> = spots.iter().filter(|s| matches!(s.act, Act::Thumb(..))).map(|s| s.r).collect();
            assert_eq!(tiles.len(), n);
            assert!(tiles.iter().all(|r| r.w >= 60.0 && r.x >= PAD && r.right() <= w - PAD && r.bottom() <= h - PAD), "{n}");
        }
        let whole = |st: &State| views::size(st, &Easel::new().shared(), HERE, &What::Island(Island::Call));
        assert!(whole(&st).0 < 270.0);
        // At the side of the screen they are below each other.
        st.cfg.bar.edge = Edge::Left;
        let (w, h) = whole(&st);
        assert!(w == 40.0 && h > 90.0);
        let spots = drawn(&st, &What::Island(Island::Call));
        assert!(spots[1].r.x == spots[2].r.x && spots[1].r.bottom() < spots[2].r.y && spots[0].tip.is_some(), "it has no name there");
    }
    #[test]
    fn a_short_bar_gives_up_everything_else_first() {
        let mut st = state();
        call(&mut st, 5, "Chat", &["Mute", "Deafen"], true);
        st.cfg.bar.order.extend([Island::Network, Island::Gpu]);
        st.cfg.bar.right = vec![Island::ShowDesktop];
        let easel = Easel::new();
        for (edge, w, h) in [(Edge::Left, 1280.0, 800.0), (Edge::Bottom, 1080.0, 800.0)] {
            st.cfg.bar.edge = edge;
            let left = crate::layout::no_room(&st, &easel.shared(), Ctx { w, h, ..HERE });
            assert!(!left.is_empty() && !left.contains(&Island::Call), "{edge:?} {left:?}");
        }
    }
    #[test]
    fn while_the_islands_are_arranged_it_is_there_without_a_call() {
        let mut st = state();
        st.arranging = Some(Arranging { monitor: 1, ..Default::default() });
        assert!(there(&st));
        for (rest, what) in [(Rest::Full, What::Island(Island::Call)), (Rest::Summary, What::Brief(Island::Call))] {
            st.cfg.bar.rest.insert(Island::Call, rest);
            let (w, _) = views::size(&st, &Easel::new().shared(), HERE, &what);
            assert!(w > 60.0 && presses(&drawn(&st, &what)).is_empty(), "nothing on it can be pressed");
        }
        st.arranging = None;
        assert!(!there(&st));
    }
}
