//! The island of the music at the top of the screen: the line that is left of it over a window, and its player, with the
//! words of the song beside it if somebody has them.
use super::bar::music_color;
use super::home;
use crate::lyrics::Words;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::{Align, TextStyle};
use smooth_core::date::countdown;
use smooth_core::i18n::tr;
use smooth_core::lyrics::{sung_at, Song};
use smooth_core::{rect, Rect};
use smooth_platform::media::{Cmd, Repeat, Track};

/// Without the soft ends, which make it 74 wide.
pub const LINE: (f32, f32) = (57.0, 4.0);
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
pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let seek = if has_end(st) { SEEK } else { 0.0 };
    let more = room(st.lyrics.beside, ctx.w).map_or(0.0, |w| GAP + w + AROUND + HOUSE);
    ((W + 2.0 * PAD + more).min(ctx.w - ENDS), 20.0 + COVER + 14.0 + seek + KEYS + 14.0)
}
/// Another song is another page, and so is a wider panel, or the player would slide sideways as it grows. Words that
/// arrive at a place that is there for them only fade in.
pub fn key(st: &State) -> (String, String) {
    let beside = st.lyrics.beside;
    let shell = format!("music{beside}{}", st.track.as_ref().map_or("", |t| t.title.as_str()));
    (shell, (beside && matches!(st.words(), Words::Here(_))).to_string())
}

/// The glass is all there is to see.
pub fn line(ui: &mut Ui) {
    if let Some(song) = super::bar::song(ui.st) {
        let s = ui.spot(ui.p.area(), &song, 0.0, Act::Toggle(What::Music));
        s.alt = Act::Open(What::Menu(Menu::Bar));
        s.glow = None;
    }
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = &st.track else { return };
    let a = ui.p.area();
    let mut left = rect(PAD, 20.0, a.w - 2.0 * PAD, a.h - 34.0);
    let beside = room(st.lyrics.beside, ui.ctx.w);
    if let Some(w) = beside {
        left.w = W;
        let place = rect(left.right() + GAP - AROUND, 0.0, w + 2.0 * AROUND, a.h);
        match st.words() {
            Words::Here(song) => {
                ui.out.body = Some((place, lay(ui.p.shared(), &song, place.w, place.h).1));
                ui.out.follow = (!song.lines.is_empty()).then(|| heart(ui, &song, place));
            }
            // Its place stays, or the panel would get narrower and wider again with every song.
            _ => ui.text(REST, place.inset(AROUND, 0.0), SUNG, WEIGHT, c.faint),
        }
    }
    // The house needs its corner of whatever is on the right.
    player(ui, t, left, if beside.is_some() { 0.0 } else { HOUSE + 8.0 });
    let house = rect(a.w - PAD - HOUSE, 20.0, HOUSE, HOUSE);
    ui.p.fill(house, HOUSE / 2.0, c.track);
    ui.p.icon(g::HOME, house, 13.0, c.text);
    ui.spot(house, tr("Home"), HOUSE / 2.0, Act::Open(What::Home));
}

/// `corner`: what is taken of the upper right one.
fn player(ui: &mut Ui, t: &Track, r: Rect, corner: f32) {
    let c = ui.c;
    let mut a = r;
    let mut top = a.cut_top(COVER);
    let cover = top.cut_left(COVER);
    home::cover(ui, t, cover, 14.0);
    if ui.st.cover.is_some() {
        // A dark cover would melt into the black, as in the closed island.
        ui.p.stroke(cover, 14.0, 1.0, c.track);
    }
    top.cut_left(14.0);
    // Below the house. The glyph, not the button around it, ends where the time and the last key do.
    home::another(ui, t, &mut rect(top.x, top.bottom() - 28.0, top.w + 8.0, 28.0));
    home::names(ui, t, rect(top.x, top.cy() - 19.0, top.w - corner, 40.0));
    a.cut_top(14.0);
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
    keys(ui, t, a.cut_top(KEYS));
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
fn heart(ui: &Ui, song: &Song, place: Rect) -> f32 {
    let now = ui.st.track.as_ref().and_then(|t| sung_at(&song.lines, t.now()));
    now.map_or(0.0, |s| lay(ui.p.shared(), song, place.w, place.h).0[s.line].r.cy() - place.h / 2.0)
}

/// The words of the song.
pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let (Some(t), Words::Here(song)) = (&st.track, st.words()) else { return };
    let view = size(st, ui.ctx).1;
    let (rows, _) = lay(ui.p.shared(), &song, ui.p.area().w, view);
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
    fn nobody_is_asked_unless_switched_on() {
        let st = playing(false);
        assert!(st.song().is_none() && matches!(st.words(), Words::None));
        let mut st = playing(true);
        assert!(st.song().is_some() && matches!(st.words(), Words::Coming));
        st.cfg.bar.music_top = false;
        assert!(st.song().is_none(), "there is no player for them");
    }
    #[test]
    fn words_come_without_moving_the_player() {
        let mut st = playing(true);
        let look = |st: &State| page(st, &What::Music);
        let (alone, id) = (look(&st), st.song().unwrap());
        // It opened before the answer was here, so it gets wider: another page, or the player would slide.
        st.lyrics.asked(id.clone());
        assert_eq!(change(&alone, &look(&st)), Change::InPlace);
        st.lyrics.beside = true;
        let waiting = look(&st);
        assert_eq!(change(&alone, &waiting), Change::Page);
        // Its place was there already: only the words come.
        st.lyrics.answered(id, Ok(Some(Song { duration: 200.0, lines: vec![], plain: vec!["one".into()], instrumental: false })), Instant::now());
        assert_eq!(change(&waiting, &look(&st)), Change::Content);
        assert_eq!(change(&look(&st), &look(&st)), Change::InPlace);
    }
}
