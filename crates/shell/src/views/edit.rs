//! Arranging the islands on the whole screen: the panel in the middle, the names around the islands, and what lies below them.
use super::{island, settings};
use crate::layout;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::{Align, Painter};
use smooth_core::arrange::Mode;
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Edge, Island};
use smooth_core::i18n::tr;
use smooth_core::stand::Rest;
use smooth_core::{place, rect, tags, Rect};

/// How dark the screen gets, so that the islands stand out from it.
const DIM: f32 = 0.45;
/// How far the frame of an island is from it. Neighbours have theirs side by side.
const FRAME: f32 = 3.0;
/// How thick it is, and that of the one on the pointer.
pub const LINE: f32 = 1.5;
pub const THICK: f32 = 2.5;
/// How far the light around that one reaches.
pub const LIGHT: f32 = 9.0;

/// The accent as it can be seen on a darkened screen, in either theme. `black`: the colours for what is dark.
pub fn ink(black: &Palette) -> Color {
    if black.edge.is_some() {
        black.accent
    } else {
        black.accent.mix(Color::WHITE, 0.2)
    }
}
/// The line around an island, or something `off` further out. What is a part of the edge of the screen has none there.
pub fn frame(st: &State, ctx: Ctx, p: &Piece, off: f32) -> (Rect, f32) {
    let what = What::Island(p.i);
    let round = super::radius(st, &what, (p.r.w, p.r.h));
    let mut r = p.r.inset(-FRAME - off, -FRAME - off);
    if st.cfg.bar.merges(p.i) && layout::lift(st, ctx, p.i, p.r) == 0.0 {
        const BEYOND: f32 = 40.0;
        r = match layout::home(&st.cfg.bar, p.i) {
            Edge::Top => rect(r.x, r.y - BEYOND, r.w, r.h + BEYOND),
            Edge::Bottom => rect(r.x, r.y, r.w, r.h + BEYOND),
            Edge::Left => rect(r.x - BEYOND, r.y, r.w + BEYOND, r.h),
            Edge::Right => rect(r.x, r.y, r.w + BEYOND, r.h),
        };
    }
    (r, round + FRAME + off)
}

fn arranging(st: &State) -> Option<&Arranging> {
    st.arranging.as_ref()
}
fn taken(st: &State) -> Option<Taken> {
    arranging(st)?.taken
}

// ---- below the islands

/// The screen behind them: darker, with lines to find the middle by and the places of the rows.
pub fn ground(p: &Painter, st: &State, ctx: Ctx) {
    p.fill(rect(0.0, 0.0, ctx.w, ctx.h), 0.0, Color::BLACK.alpha(DIM));
    grid(p, st, ctx);
    let c = &st.black;
    let plain = st.black.edge;
    let there = |r: Rect| -> bool {
        let near = |o: Rect| r.x < o.right() + 4.0 && o.x < r.right() + 4.0 && r.y < o.bottom() && o.y < r.bottom();
        arranging(st).is_some_and(|a| a.pieces.borrow().iter().any(|x| near(x.r))) || names(st, p.shared(), ctx).iter().any(|t| near(t.rect))
    };
    for (r, at, name) in rows(st, ctx) {
        p.fill(r, 18.0, Color::WHITE.alpha(0.07));
        dashes(p, r, 18.0, plain.unwrap_or(Color::WHITE.alpha(0.26)));
        // Beside the islands that are there, if they leave room.
        let long = p.measure(name, 12.5, 600).ceil() + 1.0;
        let (at, align) = match at {
            Side::Start(a) => (rect(a.x, a.y, long, a.h), Align::Left),
            Side::End(a) => (rect(a.right() - long, a.y, long, a.h), Align::Right),
        };
        if !there(at) {
            p.text(name, at, Ui::style(12.5, 600, c.text.alpha(if plain.is_some() { 1.0 } else { 0.6 }), align));
        }
    }
    if let Some(home) = taken(st).and_then(|t| t.home) {
        dashes(p, home, 23.0, plain.unwrap_or(Color::WHITE.alpha(0.4)));
    }
}
/// All that the picture of it depends on. It is as large as the screen, and need not be painted for every step of the pointer.
pub fn ground_key(st: &State, sh: &Shared, ctx: Ctx) -> String {
    // Which islands and names lie on the name of a row, and nothing about where exactly.
    let on = |r: Rect| rows(st, ctx).iter().any(|x| matches!(&x.1, Side::Start(a) | Side::End(a) if a.x < r.right() + 4.0 && r.x < a.right() + 4.0 && a.y < r.bottom() && r.y < a.bottom()));
    let pieces = arranging(st).map_or(vec![], |a| a.pieces.borrow().iter().map(|p| p.r).chain(names(st, sh, ctx).iter().map(|t| t.rect)).filter(|r| on(*r)).collect());
    format!("{pieces:?} {:?} {:?} {:?} {:?} {}", taken(st).and_then(|t| t.home), st.cfg.bar.edge, st.cfg.bar.distance, (ctx.w, ctx.h, st.black.edge.is_some()), smooth_core::i18n::language_code())
}
/// Lines from the middle outwards, so that the middle is one of them on every screen: the one that islands snap to.
fn grid(p: &Painter, st: &State, ctx: Ctx) {
    const STEP: f32 = 60.0;
    let shade = |n: i32| Color::WHITE.alpha(if n == 0 { 0.16 } else { 0.055 });
    let (x, y) = layout::free(st, ctx).center_point();
    let all = |at: f32, len: f32| (-(at / STEP) as i32..=((len - at) / STEP) as i32).map(move |n| (n, (at + n as f32 * STEP).floor()));
    all(x, ctx.w).for_each(|(n, x)| p.fill(rect(x, 0.0, 1.0, ctx.h), 0.0, shade(n)));
    all(y, ctx.h).for_each(|(n, y)| p.fill(rect(0.0, y, ctx.w, 1.0), 0.0, shade(n)));
}
/// Where the name of a row begins, or ends.
enum Side {
    Start(Rect),
    End(Rect),
}
/// The places of the three rows, with where their names go and what they are.
fn rows(st: &State, ctx: Ctx) -> [(Rect, Side, &'static str); 3] {
    const LONG: f32 = 150.0;
    let edge = st.cfg.bar.edge;
    let names = if edge.upright() { [tr("Top"), tr("Middle"), tr("Bottom")] } else { [tr("Left"), tr("Middle"), tr("Right")] };
    let places = layout::row_places(st, ctx);
    std::array::from_fn(|n| {
        let r = places[n];
        let seen = rect(r.x.max(0.0), r.y.max(0.0), r.right().min(ctx.w) - r.x.max(0.0), r.bottom().min(ctx.h) - r.y.max(0.0));
        let side = match edge {
            // There is no room for a word in it, so it stands beside it.
            Edge::Left => Side::Start(rect(seen.right() + 12.0, seen.y + 10.0, LONG, 20.0)),
            Edge::Right => Side::End(rect(seen.x - 12.0 - LONG, seen.y + 10.0, LONG, 20.0)),
            _ if n == 0 => Side::End(rect(seen.right() - 16.0 - LONG, seen.y, LONG, seen.h)),
            _ => Side::Start(rect(seen.x + 16.0, seen.y, LONG, seen.h)),
        };
        (r, side, names[n])
    })
}
/// A broken line around something.
fn dashes(p: &Painter, r: Rect, radius: f32, ink: Color) {
    let q = radius.min(r.h / 2.0).min(r.w / 2.0);
    let along = |from: f32, to: f32, put: &dyn Fn(f32, f32)| {
        let n = ((to - from) / 10.0).round().max(1.0);
        let step = (to - from) / n;
        (0..n as i32).for_each(|i| put(from + step * (i as f32 + 0.25), step * 0.5));
    };
    along(r.x + q, r.right() - q, &|x, l| {
        p.fill(rect(x, r.y, l, 1.2), 0.0, ink);
        p.fill(rect(x, r.bottom() - 1.2, l, 1.2), 0.0, ink);
    });
    along(r.y + q, r.bottom() - q, &|y, l| {
        p.fill(rect(r.x, y, 1.2, l), 0.0, ink);
        p.fill(rect(r.right() - 1.2, y, 1.2, l), 0.0, ink);
    });
    for (x, y, from) in [(r.x + q, r.y + q, 0.75), (r.right() - q, r.y + q, 0.0), (r.right() - q, r.bottom() - q, 0.25), (r.x + q, r.bottom() - q, 0.5)] {
        for i in 0..3 {
            let a = from + (i as f32 + 0.25) / 12.0;
            p.arc(x, y, q - 0.6, 1.2, a, a + 0.5 / 12.0, ink);
        }
    }
}

// ---- around them

/// What is written beside an island. How it will rest is only said of one that will not stay as it is shown now.
fn tag(st: &State, i: Island) -> Tag {
    let held = taken(st).is_some_and(|t| t.i == i);
    let note = match st.cfg.bar.rest_of(i).filter(|_| st.cfg.bar.shrinks(i)) {
        Some(Rest::Summary) => tr("Summary"),
        Some(Rest::Detail) => tr("Only a detail"),
        _ => "",
    };
    let sign = if held { Some(g::MOVE) } else { (!i.fixed()).then_some(g::SEE) };
    Tag { sign, name: settings::island_name(i).into(), note, held }
}
/// Where the names are, in the order of the islands.
fn names(st: &State, sh: &Shared, ctx: Ctx) -> Vec<tags::Tag> {
    let Some(a) = arranging(st) else { return vec![] };
    let pieces = a.pieces.borrow();
    let all: Vec<_> = pieces.iter().map(|p| (p.r, tag(st, p.i).long(sh))).collect();
    let held = a.taken.and_then(|t| pieces.iter().position(|p| p.i == t.i));
    tags::place((ctx.w, ctx.h), &all, held, a.taken.and_then(|t| t.home), Some(place(st, sh, ctx)))
}
pub fn stage(ui: &mut Ui) {
    let st = ui.st;
    let Some(a) = arranging(st) else { return };
    let all = names(st, ui.p.shared(), ui.ctx);
    let line = ink(&ui.c).alpha(0.8);
    for (p, t) in a.pieces.borrow().iter().zip(all) {
        let (tag, i) = (tag(st, p.i), p.i);
        let (name, note, eye) = (tag.name.clone(), tag.note, tag.sign == Some(g::SEE));
        let mut out = |key: &str, r: Rect, draw: Drawn| ui.out.sprites.push(Sprite { key: format!("{key} {i:?}"), r, draw, badge: None, magnify: false });
        if t.line.w > 0.0 && t.line.h > 0.0 {
            // It begins at the frame.
            let across = t.line.h > t.line.w;
            let l = t.line;
            let l = match across {
                true if l.y < t.rect.y => rect(l.x, l.y + FRAME, l.w, l.h - FRAME),
                true => rect(l.x, l.y, l.w, l.h - FRAME),
                false if l.x < t.rect.x => rect(l.x + FRAME, l.y, l.w - FRAME, l.h),
                false => rect(l.x, l.y, l.w - FRAME, l.h),
            };
            out("line", l, Drawn::Dot(line));
        }
        out("tag", t.rect, Drawn::Tag(tag));
        let open = Act::Arrange(Arrange::Choices(i));
        let round = super::radius(st, &What::Island(i), (p.r.w, p.r.h));
        let s = ui.spot(p.r, &name, round, open.clone());
        s.alt = open.clone();
        s.detail = note.into();
        let s = ui.spot(t.rect, &name, t.rect.h / 2.0, open.clone());
        (s.alt, s.role) = (open.clone(), Role::Part);
        if eye {
            let label = format!("{}, {name}", tr("Put it away"));
            let s = ui.spot(rect(t.rect.x, t.rect.y, 34.0, t.rect.h), &label, t.rect.h / 2.0, Act::Arrange(Arrange::Show(i, false)));
            (s.alt, s.tip) = (open, Some(tr("Put it away").into()));
        }
    }
}

// ---- the panel

const W: f32 = 560.0;
const PAD: f32 = 26.0;
const CARD: f32 = 50.0;
/// From above the list to the panel's upper edge, without the words below the title, and from the list down.
const ABOVE: f32 = PAD + 36.0 + 16.0 + 26.0 + 42.0 + 20.0 + 26.0;
const BELOW: f32 = 14.0 + FOOT + PAD;
/// The lock and the buttons, or a question instead of them.
const FOOT: f32 = 62.0 + 20.0 + 40.0;
const HINT_H: f32 = 52.0;

fn about() -> &'static str {
    tr("Drag them anywhere. They snap to the edges, the middle and other islands.")
}
/// How high the words below the title are, and the list: all of it, and as much as is seen at once.
fn heights(st: &State, sh: &Shared, ctx: Ctx, w: f32) -> (f32, f32, f32) {
    let words = sh.measure(about(), 13.0, 400, Some(w - 2.0 * PAD)).1.ceil();
    let all = st.put_away(ctx.monitor).len().div_ceil(2).max(1) as f32 * CARD;
    // The islands along the edges and their names can still be seen around it.
    let room = ctx.h - 2.0 * (layout::strip(st) + tags::HIGH + 14.0) - ABOVE - words - BELOW;
    // Half a row says that there is more.
    let seen = if all <= room { all } else { (((room / CARD - 0.5).floor() + 0.5) * CARD).max(1.5 * CARD).min(all) };
    (words, all, seen)
}
fn hints() -> [&'static str; 2] {
    [tr("Release to snap here"), tr("Release to put it away")]
}
pub fn size(st: &State, sh: &Shared, ctx: Ctx) -> (f32, f32) {
    if taken(st).is_some() {
        // As wide as the longer one, or it would twitch under the pointer.
        let long = hints().map(|t| sh.measure(t, 13.5, 600, None).0).into_iter().fold(0.0, f32::max);
        let back = sh.measure(tr("puts it back"), 13.0, 400, None).0;
        return ((long + back + 20.0 + 28.0 + 24.0 + 34.0 + 9.0 + 20.0).ceil().max(384.0).min(ctx.w - 24.0), HINT_H);
    }
    let w = W.min(ctx.w - 24.0);
    let (words, _, list) = heights(st, sh, ctx, w);
    (w, (ABOVE + words + list + BELOW).min(ctx.h - 24.0))
}
/// Where it is: in the middle, unless an island is there. While one is held it leaves the middle to that, which snaps there.
pub fn place(st: &State, sh: &Shared, ctx: Ctx) -> Rect {
    let s = size(st, sh, ctx);
    match arranging(st) {
        Some(a) if a.taken.is_none() => tags::panel((ctx.w, ctx.h), s, &a.pieces.borrow().iter().map(|p| p.r).collect::<Vec<_>>()),
        _ => rect(((ctx.w - s.0) / 2.0).round(), (ctx.h * 0.25).round(), s.0, s.1),
    }
}
/// Where the choices of an island open: beside it, and never over it if there is another place.
pub fn beside(st: &State, ctx: Ctx, i: Island, s: (f32, f32)) -> Rect {
    let of = arranging(st).and_then(|a| a.pieces.borrow().iter().find(|p| p.i == i).map(|p| p.r)).unwrap_or(rect(ctx.w / 2.0, ctx.h / 2.0, 0.0, 0.0));
    let all = rect(0.0, 0.0, ctx.w, ctx.h).inset(layout::MARGIN, layout::MARGIN);
    let edge = Some(st.cfg.bar.edge_of(i)).filter(|e| e.upright());
    match edge {
        // One that is upright has its sides free.
        Some(e) => place::within(rect(if e == Edge::Left { of.right() + 10.0 } else { of.x - 10.0 - s.0 }, of.cy() - s.1 / 2.0, s.0, s.1), all),
        None => place::beside(of, of.cx(), s, all, 10.0),
    }
}

pub fn draw(ui: &mut Ui) {
    let st = ui.st;
    let Some(a) = arranging(st) else { return };
    if let Some(t) = a.taken {
        return hint(ui, t.over);
    }
    let c = ui.c;
    let whole = ui.p.area();
    let act = Act::Arrange;
    let mut a_ = whole.inset(PAD, PAD);
    let mut head = a_.cut_top(36.0);
    for (glyph, label, on, does) in [(g::REDO, tr("Redo"), a.redo, Arrange::Redo), (g::UNDO, tr("Undo"), a.undo, Arrange::Undo)] {
        let r = head.cut_right(34.0).center(34.0, 34.0);
        if on {
            ui.plate(r, 17.0, c.track);
            ui.icon_button(r, glyph, label, act(does));
        } else {
            ui.p.icon(glyph, r, 15.0, c.faint);
            let s = ui.spot(r, label, 17.0, Act::None);
            (s.idle, s.glow) = (true, None);
        }
        head.cut_right(6.0);
    }
    ui.text(tr("Arrange the islands"), head, 21.0, 600, c.text);
    let (words, all, list) = heights(st, ui.p.shared(), ui.ctx, whole.w);
    ui.para(about(), a_.cut_top(words + 16.0).inset(0.0, 1.0), 13.0, c.dim);

    ui.text(tr("Ready-made modes"), a_.cut_top(26.0), 12.5, 600, c.dim);
    let now = st.cfg.bar.arrangement().mode();
    let modes = [(tr("Complete"), Mode::Whole), (tr("Brief"), Mode::Brief), (tr("Clean screen"), Mode::Clear)];
    ui.segments(a_.cut_top(42.0), &modes.map(|(label, m)| (label.to_string(), now == Some(m), act(Arrange::Mode(m)))));
    a_.cut_top(20.0);

    let top = a_.cut_top(26.0);
    ui.text(tr("Put away"), top, 12.5, 600, c.dim);
    if st.put_away(ui.ctx.monitor).is_empty() {
        ui.text(tr("All islands are on the screen"), a_.cut_top(list), 13.0, 400, c.faint);
    } else {
        ui.right(tr("Drag one to the screen or click its eye"), top, 12.0, 400, c.faint);
        ui.out.body = Some((a_.cut_top(list), all));
    }
    a_.cut_top(14.0);
    let foot = rect(a_.x, whole.h - PAD - FOOT, a_.w, FOOT);
    match a.ask {
        Some(q) => question(ui, foot, q),
        None => footer(ui, foot),
    }
}
fn footer(ui: &mut Ui, mut a: Rect) {
    let (c, act) = (ui.c, Act::Arrange);
    let locked = ui.st.cfg.bar.locked;
    let r = a.cut_top(62.0).inset(0.0, 3.0);
    ui.card(r);
    let q = r.inset(16.0, 0.0);
    ui.p.icon(g::LOCK, rect(q.x, q.y, 18.0, q.h), 16.0, c.dim);
    ui.text(tr("Lock the islands"), rect(q.x + 31.0, q.y + 9.0, q.w - 90.0, 20.0), 13.5, 400, c.text);
    ui.text(tr("Outside of here none of them moves by accident"), rect(q.x + 31.0, q.y + 29.0, q.w - 90.0, 18.0), 12.0, 400, c.faint);
    ui.toggle(r, 16.0, 16.0, locked, tr("Lock the islands"), act(Arrange::Lock(!locked)));
    a.cut_top(20.0);
    buttons(ui, a.cut_top(40.0), &[(tr("Cancel"), Kind::Normal, act(Arrange::Cancel)), (tr("Save"), Kind::Primary, act(Arrange::Save))]);
    let w = ui.p.measure(tr("Restore the default"), 13.0, 600) + 34.0;
    // First in the row, and so for the keyboard.
    ui.button(rect(a.x, a.y - 40.0, w.min(a.w), 40.0), Some(g::REFRESH), tr("Restore the default"), Kind::Quiet, act(Arrange::Ask(Question::Restore)));
    let last = ui.out.spots.len() - 1;
    ui.out.spots.swap(last, last - 2);
    ui.out.spots.swap(last, last - 1);
}
/// Buttons at the right end of a row, each as wide as its words need.
fn buttons(ui: &mut Ui, mut row: Rect, all: &[(&str, Kind, Act)]) {
    let wide: Vec<f32> = all.iter().map(|b| (ui.p.measure(b.0, 13.0, 600).ceil() + 34.0).max(112.0)).collect();
    row.cut_left((row.w - wide.iter().sum::<f32>() - 8.0 * (all.len() - 1) as f32).max(0.0));
    for ((label, kind, act), w) in all.iter().zip(wide) {
        ui.button(row.cut_left(w), None, label, *kind, act.clone());
        row.cut_left(8.0);
    }
}
/// In the place of the buttons, so that nothing can be pressed before it is answered.
fn question(ui: &mut Ui, r: Rect, q: Question) {
    let (c, act) = (ui.c, Act::Arrange);
    let (title, more) = match q {
        Question::Restore => (tr("Restore the default?"), tr("Only where the islands are and how they rest. What else you chose for them stays, and you can undo it.")),
        Question::Leave => (tr("Leave without saving?"), tr("What you have changed here would be lost.")),
    };
    ui.card(rect(r.x, r.y, r.w, r.h - 50.0));
    let q_ = rect(r.x, r.y, r.w, r.h - 50.0).inset(16.0, 0.0);
    let words = ui.p.shared().measure(more, 12.0, 400, Some(q_.w)).1.min(36.0);
    let mut q_ = rect(q_.x, q_.cy() - (22.0 + words) / 2.0, q_.w, 24.0 + words);
    ui.text(title, q_.cut_top(22.0), 13.5, 600, c.text);
    ui.para(more, q_, 12.0, c.dim);
    let row = rect(r.x, r.bottom() - 40.0, r.w, 40.0);
    match q {
        Question::Restore => buttons(ui, row, &[(tr("Cancel"), Kind::Normal, act(Arrange::No)), (tr("Restore"), Kind::Primary, act(Arrange::Restore))]),
        Question::Leave => {
            buttons(ui, row, &[(tr("Keep arranging"), Kind::Normal, act(Arrange::No)), (tr("Discard"), Kind::Normal, act(Arrange::Cancel)), (tr("Save"), Kind::Primary, act(Arrange::Save))])
        }
    }
}
/// The islands that are put away. A click takes one out, and so does dragging it to the screen.
pub fn body(ui: &mut Ui) {
    let (c, st) = (ui.c, ui.st);
    let mut a = ui.p.area();
    for two in st.put_away(ui.ctx.monitor).chunks(2) {
        for (i, cell) in two.iter().zip(a.cut_top(CARD).columns(2, 8.0)) {
            let (r, name) = (cell.inset(0.0, 3.0), settings::island_name(*i));
            ui.plate(r, 14.0, c.card);
            let mut q = r.inset(13.0, 0.0);
            ui.sign(island::glyph(*i), q.cut_left(17.0), 15.0, c.dim);
            q.cut_left(9.0);
            ui.p.icon(g::HIDE, q.cut_right(16.0), 14.0, c.faint);
            ui.text(name, q, 12.5, 400, c.text);
            ui.spot(r, name, 14.0, Act::Arrange(Arrange::Show(*i, true))).detail = tr("Put away").into();
        }
    }
}
/// All that is left of the panel while something is held.
fn hint(ui: &mut Ui, over: bool) {
    let c = ui.c;
    let mut a = ui.p.area().inset(20.0, 0.0);
    ui.p.icon(if over { g::HIDE } else { g::MOVE }, a.cut_left(18.0), 15.0, c.accent);
    a.cut_left(10.0);
    let back = tr("puts it back");
    ui.right(back, a, 13.0, 400, c.dim);
    a.cut_right(ui.p.measure(back, 13.0, 400).ceil() + 9.0);
    let k = a.cut_right(34.0).center(34.0, 22.0);
    ui.plate(k, 7.0, c.track);
    ui.center("Esc", k, 11.5, 600, c.text);
    ui.text(hints()[over as usize], a, 13.5, 600, c.text);
}
/// An island that has nothing to show at the moment, so that it can be taken all the same.
pub fn nothing(i: Island) -> (char, &'static str) {
    (island::glyph(i), settings::island_name(i))
}
