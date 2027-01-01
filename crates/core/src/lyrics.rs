//! The words of a song and when each line of them is sung.
use crate::search::encode;
use serde_json::Value;
use std::ops::Range;
use std::time::{Duration, Instant};

mod length;
mod words;
pub use length::{shortfall, Habit};
pub use words::{sung_at, Sung, SungWord, Word};

// More than any song has. What is longer is cut, so that a broken answer cannot fill the memory.
const RECORDINGS: usize = 50;
const SOURCE: usize = 64 * 1024;
const LINES: usize = 2000;
const LETTERS: usize = 300;
/// The longest title or artist that is asked about.
const NAME: usize = 500;
/// A larger offset, in milliseconds, is a mistake.
const OFFSET: u32 = 600_000;
/// The seconds between two questions about a song, after the first one that failed, the second, and every other. Most failures pass
/// at once; a service that is down is not pressed.
const AGAIN: [u64; 3] = [5, 15, 60];

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Seconds from the start.
    pub at: f64,
    /// Empty while nobody sings.
    pub text: String,
    /// The times of its words, which join up to `text`. Empty if nobody has said.
    pub words: Vec<Word>,
}
/// One recording of a song.
#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    pub duration: f64,
    /// Empty if nobody has said when the lines are sung.
    pub lines: Vec<Line>,
    /// The words without times, only where there are no `lines`.
    pub plain: Vec<String>,
    /// Nobody sings in it at all.
    pub instrumental: bool,
}

/// Seconds in `mm:ss`, `mm:ss.xx` or `mm:ss:xx`.
fn time(s: &str) -> Option<f64> {
    let (m, rest) = s.split_once(':')?;
    let m: u32 = m.trim().parse().ok().filter(|m| *m < 600)?;
    let s: f64 = rest.trim().replacen(':', ".", 1).parse().ok()?;
    (s.is_finite() && (0.0..60.0).contains(&s)).then_some(m as f64 * 60.0 + s)
}
/// As much of `s` as is read, ending between two letters.
fn head(s: &str) -> &str {
    let mut end = s.len().min(SOURCE);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].trim_start_matches('\u{feff}')
}
/// A line without the space around it, and not without end.
fn words(s: &str) -> String {
    s.trim().chars().take(LETTERS).collect()
}
/// Lines like `[01:02.50] words`, with several times in front if they are sung again.
pub fn parse(lrc: &str) -> Vec<Line> {
    let (mut out, mut offset) = (vec![], 0.0);
    for l in head(lrc).lines() {
        let (mut rest, mut times) = (l.trim(), vec![]);
        while let Some((tag, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            if let Some(t) = time(tag) {
                times.push(t);
            } else if let Some(ms) = tag.strip_prefix("offset:").and_then(|o| o.trim().parse::<i32>().ok()).filter(|ms| ms.unsigned_abs() <= OFFSET) {
                offset = ms as f64 / 1000.0;
            } else {
                break;
            }
            rest = after.trim_start();
        }
        let text = words(rest);
        out.extend(times.into_iter().take(LINES - out.len()).map(|at| Line { at, text: text.clone(), words: vec![] }));
    }
    // A positive offset means the words come sooner.
    out.iter_mut().for_each(|l| l.at = (l.at - offset).max(0.0));
    out.sort_by(|a, b| a.at.total_cmp(&b.at));
    out.dedup();
    out
}

/// The title without what shops and video sites add to it.
fn plain(title: &str) -> String {
    const WORDS: [&str; 8] = ["feat", "featuring", "ft", "audio", "áudio", "explicit", "4k", "hd"];
    const BEGINNINGS: [&str; 7] = ["official", "video", "vídeo", "clipe", "lyric", "remaster", "visuali"];
    let extra = |s: &str| s.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| WORDS.contains(&w) || BEGINNINGS.iter().any(|b| w.starts_with(b)));
    let mut t = title.trim().to_string();
    while let Some(open) = t.char_indices().filter(|c| matches!(c.1, '(' | '[')).map(|c| c.0).find(|i| extra(t[*i..].split([')', ']']).next().unwrap_or(""))) {
        let end = t[open..].find([')', ']']).map_or(t.len(), |e| open + e + 1);
        t.replace_range(open..end, "");
    }
    if let Some((song, more)) = t.rsplit_once(" - ") {
        if extra(more) {
            t = song.to_string();
        }
    }
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        title.trim().to_string()
    } else {
        t
    }
}
/// Where to ask for a song; `None` for what is hardly one.
pub fn address(title: &str, artist: &str, duration: f64) -> Option<String> {
    let artist = artist.trim().trim_end_matches(" - Topic").trim_end_matches("VEVO").trim();
    if title.trim().is_empty() || title.len() > NAME || artist.is_empty() || artist.len() > NAME || duration > 0.0 && !(40.0..1200.0).contains(&duration) {
        return None;
    }
    // Video sites put the artist in front, and some channels leave out the spaces of the name. This goes before
    // anything else is cut away: "Video Games" behind it is the song.
    let name = |s: &str| s.split_whitespace().collect::<String>().to_lowercase();
    let (artist, title) = title.split_once(" - ").filter(|(a, _)| name(a) == name(artist)).unwrap_or((artist, title));
    Some(format!("https://lrclib.net/api/search?track_name={}&artist_name={}", encode(&plain(title)), encode(artist.trim())))
}
/// The recordings in an answer that have something to say: timed lines, plain words, or that there are none.
pub fn songs(json: &str) -> Vec<Song> {
    let v: Value = serde_json::from_str(json).unwrap_or_default();
    let song = |x: &Value| {
        let mut lines = parse(x["syncedLyrics"].as_str().unwrap_or(""));
        if lines.len() < 2 || lines.iter().all(|l| l.text.is_empty()) {
            lines = vec![];
        }
        lines = words::better(lines, x["lyricsfile"].as_str().unwrap_or(""));
        let mut plain = vec![];
        if lines.is_empty() {
            plain = head(x["plainLyrics"].as_str().unwrap_or("")).trim().lines().take(LINES).map(words).collect();
        }
        let instrumental = lines.is_empty() && plain.is_empty() && x["instrumental"].as_bool() == Some(true);
        let useful = !lines.is_empty() || !plain.is_empty() || instrumental;
        useful.then_some(Song { duration: x["duration"].as_f64()?, lines, plain, instrumental })
    };
    v.as_array().into_iter().flatten().take(RECORDINGS).filter_map(song).collect()
}
/// The recording that is as long as what is playing. In another one the words would come at the wrong time.
/// Of those, one with timed lines comes before one with plain words, and that before one without any. Between two
/// that are as far off, to the second, the one that also times the words wins.
pub fn pick(songs: &[Song], duration: f64) -> Option<&Song> {
    best(songs.iter(), duration)
}
fn best<'a>(songs: impl Iterator<Item = &'a Song>, duration: f64) -> Option<&'a Song> {
    let off = |s: &Song| (s.duration - duration).abs();
    let rank = |s: &Song| {
        if !s.lines.is_empty() {
            0
        } else if !s.plain.is_empty() {
            1
        } else {
            2
        }
    };
    let untimed = |s: &Song| s.lines.iter().all(|l| l.words.is_empty());
    songs
        .filter(|s| duration > 0.0 && off(s) <= 3.0)
        .min_by(|a, b| rank(a).cmp(&rank(b)).then(off(a).round().total_cmp(&off(b).round())).then(untimed(a).cmp(&untimed(b))).then(off(a).total_cmp(&off(b))))
}
/// The line at `t`, unless the first one is still to come.
pub fn line_at(lines: &[Line], t: f64) -> Option<usize> {
    lines.partition_point(|l| l.at <= t).checked_sub(1)
}
/// When the line after the one at `t` starts, if there is one.
pub fn next_at(lines: &[Line], t: f64) -> Option<f64> {
    lines.get(lines.partition_point(|l| l.at <= t)).map(|l| l.at)
}

/// What a player with several lines shows at one moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Around {
    /// The line being sung; `None` while the first one is still to come.
    pub current: Option<usize>,
    /// The numbers of the lines to show.
    pub shown: Range<usize>,
    /// The second at which this changes.
    pub next_at: Option<f64>,
}
/// The line at `t` with `before` lines in front of it and `after` behind it, as far as there are any. Ahead of the
/// first line, the `after` lines that are coming.
pub fn around(lines: &[Line], t: f64, before: usize, after: usize) -> Around {
    let current = line_at(lines, t);
    let shown = match current {
        Some(i) => i.saturating_sub(before)..i.saturating_add(after).saturating_add(1).min(lines.len()),
        None => 0..after.min(lines.len()),
    };
    Around { current, shown, next_at: next_at(lines, t) }
}

/// How long to wait before asking about a song once more, after so many questions in a row that `failed`, the last one at `last`.
pub fn ask_again_in(failed: usize, last: Instant, now: Instant) -> Duration {
    Duration::from_secs(AGAIN[failed.clamp(1, AGAIN.len()) - 1]).saturating_sub(now.saturating_duration_since(last))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_lines_in_order() {
        let l = parse("[ar:Somebody]\n[00:12.50] First\n[01:02.00][00:30:25] Again \n[00:20.00]\nno time\n[99] [00:61.0] odd\n[00:01.5");
        let want = [(12.5, "First"), (20.0, ""), (30.25, "Again"), (62.0, "Again")];
        assert_eq!(l, want.map(|(at, text)| Line { at, text: text.into(), words: vec![] }));
        assert_eq!(parse("[offset:500]\n[00:02.00]a\n[00:00.10]b").iter().map(|l| l.at).collect::<Vec<_>>(), [0.0, 1.5]);
        assert_eq!([0.0, 12.5, 29.0, 500.0].map(|t| line_at(&l, t)), [None, Some(0), Some(1), Some(3)]);
    }
    #[test]
    fn asks_for_the_song_itself() {
        for (title, want) in [
            ("Song (feat. Other) [Official Video]", "Song"),
            ("Song - 2011 Remaster", "Song"),
            ("Song (Part 2)", "Song (Part 2)"),
            ("Song - Live", "Song - Live"),
            ("Canção (Clipe Oficial", "Canção"),
            ("(Official Video)", "(Official Video)"),
            ("Song (Defeated)", "Song (Defeated)"),
            ("Song (Remastered 2009) [HD]", "Song"),
        ] {
            assert_eq!(plain(title), want);
        }
        assert_eq!(address("Band - A Song (Official Audio)", "Band - Topic", 200.0).unwrap(), "https://lrclib.net/api/search?track_name=A%20Song&artist_name=Band");
        // The words that are cut away can also be a part of the song.
        assert_eq!(address("A Band - Video Games (Official Video)", "A Band", 200.0).unwrap(), "https://lrclib.net/api/search?track_name=Video%20Games&artist_name=A%20Band");
        // Such channels are written without spaces.
        assert_eq!(address("A Band - Song", "ABandVEVO", 200.0).unwrap(), "https://lrclib.net/api/search?track_name=Song&artist_name=A%20Band");
        assert_eq!((address("Talk", "", 200.0), address("Talk", "Channel", 5000.0), address(" ", "x", 200.0)), (None, None, None));
    }
    #[test]
    fn takes_the_recording_of_the_same_length() {
        let s = songs(
            r#"[{"duration":200.0,"syncedLyrics":"[00:01.00]a\n[00:02.00]b"},{"duration":203.4,"syncedLyrics":"[00:03.00]c\n[00:04.00]d"},{"duration":201,"syncedLyrics":null},{"duration":201,"syncedLyrics":""}]"#,
        );
        assert_eq!(s.len(), 2);
        assert_eq!([199.0, 202.9, 210.0, 0.0].map(|d| pick(&s, d).map(|s| s.lines[0].text.as_str())), [Some("a"), Some("c"), None, None]);
        assert!(songs("<html>").is_empty());
    }
    #[test]
    fn gives_the_lines_around() {
        let l = parse("[00:10.00]one\n[00:20.00]two\n[00:20.00]zwei\n[00:30.00]three");
        let see = |t| around(&l, t, 1, 2);
        assert_eq!(see(0.0), Around { current: None, shown: 0..2, next_at: Some(10.0) });
        assert_eq!(see(10.0), Around { current: Some(0), shown: 0..3, next_at: Some(20.0) });
        // Of two lines at the same time the later one is current, and the next time is a later one.
        assert_eq!(see(25.0), Around { current: Some(2), shown: 1..4, next_at: Some(30.0) });
        assert_eq!(see(99.0), Around { current: Some(3), shown: 2..4, next_at: None });
        assert_eq!(around(&[], 5.0, usize::MAX, usize::MAX), Around { current: None, shown: 0..0, next_at: None });
        assert_eq!(around(&l, 99.0, usize::MAX, usize::MAX).shown, 0..4);
    }
    #[test]
    fn waits_before_asking_again() {
        let then = Instant::now();
        let after = |failed, s| ask_again_in(failed, then, then + Duration::from_secs(s)).as_secs();
        assert_eq!([0, 1, 5, 600].map(|s| after(1, s)), [5, 4, 0, 0]);
        assert_eq!([0, 1, 2, 3, 4, usize::MAX].map(|n| after(n, 0)), [5, 5, 15, 60, 60, 60]);
    }
    #[test]
    fn survives_odd_input() {
        for odd in ["", "[", "[]", "words", "[00:aa]a", "[-1:00.00]a", "[00:-1]a", "[00:nan]a", "[99999999999:00]a", "[600:00]a", "[offset:99999999999]"] {
            assert_eq!(parse(odd), [], "{odd}");
        }
        assert_eq!(parse("\u{feff}[00:01.00]a\r\n[00:01.00]a")[..], [Line { at: 1.0, text: "a".into(), words: vec![] }]);
        assert_eq!(parse("[offset:2000000000]\n[00:05.00]a")[0].at, 5.0);
        assert_eq!(parse("[offset:-500]\n[00:05.00]a")[0].at, 5.5);
        let long = parse(&format!("[00:01.00]{}", "é".repeat(SOURCE)));
        assert_eq!(long[0].text.chars().count(), LETTERS);
        let many: String = (0..LINES + 10).map(|i| format!("[{}:{:02}]a\n", i / 60, i % 60)).collect();
        assert_eq!(parse(&many).len(), LINES);
        assert_eq!(address(&"a".repeat(NAME + 1), "Band", 200.0), None);
        for odd in ["", "null", "{}", r#"{"code":404}"#, "[1,null,[]]", r#"[{"duration":"200","plainLyrics":"a"}]"#] {
            assert_eq!(songs(odd), [], "{odd}");
        }
    }
    #[test]
    fn knows_plain_words_and_instrumentals() {
        let s = songs(
            r#"[{"duration":200,"instrumental":true,"syncedLyrics":null,"plainLyrics":null},
                {"duration":201,"plainLyrics":"one\n\ntwo\n"},
                {"duration":202,"syncedLyrics":"[00:01.00]a\n[00:02.00]b","plainLyrics":"a\nb"},
                {"duration":300,"syncedLyrics":"[00:01.00]\n[00:02.00]","plainLyrics":""}]"#,
        );
        assert_eq!(s.len(), 3);
        assert_eq!((s[1].plain.join("|"), s[1].lines.len(), s[2].plain.len()), ("one||two".into(), 0, 0));
        // Timed lines come first, even from a recording that is a little further off.
        assert_eq!(pick(&s, 200.0).map(|s| s.duration), Some(202.0));
        assert_eq!(pick(&s[..2], 200.0).map(|s| s.duration), Some(201.0));
        assert!(pick(&s[..1], 200.0).is_some_and(|s| s.instrumental));
    }
}
