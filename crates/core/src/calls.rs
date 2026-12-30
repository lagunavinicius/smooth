//! Which programs are in a call. A call begins when a program has the microphone while a window of it offers buttons below its
//! preview. It goes on for as long as those are there: some programs let go of the microphone when they are muted. A player with
//! buttons has no microphone, and with a program that has only the microphone there is nothing to press, so both are none.
//!
//! It is told what there is whenever some of that changes, and has no clock: one timer for `next` is enough, and none at rest.
use std::time::{Duration, Instant};

/// Some programs take their buttons away for a moment to put others there. So long the call is still there without any.
pub const GRACE: Duration = Duration::from_millis(1200);

/// A window whose program has put buttons there, or had some during a call.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub window: isize,
    /// The path of the program. Several windows can have the same.
    pub program: String,
    /// It has the microphone now.
    pub listens: bool,
    /// How many of its buttons are to be seen.
    pub buttons: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    /// The one with the buttons.
    pub window: isize,
    pub program: String,
    /// How many there were last, so that what shows them does not twitch while there are none.
    pub seats: usize,
    /// Since when there are none.
    gone: Option<Instant>,
}

/// The calls that go on, the one begun last first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Calls(Vec<Call>);

impl Calls {
    pub fn all(&self) -> &[Call] {
        &self.0
    }
    pub fn newest(&self) -> Option<&Call> {
        self.0.first()
    }
    /// All windows with buttons, and those of the calls that still exist. Says whether anything is different now.
    pub fn hear(&mut self, now: Instant, all: &[Offer]) -> bool {
        let was = self.0.clone();
        self.0.retain_mut(|c| {
            let own = all.iter().find(|o| o.window == c.window && o.program == c.program);
            // Another window of the program may have taken over, or be the only one left.
            let offers = own.into_iter().chain(all.iter().filter(|o| o.program == c.program)).find(|o| o.buttons > 0);
            if let Some(o) = offers {
                (c.window, c.seats, c.gone) = (o.window, o.buttons, None);
                return true;
            }
            own.is_some() && now < *c.gone.get_or_insert(now) + GRACE
        });
        for o in all.iter().filter(|o| o.listens && o.buttons > 0) {
            if !self.0.iter().any(|c| c.program == o.program) {
                self.0.insert(0, Call { window: o.window, program: o.program.clone(), seats: o.buttons, gone: None });
            }
        }
        self.0 != was
    }
    /// When to tell it again what there is, even if nothing changes.
    pub fn next(&self) -> Option<Instant> {
        self.0.iter().filter_map(|c| c.gone).min().map(|t| t + GRACE)
    }
}

/// Is a program one of those that have the microphone? Windows names them by their path, and those from the Store by the family
/// they belong to, which the id of the app begins with.
pub fn listens(microphone: &[String], path: &str, id: &str) -> bool {
    let family = id.split_once('!').map(|i| i.0);
    microphone.iter().any(|m| !m.is_empty() && (m.eq_ignore_ascii_case(path) || family.is_some_and(|f| m.eq_ignore_ascii_case(f))))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn offer(window: isize, program: &str, listens: bool, buttons: usize) -> Offer {
        Offer { window, program: program.into(), listens, buttons }
    }
    fn windows(c: &Calls) -> Vec<isize> {
        c.all().iter().map(|c| c.window).collect()
    }
    fn after(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn a_call_begins_with_the_microphone_and_goes_on_without_it() {
        let (mut c, t) = (Calls::default(), Instant::now());
        assert!(!c.hear(t, &[offer(1, "chat", false, 3)]) && c.newest().is_none(), "buttons alone are no call");
        assert!(!c.hear(t, &[offer(1, "chat", true, 0)]) && c.newest().is_none(), "nor is the microphone");
        assert!(c.hear(t, &[offer(1, "chat", true, 3)]) && windows(&c) == [1]);
        // Muted, for as long as somebody likes to be.
        assert!(!c.hear(t + after(500), &[offer(1, "chat", false, 3)]));
        assert!(!c.hear(t + after(9_000_000), &[offer(1, "chat", false, 3)]) && windows(&c) == [1]);
        assert_eq!(c.next(), None, "nothing runs while it goes on");
    }
    #[test]
    fn it_ends_when_the_buttons_stay_away() {
        for listens in [true, false] {
            let (mut c, t) = (Calls::default(), Instant::now());
            c.hear(t, &[offer(1, "chat", true, 3)]);
            let gone = [offer(1, "chat", listens, 0)];
            assert!(c.hear(t + after(100), &gone) && windows(&c) == [1], "it may be putting others there");
            assert_eq!(c.next(), Some(t + after(100) + GRACE));
            assert!(!c.hear(t + after(900), &gone), "hearing of it again does not make it longer");
            assert!(c.hear(t + after(100) + GRACE, &gone) && c.newest().is_none() && c.next().is_none());
            // They come back in time.
            c.hear(t, &[offer(1, "chat", true, 3)]);
            c.hear(t + after(100), &gone);
            assert_eq!(c.newest().unwrap().seats, 3, "what shows them keeps its size");
            assert!(c.hear(t + after(200), &[offer(1, "chat", false, 2)]) && c.next().is_none() && c.newest().unwrap().seats == 2);
            assert!(!c.hear(t + after(60_000), &[offer(1, "chat", false, 2)]));
        }
    }
    #[test]
    fn a_program_that_is_gone_takes_its_call_with_it() {
        let (mut c, t) = (Calls::default(), Instant::now());
        c.hear(t, &[offer(1, "chat", true, 3), offer(2, "meet", true, 2)]);
        assert!(c.hear(t, &[offer(2, "meet", true, 2)]) && windows(&c) == [2] && c.next().is_none());
        // Windows gives the number to another one.
        assert!(c.hear(t, &[offer(2, "player", false, 5)]) && c.newest().is_none());
    }
    #[test]
    fn a_player_with_buttons_is_no_call() {
        let (mut c, t) = (Calls::default(), Instant::now());
        let player = offer(9, "player", false, 3);
        assert!(!c.hear(t, &[player.clone(), offer(1, "chat", true, 0)]));
        assert!(c.hear(t, &[player.clone(), offer(1, "chat", true, 2)]) && windows(&c) == [1]);
        assert!(c.hear(t, &[player]) && c.newest().is_none());
    }
    #[test]
    fn the_call_begun_last_comes_first() {
        let (mut c, t) = (Calls::default(), Instant::now());
        c.hear(t, &[offer(1, "chat", true, 3)]);
        assert!(c.hear(t, &[offer(1, "chat", true, 3), offer(2, "meet", true, 2)]) && windows(&c) == [2, 1]);
        assert!(!c.hear(t, &[offer(2, "meet", false, 2), offer(1, "chat", true, 3)]), "which one is muted changes nothing");
        assert!(c.hear(t, &[offer(1, "chat", true, 3)]) && windows(&c) == [1]);
    }
    #[test]
    fn a_program_has_one_call_whichever_window_has_the_buttons() {
        let (mut c, t) = (Calls::default(), Instant::now());
        c.hear(t, &[offer(1, "chat", true, 0), offer(2, "chat", true, 3)]);
        assert_eq!(windows(&c), [2]);
        assert!(!c.hear(t, &[offer(1, "chat", true, 3), offer(2, "chat", true, 3)]), "it stays with the one it has");
        // The other one goes on with it, also while muted.
        assert!(c.hear(t, &[offer(1, "chat", false, 2)]) && windows(&c) == [1]);
    }
    #[test]
    fn whoever_has_the_microphone_is_known_by_path_or_family() {
        let mic = [r"C:\Apps\Chat\Chat.exe".to_string(), "Meet_8wekyb3d8bbwe".to_string(), String::new()];
        assert!(listens(&mic, r"c:\apps\chat\chat.exe", "") && listens(&mic, r"C:\Program Files\WindowsApps\Meet\meet.exe", "Meet_8wekyb3d8bbwe!App"));
        for (path, id) in [(r"C:\Apps\Chat\Update.exe", "com.chat"), ("", ""), (r"C:\Meet.exe", "Meet!App"), (r"C:\Meet.exe", "Meet_8wekyb3d8bbwe")] {
            assert!(!listens(&mic, path, id), "{path} {id}");
        }
    }
}
