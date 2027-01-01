//! The words of what is playing: for which songs lrclib.net is asked and when, and what is remembered of its answers.
//! Nothing in here is written down anywhere, and no name of a song goes into a message.
use crate::jobs::{Link, Msg};
use smooth_core::lyrics::{self, Habit, Line, Song};
use smooth_core::spotify::own_app;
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
    /// Played by Spotify's own app, which can tell a song shorter than it is.
    spotify: bool,
}
impl Id {
    /// `None` for what is hardly a song. Without a length nobody could tell which recording it is.
    pub fn of(t: &Track) -> Option<Id> {
        let id = Id { title: t.title.clone(), artist: t.artist.clone(), duration: t.duration, spotify: own_app(&t.app) };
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
    /// The answer is on its way, after so many that failed.
    Asked(usize),
    /// `None`: there are no words for it.
    Known(Option<Rc<Song>>),
    /// When, and how many in a row.
    Failed(Instant, usize),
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
    /// What Spotify's app leaves out of its lengths.
    habit: Habit,
    /// The open player has a place for the words beside it.
    pub beside: bool,
}
impl Lyrics {
    fn entry(&self, id: &Id) -> Option<&Entry> {
        self.kept.iter().find(|k| k.0 == *id).map(|k| &k.1)
    }
    pub fn words(&self, id: &Id) -> Words {
        match self.entry(id) {
            None | Some(Entry::Asked(_)) => Words::Coming,
            Some(Entry::Known(Some(s))) if !s.lines.is_empty() || !s.plain.is_empty() => Words::Here(s.clone()),
            Some(Entry::Known(_) | Entry::Failed(..)) => Words::None,
        }
    }
    /// A song that stands still does not go on asking until somebody answers.
    pub fn step(&self, id: &Id, playing: bool, now: Instant) -> Step {
        match self.entry(id) {
            None => Step::Ask,
            Some(Entry::Failed(at, n)) if playing => match lyrics::ask_again_in(*n, *at, now) {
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
        let failed = match self.entry(&id) {
            Some(Entry::Failed(_, n)) => *n,
            _ => 0,
        };
        self.put(id, Entry::Asked(failed));
    }
    /// Words that are there without anybody having been asked, for pictures and tests.
    pub fn made_up(&mut self, id: Id, lines: Vec<Line>) {
        let song = Song { duration: id.duration, lines, plain: vec![], instrumental: false };
        self.put(id, Entry::Known(Some(Rc::new(song))));
    }
    /// Keep the recording that fits from the answer for the song it was about, which need not be the one that is playing by
    /// now. An answer nobody waits for any more, because the switch is off since, is thrown away. Returns whether it was
    /// kept.
    pub fn answered(&mut self, id: Id, answer: Result<Vec<Song>, ()>, now: Instant) -> bool {
        let Some(Entry::Asked(failed)) = self.entry(&id) else { return false };
        let entry = match (answer, *failed) {
            (Ok(songs), _) => Entry::Known(self.pick(&id, &songs).cloned().map(Rc::new)),
            (Err(()), n) => Entry::Failed(now, n + 1),
        };
        self.put(id, entry);
        true
    }
    /// The recording for a song. What its recordings say about the player counts for this one already.
    fn pick<'a>(&mut self, id: &Id, songs: &'a [Song]) -> Option<&'a Song> {
        if !id.spotify {
            return lyrics::pick(songs, id.duration);
        }
        if let Some(short) = lyrics::shortfall(songs, id.duration) {
            self.habit.heard(short);
        }
        self.habit.pick(songs, id.duration)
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
            Ok(j) if j.trim_start().starts_with('[') => Ok(lyrics::songs(&j)),
            Err(e) if os::web::missing(&e) => Ok(vec![]),
            _ => Err(()),
        };
        link.send(Msg::Lyrics(id, answer));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::{song, track};

    fn id(title: &str) -> Id {
        Id { title: title.into(), artist: "Band".into(), duration: 200.0, spotify: false }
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
        assert!(l.answered(id("A"), Ok(vec![found("[00:01.00]one\n[00:02.00]two")]), now));
        assert!(matches!(l.words(&id("A")), Words::Here(_)) && matches!(l.words(&id("B")), Words::Coming));
        assert!(l.answered(id("B"), Ok(vec![]), now));
        assert!(matches!(l.words(&id("B")), Words::None));
        assert_eq!((l.step(&id("A"), true, later(9000)), l.step(&id("B"), true, later(9000))), (Step::Nothing, Step::Nothing));
    }
    #[test]
    fn an_error_is_not_the_last_word() {
        let (mut l, now) = (Lyrics::default(), Instant::now());
        // Soon at first, and then ever later.
        for wait in [5, 15, 60, 60] {
            l.asked(id("A"));
            assert!(matches!(l.words(&id("A")), Words::Coming));
            l.answered(id("A"), Err(()), now);
            assert!(matches!(l.words(&id("A")), Words::None));
            assert_eq!(l.step(&id("A"), true, now + Duration::from_secs(1)), Step::Wait(Duration::from_secs(wait - 1)));
            assert_eq!(l.step(&id("A"), true, now + Duration::from_secs(wait)), Step::Ask);
            // Nobody listens, so there is no hurry.
            assert_eq!(l.step(&id("A"), false, now + Duration::from_secs(wait)), Step::Nothing);
        }
        l.asked(id("A"));
        assert!(l.answered(id("A"), Ok(vec![found("[00:01.00]one\n[00:02.00]two")]), now));
        assert!(matches!(l.words(&id("A")), Words::Here(_)));
    }
    #[test]
    fn nothing_arrives_after_switching_off() {
        let mut l = Lyrics::default();
        l.asked(id("A"));
        l = Lyrics::default();
        assert!(!l.answered(id("A"), Ok(vec![]), Instant::now()));
        assert!(l.kept.is_empty());
    }
    /// Recordings of these lengths, so many of each, with made up words.
    fn recordings(lengths: &[(f64, usize)]) -> Vec<Song> {
        lengths.iter().flat_map(|&(duration, n)| std::iter::repeat_n(Song { duration, ..found("[00:01.00]la\n[00:02.00]di") }, n)).collect()
    }
    /// The length of the recording that is taken for a song of this player, told as `told` seconds long.
    fn heard(l: &mut Lyrics, app: &str, title: &str, told: f64, answer: &[(f64, usize)]) -> Option<f64> {
        let id = Id::of(&Track { title: title.into(), artist: "Band".into(), duration: told, ..track(app, true) }).unwrap();
        l.asked(id.clone());
        l.answered(id.clone(), Ok(recordings(answer)), Instant::now());
        match l.words(&id) {
            Words::Here(s) => Some(s.duration),
            _ => None,
        }
    }
    const FIRST: [(f64, usize); 4] = [(170.0, 1), (180.0, 1), (183.0, 1), (184.0, 12)];
    const SECOND: [(f64, usize); 7] = [(235.0, 1), (162.0, 1), (179.0, 1), (180.0, 2), (215.8, 1), (216.0, 4), (222.0, 9)];

    #[test]
    fn finds_the_words_while_spotify_crossfades() {
        let mut l = Lyrics::default();
        assert_eq!(heard(&mut l, "Spotify.exe", "A", 178.685, &FIRST), Some(180.0), "nothing is known yet");
        assert_eq!(heard(&mut l, "Spotify.exe", "B", 217.0, &SECOND), Some(222.0));
        assert_eq!(heard(&mut l, "Spotify.exe", "C", 178.685, &FIRST), Some(184.0));
        // Recordings that do not agree teach nothing, and the habit stays.
        let odd = [(200.0, 1), (205.0, 1)];
        assert_eq!(heard(&mut l, "Spotify.exe", "D", 200.0, &odd), Some(205.0));
        assert_eq!(heard(&mut l, "Spotify.exe", "E", 200.0, &odd), Some(205.0));
        // The switch is off again: after two songs the length told counts.
        heard(&mut l, "Spotify.exe", "F", 184.0, &FIRST);
        heard(&mut l, "Spotify.exe", "G", 222.0, &SECOND);
        assert_eq!(heard(&mut l, "Spotify.exe", "H", 217.0, &SECOND), Some(216.0));
    }
    #[test]
    fn other_players_tell_the_right_length() {
        let mut l = Lyrics::default();
        assert_eq!(heard(&mut l, "chrome.exe", "A", 217.0, &SECOND), Some(216.0));
        assert_eq!(heard(&mut l, "chrome.exe", "B", 217.0, &SECOND), Some(216.0));
        assert_eq!(heard(&mut l, "chrome.exe", "C", 217.0, &[(222.0, 9)]), None);
        // And they teach nothing about Spotify.
        assert_eq!(heard(&mut l, "Spotify.exe", "D", 217.0, &[(216.0, 1), (222.0, 1)]), Some(216.0));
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
        l.answered(id("A"), Ok(vec![Song { instrumental: true, ..found("") }]), Instant::now());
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
