//! Where the islands of one screen go.
use crate::state::{State, What};
use crate::ui::Ctx;
use crate::views::{bar, brief};
use smooth_compose::painter::Shared;
use smooth_compose::Sides;
use smooth_core::config::{Edge, Island};
use smooth_core::layout::{fit_apps, grow, row, widen, Item, Placed};
use smooth_core::stand::{room, runs, slices, Rest, Run, Stand, BRIEF, BRIEF_NEAR, END, NEAR};
use smooth_core::{rect, Rect};
use std::cmp::Ordering;
use std::collections::BTreeMap;

pub const GAP: f32 = 8.0;
pub const MARGIN: f32 = 8.0;
/// The strip kept free for the bar.
pub const STRIP: f32 = bar::PILL_H + MARGIN * 2.0 - 4.0;

/// What the glass of an island has to do with the edge of the screen. It keeps that for good, so another one means other glass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Joint {
    /// Nothing. It is never small.
    Plain,
    /// It hangs there and is black, as a part of the frame.
    Black,
    /// It hangs there and is glass like the others.
    Edge,
    /// It floats, but can be so small that it needs an outline.
    Near,
}
impl Joint {
    pub fn hangs(self) -> bool {
        matches!(self, Joint::Black | Joint::Edge)
    }
}
pub fn joint(st: &State, i: Island, s: Stand) -> Joint {
    let bar = &st.cfg.bar;
    match () {
        _ if bar.black(i) => Joint::Black,
        _ if !bar.shrinks(i) => Joint::Plain,
        _ if bar.form(i).joins(s) => Joint::Edge,
        _ => Joint::Near,
    }
}
/// How far an island is from the edge.
fn off(st: &State, i: Island, s: Stand) -> f32 {
    match s {
        _ if joint(st, i, s).hangs() => 0.0,
        Stand::Detail => NEAR,
        Stand::Summary => BRIEF_NEAR,
        // All of them have their middle on one line.
        Stand::Out | Stand::Away => MARGIN + (bar::PILL_H - if i == Island::Pill { bar::PILL_H } else { bar::H }) / 2.0,
    }
}
/// Where an island goes that begins at `x` and is so large. Whatever it is, it grows away from the edge.
pub fn stands_at(st: &State, ctx: Ctx, i: Island, s: Stand, x: f32, (w, h): (f32, f32)) -> Rect {
    let off = off(st, i, s);
    rect(x, if st.cfg.bar.edge_of(i) == Edge::Bottom { ctx.h - off - h } else { off }, w, h)
}
/// How much there is between something and the edge it belongs to.
fn lift(st: &State, ctx: Ctx, i: Island, r: Rect) -> f32 {
    // Beyond the point the numbers are not exact.
    let d = if st.cfg.bar.edge_of(i) == Edge::Bottom { ctx.h - r.bottom() } else { r.y };
    if d < 0.5 {
        0.0
    } else {
        d
    }
}

/// What the glass of the islands has to know of each other: those that lie on one curve are one piece, and soft ends stop where the
/// next one begins.
pub fn sides(st: &State, ctx: Ctx, places: &[(Island, Rect)]) -> Vec<Sides> {
    let of = |(i, a): &(Island, Rect)| {
        let mut s = Sides::FREE;
        for (o, b) in places.iter().filter(|p| p.0 != *i && st.cfg.bar.edge_of(p.0) == st.cfg.bar.edge_of(*i)) {
            let (n, gap) = if b.cx() < a.cx() { (0, a.x - b.right()) } else { (1, b.x - a.right()) };
            match lift(st, ctx, *o, *b) {
                _ if gap == 0.0 && (a.y, a.h) == (b.y, b.h) => s.shared[n] = true,
                // Both have an end there.
                0.0 => s.room[n] = s.room[n].min(gap.max(0.0) / 2.0),
                up => s.most = s.most.min(room(gap, up)),
            }
        }
        s
    };
    places.iter().map(of).collect()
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
            Stand::Detail => What::Line(i),
            _ => What::Island(i),
        }
    }
}

/// Where everything of the row goes.
pub struct Row {
    pub places: Vec<(Island, Rect)>,
    /// The row while nothing is out or open.
    pub rest: Vec<Placed<Island>>,
    /// The details, each with the islands that share it and come out together.
    pub runs: Vec<Run<Island>>,
}

/// Places in units of the interface, on a screen of `w`×`h` such units, with every island out. Fills in `ctx.apps`.
/// `grown`: an island that has turned into a panel of that size; the others make room for it.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    standing(st, sh, ctx, grown, &Stands::default()).places
}
/// The same, with each island as it stands.
pub fn standing(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>, stands: &Stands) -> Row {
    let order = &st.cfg.bar.order;
    let mid = order.iter().position(|i| *i == Island::Pill).unwrap_or(0);
    let mut items: Vec<_> = order.iter().map(|i| Item { kind: *i, w: if *i == Island::Apps { 0.0 } else { bar::size(st, sh, *ctx, *i).0 } }).collect();
    // Keep the user's position in the order even when all favourite apps are closed.
    items.retain(|i| i.kind != Island::Tray || i.w > 0.0);
    // The apps take what the others leave.
    let n = st.tasks_on(ctx.monitor).len();
    loop {
        let others: f32 = items.iter().filter(|i| i.kind != Island::Apps).map(|i| i.w + GAP).sum();
        let (least, room) = (10.0 + bar::SLOT, ctx.w - MARGIN * 2.0 - others);
        ctx.apps = fit_apps(n, bar::SLOT, least, room);
        if ctx.apps >= n.min(4) && room >= least {
            break;
        }
        // Too tight: apps matter more than the widgets, and those furthest from the pill go first.
        let far = |i: &Item<Island>| order.iter().position(|o| *o == i.kind).unwrap_or(mid).abs_diff(mid);
        let Some(out) = items.iter().filter(|i| !i.kind.fixed()).max_by_key(|i| far(i)).map(|i| i.kind) else { break };
        items.retain(|i| i.kind != out);
    }
    for i in items.iter_mut().filter(|i| i.kind == Island::Apps) {
        i.w = bar::size(st, sh, *ctx, Island::Apps).0;
    }
    // Everything fits when it is out. While it rests, a summary takes less, and what is only a curve keeps its place.
    let whole: Vec<_> = items.iter().map(|i| (i.kind, i.w)).collect();
    for i in items.iter_mut().filter(|i| st.cfg.bar.rest_of(i.kind) == Some(Rest::Summary)) {
        i.w = brief::size(st, sh, *ctx, i.kind).0;
    }
    // At the end of the row, the button for the desktop goes to the corner, where Windows has its own. The rest stays in the middle.
    let corner = items.pop_if(|i| i.kind == Island::ShowDesktop).map(|i| Placed { kind: i.kind, x: (ctx.w - MARGIN - i.w).floor(), w: i.w });
    let mut placed = row(&items, ctx.w, GAP);
    let corner = corner.filter(|c| {
        let room = placed.last().is_none_or(|p| p.x + p.w + GAP <= c.x);
        if !room {
            items.push(Item { kind: c.kind, w: c.w });
            placed = row(&items, ctx.w, GAP);
        }
        room
    });
    let rest: Vec<_> = placed.iter().copied().chain(corner).collect();
    let runs = runs(&rest, GAP, |i| if st.cfg.bar.shrinks(i) { stands.rest.get(&i).copied().unwrap_or(Stand::Out) } else { Stand::Out });
    // One that comes out of its summary needs more room than that.
    let open = |i: Island| grown.is_some_and(|g| g.0 == i);
    let out = |i: Island| st.cfg.bar.rest_of(i) == Some(Rest::Summary) && (stands.of(st, i) == Stand::Out || open(i));
    let right = corner.map_or(ctx.w - MARGIN, |c| c.x - GAP);
    placed = widen(&placed, |i| whole.iter().find(|w| w.0 == i && out(i)).map(|w| w.1), MARGIN, right);
    if let Some((i, s)) = grown {
        // A panel stays over its island, and one from the side opens away from the pill.
        let at = order.iter().position(|o| *o == i).unwrap_or(mid);
        let hold = match at.cmp(&mid) {
            Ordering::Less => 1.0,
            Ordering::Equal => 0.5,
            Ordering::Greater => 0.0,
        };
        placed = grow(&placed, i, s.0, hold, ctx.w, GAP, MARGIN);
    }
    // Like everything next to a panel, it leaves when there is no room for both.
    placed.extend(corner.filter(|c| placed.last().is_none_or(|p| p.x + p.w + GAP <= c.x)));
    let place = |p: Placed<Island>| {
        let (how, h) = match grown {
            Some((i, s)) if i == p.kind => (Stand::Out, s.1),
            _ if stands.of(st, p.kind) == Stand::Summary => (Stand::Summary, BRIEF),
            _ if p.kind == Island::Pill => (Stand::Out, bar::pill_height(st)),
            _ => (Stand::Out, bar::H),
        };
        (p.kind, stands_at(st, *ctx, p.kind, how, p.x, (p.w, h)))
    };
    // Neighbours that are details now lie on one, each on a part of it. With one of them out they are no neighbours any more.
    let small = |i: Island| stands.of(st, i) == Stand::Detail && !open(i);
    let mut places: Vec<_> = placed.iter().filter(|p| !small(p.kind)).map(|p| place(*p)).collect();
    for r in smooth_core::stand::runs(&rest, GAP, |i| if small(i) { Stand::Detail } else { Stand::Out }) {
        let form = st.cfg.bar.form(r.islands[0]);
        let (w, h) = bar::mark(form.detail);
        let x = (r.mark(form.mark().0, ctx.w) + if form.detail { END / 2.0 } else { 0.0 }).round();
        let parts = slices(w, r.islands.len());
        places.extend(r.islands.iter().zip(parts).map(|(i, (at, w))| (*i, stands_at(st, *ctx, *i, Stand::Detail, x + at, (w, h)))));
    }
    // What is painted later lies on top, so they stay in order.
    places.sort_by_key(|p| rest.iter().position(|r| r.kind == p.0));
    Row { places, rest, runs }
}

/// Where the island of the music goes, closed or open: in the middle of the upper edge. It grows downwards.
pub fn music(st: &State, ctx: Ctx, how: Stand, s: (f32, f32)) -> Rect {
    stands_at(st, ctx, Island::Music, how, ((ctx.w - s.0) / 2.0).round(), s)
}
/// The edge something at the height `y` hangs on; whatever opens there opens away from it.
pub fn edge_at(st: &State, y: f32) -> Edge {
    if st.music_shown() && y < STRIP {
        st.cfg.bar.edge_of(Island::Music)
    } else {
        st.cfg.bar.edge
    }
}
/// The middle of the Start button while nothing is open.
pub fn start(st: &State, sh: &Shared, mut ctx: Ctx) -> Option<(f32, f32)> {
    let (_, r) = islands(st, sh, &mut ctx, None).into_iter().find(|i| i.0 == Island::Apps)?;
    Some((r.x + 5.0 + bar::SLOT / 2.0, r.cy()))
}

/// The part between the middle of an island and the edge of the screen. It belongs to the island
/// too: the edge is easy to hit, and the pointer is there when it has called the bar. The button for the
/// desktop has all of its corner. What opens under dropped files keeps it, or they would leave as it opens, and so does the
/// player, which may have opened because the pointer rests there.
pub fn to_the_edge(st: &State, ctx: Ctx, what: &What, r: Rect) -> Option<Rect> {
    let owner = match what {
        What::Island(i) | What::Brief(i) | What::Line(i) => *i,
        What::Drop => Island::Pill,
        What::Music => Island::Music,
        _ => return None,
    };
    // What hangs on the edge reaches it as it is.
    if lift(st, ctx, owner, r) == 0.0 {
        return None;
    }
    let corner = *what == What::Island(Island::ShowDesktop) && r.right() > ctx.w - MARGIN - 1.0;
    let r = if corner { rect(r.x, r.y, ctx.w - r.x, r.h) } else { r };
    Some(match st.cfg.bar.edge_of(owner) {
        Edge::Bottom => rect(r.x, r.cy(), r.w, ctx.h - r.cy()),
        Edge::Top => rect(r.x, 0.0, r.w, r.cy()),
    })
}

/// Keep the whole row clear, even when a notification makes the pill taller.
pub fn popover(st: &State, ctx: Ctx, from: Rect, size: (f32, f32)) -> Rect {
    let inset = MARGIN + bar::pill_height(st) + 10.0;
    let w = size.0.min((ctx.w - 2.0 * MARGIN).max(1.0));
    let h = size.1.min((ctx.h - inset - MARGIN).max(1.0));
    let x = (from.cx() - w / 2.0).clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN));
    let y = if st.cfg.bar.edge == Edge::Bottom { ctx.h - inset - h } else { inset };
    rect(x, y, w, h)
}

/// A panel of size `s` that floats next to `from`, away from the edge.
pub fn above(st: &State, ctx: Ctx, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let x = (from.cx() - s.0 / 2.0).clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN));
    let bottom = ctx.h - MARGIN - bar::PILL_H;
    let y = match edge_at(st, from.y) {
        Edge::Bottom => from.y.min(bottom + 3.0) - gap - s.1,
        Edge::Top if st.music_shown() => from.bottom() + gap,
        Edge::Top => from.bottom().max(MARGIN + bar::PILL_H - 3.0) + gap,
    };
    rect(x, y.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
/// A menu at a point: beside the pointer, or next to the bar, never off the screen.
pub fn at(st: &State, ctx: Ctx, x: f32, y: f32, s: (f32, f32)) -> Rect {
    let edge = edge_at(st, y);
    if if edge == Edge::Bottom { y > ctx.h - STRIP } else { y < STRIP } {
        let line = match edge {
            Edge::Bottom => ctx.h - STRIP,
            Edge::Top if st.music_shown() && joint(st, Island::Music, Stand::Out).hangs() => bar::H,
            Edge::Top => STRIP,
        };
        return above(st, ctx, rect(x, line, 0.0, 0.0), s, 4.0);
    }
    let top = if y + s.1 > ctx.h - MARGIN { y - s.1 } else { y };
    rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), top.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    rect(((ctx.w - s.0) / 2.0).round(), ((ctx.h - s.1) / 2.0 - 12.0).max(MARGIN).round(), s.0, s.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_compose::Gfx;
    use smooth_core::config::{Finish, MusicColor};
    fn screen(w: f32, h: f32) -> (Ctx, State) {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        (Ctx { apps: 0, monitor: 0, w, h }, State::new(Default::default(), look))
    }
    fn shared() -> Shared {
        Gfx::fonts().unwrap()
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
                    sources: 1,
                });
                let note = smooth_platform::notify::Note { id: 1, app: "Mail".into(), aumid: String::new(), title: long.into(), body: long.into(), at: 0, face: None, link: None };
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
                    let (r, rest) = (to_the_edge(st, ctx, &What::Drop, r).unwrap(), to_the_edge(st, ctx, &What::Island(Island::Pill), rest).unwrap());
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
            Some(Rest::Detail) => Stand::Detail,
            _ => Stand::Out,
        };
        let rest: BTreeMap<_, _> = st.cfg.bar.order.iter().map(|i| (*i, how(i))).collect();
        let mut now = rest.clone();
        now.extend(but.iter().copied());
        Stands { now, rest }
    }
    fn hanging(st: &State, ctx: Ctx, r: Rect) -> bool {
        if st.cfg.bar.edge == Edge::Bottom {
            r.bottom() == ctx.h
        } else {
            r.y == 0.0
        }
    }
    #[test]
    fn neighbouring_details_are_one_and_the_rest_of_the_row_does_not_move() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        for (edge, finish) in [Edge::Bottom, Edge::Top].into_iter().flat_map(|e| Finish::ALL.iter().map(move |f| (e, *f))) {
            let joined = finish == Finish::Curve;
            (st.cfg.bar.edge, st.cfg.bar.finish) = (edge, finish);
            st.cfg.bar.rest.clear();
            let before = islands(&st, &sh, &mut ctx, None);
            for i in [Island::Memory, Island::Cpu, Island::Ai] {
                st.cfg.bar.rest.insert(i, Rest::Detail);
            }
            let row = standing(&st, &sh, &mut ctx, None, &stands(&st, &[]));
            let at = |i: Island| row.places.iter().find(|p| p.0 == i).unwrap().1;
            // Each has a part of it, and they do not lie on each other.
            let (mut a, mut b) = (at(Island::Memory), at(Island::Cpu));
            if a.x > b.x {
                std::mem::swap(&mut a, &mut b);
            }
            let (long, high) = bar::mark(joined);
            assert_eq!((a.right(), a.w + b.w, a.y, a.h, b.h), (b.x, long, b.y, high, high));
            assert_eq!((at(Island::Ai).w, at(Island::Ai).y), (long, a.y));
            assert_eq!(row.runs.len(), 2);
            for (i, r) in &before {
                if st.cfg.bar.hides(*i) {
                    let off = if edge == Edge::Bottom { ctx.h - at(*i).bottom() } else { at(*i).y };
                    assert_eq!(off, if joined { 0.0 } else { 5.0 });
                } else {
                    assert_eq!(at(*i), *r, "{i:?}");
                }
            }
            // One that is out has its place in the row again, but on the edge if it belongs there. The other has all of the
            // detail to itself.
            let row = standing(&st, &sh, &mut ctx, None, &stands(&st, &[(Island::Cpu, Stand::Out)]));
            let (cpu, was) = (row.places.iter().find(|p| p.0 == Island::Cpu).unwrap().1, before.iter().find(|p| p.0 == Island::Cpu).unwrap().1);
            assert!((cpu.x, cpu.w) == (was.x, was.w) && if joined { hanging(&st, ctx, cpu) } else { cpu == was }, "{cpu:?}");
            assert_eq!(row.places.iter().find(|p| p.0 == Island::Memory).unwrap().1.w, long);
            assert_eq!(row.runs.len(), 2, "they still belong together");
        }
    }
    /// Two that share a detail, one beside them that is out, one that never hides.
    #[test]
    fn soft_ends_stop_where_the_next_island_begins() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.order = vec![Island::Github, Island::Cpu, Island::Memory, Island::Status, Island::Pill, Island::Apps];
        for edge in [Edge::Bottom, Edge::Top] {
            (st.cfg.bar.edge, st.cfg.bar.finish) = (edge, Finish::Curve);
            st.cfg.bar.rest = [Island::Github, Island::Cpu, Island::Memory].map(|i| (i, Rest::Detail)).into();
            let row = |ctx: &mut Ctx, but: &[(Island, Stand)]| {
                let mut v = standing(&st, &sh, ctx, None, &stands(&st, but)).places;
                v.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
                let s = sides(&st, *ctx, &v);
                v.into_iter().zip(s).collect::<Vec<_>>()
            };
            let all = row(&mut ctx, &[]);
            let shared: Vec<_> = all.iter().filter(|x| st.cfg.bar.hides(x.0 .0)).map(|x| x.1.shared).collect();
            assert_eq!(shared, [[false, true], [true, true], [true, false]]);
            // All of them out: two of the curve have an end each in the gap between them.
            let out = row(&mut ctx, &[Island::Github, Island::Cpu, Island::Memory].map(|i| (i, Stand::Out)));
            for p in out.windows(2) {
                let ((a, b), gap) = ((&p[0], &p[1]), p[1].0 .1.x - p[0].0 .1.right());
                assert!(!a.1.shared[1] && !b.1.shared[0]);
                match (st.cfg.bar.hides(a.0 .0), st.cfg.bar.hides(b.0 .0)) {
                    (true, true) => assert!((a.1.room[1] - gap / 2.0).abs() < 0.01 && (b.1.room[0] - gap / 2.0).abs() < 0.01),
                    // The next one does not touch the edge, so only the height counts, and it is not less than the gap.
                    (true, false) => assert!(a.1.room[1] == f32::MAX && a.1.most > gap && a.1.most < 40.0, "{:?}", a.1),
                    (false, true) => assert!(b.1.room[0] == f32::MAX && b.1.most > gap && b.1.most < 40.0, "{:?}", b.1),
                    _ => {}
                }
            }
        }
    }
    #[test]
    fn glass_is_made_for_what_the_island_can_become() {
        let (_, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.rest.insert(Island::Cpu, Rest::Detail);
        for finish in Finish::ALL {
            st.cfg.bar.finish = *finish;
            let glass = if *finish == Finish::Curve { Joint::Edge } else { Joint::Near };
            for s in [Stand::Detail, Stand::Summary, Stand::Out, Stand::Away] {
                st.cfg.bar.music_color = MusicColor::Black;
                assert_eq!([Island::Cpu, Island::Pill, Island::Music].map(|i| joint(&st, i, s)), [glass, Joint::Plain, Joint::Black]);
                st.cfg.bar.music_color = MusicColor::Bar;
                assert_eq!(joint(&st, Island::Music, s), glass);
            }
        }
        assert!(Joint::Black.hangs() && Joint::Edge.hangs() && !Joint::Near.hangs() && !Joint::Plain.hangs());
    }
    #[test]
    fn a_capsule_is_called_at_the_very_edge() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.finish = Finish::Capsule;
        st.cfg.bar.music_color = MusicColor::Bar;
        st.cfg.bar.rest = [(Island::Cpu, Rest::Detail), (Island::Pill, Rest::Summary)].into();
        for edge in [Edge::Bottom, Edge::Top] {
            st.cfg.bar.edge = edge;
            let st_ = stands(&st, &[]);
            for (i, r) in standing(&st, &sh, &mut ctx, None, &st_).places {
                let t = to_the_edge(&st, ctx, &st_.what(&st, i), r).unwrap();
                // As wide as what is seen, so a click beside it is one for the window there.
                assert!((t.x, t.w) == (r.x, r.w) && hanging(&st, ctx, t) && t.h > r.h / 2.0, "{i:?} {t:?}");
            }
        }
        // The music has the same at the top, whether it is small or open.
        st.cfg.bar.edge = Edge::Bottom;
        for (what, how, s) in [(What::Line(Island::Music), Stand::Detail, (56.0, 6.0)), (What::Brief(Island::Music), Stand::Summary, (90.0, 27.0)), (What::Music, Stand::Out, (400.0, 170.0))] {
            let r = music(&st, ctx, how, s);
            let t = to_the_edge(&st, ctx, &what, r).unwrap();
            assert!(r.y > 0.0 && t.y == 0.0 && (t.x, t.w) == (r.x, r.w), "{r:?} {t:?}");
            st.cfg.bar.finish = Finish::Curve;
            let r = music(&st, ctx, how, s);
            assert!(r.y == 0.0 && to_the_edge(&st, ctx, &what, r).is_none());
            st.cfg.bar.finish = Finish::Capsule;
        }
    }
    #[test]
    fn summaries_lie_on_the_edge_and_make_room_for_the_one_that_comes_out() {
        let sh = shared();
        for (w, edge) in [1920.0, 1280.0, 1000.0].into_iter().flat_map(|w| [Edge::Bottom, Edge::Top].map(|e| (w, e))) {
            let (mut ctx, mut st) = screen(w, 1080.0);
            st.cfg.bar.edge = edge;
            st.cfg.bar.order.push(Island::ShowDesktop);
            for i in st.cfg.bar.order.clone().into_iter().filter(|i| *i != Island::ShowDesktop) {
                st.cfg.bar.rest.insert(i, Rest::Summary);
            }
            let rest = standing(&st, &sh, &mut ctx, None, &stands(&st, &[]));
            let apart = |v: &[(Island, Rect)]| {
                let on = v.iter().all(|(_, r)| r.x >= 0.0 && r.right() <= w);
                on && v.iter().enumerate().all(|(n, a)| v[n + 1..].iter().all(|b| a.1.right() + GAP <= b.1.x + 0.5 || b.1.right() + GAP <= a.1.x + 0.5))
            };
            assert!(apart(&rest.places) && rest.runs.is_empty());
            for (i, r) in rest.places.iter().filter(|p| p.0 != Island::ShowDesktop) {
                assert!(r.h == BRIEF && hanging(&st, ctx, *r), "{i:?}");
                let one = standing(&st, &sh, &mut ctx, None, &stands(&st, &[(*i, Stand::Out)]));
                assert!(apart(&one.places), "{i:?} on {w}");
                assert_eq!(one.rest, rest.rest, "what lies under it is asked for the place it rests in");
                let out = one.places.iter().find(|p| p.0 == *i).unwrap().1;
                assert!(out.w == bar::size(&st, &sh, ctx, *i).0 && out.h > r.h && hanging(&st, ctx, out), "{i:?} {out:?}");
                // Over a window it is a curve, in the middle of where it was.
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
    fn a_panel_grows_out_of_the_edge_when_its_island_hides() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        for (edge, how) in [Edge::Bottom, Edge::Top].into_iter().flat_map(|e| [Rest::Summary, Rest::Detail].map(|h| (e, h))) {
            st.cfg.bar.edge = edge;
            st.cfg.bar.rest.insert(Island::Pill, how);
            let row = standing(&st, &sh, &mut ctx, Some((Island::Pill, (500.0, 400.0))), &stands(&st, &[]));
            let r = row.places.iter().find(|p| p.0 == Island::Pill).unwrap().1;
            assert!((r.w, r.h) == (500.0, 400.0) && hanging(&st, ctx, r), "{r:?}");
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
        for i in 2..=30 {
            let mut other = st.tray[0].clone();
            other.pin_key = format!("app:chat:{i}");
            st.cfg.bar.toggle_tray_pin(&other.pin_key);
            st.tray.push(other);
        }
        let width = bar::size(&st, &sh, ctx, Island::Tray).0;
        assert!(width > 42.0 && width <= ctx.w * 0.2);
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
    fn popovers_clear_the_bar_on_both_edges() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (800.0, 600.0), (540.0, 960.0)] {
            let (mut ctx, mut st) = screen(w, h);
            for edge in [Edge::Bottom, Edge::Top] {
                st.cfg.bar.edge = edge;
                let row = islands(&st, &sh, &mut ctx, None);
                for (_, from) in &row {
                    for size in [(640.0, 740.0), (800.0, 478.0), (384.0, 500.0)] {
                        let r = popover(&st, ctx, *from, size);
                        assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= MARGIN && r.bottom() <= h - MARGIN, "{r:?} on {w}x{h}");
                        for (_, island) in &row {
                            match edge {
                                Edge::Bottom => assert!(r.bottom() + 10.0 <= island.y),
                                Edge::Top => assert!(r.y >= island.bottom() + 10.0),
                            }
                        }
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
        st.cfg.bar.order.push(Island::ShowDesktop);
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
        // Anywhere else, and without room to stand apart, it is one of the row.
        st.cfg.bar.order.rotate_right(1);
        let v = islands(&st, &sh, &mut ctx, None);
        assert_eq!((v[0].0, v[0].1.right() + GAP), (Island::ShowDesktop, v[1].1.x));
        st.cfg.bar.order.rotate_left(1);
        let w = before.last().unwrap().1.right() - before[0].1.x + 2.0 * MARGIN + GAP + bar::H;
        let v = islands(&st, &sh, &mut screen(w, 864.0).0, None);
        assert_eq!(v[v.len() - 2].1.right() + GAP, v[v.len() - 1].1.x);
    }
    #[test]
    fn a_full_bar_gives_up_widgets_before_apps() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        // One that may stand apart from the row has a test of its own.
        st.cfg.bar.order = Island::ALL.iter().copied().filter(|i| !matches!(i, Island::ShowDesktop | Island::Music)).collect();
        for w in [1920.0, 1366.0, 1080.0, 800.0] {
            let mut ctx = screen(w, 900.0).0;
            let v = islands(&st, &sh, &mut ctx, None);
            for must in [Island::Pill, Island::Status, Island::Apps] {
                assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
            }
            let (first, last) = (v[0].1, v[v.len() - 1].1);
            assert!(first.x >= MARGIN && (first.x - (w - last.right())).abs() <= 1.0, "{first:?} {last:?} on {w}");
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
                let r = at(&st, ctx, x, y, crate::views::size(&st, &sh, ctx, &what));
                assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= MARGIN && r.bottom() <= h - MARGIN, "{what:?} {r:?} on {w}x{h}");
                assert!(r.y >= apps.bottom() || r.bottom() <= apps.y, "{what:?} {r:?} covers {apps:?}");
            }
        }
    }
    #[test]
    fn panels_and_menus_stay_on_the_screen() {
        let (ctx, st) = screen(1366.0, 768.0);
        for x in [0.0, 700.0, 1366.0] {
            let r = above(&st, ctx, rect(x, 720.0, 40.0, 40.0), (400.0, 600.0), 10.0);
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() < 720.0);
            let r = at(&st, ctx, x, 767.0, (200.0, 300.0));
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h);
        }
    }
    #[test]
    fn the_music_hangs_in_the_middle_of_the_upper_edge_and_opens_downwards() {
        let (ctx, mut st) = screen(1366.0, 768.0);
        let closed = music(&st, ctx, Stand::Out, (260.0, bar::H));
        for r in [closed, music(&st, ctx, Stand::Out, (400.0, 170.0)), music(&st, ctx, Stand::Detail, (96.0, 4.0))] {
            assert!(r.y == 0.0 && (r.cx() - ctx.w / 2.0).abs() <= 0.5, "{r:?}");
        }
        assert_eq!(to_the_edge(&st, ctx, &What::Island(Island::Music), closed), None);
        // A tip and a menu do not cover the island, and the rest of the screen is as it was without music.
        let (tip, low) = ((120.0, 30.0), rect(600.0, 720.0, 40.0, 40.0));
        let was = (above(&st, ctx, low, tip, 8.0), at(&st, ctx, 700.0, 740.0, (200.0, 300.0)), at(&st, ctx, 700.0, 300.0, (200.0, 300.0)));
        st.track = Some(crate::state::tests::song(true));
        assert!(above(&st, ctx, closed, tip, 8.0).y >= closed.bottom());
        assert!(at(&st, ctx, 700.0, 20.0, (200.0, 300.0)).y >= closed.bottom());
        assert_eq!((above(&st, ctx, low, tip, 8.0), at(&st, ctx, 700.0, 740.0, (200.0, 300.0)), at(&st, ctx, 700.0, 300.0, (200.0, 300.0))), was);
    }
}
