//! The settings while somebody arranges the islands: everything is seen at once, and nothing of it is kept before it is saved.
use crate::arrange::History;
use crate::config::{Bar, Config, Island, Zone};

/// `kept` is what the file says. What is changed meanwhile by anybody else goes there at once, and into every step of the draft.
#[derive(Clone, Debug)]
pub struct Draft {
    steps: History<Config>,
    /// May be ahead of the last step, as while a slider moves.
    now: Config,
}

impl Draft {
    pub fn new(kept: Config) -> Draft {
        Draft { now: kept.clone(), steps: History::new(kept) }
    }
    pub fn now(&self) -> &Config {
        &self.now
    }
    pub fn kept(&self) -> &Config {
        self.steps.first()
    }
    /// Is there anything to save?
    pub fn changed(&self) -> bool {
        self.now != *self.kept()
    }
    /// Change something without a step of its own yet.
    pub fn touch(&mut self, f: impl FnOnce(&mut Config)) {
        f(&mut self.now);
        self.now.repair();
    }
    /// All since the last one is a step that can be taken back.
    pub fn step(&mut self) {
        self.steps.put(self.now.clone());
    }
    pub fn edit(&mut self, f: impl FnOnce(&mut Config)) {
        self.touch(f);
        self.step();
    }
    pub fn can_undo(&self) -> bool {
        self.steps.can_undo()
    }
    pub fn can_redo(&self) -> bool {
        self.steps.can_redo()
    }
    pub fn undo(&mut self) -> bool {
        self.step();
        let done = self.steps.undo();
        self.now = self.steps.now().clone();
        done
    }
    pub fn redo(&mut self) -> bool {
        self.step();
        let done = self.steps.redo();
        self.now = self.steps.now().clone();
        done
    }
    /// Somebody else has changed the settings: another part of the program, or whoever wrote the file. Says whether they are
    /// different now.
    pub fn outside(&mut self, f: impl FnOnce(&mut Config)) -> bool {
        let was = self.kept().clone();
        let mut kept = was.clone();
        f(&mut kept);
        kept.repair();
        if kept == was {
            return false;
        }
        self.now = self.now.over(&was, &kept);
        self.steps.rebase(kept.clone(), |step| step.over(&was, &kept));
        true
    }
}

impl Config {
    /// What was changed here since `was`, on top of what became of that elsewhere. Where both changed the same thing, this one counts.
    pub fn over(&self, was: &Config, now: &Config) -> Config {
        if self == was || was == now {
            return if self == was { now } else { self }.clone();
        }
        let table = |c: &Config| toml::Table::try_from(c);
        let (Ok(mine), Ok(old), Ok(new)) = (table(self), table(was), table(now)) else { return self.clone() };
        let Ok(mut c) = merged(&mine, &old, &new).try_into::<Config>() else { return self.clone() };
        // The rows belong together: taken one by one, an island could end up in two of them or in none.
        let rows = |b: &Bar| Bar::ZONES.map(|z| b.row(z).clone());
        let from = if rows(&self.bar) == rows(&was.bar) { now } else { self };
        [c.bar.left, c.bar.order, c.bar.right] = rows(&from.bar);
        for i in Island::ALL.iter().copied().filter(|i| *i != Island::Music && was.bar.has(*i) != now.bar.has(*i) && self.bar.has(*i) == was.bar.has(*i)) {
            let to: Option<Zone> = now.bar.zone(i);
            if c.bar.zone(i).is_some() != to.is_some() {
                c.bar.put(i, to);
            }
        }
        c.repair();
        c
    }
}
fn merged(mine: &toml::Table, was: &toml::Table, now: &toml::Table) -> toml::Table {
    let mut out = toml::Table::new();
    for k in mine.keys().chain(now.keys()) {
        let v = match (mine.get(k), was.get(k), now.get(k)) {
            // Parts that only one side has, such as what is chosen for an island, are looked at one by one as well.
            (Some(toml::Value::Table(a)), b, Some(toml::Value::Table(c))) => Some(toml::Value::Table(merged(a, b.and_then(|b| b.as_table()).unwrap_or(&toml::Table::new()), c))),
            (a, b, c) => if a == b { c } else { a }.cloned(),
        };
        if let Some(v) = v {
            out.insert(k.clone(), v);
        }
    }
    out
}

/// What Esc does next, the innermost thing first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Back {
    /// The island on the pointer goes back.
    Drop,
    /// The choices of an island close.
    Choices,
    /// A question is answered with no.
    Question,
    /// Something was changed, so it asks first.
    Ask,
    Leave,
}
/// `held`: an island is on the pointer; `choices` and `question`: they are open; `changed`: there is something to lose.
pub fn back(held: bool, choices: bool, question: bool, changed: bool) -> Back {
    match () {
        _ if held => Back::Drop,
        _ if choices => Back::Choices,
        _ if question => Back::Question,
        _ if changed => Back::Ask,
        _ => Back::Leave,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arrange::Mode;
    use crate::drag::At;
    use crate::place::{Anchor, Place};
    use crate::stand::Rest;
    use Island::*;

    fn some() -> Config {
        let mut c = Config::default();
        c.bar.places.insert(Cpu, Place { anchor: Anchor::TopRight, x: 0.0, y: 0.0 });
        c.bar.rest.insert(Memory, Rest::Summary);
        c.bar.pins = Some(vec!["a".into()]);
        c.general.name = "Ada".into();
        c.repair();
        c
    }
    /// The same numbers every time.
    struct Dice(u32);
    impl Dice {
        fn roll(&mut self, n: usize) -> usize {
            self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
            (self.0 >> 10) as usize % n
        }
        fn one<T: Copy>(&mut self, of: &[T]) -> T {
            of[self.roll(of.len())]
        }
    }
    /// Something that can be done while the islands are arranged.
    fn change(d: &mut Dice) -> Box<dyn Fn(&mut Config)> {
        let (i, n) = (d.one(Island::ALL), d.roll(3));
        let spot = Place { anchor: d.one(&[Anchor::Top, Anchor::Left, Anchor::Middle, Anchor::BottomRight]), x: d.roll(40) as f32, y: d.roll(30) as f32 };
        let (on, rest, mode) = (d.roll(2) == 0, d.one(&[Rest::Full, Rest::Summary, Rest::Detail]), d.one(&Mode::ALL));
        match d.roll(9) {
            0 => Box::new(move |c| c.bar.set_arrangement(c.bar.arrangement().with(i, At::Free(spot)))),
            1 => Box::new(move |c| c.bar.set_arrangement(c.bar.arrangement().with(i, At::Row(crate::arrange::Slot::In { row: n, after: None })))),
            2 => Box::new(move |c| c.bar.show(i, on)),
            3 => Box::new(move |c| _ = c.bar.rest.insert(i, rest)),
            4 => Box::new(move |c| {
                let mut a = c.bar.arrangement();
                a.choose(mode);
                c.bar.set_arrangement(a);
            }),
            5 => Box::new(move |c| c.bar.locked = on),
            6 => Box::new(move |c| c.bar.set_turns(i, on)),
            7 => Box::new(move |c| c.status.seconds = on),
            _ => Box::new(|c| c.bar.restore()),
        }
    }

    #[test]
    fn whatever_is_tried_out_the_beginning_is_still_there() {
        for seed in 0..60 {
            let (first, mut d, mut dice) = (some(), Draft::new(some()), Dice(seed));
            for _ in 0..dice.roll(60) {
                match dice.roll(6) {
                    0 => _ = d.undo(),
                    1 => _ = d.redo(),
                    2 => d.touch(change(&mut dice)),
                    _ => d.edit(change(&mut dice)),
                }
                assert_eq!(*d.kept(), first, "nobody but who saves changes that");
            }
            while d.undo() {}
            assert_eq!((d.now(), d.changed()), (&first, false));
        }
    }
    #[test]
    fn every_kind_of_change_is_one_step_back_and_forth() {
        let mut d = Draft::new(some());
        let steps: [fn(&mut Config); 7] = [
            |c| c.bar.set_arrangement(c.bar.arrangement().with(Pill, At::Free(Place { anchor: Anchor::Top, x: 0.0, y: 0.0 }))),
            |c| _ = c.bar.rest.insert(Disk, Rest::Detail),
            |c| {
                let mut a = c.bar.arrangement();
                a.choose(Mode::Clear);
                c.bar.set_arrangement(a);
            },
            |c| c.bar.show(Ai, false),
            |c| c.bar.locked = true,
            |c| c.bar.set_turns(Cpu, false),
            |c| c.bar.restore(),
        ];
        let mut seen = vec![d.now().clone()];
        for f in steps {
            d.edit(f);
            assert_ne!(d.now(), seen.last().unwrap());
            seen.push(d.now().clone());
        }
        for c in seen.iter().rev().skip(1) {
            assert!(d.undo() && d.now() == c);
        }
        for c in &seen[1..] {
            assert!(d.redo() && d.now() == c);
        }
        // A slider that moves is one step, however far.
        (1..9).for_each(|n| d.touch(|c| c.bar.icon_size = 20.0 + n as f32));
        d.step();
        assert!(d.undo() && d.now() == seen.last().unwrap());
        assert!(d.redo() && d.now().bar.icon_size == 28.0);
        // One that is still held is taken back as well.
        d.touch(|c| c.bar.icon_size = 30.0);
        assert!(d.undo() && d.now().bar.icon_size == 28.0);
    }
    #[test]
    fn what_changes_outside_is_neither_lost_nor_in_the_way() {
        let mut d = Draft::new(some());
        d.edit(|c| c.bar.show(Ai, false));
        d.edit(|c| _ = c.bar.rest.insert(Disk, Rest::Detail));
        assert!(d.undo());
        assert!(d.outside(|c| {
            c.bar.pins = Some(vec!["a".into(), "b".into()]);
            c.general.name = String::new();
            c.bar.rest.insert(Status, Rest::Full);
        }));
        assert!(!d.outside(|_| {}));
        // It is kept, although nothing here is.
        assert_eq!((d.kept().bar.pins.as_ref().unwrap().len(), d.kept().bar.has(Ai), d.kept().general.name.as_str()), (2, true, ""));
        let all = |c: &Config| (c.bar.pins.as_ref().unwrap().len(), c.bar.rest.get(&Status) == Some(&Rest::Full), c.bar.has(Ai), c.bar.rest.contains_key(&Disk));
        assert_eq!(all(d.now()), (2, true, false, false));
        assert!(d.redo());
        assert_eq!(all(d.now()), (2, true, false, true));
        while d.undo() {}
        assert_eq!((d.now(), d.changed()), (d.kept(), false));
    }
    #[test]
    fn both_can_change_the_rows() {
        // An icon was pinned meanwhile, and its island has come, but here others have been moved.
        let mut d = Draft::new(some());
        d.edit(|c| c.bar.move_to(Pill, Zone::Left, None));
        d.outside(|c| c.bar.drop_tray("guid:1", &crate::config::TrayDrop::Pin(None)));
        assert_eq!((d.now().bar.zone(Pill), d.now().bar.has(Tray), d.kept().bar.zone(Pill)), (Some(Zone::Left), true, Some(Zone::Middle)));
        // One that was taken away there is not here either, but one that was put away here stays away.
        d.edit(|c| c.bar.show(Disk, false));
        d.outside(|c| {
            c.bar.show(Memory, false);
            c.bar.move_to(Disk, Zone::Right, None);
        });
        assert_eq!((d.now().bar.has(Memory), d.now().bar.has(Disk), d.kept().bar.zone(Disk)), (false, false, Some(Zone::Right)));
        for seed in 0..200 {
            let mut dice = Dice(seed);
            let (was, mut a, mut b) = (some(), some(), some());
            for _ in 0..4 {
                change(&mut dice)(&mut a);
                change(&mut dice)(&mut b);
            }
            a.repair();
            b.repair();
            let c = a.over(&was, &b);
            for i in Island::ALL {
                assert!(c.bar.islands().filter(|x| x == i).count() <= 1, "{seed} {i:?}");
            }
            assert!([Apps, Pill, Status].iter().all(|i| c.bar.has(*i)));
            assert_eq!((was.over(&was, &b), a.over(&was, &was)), (b, a));
        }
    }
    #[test]
    fn the_file_can_be_replaced_as_a_whole() {
        let mut d = Draft::new(some());
        d.edit(|c| c.bar.locked = true);
        let other = Config::default();
        d.outside(|c| *c = other.clone());
        assert_eq!(*d.kept(), other);
        assert!(d.now().bar.locked && d.now().bar.pins.is_none() && d.now().bar.places.is_empty());
    }
    #[test]
    fn a_restored_arrangement_keeps_everything_else() {
        let mut c = some();
        c.bar.screens.insert("one".into(), crate::config::OnScreen { without: vec![Pill], ..Default::default() });
        c.bar.set_turns(Cpu, false);
        (c.bar.music_top, c.bar.locked) = (false, true);
        c.bar.edge = crate::config::Edge::Left;
        c.bar.move_to(Pill, Zone::Right, None);
        let was = c.clone();
        c.bar.restore();
        let new = Bar::default();
        assert_eq!((&c.bar.order, &c.bar.left, &c.bar.right, c.bar.music_top), (&new.order, &new.left, &new.right, true));
        assert!(c.bar.places.is_empty() && c.bar.rest.is_empty() && c.bar.upright.is_empty() && c.bar.screens["one"].without.is_empty());
        // Put the arrangement back, and nothing else is different.
        c.bar.set_arrangement(was.bar.arrangement());
        (c.bar.upright, c.bar.screens) = (was.bar.upright.clone(), was.bar.screens.clone());
        assert_eq!(c, was);
    }
    #[test]
    fn esc_goes_from_the_inside_out() {
        let mut open = (true, true, true, true);
        let mut way = vec![];
        for _ in 0..4 {
            let b = back(open.0, open.1, open.2, open.3);
            way.push(b);
            match b {
                Back::Drop => open.0 = false,
                Back::Choices => open.1 = false,
                Back::Question => open.2 = false,
                Back::Ask | Back::Leave => {}
            }
        }
        assert_eq!(way, [Back::Drop, Back::Choices, Back::Question, Back::Ask]);
        assert_eq!(back(false, false, false, false), Back::Leave);
        assert_eq!(back(true, false, false, false), Back::Drop);
    }
}
