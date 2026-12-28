//! When each word of a line is sung. LRCLIB sends that as `lyricsfile`, YAML after a draft of a format
//! (github.com/tranxuanthang/lyricsfile). Only what it takes is read. Its lines often start at other times and break
//! elsewhere than those of `syncedLyrics`, so they are taken as a whole or not at all. A line with anything odd in
//! its words keeps just its own time, and a file with anything odd in its lines is left alone.
use super::{line_at, next_at, words, Line, LETTERS, LINES};
use std::ops::Range;

/// A longer file is not read at all. Half of it would be of no use.
const FILE: usize = 256 * 1024;
/// No song goes on for ten hours.
const LATEST: u32 = 36_000_000;
/// After a line has ended, this many seconds without the next one are a pause.
const PAUSE: f64 = 5.0;
/// How much sooner than the other words the file may stop. One that stops sooner has lost its end.
const SHORT: f64 = 15.0;

/// A word of a line, or a part of one.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    /// Seconds from the start of the song.
    pub at: f64,
    /// When it has been sung, if anything says so.
    pub until: Option<f64>,
    /// Where it stands in the text of its line, in bytes.
    pub text: Range<usize>,
}

/// The word that is being sung.
#[derive(Clone, Debug, PartialEq)]
pub struct SungWord {
    /// Its bytes in the text of the line. All that is in front of them has been sung. `0..0` ahead of the first word.
    pub text: Range<usize>,
    /// How much of it has been sung, from 0 to 1. It is 1 at once if nothing says how long the word lasts.
    pub through: f64,
    /// The second at which `through` gets to 1.
    pub until: Option<f64>,
}
/// How far the singing has come.
#[derive(Clone, Debug, PartialEq)]
pub struct Sung {
    pub line: usize,
    /// `None` if the words of this line have no times: the whole line is what is being sung.
    pub word: Option<SungWord>,
    /// The second at which another word or line begins.
    pub next_at: Option<f64>,
}
/// Where the singing is at `t`, unless the first line is still to come.
pub fn sung_at(lines: &[Line], t: f64) -> Option<Sung> {
    let line = line_at(lines, t)?;
    let words = &lines[line].words;
    let coming = words.partition_point(|w| w.at <= t);
    let word = (!words.is_empty()).then(|| match coming.checked_sub(1).map(|i| &words[i]) {
        Some(w) => {
            let through = w.until.filter(|u| *u > w.at).map_or(1.0, |u| ((t - w.at) / (u - w.at)).clamp(0.0, 1.0));
            SungWord { text: w.text.clone(), through, until: w.until }
        }
        None => SungWord { text: 0..0, through: 0.0, until: None },
    });
    let next_at = words.get(coming).map(|w| w.at).into_iter().chain(next_at(lines, t)).min_by(f64::total_cmp);
    Some(Sung { line, word, next_at })
}

/// One value the way it is written there: bare, or between single or double quotes.
fn scalar(s: &str) -> Option<String> {
    if let Some(q) = s.strip_prefix('\'') {
        let q = q.strip_suffix('\'')?;
        return q.split("''").all(|part| !part.contains('\'')).then(|| q.replace("''", "'"));
    }
    let Some(q) = s.strip_prefix('"') else {
        // Blocks, lists, tags and the like are not what a word looks like.
        let other = s.starts_with(['|', '>', '[', '{', '&', '*', '!', '%', '@', '`', '#']) || s.contains(" #");
        return (!other && !matches!(s, "" | "~" | "null")).then(|| s.to_string());
    };
    let mut chars = q.strip_suffix('"')?.chars();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        out.push(match c {
            '"' => return None,
            '\\' => match chars.next()? {
                c @ ('\\' | '"' | '/' | ' ') => c,
                't' => '\t',
                'n' => '\n',
                'r' => '\r',
                'N' => '\u{85}',
                '_' => '\u{a0}',
                'L' => '\u{2028}',
                'P' => '\u{2029}',
                // Emoji and other rare letters are written by their number.
                c @ ('x' | 'u' | 'U') => {
                    let n = match c {
                        'x' => 2,
                        'u' => 4,
                        _ => 8,
                    };
                    let hex: String = chars.by_ref().take(n).collect();
                    if hex.len() != n || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return None;
                    }
                    char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?
                }
                _ => return None,
            },
            c => c,
        });
    }
    Some(out)
}

#[derive(Default)]
struct RawWord {
    text: Option<String>,
    at: Option<f64>,
    until: Option<f64>,
}
#[derive(Default)]
struct RawLine {
    text: Option<String>,
    at: Option<f64>,
    until: Option<f64>,
    words: Vec<RawWord>,
    odd: bool,
}

/// What `lines:` holds, as far as it is of use.
fn read(file: &str) -> Vec<RawLine> {
    let mut out: Vec<RawLine> = vec![];
    // How far in the dashes of lines and of words are, and whether the words of a line are being listed.
    let (mut inside, mut line_dash, mut word_dash, mut listing) = (false, None, None, false);
    for l in file.lines() {
        let body = l.trim_start_matches(' ');
        let indent = l.len() - body.len();
        let body = body.trim_end();
        if body.is_empty() || body.starts_with('#') {
            continue;
        }
        let item = body.strip_prefix("- ");
        if indent == 0 && item.is_none() {
            inside = body == "lines:";
            continue;
        }
        if !inside {
            continue;
        }
        let of_word = match item {
            Some(_) if *line_dash.get_or_insert(indent) == indent => {
                if out.len() == LINES {
                    break;
                }
                out.push(RawLine::default());
                (word_dash, listing) = (None, false);
                false
            }
            Some(_) if listing && *word_dash.get_or_insert(indent) == indent => {
                let Some(line) = out.last_mut() else { continue };
                if line.words.len() == LETTERS {
                    line.odd = true;
                    listing = false;
                    continue;
                }
                line.words.push(RawWord::default());
                true
            }
            Some(_) => continue,
            None if listing && word_dash.is_some_and(|d| indent == d + 2) => true,
            None if line_dash.is_some_and(|d| indent == d + 2) => {
                listing = false;
                false
            }
            None => continue,
        };
        let Some(line) = out.last_mut() else { continue };
        let Some((key, value)) = item.unwrap_or(body).split_once(':') else { continue };
        let value = value.trim_start();
        let time = || value.parse::<u32>().ok().filter(|ms| *ms <= LATEST).map(|ms| f64::from(ms) / 1000.0);
        if of_word {
            let Some(word) = line.words.last_mut() else { continue };
            match key {
                "text" => {
                    word.text = scalar(value);
                    line.odd |= word.text.is_none();
                }
                "start_ms" => word.at = time(),
                "end_ms" => {
                    word.until = time();
                    line.odd |= word.until.is_none();
                }
                _ => {}
            }
        } else {
            match key {
                "text" => line.text = scalar(value),
                "start_ms" => line.at = time(),
                "end_ms" => line.until = time(),
                "words" => listing = value.is_empty(),
                _ => {}
            }
        }
    }
    out
}

/// The times of the words of one line, placed in `text`; `None` unless they join up to it and follow each other.
fn place(raw: &RawLine, joined: &str, text: &str) -> Option<Vec<Word>> {
    // The line lost the space around it.
    let lead = joined.len() - joined.trim_start().len();
    let place = |byte: usize| byte.saturating_sub(lead).min(text.len());
    let mut out = vec![];
    let (mut byte, mut last) = (0, 0.0);
    for (i, w) in raw.words.iter().enumerate() {
        let at = w.at?;
        if at < last || w.until.is_some_and(|u| u < at) {
            return None;
        }
        last = at;
        let from = place(byte);
        byte += w.text.as_ref()?.len();
        let until = w.until.or_else(|| match raw.words.get(i + 1) {
            Some(next) => next.at,
            None => raw.until.filter(|u| *u >= at),
        });
        if place(byte) > from {
            out.push(Word { at, until, text: from..place(byte) });
        }
    }
    Some(out)
}

/// The lines of `file`, with the times of their words.
fn lines(file: &str) -> Option<Vec<Line>> {
    let version = |l: &str| l.strip_prefix("version:").and_then(|v| scalar(v.trim())).is_some_and(|v| v == "1.0");
    // Another version may mean something else by the same words.
    if file.len() > FILE || !file.lines().any(version) {
        return None;
    }
    let mut out: Vec<Line> = vec![];
    // When the line before has ended.
    let mut ended = None;
    for raw in read(file) {
        let (at, text) = (raw.at?, words(raw.text.as_deref()?));
        // Out of order is also what a number looks like that was cut short.
        if out.last().is_some_and(|l| at < l.at) {
            return None;
        }
        if let Some(end) = ended.filter(|end| at - end >= PAUSE) {
            out.push(Line { at: end, text: String::new(), words: vec![] });
        }
        ended = raw.until.filter(|end| *end >= at);
        let joined: String = raw.words.iter().filter_map(|w| w.text.as_deref()).collect();
        let timed = !raw.odd && words(&joined) == text;
        let words = timed.then(|| place(&raw, &joined, &text)).flatten().unwrap_or_default();
        out.push(Line { at, text, words });
    }
    out.truncate(LINES);
    out.iter().any(|l| !l.words.is_empty()).then_some(out)
}
/// The lines of `file` if it times words and goes as far as `plain_times`, otherwise those.
pub(super) fn better(plain_times: Vec<Line>, file: &str) -> Vec<Line> {
    let last = |lines: &[Line]| lines.iter().rev().find(|l| !l.text.is_empty()).map_or(0.0, |l| l.at);
    match lines(file) {
        Some(timed) if timed.len() > 1 && last(&timed) >= last(&plain_times) - SHORT => timed,
        _ => plain_times,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{parse, pick, songs};
    use super::*;

    /// A file the way the server writes it. Every word is (text as written, milliseconds).
    fn file(lines: &[(u32, &[(&str, u32)])]) -> String {
        let mut f = "version: '1.0'\nmetadata:\n  title: t\nlines:\n".to_string();
        for (at, words) in lines {
            let text: String = words.iter().map(|w| scalar(w.0).unwrap()).collect();
            let text = text.trim().replace('\'', "''");
            f += &format!("- text: '{text}'\n  start_ms: {at}\n  end_ms: {}\n  words:\n", at + 4000);
            for (text, at) in words.iter() {
                f += &format!("  - text: {text}\n    start_ms: {at}\n");
            }
        }
        f + "plain: |-\n  - text: not a line\n  start_ms: 1\n"
    }
    /// The lines that come of `lrc` and `file`.
    fn timed(lrc: &str, file: &str) -> Vec<Line> {
        better(parse(lrc), file)
    }
    fn parts(l: &Line) -> Vec<&str> {
        l.words.iter().map(|w| &l.text[w.text.clone()]).collect()
    }

    #[test]
    fn joins_words_into_their_line() {
        for (text, written, want) in [
            ("blue blue sky", &["'blue '", "'blue '", "sky"][..], &["blue ", "blue ", "sky"][..]),
            ("שלום עולם", &["'שלום '", "עולם"], &["שלום ", "עולם"]),
            ("مرحبا يا", &["'مرحبا '", "يا"], &["مرحبا ", "يا"]),
            ("空と海", &["空", "と", "海"], &["空", "と", "海"]),
            ("nofoglight", &["nofo", "glight"], &["nofo", "glight"]),
            ("e\u{301}te\u{301} 👩\u{200d}🚀", &["\"e\\u0301te\\u0301 \"", "\"\\U0001F469\\u200D\\U0001F680\""], &["e\u{301}te\u{301} ", "👩\u{200d}🚀"]),
            ("it's \"so\" # 1: ok", &["'it''s '", "'\"so\" '", "'# '", "'1: '", "ok"], &["it's ", "\"so\" ", "# ", "1: ", "ok"]),
            ("a\\b", &["\"a\\\\\"", "b"], &["a\\", "b"]),
            ("in out", &["' '", "' in '", "'out '"], &["in ", "out"]),
        ] {
            let words: Vec<_> = written.iter().enumerate().map(|(i, w)| (*w, 1000 + i as u32 * 100)).collect();
            let l = lines(&file(&[(1000, &words)])).unwrap();
            assert_eq!(l[0].text, text);
            assert_eq!(parts(&l[0]), want, "{text}");
            assert_eq!(parts(&l[0]).concat(), l[0].text);
        }
    }
    #[test]
    fn says_how_far_the_singing_is() {
        let f = file(&[(10_000, &[("'one '", 10_500), ("two", 12_000)]), (18_000, &[("'one '", 18_000), ("two", 19_000)])]);
        let f = f.replace("plain:", "- text: three\n  start_ms: 30000\nplain:");
        let l = timed("[00:10.00]one two", &f);
        // It ends at 22 and the next one comes much later, so nobody sings in between.
        assert_eq!(l.iter().map(|l| (l.at, l.text.as_str())).collect::<Vec<_>>(), [(10.0, "one two"), (18.0, "one two"), (22.0, ""), (30.0, "three")]);
        let at = |t| sung_at(&l, t).unwrap();
        let word = |text, through, until| Some(SungWord { text, through, until });
        assert_eq!(sung_at(&l, 9.0), None);
        assert_eq!(at(10.0), Sung { line: 0, word: word(0..0, 0.0, None), next_at: Some(10.5) });
        assert_eq!(at(11.25), Sung { line: 0, word: word(0..4, 0.5, Some(12.0)), next_at: Some(12.0) });
        // The last word ends where its line does, and nothing changes until the next line.
        assert_eq!(at(13.0), Sung { line: 0, word: word(4..7, 0.5, Some(14.0)), next_at: Some(18.0) });
        assert_eq!(at(17.0).word, word(4..7, 1.0, Some(14.0)));
        // Sung again, with its own times.
        assert_eq!(at(18.5), Sung { line: 1, word: word(0..4, 0.5, Some(19.0)), next_at: Some(19.0) });
        assert_eq!(at(23.0), Sung { line: 2, word: None, next_at: Some(30.0) });
        // No word times: the line as a whole, with nothing made up.
        assert_eq!(at(31.0), Sung { line: 3, word: None, next_at: None });
    }
    #[test]
    fn reads_the_other_way_of_writing_it() {
        let f = "version: \"1.0\"\r\n\r\nlines:\r\n  - text: a b\r\n    start_ms: 1005\r\n    words:\r\n      - text: 'a '\r\n        start_ms: 1005\r\n        end_ms: 1200\r\n\r\n      - text: b\r\n        start_ms: 1500\r\n    end_ms: 1900\r\n";
        let l = lines(f).unwrap();
        assert_eq!(l[0].words, [Word { at: 1.005, until: Some(1.2), text: 0..2 }, Word { at: 1.5, until: Some(1.9), text: 2..3 }]);
    }
    #[test]
    fn keeps_to_the_line_when_something_is_odd() {
        let lrc = "[00:01.20]a b\n[00:05.00]c d";
        let good = file(&[(1000, &[("'a '", 1000), ("b", 1500)]), (5000, &[("'c '", 5000), ("d", 5500)])]);
        let got = timed(lrc, &good);
        assert_eq!((got[0].at, got[0].words.len(), got[1].words.len()), (1.0, 2, 2));
        // Something is wrong with one word: its line has none, the other keeps its own.
        for (from, to) in [
            ("start_ms: 1500", "start_ms: 900"),
            ("    start_ms: 1500\n", ""),
            ("start_ms: 1500", "start_ms: 99999999999999999999"),
            ("start_ms: 1500", "start_ms: -5"),
            ("start_ms: 1500", "start_ms: 1500\n    end_ms: 1400"),
            ("start_ms: 1500", "start_ms: 1500\n    end_ms: soon"),
            ("text: b", "text: x"),
            ("text: b", "text: |-\n      b"),
            ("text: b", "text: 'b"),
            ("text: b", "text: \"\\q\""),
            ("text: b", "text: \"\\U00D8\""),
            ("text: b", "other: b"),
        ] {
            assert!(good.contains(from), "{from}");
            let got = timed(lrc, &good.replacen(from, to, 1));
            assert_eq!((got[0].words.len(), got[1].words.len()), (0, 2), "{to}");
        }
        // Something is wrong with a line or the whole file: the other lines are taken.
        for (from, to) in [("start_ms: 1000\n  end_ms", "end_ms"), ("start_ms: 1000\n  end_ms", "start_ms: 6000\n  end_ms"), ("text: 'a b'", "text: \"a"), ("'1.0'", "'2.0'"), ("version: '1.0'\n", "")]
        {
            assert!(good.contains(from), "{from}");
            assert_eq!(timed(lrc, &good.replacen(from, to, 1)), parse(lrc), "{to}");
        }
        // Cut off anywhere, no word starts at a wrong time.
        for end in 0..good.len() {
            for l in timed(lrc, &good[..end]) {
                assert!(l.words.iter().all(|w| [1.0, 1.5, 5.0, 5.5].contains(&w.at)), "{end}: {l:?}");
            }
        }
        // One that stops long before the other words do has lost its end.
        let long = "[00:01.00]a b\n[01:00.00]c d";
        assert_eq!(timed(long, &good), parse(long));
        let many: Vec<_> = (0..LETTERS + 1).map(|i| ("a", 1000 + i as u32)).collect();
        assert_eq!(timed(lrc, &file(&[(1000, &many), (5000, &[("e", 5000)])]))[0].words, []);
        assert_eq!(timed(lrc, &(good.clone() + &"#".repeat(FILE))), parse(lrc));
        for odd in ["", "version: '1.0'", "version: '1.0'\nlines: []\n", "version: '1.0'\nlines:\n  words:\n- - -\n- words:\n  - text: a\n"] {
            assert_eq!(timed(lrc, odd), parse(lrc), "{odd}");
        }
    }
    #[test]
    fn prefers_word_times_only_between_equals() {
        let f = serde_json::to_string(&file(&[(1000, &[("a", 1000)]), (2000, &[("b", 2000)])])).unwrap();
        let one = |d: f64, f: &str| format!(r#"{{"duration":{d},"syncedLyrics":"[00:01.00]a\n[00:02.00]b","lyricsfile":{f}}}"#);
        let s = songs(&format!("[{},{},{}]", one(200.0, "null"), one(200.3, &f), one(202.0, &f)));
        assert_eq!(s.len(), 3);
        assert_eq!(pick(&s, 200.0).map(|s| s.duration), Some(200.3));
        let s = songs(&format!("[{},{}]", one(200.0, "7"), one(201.0, &f)));
        assert_eq!(pick(&s, 200.0).map(|s| s.duration), Some(200.0));
    }
}
