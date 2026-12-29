//! What the island of the notifications tells, and for how long. It is told what Windows has and when that was, and says what
//! is to be seen and when to ask again. It has no clock, so one timer for `next` is enough, and none at rest.
//!
//! The island comes out, shows one or a few things in turn and goes back. All of that together has an end, however much comes
//! in meanwhile: see `longest`. What does not fit in is told as a number, or after a pause. In the list is everything.
use crate::toast::{callers, groups, Face};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};

/// When several senders wait, nobody has more than this, however long the user wants to see a single message.
const TURN: Duration = Duration::from_secs(6);
/// So long it stays back before it may be out for the whole time again. What has come meanwhile is told then.
const PAUSE: Duration = Duration::from_secs(10);
/// Nothing is put on show for less, as nobody could read it. The settings know no shorter time.
const READ: Duration = Duration::from_secs(2);
/// What is left at least when the pointer goes.
const AFTER: Duration = Duration::from_secs(2);
/// So many are kept. Each can have 5 KB of text.
const KEPT: usize = 200;

/// The longest time the island is out before it rests, when a single message is shown for `time`. Whoever points at it can
/// make that longer, nobody else.
pub fn longest(time: Duration) -> Duration {
    time + 2 * time.min(TURN)
}

/// A message, as it comes in and as it is handed out.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub id: u32,
    /// The app behind it, by which it is found in the settings.
    pub app: String,
    /// Its name, with the website if it is a browser. Another website is another sender.
    pub from: String,
    /// A newer one of the same app with the same tag takes its place. Never handed out: it can be the name of a chat.
    pub tag: Option<String>,
    /// Seconds since 1970, UTC.
    pub at: i64,
    /// `None` where only the sender is to be shown. No view can show by mistake what it does not get.
    pub words: Option<Words>,
}
/// What only the user should read. The title is a part of it, for nobody can tell whether it is a name or already the news.
#[derive(Clone, Debug, PartialEq)]
pub struct Words {
    pub title: String,
    pub body: String,
    pub face: Option<Face>,
}

/// How much of a message is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Shows {
    #[default]
    All,
    /// Only who it is from.
    Sender,
}

/// What the user has chosen.
#[derive(Clone, Debug, PartialEq)]
pub struct Rules {
    /// How long a message is shown.
    pub time: Duration,
    pub shows: Shows,
    /// Apps with a choice of their own.
    pub apps: BTreeMap<String, Shows>,
}

/// What the island shows while it is out.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    /// The newest of one sender, and how many it stands for.
    Message { newest: Notice, count: usize },
    /// The rest, as a number and the names of those with the most.
    More { count: usize, from: String },
}

/// One thing the island shows before the next one.
struct Turn {
    /// Always some, and all of them in the list.
    ids: Vec<u32>,
    /// All that was waiting, as a number.
    more: bool,
    /// Nothing comes after it. The others leave time for one more.
    last: bool,
    until: Instant,
    /// When the island has to be back.
    end: Instant,
    said: bool,
}
impl Turn {
    /// It lasts until then at least, and nobody after it has less time for that.
    fn reach(&mut self, then: Instant) {
        let more = then.saturating_duration_since(self.until);
        self.until += more;
        self.end += more;
    }
}

/// It cannot be printed, as the messages are in here with all their words.
pub struct Notices {
    rules: Rules,
    held: bool,
    hushed: bool,
    /// The newest first.
    list: Vec<Notice>,
    /// Still to be shown, those that came first in front.
    waiting: Vec<u32>,
    turn: Option<Turn>,
    /// Since when it is back, and how much longer it could have been out.
    rest: Option<(Instant, Duration)>,
}

impl Notices {
    pub fn new(rules: Rules) -> Self {
        Notices { rules, held: false, hushed: false, list: vec![], waiting: vec![], turn: None, rest: None }
    }
    /// Other settings. What may be read changes at once, also of what is out now; the time is for whatever comes next.
    pub fn set(&mut self, rules: Rules) {
        self.rules = rules;
    }

    // What has happened.

    /// All that Windows has now, and which of it is to be told. Leave out of `new` what comes from an app that is muted: it is
    /// counted all the same.
    pub fn sync(&mut self, mut all: Vec<Notice>, new: &[u32], now: Instant) {
        self.lapse(now);
        all.sort_by_key(|n| Reverse((n.at, n.id)));
        let mut tags = HashSet::new();
        all.retain(|n| n.tag.as_ref().is_none_or(|t| tags.insert((n.app.clone(), t.clone()))));
        all.truncate(KEPT);
        for old in self.list.iter().filter(|o| o.tag.is_some() && all.iter().all(|n| n.id != o.id)) {
            let Some(heir) = all.iter().find(|n| (&n.app, &n.tag) == (&old.app, &old.tag)) else { continue };
            for ids in [Some(&mut self.waiting), self.turn.as_mut().map(|t| &mut t.ids)].into_iter().flatten() {
                if !ids.contains(&heir.id) {
                    ids.iter_mut().filter(|i| **i == old.id).for_each(|i| *i = heir.id);
                }
            }
        }
        self.list = all;
        self.tidy(now);
        if !self.hushed {
            let fresh: Vec<u32> = self.list.iter().rev().map(|n| n.id).filter(|id| new.contains(id)).collect();
            fresh.into_iter().for_each(|id| self.arrive(id, now));
        }
        self.begin(now);
    }
    /// The user has done away with these. For a whole app they are those of its group, so that one that has just come and that
    /// nobody has seen stays.
    pub fn remove(&mut self, ids: &[u32], now: Instant) {
        self.list.retain(|n| !ids.contains(&n.id));
        self.tidy(now);
        self.begin(now);
    }
    pub fn clear(&mut self, now: Instant) {
        self.list.clear();
        self.tidy(now);
    }
    /// The pointer, the keyboard or a screen reader is on the island, or none of them any more. Nothing goes meanwhile.
    pub fn hold(&mut self, on: bool, now: Instant) {
        if let Some(t) = self.turn.as_mut().filter(|_| self.held && !on) {
            t.reach(now + AFTER);
        }
        self.held = on;
    }
    /// Nothing is to come out by itself: Windows does not disturb, something is full screen, or the list is open. What comes
    /// is only counted, and not told later either.
    pub fn hush(&mut self, on: bool, now: Instant) {
        self.hushed = on;
        if on {
            self.waiting.clear();
            self.stop(now);
        }
    }
    /// It is time for `next`. Too early or too late does no harm.
    pub fn tick(&mut self, now: Instant) {
        self.lapse(now);
        self.begin(now);
    }

    // What is to be seen.

    /// When something changes by itself; `None` while nothing does.
    pub fn next(&self) -> Option<Instant> {
        match &self.turn {
            Some(t) => (!self.held).then_some(t.until),
            None => self.rest.filter(|_| !self.waiting.is_empty()).map(|r| r.0 + PAUSE),
        }
    }
    /// What is out now. Without anything the island is at rest, or not there at all if the count is 0.
    pub fn shown(&self) -> Option<Shown> {
        let t = self.turn.as_ref()?;
        let mut mine = self.list.iter().filter(|n| t.ids.contains(&n.id));
        let count = t.ids.len();
        if t.more {
            let names: Vec<_> = mine.map(|n| n.from.as_str()).collect();
            return Some(Shown::More { count, from: callers(&names) });
        }
        Some(Shown::Message { newest: self.seen(mine.next()?), count })
    }
    /// What a screen reader is to say now, once for everything that comes out. What joins it later is in the count.
    pub fn say(&mut self) -> Option<Shown> {
        let said = std::mem::replace(&mut self.turn.as_mut()?.said, true);
        self.shown().filter(|_| !said)
    }
    pub fn count(&self) -> usize {
        self.list.len()
    }
    /// The list: the messages of each sender together, the newest first in both.
    pub fn groups(&self) -> Vec<Vec<Notice>> {
        let from: Vec<_> = self.list.iter().map(sender).collect();
        groups(&from).into_iter().map(|g| g.into_iter().map(|i| self.seen(&self.list[i])).collect()).collect()
    }

    /// How long a message is shown, and how long when there are others.
    fn times(&self) -> (Duration, Duration) {
        let time = self.rules.time.max(READ);
        (time, time.min(TURN))
    }
    /// The only way out for a message.
    fn seen(&self, n: &Notice) -> Notice {
        let shows = self.rules.apps.get(&n.app).copied().unwrap_or(self.rules.shows);
        Notice { id: n.id, app: n.app.clone(), from: n.from.clone(), tag: None, at: n.at, words: n.words.as_ref().filter(|_| shows == Shows::All).cloned() }
    }
    fn sender_of(&self, id: u32) -> Option<(&str, &str)> {
        self.list.iter().find(|n| n.id == id).map(sender)
    }
    /// It joins what is out if it belongs there and can still be read. Otherwise it waits.
    fn arrive(&mut self, id: u32, now: Instant) {
        let (time, short) = self.times();
        let same = self.turn.as_ref().is_some_and(|t| t.more || self.sender_of(t.ids[0]) == self.sender_of(id));
        if let Some(t) = self.turn.as_mut().filter(|_| same) {
            if self.held {
                t.reach(now);
            }
            let left = t.end.saturating_duration_since(now);
            let room = if t.last { left } else { left.saturating_sub(short) };
            // One that has taken the place of another is there already.
            let there = t.ids.contains(&id);
            if there || self.held || room >= READ {
                if !there {
                    t.ids.push(id);
                }
                t.until = t.until.max(now + time.min(room));
                return;
            }
        }
        if !self.waiting.contains(&id) {
            self.waiting.push(id);
        }
    }
    /// The next turn, if something waits and there is time for it.
    fn begin(&mut self, now: Instant) {
        let Some(first) = self.waiting.first().and_then(|id| self.sender_of(*id)).filter(|_| self.turn.is_none()) else { return };
        let (own, others): (Vec<u32>, Vec<u32>) = self.waiting.iter().partition(|id| self.sender_of(**id) == Some(first));
        let (alone, short) = self.times();
        let time = if others.is_empty() { alone } else { short };
        // After a moment at rest it goes on with the time it had left.
        let left = self.rest.filter(|r| now.saturating_duration_since(r.0) < PAUSE).map_or(longest(time), |r| r.1);
        if left < short {
            return;
        }
        let last = left < 2 * short;
        let more = last && !others.is_empty();
        let room = if last { left } else { left - short };
        let ids = if more {
            std::mem::take(&mut self.waiting)
        } else {
            self.waiting = others;
            own
        };
        self.turn = Some(Turn { ids, more, last, until: now + time.min(room), end: now + left, said: false });
    }
    fn lapse(&mut self, now: Instant) {
        if !self.held && self.turn.as_ref().is_some_and(|t| t.until <= now) {
            self.stop(now);
        }
    }
    fn stop(&mut self, now: Instant) {
        if let Some(t) = self.turn.take() {
            // A timer that comes late takes nothing from the others.
            let over = t.until.min(now);
            self.rest = Some((if self.held { now } else { over }, t.end.saturating_duration_since(over)));
        }
    }
    /// What is not in the list any more is not shown either.
    fn tidy(&mut self, now: Instant) {
        let there: HashSet<u32> = self.list.iter().map(|n| n.id).collect();
        self.waiting.retain(|id| there.contains(id));
        if let Some(t) = &mut self.turn {
            t.ids.retain(|id| there.contains(id));
            if t.ids.is_empty() {
                self.stop(now);
            }
        }
    }
}
fn sender(n: &Notice) -> (&str, &str) {
    (&n.app, &n.from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(s: f32) -> Duration {
        Duration::from_secs_f32(s)
    }
    fn note(id: u32, app: &str) -> Notice {
        let face = Some(Face { path: format!("secret face of {app}"), round: true });
        let words = Words { title: format!("secret title {id} of {app}"), body: format!("secret body of {app}"), face };
        Notice { id, app: app.into(), from: app.to_uppercase(), tag: None, at: id as i64, words: Some(words) }
    }
    fn rules(time: f32) -> Rules {
        Rules { time: secs(time), shows: Shows::All, apps: BTreeMap::new() }
    }

    /// Windows with its list, and the island with a clock that only goes when it is told to.
    struct Desk {
        island: Notices,
        windows: Vec<Notice>,
        start: Instant,
        now: Instant,
    }
    impl Desk {
        fn new(time: f32) -> Desk {
            let start = Instant::now();
            Desk { island: Notices::new(rules(time)), windows: vec![], start, now: start }
        }
        fn come(&mut self, new: Vec<Notice>) {
            let ids: Vec<u32> = new.iter().map(|n| n.id).collect();
            self.windows.extend(new);
            self.island.sync(self.windows.clone(), &ids, self.now);
        }
        /// On to that second, with a stop wherever the island wants one. Says when it came out, with what, and when it went.
        fn to(&mut self, s: f32) -> Vec<(f32, String)> {
            let (to, mut out) = (self.start + secs(s), vec![]);
            while let Some(t) = self.island.next().filter(|t| *t <= to) {
                assert!(t > self.now, "it would never get on");
                self.now = t;
                self.island.tick(t);
                out.push(((t - self.start).as_secs_f32(), self.sees()));
            }
            self.now = to;
            out
        }
        /// `app 3` for a message that stands for three, `+3 …` for the rest, and nothing at rest.
        fn sees(&self) -> String {
            match self.island.shown() {
                None => String::new(),
                Some(Shown::Message { newest, count }) => format!("{} {count}", newest.app),
                Some(Shown::More { count, from }) => format!("+{count} {from}"),
            }
        }
        fn newest(&self) -> u32 {
            let Some(Shown::Message { newest, .. }) = self.island.shown() else { panic!("no message") };
            newest.id
        }
        fn hold(&mut self, on: bool) {
            self.island.hold(on, self.now);
        }
        fn hush(&mut self, on: bool) {
            self.island.hush(on, self.now);
        }
    }
    fn seen(at: f32, what: &str) -> (f32, String) {
        (at, what.into())
    }

    #[test]
    fn one_message_is_shown_for_its_time() {
        let mut d = Desk::new(6.0);
        assert_eq!((d.sees().as_str(), d.island.next(), d.island.count()), ("", None, 0));
        d.come(vec![note(1, "chat")]);
        assert_eq!(d.sees(), "chat 1");
        assert!(d.to(5.99).is_empty());
        assert_eq!(d.sees(), "chat 1");
        assert_eq!(d.to(6.0), [seen(6.0, "")]);
        assert_eq!((d.island.next(), d.island.count()), (None, 1), "nothing to wait for at rest");
        // One that Windows had before is no news.
        d.windows.push(note(2, "mail"));
        d.island.sync(d.windows.clone(), &[], d.now);
        assert_eq!((d.sees().as_str(), d.island.next(), d.island.count()), ("", None, 2));
    }
    #[test]
    fn no_time_is_too_short_to_read() {
        let mut d = Desk::new(0.0);
        d.come(vec![note(1, "chat")]);
        assert_eq!(d.to(9.0), [seen(2.0, "")]);
    }
    #[test]
    fn those_of_one_sender_are_one() {
        let mut d = Desk::new(6.0);
        d.come(vec![note(1, "chat"), note(2, "chat")]);
        assert_eq!((d.sees().as_str(), d.newest()), ("chat 2", 2));
        d.to(4.0);
        d.come(vec![note(3, "chat")]);
        assert_eq!((d.sees().as_str(), d.newest()), ("chat 3", 3));
        assert_eq!(d.to(30.0), [seen(10.0, "")], "it has its own time to be read");
        // Two websites of a browser are two.
        let site = |id, s: &str| Notice { from: format!("Browser · {s}"), ..note(id, "browser") };
        d.come(vec![site(4, "a.example"), site(5, "b.example")]);
        assert_eq!((d.sees().as_str(), d.newest(), d.island.groups().len()), ("browser 1", 4, 3));
    }
    #[test]
    fn the_newest_can_be_read_before_it_goes() {
        // The first turn ends after 12 seconds at the latest.
        for (at, joins) in [(5.9, true), (9.9, true), (10.0, true), (10.1, false), (11.9, false)] {
            let mut d = Desk::new(6.0);
            d.come(vec![note(1, "chat")]);
            d.to(5.0);
            d.come(vec![note(2, "chat")]);
            d.to(5.5);
            d.come(vec![note(3, "chat")]);
            d.to(5.8);
            d.come(vec![note(4, "chat")]);
            d.to(at);
            if at < 11.8 {
                d.come(vec![note(5, "chat")]);
                assert_eq!(d.sees(), if joins { "chat 5" } else { "chat 4" }, "{at}");
            }
        }
    }
    #[test]
    fn others_wait_for_their_turn() {
        let mut d = Desk::new(6.0);
        d.come(vec![note(1, "chat")]);
        d.to(2.0);
        d.come(vec![note(2, "mail"), note(3, "shop")]);
        assert_eq!(d.sees(), "chat 1");
        d.to(3.0);
        d.come(vec![note(4, "mail")]);
        assert_eq!(d.to(60.0), [seen(6.0, "mail 2"), seen(12.0, "shop 1"), seen(18.0, "")]);
    }
    #[test]
    fn the_rest_of_a_burst_is_a_number() {
        let mut d = Desk::new(6.0);
        let apps = ["chat", "mail", "shop", "news", "mail", "mail"];
        d.come((0..30).map(|i| note(i + 1, apps[i as usize % 6])).collect());
        assert_eq!(d.sees(), "chat 5");
        assert_eq!(d.to(60.0), [seen(6.0, "mail 15"), seen(12.0, "+10 NEWS 5 · SHOP 5"), seen(18.0, "")]);
        assert_eq!((d.island.next(), d.island.count()), (None, 30));
        // What comes while the number is out makes it higher, whoever it is from.
        let mut d = Desk::new(6.0);
        d.come((1..=4).map(|i| note(i, apps[i as usize - 1])).collect());
        d.to(13.0);
        d.come(vec![note(5, "bank")]);
        assert_eq!((d.sees().as_str(), d.to(60.0)), ("+3 BANK · NEWS · SHOP", vec![seen(18.0, "")]));
    }
    #[test]
    fn many_have_less_time_each_than_one_alone() {
        let mut d = Desk::new(20.0);
        d.come(vec![note(1, "chat")]);
        assert_eq!(d.to(30.0), [seen(20.0, "")]);
        d.to(100.0);
        d.come((2..=6).map(|i| note(i, ["chat", "mail", "shop", "news", "bank"][i as usize - 2])).collect());
        assert_eq!(d.to(200.0), [seen(106.0, "mail 1"), seen(112.0, "+3 BANK · NEWS · SHOP"), seen(118.0, "")]);
    }
    /// The longest it is out without a pause, and the shortest pause, while something comes every `every` seconds.
    fn stream(time: f32, every: f32, apps: usize) -> (Duration, Duration) {
        let mut d = Desk::new(time);
        let (mut out, mut most, mut least) = (None, Duration::ZERO, Duration::MAX);
        let mut back: Option<Instant> = None;
        for i in 0..(120.0 / every) as u32 {
            let to = d.start + secs(i as f32 * every);
            loop {
                let shown = d.island.shown().is_some();
                match (shown, out) {
                    (true, None) => {
                        least = least.min(back.map_or(least, |b| d.now - b));
                        out = Some(d.now);
                    }
                    (false, Some(since)) => {
                        most = most.max(d.now - since);
                        (out, back) = (None, Some(d.now));
                    }
                    _ => {}
                }
                let Some(t) = d.island.next().filter(|t| *t <= to) else { break };
                d.now = t;
                d.island.tick(t);
            }
            d.now = to;
            d.come(vec![note(i + 1, ["chat", "mail", "shop", "news", "bank"][i as usize % apps])]);
        }
        (most, least)
    }
    #[test]
    fn it_is_never_out_for_longer_than_the_longest_time() {
        assert_eq!([2.0, 4.0, 6.0, 10.0, 20.0, 60.0].map(|t| longest(secs(t)).as_secs()), [6, 12, 18, 22, 32, 72]);
        for time in [2.0, 4.0, 6.0, 10.0, 20.0, 60.0] {
            for apps in 1..=5 {
                for every in [0.25, 0.5, 1.0] {
                    let (most, least) = stream(time, every, apps);
                    assert_eq!((most, least), (longest(secs(time)), PAUSE), "{time} s, {apps} apps, every {every} s: that long, but not longer");
                }
            }
        }
        // All at once is over sooner.
        for time in [2.0, 6.0, 20.0, 60.0] {
            let mut d = Desk::new(time);
            d.come((0..30).map(|i| note(i + 1, ["chat", "mail", "shop", "news", "bank"][i as usize % 5])).collect());
            assert_eq!(d.to(300.0).last(), Some(&seen(3.0 * f32::min(time, 6.0), "")));
        }
    }
    #[test]
    fn after_a_full_time_the_rest_comes_after_a_pause() {
        let mut d = Desk::new(6.0);
        d.come((1..=3).map(|i| note(i, ["chat", "mail", "shop"][i as usize - 1])).collect());
        d.to(17.0);
        d.come(vec![note(4, "chat")]);
        d.to(20.0);
        d.come(vec![note(5, "chat")]);
        assert_eq!(d.sees(), "", "it has just been out for long");
        assert_eq!(d.to(60.0), [seen(28.0, "chat 2"), seen(34.0, "")]);
    }
    #[test]
    fn a_moment_at_rest_is_no_pause() {
        // 6 seconds out, and so long back each time.
        let outs = |gap: f32| {
            let mut d = Desk::new(6.0);
            (0..6).map(|i| (d.to(i as f32 * (6.0 + gap)), d.come(vec![note(i + 1, "chat")]), d.sees()).2).filter(|s| !s.is_empty()).count()
        };
        assert_eq!((outs(9.9), outs(10.0)), (5, 6), "the fourth one has to wait");
    }
    #[test]
    fn nothing_runs_out_while_it_is_held() {
        let mut d = Desk::new(6.0);
        d.come(vec![note(1, "chat"), note(2, "mail")]);
        d.to(5.0);
        d.hold(true);
        assert_eq!((d.island.next(), d.to(500.0)), (None, vec![]));
        d.come(vec![note(3, "chat")]);
        assert_eq!((d.sees().as_str(), d.newest()), ("chat 2", 3), "what comes is still added");
        d.to(510.0);
        d.hold(false);
        assert_eq!(d.to(600.0), [seen(512.0, "mail 1"), seen(518.0, "")]);
        // Somebody who only passes takes nothing away and adds nothing.
        let mut d = Desk::new(6.0);
        d.come(vec![note(1, "chat")]);
        for (on, off) in [(1.0, 1.2), (2.0, 4.0)] {
            d.to(on);
            d.hold(true);
            d.to(off);
            d.hold(false);
        }
        assert_eq!(d.to(20.0), [seen(6.0, "")]);
        // At rest there is nothing to hold.
        d.hold(true);
        d.to(30.0);
        d.hold(false);
        assert_eq!((d.sees().as_str(), d.island.next()), ("", None));
    }
    #[test]
    fn what_was_held_leaves_the_others_their_time() {
        let mut d = Desk::new(6.0);
        d.come((1..=4).map(|i| note(i, ["chat", "mail", "shop", "news"][i as usize - 1])).collect());
        d.to(1.0);
        d.hold(true);
        d.to(100.0);
        d.hold(false);
        assert_eq!(d.to(200.0), [seen(102.0, "mail 1"), seen(108.0, "+2 NEWS · SHOP"), seen(114.0, "")]);
    }
    #[test]
    fn it_is_said_once() {
        let mut d = Desk::new(6.0);
        assert_eq!(d.island.say(), None);
        d.come(vec![note(1, "chat"), note(2, "chat"), note(3, "mail"), note(4, "shop"), note(5, "news")]);
        assert!(matches!(d.island.say(), Some(Shown::Message { newest, count: 2 }) if newest.id == 2 && newest.words.is_some()));
        d.come(vec![note(6, "chat")]);
        assert_eq!((d.sees().as_str(), d.island.say()), ("chat 3", None), "it belongs to the one that was said");
        d.to(13.0);
        assert_eq!(d.sees(), "+2 NEWS · SHOP");
        assert_eq!(d.island.say(), Some(Shown::More { count: 2, from: "NEWS · SHOP".into() }));
        assert_eq!(d.island.say(), None);
    }
    #[test]
    fn what_is_hidden_is_not_handed_out() {
        let mut d = Desk::new(6.0);
        d.come(vec![Notice { tag: Some("secret chat".into()), ..note(1, "chat") }, note(2, "mail")]);
        let out = |d: &mut Desk| {
            d.island.turn.as_mut().unwrap().said = false;
            format!("{:?} {:?} {:?}", d.island.shown(), d.island.say(), d.island.groups())
        };
        let of = |s: &str, app: &str| s.contains(&format!("of {app}"));
        for (shows, own, chat, mail) in
            [(Shows::All, None, true, true), (Shows::Sender, None, false, false), (Shows::All, Some(Shows::Sender), false, true), (Shows::Sender, Some(Shows::All), true, false)]
        {
            // Also for what is out already.
            d.island.set(Rules { shows, apps: own.map(|o| ("chat".to_string(), o)).into_iter().collect(), ..rules(6.0) });
            let s = out(&mut d);
            assert_eq!((of(&s, "chat"), of(&s, "mail")), (chat, mail), "{s}");
            assert!(!s.contains("secret chat") && s.contains("CHAT") && s.contains("MAIL"), "who it is from always, a tag never: {s}");
        }
    }
    #[test]
    fn while_it_is_hushed_they_are_only_counted() {
        let mut d = Desk::new(6.0);
        d.come(vec![note(1, "chat"), note(2, "mail")]);
        d.to(1.0);
        d.hush(true);
        assert_eq!((d.sees().as_str(), d.island.say(), d.island.next(), d.island.count()), ("", None, None, 2));
        d.come(vec![note(3, "chat")]);
        assert_eq!((d.sees().as_str(), d.island.next(), d.island.count()), ("", None, 3));
        d.hush(false);
        d.island.tick(d.now);
        assert_eq!((d.sees().as_str(), d.island.next()), ("", None), "nothing is told later");
        d.come(vec![note(4, "shop")]);
        assert_eq!(d.sees(), "shop 1");
    }
    fn ids(d: &Desk) -> Vec<Vec<u32>> {
        d.island.groups().iter().map(|g| g.iter().map(|n| n.id).collect()).collect()
    }
    #[test]
    fn the_list_has_the_newest_first() {
        let mut d = Desk::new(6.0);
        d.come(vec![note(1, "chat"), note(4, "mail"), note(2, "chat"), note(3, "shop"), note(5, "chat")]);
        assert_eq!((ids(&d), d.island.count()), (vec![vec![5, 2, 1], vec![4], vec![3]], 5));
        // Of two in the same second the later number is newer.
        d.come(vec![Notice { at: 5, ..note(6, "shop") }]);
        assert_eq!(ids(&d), [vec![6, 3], vec![5, 2, 1], vec![4]]);
        d.island.remove(&[2], d.now);
        assert_eq!(ids(&d), [vec![6, 3], vec![5, 1], vec![4]]);
        let shop: Vec<u32> = d.island.groups()[0].iter().map(|n| n.id).collect();
        d.island.remove(&shop, d.now);
        assert_eq!((ids(&d), d.island.count()), (vec![vec![5, 1], vec![4]], 3));
        d.island.clear(d.now);
        assert_eq!((ids(&d), d.island.count(), d.sees().as_str(), d.island.next()), (vec![], 0, "", None));
    }
    #[test]
    fn what_is_gone_is_not_shown() {
        let mut d = Desk::new(6.0);
        d.come(vec![note(1, "chat"), note(2, "chat"), note(3, "mail"), note(4, "shop")]);
        // Windows itself takes one away, and one that waits.
        d.windows.retain(|n| n.id != 2 && n.id != 3);
        d.come(vec![]);
        assert_eq!((d.sees().as_str(), d.newest(), d.island.count()), ("chat 1", 1, 2));
        // Without the last one the next has its turn at once.
        d.to(1.0);
        d.island.remove(&[1], d.now);
        assert_eq!((d.sees().as_str(), d.to(60.0)), ("shop 1", vec![seen(7.0, "")]));
    }
    #[test]
    fn one_that_is_replaced_keeps_its_place() {
        let tagged = |id| Notice { tag: Some("a".into()), ..note(id, "chat") };
        // Whether Windows still has the old one or not.
        for both in [false, true] {
            let mut d = Desk::new(6.0);
            d.come(vec![tagged(1), note(2, "chat"), note(3, "mail"), Notice { tag: Some("a".into()), ..note(4, "mail") }]);
            d.island.say();
            d.to(3.0);
            d.windows.retain(|n| both || n.id != 1);
            d.come(vec![tagged(5)]);
            assert_eq!((d.sees().as_str(), d.newest(), d.island.count(), ids(&d)), ("chat 2", 5, 4, vec![vec![5, 2], vec![4, 3]]), "{both}: the tag of another app is another one");
            assert_eq!((d.island.say(), d.to(8.9)), (None, vec![]), "it can be read, but is not said again");
            // One that still waits is not told twice.
            d.windows.retain(|n| both || n.id != 4);
            d.come(vec![Notice { tag: Some("a".into()), ..note(6, "mail") }]);
            assert_eq!(d.to(60.0), [seen(9.0, "mail 2"), seen(15.0, "")], "{both}");
        }
        // Alone it is out for longer instead of coming anew.
        let mut d = Desk::new(6.0);
        d.come(vec![tagged(1)]);
        d.island.say();
        d.to(3.0);
        d.windows.clear();
        d.come(vec![tagged(2)]);
        assert_eq!((d.sees().as_str(), d.newest(), d.island.say(), d.to(60.0)), ("chat 1", 2, None, vec![seen(9.0, "")]));
        // One that waits stays in front of those behind it.
        let mut d = Desk::new(6.0);
        d.come(vec![note(1, "mail"), tagged(2), note(3, "shop")]);
        d.windows.retain(|n| n.id != 2);
        d.come(vec![tagged(4)]);
        assert_eq!(d.to(60.0), [seen(6.0, "chat 1"), seen(12.0, "shop 1"), seen(18.0, "")]);
        // The same number with other words is the same message.
        let mut d = Desk::new(6.0);
        d.come(vec![note(1, "chat")]);
        d.windows[0].words = None;
        d.come(vec![]);
        let Some(Shown::Message { newest, count: 1 }) = d.island.shown() else { panic!() };
        assert_eq!((newest.words, d.island.count()), (None, 1));
        // One that has been shown before is shown again: its words are new.
        d.to(50.0);
        d.come(vec![tagged(2)]);
        d.to(100.0);
        d.windows.retain(|n| n.id != 2);
        d.come(vec![tagged(3)]);
        assert_eq!((d.sees().as_str(), d.island.count()), ("chat 1", 2));
    }
    #[test]
    fn only_so_many_are_kept() {
        let mut d = Desk::new(6.0);
        let many = KEPT as u32 + 50;
        d.come((1..=many).map(|i| note(i, "chat")).collect());
        assert_eq!((d.island.count(), d.sees()), (KEPT, format!("chat {KEPT}")));
        assert_eq!(ids(&d)[0], (51..=many).rev().collect::<Vec<_>>(), "the oldest go");
        // When there is room again they come back, and are no news.
        d.to(20.0);
        d.windows.retain(|n| n.id <= 60);
        d.come(vec![]);
        assert_eq!((d.island.count(), d.sees().as_str(), d.island.next()), (60, "", None));
    }
    #[test]
    fn a_timer_that_comes_late_does_no_harm() {
        let mut d = Desk::new(6.0);
        d.come(vec![note(1, "chat"), note(2, "mail"), note(3, "shop")]);
        for (late, sees) in [(6.4, "mail 1"), (12.9, "shop 1"), (19.5, "")] {
            d.now = d.start + secs(late);
            d.island.tick(d.now);
            assert_eq!(d.sees(), sees, "{late}");
        }
        // Too early is nothing, and neither is a night asleep.
        d.to(40.0);
        d.come(vec![note(4, "chat"), note(5, "mail")]);
        d.island.tick(d.now + secs(1.0));
        assert_eq!(d.sees(), "chat 1");
        d.now += secs(30_000.0);
        d.island.tick(d.now);
        assert_eq!(d.sees(), "mail 1");
    }

    /// The same numbers every time.
    struct Dice(u32);
    impl Dice {
        fn roll(&mut self, n: u32) -> u32 {
            self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
            (self.0 >> 16) % n
        }
    }
    #[test]
    fn whatever_happens_some_things_always_hold() {
        const APPS: [&str; 5] = ["chat", "mail", "shop", "news", "bank"];
        const SEEDS: u32 = 40;
        for seed in 0..SEEDS {
            let mut dice = Dice(seed);
            let mut d = Desk::new(6.0);
            let (mut id, mut held, mut hushed) = (0, false, false);
            let (mut set, mut slowest) = (rules(6.0), secs(6.0));
            // How long it has been out by itself since the last pause, and what may be added by those who pointed at it.
            let (mut out, mut extra, mut back) = (Duration::ZERO, Duration::ZERO, Some(d.now));
            // Not shown yet, though it should be.
            let mut owed: HashSet<u32> = HashSet::new();
            for step in 0..400 {
                match dice.roll(12) {
                    0..=4 => {
                        let mut new = vec![];
                        for _ in 0..[1, 1, 2, 9][dice.roll(4) as usize] {
                            id += 1;
                            let tag = (dice.roll(4) == 0).then(|| format!("secret {}", dice.roll(3)));
                            let n = Notice { tag, ..note(id, APPS[dice.roll(5) as usize]) };
                            let same = |o: &Notice| o.tag.is_some() && (&o.app, &o.tag) == (&n.app, &n.tag);
                            d.windows.retain(|o| !same(o));
                            new.retain(|o| !same(o));
                            new.push(n);
                        }
                        // Some come from an app that is muted.
                        let told: Vec<u32> = new.iter().map(|n| n.id).filter(|_| dice.roll(8) > 0).collect();
                        d.windows.extend(new);
                        d.island.sync(d.windows.clone(), &told, d.now);
                        owed.extend(told.iter().filter(|_| !hushed));
                    }
                    5 => {
                        // Windows drops some, or the user does. Now and then all of them go.
                        let share = [2, 5, 1][dice.roll(3) as usize];
                        let gone: Vec<u32> = d.windows.iter().map(|n| n.id).filter(|_| dice.roll(share) == 0).collect();
                        let more = d.windows.len() > KEPT;
                        d.windows.retain(|n| !gone.contains(&n.id));
                        // Older ones that did not fit in come with the next list.
                        if dice.roll(2) == 0 || more {
                            d.come(vec![]);
                        } else if d.windows.is_empty() {
                            d.island.clear(d.now);
                        } else {
                            d.island.remove(&gone, d.now);
                        }
                    }
                    6 | 7 => {
                        if held && d.island.shown().is_some() {
                            extra += AFTER;
                        }
                        held = !held;
                        d.hold(held);
                    }
                    8 if dice.roll(3) == 0 || hushed => {
                        hushed = !hushed;
                        d.hush(hushed);
                        owed.clear();
                    }
                    9 => {
                        let shows = |n| if n == 0 { Shows::All } else { Shows::Sender };
                        set.time = secs([2.0, 4.0, 6.0, 20.0][dice.roll(4) as usize]);
                        set.shows = shows(dice.roll(2));
                        set.apps = APPS.iter().map(|a| (a.to_string(), dice.roll(6))).filter(|a| a.1 < 2).map(|(a, n)| (a, shows(n))).collect();
                        slowest = slowest.max(set.time);
                        d.island.set(set.clone());
                    }
                    _ => {}
                }
                // Then some time goes by. The first round is what the step itself has done.
                let to = d.now + Duration::from_millis([0, 300, 2500, 9000][dice.roll(4) as usize]);
                loop {
                    let (shown, next) = (d.island.shown(), d.island.next());
                    let at = format!("seed {seed}, step {step}: {shown:?}");

                    // The counts are right, in all and for everybody.
                    let groups = d.island.groups();
                    let mut there: Vec<u32> = groups.iter().flatten().map(|n| n.id).collect();
                    there.sort_unstable();
                    let mut real: Vec<u32> = d.windows.iter().map(|n| n.id).collect();
                    real.sort_unstable();
                    let real = &real[real.len().saturating_sub(KEPT)..];
                    assert_eq!((there.as_slice(), d.island.count()), (real, real.len()), "{at}");
                    if let Some(t) = &d.island.turn {
                        let (Some(Shown::Message { count, .. }) | Some(Shown::More { count, .. })) = &shown else { panic!("{at}") };
                        assert!(*count > 0 && *count == t.ids.iter().collect::<HashSet<_>>().len() && t.ids.iter().all(|i| there.contains(i)), "{at}");
                        t.ids.iter().for_each(|i| _ = owed.remove(i));
                    }

                    // Nothing secret gets out.
                    let words = format!("{shown:?} {groups:?}");
                    assert!(!words.contains("\"secret 0") && !words.contains("\"secret 1") && !words.contains("\"secret 2"), "a tag: {at}");
                    for app in APPS.iter().filter(|a| set.apps.get(**a).copied().unwrap_or(set.shows) == Shows::Sender) {
                        assert!(!words.contains(&format!("of {app}")), "{app}: {at}");
                    }

                    // It is back in time, and rests.
                    assert!(out <= longest(slowest) + extra, "{out:?} {at}");
                    match (&shown, back) {
                        (Some(_), Some(since)) => {
                            if d.now - since >= PAUSE {
                                (out, extra) = (Duration::ZERO, Duration::ZERO);
                                slowest = set.time;
                            }
                            back = None;
                        }
                        (None, None) => back = Some(d.now),
                        _ => {}
                    }

                    // There is something to wait for only when something will happen.
                    assert!(next.is_none_or(|t| t > d.now), "{at}");
                    assert!(next.is_none() || !hushed && !there.is_empty() && !(held && shown.is_some()), "{at}");
                    assert!(shown.is_none() || next.is_some() || held, "{at}");
                    assert!(!hushed || shown.is_none(), "{at}");

                    let then = next.filter(|t| *t <= to).unwrap_or(to);
                    if shown.is_some() && !held {
                        out += then - d.now;
                    }
                    d.now = then;
                    if next != Some(then) {
                        break;
                    }
                    d.island.tick(then);
                }
            }
            // Left alone it comes to rest, and nobody has been forgotten.
            d.hold(false);
            for _ in 0..20 {
                if let Some(t) = &d.island.turn {
                    t.ids.iter().for_each(|i| _ = owed.remove(i));
                }
                let Some(t) = d.island.next() else { break };
                d.now = t;
                d.island.tick(t);
            }
            assert!(d.island.next().is_none() && d.island.shown().is_none(), "seed {seed}");
            owed.retain(|i| d.windows.iter().any(|n| n.id == *i));
            assert!(owed.is_empty() || d.windows.len() > KEPT, "seed {seed}: {owed:?}");
        }
    }
}
