//! Where the names of the islands go while they are being arranged: near their island, on none of the others and on no other name.
use crate::{rect, Rect};

/// How high a name is.
pub const HIGH: f32 = 26.0;
/// How far the closest one is from its island, and from the edges of the screen.
const NEAR: f32 = 14.0;
const MARGIN: f32 = 8.0;
/// How far apart two of them are, side by side and one above the other, and how far they stay away from islands.
const BESIDE: f32 = 6.0;
const ABOVE: f32 = 4.0;
const OFF: f32 = 6.0;
/// On how many lines they can be, if there are that many islands next to each other.
const LEVELS: usize = 8;

/// Where a name is, and the line that leads from it to its island.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tag {
    pub rect: Rect,
    /// Thin, from the name up to the island. Empty when there is no straight way.
    pub line: Rect,
}

fn close(a: Rect, b: Rect, x: f32, y: f32) -> bool {
    a.x < b.right() + x && b.x < a.right() + x && a.y < b.bottom() + y && b.y < a.bottom() + y
}

#[derive(Clone, Copy, PartialEq)]
enum Way {
    Up,
    Down,
    Left,
    Right,
}

/// All that comes into question for an island, and how much is to be said against it.
fn choices((w, h): (f32, f32), r: Rect, long: f32) -> Vec<(Tag, f32)> {
    let (down, right) = (r.cy() < h / 2.0, r.cx() < w / 2.0);
    let upright = r.h > r.w * 1.2;
    let mut all = vec![];
    for way in [Way::Up, Way::Down, Way::Left, Way::Right] {
        let across = matches!(way, Way::Up | Way::Down);
        // Towards the middle there is room, and nobody looks for a name beyond its island.
        let inwards = if across { (way == Way::Down) == down } else { (way == Way::Right) == right };
        let against = [(across == upright) as u8 as f32 * 30.0, !inwards as u8 as f32 * 70.0].iter().sum::<f32>();
        for level in 0..LEVELS {
            if across {
                let gap = NEAR + level as f32 * (HIGH + 6.0);
                let y = if way == Way::Down { r.bottom() + gap } else { r.y - gap - HIGH };
                // It can lie to one side, as long as the line still meets it.
                let most = (long / 2.0 - HIGH / 2.0).max(0.0);
                for part in [0.0, -0.5, 0.5, -1.0, 1.0] {
                    let x = (r.cx() - long / 2.0 + part * most).clamp(MARGIN, (w - MARGIN - long).max(MARGIN)).round();
                    let at = rect(x, y.round(), long, HIGH);
                    let foot = r.cx().clamp(at.x + 6.0, (at.right() - 6.0).max(at.x + 6.0));
                    let (from, to) = if way == Way::Down { (r.bottom(), at.y) } else { (at.bottom(), r.y) };
                    let line = rect(foot - 0.75, from, 1.5, to - from);
                    all.push((Tag { rect: at, line }, against + level as f32 * 32.0 + part.abs() * 12.0));
                }
            } else {
                // Beside it, and from there a line higher or lower for each that is taken.
                for sign in if level == 0 { &[0.0][..] } else { &[-1.0, 1.0] } {
                    let x = if way == Way::Right { r.right() + NEAR } else { r.x - NEAR - long };
                    let at = rect(x.round(), (r.cy() - HIGH / 2.0 + sign * level as f32 * (HIGH + ABOVE)).round(), long, HIGH);
                    let (from, to) = if way == Way::Right { (r.right(), at.x) } else { (at.right(), r.x) };
                    let meets = at.cy() > r.y && at.cy() < r.bottom();
                    let line = if meets { rect(from, at.cy() - 0.75, to - from, 1.5) } else { Rect::default() };
                    all.push((Tag { rect: at, line }, against + level as f32 * 32.0 + if meets { 0.0 } else { 40.0 }));
                }
            }
        }
    }
    all
}

/// A name for each island, `long` units each. `held`: the one on the pointer. The others do not care about it, or their names
/// would flee wherever it goes. `home`: where it was taken from, which stays free. `panel`: what lies in front of them.
pub fn place(screen: (f32, f32), islands: &[(Rect, f32)], held: Option<usize>, home: Option<Rect>, panel: Option<Rect>) -> Vec<Tag> {
    let mut out: Vec<Option<Tag>> = vec![None; islands.len()];
    let mut order: Vec<usize> = (0..islands.len()).filter(|n| Some(*n) != held).collect();
    // From left to right and from the top down, so that a small change of one moves few of the others.
    let key = |n: &usize| (islands[*n].0.x + islands[*n].0.w / 2.0, islands[*n].0.y);
    order.sort_by(|a, b| key(a).partial_cmp(&key(b)).unwrap_or(std::cmp::Ordering::Equal));
    for n in order.into_iter().chain(held) {
        let (r, long) = islands[n];
        let others = || islands.iter().enumerate().filter(|(i, _)| held != Some(*i) || held == Some(n)).map(|(i, o)| (i, o.0));
        let placed: Vec<Tag> = out.iter().flatten().copied().collect();
        let inside = |t: Rect| t.x >= MARGIN - 0.5 && t.right() <= screen.0 - MARGIN + 0.5 && t.y >= MARGIN - 0.5 && t.bottom() <= screen.1 - MARGIN + 0.5;
        let free = |t: Rect| inside(t) && !others().map(|o| o.1).chain(home).any(|o| close(t, o, OFF, OFF)) && !placed.iter().any(|p| close(t, p.rect, BESIDE, ABOVE));
        let hidden = |t: Rect| panel.is_some_and(|p| close(t, p, OFF, OFF)) as u8 as f32 * 400.0;
        let crossed = |t: &Tag| {
            let on = |l: Rect, r: Rect| l.w > 0.0 && l.h > 0.0 && close(l, r, 0.0, 0.0);
            let names = placed.iter().filter(|p| on(t.line, p.rect) || on(p.line, t.rect)).count();
            let islands = others().filter(|(i, o)| *i != n && on(t.line, *o)).count();
            (names * 45 + islands * 60) as f32
        };
        let best = choices(screen, r, long).into_iter().filter(|(t, _)| free(t.rect)).map(|(t, bad)| (t, bad + hidden(t.rect) + crossed(&t))).min_by(|a, b| a.1.total_cmp(&b.1));
        out[n] = Some(best.map_or_else(|| Tag { rect: anywhere(screen, r, long, |t| free(t)), line: Rect::default() }, |b| b.0));
    }
    out.into_iter().flatten().collect()
}

/// The closest place on the whole screen that is free, when there is none beside the island.
fn anywhere((w, h): (f32, f32), r: Rect, long: f32, free: impl Fn(Rect) -> bool) -> Rect {
    const STEP: f32 = 15.0;
    let far = |t: Rect| (t.cx() - r.cx()).hypot(t.cy() - r.cy());
    let all = (0..(h / STEP) as usize).flat_map(|y| (0..(w / STEP) as usize).map(move |x| rect(MARGIN + x as f32 * STEP, MARGIN + y as f32 * STEP, long, HIGH)));
    all.filter(|t| free(*t)).min_by(|a, b| far(*a).total_cmp(&far(*b))).unwrap_or(rect(r.x, r.y, long, HIGH))
}

/// Where the panel goes: as close to the middle as it can without hiding an island. Where that is nowhere, it hides as little of them
/// as possible.
pub fn panel((w, h): (f32, f32), s: (f32, f32), islands: &[Rect]) -> Rect {
    const STEP: f32 = 12.0;
    let middle = (((w - s.0) / 2.0).round(), ((h - s.1) / 2.0 - 12.0).max(MARGIN).round());
    let hides = |r: Rect| -> f32 {
        let over = |o: &Rect| ((r.right() + NEAR).min(o.right()) - (r.x - NEAR).max(o.x)).max(0.0) * ((r.bottom() + NEAR).min(o.bottom()) - (r.y - NEAR).max(o.y)).max(0.0);
        islands.iter().map(over).sum()
    };
    let steps = |room: f32| -> Vec<f32> { (0..=(room / 2.0 / STEP).max(0.0) as i32).flat_map(|n| [n as f32 * STEP, n as f32 * -STEP]).collect() };
    let (across, down) = (steps(w - s.0), steps(h - s.1));
    let all = down.iter().flat_map(|y| across.iter().map(move |x| rect(middle.0 + x, middle.1 + y, s.0, s.1)));
    let on = |r: &Rect| r.x >= MARGIN && r.y >= MARGIN && r.right() <= w - MARGIN && r.bottom() <= h - MARGIN;
    let far = |r: &Rect| (r.x - middle.0).hypot(r.y - middle.1);
    let best = all.filter(on).map(|r| (hides(r), far(&r), r)).min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    best.map_or(rect(middle.0, middle.1, s.0, s.1), |b| b.2)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: (f32, f32) = (1920.0, 1080.0);
    const SMALL: (f32, f32) = (1366.0, 768.0);

    #[test]
    fn the_panel_steps_aside_for_an_island_in_the_middle() {
        let s = (560.0, 500.0);
        let free = panel(FULL, s, &[rect(8.0, 1030.0, 1900.0, 40.0)]);
        assert_eq!((free.cx(), free.cy()), (960.0, 528.0));
        for at in [rect(880.0, 520.0, 160.0, 40.0), rect(700.0, 300.0, 160.0, 40.0), rect(1000.0, 760.0, 200.0, 40.0)] {
            let r = panel(FULL, s, &[at]);
            assert!(!close(r, at, 0.0, 0.0), "{r:?} hides {at:?}");
            assert!(r.x >= 8.0 && r.right() <= 1912.0 && r.y >= 8.0 && r.bottom() <= 1072.0);
        }
        // There is no way around these, and it is there all the same.
        let wall: Vec<Rect> = (0..10).map(|n| rect(n as f32 * 140.0, 360.0, 130.0, 40.0)).collect();
        let r = panel(SMALL, s, &wall);
        assert!(r.x >= 8.0 && r.right() <= 1358.0 && r.y >= 8.0 && r.bottom() <= 760.0);
    }

    /// So many islands of these widths next to each other, beginning at `x`.
    fn row(x: f32, y: f32, wide: &[f32]) -> Vec<Rect> {
        let mut at = x;
        wide.iter()
            .map(|w| {
                let r = rect(at, y, *w, 38.0);
                at += w + 8.0;
                r
            })
            .collect()
    }
    fn column(x: f32, y: f32, high: &[f32]) -> Vec<Rect> {
        row(y, x, high).iter().map(|r| rect(r.y, r.x, r.h, r.w)).collect()
    }
    fn named(all: Vec<Rect>) -> Vec<(Rect, f32)> {
        all.into_iter().enumerate().map(|(n, r)| (r, 70.0 + (n * 37 % 110) as f32)).collect()
    }
    fn check(screen: (f32, f32), all: &[(Rect, f32)], panel: Option<Rect>, what: &str) -> Vec<Tag> {
        let tags = place(screen, all, None, None, panel);
        assert_eq!(tags.len(), all.len());
        for (n, t) in tags.iter().enumerate() {
            let r = t.rect;
            assert_eq!((r.w, r.h), (all[n].1, HIGH));
            assert!(r.x >= 0.0 && r.y >= 0.0 && r.right() <= screen.0 && r.bottom() <= screen.1, "{what}: {n} leaves the screen: {r:?}");
            assert!(all.iter().all(|o| !close(r, o.0, 0.0, 0.0)), "{what}: {n} covers an island: {r:?}");
            assert!(tags.iter().enumerate().all(|(m, o)| m == n || !close(r, o.rect, 0.0, 0.0)), "{what}: {n} covers a name: {r:?}");
        }
        tags
    }

    #[test]
    fn no_name_covers_an_island_or_another_name() {
        let narrow = [46.0; 14];
        for (name, screen) in [("full", FULL), ("small", SMALL), ("wide", (2752.0, 1152.0))] {
            let (w, h) = screen;
            for (at, y) in [("top", 8.0), ("bottom", h - 46.0)] {
                check(screen, &named(row(8.0, y, &narrow)), None, &format!("{name} {at} left"));
                check(screen, &named(row(w - 8.0 - 54.0 * 14.0, y, &narrow)), None, &format!("{name} {at} right"));
                check(screen, &named(row(200.0, y, &[320.0, 120.0, 60.0, 60.0, 90.0, 46.0, 46.0])), None, &format!("{name} {at} mixed"));
            }
            for (at, x) in [("left", 8.0), ("right", w - 46.0)] {
                check(screen, &named(column(x, 8.0, &[46.0; 13])), None, &format!("{name} {at}"));
                check(screen, &named(column(x, 60.0, &[300.0, 60.0, 90.0, 46.0])), None, &format!("{name} {at} mixed"));
            }
            // A bar, both sides, and some in each corner, one below the other.
            let mut all = row(8.0, h - 46.0, &[300.0, 60.0, 60.0, 60.0, 60.0, 240.0, 60.0, 60.0]);
            all.extend(column(8.0, 100.0, &[120.0, 90.0, 60.0]));
            all.extend(column(w - 46.0, 100.0, &[120.0, 90.0, 60.0]));
            all.extend([rect(w - 148.0, 8.0, 140.0, 38.0), rect(w - 148.0, 54.0, 140.0, 38.0), rect(8.0, 8.0, 90.0, 38.0)]);
            check(screen, &named(all), Some(rect(w / 2.0 - 280.0, h / 2.0 - 290.0, 560.0, 560.0)), name);
        }
    }
    #[test]
    fn islands_anywhere_never_hide_a_name() {
        // Made up, but the same every time.
        let mut seed = 7u32;
        let mut next = |most: f32| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 * most
        };
        for turn in 0..200 {
            let mut all: Vec<Rect> = vec![];
            while all.len() < 12 {
                let (long, stands) = (46.0 + next(200.0), next(1.0) > 0.7);
                let (w, h) = if stands { (38.0, long) } else { (long, 38.0) };
                let r = rect(8.0 + next(SMALL.0 - 16.0 - w), 8.0 + next(SMALL.1 - 16.0 - h), w, h);
                if !all.iter().any(|o| close(r, *o, 8.0, 8.0)) {
                    all.push(r);
                }
            }
            check(SMALL, &named(all), None, &turn.to_string());
        }
    }
    #[test]
    fn a_name_is_on_the_side_of_the_middle() {
        let at = |r: Rect| place(FULL, &[(r, 90.0)], None, None, None)[0];
        let (low, high) = (at(rect(900.0, 1034.0, 120.0, 38.0)), at(rect(900.0, 8.0, 120.0, 38.0)));
        assert_eq!((low.rect.bottom(), high.rect.y), (1034.0 - NEAR, 46.0 + NEAR));
        assert_eq!((low.rect.cx(), high.rect.cx()), (960.0, 960.0));
        // The line goes from one to the other.
        assert_eq!((low.line.y, low.line.bottom(), high.line.y, high.line.bottom()), (low.rect.bottom(), 1034.0, 46.0, high.rect.y));
        let (left, right) = (at(rect(8.0, 400.0, 38.0, 200.0)), at(rect(1874.0, 400.0, 38.0, 200.0)));
        assert_eq!((left.rect.x, right.rect.right(), left.rect.cy()), (46.0 + NEAR, 1874.0 - NEAR, 500.0));
        // In a corner it stays on the screen.
        assert_eq!(at(rect(1874.0, 8.0, 38.0, 38.0)).rect.right(), 1912.0);
    }
    #[test]
    fn those_that_stand_one_above_the_other_have_theirs_beside_them() {
        let two = [(rect(1772.0, 8.0, 140.0, 38.0), 80.0), (rect(1772.0, 54.0, 140.0, 38.0), 80.0)];
        let tags = place(FULL, &two, None, None, None);
        assert_eq!((tags[0].rect.right(), tags[0].rect.cy()), (1772.0 - NEAR, 27.0));
    }
    #[test]
    fn the_panel_hides_no_name_if_there_is_another_place() {
        let panel = rect(680.0, 300.0, 560.0, 500.0);
        let r = rect(900.0, 250.0, 120.0, 38.0);
        assert!(close(place(FULL, &[(r, 90.0)], None, None, None)[0].rect, panel, 0.0, 0.0));
        assert!(!close(place(FULL, &[(r, 90.0)], None, None, Some(panel))[0].rect, panel, 0.0, 0.0));
    }
    #[test]
    fn the_others_do_not_flee_from_the_one_on_the_pointer() {
        let mut all = named(row(500.0, 1034.0, &[120.0, 60.0, 60.0, 200.0]));
        let still = place(FULL, &all, None, None, None);
        all.push((rect(560.0, 980.0, 140.0, 38.0), 90.0));
        let now = place(FULL, &all, Some(4), None, None);
        assert_eq!(now[..4], still[..]);
        assert!(all.iter().all(|o| !close(now[4].rect, o.0, 0.0, 0.0)) && now[..4].iter().all(|o| !close(now[4].rect, o.rect, 0.0, 0.0)));
    }
    #[test]
    fn where_an_island_was_taken_from_no_name_goes() {
        let mut all = named(column(1700.0, 11.0, &[40.0, 40.0]));
        let (home, still) = (all[1].0, place(FULL, &all, None, None, None));
        all[1].0 = rect(900.0, 500.0, home.w, home.h);
        assert!(close(place(FULL, &all, Some(1), None, None)[0].rect, home, 0.0, 0.0), "without that it does");
        assert_eq!(place(FULL, &all, Some(1), Some(home), None)[0], still[0]);
    }
}
