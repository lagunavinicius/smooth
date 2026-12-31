//! Where the islands of one screen go.
use crate::state::{Pill, State, What};
use crate::ui::Ctx;
use crate::views::{bar, brief};
use smooth_compose::notch::Way;
use smooth_compose::painter::Shared;
use smooth_compose::{Sides, Solid};
use smooth_core::config::{AtRest, Bar, Corner, Edge, Island, Zone};
use smooth_core::drag::{Around, Dock, Turned};
use smooth_core::layout::{fit_apps, grow, make_room, rows, widen, Item, Placed, Seat};
use smooth_core::place;
use smooth_core::stand::{runs, slices, Rest, Run, Stand, BRIEF, END, HIGH, LONG, NEAR};
use smooth_core::{rect, Rect};
use std::cmp::Ordering;
use std::collections::BTreeMap;

pub const GAP: f32 = 8.0;
/// How far panels stay from the edges of the screen at least.
pub const MARGIN: f32 = 8.0;
/// How far an island that stands by itself stays from the bar: further than where it becomes one of the row again, or it could
/// not stand there.
const BESIDE: f32 = place::DOCK + 2.0;
/// How deep the strip is that is kept free for the bar.
pub fn strip(st: &State) -> f32 {
    st.cfg.bar.distance + bar::PILL_H + 4.0
}

/// How the glass of an island is made. It keeps that for good, so another one means other glass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Joint {
    /// It is never small.
    Plain,
    /// It is no glass, but of one colour and a part of that edge in all its sizes.
    Joined(Edge, Solid),
    /// It can become a mark on that edge of the screen.
    Small(Edge),
}
pub fn joint(st: &State, i: Island) -> Joint {
    match (&st.cfg.bar, st.cfg.bar.hangs(i)) {
        (b, Some(e)) if b.merges(i) => Joint::Joined(e, if b.black(i) { Solid::Black } else { Solid::Mark }),
        (b, Some(e)) if b.shrinks(i) => Joint::Small(e),
        _ => Joint::Plain,
    }
}
/// The edge for the shape of what hangs there.
pub fn way(e: Edge) -> Way {
    match e {
        Edge::Top => Way::Top,
        Edge::Bottom => Way::Bottom,
        Edge::Left => Way::Left,
        Edge::Right => Way::Right,
    }
}
/// The edge an island comes from and goes to.
pub fn home(bar: &Bar, i: Island) -> Edge {
    bar.hangs(i).unwrap_or_else(|| bar.edge_of(i))
}
/// Which point of an island stays where it is while it grows, as a part of its width and its height. One that lies at the side
/// has a corner for that, as it opens up or down there but shrinks to the side.
pub fn root(bar: &Bar, i: Island) -> (f32, f32) {
    let (opens, home) = (bar.edge_of(i), home(bar, i));
    if home.upright() == opens.upright() {
        opens.anchor()
    } else {
        (home.anchor().0, opens.anchor().1)
    }
}
/// How far an island is from the edge.
fn off(st: &State, ctx: Ctx, i: Island, s: Stand) -> f32 {
    // All of them have their middle on one line.
    let line = |h: f32| st.cfg.bar.distance + (bar::PILL_H - h) / 2.0;
    match s {
        _ if st.cfg.bar.joins(i, s) => 0.0,
        Stand::Detail | Stand::Afloat => NEAR,
        // With nobody beside it there is no such line.
        Stand::Summary if st.cfg.bar.is_apart(i) || st.islands_on(ctx.monitor).all(|i| st.cfg.bar.hides(i)) => st.cfg.bar.lower(),
        Stand::Summary => line(BRIEF),
        Stand::Out | Stand::Away => line(if i == Island::Pill { bar::PILL_H } else { bar::H }),
    }
}
/// Where an island goes that begins there along its edge, and how long and how deep it is. Whatever it is, it grows away from the edge.
pub fn stands_at(st: &State, ctx: Ctx, i: Island, s: Stand, at: f32, (len, deep): (f32, f32)) -> Rect {
    st.cfg.bar.edge_of(i).place((ctx.w, ctx.h), Seat { at, len, off: off(st, ctx, i, s), deep })
}
/// How much there is between something and the edge it is at; nothing if it hangs there.
pub fn lift(st: &State, ctx: Ctx, i: Island, r: Rect) -> f32 {
    // Beyond the point the numbers are not exact.
    let d = home(&st.cfg.bar, i).seat((ctx.w, ctx.h), r).off;
    if d < 0.5 {
        0.0
    } else {
        d
    }
}

/// On which sides an island lies on one mark with the next.
pub fn shared(places: &[(Island, Rect)]) -> Vec<Sides> {
    let meet = |a: Rect, b: Rect| (a.right() - b.x).abs() < 0.01 && (a.y, a.h) == (b.y, b.h);
    places.iter().map(|(_, r)| [places.iter().any(|o| meet(o.1, *r)), places.iter().any(|o| meet(*r, o.1))]).collect()
}

/// How the islands of a screen look: now, and while nobody needs them. One that is not in there is out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stands {
    pub now: BTreeMap<Island, Stand>,
    pub rest: BTreeMap<Island, Stand>,
}
impl Stands {
    /// Out of sight an island stays what it was. That it has gone is not for the layout to know.
    pub fn of(&self, st: &State, i: Island) -> Stand {
        let known = self.now.get(&i).or(self.rest.get(&i)).copied().unwrap_or(Stand::Out);
        match known {
            Stand::Away => Stand::Out,
            // Between two choices it may still be told to be small.
            _ if !st.cfg.bar.shrinks(i) => Stand::Out,
            s => s,
        }
    }
    pub fn what(&self, st: &State, i: Island) -> What {
        match self.of(st, i) {
            Stand::Summary => What::Brief(i),
            Stand::Detail | Stand::Afloat => What::Line(i),
            Stand::Out | Stand::Away => What::Island(i),
        }
    }
}

type Places = Vec<(Island, Rect)>;
/// Where everything of the row goes.
#[derive(Default)]
pub struct Row {
    pub places: Places,
    /// The row while nothing is out or open.
    pub rest: Vec<Placed<Island>>,
    /// The details, each with the islands that share it and come out together.
    pub runs: Vec<Run<Island>>,
    /// What there is instead of the glass of a detail that hangs on the edge. Without its soft ends, which make it as long as
    /// the place of that.
    pub marks: Places,
}
impl Row {
    /// The same on a screen of that width, from right to left. What is one detail still goes from its left end to its right.
    fn mirror(&mut self, w: f32) {
        self.places.iter_mut().chain(&mut self.marks).for_each(|p| p.1 = p.1.mirror(w));
        self.rest.iter_mut().for_each(|p| p.x = w - p.x - p.w);
        for r in &mut self.runs {
            r.x = w - r.x - r.w;
            r.islands.reverse();
        }
    }
}

/// Are there apps the bar of a screen has no room for?
pub fn more_apps(st: &State, sh: &Shared, mut ctx: Ctx) -> bool {
    islands(st, sh, &mut ctx, None);
    st.tasks_on(ctx.monitor).len() > ctx.apps
}
/// How far the islands move towards the edge to lie in the middle of the strip, when that is one piece of glass. A strip of nothing
/// but summaries is lower.
pub fn sink(bar: &Bar) -> f32 {
    let off = if bar.low() { bar.lower() } else { bar.distance };
    ((off - if bar.low() { off.max(4.0) } else { 4.0 }) / 2.0).round()
}

/// Whether the islands go from right to left, as the taskbar of Windows does in such a language. An upright bar stays on the
/// side where the user has put it, and so does every island that stands by itself.
pub fn mirrored(st: &State) -> bool {
    st.rtl && !st.cfg.bar.edge.upright()
}
/// The same for what is in an island, wherever that is.
pub fn leftward(st: &State, i: Island) -> bool {
    st.rtl && !st.cfg.bar.edge_of(i).upright()
}

/// Places in units of the interface, on a screen of `w`×`h` such units, in the order one reads, or from top to bottom, and with every island out.
/// Fills in `ctx.apps`. `grown`: an island that has turned into a panel of that size; the others make room for it. Beside an
/// upright bar there is room enough without that.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    standing(st, sh, ctx, grown, &Stands::default()).places
}
/// The same, with each island as it stands.
pub fn standing(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>, stands: &Stands) -> Row {
    let bar = &st.cfg.bar;
    let (edge, margin) = (bar.edge, bar.distance);
    let (width, grown) = (edge.turn((ctx.w, ctx.h)).0, grown.filter(|_| !edge.upright()));
    let order: Vec<_> = st.islands_on(ctx.monitor).collect();
    let at = |i: Island| order.iter().position(|o| *o == i).unwrap_or(0);
    let from_pill = |i: Island| at(i).abs_diff(at(Island::Pill));
    // Of those that are shown in a row.
    let zone = |i: Island| bar.zone(i).filter(|_| order.contains(&i));
    let long = |ctx: Ctx, i: Island| match i {
        Island::Pill if edge.upright() => bar::pill_slot(st, sh),
        _ => edge.turn(bar::size(st, sh, ctx, i)).0,
    };
    let mut items: Vec<_> = order.iter().map(|i| Item { kind: *i, w: if *i == Island::Apps { 0.0 } else { long(*ctx, *i) } }).collect();
    // Keep the user's position in the order even when all favourite apps are closed.
    items.retain(|i| i.kind != Island::Tray || i.w > 0.0);
    // A panel that grows out of the pill brings it back while it is open.
    if (st.pill_away(ctx.monitor) && grown.is_none_or(|g| g.0 != Island::Pill)) || tells_beside(st, ctx.monitor) {
        items.retain(|i| i.kind != Island::Pill);
    }
    // The apps take what the others leave.
    let always = if bar.recycle_bin { 2.0 } else { 1.0 } * bar::SLOT;
    let owner = grown.map(|(i, _)| i);
    let (n, titles) = (st.tasks_on(ctx.monitor).len(), bar::titles(st, *ctx).1);
    let (least, with_apps) = (10.0 + always, order.contains(&Island::Apps));
    loop {
        let others: f32 = items.iter().filter(|i| i.kind != Island::Apps).map(|i| i.w + GAP).sum();
        let room = width - margin * 2.0 - others - titles;
        ctx.apps = fit_apps(n, bar::SLOT, least, room);
        // Elsewhere the apps need no room here.
        if if with_apps { ctx.apps >= n.min(4) && room >= least } else { others - GAP <= width - margin * 2.0 } {
            break;
        }
        // Too tight: apps matter more than the widgets, and those furthest from the pill go first. What only is to be
        // clicked goes after all that is to be read.
        // A call goes last: it is only there while somebody needs its buttons.
        let rank = |i: Island| (i != Island::Call, !matches!(i, Island::Tray | Island::Desktops | Island::ShowDesktop), from_pill(i));
        // Keep the island showing an open panel even if its button would no longer fit.
        let Some(out) = items.iter().map(|i| i.kind).filter(|i| !i.fixed() && Some(*i) != owner).max_by_key(|i| rank(*i)) else { break };
        items.retain(|i| i.kind != out);
    }
    if !with_apps {
        // They have a row of their own then, or a column.
        let room = free(st, *ctx);
        ctx.apps = fit_apps(n, bar::SLOT, least, bar.edge_of(Island::Apps).turn((room.w, room.h)).0 - titles);
    }
    for i in items.iter_mut().filter(|i| i.kind == Island::Apps) {
        i.w = long(*ctx, Island::Apps);
    }
    // Everything fits when it is out. While it rests, a summary takes less, and what is only a curve keeps its place.
    let whole: Vec<_> = items.iter().map(|i| (i.kind, i.w)).collect();
    for i in items.iter_mut().filter(|i| st.cfg.bar.rest_of(i.kind) == Some(Rest::Summary)) {
        i.w = brief::size(st, sh, *ctx, i.kind).0;
    }
    let [left, middle, right] = Bar::ZONES.map(|z| items.iter().filter(|i| bar.zone(i.kind) == Some(z)).copied().collect::<Vec<_>>());
    let mut placed = rows([&left, &middle, &right], width, GAP, margin);
    let rest = placed.clone();
    let runs = runs(&rest, GAP, |i| if st.cfg.bar.shrinks(i) { stands.rest.get(&i).copied().unwrap_or(Stand::Out) } else { Stand::Out });
    // One that comes out of its summary needs more room than that.
    let open = |i: Island| grown.is_some_and(|g| g.0 == i);
    let out = |i: Island| st.cfg.bar.rest_of(i) == Some(Rest::Summary) && (stands.of(st, i) == Stand::Out || open(i));
    let hold = |i: Island| match bar.zone(i) {
        Some(Zone::Left) => 0.0,
        Some(Zone::Right) => 1.0,
        _ => 0.5,
    };
    placed = widen(&placed, |i| whole.iter().find(|w| w.0 == i && out(i)).map(|w| w.1), hold, width, GAP, margin);
    if let Some((i, s)) = grown {
        // A panel stays over its island. At an end of the bar it opens towards the middle, and next to the pill away from that.
        let hold = match bar.zone(i) {
            Some(Zone::Left) => 0.0,
            Some(Zone::Right) => 1.0,
            _ if zone(Island::Pill) != Some(Zone::Middle) => 0.5,
            _ => match at(i).cmp(&at(Island::Pill)) {
                Ordering::Less => 1.0,
                Ordering::Equal => 0.5,
                Ordering::Greater => 0.0,
            },
        };
        placed = grow(&placed, i, s.0, hold, width, GAP, margin);
    }
    let place = |p: Placed<Island>| {
        let (how, deep) = match grown {
            Some((i, s)) if i == p.kind => (Stand::Out, s.1),
            _ if stands.of(st, p.kind) == Stand::Summary => (Stand::Summary, BRIEF),
            _ if p.kind == Island::Pill && edge.upright() => (Stand::Out, bar::PILL_H),
            _ if p.kind == Island::Pill => (Stand::Out, bar::pill_height(st, ctx.monitor)),
            _ => (Stand::Out, bar::H),
        };
        (p.kind, stands_at(st, *ctx, p.kind, how, p.x, (p.w, deep)))
    };
    // Neighbours that are details now lie on one, each on a part of it. With one of them out they are no neighbours any more.
    let how = |i: Island| if open(i) { Stand::Out } else { stands.of(st, i) };
    let mut places: Vec<_> = placed.iter().filter(|p| !how(p.kind).small()).map(|p| place(*p)).collect();
    let mut marks = vec![];
    for r in smooth_core::stand::runs(&rest, GAP, how) {
        let x = r.mark(width).round();
        let c = *ctx;
        let parts = |s: Stand, x: f32, (long, h): (f32, f32)| {
            let at = |(i, (at, w)): (&Island, (f32, f32))| (*i, stands_at(st, c, *i, s, x + at, (w, h)));
            r.islands.iter().zip(slices(long, r.islands.len())).map(at).collect::<Vec<_>>()
        };
        places.extend(parts(if r.afloat { Stand::Afloat } else { Stand::Detail }, x, (LONG, HIGH)));
        if !r.afloat {
            marks.extend(parts(Stand::Detail, (x + END / 2.0).round(), bar::LINE));
        }
    }
    // What is painted later lies on top, so they stay in order.
    places.sort_by_key(|p| rest.iter().position(|r| r.kind == p.0));
    if edge.upright() && !bar.is_apart(Island::Pill) && !st.pill_away(ctx.monitor) {
        lay_pill(st, sh, *ctx, &mut places);
    }
    let mut row = Row { places, rest, runs, marks };
    if mirrored(st) {
        // Up to here all counts from where the bar begins, which is the right end.
        row.mirror(ctx.w);
    }
    row
}

/// Whether the pill tells something next to an upright bar that has no place for it at rest.
fn tells_beside(st: &State, monitor: isize) -> bool {
    st.cfg.pill.at_rest == AtRest::Nothing && st.pill_rest() == Pill::Idle && st.pill_lies(monitor)
}
/// The pill of an upright bar reaches over the windows as far as it needs to, around its place in the column. So nothing
/// that it tells moves the others.
fn lay_pill(st: &State, sh: &Shared, ctx: Ctx, all: &mut Vec<(Island, Rect)>) {
    let (edge, screen, margin) = (st.cfg.bar.edge, (ctx.w, ctx.h), st.cfg.bar.distance);
    let (len, deep) = edge.turn(bar::size(st, sh, ctx, Island::Pill));
    match all.iter_mut().find(|p| p.0 == Island::Pill) {
        Some((_, r)) => {
            let most = (edge.turn(screen).0 - margin - len).max(margin);
            let at = (edge.seat(screen, *r).middle() - len / 2.0).round().clamp(margin, most);
            *r = edge.place(screen, Seat { at, len, off: margin, deep });
        }
        None if tells_beside(st, ctx.monitor) => all.push((Island::Pill, edge.place(screen, Seat { at: alone(st, ctx, len), len, off: strip(st), deep }))),
        None => {}
    }
}

/// How far the line of whole islands is from an edge that is not that of the bar.
fn line(st: &State) -> f32 {
    st.cfg.bar.distance + (bar::PILL_H - bar::H) / 2.0
}
/// The places of the three rows for whoever looks for them: a third of the edge each, whatever is on it, and beyond it so that they are
/// open there.
pub fn row_places(st: &State, ctx: Ctx) -> [Rect; 3] {
    const BEYOND: f32 = 24.0;
    let (edge, screen) = (st.cfg.bar.edge, (ctx.w, ctx.h));
    let third = (edge.turn(screen).0 - 2.0 * GAP) / 3.0;
    std::array::from_fn(|n| edge.place(screen, Seat { at: n as f32 * (third + GAP) + 1.0, len: third - 2.0, off: -BEYOND, deep: strip(st) + BEYOND }))
}
/// Where islands can stand by themselves: at the other edges as far away as those of the bar are from theirs, and beside the bar. What
/// lies further out belongs to that, from one end to the other, even if there is nothing on it.
pub fn free(st: &State, ctx: Ctx) -> Rect {
    let bar = &st.cfg.bar;
    let off = |e: Edge| match e {
        _ if e == bar.edge => bar.distance + bar::PILL_H + BESIDE,
        _ if e.upright() => bar.distance,
        _ => line(st),
    };
    let [left, top, right, bottom] = [Edge::Left, Edge::Top, Edge::Right, Edge::Bottom].map(off);
    rect(left, top, (ctx.w - left - right).max(1.0), (ctx.h - top - bottom).max(1.0))
}
/// The part of the screen in which an island has its place by itself.
fn its_area(st: &State, ctx: Ctx, i: Island) -> Rect {
    if st.cfg.bar.places.contains_key(&i) {
        free(st, ctx)
    } else {
        // Nobody has moved the music. It hangs in the middle of the edge, whatever the bar takes of that.
        rect(0.0, line(st), ctx.w, ctx.h - line(st))
    }
}
/// Where an island goes that stands by itself, with whatever there is of it: so wide and so high. It grows away from its edge.
pub fn apart(st: &State, ctx: Ctx, i: Island, how: Stand, s: (f32, f32)) -> Rect {
    let bar = &st.cfg.bar;
    let Some(place) = bar.place_of(i) else { return Rect::default() };
    let area = its_area(st, ctx, i);
    if let Some(edge) = bar.hangs(i).filter(|_| how != Stand::Out || bar.joins(i, how) || bar.edge_of(i).upright()) {
        return along(ctx, edge, off(st, ctx, i, how), place.lay(s, area));
    }
    let r = place.open(s, if how == Stand::Out { bar::H } else { s.1 }, area);
    // The pill is higher than the others, and has its middle on the same line.
    let up = if i != Island::Pill || how != Stand::Out {
        0.0
    } else if place.side() == Edge::Top {
        -(bar::PILL_H - bar::H) / 2.0
    } else {
        (bar::PILL_H - bar::H) / 2.0
    };
    let y = (r.y + up).round();
    // What needs more than there is beside the bar lies over that too.
    rect(r.x.round(), if s.1 > area.h { y.min(ctx.h - bar.distance - s.1).max(0.0) } else { y }, r.w, r.h)
}
/// The same place along an edge, but so far from it.
fn along(ctx: Ctx, edge: Edge, off: f32, r: Rect) -> Rect {
    let s = edge.seat((ctx.w, ctx.h), r);
    edge.place((ctx.w, ctx.h), Seat { at: s.at.round(), off, ..s })
}
/// The same when it is whole and nothing of it is open.
pub fn whole(st: &State, sh: &Shared, ctx: Ctx, i: Island) -> Rect {
    apart(st, ctx, i, Stand::Out, crate::views::size(st, sh, ctx, &What::Island(i)))
}
/// The mark instead of the glass of a detail that hangs on the edge by itself.
pub fn its_mark(st: &State, ctx: Ctx, i: Island) -> Option<Rect> {
    let Joint::Small(edge) = joint(st, i) else { return None };
    let r = st.cfg.bar.place_of(i)?.lay(edge.turn((LONG, HIGH)), its_area(st, ctx, i));
    let at = edge.turn((r.x, r.y)).0 + END / 2.0;
    Some(edge.place((ctx.w, ctx.h), Seat { at: at.round(), len: bar::LINE.0, off: 0.0, deep: bar::LINE.1 }))
}
/// The strip at the edge that calls an island which is nothing but a detail there by itself. Once it is out it may be shorter than
/// that, and has not to leave from under the pointer.
pub fn its_detail(st: &State, ctx: Ctx, i: Island, how: Stand) -> Option<Rect> {
    let edge = st.cfg.bar.hangs(i).filter(|_| how.small())?;
    let s = edge.seat((ctx.w, ctx.h), apart(st, ctx, i, how, edge.turn((LONG, HIGH))));
    Some(edge.place((ctx.w, ctx.h), Seat { off: 0.0, deep: s.far(), ..s }))
}
/// All that stand by themselves on a screen, each as it stands there, and the marks of those that are nothing more now. `grown` as
/// for the row, but nobody makes room for a panel here.
pub fn all_apart(st: &State, sh: &Shared, ctx: Ctx, grown: Option<(Island, (f32, f32))>, stands: &Stands) -> (Places, Places) {
    let (mut places, mut marks) = (vec![], vec![]);
    for i in st.apart_on(ctx.monitor) {
        let open = grown.filter(|g| g.0 == i);
        let (how, s) = open.map_or_else(|| (stands.of(st, i), crate::views::size(st, sh, ctx, &stands.what(st, i))), |g| (Stand::Out, g.1));
        // As in the row, neither a tray without icons nor a pill with nothing to say is there.
        if s.0 == 0.0 || s.1 == 0.0 || i == Island::Pill && open.is_none() && st.pill_away(ctx.monitor) {
            continue;
        }
        places.push((i, apart(st, ctx, i, how, s)));
        if how == Stand::Detail {
            marks.extend(its_mark(st, ctx, i).map(|r| (i, r)));
        }
    }
    (places, marks)
}
/// What an island finds on its screen that is taken to be put somewhere else.
#[derive(Debug, Default)]
pub struct Ground {
    /// The edge of the bar, and the sides of the screen where it would stand upright, with its size there and how far off it is.
    taken: Edge,
    sides: Vec<Edge>,
    turned: ((f32, f32), f32),
    screen: Rect,
    area: Rect,
    docks: Vec<Dock>,
    upright: bool,
    others: Vec<Rect>,
    /// How large it is as one of the row, and by itself.
    pub sizes: [(f32, f32); 2],
}
impl Ground {
    pub fn new(st: &mut State, sh: &Shared, mut ctx: Ctx, i: Island) -> Ground {
        let screen = (ctx.w, ctx.h);
        let (edge, deep) = (st.cfg.bar.edge, st.cfg.bar.distance + bar::PILL_H);
        let others = all_apart(st, sh, ctx, None, &Stands::default()).0.into_iter().filter(|p| p.0 != i).map(|p| p.1).collect();
        // Both ways to stand are looked at as if it did, whatever it does now.
        let was = st.cfg.bar.places.remove(&i);
        let (row, docks) = if i == Island::Music {
            let home = whole(st, sh, ctx, i);
            // At the same edge as the bar it has no place of its own: the pill has the music there.
            ((home.w, home.h), if edge == Edge::Top { vec![] } else { vec![Dock::home(home)] })
        } else {
            let there = islands(st, sh, &mut ctx, None).into_iter().find(|p| p.0 == i).map(|p| (p.1.w, p.1.h));
            let size = match i {
                // What it tells beside an upright bar is not carried along.
                Island::Pill if edge.upright() => edge.turn((bar::pill_slot(st, sh), bar::PILL_H)),
                _ => there.unwrap_or_else(|| bar::size(st, sh, ctx, i)),
            };
            let line = edge.turn(edge.place(screen, Seat { off: st.cfg.bar.distance + bar::PILL_H / 2.0, ..Default::default() }).center_point()).1;
            (size, vec![Dock { rect: edge.place(screen, Seat { at: 0.0, len: edge.turn(screen).0, off: 0.0, deep }), line }])
        };
        st.cfg.bar.places.insert(i, place::Place::TOP);
        let alone = whole(st, sh, ctx, i);
        let sides: Vec<_> = [Edge::Left, Edge::Right].into_iter().filter(|e| *e != edge && st.cfg.bar.turns(i)).collect();
        let turned = sides.first().map_or(Default::default(), |e| {
            st.cfg.bar.places.insert(i, place::Place { anchor: if *e == Edge::Left { place::Anchor::Left } else { place::Anchor::Right }, x: 0.0, y: 0.0 });
            // Nor is it here.
            let size = if i == Island::Pill { (bar::PILL_H, bar::pill_slot(st, sh)) } else { bar::size(st, sh, ctx, i) };
            (size, e.seat(screen, apart(st, ctx, i, Stand::Out, size)).off)
        });
        match was {
            Some(p) => st.cfg.bar.places.insert(i, p),
            None => st.cfg.bar.places.remove(&i),
        };
        Ground { taken: edge, sides, turned, screen: rect(0.0, 0.0, ctx.w, ctx.h), area: free(st, ctx), docks, upright: edge.upright(), others, sizes: [row, (alone.w, alone.h)] }
    }
    pub fn around(&self) -> Around<'_> {
        let turned = Turned { sides: &self.sides, size: self.turned.0, off: self.turned.1 };
        Around { screen: self.screen, area: self.area, docks: &self.docks, upright: self.upright, taken: self.taken, turned, others: &self.others }
    }
}
/// Where one of the row is shown while it is held at `to`. The others know it at `r`.
pub fn held(st: &State, ctx: Ctx, i: Island, r: Rect, to: Rect) -> Rect {
    let (edge, screen) = (st.cfg.bar.edge_of(i), (ctx.w, ctx.h));
    let (s, to) = (edge.seat(screen, r), edge.seat(screen, to));
    // What hangs on the edge stays there until it comes loose.
    let by = if i == Island::Music { 0.0 } else { to.off + to.deep / 2.0 - st.cfg.bar.distance - bar::PILL_H / 2.0 };
    let most = (edge.turn(screen).0 - s.len).max(0.0);
    edge.place(screen, Seat { at: (to.middle() - s.len / 2.0).clamp(0.0, most), off: s.off + by, ..s })
}
/// The middle of the Start button while nothing is open.
pub fn start(st: &State, sh: &Shared, mut ctx: Ctx) -> Option<(f32, f32)> {
    let row = islands(st, sh, &mut ctx, None);
    let r = if st.cfg.bar.is_apart(Island::Apps) { whole(st, sh, ctx, Island::Apps) } else { row.into_iter().find(|i| i.0 == Island::Apps)?.1 };
    let (edge, screen) = (st.cfg.bar.edge_of(Island::Apps), (ctx.w, ctx.h));
    let s = edge.seat(screen, r);
    let at = if leftward(st, Island::Apps) { s.end() - 5.0 - bar::SLOT } else { s.at + 5.0 };
    Some(edge.place(screen, Seat { at, len: bar::SLOT, ..s }).center_point())
}

/// The part between the middle of an island and the edge of the screen. It belongs to the island
/// too: the edge is easy to hit, and the pointer is there when it has called the bar. The first and the last one have
/// all of their corner. What opens under dropped files keeps it, or they would leave as it opens, and so does the
/// player, which may have opened because the pointer rests there.
pub fn to_the_edge(st: &State, sh: &Shared, ctx: Ctx, what: &What, r: Rect) -> Option<Rect> {
    let owner = match what {
        What::Island(i) | What::Brief(i) | What::Line(i) => *i,
        What::Drop => Island::Pill,
        // Beside an upright one it is a panel like any other, and what is between is the island.
        What::Music if !st.cfg.bar.edge_of(Island::Music).upright() => Island::Music,
        _ => return None,
    };
    // Away from any edge there is nothing between.
    let (edge, screen, distance) = (st.cfg.bar.hangs(owner)?, (ctx.w, ctx.h), st.cfg.bar.distance);
    let lies = matches!(what, What::Island(Island::Pill) | What::Drop) && st.cfg.bar.edge_of(owner).upright();
    // What hangs on the edge reaches it as it is.
    if lift(st, ctx, owner, r) == 0.0 && !lies {
        return None;
    }
    let (s, whole) = (edge.seat(screen, r), edge.turn(screen).0);
    let (mut from, mut to, mut deep) = (s.at, s.end(), s.off + s.deep / 2.0);
    if lies {
        // All of its place in the column, or the pill would lie down and get up again under a pointer that is still.
        let slot = bar::pill_slot(st, sh);
        let at = if st.cfg.bar.is_apart(owner) { edge.seat(screen, apart(st, ctx, owner, Stand::Out, (bar::PILL_H, slot))).at } else { s.middle() - slot / 2.0 };
        (from, to, deep) = (from.min(at), to.max(at + slot), s.off.min(distance) + bar::PILL_H);
    }
    if from < distance + 1.0 {
        from = 0.0;
    }
    if to > whole - distance - 1.0 {
        to = whole;
    }
    Some(edge.place(screen, Seat { at: from, len: to - from, off: 0.0, deep }))
}

/// How far from the edge a floating panel starts. Keeps the whole row clear, even when a notification makes the pill taller.
fn inset(st: &State, monitor: isize) -> f32 {
    let pill = if st.cfg.bar.edge.upright() { bar::PILL_H } else { bar::pill_height(st, monitor) };
    st.cfg.bar.distance + pill + 10.0
}
/// How tall a panel of an island can be.
pub fn room(st: &State, ctx: Ctx) -> f32 {
    // Beside an upright bar it has all of the height.
    let over_the_bar = st.cfg.bar.floating_panels && !st.cfg.bar.edge.upright();
    ctx.h - if over_the_bar { inset(st, ctx.monitor) + MARGIN } else { 24.0 }
}
/// The same island expands in place or anchors the floating widget.
pub fn widget_owner(what: &What) -> Option<Island> {
    match what {
        What::Weather | What::Calendar => Some(Island::Status),
        // More apps belongs to the overflow button. Keep the app icons available.
        What::Widget(i) if *i != Island::Apps => Some(*i),
        What::Arrival => Some(Island::Notifications),
        _ => None,
    }
}
/// Opening one panel closes the one before, which can move its island.
pub fn anchored(what: &What, from: Rect, places: &[(Island, Rect)]) -> Rect {
    let Some(island) = widget_owner(what) else { return from };
    places.iter().find(|p| p.0 == island).map_or(from, |p| p.1)
}

/// Islands that are switched on and find no room on a screen.
pub fn no_room(st: &State, sh: &Shared, mut ctx: Ctx) -> Vec<Island> {
    let there = islands(st, sh, &mut ctx, None);
    let empty = |i: Island| i == Island::Tray && st.cfg.bar.edge.turn(bar::size(st, sh, ctx, i)).0 == 0.0;
    st.islands_on(ctx.monitor).filter(|i| !empty(*i) && !there.iter().any(|t| t.0 == *i)).collect()
}
/// Where along the bar a pill of that length goes when it comes out without the others: into the middle, or to its end.
pub fn alone(st: &State, ctx: Ctx, len: f32) -> f32 {
    let whole = st.cfg.bar.edge.turn((ctx.w, ctx.h)).0;
    let far = (whole - st.cfg.bar.distance - len).floor();
    match st.cfg.bar.zone(Island::Pill) {
        Some(Zone::Left) => {
            if mirrored(st) {
                far
            } else {
                st.cfg.bar.distance
            }
        }
        Some(Zone::Right) => {
            if mirrored(st) {
                st.cfg.bar.distance
            } else {
                far
            }
        }
        _ => ((whole - len) / 2.0).round(),
    }
}
/// Keep an open panel where it is although its row has become wider or narrower. What is only a detail (`small`) stays: it is in
/// nobody's way, and is reached and painted where it rests.
pub fn hold(st: &State, ctx: Ctx, places: &mut Vec<(Island, Rect)>, i: Island, x: f32, small: impl Fn(Island) -> bool) {
    let zone = |k: Island| st.cfg.bar.zone(k);
    // From where the row begins, and back again.
    let from = |x: f32, w: f32| if mirrored(st) { ctx.w - x - w } else { x };
    let Some(dx) = places.iter().find(|p| p.0 == i).map(|p| from(x, p.1.w) - from(p.1.x, p.1.w)).filter(|dx| *dx != 0.0) else { return };
    let row: Vec<_> = places.iter().filter(|p| !small(p.0)).map(|(k, r)| Placed { kind: *k, x: from(r.x, r.w) + if zone(*k) == zone(i) { dx } else { 0.0 }, w: r.w }).collect();
    let Some(panel) = row.iter().find(|p| p.kind == i) else { return };
    let row = make_room(&row, *panel, ctx.w, GAP, st.cfg.bar.distance);
    places.retain_mut(|(k, r)| small(*k) || row.iter().find(|p| p.kind == *k).map(|p| r.x = from(p.x, r.w)).is_some());
}

/// As close to that place as the edges of the screen allow.
fn within(ctx: Ctx, r: Rect) -> Rect {
    let near = |at: f32, room: f32| at.clamp(MARGIN, (room - MARGIN).max(MARGIN));
    rect(near(r.x, ctx.w - r.w), near(r.y, ctx.h - r.h), r.w, r.h)
}
/// Moved out of the way of what is open: beside it, if there is room, or else over it.
pub fn clear(ctx: Ctx, r: Rect, open: Rect) -> Rect {
    const GAP: f32 = 10.0;
    let free = |r: &Rect| r.x >= open.right() || open.x >= r.right() || r.y >= open.bottom() || open.y >= r.bottom();
    let sides = [rect(open.x - GAP - r.w, r.y, r.w, r.h), rect(open.right() + GAP, r.y, r.w, r.h), rect(r.x, open.y - GAP - r.h, r.w, r.h), rect(r.x, open.bottom() + GAP, r.w, r.h)];
    std::iter::once(r).chain(sides.into_iter().filter(|s| within(ctx, *s) == *s)).find(free).unwrap_or(r)
}
/// The side of the screen where an island stands upright by itself, and how far into the screen it reaches there while it is whole.
fn beside_it(st: &State, ctx: Ctx, i: Island) -> Option<(Edge, f32)> {
    let edge = Some(st.cfg.bar.edge_of(i)).filter(|e| e.upright() && st.cfg.bar.is_apart(i))?;
    Some((edge, off(st, ctx, i, Stand::Out) + if i == Island::Pill { bar::PILL_H } else { bar::H }))
}
/// What opens beside an island that stands by itself, as high as there is room for it.
pub fn popover_apart(st: &State, ctx: Ctx, i: Island, island: Rect, from: Rect, (w, h): (f32, f32)) -> Rect {
    let all = rect(0.0, 0.0, ctx.w, ctx.h).inset(MARGIN, MARGIN);
    if let Some((edge, deep)) = beside_it(st, ctx, i) {
        return beside(ctx, edge, deep, from, (w.min(all.w - deep - 10.0), h.min(all.h)), 10.0);
    }
    let room = (island.y - all.y).max(all.bottom() - island.bottom()) - 10.0;
    place::beside(island, from.cx(), (w.min(all.w), h.min(room.max(all.h / 2.0))), all, 10.0)
}
pub fn popover(st: &State, ctx: Ctx, from: Rect, size: (f32, f32)) -> Rect {
    let (edge, inset) = (st.cfg.bar.edge, inset(st, ctx.monitor));
    let ((width, height), (len, deep)) = (edge.turn((ctx.w, ctx.h)), edge.turn(size));
    let len = len.min((width - 2.0 * MARGIN).max(1.0));
    let deep = deep.min((height - inset - MARGIN).max(1.0));
    let at = (edge.turn(from.center_point()).0 - len / 2.0).clamp(MARGIN, (width - len - MARGIN).max(MARGIN));
    edge.place((ctx.w, ctx.h), Seat { at, len, off: inset, deep })
}

/// A panel of size `s` that floats next to `from`, away from the edge. `own`: that belongs to an island which stands by itself.
pub fn above(st: &State, ctx: Ctx, own: Option<Island>, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    match own.map(|i| beside_it(st, ctx, i)) {
        Some(Some((edge, deep))) => beside(ctx, edge, deep, from, s, gap),
        // There is no row that has to be left free.
        Some(None) => place::beside(from, from.cx(), s, rect(0.0, 0.0, ctx.w, ctx.h).inset(MARGIN, MARGIN), gap),
        None => beside(ctx, st.cfg.bar.edge, st.cfg.bar.distance + bar::PILL_H - 3.0, from, s, gap),
    }
}
/// The name of something in the previews of windows goes below it. Their pictures lie above everything of ours, so it would be behind
/// them anywhere else. At the lower end of the screen it goes beside it.
pub fn under(ctx: Ctx, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let low = rect(from.cx() - s.0 / 2.0, from.bottom() + gap, s.0, s.1);
    if low.bottom() <= ctx.h - MARGIN {
        return within(ctx, low);
    }
    let right = from.right() + gap;
    let x = if right + s.0 <= ctx.w - MARGIN { right } else { from.x - gap - s.0 };
    within(ctx, rect(x, from.cy() - s.1 / 2.0, s.0, s.1))
}
/// `row`: how much of that edge is left free at least.
fn beside(ctx: Ctx, edge: Edge, row: f32, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let screen = (ctx.w, ctx.h);
    let (from, (len, deep)) = (edge.seat(screen, from), edge.turn(s));
    within(ctx, edge.place(screen, Seat { at: from.middle() - len / 2.0, len, off: from.far().max(row) + gap, deep }))
}
/// A menu at a point: beside the pointer, where one reads on, or next to the bar, never off the screen. `owner`: the island it belongs to, if that stands by
/// itself, and where it is when nothing of it is open.
pub fn at(st: &State, ctx: Ctx, owner: Option<(Island, Rect)>, x: f32, y: f32, s: (f32, f32)) -> Rect {
    let screen = (ctx.w, ctx.h);
    let (edge, line) = match owner {
        None => (Some(st.cfg.bar.edge), strip(st)),
        Some((i, _)) => (st.cfg.bar.stands_on(i), beside_it(st, ctx, i).map_or(if st.cfg.bar.black(i) { bar::H } else { strip(st) }, |b| b.1)),
    };
    if let Some((edge, point)) = edge.map(|e| (e, e.seat(screen, rect(x, y, 0.0, 0.0)))).filter(|p| p.1.off < strip(st)) {
        let row = if owner.is_none() { st.cfg.bar.distance + bar::PILL_H - 3.0 } else { 0.0 };
        return beside(ctx, edge, row, edge.place(screen, Seat { off: line, ..point }), s, 4.0);
    }
    if let Some((_, r)) = owner.filter(|o| edge.is_none() && o.1.inset(-1.0, -1.0).contains(x, y)) {
        return place::beside(r, x, s, rect(0.0, 0.0, ctx.w, ctx.h).inset(MARGIN, MARGIN), 4.0);
    }
    within(ctx, rect(if st.rtl { x - s.0 } else { x }, if y + s.1 > ctx.h - MARGIN { y - s.1 } else { y }, s.0, s.1))
}
/// The same place on an island that slides back because the panel next to it closes.
pub fn follow_island(edge: Edge, at: (f32, f32), was: Rect, is: Rect) -> (f32, f32) {
    let ((x, y), (was, is), (len, _)) = (edge.turn(at), (edge.turn((was.x, was.y)).0, edge.turn((is.x, is.y)).0), edge.turn((is.w, is.h)));
    edge.turn((is + (x - was).clamp(0.0, len), y))
}
/// A corner of the screen, clear of the bar.
pub fn corner(st: &State, ctx: Ctx, c: Corner, s: (f32, f32)) -> Rect {
    let left = matches!(c, Corner::TopLeft | Corner::BottomLeft);
    let top = matches!(c, Corner::TopLeft | Corner::TopRight);
    let taken = |edge: Edge| st.cfg.bar.edge == edge || st.apart_on(ctx.monitor).any(|i| st.cfg.bar.stands_on(i) == Some(edge));
    let far = |edge: Edge| if taken(edge) { strip(st) + MARGIN } else { MARGIN };
    let x = if left { far(Edge::Left) } else { ctx.w - s.0 - far(Edge::Right) };
    rect(x, if top { far(Edge::Top) } else { ctx.h - s.1 - far(Edge::Bottom) }, s.0, s.1)
}
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    rect(((ctx.w - s.0) / 2.0).round(), ((ctx.h - s.1) / 2.0 - 12.0).max(MARGIN).round(), s.0, s.1)
}
/// The same, moved away from the middle, but never off the screen. Also returns how far that was possible.
pub fn aside(ctx: Ctx, s: (f32, f32), by: (f32, f32)) -> (Rect, (f32, f32)) {
    let m = middle(ctx, s);
    let within = |at: f32, room: f32| at.clamp(MARGIN, (room - MARGIN).max(MARGIN)).round();
    let (x, y) = (within(m.x + by.0, ctx.w - m.w), within(m.y + by.1, ctx.h - m.h));
    (rect(x, y, m.w, m.h), (x - m.x, y - m.y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_compose::Gfx;
    use smooth_core::config::{DiskShows, Finish, MusicColor};
    use smooth_core::place::{Anchor, Place};
    use smooth_platform::power::Battery;
    use smooth_platform::stats::{Disk, Stats};
    fn screen(w: f32, h: f32) -> (Ctx, State) {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        (Ctx { apps: 0, monitor: 0, w, h }, State::new(Default::default(), look))
    }
    fn shared() -> Shared {
        Gfx::fonts().unwrap()
    }
    /// All of it, and not at the very edge.
    fn on_screen(ctx: Ctx, r: Rect) -> bool {
        r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() <= ctx.h - MARGIN
    }
    fn apart(a: Rect, b: Rect) -> bool {
        a.x >= b.right() || b.x >= a.right() || a.y >= b.bottom() || b.y >= a.bottom()
    }
    #[test]
    fn dropped_files_stay_over_what_opens_under_them() {
        use crate::state::{To, Toast};
        use crate::views;
        use std::time::{Duration, Instant};
        let sh = shared();
        let long = "Northern Lights and Other Songs for a Very Long Winter";
        let files = |f: &str| smooth_core::drops::offered(&[f.to_string()]);
        for (w, h) in [(1920.0, 1080.0), (1280.0, 720.0), (800.0, 600.0), (420.0, 800.0)] {
            let (mut ctx, mut st) = screen(w, h);
            st.cfg.bar.music_top = false;
            let order = st.cfg.bar.order.clone();
            for (edge, at, offers, toast) in [Edge::Bottom, Edge::Top].into_iter().flat_map(|e| {
                let files = &files;
                [0, order.len() / 2, order.len()].into_iter().flat_map(move |at| ["a.txt", "a.png"].into_iter().flat_map(move |f| [false, true].map(|t| (e, at, files(f), t))))
            }) {
                st.cfg.bar.edge = edge;
                st.cfg.bar.order = order.iter().copied().filter(|i| *i != Island::Pill).collect();
                st.cfg.bar.order.insert(at.min(st.cfg.bar.order.len()), Island::Pill);
                (st.offers, st.reach) = (offers, 0.0);
                st.track = Some(smooth_platform::media::Track {
                    title: long.into(),
                    artist: long.into(),
                    app: String::new(),
                    cover: None,
                    playing: true,
                    position: 0.0,
                    duration: 0.0,
                    at: Instant::now(),
                    can_next: true,
                    can_prev: true,
                    can_seek: false,
                    shuffle: None,
                    repeat: None,
                    can_shuffle: false,
                    can_repeat: false,
                    source: Some(0),
                    sources: 1,
                });
                let note = smooth_platform::notify::Note {
                    id: 1,
                    app: "Mail".into(),
                    aumid: String::new(),
                    title: long.into(),
                    body: long.into(),
                    at: 0,
                    face: None,
                    click: None,
                    source: None,
                    asks: false,
                    tray: None,
                    tag: None,
                };
                st.toast = toast.then(|| Toast { note, until: Instant::now() + Duration::from_secs(600), to: To::Sender });
                let pill = |v: Vec<(Island, Rect)>| v.into_iter().find(|p| p.0 == Island::Pill).unwrap().1;
                let rest = pill(islands(&st, &sh, &mut ctx, None));
                // A row that is too long for the screen begins beside it.
                let x = rest.x.max(MARGIN);
                let rest = rect(x, rest.y, rest.right().min(w - MARGIN) - x, rest.h);
                assert!(w < 1000.0 || rest.w > 240.0, "{rest:?}");
                let mut covers = |st: &State| {
                    let size = views::size(st, &sh, ctx, &What::Drop);
                    let r = pill(islands(st, &sh, &mut ctx, Some((Island::Pill, size))));
                    assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= MARGIN && r.bottom() <= h - MARGIN, "{r:?}");
                    let all = |a: Rect, b: Rect| a.x <= b.x && a.right() >= b.right() && a.y <= b.y && a.bottom() >= b.bottom();
                    assert!(all(r, rest), "{r:?} {rest:?}");
                    // Down to the edge of the screen too.
                    let (r, rest) = (to_the_edge(st, &sh, ctx, &What::Drop, r).unwrap(), to_the_edge(st, &sh, ctx, &What::Island(Island::Pill), rest).unwrap());
                    assert!(r.x <= rest.x && r.right() >= rest.right() && (r.y == 0.0 || r.bottom() == h), "{r:?} {rest:?}");
                };
                covers(&st);
                // What made the pill so wide may be over while the files are there. Where there is little room,
                // other islands come back then and move everything.
                if w < 1000.0 {
                    continue;
                }
                st.reach = rest.w;
                (st.toast, st.track) = (None, None);
                covers(&st);
            }
        }
    }
    /// As if every island stood the way it was told to, but these.
    fn stands(st: &State, but: &[(Island, Stand)]) -> Stands {
        let how = |i: &Island| match st.cfg.bar.rest_of(*i) {
            Some(Rest::Summary) => Stand::Summary,
            Some(Rest::Detail) if st.cfg.bar.floats(*i) => Stand::Afloat,
            Some(Rest::Detail) => Stand::Detail,
            _ => Stand::Out,
        };
        let rest: BTreeMap<_, _> = st.cfg.bar.islands().map(|i| (i, how(&i))).collect();
        let mut now = rest.clone();
        now.extend(but.iter().copied());
        Stands { now, rest }
    }
    #[test]
    fn neighbouring_details_are_one_and_the_rest_of_the_row_does_not_move() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        for (edge, finish, over) in [Edge::Bottom, Edge::Top].into_iter().flat_map(|e| Finish::ALL.iter().flat_map(move |f| [false, true].map(|o| (e, *f, o)))) {
            // A capsule sinks to the edge under a window, and is what the others are then.
            let afloat = finish == Finish::Capsule && !over;
            (st.cfg.bar.edge, st.cfg.bar.finish) = (edge, finish);
            st.cfg.bar.rest.clear();
            let before = islands(&st, &sh, &mut ctx, None);
            for i in [Island::Memory, Island::Cpu, Island::Ai] {
                st.cfg.bar.rest.insert(i, Rest::Detail);
            }
            let mut how = stands(&st, &[]);
            if over {
                // One of the two is enough.
                how.now.insert(Island::Cpu, Stand::Detail);
                how.now.insert(Island::Ai, Stand::Detail);
                how.rest = how.now.clone();
            }
            let row = standing(&st, &sh, &mut ctx, None, &how);
            let at = |i: Island| row.places.iter().find(|p| p.0 == i).unwrap().1;
            let mark = |i: Island| row.marks.iter().find(|p| p.0 == i).map(|p| p.1);
            // Each has a part of it, and they do not lie on each other.
            let pair = if at(Island::Memory).x < at(Island::Cpu).x { [Island::Memory, Island::Cpu] } else { [Island::Cpu, Island::Memory] };
            let [a, b] = pair.map(at);
            assert_eq!((a.right(), a.w + b.w, a.y, a.h, b.h), (b.x, LONG, b.y, HIGH, HIGH));
            assert_eq!((at(Island::Ai).w, at(Island::Ai).y), (LONG, a.y));
            assert_eq!(row.runs.iter().map(|r| r.afloat).collect::<Vec<_>>(), [afloat; 2]);
            let v: Vec<_> = pair.map(|i| (i, at(i))).into();
            assert_eq!(super::shared(&v), [[false, true], [true, false]]);
            // On the edge there is a mark instead, in the same place and with room for its ends.
            assert_eq!(row.marks.len(), if afloat { 0 } else { 3 });
            if let [Some(m), Some(n)] = pair.map(mark) {
                assert_eq!((m.right(), m.w + n.w, m.y, n.h), (n.x, bar::LINE.0, a.y, HIGH));
                assert!((m.x - a.x - END / 2.0).abs() <= 0.5 && (b.right() - n.right() - END / 2.0).abs() <= 0.5, "{m:?} {a:?}");
            }
            for (i, r) in &before {
                if st.cfg.bar.hides(*i) {
                    let off = if edge == Edge::Bottom { ctx.h - at(*i).bottom() } else { at(*i).y };
                    assert_eq!(off, if afloat { 3.0 } else { 0.0 });
                } else {
                    assert_eq!(at(*i), *r, "{i:?}");
                }
            }
            // One that is out is where it was, as if it did not hide. The other has all of the detail to itself.
            how.now.insert(Island::Cpu, Stand::Out);
            let row = standing(&st, &sh, &mut ctx, None, &how);
            assert_eq!(row.places.iter().find(|p| p.0 == Island::Cpu), before.iter().find(|p| p.0 == Island::Cpu));
            assert_eq!(row.places.iter().find(|p| p.0 == Island::Memory).unwrap().1.w, LONG);
            assert!(row.marks.iter().all(|m| m.0 != Island::Cpu));
            assert_eq!(row.runs.len(), 2, "they still belong together");
        }
    }
    #[test]
    fn a_row_that_slides_leaves_the_details_where_they_are() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.show(Island::ShowDesktop, true);
        st.cfg.bar.put(Island::Disk, Some(Zone::Left));
        for i in [Island::Cpu, Island::Disk, Island::ShowDesktop] {
            st.cfg.bar.rest.insert(i, Rest::Detail);
        }
        for finish in Finish::ALL {
            st.cfg.bar.finish = *finish;
            let how = stands(&st, &[]);
            let small = |i: Island| how.of(&st, i).small();
            let was = standing(&st, &sh, &mut ctx, Some((Island::Status, (384.0, 500.0))), &how).places;
            let mut now = was.clone();
            let x = was.iter().find(|p| p.0 == Island::Status).unwrap().1.x - 30.0;
            hold(&st, ctx, &mut now, Island::Status, x, small);
            assert_eq!(now.iter().map(|p| p.0).collect::<Vec<_>>(), was.iter().map(|p| p.0).collect::<Vec<_>>());
            for ((i, to), (_, r)) in now.iter().zip(&was) {
                assert_eq!(small(*i), st.cfg.bar.hides(*i), "{i:?}");
                assert_eq!(to.x, if small(*i) { r.x } else { r.x - 30.0 }, "{i:?}");
            }
        }
    }
    #[test]
    fn glass_is_made_for_what_the_island_can_become() {
        let (_, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.rest.insert(Island::Cpu, Rest::Detail);
        for finish in Finish::ALL {
            st.cfg.bar.finish = *finish;
            st.cfg.bar.music_color = MusicColor::Black;
            assert_eq!([Island::Cpu, Island::Pill, Island::Music].map(|i| joint(&st, i)), [Joint::Small(Edge::Bottom), Joint::Plain, Joint::Joined(Edge::Top, Solid::Black)]);
            st.cfg.bar.music_color = MusicColor::Bar;
            assert_eq!(joint(&st, Island::Music), Joint::Small(Edge::Top));
        }
    }
    /// Whatever there is of an island: the row of pixels at the very edge belongs to it, as wide as what is seen, so a click
    /// beside it is one for the window there.
    #[test]
    fn everything_is_reached_at_the_very_edge() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let at_edge = |st: &State, ctx: Ctx, what: &What, r: Rect, edge: Edge| {
            let t = to_the_edge(st, &sh, ctx, what, r).unwrap_or(r);
            assert_eq!((t.x, t.w), (r.x, r.w), "{what:?}");
            assert!(if edge == Edge::Bottom { t.bottom() == ctx.h } else { t.y == 0.0 }, "{what:?} {t:?}");
            // Together they leave no gap.
            assert!(t.y <= r.bottom() && r.y <= t.bottom());
        };
        for (edge, finish, rest) in [Edge::Bottom, Edge::Top].into_iter().flat_map(|e| Finish::ALL.iter().flat_map(move |f| Rest::ALL.iter().map(move |r| (e, *f, *r)))) {
            (st.cfg.bar.edge, st.cfg.bar.finish) = (edge, finish);
            st.cfg.bar.rest = [(Island::Cpu, Rest::Detail), (Island::Pill, rest), (Island::Status, Rest::Summary)].into();
            for how in [Stand::Out, Stand::Summary, Stand::Detail, Stand::Afloat] {
                let s = stands(&st, &[(Island::Cpu, how), (Island::Status, how)]);
                for (i, r) in standing(&st, &sh, &mut ctx, None, &s).places {
                    at_edge(&st, ctx, &s.what(&st, i), r, edge);
                }
            }
        }
        // The music has the same at the top, whether it is small or open, black or not.
        st.cfg.bar.edge = Edge::Bottom;
        for (color, finish) in MusicColor::ALL.iter().flat_map(|c| Finish::ALL.iter().map(move |f| (*c, *f))) {
            (st.cfg.bar.music_color, st.cfg.bar.finish) = (color, finish);
            let line = bar::line(st.cfg.bar.black(Island::Music));
            for (what, how, s) in [
                (What::Line(Island::Music), Stand::Detail, line),
                (What::Line(Island::Music), Stand::Afloat, line),
                (What::Brief(Island::Music), Stand::Summary, (90.0, 26.0)),
                (What::Music, Stand::Out, (400.0, 170.0)),
            ] {
                let r = super::apart(&st, ctx, Island::Music, how, s);
                at_edge(&st, ctx, &what, r, Edge::Top);
                let off = match how {
                    _ if color == MusicColor::Black => 0.0,
                    Stand::Detail => 0.0,
                    Stand::Afloat => 3.0,
                    Stand::Summary => 5.0,
                    _ => 11.0,
                };
                assert_eq!(r.y, off, "{color:?} {how:?}");
                assert_eq!(r.x, ((ctx.w - s.0) / 2.0).round());
                assert_eq!(its_mark(&st, ctx, Island::Music).is_some(), color == MusicColor::Bar);
            }
        }
    }
    #[test]
    fn a_summary_lies_on_the_line_of_the_others_or_near_the_edge_if_there_are_none() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        for (edge, finish) in [Edge::Bottom, Edge::Top].into_iter().flat_map(|e| Finish::ALL.iter().map(move |f| (e, *f))) {
            (st.cfg.bar.edge, st.cfg.bar.finish) = (edge, finish);
            let mut off = |st: &State, i: Island| {
                let r = standing(st, &sh, &mut ctx, None, &stands(st, &[])).places.iter().find(|p| p.0 == i).unwrap().1;
                (if edge == Edge::Bottom { 1080.0 - r.bottom() } else { r.y }, r)
            };
            st.cfg.bar.rest = [(Island::Cpu, Rest::Summary)].into();
            let ((d, cpu), (_, pill)) = (off(&st, Island::Cpu), off(&st, Island::Pill));
            assert_eq!((d, cpu.h, cpu.cy()), (18.0, 26.0, pill.cy()));
            st.cfg.bar.rest = st.cfg.bar.order.iter().map(|i| (*i, Rest::Summary)).collect();
            assert_eq!(off(&st, Island::Cpu).0, 5.0);
            // As much room on its other side.
            assert_eq!(st.cfg.bar.strip(strip(&st)), 36.0);
        }
    }
    #[test]
    fn summaries_make_room_for_the_one_that_comes_out() {
        let sh = shared();
        for (w, edge) in [1920.0, 1280.0, 1000.0].into_iter().flat_map(|w| [Edge::Bottom, Edge::Top].map(|e| (w, e))) {
            let (mut ctx, mut st) = screen(w, 1080.0);
            st.cfg.bar.edge = edge;
            st.cfg.bar.show(Island::ShowDesktop, true);
            for i in st.cfg.bar.order.clone() {
                st.cfg.bar.rest.insert(i, Rest::Summary);
            }
            let rest = standing(&st, &sh, &mut ctx, None, &stands(&st, &[]));
            let apart = |v: &[(Island, Rect)]| {
                let on = v.iter().all(|(_, r)| r.x >= 0.0 && r.right() <= w);
                on && v.iter().enumerate().all(|(n, a)| v[n + 1..].iter().all(|b| a.1.right() + GAP <= b.1.x + 0.5 || b.1.right() + GAP <= a.1.x + 0.5))
            };
            assert!(apart(&rest.places) && rest.runs.is_empty());
            for (i, r) in rest.places.iter().filter(|p| p.0 != Island::ShowDesktop) {
                assert!(r.h == BRIEF && (r.y == 0.0) == (r.bottom() == ctx.h), "{i:?} floats");
                let one = standing(&st, &sh, &mut ctx, None, &stands(&st, &[(*i, Stand::Out)]));
                assert!(apart(&one.places), "{i:?} on {w}");
                assert_eq!(one.rest, rest.rest, "what lies under it is asked for the place it rests in");
                let out = one.places.iter().find(|p| p.0 == *i).unwrap().1;
                assert!(out.w == bar::size(&st, &sh, ctx, *i).0 && out.h > r.h, "{i:?} {out:?}");
                // Over a window it is a mark, in the middle of where it was.
                let mut over = stands(&st, &[(*i, Stand::Detail)]);
                over.rest.insert(*i, Stand::Detail);
                let small = standing(&st, &sh, &mut ctx, None, &over);
                assert_eq!(small.rest, rest.rest);
                let q = small.places.iter().find(|p| p.0 == *i).unwrap().1;
                assert!((q.cx() - r.cx()).abs() <= 1.0 && q.h == bar::LINE.1);
            }
            let all: Vec<_> = rest.places.iter().map(|p| (p.0, Stand::Out)).collect();
            assert!(apart(&standing(&st, &sh, &mut ctx, None, &stands(&st, &all)).places), "all of them on {w}");
        }
    }
    #[test]
    fn a_panel_grows_out_of_an_island_that_hides_like_out_of_any_other() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        for edge in [Edge::Bottom, Edge::Top] {
            st.cfg.bar.edge = edge;
            st.cfg.bar.rest.clear();
            let open = |st: &State, ctx: &mut Ctx| {
                let row = standing(st, &sh, ctx, Some((Island::Pill, (500.0, 400.0))), &stands(st, &[]));
                assert!(row.marks.is_empty());
                row.places.iter().find(|p| p.0 == Island::Pill).unwrap().1
            };
            let usual = open(&st, &mut ctx);
            for how in [Rest::Summary, Rest::Detail] {
                st.cfg.bar.rest.insert(Island::Pill, how);
                assert_eq!(open(&st, &mut ctx), usual);
            }
        }
    }
    #[test]
    fn the_pill_can_rest_in_other_ways() {
        use smooth_core::config::AtRest;
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let width = |st: &State| bar::size(st, &sh, ctx, Island::Pill).0;
        let greeting = width(&st);
        // Without words of one's own it still greets, and long ones end somewhere.
        st.cfg.pill.at_rest = AtRest::Words;
        assert_eq!(width(&st), greeting);
        st.cfg.pill.words = "Hi".into();
        assert!(width(&st) < greeting);
        st.cfg.pill.words = "word ".repeat(200);
        assert!(width(&st) < 400.0);
        // Until there is a forecast, the date.
        st.cfg.pill.at_rest = AtRest::Date;
        let date = width(&st);
        st.cfg.pill.at_rest = AtRest::Weather;
        assert_eq!(width(&st), date);
        st.cfg.pill.at_rest = AtRest::Dot;
        assert_eq!(width(&st), bar::PILL_H);

        st.cfg.pill.at_rest = AtRest::Nothing;
        let mut shown = |st: &State, grown| islands(st, &sh, &mut ctx, grown).iter().any(|i| i.0 == Island::Pill);
        assert!(!shown(&st, None));
        assert!(!shown(&st, Some((Island::Status, (384.0, 500.0)))));
        assert!(shown(&st, Some((Island::Pill, (456.0, 700.0)))));
        st.volume_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
        assert!(shown(&st, None));
    }
    #[test]
    fn from_right_to_left_the_bar_begins_on_the_right() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.arrange(smooth_core::config::Layout::Windows);
        let pill = Some((Island::Pill, (456.0, 700.0)));
        for edge in Edge::ALL.iter().copied() {
            st.cfg.bar.edge = edge;
            for grown in [None, pill] {
                st.rtl = false;
                let there = islands(&st, &sh, &mut ctx, grown);
                let alone_there = alone(&st, ctx, 100.0);
                st.rtl = true;
                let here = islands(&st, &sh, &mut ctx, grown);
                assert_eq!(here.len(), there.len());
                for ((i, a), (k, b)) in here.iter().zip(&there) {
                    // An upright bar stays where it is.
                    let b = if edge.upright() { *b } else { b.mirror(ctx.w) };
                    assert!(i == k && (a.x - b.x).abs() < 0.01 && (a.y, a.w, a.h) == (b.y, b.w, b.h), "{edge:?} {i:?}: {a:?} {b:?}");
                }
                let end = if edge.upright() { alone_there } else { ctx.w - alone_there - 100.0 };
                assert!((alone(&st, ctx, 100.0) - end).abs() <= 1.0, "{edge:?}");
            }
        }
        // A panel that is open stays although its row changes.
        st.cfg.bar.edge = Edge::Bottom;
        let mut places = islands(&st, &sh, &mut ctx, pill);
        let at = |all: &[(Island, Rect)]| all.iter().find(|p| p.0 == Island::Pill).unwrap().1.x;
        let x = at(&places) - 30.0;
        hold(&st, ctx, &mut places, Island::Pill, x, |_| false);
        assert!((at(&places) - x).abs() < 0.01);
        assert!(places.iter().all(|a| places.iter().all(|b| a.0 == b.0 || apart(a.1, b.1))));
        // A menu opens to the left of the pointer, and still fits.
        assert_eq!(super::at(&st, ctx, None, 900.0, 400.0, (200.0, 300.0)), rect(700.0, 400.0, 200.0, 300.0));
        assert!(on_screen(ctx, super::at(&st, ctx, None, 60.0, 400.0, (200.0, 300.0))));
    }
    #[test]
    fn a_card_in_a_corner_is_clear_of_the_bar() {
        let (ctx, mut st) = screen(1920.0, 1080.0);
        for edge in Edge::ALL.iter().copied() {
            st.cfg.bar.edge = edge;
            for c in [Corner::TopLeft, Corner::TopRight, Corner::BottomLeft, Corner::BottomRight] {
                let r = corner(&st, ctx, c, (360.0, 90.0));
                assert!(on_screen(ctx, r) && edge.seat((ctx.w, ctx.h), r).off >= strip(&st) + MARGIN, "{edge:?} {c:?} {r:?}");
            }
        }
    }
    #[test]
    fn tray_only_takes_space_for_visible_pins() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let original = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        let mut icon = smooth_platform::tray::Icon::default();
        icon.pin_key = "app:chat:1".into();
        icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        st.tray.push(icon);
        let shown = islands(&st, &sh, &mut ctx, None);
        assert!(shown.iter().any(|(i, r)| *i == Island::Tray && r.w > 0.0));
        st.tray[0].hidden = true;
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        st.tray[0].hidden = false;
        assert_eq!(islands(&st, &sh, &mut ctx, None), shown);
        // A program can give the same number to all of its icons, one window each: one pin shows them all.
        let one = bar::size(&st, &sh, ctx, Island::Tray).0;
        st.tray.push(st.tray[0].clone());
        assert!(bar::size(&st, &sh, ctx, Island::Tray).0 > one);
        st.tray.pop();
        for i in 2..=30 {
            let mut other = st.tray[0].clone();
            other.pin_key = format!("app:chat:{i}");
            st.cfg.bar.toggle_tray_pin(&other.pin_key);
            st.tray.push(other);
        }
        let width = bar::size(&st, &sh, ctx, Island::Tray).0;
        assert!(width > 42.0 && width <= ctx.w * 0.2);
        // The arrow has the rest: what has no room and what is not pinned, but nothing that is hidden.
        st.cfg.bar.tray_arrow = true;
        st.cfg.bar.toggle_tray_pin("app:chat:2");
        let others = bar::other_tray(&st, ctx);
        assert!(!others.contains(&0) && others.contains(&1) && others.contains(&29));
        st.cfg.bar.tray_pins.clear();
        assert_eq!(bar::other_tray(&st, ctx).len(), 30);
        assert!(bar::size(&st, &sh, ctx, Island::Tray).0 > 0.0);
        for i in 1..=30 {
            st.cfg.bar.toggle_tray_hidden(&format!("app:chat:{i}"));
        }
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
    }

    #[test]
    fn neighbours_make_room_for_an_open_panel() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for grown in [None, Some((Island::Pill, (456.0, 700.0))), Some((Island::Status, (384.0, 500.0)))] {
                let (mut ctx, st) = screen(w, h);
                let v = islands(&st, &sh, &mut ctx, grown);
                assert!(v.iter().any(|i| i.0 == Island::Pill));
                if let Some((i, s)) = grown {
                    let r = v.iter().find(|x| x.0 == i).unwrap().1;
                    assert_eq!((r.w, r.h), s);
                }
                for (i, r) in &v {
                    assert!(r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= h, "{i:?} {r:?} on {w}x{h}");
                }
            }
        }
    }
    #[test]
    fn a_name_in_the_previews_is_never_on_a_picture_nor_on_what_it_names() {
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0)] {
            let (ctx, _) = screen(w, h);
            for (x, y) in [(300.0, 500.0), (0.0, h - 51.0), (w - 28.0, h - 51.0), (w / 2.0, h - 51.0), (0.0, 0.0)] {
                for len in [40.0, 300.0] {
                    let (from, s) = (rect(x, y, 28.0, 28.0), (len, 30.0));
                    let r = under(ctx, from, s, 6.0);
                    assert!(on_screen(ctx, r) && r.y > from.y - 2.0, "{r:?} for {from:?}");
                    assert!(r.y >= from.bottom() || r.x >= from.right() || r.right() <= from.x, "{r:?} for {from:?}");
                }
            }
        }
    }
    #[test]
    fn a_preview_that_gets_buttons_does_not_leave_the_pointer() {
        let sh = shared();
        let place = |st: &State, ctx: Ctx, from: Rect, size: (f32, f32), apart: bool| match apart {
            true => popover_apart(st, ctx, Island::Apps, whole(st, &sh, ctx, Island::Apps), from, size),
            false => popover(st, ctx, from, size),
        };
        let holds = |a: Rect, b: Rect| a.x <= b.x + 0.01 && a.y <= b.y + 0.01 && a.right() >= b.right() - 0.01 && a.bottom() >= b.bottom() - 0.01;
        everywhere(|st, ctx, at| {
            for apart in [false, true] {
                st.cfg.bar.places = apart.then_some((Island::Apps, at)).into_iter().collect();
                let row = islands(st, &sh, &mut ctx.clone(), None);
                let from = if apart { whole(st, &sh, ctx, Island::Apps) } else { row.iter().find(|p| p.0 == Island::Apps).unwrap().1 };
                for h in [196.0, 372.0] {
                    let [was, is] = [h, h + 36.0].map(|h| place(st, ctx, from, (256.0, h), apart));
                    assert!(holds(is, was) && on_screen(ctx, is), "{:?} {at:?} {apart}: {was:?} {is:?}", st.cfg.bar.edge);
                }
            }
        });
    }
    #[test]
    fn popovers_clear_the_bar_on_every_edge() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (800.0, 600.0), (540.0, 960.0)] {
            let (mut ctx, mut st) = screen(w, h);
            for (edge, distance) in Edge::ALL.iter().flat_map(|e| [(*e, 0.0), (*e, 8.0), (*e, 24.0)]) {
                (st.cfg.bar.edge, st.cfg.bar.distance) = (edge, distance);
                let row = islands(&st, &sh, &mut ctx, None);
                for (_, from) in &row {
                    for size in [(640.0, 740.0), (800.0, 478.0), (384.0, 500.0)] {
                        let r = popover(&st, ctx, *from, size);
                        assert!(on_screen(ctx, r), "{r:?} on {w}x{h}");
                        let seat = |r: Rect| edge.seat((w, h), r);
                        assert!(row.iter().all(|(_, island)| seat(r).off >= seat(*island).far() + 9.99), "{edge:?}: {r:?} {row:?}");
                        // Next to its island, as far as the ends of the screen allow.
                        let (panel, island) = (seat(r), seat(*from));
                        let end = edge.turn((w, h)).0 - MARGIN;
                        assert!((panel.middle() - island.middle()).abs() < 0.01 || panel.at == MARGIN || (panel.end() - end).abs() < 0.01, "{edge:?}: {r:?} {from:?}");
                    }
                }
            }
        }
    }
    #[test]
    fn start_and_search_share_an_anchor() {
        let (ctx, st) = screen(1920.0, 1080.0);
        let button = rect(902.0, 1033.0, 36.0, 32.0);
        for size in [(640.0, 615.0), (800.0, 478.0)] {
            let r = popover(&st, ctx, button, size);
            assert_eq!((r.w, r.h), size);
            assert_eq!(r.cx(), button.cx());
            assert_eq!(r.bottom(), ctx.h - MARGIN - bar::PILL_H - 10.0);
        }
    }
    #[test]
    fn the_button_for_the_desktop_goes_to_the_corner() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1536.4, 864.0);
        let before = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.put(Island::ShowDesktop, Some(Zone::Right));
        let mut after = islands(&st, &sh, &mut ctx, None);
        let (i, r) = after.pop().unwrap();
        assert_eq!((i, r.w, r.h), (Island::ShowDesktop, bar::H, bar::H));
        assert!((ctx.w - MARGIN - 1.0..=ctx.w - MARGIN).contains(&r.right()));
        assert_eq!(after, before, "the others do not make room for it");
        // It gives way to a panel that needs its place.
        for (w, stays) in [(300.0, true), (1500.0, false)] {
            let v = islands(&st, &sh, &mut ctx, Some((Island::Pill, (w, 500.0))));
            assert_eq!(v.iter().any(|(i, _)| *i == Island::ShowDesktop), stays);
        }
        // Without room to stand apart it follows the others.
        let w = before.last().unwrap().1.right() - before[0].1.x + 2.0 * MARGIN + GAP + bar::H;
        let v = islands(&st, &sh, &mut screen(w, 864.0).0, None);
        assert_eq!(v[v.len() - 2].1.right() + GAP, v[v.len() - 1].1.x);
    }
    /// Start and the apps on the left, what tells something on the right, the pill in between.
    fn spread(st: &mut State) {
        st.cfg.bar.order = vec![Island::Pill];
        st.cfg.bar.left = vec![Island::Apps];
        st.cfg.bar.right = vec![Island::Disk, Island::Memory, Island::Cpu, Island::Status, Island::ShowDesktop];
        st.tasks = (0..12).map(|i| smooth_core::tasks::Task { id: i.to_string(), pinned: true, ..Default::default() }).collect();
    }
    #[test]
    fn islands_keep_to_their_ends_on_every_screen() {
        let sh = shared();
        for (w, h) in [(2560.0, 1440.0), (1920.0, 1080.0), (1366.0, 768.0), (1080.0, 1920.0), (960.0, 540.0), (720.0, 1280.0)] {
            for edge in Edge::ALL.iter().copied() {
                let (mut ctx, mut st) = screen(w, h);
                spread(&mut st);
                st.cfg.bar.edge = edge;
                for grown in [None, Some((Island::Status, (384.0, 500.0))), Some((Island::Pill, (456.0, 500.0))), Some((Island::Apps, (600.0, 500.0)))] {
                    let v = islands(&st, &sh, &mut ctx, grown);
                    let (seat, whole) = (|n: usize| edge.seat((w, h), v[n].1), edge.turn((w, h)).0);
                    let all: Vec<_> = (0..v.len()).map(seat).collect();
                    assert!(all.windows(2).all(|p| p[0].end() + GAP <= p[1].at + 0.01), "{edge:?}: {v:?} on {w}");
                    assert!(all.iter().all(|s| s.at >= MARGIN && s.end() <= whole - MARGIN) && v.iter().all(|(_, r)| r.y >= 0.0 && r.bottom() <= h), "{edge:?}: {v:?} on {w}");
                    if grown.is_none() || edge.upright() {
                        assert_eq!((v[0].0, all[0].at), (Island::Apps, MARGIN));
                        assert_eq!(all.last().unwrap().end(), whole - MARGIN);
                        for must in [Island::Pill, Island::Status, Island::Apps] {
                            assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
                        }
                    }
                }
                // Here is room enough, so the pill is in the middle and a panel at one end moves nobody.
                if edge.turn((w, h)).0 >= 1440.0 {
                    let rest = islands(&st, &sh, &mut ctx, None);
                    let middle = edge.turn(rest[1].1.center_point()).0;
                    assert!((middle - edge.turn((w, h)).0 / 2.0).abs() <= 1.0, "{edge:?}: {rest:?}");
                    let open = islands(&st, &sh, &mut ctx, Some((Island::Status, (384.0, 500.0))));
                    assert_eq!(open[..2], rest[..2]);
                }
            }
        }
    }
    #[test]
    fn islands_hide_in_every_row() {
        let sh = shared();
        for (w, edge, finish) in [2560.0, 1920.0, 1366.0, 1000.0].into_iter().flat_map(|w| [(w, Edge::Bottom, Finish::Curve), (w, Edge::Top, Finish::Capsule)]) {
            let (mut ctx, mut st) = screen(w, 1080.0);
            spread(&mut st);
            (st.cfg.bar.edge, st.cfg.bar.finish) = (edge, finish);
            let whole = islands(&st, &sh, &mut ctx, None);
            for how in [Rest::Summary, Rest::Detail] {
                st.cfg.bar.rest = st.cfg.bar.islands().map(|i| (i, how)).collect();
                let rest = standing(&st, &sh, &mut ctx, None, &stands(&st, &[]));
                let ends = (rest.rest[0].x, rest.rest.last().map(|p| p.x + p.w).unwrap());
                assert!(ends.0 == MARGIN && ends.1 <= w - MARGIN && ends.1 > w - MARGIN - 1.0, "{ends:?} on {w}");
                for (i, was) in &whole {
                    let one = standing(&st, &sh, &mut ctx, None, &stands(&st, &[(*i, Stand::Out)])).places;
                    let at = |i: Island| one.iter().find(|p| p.0 == i).unwrap().1;
                    let r = at(*i);
                    assert_eq!((r.w, r.h), (was.w, was.h));
                    assert!(r.x >= MARGIN && r.right() <= w - MARGIN, "{i:?} {r:?} on {w}");
                    let whole: Vec<_> = one.iter().filter(|p| p.1.h != HIGH).collect();
                    assert!(whole.windows(2).all(|p| p[0].1.right() + GAP <= p[1].1.x + 0.5), "{i:?} {one:?} on {w}");
                    // The corner is still theirs.
                    if *i == Island::Apps {
                        assert_eq!(r.x, MARGIN);
                    }
                }
            }
        }
    }
    #[test]
    fn what_is_clicked_stays_longer_than_what_is_read() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1000.0, 900.0);
        spread(&mut st);
        let v = islands(&st, &sh, &mut ctx, None);
        let on = |i| v.iter().any(|x| x.0 == i);
        assert!(on(Island::ShowDesktop) && !on(Island::Cpu), "{v:?}");
    }
    #[test]
    fn an_open_panel_stays_where_it_is_when_its_row_grows() {
        let sh = shared();
        for right in [false, true] {
            let (mut ctx, mut st) = screen(1920.0, 1080.0);
            if right {
                spread(&mut st);
            }
            let open = Some((Island::Status, (384.0, 500.0)));
            let was = islands(&st, &sh, &mut ctx, open);
            let x = was.iter().find(|p| p.0 == Island::Status).unwrap().1.x;
            st.cfg.bar.put(Island::Network, Some(if right { Zone::Right } else { Zone::Middle }));
            let mut now = islands(&st, &sh, &mut ctx, open);
            hold(&st, ctx, &mut now, Island::Status, x, |_| false);
            assert_eq!(now.iter().find(|p| p.0 == Island::Status).unwrap().1.x, x);
            assert!(now.windows(2).all(|p| p[0].1.right() + GAP <= p[1].1.x + 0.01), "{now:?}");
        }
    }
    #[test]
    fn a_full_bar_gives_up_widgets_before_apps() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        st.cfg.bar.order = Island::ALL.iter().copied().filter(|i| *i != Island::Music).collect();
        st.cfg.bar.right.retain(|i| *i != Island::Notifications);
        for (edge, w) in Edge::ALL.iter().flat_map(|e| [1920.0, 1366.0, 1080.0, 800.0].map(|w| (*e, w))) {
            st.cfg.bar.edge = edge;
            let size = edge.turn((w, 900.0));
            let mut ctx = screen(size.0, size.1).0;
            let v = islands(&st, &sh, &mut ctx, None);
            for must in [Island::Pill, Island::Status, Island::Apps] {
                assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
            }
            let (first, last) = (edge.seat(size, v[0].1), edge.seat(size, v[v.len() - 1].1));
            assert!(first.at >= MARGIN && (first.at - (w - last.end())).abs() <= 1.0, "{first:?} {last:?} on {w}");
        }
    }
    #[test]
    fn long_menus_fit_small_screens() {
        use crate::state::Menu;
        let sh = shared();
        // The second one is a notebook of 1366×768 at 150 %.
        for (w, h) in [(1920.0, 1080.0), (911.0, 512.0), (800.0, 600.0)] {
            let (mut ctx, mut st) = screen(w, h);
            for (edge, what) in [Edge::Top, Edge::Bottom].into_iter().flat_map(|e| [Menu::System, Menu::Language, Menu::Island(Island::Apps), Menu::Island(Island::Music)].map(|m| (e, What::Menu(m))))
            {
                st.cfg.bar.edge = edge;
                let apps = islands(&st, &sh, &mut ctx, None).into_iter().find(|i| i.0 == Island::Apps).unwrap().1;
                let (x, y) = start(&st, &sh, ctx).unwrap();
                assert!(rect(apps.x, apps.y, bar::SLOT + 10.0, apps.h).contains(x, y));
                let r = at(&st, ctx, None, x, y, crate::views::size(&st, &sh, ctx, &what));
                assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= MARGIN && r.bottom() <= h - MARGIN, "{what:?} {r:?} on {w}x{h}");
                assert!(r.y >= apps.bottom() || r.bottom() <= apps.y, "{what:?} {r:?} covers {apps:?}");
            }
            // By itself it has one line more, the way back. It is on the screen wherever that is.
            for anchor in Anchor::ALL {
                st.cfg.bar.places = [(Island::Apps, Place { anchor, x: 0.0, y: 0.0 })].into();
                let (x, y) = start(&st, &sh, ctx).unwrap();
                let own = whole(&st, &sh, ctx, Island::Apps);
                let r = at(&st, ctx, Some((Island::Apps, own)), x, y, crate::views::size(&st, &sh, ctx, &What::Menu(Menu::Island(Island::Apps))));
                assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= MARGIN && r.bottom() <= h - MARGIN, "{anchor:?} {r:?} on {w}x{h}");
            }
        }
    }
    #[test]
    fn an_open_widget_survives_a_tighter_bar() {
        let sh = shared();
        for i in [Island::Cpu, Island::Ai, Island::Wallpaper] {
            let (mut ctx, mut st) = screen(1920.0, 1080.0);
            st.cfg.bar.order = vec![Island::Apps, Island::Pill, i, Island::Status];
            let row = islands(&st, &sh, &mut ctx, None);
            // Just too narrow for the button at rest.
            let margin = st.cfg.bar.distance;
            ctx.w = row.last().unwrap().1.right() - row[0].1.x + 2.0 * margin - 1.0;
            assert!(no_room(&st, &sh, ctx).contains(&i));
            let size = crate::views::widgets::size(&st, ctx, &What::Widget(i));
            let open = islands(&st, &sh, &mut ctx, Some((i, size)));
            let panel = open.iter().find(|p| p.0 == i).unwrap().1;
            assert_eq!((panel.w, panel.h), size);
            assert!(panel.x >= margin && panel.right() <= ctx.w - margin);
        }
    }
    #[test]
    fn moved_settings_stay_on_the_screen() {
        let (ctx, _) = screen(1366.0, 768.0);
        let (r, by) = aside(ctx, (880.0, 620.0), (0.0, 0.0));
        assert_eq!((r, by), (middle(ctx, (880.0, 620.0)), (0.0, 0.0)));
        let (r, by) = aside(ctx, (880.0, 620.0), (5000.0, -5000.0));
        assert_eq!((r.right(), r.y), (ctx.w - MARGIN, MARGIN));
        assert_eq!(aside(ctx, (880.0, 620.0), by).0, r, "it is remembered as far as it got");
    }
    #[test]
    fn titles_stand_next_to_the_icons_while_there_is_room() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        (st.cfg.bar.several, st.cfg.bar.titles) = (smooth_core::config::Several::Apart, true);
        let mut wide = |n: isize, on| {
            st.tasks = vec![smooth_core::tasks::Task { id: "a".into(), windows: (1..=n).collect(), pinned: true }];
            st.cfg.bar.titles = on;
            let all = islands(&st, &sh, &mut ctx, None);
            (all.iter().find(|i| i.0 == Island::Apps).unwrap().1.w, ctx.apps)
        };
        assert_eq!((wide(3, true).0 - wide(3, false).0, wide(3, true).1), (390.0, 3));
        assert!(wide(9, true).0 > wide(9, false).0 + 300.0, "narrower ones");
        assert_eq!(wide(16, true), wide(16, false), "too many to read any");
    }
    #[test]
    fn knows_when_there_are_more_apps() {
        let sh = shared();
        let (ctx, mut st) = screen(1366.0, 768.0);
        let task = |n: usize| smooth_core::tasks::Task { id: n.to_string(), windows: vec![n as isize], pinned: false };
        st.tasks = (1..40).map(task).collect();
        assert!(more_apps(&st, &sh, ctx));
        // Their windows were closed while the panel with the rest was open.
        st.tasks.truncate(4);
        assert!(!more_apps(&st, &sh, ctx));
    }
    #[test]
    fn panels_follow_their_island() {
        let sh = shared();
        let (mut ctx, st) = screen(1920.0, 1080.0);
        let open = islands(&st, &sh, &mut ctx, Some((Island::Pill, (640.0, 615.0))));
        let rest = islands(&st, &sh, &mut ctx, None);
        let at = |places: &[(Island, Rect)], i| places.iter().find(|p| p.0 == i).unwrap().1;
        for (what, i) in [(What::Weather, Island::Status), (What::Widget(Island::Cpu), Island::Cpu)] {
            let (old, new) = (at(&open, i), at(&rest, i));
            assert_ne!(old, new, "an open panel moves its neighbours");
            assert_eq!(anchored(&what, old, &rest), new);
            assert_eq!(anchored(&what, old, &[]), old);
        }
        let button = rect(902.0, 1033.0, 36.0, 32.0);
        assert_eq!(anchored(&What::Widget(Island::Apps), button, &rest), button);
    }

    #[test]
    fn panels_and_menus_stay_on_the_screen() {
        let (ctx, mut st) = screen(1366.0, 768.0);
        let screen = (ctx.w, ctx.h);
        for edge in Edge::ALL.iter().copied() {
            st.cfg.bar.edge = edge;
            for part in [0.0, 0.5, 1.0] {
                let along = edge.turn(screen).0 * part;
                let button = edge.place(screen, Seat { at: along, len: 40.0, off: 8.0, deep: 40.0 });
                let r = above(&st, ctx, None, button, (400.0, 600.0), 10.0);
                assert!(on_screen(ctx, r) && edge.seat(screen, r).off >= 58.0, "{edge:?}: {r:?} at {button:?}");
                let point = edge.place(screen, Seat { at: along, off: 1.0, ..Default::default() });
                let r = at(&st, ctx, None, point.x, point.y, (200.0, 300.0));
                assert!(on_screen(ctx, r) && edge.seat(screen, r).off >= strip(&st), "{edge:?}: {r:?} at {point:?}");
                // Away from the bar it is where the pointer is.
                assert!(on_screen(ctx, at(&st, ctx, None, 1366.0 * part, 384.0, (200.0, 300.0))));
            }
        }
    }
    #[test]
    fn what_the_pill_of_an_upright_bar_tells_moves_nobody() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for edge in [Edge::Left, Edge::Right] {
                for place in [Zone::Left, Zone::Middle, Zone::Right] {
                    let (mut ctx, mut st) = screen(w, h);
                    spread(&mut st);
                    st.cfg.bar.put(Island::Pill, Some(place));
                    st.cfg.bar.edge = edge;
                    let rest = islands(&st, &sh, &mut ctx, None);
                    st.volume_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
                    let told = islands(&st, &sh, &mut ctx, None);
                    let pill = |v: &[(Island, Rect)]| v.iter().find(|i| i.0 == Island::Pill).unwrap().1;
                    let others = |v: &[(Island, Rect)]| v.iter().filter(|i| i.0 != Island::Pill).copied().collect::<Vec<_>>();
                    assert_eq!(others(&told), others(&rest), "{edge:?} {place:?}");
                    let (short, long) = (edge.seat((w, h), pill(&rest)), edge.seat((w, h), pill(&told)));
                    assert!(long.deep > 150.0 && short.deep == bar::PILL_H && long.off == short.off, "{short:?} {long:?}");
                    assert!((long.middle() - short.middle()).abs() <= 1.0 && others(&told).iter().all(|o| apart(o.1, pill(&told))), "{edge:?} {place:?}");
                    // Where a panel is open in that place it says less, and still nobody moves.
                    st.no_place.set(Some(ctx.monitor));
                    let kept = islands(&st, &sh, &mut ctx, None);
                    assert_eq!((others(&kept), pill(&kept).w), (others(&rest), bar::PILL_H));
                }
            }
        }
    }
    #[test]
    fn a_pill_without_a_place_tells_beside_an_upright_bar() {
        let sh = shared();
        for edge in [Edge::Left, Edge::Right] {
            let (mut ctx, mut st) = screen(1920.0, 1080.0);
            (st.cfg.bar.edge, st.cfg.pill.at_rest) = (edge, AtRest::Nothing);
            let rest = islands(&st, &sh, &mut ctx, None);
            assert!(rest.iter().all(|i| i.0 != Island::Pill));
            st.volume_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
            let told = islands(&st, &sh, &mut ctx, None);
            assert_eq!(told[..rest.len()], rest[..]);
            let pill = told.last().unwrap();
            assert!(pill.0 == Island::Pill && on_screen(ctx, pill.1) && rest.iter().all(|o| apart(o.1, pill.1)), "{told:?}");
        }
    }
    #[test]
    fn the_music_hangs_in_the_middle_of_the_upper_edge_and_opens_downwards() {
        let (sh, (ctx, mut st)) = (shared(), screen(1366.0, 768.0));
        let closed = super::apart(&st, ctx, Island::Music, Stand::Out, (260.0, bar::H));
        for r in [closed, super::apart(&st, ctx, Island::Music, Stand::Out, (400.0, 170.0)), super::apart(&st, ctx, Island::Music, Stand::Detail, (96.0, 4.0))] {
            assert!(r.y == 0.0 && (r.cx() - ctx.w / 2.0).abs() <= 0.5, "{r:?}");
        }
        assert_eq!(to_the_edge(&st, &sh, ctx, &What::Island(Island::Music), closed), None);
        // A tip and a menu do not cover the island, and the rest of the screen is as it was without music.
        let (tip, low) = ((120.0, 30.0), rect(600.0, 720.0, 40.0, 40.0));
        let was = (above(&st, ctx, None, low, tip, 8.0), at(&st, ctx, None, 700.0, 740.0, (200.0, 300.0)), at(&st, ctx, None, 700.0, 300.0, (200.0, 300.0)));
        st.track = Some(crate::state::tests::song(true));
        assert!(above(&st, ctx, Some(Island::Music), closed, tip, 8.0).y >= closed.bottom());
        assert!(at(&st, ctx, Some((Island::Music, closed)), 700.0, 20.0, (200.0, 300.0)).y >= closed.bottom());
        assert_eq!((above(&st, ctx, None, low, tip, 8.0), at(&st, ctx, None, 700.0, 740.0, (200.0, 300.0)), at(&st, ctx, None, 700.0, 300.0, (200.0, 300.0))), was);
    }
    #[test]
    fn a_full_load_moves_nothing() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.order = vec![Island::Memory, Island::Cpu, Island::Disk, Island::Status, Island::Pill];
        st.cfg.bar.disk = DiskShows::Activity;
        let mut row = |percent: u8| {
            let v = percent as f32 / 100.0;
            st.stats = Stats { cpu: v, mem_used: percent as u64, mem_total: 100, disks: vec![Disk { busy: v, ..Default::default() }], ..Default::default() };
            st.battery = Some(Battery { percent, charging: false, plugged: true, saver: false, minutes: None });
            islands(&st, &sh, &mut ctx, None)
        };
        let before = row(99);
        assert_eq!(before.len(), 5);
        assert_eq!(row(100), before);
    }
    #[test]
    fn menu_follows_an_island_when_a_panel_closes() {
        let sh = shared();
        for order in [[Island::Status, Island::Pill, Island::Apps], [Island::Apps, Island::Pill, Island::Status]] {
            let (mut ctx, mut st) = screen(2560.0, 1440.0);
            st.cfg.bar.order = order.to_vec();
            let open = islands(&st, &sh, &mut ctx, Some((Island::Pill, (640.0, 615.0))));
            let rest = islands(&st, &sh, &mut ctx, None);
            let old = open.iter().find(|(i, _)| *i == Island::Apps).unwrap().1;
            let new = rest.iter().find(|(i, _)| *i == Island::Apps).unwrap().1;
            assert_ne!(old.x, new.x);
            assert_eq!(follow_island(Edge::Bottom, (old.x + 24.0, 1400.0), old, new), (new.x + 24.0, 1400.0));
            assert_eq!(follow_island(Edge::Bottom, (new.x + 24.0, 1400.0), new, new), (new.x + 24.0, 1400.0));
            let (old, new) = (rect(8.0, 100.0, 40.0, 90.0), rect(8.0, 300.0, 40.0, 90.0));
            assert_eq!(follow_island(Edge::Left, (20.0, 130.0), old, new), (20.0, 330.0), "up and down on an upright bar");
        }
    }
    #[test]
    fn what_finds_no_room_is_told() {
        let sh = shared();
        let (ctx, mut st) = screen(2560.0, 1440.0);
        st.cfg.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(no_room(&st, &sh, ctx), [], "an empty group of tray icons does not count");
        st.cfg.bar.order = Island::ALL.to_vec();
        let lost = no_room(&st, &sh, screen(800.0, 600.0).0);
        assert!(lost.contains(&Island::Github) && lost.iter().all(|i| !i.fixed() && *i != Island::Tray), "{lost:?}");
    }
    #[test]
    fn the_bar_keeps_its_distance() {
        let sh = shared();
        for distance in [0.0, 8.0, 24.0] {
            let (mut ctx, mut st) = screen(1920.0, 1080.0);
            st.cfg.bar.arrange(smooth_core::config::Layout::Windows);
            st.cfg.bar.distance = distance;
            for edge in Edge::ALL.iter().copied() {
                st.cfg.bar.edge = edge;
                let v = islands(&st, &sh, &mut ctx, None);
                let seat = |r: Rect| edge.seat((ctx.w, ctx.h), r);
                let pill = seat(v.iter().find(|i| i.0 == Island::Pill).unwrap().1);
                let last = edge.turn((ctx.w, ctx.h)).0 - seat(v[v.len() - 1].1).end();
                assert_eq!((pill.off, seat(v[0].1).at, last), (distance, distance, distance), "{edge:?}");
                assert_eq!(strip(&st) - pill.far(), 4.0, "the windows end just above it");
                // Summaries go along, all of them on their own nearer to the edge, and a detail stays on it. An upright bar has none.
                st.cfg.bar.rest = st.cfg.bar.islands().map(|i| (i, if smooth_core::stand::has_summary(i) { Rest::Summary } else { Rest::Detail })).collect();
                if !edge.upright() {
                    let low = off(&st, ctx, Island::Pill, Stand::Summary);
                    // On one strip of glass there is as much room on both sides of them, to half a point.
                    let above = st.cfg.bar.strip(strip(&st)) - low - BRIEF;
                    assert!((low - above - 2.0 * sink(&st.cfg.bar)).abs() <= 1.0);
                    assert_eq!(low, (distance * 0.625).round());
                    assert!(st.cfg.bar.strip(strip(&st)) >= low + BRIEF + 4.0 && off(&st, ctx, Island::Pill, Stand::Afloat) == NEAR);
                } else {
                    assert_eq!(st.cfg.bar.strip(strip(&st)), strip(&st));
                }
                st.cfg.bar.rest.clear();
            }
        }
    }
    const ALONE: [Island; 4] = [Island::Cpu, Island::Status, Island::Pill, Island::Apps];
    /// Every place an island can be told to, on some screens, with the bar at every edge.
    fn everywhere(mut f: impl FnMut(&mut State, Ctx, Place)) {
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (1000.0, 700.0), (1080.0, 1920.0)] {
            for (edge, distance) in Edge::ALL.iter().flat_map(|e| [0.0, 8.0].map(|d| (*e, d))) {
                for (anchor, (x, y)) in Anchor::ALL.into_iter().flat_map(|a| [(0.0, 0.0), (70.0, 40.0), (5000.0, 5000.0)].map(|by| (a, by))) {
                    let (ctx, mut st) = screen(w, h);
                    (st.cfg.bar.edge, st.cfg.bar.distance) = (edge, distance);
                    f(&mut st, ctx, Place { anchor, x, y });
                }
            }
        }
    }
    #[test]
    fn an_island_by_itself_is_on_the_screen_and_clear_of_the_bar_wherever_it_stands() {
        let sh = shared();
        everywhere(|st, ctx, place| {
            let row = islands(st, &sh, &mut ctx.clone(), None);
            for i in ALONE {
                st.cfg.bar.places = [(i, place)].into();
                let (edge, screen) = (st.cfg.bar.edge, (ctx.w, ctx.h));
                let mut c = ctx;
                let rest = islands(st, &sh, &mut c, None);
                assert!(rest.len() + 1 >= row.len() && rest.iter().all(|p| p.0 != i), "the others close up");
                let all = all_apart(st, &sh, c, None, &Stands::default()).0;
                let [(k, r)] = all[..] else { panic!("{all:?}") };
                assert!(k == i && r.x >= 0.0 && r.y >= 0.0 && r.right() <= ctx.w && r.bottom() <= ctx.h, "{i:?} {place:?}: {r:?}");
                // Further away than where it would become one of the row again.
                let beside = edge.seat(screen, r).off - (st.cfg.bar.distance + bar::PILL_H);
                assert!(beside > place::DOCK - 3.5, "{i:?} {place:?} {edge:?}: {r:?}");
                assert_eq!(whole(st, &sh, c, i), r);
                assert_eq!(st.cfg.bar.strip(strip(st)), strip(st));
            }
        });
    }
    #[test]
    fn what_opens_out_of_it_lies_over_all_of_it() {
        let sh = shared();
        everywhere(|st, ctx, place| {
            for i in ALONE {
                st.cfg.bar.places = [(i, place)].into();
                // Beside one that is upright it opens as beside the column.
                assert_eq!(crate::overlay::floats(st, &What::Widget(i)), i != Island::Apps && st.cfg.bar.edge_of(i).upright());
                st.cfg.bar.set_turns(i, false);
                let closed = whole(st, &sh, ctx, i);
                for (w, h) in [(456.0_f32, 188.0_f32), (384.0, 500.0), (640.0, ctx.h - 24.0)] {
                    let s = (w.max(closed.w + 2.0), h);
                    let r = all_apart(st, &sh, ctx, Some((i, s)), &Stands::default()).0[0].1;
                    assert_eq!((r.w, r.h), s);
                    assert!(r.x <= closed.x && r.y <= closed.y && r.right() >= closed.right() && r.bottom() >= closed.bottom(), "{i:?} {place:?}: {closed:?} {r:?}");
                    assert!(r.x >= 0.0 && r.right() <= ctx.w && r.y >= 0.0 && r.bottom() <= ctx.h, "{i:?} {place:?}: {r:?}");
                }
            }
        });
    }
    #[test]
    fn a_tip_and_a_menu_and_what_floats_are_beside_it() {
        let sh = shared();
        everywhere(|st, ctx, place| {
            for i in ALONE {
                st.cfg.bar.places = [(i, place)].into();
                let r = whole(st, &sh, ctx, i);
                let tip = above(st, ctx, Some(i), r, (180.0, 30.0), 9.0);
                assert!(on_screen(ctx, tip) && apart(tip, r), "{i:?} {place:?}: {r:?} {tip:?}");
                for (x, y) in [(r.x + 1.0, r.y + 1.0), r.center_point(), (r.right() - 1.0, r.bottom() - 1.0)] {
                    let menu = at(st, ctx, Some((i, r)), x, y, (240.0, 280.0));
                    assert!(on_screen(ctx, menu) && apart(menu, r), "{i:?} {place:?}: {r:?} {menu:?}");
                }
                let panel = popover_apart(st, ctx, i, r, r, (456.0, 300.0));
                assert!(on_screen(ctx, panel) && apart(panel, r), "{i:?} {place:?}: {r:?} {panel:?}");
                assert!(on_screen(ctx, popover_apart(st, ctx, i, r, r, (456.0, 3000.0))));
            }
        });
    }
    #[test]
    fn a_row_can_be_empty() {
        let sh = shared();
        for (w, edge) in [1920.0, 1000.0].into_iter().flat_map(|w| Edge::ALL.iter().map(move |e| (w, *e))) {
            let (mut ctx, mut st) = screen(w, 900.0);
            st.tasks = (0..12).map(|i| smooth_core::tasks::Task { id: i.to_string(), pinned: true, ..Default::default() }).collect();
            st.cfg.bar.edge = edge;
            let all: Vec<_> = st.cfg.bar.islands().collect();
            st.cfg.bar.places = all.iter().zip(Anchor::ALL.into_iter().cycle()).map(|(i, anchor)| (*i, Place { anchor, x: 0.0, y: 0.0 })).collect();
            let row = standing(&st, &sh, &mut ctx, None, &Stands::default());
            assert!(row.places.is_empty() && row.rest.is_empty() && row.runs.is_empty());
            assert_eq!(st.cfg.bar.strip(strip(&st)), 0.0, "windows get the edge back");
            assert!(ctx.apps >= 12 && !more_apps(&st, &sh, ctx) && no_room(&st, &sh, ctx).is_empty());
            // All of them are there but the tray, the notifications and the call, which have nothing to show, and the way to Start is known.
            let there = all_apart(&st, &sh, ctx, None, &Stands::default()).0;
            assert_eq!(there.len(), all.iter().filter(|i| !matches!(i, Island::Tray | Island::Notifications | Island::Call)).count());
            let apps = there.iter().find(|p| p.0 == Island::Apps).unwrap().1;
            let at = start(&st, &sh, ctx).unwrap();
            assert!(apps.contains(at.0, at.1));
        }
    }
    #[test]
    fn at_an_edge_it_hides_there_and_elsewhere_only_gets_smaller() {
        let (sh, (ctx, mut st)) = (shared(), screen(1920.0, 1080.0));
        let i = Island::Cpu;
        st.cfg.bar.set_turns(i, false);
        for (finish, bar) in Finish::ALL.iter().flat_map(|f| Edge::ALL.iter().map(move |e| (*f, *e))) {
            (st.cfg.bar.finish, st.cfg.bar.edge) = (finish, bar);
            for (anchor, by) in Anchor::ALL.into_iter().flat_map(|a| [(0.0, 0.0), (300.0, 0.0), (0.0, 200.0), (300.0, 200.0)].map(|by| (a, by))) {
                st.cfg.bar.places = [(i, Place { anchor, x: by.0, y: by.1 })].into();
                for (rest, how) in [(Rest::Summary, Stand::Summary), (Rest::Detail, Stand::Detail)] {
                    st.cfg.bar.rest = [(i, rest)].into();
                    let stands = Stands { now: [(i, if st.cfg.bar.hangs(i).is_none() { Stand::Summary } else { how })].into(), ..Default::default() };
                    let (places, marks) = all_apart(&st, &sh, ctx, None, &stands);
                    let (r, closed) = (places[0].1, whole(&st, &sh, ctx, i));
                    if let Some(edge) = st.cfg.bar.hangs(i) {
                        // It is at its edge, whichever that is, and has its middle where that of the island is, or begins or ends with it.
                        let (s, c) = (edge.seat((ctx.w, ctx.h), r), edge.seat((ctx.w, ctx.h), closed));
                        assert_eq!((joint(&st, i), s.off), (Joint::Small(edge), if how == Stand::Detail { 0.0 } else { 5.0 }), "{anchor:?} {by:?}");
                        assert!([s.at - c.at, s.middle() - c.middle(), s.end() - c.end()].iter().any(|d| d.abs() <= 1.0), "{anchor:?} {by:?} {r:?} {closed:?}");
                        assert_eq!(marks.len(), (how == Stand::Detail) as usize);
                        if how == Stand::Detail {
                            let m = edge.seat((ctx.w, ctx.h), marks[0].1);
                            assert_eq!(((s.len, s.deep), (m.len, m.deep, m.off)), ((LONG, HIGH), (bar::LINE.0, bar::LINE.1, 0.0)));
                            assert!((m.middle() - s.middle()).abs() <= 1.0);
                            // All of it calls the island, and goes on belonging to it when that is out and shorter.
                            assert_eq!(its_detail(&st, ctx, i, how), Some(r));
                            let float = edge.seat((ctx.w, ctx.h), its_detail(&st, ctx, i, Stand::Afloat).unwrap());
                            assert_eq!((float.at, float.len, float.off, float.deep), (s.at, LONG, 0.0, NEAR + HIGH));
                        }
                    } else {
                        // In the middle of the screen there is nothing, nor where the bar is in between.
                        assert_eq!((joint(&st, i), marks.len()), (Joint::Plain, 0), "{anchor:?}");
                        assert!(r.h == BRIEF && r.x >= closed.x && r.right() <= closed.right() && r.y >= closed.y && r.bottom() <= closed.bottom(), "{anchor:?} {r:?} {closed:?}");
                        assert_eq!(to_the_edge(&st, &sh, ctx, &What::Brief(i), r), None);
                    }
                }
            }
        }
    }
    /// All that can stand by itself, with more of it than usual.
    fn full(st: &mut State) {
        st.tasks = (0..40).map(|i| smooth_core::tasks::Task { id: i.to_string(), pinned: true, ..Default::default() }).collect();
        st.track = Some(crate::state::tests::song(true));
        for n in 0..30 {
            let mut icon = smooth_platform::tray::Icon::default();
            icon.pin_key = format!("app:chat:{n}");
            icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
            st.cfg.bar.toggle_tray_pin(&icon.pin_key);
            st.tray.push(icon);
        }
    }
    #[test]
    fn at_the_side_it_stands_upright_on_the_edge_and_fits() {
        let sh = shared();
        everywhere(|st, ctx, place| {
            full(st);
            for (finish, color, i) in Finish::ALL.iter().flat_map(|f| MusicColor::ALL.iter().flat_map(move |c| Island::ALL.iter().map(move |i| (*f, *c, *i)))) {
                (st.cfg.bar.finish, st.cfg.bar.music_color, st.cfg.bar.places) = (finish, color, [(i, place)].into());
                let edge = st.cfg.bar.edge_of(i);
                if !edge.upright() {
                    continue;
                }
                let mut c = ctx;
                islands(st, &sh, &mut c, None);
                let (r, screen) = (whole(st, &sh, c, i), (ctx.w, ctx.h));
                let (s, black) = (edge.seat(screen, r), i == Island::Music && color == MusicColor::Black);
                let floats = finish == Finish::Capsule && !black;
                assert_eq!(s.deep, if i == Island::Pill { bar::PILL_H } else { bar::H }, "{i:?}");
                assert_eq!(s.off, if floats { st.cfg.bar.distance + (bar::PILL_H - s.deep) / 2.0 } else { 0.0 }, "{i:?}");
                assert!(r.y >= 0.0 && r.bottom() <= ctx.h && s.len > 20.0, "{i:?} {place:?} {r:?}");
                // It is clear of the bar with its soft ends too.
                let bar = st.cfg.bar.edge.seat(screen, r).off - st.cfg.bar.distance - bar::PILL_H;
                assert!(bar >= END, "{i:?} {place:?} {r:?}");
                let solid = if black { Solid::Black } else { Solid::Mark };
                assert_eq!(joint(st, i), if floats { [Joint::Plain, Joint::Small(edge)][st.cfg.bar.shrinks(i) as usize] } else { Joint::Joined(edge, solid) }, "{i:?}");
                // The mark and the summary are at the same place of the same edge, and the summary is no wider than the island.
                for (how, size) in [(Stand::Detail, (HIGH, LONG)), (Stand::Summary, crate::views::brief::size(st, &sh, c, i))] {
                    let m = edge.seat(screen, super::apart(st, c, i, how, size));
                    assert!(m.off == if how == Stand::Detail || !floats { 0.0 } else { st.cfg.bar.lower() } && m.deep <= s.deep, "{i:?} {how:?} {m:?}");
                    assert!([m.at - s.at, m.middle() - s.middle(), m.end() - s.end()].iter().any(|d| d.abs() <= 1.0), "{i:?} {place:?} {m:?} {s:?}");
                }
            }
        });
    }
    #[test]
    fn an_empty_tray_at_the_side_is_not_there() {
        let sh = shared();
        everywhere(|st, ctx, place| {
            st.cfg.bar.show(Island::Tray, true);
            (st.cfg.bar.places, st.tray) = ([(Island::Tray, place)].into(), vec![]);
            assert!(all_apart(st, &sh, ctx, None, &Stands::default()).0.is_empty(), "{place:?}");
        });
    }
    #[test]
    fn beside_an_upright_one_its_panels_open_into_the_screen() {
        let sh = shared();
        everywhere(|st, ctx, place| {
            for (i, what) in [(Island::Cpu, What::Widget(Island::Cpu)), (Island::Music, What::Music), (Island::Pill, What::Home), (Island::Status, What::Calendar)] {
                st.cfg.bar.places = [(i, place)].into();
                let edge = st.cfg.bar.edge_of(i);
                if !edge.upright() || i == Island::Music && !st.cfg.bar.has(i) {
                    continue;
                }
                st.track = Some(crate::state::tests::song(true));
                // The pill has something to tell, but not where its panel is.
                st.volume_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
                assert!(st.pill_lies(ctx.monitor) == st.cfg.bar.edge_of(Island::Pill).upright());
                let from = whole(st, &sh, ctx, i);
                let panel = crate::overlay::Panel { what, monitor: ctx.monitor, from, owner: None };
                assert!(crate::overlay::floats(st, &panel.what));
                crate::overlay::arrange(st, &sh, &mut ctx.clone(), Some(&panel), None, &Stands::default());
                let r = crate::overlay::place_of(st, &sh, ctx, &panel);
                let is = whole(st, &sh, ctx, i);
                assert!(on_screen(ctx, r) && apart(r, is), "{i:?} {place:?} {r:?} {is:?}");
                assert!(to_the_edge(st, &sh, ctx, &panel.what, r).is_none(), "what is between is the island");
                assert!(edge.seat((ctx.w, ctx.h), r).off >= edge.seat((ctx.w, ctx.h), is).far() + 10.0, "{r:?} {is:?}");
                (st.volume_until, st.no_place) = (None, Default::default());
            }
        });
    }
    #[test]
    fn a_pill_that_lies_down_at_the_side_stays_under_the_pointer() {
        let sh = shared();
        everywhere(|st, ctx, place| {
            st.cfg.bar.places = [(Island::Pill, place)].into();
            let edge = st.cfg.bar.edge_of(Island::Pill);
            if !edge.upright() {
                return;
            }
            let up = whole(st, &sh, ctx, Island::Pill);
            st.volume_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
            let lies = whole(st, &sh, ctx, Island::Pill);
            assert!(lies.w > up.w && lies.h == bar::PILL_H && lies.x >= 0.0 && lies.right() <= ctx.w, "{lies:?}");
            assert_eq!(edge.seat((ctx.w, ctx.h), lies).off, edge.seat((ctx.w, ctx.h), up).off);
            let all = to_the_edge(st, &sh, ctx, &What::Island(Island::Pill), lies).unwrap();
            assert!(all.x <= up.x && all.right() >= up.right() && all.y <= up.y && all.bottom() >= up.bottom(), "{place:?} {all:?} {up:?}");
        });
    }
    #[test]
    fn in_a_corner_beside_the_bar_the_side_is_left() {
        let (_, mut st) = screen(1920.0, 1080.0);
        let corner = |anchor| Place { anchor, x: 0.0, y: 0.0 };
        for (bar, anchor, hangs) in [
            (Edge::Bottom, Anchor::BottomRight, Some(Edge::Right)),
            (Edge::Bottom, Anchor::TopRight, Some(Edge::Top)),
            (Edge::Top, Anchor::TopLeft, Some(Edge::Left)),
            (Edge::Left, Anchor::TopLeft, Some(Edge::Top)),
            // Right beside the bar in the middle of its edge there is none.
            (Edge::Right, Anchor::Right, None),
        ] {
            (st.cfg.bar.edge, st.cfg.bar.places) = (bar, [(Island::Cpu, corner(anchor))].into());
            assert_eq!(st.cfg.bar.hangs(Island::Cpu), hangs, "{bar:?} {anchor:?}");
        }
    }
    #[test]
    fn the_strip_to_the_edge_is_beside_what_is_at_the_side() {
        let sh = shared();
        everywhere(|st, ctx, place| {
            st.cfg.bar.places = [(Island::Cpu, place)].into();
            let (r, edge) = (whole(st, &sh, ctx, Island::Cpu), st.cfg.bar.hangs(Island::Cpu));
            let strip = to_the_edge(st, &sh, ctx, &What::Island(Island::Cpu), r);
            let Some(edge) = edge.filter(|_| lift(st, ctx, Island::Cpu, r) > 0.0) else { return assert_eq!(strip, None) };
            let (s, r) = (edge.seat((ctx.w, ctx.h), strip.unwrap()), edge.seat((ctx.w, ctx.h), r));
            assert!(s.off == 0.0 && s.at <= r.at && s.end() >= r.end() && s.far() >= r.off, "{place:?} {s:?} {r:?}");
        });
    }
    /// Taken from wherever it is and held at a point of the screen, as the shell does it: where it is held, and where it then stands.
    fn carry(st: &mut State, sh: &Shared, ctx: Ctx, i: Island, to: &[(f32, f32)]) -> (Rect, Rect) {
        use smooth_core::arrange::Slot;
        use smooth_core::drag::Drag;
        let before = st.cfg.bar.arrangement();
        let from = islands(st, sh, &mut ctx.clone(), None).into_iter().find(|p| p.0 == i).map_or_else(|| whole(st, sh, ctx, i), |p| p.1);
        let ground = Ground::new(st, sh, ctx, i);
        assert_eq!(st.cfg.bar.arrangement(), before, "it is only looked at");
        let mut drag = Drag::press(before.at(i).unwrap(), from, from.center_point(), st.cfg.bar.edge_of(i));
        let mut at = Rect::default();
        for p in to {
            let slot = |_| if i == Island::Music { Slot::Top } else { before.behind(i, 1, &[], 0) };
            let h = drag.moved(*p, ground.sizes, &ground.around(), slot).unwrap();
            st.cfg.bar.set_arrangement(before.with(i, h.at));
            at = h.rect;
        }
        (at, whole(st, sh, ctx, i))
    }
    #[test]
    fn taking_an_island_changes_nothing_yet_and_the_music_has_one_way_home() {
        let sh = shared();
        for (edge, i) in Edge::ALL.iter().flat_map(|e| [Island::Music, Island::Cpu, Island::Pill].map(|i| (*e, i))) {
            let (ctx, mut st) = screen(1920.0, 1080.0);
            st.cfg.bar.edge = edge;
            let spot = Place { anchor: Anchor::Right, x: 0.0, y: 0.0 };
            for places in [vec![], vec![(Island::Cpu, spot)], vec![(i, spot)]] {
                st.cfg.bar.places = places.into_iter().collect();
                let was = st.cfg.clone();
                let ground = Ground::new(&mut st, &sh, ctx, i);
                assert!(st.cfg == was, "{i:?} {edge:?}");
                // Where the bar is at the upper edge the pill has the music.
                assert_eq!(ground.around().docks.len(), (i != Island::Music || edge != Edge::Top) as usize, "{i:?} {edge:?}");
            }
        }
        // Until it comes loose the music goes along its edge, and never off it.
        let (ctx, st) = screen(1920.0, 1080.0);
        let r = whole(&st, &sh, ctx, Island::Music);
        let to = held(&st, ctx, Island::Music, r, r.offset(20.0, 15.0));
        assert_eq!((to.x, to.y), (r.x + 20.0, r.y));
    }
    #[test]
    fn it_stands_where_it_was_held() {
        let sh = shared();
        for (i, turns) in ALONE.into_iter().chain([Island::Music]).flat_map(|i| [(i, true), (i, false)]) {
            everywhere(|st, ctx, place| {
                st.cfg.bar.set_turns(i, turns);
                if place.x > 100.0 || i == Island::Music && st.cfg.bar.edge == Edge::Top {
                    return;
                }
                st.cfg.bar.music_top = true;
                st.track = (i == Island::Music).then(|| crate::state::tests::song(true));
                let ground = Ground::new(st, &sh, ctx, i);
                assert_eq!(ground.sides.is_empty(), !turns, "one that is to lie is caught by no side");
                let size = ground.sizes[1];
                let to = place.lay(size, free(st, ctx)).center_point();
                let (held, stands) = carry(st, &sh, ctx, i, &[(ctx.w / 2.0 + 200.0, ctx.h / 2.0), to]);
                assert_eq!(held.w <= bar::PILL_H, st.cfg.bar.edge_of(i).upright(), "{i:?} {place:?} {held:?}");
                if !st.cfg.bar.places.contains_key(&i) {
                    // In the middle of the upper edge the music is at home.
                    assert!(i == Island::Music && place.anchor == Anchor::Top, "{i:?} {place:?}");
                    return;
                }
                // The pill is a little higher, what hangs on an edge reaches it, and no pixel is cut in two.
                let most = st.cfg.bar.distance + 3.51;
                assert!((stands.cx() - held.cx()).abs() <= 1.0 && (stands.cy() - held.cy()).abs() <= most, "{i:?} {place:?} {held:?} {stands:?}");
                // Back at the bar it is one of the row, and nothing of the way is left.
                let edge = st.cfg.bar.edge;
                let line = edge.place((ctx.w, ctx.h), Seat { at: edge.turn((ctx.w, ctx.h)).0 / 2.0, off: st.cfg.bar.distance + 20.0, ..Default::default() }).center_point();
                let home = if i == Island::Music { (ctx.w / 2.0, 23.0) } else { line };
                let was = st.cfg.bar.arrangement();
                carry(st, &sh, ctx, i, &[(ctx.w / 2.0 + 200.0, ctx.h / 2.0), home]);
                assert!(!st.cfg.bar.places.contains_key(&i), "{i:?} {place:?}");
                assert_eq!(st.cfg.bar.arrangement(), smooth_core::arrange::Arrangement { free: Default::default(), ..was });
            });
        }
    }
    #[test]
    fn one_of_the_row_goes_along_it_with_the_hand() {
        let sh = shared();
        for (edge, w) in Edge::ALL.iter().flat_map(|e| [1920.0, 1000.0].map(|w| (*e, w))) {
            let (ctx, mut st) = screen(w, 900.0);
            st.cfg.bar.edge = edge;
            let r = islands(&st, &sh, &mut ctx.clone(), None).into_iter().find(|p| p.0 == Island::Status).unwrap().1;
            assert_eq!(held(&st, ctx, Island::Status, r, r), r);
            // Pulled out a little it follows, and it never leaves the screen.
            let (x, y) = edge.inward(20.0);
            assert_eq!(held(&st, ctx, Island::Status, r, r.offset(x, y)), r.offset(x, y));
            let far = edge.slide(r, 5000.0);
            let h = held(&st, ctx, Island::Status, r, far);
            assert_eq!(edge.seat((ctx.w, ctx.h), h).end(), edge.turn((ctx.w, ctx.h)).0);
        }
    }
}
