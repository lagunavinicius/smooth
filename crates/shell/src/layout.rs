//! Where the islands of one screen go.
use crate::state::{State, What};
use crate::ui::Ctx;
use crate::views::{bar, brief};
use smooth_compose::painter::Shared;
use smooth_core::config::{Edge, Island};
use smooth_core::layout::{fit_apps, grow, row, widen, Item, Placed};
use smooth_core::stand::{runs, Rest, Run, Stand, BRIEF};
use smooth_core::{rect, Rect};
use std::cmp::Ordering;
use std::collections::BTreeMap;

pub const GAP: f32 = 8.0;
pub const MARGIN: f32 = 8.0;
/// The strip kept free for the bar.
pub const STRIP: f32 = bar::PILL_H + MARGIN * 2.0 - 4.0;

/// Is an island one with the edge of the screen, and black? The music is, and what shrinks to something there.
pub fn joined(st: &State, i: Island) -> bool {
    i == Island::Music || st.cfg.bar.hides(i)
}

/// How the islands of a screen look: now, and while nobody needs them. One that is not in there is out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stands {
    pub now: BTreeMap<Island, Stand>,
    pub rest: BTreeMap<Island, Stand>,
}
impl Stands {
    /// Out of sight an island stays what it was. That it has gone is not for the layout to know.
    fn of(&self, st: &State, i: Island) -> Stand {
        let known = self.now.get(&i).or(self.rest.get(&i)).copied().unwrap_or(Stand::Out);
        match known {
            Stand::Away => Stand::Out,
            // What is not joined to the edge has nothing to be small on.
            _ if !joined(st, i) => Stand::Out,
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
    /// The curves, each with the islands that share it.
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
    let runs = runs(&rest, GAP, |i| if joined(st, i) { stands.rest.get(&i).copied().unwrap_or(Stand::Out) } else { Stand::Out });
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
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    let line = if bottom { ctx.h - MARGIN - bar::PILL_H / 2.0 } else { MARGIN + bar::PILL_H / 2.0 };
    let hang = |i: Island, x: f32, (w, h): (f32, f32)| (i, rect(x, if bottom { ctx.h - h } else { 0.0 }, w, h));
    let place = |p: Placed<Island>| {
        let rest = if p.kind == Island::Pill { bar::PILL_H } else { bar::H };
        let h = match grown {
            Some((i, s)) if i == p.kind => s.1,
            _ if stands.of(st, p.kind) == Stand::Summary => BRIEF,
            _ if p.kind == Island::Pill => bar::pill_height(st),
            _ => bar::H,
        };
        if joined(st, p.kind) {
            return hang(p.kind, p.x, (p.w, h));
        }
        // Panels grow away from the edge.
        (p.kind, rect(p.x, if bottom { line + rest / 2.0 - h } else { line - rest / 2.0 }, p.w, h))
    };
    // Those that share a curve all lie on it: black on black is one shape, and they part when they come out.
    let curve = |p: &Placed<Island>| {
        let alone = Run { islands: vec![], x: p.x, w: p.w };
        let x = runs.iter().find(|r| r.islands.contains(&p.kind)).unwrap_or(&alone).curve(ctx.w);
        hang(p.kind, (x + smooth_core::stand::END / 2.0).round(), bar::LINE)
    };
    let small = |i: Island| stands.of(st, i) == Stand::Detail && !open(i);
    let places = rest.iter().filter_map(|p| if small(p.kind) { Some(curve(p)) } else { placed.iter().find(|q| q.kind == p.kind).map(|q| place(*q)) }).collect();
    Row { places, rest, runs }
}

/// Where the island of the music hangs, closed or open: in the middle of the upper edge, and part of it.
/// It grows downwards.
pub fn music(ctx: Ctx, s: (f32, f32)) -> Rect {
    rect(((ctx.w - s.0) / 2.0).round(), 0.0, s.0, s.1)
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
/// desktop has all of its corner. What opens under dropped files keeps it, or they would leave as it opens.
pub fn to_the_edge(st: &State, ctx: Ctx, what: &What, r: Rect) -> Option<Rect> {
    let owner = match what {
        What::Island(i) => *i,
        What::Drop => Island::Pill,
        _ => return None,
    };
    // What is joined to the edge reaches it as it is.
    if joined(st, owner) {
        return None;
    }
    let corner = *what == What::Island(Island::ShowDesktop) && r.right() > ctx.w - MARGIN - 1.0;
    let r = if corner { rect(r.x, r.y, ctx.w - r.x, r.h) } else { r };
    Some(match st.cfg.bar.edge {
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
            Edge::Top if st.music_shown() => bar::H,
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
    fn neighbouring_curves_are_one_and_the_rest_of_the_row_does_not_move() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        for edge in [Edge::Bottom, Edge::Top] {
            st.cfg.bar.edge = edge;
            st.cfg.bar.rest.clear();
            let before = islands(&st, &sh, &mut ctx, None);
            for i in [Island::Memory, Island::Cpu, Island::Ai] {
                st.cfg.bar.rest.insert(i, Rest::Detail);
            }
            let row = standing(&st, &sh, &mut ctx, None, &stands(&st, &[]));
            let at = |i: Island| row.places.iter().find(|p| p.0 == i).unwrap().1;
            assert_eq!(at(Island::Memory), at(Island::Cpu));
            assert_ne!(at(Island::Memory), at(Island::Ai));
            assert_eq!(row.runs.len(), 2);
            for (i, r) in &before {
                if st.cfg.bar.hides(*i) {
                    assert!((at(*i).w, at(*i).h) == bar::LINE && hanging(&st, ctx, at(*i)));
                } else {
                    assert_eq!(at(*i), *r, "{i:?}");
                }
            }
            // One that is out has its place in the row again, but on the edge.
            let row = standing(&st, &sh, &mut ctx, None, &stands(&st, &[(Island::Cpu, Stand::Out)]));
            let (cpu, was) = (row.places.iter().find(|p| p.0 == Island::Cpu).unwrap().1, before.iter().find(|p| p.0 == Island::Cpu).unwrap().1);
            assert!((cpu.x, cpu.w) == (was.x, was.w) && hanging(&st, ctx, cpu), "{cpu:?}");
            assert_eq!(row.runs.len(), 2, "they still belong together");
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
        let closed = music(ctx, (260.0, bar::H));
        for r in [closed, music(ctx, (400.0, 170.0)), music(ctx, (96.0, 4.0))] {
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
