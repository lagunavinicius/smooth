//! All that can be changed while the islands are arranged, as one value, and the way back through the changes.
//!
//! A free island keeps its place in a row. It is not shown there, but that is where it goes back to, and what is switched off keeps
//! the place where it was free.
use crate::config::{joins, Island};
use crate::drag::At;
use crate::place::Place;
use crate::stand::Rest;
use std::collections::BTreeMap;

/// The rows of the bar, from left to right.
pub const ROWS: usize = 3;

/// A place that is not free.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// In that row, behind that island or at its beginning.
    In { row: usize, after: Option<Island> },
    /// Where the music hangs by itself.
    Top,
}

/// Ready-made ways to see all the islands that are there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// All of them whole.
    Whole,
    /// Small ones, as far as there is anything to sum up.
    Brief,
    /// Only marks at the edge.
    Clear,
}
impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Whole, Mode::Brief, Mode::Clear];
    fn rest(self) -> Rest {
        match self {
            Mode::Whole => Rest::Full,
            Mode::Brief => Rest::Summary,
            Mode::Clear => Rest::Detail,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Arrangement {
    /// Every island that is switched on is in one of them, except the music.
    pub rows: [Vec<Island>; ROWS],
    pub music: bool,
    /// Also of those that are switched off.
    pub free: BTreeMap<Island, Place>,
    pub rest: BTreeMap<Island, Rest>,
}

impl Arrangement {
    pub fn has(&self, i: Island) -> bool {
        if i == Island::Music {
            self.music
        } else {
            self.rows.iter().any(|r| r.contains(&i))
        }
    }
    /// Every island that is there.
    pub fn islands(&self) -> impl Iterator<Item = Island> + '_ {
        self.rows.iter().flatten().copied().chain(self.music.then_some(Island::Music))
    }
    /// Those that wait to be taken out again.
    pub fn away(&self) -> Vec<Island> {
        Island::ALL.iter().copied().filter(|i| !self.has(*i)).collect()
    }
    /// Those that are shown in a row. There may be none.
    pub fn row(&self, n: usize) -> Vec<Island> {
        self.rows[n].iter().copied().filter(|i| !self.free.contains_key(i)).collect()
    }
    pub fn is_free(&self, i: Island) -> bool {
        self.has(i) && self.free.contains_key(&i)
    }
    /// Where it belongs in the rows, whether it is shown there or not.
    fn slot(&self, i: Island) -> Option<Slot> {
        if i == Island::Music {
            return self.music.then_some(Slot::Top);
        }
        let (row, n) = self.rows.iter().enumerate().find_map(|(r, v)| Some((r, v.iter().position(|x| *x == i)?)))?;
        Some(Slot::In { row, after: n.checked_sub(1).map(|n| self.rows[row][n]) })
    }
    /// The place behind `n` of the islands that a row shows, which is all that whoever looks at the screen can tell. An island
    /// that is not shown there, being free or left out on that screen, keeps its place between the others, and so one that is
    /// put back between the same two as before has not moved at all.
    pub fn behind(&self, held: Island, row: usize, shown: &[Island], n: usize) -> Slot {
        let shown: Vec<Island> = shown.iter().copied().filter(|i| *i != held).collect();
        let before = n.checked_sub(1).and_then(|n| shown.get(n)).copied();
        if let Some(own) = self.rows.get(row).and_then(|r| r.iter().position(|x| *x == held)) {
            let was = self.rows[row][..own].iter().rev().find(|x| shown.contains(x)).copied();
            if let Some(slot) = self.slot(held).filter(|_| was == before) {
                return slot;
            }
        }
        Slot::In { row, after: before }
    }
    /// Where an island is.
    pub fn at(&self, i: Island) -> Option<At<Slot>> {
        let slot = self.slot(i)?;
        Some(self.free.get(&i).map_or(At::Row(slot), |p| At::Free(*p)))
    }

    /// The same with one island somewhere else. During a drag this is asked of the state before it every time, so what it passes
    /// on its way leaves no trace. An island that was away is there then.
    pub fn with(&self, i: Island, to: At<Slot>) -> Arrangement {
        let mut a = self.clone();
        match to {
            At::Free(p) => {
                if !a.has(i) {
                    a.show(i, if i == Island::Notifications { ROWS - 1 } else { 1 });
                }
                a.free.insert(i, p);
            }
            At::Row(Slot::In { row, after }) if i != Island::Music && row < ROWS => {
                a.free.remove(&i);
                a.rows.iter_mut().for_each(|r| r.retain(|x| *x != i));
                let r = &mut a.rows[row];
                let n = after.and_then(|k| r.iter().position(|x| *x == k)).map_or(0, |n| n + 1);
                r.insert(n, i);
            }
            At::Row(Slot::Top) if i == Island::Music => {
                a.free.remove(&i);
                a.music = true;
            }
            // Nobody can stand there.
            At::Row(_) => {}
        }
        a
    }
    /// Take an island out again: where it was free, or else into that row, on the side of the middle.
    pub fn show(&mut self, i: Island, row: usize) {
        if i == Island::Music {
            self.music = true;
        } else if !self.has(i) {
            let r = &mut self.rows[row.min(ROWS - 1)];
            r.insert(joins(r, i, row == ROWS - 1), i);
        }
    }
    /// Put an island away. Some always stay.
    pub fn hide(&mut self, i: Island) {
        if i == Island::Music {
            self.music = false;
        } else if !i.fixed() {
            self.rows.iter_mut().for_each(|r| r.retain(|x| *x != i));
        }
    }
    /// Back to where it belongs in the rows.
    pub fn dock(&mut self, i: Island) {
        self.free.remove(&i);
    }
    /// The same for all of them. One that is away does not come back somewhere else later either.
    pub fn dock_all(&mut self) {
        self.free.clear();
    }

    /// One place further along the rows, or back: past the next island that is shown there, and from the end of a row into the next
    /// one. `None`: there is nowhere further to go. `left_out`: those that a screen does not show.
    pub fn step(&self, i: Island, forward: bool, left_out: impl Fn(Island) -> bool) -> Option<Arrangement> {
        let shown = |z: usize| self.row(z).into_iter().filter(|x| *x == i || !left_out(*x)).collect::<Vec<_>>();
        let (row, n) = (0..ROWS).find_map(|z| Some((z, shown(z).iter().position(|x| *x == i)?)))?;
        let last = shown(row).len() - 1;
        let (row, n) = match forward {
            true if n < last => (row, n + 1),
            true => (Some(row + 1).filter(|r| *r < ROWS)?, 0),
            false if n > 0 => (row, n - 1),
            false => (row.checked_sub(1)?, shown(row - 1).len()),
        };
        Some(self.with(i, At::Row(self.behind(i, row, &shown(row), n))))
    }

    /// See all that is there in that way. What was chosen for one that is away stays.
    pub fn choose(&mut self, m: Mode) {
        let all: Vec<Island> = self.islands().collect();
        self.rest.extend(all.into_iter().map(|i| (i, m.rest())));
    }
    /// Which of the ways it is now, if it is one of them.
    pub fn mode(&self) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| self.islands().all(|i| self.rest.get(&i) == Some(&m.rest())))
    }
}

/// How many changes can be taken back.
const STEPS: usize = 100;

/// Whatever is being changed, step by step. Nothing outside knows of it until it is kept.
#[derive(Clone, Debug)]
pub struct History<T> {
    first: T,
    steps: Vec<T>,
    now: usize,
}
impl<T: Clone + PartialEq> History<T> {
    pub fn new(first: T) -> Self {
        History { steps: vec![first.clone()], first, now: 0 }
    }
    pub fn now(&self) -> &T {
        &self.steps[self.now]
    }
    /// As it was at the beginning, for whoever does not want any of it.
    pub fn first(&self) -> &T {
        &self.first
    }
    /// Is there anything to keep?
    pub fn changed(&self) -> bool {
        *self.now() != self.first
    }
    /// One more change. What had been taken back is gone then; something that is no change at all leaves everything as it is.
    pub fn put(&mut self, next: T) {
        if next == *self.now() {
            return;
        }
        self.steps.truncate(self.now + 1);
        self.steps.push(next);
        if self.steps.len() > STEPS + 1 {
            self.steps.remove(0);
        }
        self.now = self.steps.len() - 1;
    }
    /// Change something about what is there now.
    pub fn edit(&mut self, f: impl FnOnce(&mut T)) {
        let mut next = self.now().clone();
        f(&mut next);
        self.put(next);
    }
    pub fn can_undo(&self) -> bool {
        self.now > 0
    }
    pub fn can_redo(&self) -> bool {
        self.now + 1 < self.steps.len()
    }
    /// Both say whether there was anything to do.
    pub fn undo(&mut self) -> bool {
        let can = self.can_undo();
        self.now -= can as usize;
        can
    }
    pub fn redo(&mut self) -> bool {
        let can = self.can_redo();
        self.now += can as usize;
        can
    }
    /// The beginning is another one now, and every step is what `f` makes of it. Steps that have come to be the same are one.
    pub fn rebase(&mut self, first: T, f: impl Fn(&T) -> T) {
        self.first = first;
        let mut now = 0;
        let mut steps: Vec<T> = vec![];
        for (n, s) in self.steps.iter().enumerate() {
            let s = f(s);
            if steps.last() != Some(&s) {
                steps.push(s);
            }
            if n == self.now {
                now = steps.len() - 1;
            }
        }
        (self.steps, self.now) = (steps, now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Edge;
    use crate::drag::{Around, Drag, End};
    use crate::place::Anchor;
    use crate::{rect, Rect};
    use Island::*;

    fn some() -> Arrangement {
        Arrangement {
            rows: [vec![Apps], vec![Cpu, Pill, Memory], vec![Disk, Status, ShowDesktop]],
            music: true,
            free: BTreeMap::from([(Cpu, spot(Anchor::TopRight)), (Github, spot(Anchor::Left))]),
            rest: BTreeMap::from([(Disk, Rest::Summary)]),
        }
    }
    fn spot(anchor: Anchor) -> Place {
        Place { anchor, x: 0.0, y: 0.0 }
    }
    fn after(row: usize, k: Island) -> At<Slot> {
        At::Row(Slot::In { row, after: Some(k) })
    }

    #[test]
    fn an_island_is_in_one_place_only() {
        let a = some();
        assert_eq!((a.at(Cpu), a.at(Memory), a.at(Github)), (Some(At::Free(spot(Anchor::TopRight))), Some(after(1, Pill)), None));
        assert_eq!((a.at(Music), a.at(Apps)), (Some(At::Row(Slot::Top)), Some(At::Row(Slot::In { row: 0, after: None }))));
        assert_eq!((a.row(1), a.is_free(Cpu), a.is_free(Github)), (vec![Pill, Memory], true, false));
        for i in Island::ALL.iter().copied().filter(|i| *i != Music) {
            for to in [At::Row(Slot::In { row: 0, after: None }), after(1, Pill), after(2, ShowDesktop), At::Free(spot(Anchor::Middle))] {
                let b = a.with(i, to);
                assert_eq!(b.islands().filter(|x| *x == i).count(), 1, "{i:?} {to:?}");
                let others = |a: &Arrangement| a.islands().filter(|x| *x != i).collect::<Vec<_>>();
                assert_eq!(others(&b), others(&a));
                assert_eq!(b.is_free(i), matches!(to, At::Free(_)));
                if to != after(1, i) && to != after(2, i) {
                    assert_eq!(b.at(i), Some(to));
                }
            }
        }
        // Whom it was to follow is not there any more, and what cannot be is not.
        assert_eq!(a.with(Memory, after(0, Pill)).rows[0], [Memory, Apps]);
        assert_eq!((a.with(Music, after(1, Pill)), a.with(Cpu, At::Row(Slot::Top)), a.with(Cpu, At::Row(Slot::In { row: 3, after: None }))), (a.clone(), a.clone(), a));
    }
    #[test]
    fn put_where_it_is_nothing_changes() {
        for a in [some(), some().with(Pill, At::Free(spot(Anchor::Top))), some().with(Music, At::Free(spot(Anchor::Bottom)))] {
            for i in a.islands() {
                assert_eq!(a.with(i, a.at(i).unwrap()), a, "{i:?}");
            }
        }
    }
    #[test]
    fn one_that_is_not_shown_keeps_its_place_between_the_others() {
        // Pill, (Cpu), Memory, (Disk), Ai: two of them are free.
        let a = Arrangement { rows: [vec![], vec![Pill, Cpu, Memory, Disk, Ai], vec![]], free: BTreeMap::from([(Cpu, spot(Anchor::Top)), (Disk, spot(Anchor::Left))]), ..Default::default() };
        let to = |i: Island, row: usize, n: usize| a.with(i, At::Row(a.behind(i, row, &a.row(row), n)));
        // Back where it was nothing has changed, although others are hidden there.
        for (i, n) in [(Pill, 0), (Memory, 1), (Ai, 2)] {
            assert_eq!(to(i, 1, n), a, "{i:?}");
        }
        assert_eq!(to(Ai, 1, 1).rows[1], [Pill, Ai, Cpu, Memory, Disk]);
        assert_eq!(to(Ai, 1, 0).rows[1], [Ai, Pill, Cpu, Memory, Disk]);
        assert_eq!(to(Pill, 1, 2).rows[1], [Cpu, Memory, Disk, Ai, Pill]);
        assert_eq!(to(Pill, 0, 0).rows, [vec![Pill], vec![Cpu, Memory, Disk, Ai], vec![]]);
        // A free one that comes back at its own place, and at another.
        assert_eq!((to(Cpu, 1, 1).rows, to(Cpu, 1, 1).is_free(Cpu)), (a.rows.clone(), false));
        assert_eq!(to(Cpu, 1, 3).rows[1], [Pill, Memory, Disk, Ai, Cpu]);
        // Whatever is shown, the others stay in their order.
        for i in a.islands() {
            for n in 0..a.row(1).iter().filter(|x| **x != i).count() + 1 {
                let others = |a: &Arrangement| a.rows[1].iter().copied().filter(|x| *x != i).collect::<Vec<_>>();
                assert_eq!(others(&to(i, 1, n)), others(&a));
                assert_eq!(to(i, 1, n).row(1).iter().position(|x| *x == i), Some(n), "it is seen where it was dropped");
            }
        }
    }
    #[test]
    fn the_arrows_lead_through_all_the_rows_and_back() {
        let first = Arrangement { rows: [vec![Apps], vec![Cpu, Pill, Memory], vec![Status]], free: BTreeMap::from([(Cpu, spot(Anchor::Top))]), ..Default::default() };
        for left_out in [None, Some(Memory)] {
            let (mut a, mut way) = (first.clone(), vec![first.clone()]);
            while let Some(b) = a.step(Apps, true, |i| Some(i) == left_out) {
                assert!(way.len() < 9 && b != a && b.islands().count() == 5);
                a = b;
                way.push(a.clone());
            }
            assert_eq!(a.rows[2], [Status, Apps]);
            // Before the pill, behind it, behind the memory, and on both sides of the clock.
            assert_eq!(way.len(), if left_out.is_some() { 5 } else { 6 });
            for want in way.iter().rev().skip(1) {
                a = a.step(Apps, false, |i| Some(i) == left_out).unwrap();
                assert_eq!((0..ROWS).map(|z| a.row(z)).collect::<Vec<_>>(), (0..ROWS).map(|z| want.row(z)).collect::<Vec<_>>());
            }
            assert!(a.step(Apps, false, |_| false).is_none());
        }
        assert!(first.step(Cpu, true, |_| false).is_none() && first.step(Disk, true, |_| false).is_none(), "it is in no row");
    }
    #[test]
    fn a_free_island_finds_its_way_back() {
        let was = some();
        let mut a = was.with(Memory, At::Free(spot(Anchor::Middle)));
        assert_eq!(a.row(1), [Pill]);
        // Away and there again it is where it was.
        a.hide(Memory);
        assert!(!a.has(Memory) && a.away().contains(&Memory));
        a.show(Memory, 1);
        assert_eq!(a.at(Memory), Some(At::Free(spot(Anchor::Middle))));
        a.dock(Memory);
        assert_eq!(a, was);
        a.dock_all();
        assert_eq!((a.row(1), a.free.len()), (vec![Cpu, Pill, Memory], 0));
    }
    #[test]
    fn what_the_bar_cannot_do_without_stays() {
        let mut a = some();
        Island::ALL.iter().for_each(|i| a.hide(*i));
        assert_eq!(a.islands().collect::<Vec<_>>(), [Apps, Pill, Status]);
        // All of the rows can be empty all the same.
        for i in [Apps, Pill, Status] {
            a = a.with(i, At::Free(spot(Anchor::Top)));
        }
        assert!((0..ROWS).all(|n| a.row(n).is_empty()) && a.has(Pill));
        // In the corner stays what is in it.
        let mut a = some();
        a.show(Network, 2);
        a.show(Tray, 0);
        a.show(Tray, 2);
        assert_eq!((&a.rows[2][..], &a.rows[0][..]), (&[Network, Disk, Status, ShowDesktop][..], &[Apps, Tray][..]));
        a.hide(ShowDesktop);
        a.show(ShowDesktop, 2);
        assert_eq!(a.rows[2], [Network, Disk, Status, ShowDesktop]);
    }
    #[test]
    fn a_call_comes_beside_the_pill() {
        let mut a = some();
        a.show(Call, 1);
        assert_eq!(a.row(1), [Call, Pill, Memory]);
        a.hide(Call);
        assert_eq!(a, some());
    }
    #[test]
    fn a_mode_is_for_all_that_are_there() {
        let mut a = some();
        a.rest.insert(Github, Rest::Detail);
        assert_eq!(a.mode(), None);
        for m in Mode::ALL {
            a.choose(m);
            assert_eq!((a.mode(), a.rest[&Github], a.rest[&Music]), (Some(m), Rest::Detail, m.rest()));
        }
        a.choose(Mode::Whole);
        a.rest.insert(Cpu, Rest::Summary);
        assert_eq!(a.mode(), None);
        a.hide(Cpu);
        assert_eq!(a.mode(), Some(Mode::Whole));
        a.show(Network, 1);
        assert_eq!(a.mode(), None, "nothing is chosen for that one");
    }

    #[test]
    fn every_change_can_be_taken_back_and_made_again() {
        let first = some();
        let mut h = History::new(first.clone());
        assert!(!h.changed() && !h.undo() && !h.redo());
        let changes: [fn(&mut Arrangement); 7] = [
            |a| *a = a.with(Pill, At::Free(spot(Anchor::Top))),
            |a| *a = a.with(Pill, after(2, Disk)),
            |a| a.hide(Memory),
            |a| a.show(Github, 1),
            |a| a.choose(Mode::Clear),
            |a| a.dock_all(),
            // The way back to the beginning is a change like any other.
            |a| *a = Arrangement { rows: [vec![], vec![Status, Pill, Apps], vec![]], ..Default::default() },
        ];
        let mut all = vec![first.clone()];
        for f in changes {
            h.edit(f);
            assert_ne!(h.now(), all.last().unwrap());
            all.push(h.now().clone());
        }
        for want in all.iter().rev().skip(1) {
            assert!(h.undo() && h.now() == want);
        }
        assert!(!h.can_undo() && !h.changed());
        for want in &all[1..] {
            assert!(h.redo() && h.now() == want);
        }
        assert!(!h.can_redo() && h.changed() && h.first() == &first);
    }
    #[test]
    fn something_new_ends_what_could_be_made_again() {
        let mut h = History::new(0);
        (1..=3).for_each(|n| h.put(n));
        h.undo();
        h.undo();
        h.put(1);
        assert!(h.can_redo(), "that was no change");
        h.put(9);
        assert!(!h.can_redo() && h.undo() && *h.now() == 1);
        // Not without end, but the beginning is never forgotten.
        (10..10 + 3 * STEPS as i32).for_each(|n| h.put(n));
        let mut back = 0;
        while h.undo() {
            back += 1;
        }
        assert_eq!((back, *h.first(), h.changed()), (STEPS, 0, true));
    }

    /// A whole drag, the way the shell will do it.
    #[test]
    fn a_drag_is_one_change_or_none() {
        let screen = rect(0.0, 0.0, 1920.0, 1080.0);
        let bar = [crate::drag::Dock { rect: rect(0.0, 1026.0, 1920.0, 46.0), line: 1049.0 }];
        let around = Around { screen, area: rect(8.0, 8.0, 1904.0, 1001.0), docks: &bar, upright: false, taken: Edge::Bottom, turned: Default::default(), others: &[] };
        let size = (140.0, 40.0);
        let slot = |r: Rect| Slot::In { row: ((r.cx() / 640.0) as usize).min(2), after: None };
        let way = [(960.0, 1049.0), (100.0, 1049.0), (960.0, 600.0), (1900.0, 20.0), (1800.0, 1049.0), (300.0, 300.0)];
        for i in [Memory, Cpu, Pill] {
            for stop in 1..=way.len() {
                for keep in [true, false] {
                    let mut h = History::new(some());
                    let before = h.now().clone();
                    let r = rect(890.0, 1029.0, size.0, size.1);
                    let mut drag = Drag::press(before.at(i).unwrap(), r, (r.cx() - 40.0, r.cy()), Edge::Bottom);
                    let mut seen = before.clone();
                    for p in &way[..stop] {
                        if let Some(held) = drag.moved(*p, [size; 2], &around, slot) {
                            seen = before.with(i, held.at);
                        }
                    }
                    if !keep {
                        assert!(drag.cancel());
                        assert_eq!((h.now(), h.can_undo()), (&before, false));
                        continue;
                    }
                    let End::Put(to) = drag.drop() else { panic!() };
                    h.put(before.with(i, to));
                    assert_eq!(h.now(), &seen, "what was seen is what is kept");
                    if h.can_undo() {
                        assert!(h.undo() && h.now() == &before);
                    }
                }
            }
        }
    }
}
