//! The player of the island of the music, with the words of the song if somebody has them. It lies, with the words beside it. Next to
//! an island that stands upright at the side of the screen it stands too, with the words below it. With an account at Spotify
//! there is a heart for the song, and what is up next can take the place of the words.
use super::bar::music_color;
use super::home;
use crate::lyrics::Words;
use crate::spotify::{advice, Ask, List};
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::{Align, TextStyle};
use smooth_core::color::Color;
use smooth_core::config::Island;
use smooth_core::date::countdown;
use smooth_core::i18n::tr;
use smooth_core::lyrics::{sung_at, Song};
use smooth_core::spotify::{Queue, Trouble};
use smooth_core::{rect, Rect};
use smooth_platform::media::{Cmd, Repeat, Track};

pub const ROUND: f32 = 36.0;
/// The player, as a block of its own.
const W: f32 = 340.0;
const PAD: f32 = 24.0;
/// What the soft ends of the panel need beside it.
const ENDS: f32 = 60.0;
const COVER: f32 = 64.0;
const SEEK: f32 = 30.0;
const KEYS: f32 = 36.0;
const HOUSE: f32 = 28.0;
/// The upright one: how wide it is inside, what is around that, and how small the cover may get on a low screen.
const TALL: f32 = 228.0;
const RIM: f32 = 20.0;
const SMALL: f32 = 96.0;
/// The names, and what is left between them and the cover.
const NAMES: f32 = 40.0;
const UNDER: f32 = 14.0;
/// How high the words are there, and with how little they are still worth it.
const BELOW: f32 = 210.0;
const FEW: f32 = 130.0;
/// The words: how wide they are, how narrow they may get before there is no place for them, and what is left between
/// them and what is beside them.
const WORDS: f32 = 320.0;
const LEAST: f32 = 200.0;
const GAP: f32 = 28.0;
/// What is under the pointer is lit this far around the words.
const AROUND: f32 = 8.0;
/// How far from the upper and lower end they fade.
pub const SOFT: f32 = 50.0;
/// Of a line that nobody has written anything for.
const REST: &str = "♪";
/// In a song with times, and where they are only there to be read. A line that is too long comes in the smaller size.
const SUNG: f32 = 19.0;
const READ: f32 = 15.0;
const ROWS: u32 = 3;
const WEIGHT: u16 = 700;
/// How much is seen of the lines that are not being sung. Less could not be read any more.
const QUIET: f32 = 0.4;

/// Streams have no end, so there is nothing to seek in.
fn has_end(st: &State) -> bool {
    st.track.as_ref().is_some_and(|t| t.duration > 0.0)
}
/// How wide the words beside the player are. The player comes first: where there is no room for both, it is alone.
fn room(beside: bool, screen: f32) -> Option<f32> {
    let left = screen - ENDS - W - 2.0 * PAD - GAP - AROUND - HOUSE;
    (beside && left >= LEAST).then(|| left.min(WORDS))
}
/// How everything is arranged.
struct Plan {
    size: (f32, f32),
    /// Of the upright one: how large the cover is.
    tall: Option<f32>,
    /// Where the words are.
    words: Option<Rect>,
}
fn plan(st: &State, ctx: Ctx) -> Plan {
    arrange(st, ctx, st.lyrics.beside || st.up_next().is_some())
}
/// `more`: something is to be beside the player, or below it.
fn arrange(st: &State, ctx: Ctx, more: bool) -> Plan {
    let seek = if has_end(st) { SEEK } else { 0.0 };
    if st.cfg.bar.beside(Island::Music) && st.cfg.bar.turns(Island::Music) {
        let rest = RIM + UNDER + NAMES + UNDER + seek + KEYS + 14.0;
        let high = ctx.h - 2.0 * crate::layout::strip(st);
        let cover = (high - rest).clamp(SMALL, TALL);
        let (w, h) = (TALL + 2.0 * RIM, rest + cover);
        // The player comes first here too.
        let left = (high - h).min(BELOW);
        let words = (more && left >= FEW).then(|| rect(RIM - AROUND, h, TALL + 2.0 * AROUND, left));
        return Plan { size: (w, words.map_or(h, |r| r.bottom())), tall: Some(cover), words };
    }
    let h = 20.0 + COVER + 14.0 + seek + KEYS + 14.0;
    let wide = room(more, ctx.w);
    let more = wide.map_or(0.0, |w| GAP + w + AROUND + HOUSE);
    let words = wide.map(|w| rect(PAD + W + GAP - AROUND, 0.0, w + 2.0 * AROUND, h));
    Plan { size: ((W + 2.0 * PAD + more).min(ctx.w - ENDS), h), tall: None, words }
}
pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    plan(st, ctx).size
}
/// Of the upright one without the words.
pub fn alone(st: &State, ctx: Ctx) -> (f32, f32) {
    let p = plan(st, ctx);
    (p.size.0, p.words.map_or(p.size.1, |r| r.y))
}
/// Another song is another page, and so is a wider panel, or the player would slide sideways as it grows. Words that
/// arrive at a place that is there for them only fade in.
pub fn key(st: &State) -> (String, String) {
    let queue = st.up_next();
    let beside = st.lyrics.beside || queue.is_some();
    let upright = st.cfg.bar.edge_of(Island::Music).upright();
    let shell = format!("music{beside}{upright}{}", st.track.as_ref().map_or("", |t| t.title.as_str()));
    let content = match queue {
        Some(List::Coming) => "coming",
        Some(List::Here(_)) => "queue",
        Some(List::Failed(_)) => "failed",
        None if beside && matches!(st.words(), Words::Here(_)) => "words",
        None => "",
    };
    (shell, content.into())
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = &st.track else { return };
    let (a, plan) = (ui.p.area(), plan(st, ui.ctx));
    if let Some((place, list)) = plan.words.zip(st.up_next()) {
        queue(ui, &list, place);
    } else if let Some(place) = plan.words {
        match st.words() {
            Words::Here(song) => {
                ui.out.body = Some((place, lay(ui.p.shared(), &song, place.w, place.h).1));
                ui.out.follow = (!song.lines.is_empty()).then(|| middle(ui, &song, place));
            }
            // Its place stays, or the panel would get smaller and larger again with every song.
            _ => ui.text(REST, place.inset(AROUND, 0.0), SUNG, WEIGHT, c.faint),
        }
    }
    if let Some(cover) = plan.tall {
        return upright(ui, t, rect(RIM, RIM, TALL, a.h - RIM), cover);
    }
    let w = if plan.words.is_some() { W } else { a.w - 2.0 * PAD };
    // The house needs its corner of whatever is on the right.
    player(ui, t, rect(PAD, 20.0, w, a.h - 34.0), if plan.words.is_some() { 0.0 } else { HOUSE + 8.0 });
    house(ui, rect(a.w - PAD - HOUSE, 20.0, HOUSE, HOUSE));
}
fn house(ui: &mut Ui, r: Rect) {
    let c = ui.c;
    ui.plate(r, HOUSE / 2.0, c.track);
    ui.p.icon(g::HOME, r, 13.0, c.text);
    ui.spot(r, tr("Home"), HOUSE / 2.0, Act::Open(What::Home));
}

/// All of it one below the other.
fn upright(ui: &mut Ui, t: &Track, mut a: Rect, cover: f32) {
    let top = a.cut_top(cover);
    let picture = top.center(cover, cover);
    art(ui, t, picture, ROUND - RIM);
    // Below there is no room for them.
    let corner = |x: f32| rect(x, picture.bottom() - HOUSE - 8.0, HOUSE, HOUSE);
    heart(ui, corner(picture.x + 8.0), true);
    list(ui, corner(picture.right() - HOUSE - 8.0), true);
    a.cut_top(UNDER);
    let mut row = a.cut_top(NAMES);
    house(ui, row.cut_right(HOUSE).center(HOUSE, HOUSE));
    row.cut_right(8.0);
    let mut free = rect(row.x, row.cy() - 14.0, row.w, 28.0);
    home::another(ui, t, &mut free, false);
    home::names(ui, t, rect(row.x, row.y, free.w, row.h));
    a.cut_top(UNDER);
    below(ui, t, a);
}
fn art(ui: &mut Ui, t: &Track, r: Rect, round: f32) {
    home::cover(ui, t, r, round);
    if ui.st.cover.is_some() {
        // A dark cover would melt into the black, as in the closed island.
        let c = ui.c.track;
        ui.p.stroke(r, round, 1.0, c);
    }
}
/// `corner`: what is taken of the upper right one.
fn player(ui: &mut Ui, t: &Track, r: Rect, corner: f32) {
    let mut a = r;
    let mut top = a.cut_top(COVER);
    art(ui, t, top.cut_left(COVER), 14.0);
    top.cut_left(14.0);
    // Below the house. The glyph, not the button around it, ends where the time and the last key do.
    home::another(ui, t, &mut rect(top.x, top.bottom() - 28.0, top.w + 8.0, 28.0), false);
    home::names(ui, t, rect(top.x, top.cy() - 19.0, top.w - corner, 40.0));
    a.cut_top(14.0);
    let row = below(ui, t, a);
    // Halfway between the other keys, where nothing has to make way for them.
    let between = |n: f32| rect(row.x + 8.0 + (row.w - 16.0) * n / 4.0 - KEYS / 2.0, row.y, KEYS, KEYS);
    heart(ui, between(0.5), false);
    list(ui, between(3.5), false);
}
/// Where in the song it is, and the keys. Returns the row of these.
fn below(ui: &mut Ui, t: &Track, mut a: Rect) -> Rect {
    let c = ui.c;
    if t.duration > 0.0 {
        let mut row = a.cut_top(SEEK);
        row.h = 14.0;
        // An hour has more digits.
        let w = if t.duration < 3600.0 { 36.0 } else { 50.0 };
        let (left, right) = (row.cut_left(w), row.cut_right(w));
        ui.text(&countdown(t.now() as i64), left, 11.5, 400, c.dim);
        ui.right(&countdown(t.duration as i64), right, 11.5, 400, c.dim);
        home::seek(ui, t, row);
    }
    let row = a.cut_top(KEYS);
    keys(ui, t, row);
    row
}

/// Where a line stands on the scrolled part, and how large its letters are.
struct Row {
    r: Rect,
    size: f32,
}
/// The place of every line, and how high all of it is. `view` is as much of that as can be seen: with half of it above
/// and below, every line of a song with times can be in the middle.
fn lay(sh: &Shared, song: &Song, w: f32, view: f32) -> (Vec<Row>, f32) {
    let timed = !song.lines.is_empty();
    let (edge, gap) = if timed { (view / 2.0, 9.0) } else { (22.0, 3.0) };
    let mut y = edge;
    let mut line = |s: &str| {
        let s = if s.is_empty() && timed { REST } else { s };
        let mut size = if timed { SUNG } else { READ };
        let mut m = sh.rows(s, size, WEIGHT, w - 2.0 * AROUND);
        if m.1 > ROWS && size > READ {
            size = READ;
            m = sh.rows(s, size, WEIGHT, w - 2.0 * AROUND);
        }
        // What is still longer ends with an ellipsis.
        let h = (m.0 / m.1.max(1) as f32 * m.1.min(ROWS) as f32).ceil();
        let r = rect(AROUND, y, w - 2.0 * AROUND, if s.is_empty() { h / 2.0 } else { h });
        y = r.bottom() + gap;
        Row { r, size }
    };
    let rows: Vec<Row> = if timed { song.lines.iter().map(|l| line(&l.text)).collect() } else { song.plain.iter().map(|l| line(l)).collect() };
    (rows, y - gap + edge)
}
/// How far to scroll so that what is being sung is in the middle. Before the first line, that one comes from below.
fn middle(ui: &Ui, song: &Song, place: Rect) -> f32 {
    let now = ui.st.track.as_ref().and_then(|t| sung_at(&song.lines, t.now()));
    now.map_or(0.0, |s| lay(ui.p.shared(), song, place.w, place.h).0[s.line].r.cy() - place.h / 2.0)
}

/// One song that is up next.
const NEXT: f32 = 44.0;
/// How far the first one is from the end of its place, and what stands above them.
const ABOVE: f32 = 14.0;
const HEADING: f32 = 26.0;

/// What is up next, or why there is nothing to be seen of it.
fn queue(ui: &mut Ui, list: &List, place: Rect) {
    match list {
        List::Coming => ui.center("…", place, SUNG, WEIGHT, ui.c.faint),
        List::Here(q) if q.next.is_empty() => ui.empty(place, g::QUEUE, tr("Nothing is up next"), tr("Add songs to the queue in Spotify")),
        List::Here(q) => ui.out.body = Some((place, high(q))),
        List::Failed(t) => {
            // Without anything that plays there is nothing up next either.
            let title = if matches!(t, Trouble::NotFound) { tr("Nothing is up next") } else { tr("The queue did not come") };
            let (text, w) = (advice(*t), (place.w - 2.0 * AROUND).min(260.0));
            let h = ui.p.shared().measure(&text, 12.0, 400, Some(w)).1;
            let mut a = place.center(w, 58.0 + h);
            ui.p.icon(g::QUEUE, a.cut_top(26.0), 22.0, ui.c.faint);
            a.cut_top(6.0);
            ui.center(title, a.cut_top(22.0), 13.0, 600, ui.c.dim);
            a.cut_top(2.0);
            ui.p.text(&text, a, TextStyle { size: 12.0, weight: 400, align: Align::Center, color: ui.c.dim, wrap: true });
        }
    }
}
fn high(q: &Queue) -> f32 {
    ABOVE + HEADING + q.next.len() as f32 * NEXT + ABOVE
}
fn songs(ui: &mut Ui, q: &Queue) {
    let c = ui.c;
    let mut a = ui.p.area().inset(AROUND, 0.0);
    a.cut_top(ABOVE);
    ui.text(tr("Up next"), a.cut_top(HEADING), 13.0, 600, c.dim);
    for s in &q.next {
        let r = a.cut_top(NEXT);
        let (artists, long) = (s.artists.join(", "), countdown(s.seconds as i64));
        let mut row = r;
        // An hour has more digits.
        ui.right(&long, row.cut_right(if s.seconds < 3600 { 38.0 } else { 52.0 }), 11.5, 400, c.dim);
        row.cut_right(8.0);
        ui.text(&s.title, rect(row.x, row.y + 3.0, row.w, 20.0), 13.5, 600, c.text);
        ui.text(&artists, rect(row.x, row.y + 21.0, row.w, 18.0), 12.0, 400, c.dim);
        let label = [s.title.as_str(), &artists, &long].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ");
        let s = ui.spot(r, &label, 0.0, Act::None);
        (s.role, s.glow) = (Role::Text, None);
    }
}

/// The words of the song, or what is up next.
pub fn body(ui: &mut Ui) {
    if let Some(List::Here(q)) = ui.st.up_next() {
        return songs(ui, &q);
    }
    let (st, c) = (ui.st, ui.c);
    let (Some(t), Words::Here(song)) = (&st.track, st.words()) else { return };
    let Some(place) = plan(st, ui.ctx).words else { return };
    let (rows, _) = lay(ui.p.shared(), &song, ui.p.area().w, place.h);
    let style = |size, color| TextStyle { size, weight: WEIGHT, align: Align::Left, color, wrap: true };
    if song.lines.is_empty() {
        for (text, row) in song.plain.iter().zip(&rows) {
            ui.p.verse(text, row.r, style(row.size, c.dim), (0, c.text));
        }
        // One text for those who hear it, not hundreds of places.
        let all = rect(0.0, 0.0, ui.p.area().w, ui.p.area().h);
        let s = ui.spot(all, &song.plain.join("\n"), 0.0, Act::None);
        (s.role, s.glow) = (Role::Text, None);
        return;
    }
    let now = sung_at(&song.lines, t.now());
    for (n, (line, row)) in song.lines.iter().zip(&rows).enumerate() {
        let sung = now.as_ref().filter(|s| s.line == n);
        // As far as somebody has sung it, or all of it if nobody knows.
        let lit = sung.map_or(0, |s| s.word.as_ref().map_or(usize::MAX, |w| w.text.end));
        let ink = if sung.is_some() { c.text.alpha(0.5) } else { c.text.alpha(QUIET) };
        ui.p.verse(if line.text.is_empty() { REST } else { &line.text }, row.r, style(row.size, ink), (lit, c.text));
        if line.text.is_empty() {
            continue;
        }
        let r = row.r.inset(-AROUND, -3.0);
        if t.can_seek {
            ui.spot(r, &line.text, 10.0, Act::Media(Cmd::Seek(line.at))).role = Role::Line(sung.is_some());
        } else if sung.is_some() {
            let s = ui.spot(r, &line.text, 0.0, Act::None);
            (s.role, s.glow) = (Role::Text, None);
        }
    }
}

/// All keys spread evenly, the outer glyphs in line with what is above them. Each has its place, whether the others are
/// there or not. Shuffle and repeat are quieter, and only there where the player lets them be changed.
fn keys(ui: &mut Ui, t: &Track, row: Rect) {
    let c = ui.c;
    let lit = music_color(ui.st, &c).mix(c.text, 0.3);
    let repeat = |r| match r {
        Repeat::Off => (g::REPEAT, tr("Repeat"), Cmd::Repeat, Some(false)),
        Repeat::All => (g::REPEAT, tr("Repeat"), Cmd::Repeat, Some(true)),
        Repeat::One => (g::REPEAT_ONE, tr("Repeat one song"), Cmd::Repeat, Some(true)),
    };
    let all = [
        t.shuffle.filter(|_| t.can_shuffle).map(|on| (g::SHUFFLE, tr("Shuffle"), Cmd::Shuffle, Some(on))),
        t.can_prev.then(|| (g::PREV, tr("Previous"), Cmd::Prev, None)),
        Some(if t.playing { (g::PAUSE, tr("Pause"), Cmd::Toggle, None) } else { (g::PLAY, tr("Play"), Cmd::Toggle, None) }),
        t.can_next.then(|| (g::NEXT, tr("Next"), Cmd::Next, None)),
        t.repeat.filter(|_| t.can_repeat).map(repeat),
    ];
    for (n, key) in all.into_iter().enumerate() {
        let Some((glyph, label, cmd, mode)) = key else { continue };
        let x = row.x + 8.0 + (row.w - 16.0) * n as f32 / 4.0;
        let r = rect(x - KEYS / 2.0, row.y, KEYS, KEYS);
        let (size, ink) = match mode {
            Some(on) => (16.0, if on { lit } else { c.faint }),
            None if n == 2 => (26.0, c.text),
            None => (20.0, c.text),
        };
        ui.p.icon(glyph, r, size, ink);
        if mode == Some(true) {
            ui.p.circle(r.cx(), r.bottom() - 3.0, 1.75, lit);
        }
        let s = ui.spot(r, label, KEYS / 2.0, Act::Media(cmd));
        s.role = mode.map_or(Role::Button, Role::Toggle);
    }
}

/// Whether the song is liked, once somebody knows. `over`: it stands on the cover.
fn heart(ui: &mut Ui, r: Rect, over: bool) {
    let (Some(on), Some(id)) = (ui.st.liked(), ui.st.on_spotify()) else { return };
    toggle(ui, r, if on { g::HEART_FULL } else { g::HEART }, tr("Like"), on, over, Act::Spotify(Ask::Like(id)));
}
/// Leads to what is up next, and back, where there is room to show it.
fn list(ui: &mut Ui, r: Rect, over: bool) {
    let st = ui.st;
    if st.on_spotify().is_some() && arrange(st, ui.ctx, true).words.is_some() {
        let on = st.up_next().is_some();
        if on && !over {
            ui.p.circle(r.cx(), r.bottom() - 3.0, 1.75, music_color(st, &ui.c).mix(ui.c.text, 0.3));
        }
        toggle(ui, r, g::QUEUE, tr("Up next"), on, over, Act::Spotify(Ask::Queue));
    }
}
fn toggle(ui: &mut Ui, r: Rect, glyph: char, label: &str, on: bool, over: bool, act: Act) {
    let c = ui.c;
    // A cover can have any colour, in both themes, so there they are on something dark.
    let text = match (over, c.edge) {
        (true, Some(_)) => {
            ui.plate(r, r.h / 2.0, c.track);
            c.text
        }
        (true, None) => {
            ui.p.fill(r, r.h / 2.0, Color::BLACK.alpha(0.6));
            Color::WHITE
        }
        (false, _) => c.text,
    };
    let (lit, off) = (music_color(ui.st, &c).mix(text, 0.3), if over { text } else { c.faint });
    ui.p.icon(glyph, r, if over { 14.0 } else { 16.0 }, if on { lit } else { off });
    let s = ui.spot(r, label, r.h / 2.0, act);
    s.role = Role::Toggle(on);
    s.tip = Some(label.into());
}

#[cfg(test)]
mod tests {
    use super::super::{change, key as page, Change};
    use super::*;
    use crate::state::tests::song;
    use smooth_core::config::Config;
    use std::time::Instant;

    fn playing(lyrics: bool) -> State {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Config::default(), look);
        st.cfg.bar.lyrics = lyrics;
        st.track = Some(Track { artist: "Band".into(), duration: 200.0, ..song(true) });
        st
    }
    fn on(w: f32) -> Ctx {
        Ctx { apps: 10, monitor: 1, w, h: 1080.0 }
    }

    #[test]
    fn the_player_comes_first() {
        assert_eq!(room(false, 1920.0), None);
        assert_eq!(room(true, 1920.0), Some(WORDS));
        // On a small screen the words get narrower, and then they go.
        assert_eq!(room(true, 760.0), Some(248.0));
        assert_eq!((room(true, 712.0), room(true, 711.0)), (Some(LEAST), None));
        for w in [640.0, 760.0, 800.0, 1920.0] {
            let mut st = playing(true);
            let alone = size(&st, on(w));
            st.lyrics.beside = true;
            let both = size(&st, on(w));
            assert!(both.0 <= w - ENDS && both.0 >= alone.0 && both.1 == alone.1, "{w}");
        }
    }
    #[test]
    fn beside_an_upright_island_it_stands_and_fits() {
        use smooth_core::config::Edge;
        use smooth_core::place::{Anchor, Place};
        let (mut with, mut small) = (0, 0);
        for (anchor, edge) in [Anchor::Left, Anchor::Right].into_iter().flat_map(|a| [Edge::Bottom, Edge::Top].map(|e| (a, e))) {
            for h in (480..=1440).step_by(20) {
                let ctx = Ctx { h: h as f32, ..on(1280.0) };
                let mut st = playing(true);
                let lying = (size(&st, ctx), page(&st, &What::Music, 0));
                (st.cfg.bar.edge, st.cfg.bar.places) = (edge, [(Island::Music, Place { anchor, x: 0.0, y: 0.0 })].into());
                let alone = plan(&st, ctx);
                assert!(alone.words.is_none() && alone.size.1 > alone.size.0 && change(&lying.1, &page(&st, &What::Music, 0)) == Change::Page);
                st.lyrics.beside = true;
                let both = plan(&st, ctx);
                // The words take nothing from the player: they are below all of it.
                assert_eq!((both.tall, both.size.0), (alone.tall, alone.size.0));
                assert!(both.size.1 <= ctx.h - 2.0 * crate::layout::strip(&st), "{h}");
                match both.words {
                    Some(r) => assert!(r.y == alone.size.1 && r.bottom() == both.size.1 && r.h >= FEW && r.right() < both.size.0),
                    None => assert_eq!(both.size, alone.size),
                }
                with += both.words.is_some() as i32;
                small += (both.tall < Some(TALL)) as i32;
                // One that is told to lie there has the lying one.
                st.lyrics.beside = false;
                st.cfg.bar.set_turns(Island::Music, false);
                assert_eq!(size(&st, ctx), lying.0);
            }
        }
        assert!(with > 0 && small > 0);
    }
    #[test]
    fn nobody_is_asked_unless_switched_on() {
        let st = playing(false);
        assert!(st.song().is_none() && matches!(st.words(), Words::None));
        let mut st = playing(true);
        assert!(st.song().is_some() && matches!(st.words(), Words::Coming));
        st.cfg.bar.music_top = false;
        assert!(st.song().is_none(), "there is no player for them");
    }
    #[test]
    fn a_heart_and_a_queue_move_nothing() {
        use crate::ui::tests::Easel;
        use smooth_core::spotify::Song;
        let (easel, mut st) = (Easel::new(), playing(false));
        st.track.as_mut().unwrap().app = "Spotify.exe".into();
        // Where everything is, but for what belongs to the account.
        let look = |st: &State, w: f32| {
            let out = easel.draw(st, on(w), size(st, on(w)), draw);
            let (own, rest): (Vec<_>, Vec<_>) = out.spots.iter().partition(|s| matches!(s.act, Act::Spotify(_)));
            let own: Vec<(String, bool)> = own.iter().map(|s| (s.label.clone(), s.role == Role::Toggle(true))).collect();
            (own, rest.iter().map(|s| (s.label.clone(), s.r)).collect::<Vec<_>>())
        };
        let before = look(&st, 1920.0);
        assert!(before.0.is_empty(), "without an account nothing is there");
        let own = |l: &str, on| (l.to_string(), on);
        for (liked, there) in [(None, vec![own("Up next", false)]), (Some(false), vec![own("Like", false), own("Up next", false)]), (Some(true), vec![own("Like", true), own("Up next", false)])] {
            st.made_up_spotify(liked, None);
            assert!(look(&st, 1920.0) == (there, before.1.clone()), "{liked:?}");
        }
        // Where there is no room for a list nothing leads to it.
        assert_eq!(look(&st, 700.0).0, [own("Like", true)]);
        // Another player says nothing about Spotify.
        let page = |st: &State| page(st, &What::Music, 0);
        let alone = (page(&st), size(&st, on(1920.0)));
        st.track.as_mut().unwrap().app = "MSEdge".into();
        assert!(look(&st, 1920.0) == before);
        st.track.as_mut().unwrap().app = "Spotify.exe".into();
        // The queue is there without the words being switched on, and coming it has the size it will have.
        let one = Song { id: None, title: "Next".into(), artists: vec!["Band".into()], album: String::new(), seconds: 61, cover: None };
        let mut was: Option<(super::super::Key, (f32, f32))> = None;
        for list in [List::Coming, List::Here(Default::default()), List::Here(std::rc::Rc::new(Queue { now: None, next: vec![one; 50] })), List::Failed(Trouble::Offline)] {
            st.made_up_spotify(Some(true), Some(list));
            assert!(look(&st, 1920.0).0.contains(&own("Up next", true)));
            let now = (page(&st), size(&st, on(1920.0)));
            assert!(now.1 .0 > alone.1 .0 && now.1 .1 == alone.1 .1 && change(&alone.0, &now.0) == Change::Page);
            if let Some(was) = was {
                assert_eq!((was.1, matches!(change(&was.0, &now.0), Change::Content | Change::InPlace)), (now.1, true));
            }
            was = Some(now);
        }
    }
    #[test]
    fn words_come_without_moving_the_player() {
        let mut st = playing(true);
        let look = |st: &State| page(st, &What::Music, 0);
        let (alone, id) = (look(&st), st.song().unwrap());
        // It opened before the answer was here, so it gets wider: another page, or the player would slide.
        st.lyrics.asked(id.clone());
        assert_eq!(change(&alone, &look(&st)), Change::InPlace);
        st.lyrics.beside = true;
        let waiting = look(&st);
        assert_eq!(change(&alone, &waiting), Change::Page);
        // Its place was there already: only the words come.
        st.lyrics.answered(id, Ok(vec![Song { duration: 200.0, lines: vec![], plain: vec!["one".into()], instrumental: false }]), Instant::now());
        assert_eq!(change(&waiting, &look(&st)), Change::Content);
        assert_eq!(change(&look(&st), &look(&st)), Change::InPlace);
    }
}
