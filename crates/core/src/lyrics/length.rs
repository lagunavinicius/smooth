//! Which recording to take where the player tells a song shorter than it is. Spotify's own app does that while its
//! crossfade is on: by as many seconds as the songs overlap, 1 to 12. Where it is in the song it tells rightly.
use super::{best, pick, Song};

/// The longest crossfade, and half a second for lengths that are told in whole seconds.
const LONGEST: f64 = 12.5;
/// Lengths this close together are the same one.
const SAME: f64 = 1.0;
/// Two songs that are this close agree on how much is missing. Each of them is rounded.
const AGREE: f64 = 1.25;

/// The length that most of these recordings share, and how many do. Of two that are as common, the shorter.
fn shared(lengths: &[f64]) -> Option<(f64, usize)> {
    let near = |at: f64| lengths.iter().map(move |d| (d - at).abs()).filter(|off| *off <= SAME);
    lengths.iter().map(|&at| (at, near(at).count(), near(at).sum::<f64>())).min_by(|a, b| b.1.cmp(&a.1).then(a.2.total_cmp(&b.2)).then(a.0.total_cmp(&b.0))).map(|(at, count, _)| (at, count))
}
/// How many seconds are missing from the length `told` of a song, going by the length that at least three of its
/// recordings and clearly more than of any other share. `None` if they do not agree, or on a length no crossfade explains.
pub fn shortfall(songs: &[Song], told: f64) -> Option<f64> {
    let mut lengths: Vec<f64> = songs.iter().map(|s| s.duration).collect();
    let (at, count) = shared(&lengths).filter(|s| s.1 >= 3)?;
    lengths.retain(|d| (d - at).abs() > SAME);
    if shared(&lengths).is_some_and(|next| 2 * count < 3 * next.1) {
        return None;
    }
    let short = at - told;
    (told > 0.0 && (-SAME..=LONGEST).contains(&short)).then_some(if short > SAME { short } else { 0.0 })
}

/// What the last songs have said about how much the player leaves out. Two that agree make it its habit, also to leave
/// out nothing.
#[derive(Debug, Default)]
pub struct Habit {
    said: [Option<f64>; 2],
    short: Option<f64>,
}
impl Habit {
    pub fn heard(&mut self, short: f64) {
        if self.said.iter().flatten().any(|s| (s - short).abs() <= AGREE) {
            self.short = Some(short);
        }
        self.said = [self.said[1], Some(short)];
    }
    /// The recording for a song of a player with this habit. With one, the length it stands for comes before the length
    /// told. Without one, a longer recording is better than none. A shorter one is never taken.
    pub fn pick<'a>(&self, songs: &'a [Song], told: f64) -> Option<&'a Song> {
        if let Some(short) = self.short {
            return pick(songs, told + short).or_else(|| pick(songs, told));
        }
        pick(songs, told).or_else(|| {
            let longer = || songs.iter().filter(|s| told > 0.0 && s.duration > told && s.duration - told <= LONGEST);
            let (at, _) = shared(&longer().map(|s| s.duration).collect::<Vec<_>>())?;
            best(longer(), at)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn songs(lengths: &[(f64, usize)]) -> Vec<Song> {
        let song = |duration| Song { duration, lines: vec![], plain: vec!["la".into()], instrumental: false };
        lengths.iter().flat_map(|&(d, n)| std::iter::repeat_n(song(d), n)).collect()
    }
    /// As they were found for two songs that the player told 5 seconds short.
    fn first() -> Vec<Song> {
        songs(&[(170.0, 1), (180.0, 1), (183.0, 1), (184.0, 12)])
    }
    fn second() -> Vec<Song> {
        songs(&[(235.0, 1), (162.0, 1), (179.0, 1), (180.0, 2), (215.8, 1), (216.0, 4), (222.0, 9)])
    }
    fn taken(h: &Habit, s: &[Song], told: f64) -> Option<f64> {
        h.pick(s, told).map(|s| s.duration)
    }

    #[test]
    fn says_by_how_much_a_length_falls_short() {
        assert!((shortfall(&first(), 178.685).unwrap() - 5.315).abs() < 0.001);
        assert_eq!(shortfall(&second(), 217.0), Some(5.0));
        assert_eq!(shortfall(&first(), 184.6), Some(0.0));
        assert_eq!(shortfall(&first(), 171.0), None, "more than any crossfade");
        assert_eq!(shortfall(&first(), 190.0), None, "told longer than it is");
    }
    #[test]
    fn recordings_that_do_not_agree_say_nothing() {
        for odd in [&[][..], &[(205.0, 2)], &[(200.0, 1), (205.0, 1), (210.0, 1)], &[(200.0, 4), (206.0, 3)]] {
            assert_eq!(shortfall(&songs(odd), 199.0), None, "{odd:?}");
        }
    }
    #[test]
    fn finds_the_longer_recording() {
        let none = Habit::default();
        assert_eq!(taken(&none, &first(), 178.685), Some(180.0), "there is one at the length told");
        assert_eq!(taken(&none, &songs(&[(183.0, 1), (184.0, 3), (190.0, 1)]), 178.685), Some(184.0));
        assert_eq!(taken(&none, &songs(&[(170.0, 5), (192.0, 5)]), 178.685), None, "shorter, or too much longer");
    }
    #[test]
    fn learns_the_habit_from_two_songs() {
        let mut h = Habit::default();
        h.heard(shortfall(&first(), 178.685).unwrap());
        assert_eq!(taken(&h, &second(), 217.0), Some(216.0), "one song is not a habit");
        h.heard(shortfall(&second(), 217.0).unwrap());
        assert_eq!((taken(&h, &first(), 178.685), taken(&h, &second(), 217.0)), (Some(184.0), Some(222.0)));
        // Nothing that long: the length told will do.
        assert_eq!(taken(&h, &songs(&[(217.0, 1)]), 217.0), Some(217.0));
        // One song that says otherwise changes nothing, two do.
        h.heard(0.0);
        assert_eq!(taken(&h, &second(), 217.0), Some(222.0));
        h.heard(0.0);
        assert_eq!(taken(&h, &second(), 217.0), Some(216.0));
        assert_eq!(taken(&h, &songs(&[(222.0, 3)]), 217.0), None);
    }
}
