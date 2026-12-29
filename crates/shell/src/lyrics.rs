//! The words of what is playing: for which songs lrclib.net is asked and when, and what is remembered of its answers.
//! Nothing in here is written down anywhere, and no name of a song goes into a message.
use crate::jobs::{Link, Msg};
use smooth_core::lyrics::{self, Line, Song};
use smooth_platform as os;
use smooth_platform::media::Track;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How long, in milliseconds, a song has to be there before anybody is asked. Those that are skipped are not asked about,
/// and players tell the length of a new one a moment after its name.
pub const SETTLED: u64 = 700;
/// So many songs are remembered.
const KEPT: usize = 24;
/// Clocks are not exact to the millisecond. A little later the next word has begun for certain.
const SURE: Duration = Duration::from_millis(5);

/// A song as its player names it.
#[derive(Clone, Debug)]
pub struct Id {
    title: String,
    artist: String,
    duration: f64,
}
impl Id {
    /// `None` for what is hardly a song. Without a length nobody could tell which recording it is.
    pub fn of(t: &Track) -> Option<Id> {
        let id = Id { title: t.title.clone(), artist: t.artist.clone(), duration: t.duration };
        (t.duration > 0.0 && id.address().is_some()).then_some(id)
    }
    fn address(&self) -> Option<String> {
        lyrics::address(&self.title, &self.artist, self.duration)
    }
}
impl PartialEq for Id {
    fn eq(&self, o: &Id) -> bool {
        // Some players find out the exact length only while playing.
        (&self.title, &self.artist) == (&o.title, &o.artist) && (self.duration - o.duration).abs() < 1.5
    }
}

enum Entry {
    /// The answer is on its way.
    Asked,
    /// `None`: there are no words for it.
    Known(Option<Rc<Song>>),
    Failed(Instant),
}

/// What is there to be shown for a song.
#[derive(Clone)]
pub enum Words {
    None,
    /// Nobody knows yet.
    Coming,
    Here(Rc<Song>),
}

/// What to do about a song.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Nothing,
    Ask,
    /// The last question has brought nothing, and it is too early for another.
    Wait(Duration),
}

#[derive(Default)]
pub struct Lyrics {
    /// The song that came last is at the end.
    kept: Vec<(Id, Entry)>,
    /// The open player has a place for the words beside it.
    pub beside: bool,
}
impl Lyrics {
    fn entry(&self, id: &Id) -> Option<&Entry> {
        self.kept.iter().find(|k| k.0 == *id).map(|k| &k.1)
    }
    pub fn words(&self, id: &Id) -> Words {
        match self.entry(id) {
            None | Some(Entry::Asked) => Words::Coming,
            Some(Entry::Known(Some(s))) if !s.lines.is_empty() || !s.plain.is_empty() => Words::Here(s.clone()),
            Some(Entry::Known(_) | Entry::Failed(_)) => Words::None,
        }
    }
    /// A song that stands still does not go on asking until somebody answers.
    pub fn step(&self, id: &Id, playing: bool, now: Instant) -> Step {
        match self.entry(id) {
            None => Step::Ask,
            Some(Entry::Failed(at)) if playing => match lyrics::ask_again_in(Some(*at), now) {
                Duration::ZERO => Step::Ask,
                left => Step::Wait(left),
            },
            Some(_) => Step::Nothing,
        }
    }
    fn put(&mut self, id: Id, e: Entry) {
        self.kept.retain(|k| k.0 != id);
        if self.kept.len() >= KEPT {
            self.kept.remove(0);
        }
        self.kept.push((id, e));
    }
    pub fn asked(&mut self, id: Id) {
        self.put(id, Entry::Asked);
    }
    /// Words that are there without anybody having been asked, for pictures and tests.
    pub fn made_up(&mut self, id: Id, lines: Vec<Line>) {
        let song = Song { duration: id.duration, lines, plain: vec![], instrumental: false };
        self.put(id, Entry::Known(Some(Rc::new(song))));
    }
    /// Keep the answer for the song it was about, which need not be the one that is playing by now. One nobody waits for
    /// any more, because the switch is off since, is thrown away. Returns whether it was kept.
    pub fn answered(&mut self, id: Id, answer: Result<Option<Song>, ()>, now: Instant) -> bool {
        let waited = matches!(self.entry(&id), Some(Entry::Asked));
        if waited {
            self.put(id, answer.map_or(Entry::Failed(now), |s| Entry::Known(s.map(Rc::new))));
        }
        waited
    }
}

/// Is there a place for the words beside the open player? While they are only being looked for, it stays as it `was`:
/// a panel that got narrower and wider again with every song could not be used.
pub fn beside(was: bool, words: &Words) -> bool {
    match words {
        Words::Here(_) => true,
        Words::Coming => was,
        Words::None => false,
    }
}
/// How long until another line begins, or with `word` another word of it. What comes after the `end` of the song is never reached: the clock of the
/// player stops there.
pub fn next_in(lines: &[Line], t: f64, end: f64, word: bool) -> Option<Duration> {
    let next = match lyrics::sung_at(lines, t).filter(|_| word) {
        Some(s) => s.next_at,
        None => lyrics::next_at(lines, t),
    }?;
    (next < end).then(|| Duration::from_secs_f64((next - t).max(0.0)) + SURE)
}

/// Ask for the words of a song. An answer that is not a list, from a network that wants to be signed in to, is none.
pub fn ask(link: &Link, id: Id) {
    let Some(url) = id.address() else { return };
    let link = link.clone();
    os::util::thread("lyrics", move || {
        let answer = match os::web::get(&url) {
            Ok(j) if j.trim_start().starts_with('[') => Ok(lyrics::pick(&lyrics::songs(&j), id.duration).cloned()),
            Err(e) if os::web::missing(&e) => Ok(None),
            _ => Err(()),
        };
        link.send(Msg::Lyrics(id, answer));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::song;

    fn id(title: &str) -> Id {
        Id { title: title.into(), artist: "Band".into(), duration: 200.0 }
    }
    fn found(lrc: &str) -> Song {
        Song { duration: 200.0, lines: lyrics::parse(lrc), plain: vec![], instrumental: false }
    }

    #[test]
    fn only_songs_have_words() {
        let named = |artist: &str, duration| Id::of(&Track { artist: artist.into(), duration, ..song(true) });
        assert!(named("Band", 200.0).is_some());
        assert!(named("Band", 0.0).is_none(), "a stream");
        assert!(named("Band", 5000.0).is_none() && named("", 200.0).is_none());
        assert_eq!(named("Band", 200.0), named("Band", 200.9));
        assert_ne!(named("Band", 200.0), named("Band", 230.0));
    }
    #[test]
    fn asks_once_for_a_song() {
        let (mut l, now) = (Lyrics::default(), Instant::now());
        let later = |s| now + Duration::from_secs(s);
        assert_eq!(l.step(&id("A"), true, now), Step::Ask);
        assert!(matches!(l.words(&id("A")), Words::Coming));
        l.asked(id("A"));
        assert_eq!(l.step(&id("A"), true, later(5)), Step::Nothing);
        // Meanwhile another song: the answer does not become its words.
        l.asked(id("B"));
        assert!(l.answered(id("A"), Ok(Some(found("[00:01.00]one\n[00:02.00]two"))), now));
        assert!(matches!(l.words(&id("A")), Words::Here(_)) && matches!(l.words(&id("B")), Words::Coming));
        assert!(l.answered(id("B"), Ok(None), now));
        assert!(matches!(l.words(&id("B")), Words::None));
        assert_eq!((l.step(&id("A"), true, later(9000)), l.step(&id("B"), true, later(9000))), (Step::Nothing, Step::Nothing));
    }
    #[test]
    fn an_error_is_not_the_last_word() {
        let (mut l, now) = (Lyrics::default(), Instant::now());
        l.asked(id("A"));
        l.answered(id("A"), Err(()), now);
        assert!(matches!(l.words(&id("A")), Words::None));
        assert_eq!(l.step(&id("A"), true, now + Duration::from_secs(20)), Step::Wait(Duration::from_secs(40)));
        assert_eq!(l.step(&id("A"), true, now + Duration::from_secs(60)), Step::Ask);
        // Nobody listens, so there is no hurry.
        assert_eq!(l.step(&id("A"), false, now + Duration::from_secs(60)), Step::Nothing);
    }
    #[test]
    fn nothing_arrives_after_switching_off() {
        let mut l = Lyrics::default();
        l.asked(id("A"));
        l = Lyrics::default();
        assert!(!l.answered(id("A"), Ok(None), Instant::now()));
        assert!(l.kept.is_empty());
    }
    #[test]
    fn remembers_the_last_songs() {
        let mut l = Lyrics::default();
        for n in 0..KEPT + 3 {
            l.asked(id(&n.to_string()));
        }
        assert_eq!(l.kept.len(), KEPT);
        assert!(l.entry(&id("2")).is_none() && l.entry(&id("3")).is_some());
    }
    #[test]
    fn the_panel_does_not_jump_between_songs() {
        let here = Words::Here(Rc::new(found("[00:01.00]one\n[00:02.00]two")));
        assert!(beside(false, &here) && beside(true, &Words::Coming));
        assert!(!beside(false, &Words::Coming) && !beside(true, &Words::None));
        // One that is known to be without words to read is the same as one that nobody knows.
        let mut l = Lyrics::default();
        l.asked(id("A"));
        l.answered(id("A"), Ok(Some(Song { instrumental: true, ..found("") })), Instant::now());
        assert!(matches!(l.words(&id("A")), Words::None));
    }
    #[test]
    fn wakes_for_the_next_word() {
        let mut lines = lyrics::parse("[00:10.00]one two\n[00:20.00]three");
        let ms = |l: &[Line], t| next_in(l, t, 200.0, true).map(|d| d.as_millis());
        // Before the first line, in the middle of one, at the very moment, and after the last.
        assert_eq!([0.0, 12.5, 20.0, 50.0].map(|t| ms(&lines, t)), [Some(10_005), Some(7_505), None, None]);
        lines[0].words = [(10.0, 0..4), (13.0, 4..7)].map(|(at, text)| lyrics::Word { at, until: None, text }).to_vec();
        assert_eq!([9.0, 10.0, 13.0].map(|t| ms(&lines, t)), [Some(1_005), Some(3_005), Some(7_005)]);
        // Words of a recording that goes on a little longer.
        assert_eq!((next_in(&lines, 19.0, 19.0, true), next_in(&lines, 19.0, 20.0, true)), (None, None));
        // Where only lines are shown, the words in them wake nobody.
        assert_eq!(next_in(&lines, 10.0, 200.0, false).map(|d| d.as_millis()), Some(10_005));
    }
}
