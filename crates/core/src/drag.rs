//! An island on its way, from the press to the drop. It knows neither who calls it nor what a row is: whoever does says where
//! the bar is and which place there is the closest, and carries out what comes back.
//!
//! Nothing is changed by a drag that is going on. What is seen meanwhile is always the state before it with this one island put
//! somewhere else, so a drag that ends in any other way than by letting go leaves nothing behind.
use crate::config::Edge;
use crate::place::{loose, on_line, side, snap, within, Place, Snap, REACH};
use crate::{rect, Rect};

/// Pointer travel that turns a click into a drag.
pub const START: f32 = 9.0;

/// Where an island belongs: into a row, at a place that only the caller knows how to name, or anywhere on the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum At<S> {
    Row(S),
    Free(Place),
}

/// Where an island is one of the row again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dock {
    pub rect: Rect,
    /// Where those that stand there have their middle.
    pub line: f32,
}
impl Dock {
    /// The only place there is for one that belongs nowhere else. It is left by moving that far, and not only by getting all of the
    /// island out of it: so its sides are swapped.
    pub fn home(r: Rect) -> Dock {
        Dock { rect: rect(r.right(), r.bottom(), -r.w, -r.h), line: r.cy() }
    }
}

/// How it stands upright at the side of the screen, if it does so anywhere.
#[derive(Clone, Copy, Debug, Default)]
pub struct Turned<'a> {
    /// The sides that catch it.
    pub sides: &'a [Edge],
    pub size: (f32, f32),
    /// How far from the edge of the screen it is there.
    pub off: f32,
}

/// What is on the screen besides the island that is held, in units of the interface.
#[derive(Clone, Copy, Debug)]
pub struct Around<'a> {
    /// All of the screen, for one of the row.
    pub screen: Rect,
    /// Where free ones can be: the screen within its margins and without the bar.
    pub area: Rect,
    /// The bar from side to side, for on the way to its other end nothing may come loose; for one that hangs somewhere by itself
    /// its place there.
    pub docks: &'a [Dock],
    /// The bar is at the side of the screen, so that line runs from top to bottom.
    pub upright: bool,
    /// The edge of the bar. Nothing else can hang there.
    pub taken: Edge,
    pub turned: Turned<'a>,
    /// The other free islands.
    pub others: &'a [Rect],
}
/// So far from an edge an island does not hang on it, whatever draws it there.
const CLEAR: f32 = REACH + 1.0;
impl Around<'_> {
    /// Where one goes that lies. At the side it would stand upright, and it does so only when the pointer has come there. Until then it
    /// keeps clear of that.
    fn lay(&self, want: Rect) -> Snap {
        let all = snap(want, self.area, self.others);
        if !Place::of(all.to, self.area).edge(self.taken).is_some_and(|e| self.turned.sides.contains(&e)) {
            return all;
        }
        let [left, right] = [Edge::Left, Edge::Right].map(|e| if self.turned.sides.contains(&e) { CLEAR } else { 0.0 });
        let clear = rect(self.area.x + left, self.area.y, self.area.w - left - right, self.area.h);
        let near = snap(within(want, clear), self.area, self.others);
        let to = within(near.to, clear);
        Snap { to, lines: (near.lines.0.filter(|_| to.x == near.to.x), near.lines.1) }
    }
    /// Where one goes that has been caught by a side: along that, and not into the corner of an edge it would hang on instead.
    /// Returns its place among the free ones too.
    fn stand(&self, e: Edge, want: Rect) -> (Snap, Place) {
        let near = snap(want, self.area, self.others);
        let [up, down] = [Edge::Top, Edge::Bottom].map(|e| if self.taken == e { 0.0 } else { CLEAR });
        let to = within(near.to, rect(self.area.x, self.area.y + up, self.area.w, self.area.h - up - down));
        let at = |from: f32, to_: f32| if e == Edge::Left { from } else { to_ - to.w };
        let place = Place::of(rect(at(self.area.x, self.area.right()), to.y, to.w, to.h), self.area);
        let shown = rect(at(self.screen.x + self.turned.off, self.screen.right() - self.turned.off), to.y, to.w, to.h);
        (Snap { to: shown, lines: (None, near.lines.1.filter(|_| to.y == near.to.y)) }, place)
    }
}

/// How things are while the island is held.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held<S> {
    /// Where it is shown.
    pub rect: Rect,
    /// Where it goes when it is let go now.
    pub at: At<S>,
    /// The lines that have caught it, to be drawn.
    pub lines: (Option<f32>, Option<f32>),
    /// How far it has just jumped on its own, besides what the pointer did. Whoever shows that as a movement and not at once
    /// starts from so much less, and never lags behind the hand.
    pub leap: (f32, f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End<S> {
    /// It was never moved.
    Click,
    Put(At<S>),
}

/// What keeps the island in one direction, and where; nothing while it simply follows.
type Grip = (Option<f32>, Option<f32>);

#[derive(Clone, Debug, PartialEq)]
pub struct Drag<S> {
    from: At<S>,
    press: (f32, f32),
    /// Which point of the island is held, as a share of its size: that can change on the way. When it stands upright what was on the
    /// left is at the top, so this is about the island as it lies.
    hold: (f32, f32),
    /// The side of the screen that has it.
    side: Option<Edge>,
    now: Option<(Held<S>, Grip, (f32, f32))>,
}

impl<S: Copy + PartialEq> Drag<S> {
    /// The button went down at `at` on an island that stands at `r`. `edge`: the one it belongs to.
    pub fn press(from: At<S>, r: Rect, at: (f32, f32), edge: Edge) -> Self {
        let share = |at: f32, from: f32, len: f32| ((at - from) / len.max(1.0)).clamp(0.0, 1.0);
        let side = Some(edge).filter(|e| e.upright() && matches!(from, At::Free(_)));
        Drag { from, press: at, hold: edge.turn((share(at.0, r.x, r.w), share(at.1, r.y, r.h))), side, now: None }
    }
    /// Where it was taken, to leave a trace there.
    pub fn from(&self) -> At<S> {
        self.from
    }
    pub fn now(&self) -> Option<&Held<S>> {
        self.now.as_ref().map(|n| &n.0)
    }
    /// The pointer is at `at`. `sizes`: how large the island is as one of the row, and by itself. `slot` says which place in the rows is
    /// the closest to one that is held there. Nothing comes back as long as it may still be a click.
    pub fn moved(&mut self, at: (f32, f32), sizes: [(f32, f32); 2], around: &Around, slot: impl FnOnce(Rect) -> S) -> Option<Held<S>> {
        if self.now.is_none() && (at.0 - self.press.0).hypot(at.1 - self.press.1) <= START {
            return None;
        }
        // All that is decided comes from where the pointer wants it, never from where it was drawn to.
        let hold = self.hold;
        let wanted = |size: (f32, f32), upright: bool| {
            let (x, y) = if upright { (hold.1, hold.0) } else { hold };
            rect(at.0 - size.0 * x, at.1 - size.1 * y, size.0, size.1)
        };
        let was_free = matches!(self.now.as_ref().map_or(self.from, |n| n.0.at), At::Free(_));
        // One that stands upright counts as if it lay, or it would reach the bar by having turned.
        let looks = wanted(sizes[was_free as usize], !was_free && around.upright);
        let free = around.docks.iter().all(|d| loose(was_free, looks, d.rect));
        let other = [Edge::Top, Edge::Bottom].into_iter().filter(|e| *e != around.taken);
        self.side = around.turned.sides.iter().copied().filter(|_| free).find(|e| side(self.side, *e, at, around.screen, other.clone()));
        let want = match self.side {
            Some(_) => wanted(around.turned.size, true),
            None => wanted(sizes[free as usize], !free && around.upright),
        };
        let (to, at, lines, grip) = if let Some(e) = self.side {
            let (Snap { to, lines }, place) = around.stand(e, want);
            (to, At::Free(place), lines, (Some(to.x), lines.1.map(|_| to.y)))
        } else if free {
            let Snap { to, lines } = around.lay(want);
            (to, At::Free(Place::of(to, around.area)), lines, (lines.0.map(|_| to.x), lines.1.map(|_| to.y)))
        } else {
            // Along the row it goes with the hand. Only a pull away from its line shows that it can leave it.
            let across = |r: &Rect| if around.upright { r.cx() } else { r.cy() };
            let far = |d: &f32| (d - across(&want)).abs();
            let line = around.docks.iter().map(|d| d.line).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or_default();
            let to = on_line(want, around.screen, line, around.upright);
            let kept = (across(&to) - line).abs() < 0.01;
            let grip = if around.upright { (kept.then_some(to.x), None) } else { (None, kept.then_some(to.y)) };
            (to, At::Row(slot(want)), (None, None), grip)
        };
        let off = (to.x - want.x, to.y - want.y);
        let leap = self.now.as_ref().map_or((0.0, 0.0), |(_, before, was)| {
            let one = |now: Option<f32>, before: Option<f32>, d: f32| if now == before { 0.0 } else { d };
            (one(grip.0, before.0, off.0 - was.0), one(grip.1, before.1, off.1 - was.1))
        });
        let held = Held { rect: to, at, lines, leap };
        self.now = Some((held, grip, off));
        Some(held)
    }
    /// The button is up.
    pub fn drop(self) -> End<S> {
        self.now.map_or(End::Click, |n| End::Put(n.0.at))
    }
    /// It is over without having been let go: with Esc, another button, because the pointer was taken away or the screen has
    /// changed. Nothing is to be put anywhere, and it is no click either. Says whether anything has to be put back.
    pub fn cancel(self) -> bool {
        self.now.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::Anchor;

    const SCREENS: [(f32, f32); 4] = [(1920.0, 1080.0), (1366.0, 768.0), (1000.0, 900.0), (1080.0, 1920.0)];
    const SIZE: (f32, f32) = (140.0, 40.0);
    type D = Drag<i32>;

    /// A screen with the bar at one of its edges.
    #[derive(Clone, Copy)]
    struct Desk {
        screen: Rect,
        area: Rect,
        bar: [Rect; 1],
        docks: [Dock; 1],
    }
    fn dock(r: Rect) -> Dock {
        Dock { rect: r, line: r.cy() }
    }
    fn desks() -> Vec<Desk> {
        // Between the bar and the free ones there is a little more than what takes them back into it.
        let desk = |(w, h): (f32, f32), y: f32| {
            let from = if y < 100.0 { y + 46.0 + 17.0 } else { 8.0 };
            let to = if y < 100.0 { h - 8.0 } else { y - 17.0 };
            Desk { screen: rect(0.0, 0.0, w, h), area: rect(8.0, from, w - 16.0, to - from), bar: [rect(0.0, y, w, 46.0)], docks: [dock(rect(0.0, y, w, 46.0))] }
        };
        SCREENS.into_iter().flat_map(|s| [desk(s, s.1 - 54.0), desk(s, 8.0)]).collect()
    }
    impl Desk {
        fn around<'a>(&'a self, others: &'a [Rect]) -> Around<'a> {
            Around { screen: self.screen, area: self.area, docks: &self.docks, upright: false, taken: if self.top() { Edge::Top } else { Edge::Bottom }, turned: Turned::default(), others }
        }
        fn top(&self) -> bool {
            self.bar[0].y < 100.0
        }
        /// An island in the row there, and one that begins so far from the bar.
        fn in_row(&self, x: f32) -> Rect {
            rect(x, self.bar[0].cy() - SIZE.1 / 2.0, SIZE.0, SIZE.1)
        }
        fn off(&self, x: f32, gap: f32) -> Rect {
            rect(x, if self.top() { self.bar[0].bottom() + gap } else { self.bar[0].y - gap - SIZE.1 }, SIZE.0, SIZE.1)
        }
    }
    /// The number of the hundred it is held over.
    fn slot(r: Rect) -> i32 {
        (r.cx() / 100.0) as i32
    }
    fn at(r: Rect) -> (f32, f32) {
        (r.x + 30.0, r.y + 10.0)
    }
    /// Taken at that point of it from the row.
    fn taken(d: &Desk, x: f32) -> D {
        let r = d.in_row(x);
        Drag::press(At::Row(slot(r)), r, at(r), Edge::Bottom)
    }

    #[test]
    fn a_click_is_none_until_the_hand_has_moved() {
        let d = desks()[0];
        let mut drag = taken(&d, 400.0);
        let from = at(d.in_row(400.0));
        for (x, y) in [(0.0, 0.0), (9.0, 0.0), (-6.0, 6.0), (0.0, -9.0)] {
            assert_eq!(drag.moved((from.0 + x, from.1 + y), [SIZE; 2], &d.around(&[]), slot), None);
        }
        assert_eq!(drag.clone().drop(), End::Click);
        assert!(!drag.clone().cancel());
        assert!(drag.moved((from.0 + 9.5, from.1), [SIZE; 2], &d.around(&[]), slot).is_some());
        // Back at the beginning it is still a drag.
        assert!(drag.moved(from, [SIZE; 2], &d.around(&[]), slot).is_some());
        assert_eq!(drag.drop(), End::Put(At::Row(4)));
    }
    #[test]
    fn along_the_bar_it_only_changes_places() {
        for d in desks() {
            let mut drag = taken(&d, 300.0);
            let mut x = 320.0;
            while x < d.area.right() - SIZE.0 {
                // The hand is never quite steady.
                let want = d.in_row(x).offset(0.0, (x / 7.0).sin() * 11.0);
                let h = drag.moved(at(want), [SIZE; 2], &d.around(&[rect(500.0, 300.0, 90.0, 40.0)]), slot).unwrap();
                assert_eq!((h.at, h.lines, h.leap), (At::Row(slot(want)), (None, None), (0.0, 0.0)));
                assert_eq!((h.rect.x, h.rect.cy()), (want.x, d.bar[0].cy()));
                x += 13.0;
            }
        }
    }
    #[test]
    fn it_comes_loose_later_than_it_docks() {
        for d in desks() {
            let free = |drag: &mut D, gap: f32| matches!(drag.moved(at(d.off(300.0, gap)), [SIZE; 2], &d.around(&[]), slot).unwrap().at, At::Free(_));
            let mut drag = taken(&d, 300.0);
            assert_eq!([12.0, 17.0, 31.5, 32.5, 17.0, 15.5, 31.5, 33.0].map(|g| free(&mut drag, g)), [false, false, false, true, true, false, false, true]);
            // One that was free is so from the beginning.
            let from = d.off(300.0, 20.0);
            let mut drag = Drag::press(At::Free(Place::of(from, d.area)), from, at(from), Edge::Top);
            assert!(free(&mut drag, 32.0) && free(&mut drag, 17.0) && !free(&mut drag, 15.0));
        }
    }
    #[test]
    fn all_nine_anchors_can_be_reached_from_the_row_and_left_again() {
        for d in desks() {
            for (n, anchor) in Anchor::ALL.into_iter().enumerate() {
                // The hand goes a little past it, or stops just before.
                for (x, y) in [(-7.0, -7.0), (6.0, 9.0), (0.0, 0.0)] {
                    // Any closer to the bar it would be one of its rows.
                    let at_the_bar = n / 3 == if d.top() { 0 } else { 2 };
                    let miss = (x, if at_the_bar && (y > 0.0) != d.top() { -y } else { y });
                    let place = Place { anchor, x: 0.0, y: 0.0 };
                    let there = place.lay(SIZE, d.area);
                    let mut drag = taken(&d, 300.0);
                    let middle = rect(d.area.cx(), d.area.cy(), SIZE.0, SIZE.1);
                    drag.moved(at(middle), [SIZE; 2], &d.around(&[]), slot);
                    let h = drag.moved(at(there.offset(miss.0, miss.1)), [SIZE; 2], &d.around(&[]), slot).unwrap();
                    // The three at the bar are beside that, far enough from it to be taken again without going back.
                    if at_the_bar {
                        assert!(loose(true, h.rect, d.bar[0]), "{anchor:?} {h:?}");
                    }
                    assert_eq!((h.at, h.rect), (At::Free(place), there), "{miss:?}");
                    assert!(h.lines.0.is_some() && h.lines.1.is_some());
                    // Taken from there it is loose at once, and back in the row it is one of that.
                    let mut again = Drag::press(h.at, h.rect, at(h.rect), Edge::Top);
                    assert!(matches!(again.moved((d.area.cx(), d.area.cy()), [SIZE; 2], &d.around(&[]), slot).unwrap().at, At::Free(_)));
                    assert!(matches!(again.moved(at(d.in_row(700.0)), [SIZE; 2], &d.around(&[]), slot).unwrap().at, At::Row(7)));
                    assert_eq!(again.drop(), End::Put(At::Row(7)));
                }
            }
        }
    }
    #[test]
    fn however_it_is_interrupted_nothing_is_put_anywhere() {
        for d in desks() {
            let others = [rect(400.0, 300.0, 200.0, 40.0)];
            let way = [d.in_row(300.0), d.in_row(600.0), d.off(600.0, 25.0), d.off(600.0, 60.0), d.off(300.0, 200.0), rect(404.0, 347.0, SIZE.0, SIZE.1), d.in_row(200.0)];
            for from in [At::Row(3), At::Free(Place::of(way[4], d.area))] {
                let start = if from == At::Row(3) { way[0] } else { way[4] };
                for stop in 0..=way.len() {
                    let mut drag: D = Drag::press(from, start, at(start), Edge::Bottom);
                    for r in &way[..stop] {
                        drag.moved(at(*r), [SIZE; 2], &d.around(&others), slot);
                    }
                    assert_eq!(drag.from(), from);
                    let moving = drag.now().is_some();
                    // The first place may be the one it was taken at.
                    assert!(moving || stop <= 1);
                    assert_eq!((drag.clone().cancel(), drag.drop() != End::Click), (moving, moving));
                }
            }
        }
    }
    #[test]
    fn it_stays_under_the_hand_and_tells_of_every_jump() {
        for d in desks() {
            let others = [rect(300.0, 300.0, 200.0, 40.0), rect(d.area.right() - 90.0, 420.0, 90.0, 60.0)];
            let around = d.around(&others);
            let mut drag = taken(&d, 300.0);
            let mut last: Option<((f32, f32), Rect)> = None;
            let mut leaps = 0;
            for n in 0..6000 {
                // Over all of the screen and a little beyond it, in and out of the bar.
                let t = n as f32 / 6000.0;
                let p = (d.area.cx() + (t * 41.0).sin() * d.area.w * 0.55, d.area.cy() + (t * 97.0).cos() * d.area.h * 0.55);
                let Some(h) = drag.moved(p, [SIZE; 2], &around, slot) else { continue };
                // Never further from the hand than the magnet or the row may keep it, as long as that is on the screen.
                let held = (h.rect.x + SIZE.0 * drag.hold.0, h.rect.y + SIZE.1 * drag.hold.1);
                if d.area.inset(150.0, 60.0).contains(p.0, p.1) {
                    assert!((held.0 - p.0).abs() <= 12.01 && (held.1 - p.1).abs() <= 12.01, "{p:?} {h:?}");
                }
                let on = if matches!(h.at, At::Free(_)) { d.area } else { d.screen };
                assert!(h.rect.x >= on.x && h.rect.right() <= on.right() + 0.01 && h.rect.y >= on.y && h.rect.bottom() <= on.bottom() + 0.01, "{h:?}");
                if let Some((was, r)) = last {
                    let own = |to: f32, from: f32, leap: f32, by: f32| {
                        let rest = to - from - leap;
                        // It goes with the hand, or a part of the way if something holds it.
                        assert!(rest * by >= -0.01 && rest.abs() <= by.abs() + 0.01, "{rest} for {by}, leap {leap}: {h:?}");
                    };
                    own(h.rect.x, r.x, h.leap.0, p.0 - was.0);
                    own(h.rect.y, r.y, h.leap.1, p.1 - was.1);
                }
                leaps += (h.leap != (0.0, 0.0)) as i32;
                last = Some((p, h.rect));
            }
            assert!(leaps > 20, "{leaps}");
        }
    }
    #[test]
    fn it_can_change_its_size_in_the_hand() {
        let d = desks()[0];
        let mut drag = taken(&d, 300.0);
        let p = (700.0, 400.0);
        let share = |r: Rect| ((p.0 - r.x) / r.w, (p.1 - r.y) / r.h);
        let a = drag.moved(p, [SIZE; 2], &d.around(&[]), slot).unwrap().rect;
        let b = drag.moved(p, [(320.0, 60.0); 2], &d.around(&[]), slot).unwrap().rect;
        assert_eq!((b.w, b.h), (320.0, 60.0));
        assert!((share(a).0 - share(b).0).abs() < 1e-3 && (share(a).1 - share(b).1).abs() < 1e-3, "{a:?} {b:?}");
    }
    #[test]
    fn one_that_hangs_by_itself_docks_only_there() {
        for d in desks().into_iter().filter(|d| !d.top()) {
            let home = rect(d.area.cx() - 100.0, 0.0, 200.0, 40.0);
            let docks = [Dock::home(home)];
            let around = Around { docks: &docks, ..d.around(&[]) };
            let mut drag: D = Drag::press(At::Row(0), home, (d.area.cx(), 20.0), Edge::Top);
            let mut to = |x: f32, y: f32| matches!(drag.moved((x, y), [(200.0, 40.0); 2], &around, |_| 0).unwrap().at, At::Free(_));
            assert!(!to(d.area.cx(), 34.0) && to(d.area.cx(), 100.0) && !to(d.area.cx(), 35.0));
            // Along the edge it comes loose just as soon, and on the bar it is free: it is none of the row.
            assert!(!to(d.area.cx() - 30.0, 20.0) && to(d.area.cx() - 34.0, 20.0) && to(d.area.cx() + 17.0, 20.0) && !to(d.area.cx() + 15.0, 20.0));
            assert!(to(d.area.cx(), d.bar[0].cy()));
        }
    }
    #[test]
    fn an_upright_bar_is_left_to_the_side() {
        for x in [8.0, 1866.0] {
            let (screen, bar) = (rect(0.0, 0.0, 1920.0, 1080.0), [rect(x, 0.0, 46.0, 1080.0)]);
            let area = if x < 100.0 { rect(71.0, 8.0, 1841.0, 1064.0) } else { rect(8.0, 8.0, 1841.0, 1064.0) };
            let docks = [Dock { rect: bar[0], line: bar[0].cx() }];
            let around = Around { screen, area, docks: &docks, upright: true, taken: Edge::Left, turned: Turned::default(), others: &[] };
            let (size, inwards) = ((40.0, 100.0), if x < 100.0 { 1.0 } else { -1.0 });
            let r = rect(x + 3.0, 300.0, size.0, size.1);
            let mut drag = Drag::press(At::Row(3), r, r.center_point(), Edge::Left);
            let mut to = |dx: f32, y: f32| drag.moved((r.cx() + dx * inwards, y), [size; 2], &around, |r| (r.cy() / 100.0) as i32).unwrap();
            // Up and down it stays on the line of the others.
            for (dx, y) in [(0.0, 420.0), (9.0, 700.0), (-5.0, 900.0)] {
                let h = to(dx, y);
                assert_eq!((h.at, h.rect.cx(), h.rect.cy()), (At::Row((y / 100.0) as i32), bar[0].cx(), y));
            }
            assert_eq!([50.0, 74.0, 80.0, 60.0, 58.0].map(|dx| matches!(to(dx, 500.0).at, At::Free(_))), [false, false, true, true, false]);
        }
    }
    #[test]
    fn without_a_bar_it_is_free_at_once() {
        let d = desks()[0];
        let mut drag = taken(&d, 300.0);
        let h = drag.moved(at(d.in_row(320.0)), [SIZE; 2], &Around { docks: &[], ..d.around(&[]) }, slot).unwrap();
        assert!(matches!(h.at, At::Free(_)));
    }
    /// What stands upright there is as long as it is wide when it lies.
    const UP: (f32, f32) = (40.0, 140.0);
    const SIDES: [Edge; 2] = [Edge::Left, Edge::Right];
    fn turning(off: f32) -> Turned<'static> {
        Turned { sides: &SIDES, size: UP, off }
    }
    #[test]
    fn at_the_side_it_turns_once_each_way_however_slowly_it_is_pulled() {
        for (d, off) in desks().into_iter().flat_map(|d| [0.0, 8.0].map(|off| (d, off))) {
            let around = Around { turned: turning(off), ..d.around(&[]) };
            for (e, part) in SIDES.into_iter().flat_map(|e| [0.02, 0.5, 0.98].map(|part| (e, part))) {
                let from = rect(d.area.cx(), d.area.cy() - 20.0, SIZE.0, SIZE.1);
                let mut drag: D = Drag::press(At::Free(Place::of(from, d.area)), from, (from.x + part * from.w, from.cy()), Edge::Top);
                let (mut turned, mut was) = (vec![], false);
                // There and back, a fifth of a point with every step, and with a hand that trembles.
                for n in 0..4000 {
                    let far = (n as f32 / 10.0 - 200.0).abs() + if n % 2 == 0 { 0.7 } else { 0.0 };
                    let p = (if e == Edge::Left { far } else { d.screen.w - far }, d.area.cy());
                    let h = drag.moved(p, [SIZE; 2], &around, slot).unwrap();
                    let At::Free(place) = h.at else { panic!("{h:?}") };
                    let up = h.rect.w == UP.0;
                    // What is seen is what it is once it is let go.
                    assert_eq!(place.edge(around.taken), up.then_some(e), "{far} {h:?}");
                    if up {
                        assert_eq!(e.seat((d.screen.w, d.screen.h), h.rect).off, off);
                        // The same point of it is held: what was on the left is at the top.
                        assert!((p.1 - h.rect.y - part * UP.1).abs() < 0.01, "{h:?}");
                    }
                    if up != was {
                        turned.push(far);
                        was = up;
                    }
                }
                assert_eq!(turned.len(), 2, "{turned:?}");
                assert!((35.0..=36.0).contains(&turned[0]) && (52.0..=53.0).contains(&turned[1]), "{turned:?}");
            }
        }
    }
    #[test]
    fn beside_the_bar_and_in_the_corners_it_does_not_waver() {
        for d in desks() {
            let others = [rect(8.0, 500.0, 40.0, 100.0)];
            let around = Around { turned: turning(0.0), ..d.around(&others) };
            let taken = around.taken;
            for x in [2.0, 20.0, 34.0] {
                // From the middle of the side into the corner of the bar and back, and then into the other one.
                for to_bar in [true, false] {
                    let bar_is_up = d.top();
                    let (from, to) = (d.screen.cy(), if to_bar == bar_is_up { 0.0 } else { d.screen.h });
                    let start = rect(0.0, from - 70.0, UP.0, UP.1);
                    let mut drag: D = Drag::press(At::Free(Place::of(rect(d.area.x, start.y, UP.0, UP.1), d.area)), start, (20.0, from), Edge::Left);
                    let (mut changes, mut last) = (0, 'u');
                    for n in 0..=4000 {
                        let t = 1.0 - (n as f32 / 2000.0 - 1.0).abs();
                        let Some(h) = drag.moved((x, from + (to - from) * t), [SIZE; 2], &around, slot) else { continue };
                        let now = match h.at {
                            At::Row(_) => 'r',
                            At::Free(p) => {
                                let up = h.rect.w == UP.0;
                                assert_eq!(p.edge(taken).is_some_and(Edge::upright), up);
                                assert!(!up || d.screen.contains(h.rect.x, h.rect.y) && h.rect.bottom() <= d.screen.bottom());
                                if up {
                                    'u'
                                } else {
                                    'l'
                                }
                            }
                        };
                        changes += (now != last) as i32;
                        last = now;
                    }
                    // Into the row and out of it. In the other corner it stays upright.
                    assert_eq!((changes, last), (if to_bar { 2 } else { 0 }, 'u'), "{x} {to_bar} {bar_is_up}");
                }
            }
        }
    }
    #[test]
    fn along_the_edge_at_the_top_the_way_into_the_corner_stays_open() {
        let d = desks()[0];
        let around = Around { turned: turning(0.0), ..d.around(&[]) };
        let from = rect(600.0, d.area.y, SIZE.0, SIZE.1);
        let mut drag: D = Drag::press(At::Free(Place::of(from, d.area)), from, at(from), Edge::Top);
        for x in (0..600).rev().step_by(7) {
            let h = drag.moved((x as f32, 21.0), [SIZE; 2], &around, slot).unwrap();
            let At::Free(place) = h.at else { panic!() };
            assert_eq!((place.edge(Edge::Bottom), h.rect.h), (Some(Edge::Top), SIZE.1));
        }
        assert_eq!(drag.now().unwrap().rect.x, d.area.x);
        // Down from there it turns, and the jump is told.
        let h = drag.moved((5.0, 60.0), [SIZE; 2], &around, slot).unwrap();
        assert_eq!((h.rect.w, h.rect.x), (UP.0, 0.0));
        assert!(h.leap != (0.0, 0.0));
    }
    #[test]
    fn whatever_it_turned_to_it_goes_back_the_way_it_was() {
        let d = desks()[0];
        let around = Around { turned: turning(0.0), ..d.around(&[]) };
        let mut drag = taken(&d, 300.0);
        let h = drag.moved((10.0, 400.0), [SIZE; 2], &around, slot).unwrap();
        assert_eq!((h.rect.w, h.rect.x), (UP.0, 0.0));
        assert!(drag.clone().cancel());
        // Let go there it is one that stands, and taken again it stands from the beginning.
        assert_eq!(drag.drop(), End::Put(h.at));
        let mut again: D = Drag::press(h.at, h.rect, h.rect.center_point(), Edge::Left);
        let h = again.moved((h.rect.cx() + 30.0, h.rect.cy()), [SIZE; 2], &around, slot).unwrap();
        assert_eq!(h.rect.w, UP.0, "within the distance it is not let go");
        let h = again.moved((60.0, h.rect.cy()), [SIZE; 2], &around, slot).unwrap();
        assert_eq!(h.rect.w, SIZE.0);
    }
    #[test]
    fn who_is_to_lie_goes_to_the_margin_as_everywhere() {
        let d = desks()[0];
        let from = rect(600.0, 400.0, SIZE.0, SIZE.1);
        let mut drag: D = Drag::press(At::Free(Place::of(from, d.area)), from, at(from), Edge::Top);
        let h = drag.moved((20.0, 410.0), [SIZE; 2], &d.around(&[]), slot).unwrap();
        assert_eq!((h.rect.x, h.rect.w, h.lines.0), (d.area.x, SIZE.0, Some(d.area.x)));
    }
}
