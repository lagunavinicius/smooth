//! The island of the music at the top of the screen: the line that is left of it over a window, and its player.
use super::bar::music_color;
use super::home;
use crate::state::*;
use crate::ui::*;
use smooth_core::date::countdown;
use smooth_core::i18n::tr;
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

/// Streams have no end, so there is nothing to seek in.
fn has_end(st: &State) -> bool {
    st.track.as_ref().is_some_and(|t| t.duration > 0.0)
}
pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let seek = if has_end(st) { SEEK } else { 0.0 };
    ((W + 2.0 * PAD).min(ctx.w - ENDS), 20.0 + COVER + 14.0 + seek + KEYS + 14.0)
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
    player(ui, t, rect(PAD, 20.0, a.w - 2.0 * PAD, a.h - 34.0));
    let house = rect(a.w - PAD - HOUSE, 20.0, HOUSE, HOUSE);
    ui.p.fill(house, HOUSE / 2.0, c.track);
    ui.p.icon(g::HOME, house, 13.0, c.text);
    ui.spot(house, tr("Home"), HOUSE / 2.0, Act::Open(What::Home));
}

fn player(ui: &mut Ui, t: &Track, r: Rect) {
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
    home::names(ui, t, rect(top.x, top.cy() - 19.0, top.w - HOUSE - 8.0, 40.0));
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
