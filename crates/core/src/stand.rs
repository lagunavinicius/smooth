//! How an island stands: out as usual, as a small summary at the edge of the screen, or as nothing but a mark there.
use crate::config::{Edge, Hide, Island};
use crate::layout::Placed;
use crate::{rect, Rect};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

/// A detail that hangs on the edge: a flat part in the middle, a soft end on both sides, and how high it is.
pub const FLAT: f32 = 40.0;
pub const END: f32 = 17.0;
pub const HIGH: f32 = 4.0;
/// How long all of a detail is, on the edge or not, and how far one that floats is from the edge.
pub const LONG: f32 = FLAT + 2.0 * END;
pub const NEAR: f32 = 3.0;
/// How high a summary is, and how far from the edge if there is nothing higher beside it.
pub const BRIEF: f32 = 26.0;
pub const LOW: f32 = 5.0;
/// How high it is where it is black and hangs on the edge.
pub const BRIEF_BLACK: f32 = 27.0;

/// What the user wants to see of an island while nobody needs it. Nothing chosen is not the same as `Full`: then it
/// hides with the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Rest {
    Full,
    Summary,
    Detail,
}
impl Rest {
    pub const ALL: &'static [Rest] = &[Rest::Full, Rest::Summary, Rest::Detail];
    /// What is chosen for an island. The notifications are out of the way unless told otherwise: they come out by themselves. A call
    /// is there only while there is one, and all of it is.
    pub fn of(chosen: &BTreeMap<Island, Rest>, i: Island) -> Option<Rest> {
        let first = match i {
            Island::Notifications => Some(Rest::Detail),
            Island::Call => Some(Rest::Full),
            _ => None,
        };
        chosen.get(&i).map(|r| if *r == Rest::Summary && !has_summary(i) { Rest::Full } else { *r }).or(first)
    }
}
/// These are nothing but buttons and icons, so there is nothing to sum up.
pub fn has_summary(i: Island) -> bool {
    !matches!(i, Island::Tray | Island::Wallpaper | Island::Desktops | Island::ShowDesktop)
}

/// Reads what is set for each island. A wrong entry, or one for an island this version does not have, loses only itself.
pub fn each<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<BTreeMap<Island, T>, D::Error> {
    let all = BTreeMap::<String, toml::Value>::deserialize(d)?;
    Ok(all.into_iter().filter_map(|(k, v)| Some((toml::Value::String(k).try_into().ok()?, v.try_into().ok()?))).collect())
}

/// Whom an island follows as long as nothing is chosen for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Follows {
    /// It is one of the row and leaves with the bar.
    Bar(Hide),
    /// It stands on its own, or is the one with the music, and gives way only to a window.
    Itself,
}

/// What decides how an island stands.
#[derive(Clone, Copy, Debug)]
pub struct Scene {
    pub rest: Option<Rest>,
    pub follows: Follows,
    /// It is at an edge of the screen. Only there is something to join a detail to.
    pub edge: bool,
    /// A window lies under it.
    pub covered: bool,
    /// The pointer is on it, on its detail, or has called the bar it is in.
    pub pointed: bool,
    /// A panel of it is open.
    pub open: bool,
    /// Something it has to tell now. What does not matter in full screen is left out before.
    pub news: bool,
    /// It is out now.
    pub out: bool,
    /// The pointer is on the row, or has only just left it.
    pub near: bool,
    /// Something on this screen is full screen.
    pub full: bool,
    /// Its detail does not touch the edge as long as nothing lies there.
    pub floats: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stand {
    Out,
    Summary,
    /// A mark that is a part of the edge of the screen.
    Detail,
    /// The same a little off the edge.
    Afloat,
    Away,
}
impl Stand {
    /// Is there nothing but a mark?
    pub fn small(self) -> bool {
        matches!(self, Stand::Detail | Stand::Afloat)
    }
    pub fn of(s: Scene) -> Stand {
        // Start and the volume can be called over a video too.
        if s.full && !s.open && !s.news {
            return Stand::Away;
        }
        // One that goes back makes the row shorter. While the pointer is there, that would pull the next one away from
        // under it, so they all wait and go together.
        if s.pointed || s.open || s.news || s.out && s.near {
            return Stand::Out;
        }
        match (s.rest, s.follows) {
            (Some(Rest::Full), _) => Stand::Out,
            (Some(Rest::Summary), _) if s.edge && !s.covered => Stand::Summary,
            // On a window it would look like something of that.
            (Some(Rest::Detail), _) if s.edge && s.floats && !s.covered => Stand::Afloat,
            // A summary would lie on the tabs of a browser; a detail leaves them free.
            (Some(_), _) if s.edge => Stand::Detail,
            // In the middle of the screen nothing can be a part of the edge. What has been put there stays, also over windows: there
            // is no edge either that would bring it back.
            (Some(_), _) => Stand::Summary,
            (_, Follows::Bar(Hide::Always)) => Stand::Away,
            (_, Follows::Bar(Hide::Covered)) if s.covered => Stand::Away,
            (_, Follows::Itself) if s.covered && s.edge => Stand::Detail,
            _ => Stand::Out,
        }
    }
}

/// How much of the edge is kept free of windows, for what is chosen for the islands of the row. `full` is the strip of a
/// whole bar and `low` how far summaries are from the edge. Those have the same room on both sides, and a detail lies on the windows: it is as thin as their frame.
pub fn strip(row: impl IntoIterator<Item = Option<Rest>>, full: f32, low: f32) -> f32 {
    let needs = |r| match r {
        None | Some(Rest::Full) => full,
        Some(Rest::Summary) => low + BRIEF + low.max(4.0),
        Some(Rest::Detail) => 0.0,
    };
    row.into_iter().map(needs).fold(0.0, f32::max)
}

/// Neighbours that are all details. They share one mark and come out together: nobody could tell which part of
/// something so short is whose.
#[derive(Clone, Debug, PartialEq)]
pub struct Run<K> {
    pub islands: Vec<K>,
    /// The part of the row they take when they are out.
    pub x: f32,
    pub w: f32,
    /// Their mark floats. One of them on a window is enough to keep all of it on the edge.
    pub afloat: bool,
}

/// The runs of a row. `how` tells how an island stands without the pointer, or a run would be gone as soon as it is
/// pointed at. An island in the corner is in the list, but further away than `gap`, and so nobody's neighbour.
pub fn runs<K: Copy>(row: &[Placed<K>], gap: f32, how: impl Fn(K) -> Stand) -> Vec<Run<K>> {
    let mut out: Vec<Run<K>> = vec![];
    for p in row.iter().filter(|p| how(p.kind).small()) {
        let afloat = how(p.kind) == Stand::Afloat;
        match out.last_mut().filter(|r| p.x - r.x - r.w < gap + 1.0) {
            Some(r) => {
                r.islands.push(p.kind);
                r.w = p.x + p.w - r.x;
                r.afloat &= afloat;
            }
            None => out.push(Run { islands: vec![p.kind], x: p.x, w: p.w, afloat }),
        }
    }
    out
}

impl<K> Run<K> {
    /// Where its detail begins: in the middle of the run, but whole, on a screen of that width.
    pub fn mark(&self, width: f32) -> f32 {
        (self.x + (self.w - LONG) / 2.0).clamp(0.0, (width - LONG).max(0.0))
    }
    /// How far that reaches from the edge.
    pub fn reach(&self) -> f32 {
        if self.afloat {
            NEAR + HIGH
        } else {
            HIGH
        }
    }
}

/// The parts of a detail for the `n` islands that share it: where each begins and how wide it is. They lie side by side
/// without a gap and without lying on each other, which would show on glass, and move apart from there. Whole units, so that the
/// end of one is the beginning of the next on any screen.
pub fn slices(long: f32, n: usize) -> Vec<(f32, f32)> {
    let at = |i: usize| (long * i as f32 / n as f32).round();
    (0..n).map(|i| (at(i), at(i + 1) - at(i))).collect()
}

/// Whether the pointer can leave `screen` for another one somewhere along this edge where `r` is. It does not stop there, so
/// whatever waits for it to rest would never see it. All in pixels of the desktop.
pub fn shared(screen: Rect, edge: Edge, r: Rect, screens: &[Rect]) -> bool {
    // The first row of pixels outside.
    let beyond = match edge {
        Edge::Top => rect(r.x, screen.y - 1.0, r.w, 1.0),
        Edge::Bottom => rect(r.x, screen.bottom(), r.w, 1.0),
        Edge::Left => rect(screen.x - 1.0, r.y, 1.0, r.h),
        Edge::Right => rect(screen.right(), r.y, 1.0, r.h),
    };
    screens.iter().any(|s| s.x < beyond.right() && beyond.x < s.right() && s.y < beyond.bottom() && beyond.y < s.bottom())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rect;

    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    #[serde(default)]
    struct Kept {
        #[serde(deserialize_with = "each")]
        rest: BTreeMap<Island, Rest>,
    }
    #[test]
    fn a_wrong_entry_loses_only_itself() {
        let c: Kept = toml::from_str("[rest]\npill = \"detail\"\ncpu = \"tiny\"\nmemory = 3\njukebox = \"detail\"\nscreen-time = \"summary\"\nai = \"full\"\n").unwrap();
        assert_eq!(c.rest, BTreeMap::from([(Island::Pill, Rest::Detail), (Island::ScreenTime, Rest::Summary), (Island::Ai, Rest::Full)]));
        assert_eq!(toml::from_str::<Kept>(&toml::to_string_pretty(&c).unwrap()).unwrap(), c);
        assert_eq!(toml::from_str::<Kept>("").unwrap(), Kept::default());
        assert!(toml::from_str::<Kept>("rest = 3").is_err(), "the section drops the key then");
    }
    #[test]
    fn what_cannot_be_summed_up_is_full() {
        for &i in Island::ALL {
            let of = |r| Rest::of(&BTreeMap::from([(i, r)]), i);
            let button = [Island::Tray, Island::Wallpaper, Island::Desktops, Island::ShowDesktop].contains(&i);
            assert_eq!(of(Rest::Summary), Some(if button { Rest::Full } else { Rest::Summary }), "{i:?}");
            assert_eq!((of(Rest::Full), of(Rest::Detail)), (Some(Rest::Full), Some(Rest::Detail)));
            let first = [(Island::Notifications, Rest::Detail), (Island::Call, Rest::Full)].into_iter().find(|f| f.0 == i).map(|f| f.1);
            assert_eq!(Rest::of(&BTreeMap::new(), i), first);
        }
    }

    const FOLLOWS: [Follows; 4] = [Follows::Bar(Hide::Never), Follows::Bar(Hide::Covered), Follows::Bar(Hide::Always), Follows::Itself];
    fn scenes() -> Vec<Scene> {
        let mut v = vec![];
        for rest in [None, Some(Rest::Full), Some(Rest::Summary), Some(Rest::Detail)] {
            for follows in FOLLOWS {
                for n in 0..512 {
                    let b = |i: u32| n >> i & 1 == 1;
                    v.push(Scene { rest, follows, edge: b(0), covered: b(1), pointed: b(2), open: b(3), news: b(4), out: b(5), near: b(6), full: b(7), floats: b(8) });
                }
            }
        }
        v
    }
    fn needed(s: &Scene) -> bool {
        s.pointed || s.open || s.news || s.out && s.near
    }
    #[test]
    fn what_is_needed_is_out_and_full_screen_takes_the_rest() {
        for s in scenes() {
            if s.full {
                assert_eq!(Stand::of(s), if s.open || s.news { Stand::Out } else { Stand::Away }, "{s:?}");
            } else if needed(&s) {
                assert_eq!(Stand::of(s), Stand::Out, "{s:?}");
            }
        }
    }
    #[test]
    fn what_came_out_waits_for_the_pointer_to_leave_the_row() {
        let s = Scene {
            rest: Some(Rest::Detail),
            follows: Follows::Bar(Hide::Never),
            edge: true,
            covered: false,
            pointed: false,
            open: false,
            news: false,
            out: false,
            near: false,
            full: false,
            floats: false,
        };
        assert_eq!(Stand::of(Scene { near: true, ..s }), Stand::Detail, "the pointer on another one does not call it");
        assert_eq!(Stand::of(Scene { near: true, out: true, ..s }), Stand::Out, "its news are over, or the pointer has moved on");
        assert_eq!(Stand::of(Scene { out: true, ..s }), Stand::Detail);
    }
    #[test]
    fn a_choice_wins_over_the_bar_wherever_it_is() {
        for s in scenes().into_iter().filter(|s| !s.full && !needed(s)) {
            let unset = Stand::of(Scene { rest: None, ..s });
            let wanted = match s.rest {
                Some(Rest::Full) => Stand::Out,
                Some(Rest::Summary) if s.edge && s.covered => Stand::Detail,
                Some(Rest::Summary) if s.edge => Stand::Summary,
                Some(Rest::Detail) if s.edge && s.floats && !s.covered => Stand::Afloat,
                Some(Rest::Detail) if s.edge => Stand::Detail,
                Some(_) => Stand::Summary,
                None => unset,
            };
            assert_eq!(Stand::of(s), wanted, "{s:?}");
            assert!(s.edge || !wanted.small(), "{s:?}");
        }
    }
    #[test]
    fn without_a_choice_the_row_leaves_with_the_bar_and_the_others_when_covered() {
        for s in scenes().into_iter().filter(|s| s.rest.is_none() && !s.full && !needed(s)) {
            let wanted = match (s.follows, s.covered, s.edge) {
                (Follows::Bar(Hide::Never), ..) | (Follows::Bar(Hide::Covered) | Follows::Itself, false, _) | (Follows::Itself, _, false) => Stand::Out,
                (Follows::Bar(_), ..) => Stand::Away,
                (Follows::Itself, true, true) => Stand::Detail,
            };
            assert_eq!(Stand::of(s), wanted, "{s:?}");
        }
    }
    #[test]
    fn the_strip_is_as_high_as_the_row_needs() {
        use Rest::*;
        let strip = |row: &[Option<Rest>]| strip(row.iter().copied(), 58.0, LOW);
        assert_eq!(strip(&[Some(Detail), None, Some(Summary)]), 58.0);
        assert_eq!(strip(&[Some(Summary), Some(Full)]), 58.0);
        assert_eq!(strip(&[Some(Detail), Some(Summary), Some(Detail)]), 36.0);
        assert_eq!(strip(&[Some(Summary)]), 36.0);
        assert_eq!(strip(&[Some(Detail), Some(Detail)]), 0.0);
        assert_eq!(strip(&[]), 0.0);
    }
    #[test]
    fn those_that_share_a_detail_lie_side_by_side() {
        for (long, n) in [57.0, LONG].into_iter().flat_map(|l| (1..=Island::ALL.len()).map(move |n| (l, n))) {
            let v = slices(long, n);
            assert_eq!((v.len(), v[0].0, v[n - 1].0 + v[n - 1].1), (n, 0.0, long));
            assert!(v.windows(2).all(|p| p[0].0 + p[0].1 == p[1].0) && v.iter().all(|s| s.1 >= 3.0 && s.1.fract() == 0.0), "{v:?}");
        }
        assert_eq!(slices(57.0, 2), [(0.0, 29.0), (29.0, 28.0)]);
    }
    fn row(stands: &str) -> Vec<Placed<(usize, char)>> {
        stands.chars().enumerate().map(|(i, c)| Placed { kind: (i, c), x: 100.0 + i as f32 * 108.0, w: 100.0 }).collect()
    }
    fn found(row: &[Placed<(usize, char)>]) -> Vec<Run<(usize, char)>> {
        runs(row, 8.0, |k| match k.1 {
            'd' => Stand::Detail,
            's' => Stand::Summary,
            'f' => Stand::Afloat,
            'a' => Stand::Away,
            _ => Stand::Out,
        })
    }
    #[test]
    fn neighbouring_details_share_a_mark() {
        let of = |s: &str| found(&row(s)).iter().map(|r| r.islands.iter().map(|k| k.0).collect::<Vec<_>>()).collect::<Vec<_>>();
        assert_eq!(of("ddoddsd"), [vec![0, 1], vec![3, 4], vec![6]]);
        assert_eq!(of("dad"), [[0], [2]]);
        assert_eq!(of("ddd"), [[0, 1, 2]]);
        assert!(of("ossa").is_empty() && of("").is_empty());
        let r = &found(&row("oddo"))[0];
        assert_eq!((r.x, r.w), (208.0, 208.0));
        assert_eq!((r.mark(1920.0) + 37.0, LONG), (312.0, 74.0), "in the middle of both");
    }
    #[test]
    fn a_shared_mark_floats_only_as_a_whole() {
        let of = |s: &str| found(&row(s)).iter().map(|r| (r.islands.len(), r.afloat, r.reach())).collect::<Vec<_>>();
        assert_eq!(of("fff"), [(3, true, 7.0)]);
        for one in ["dff", "fdf", "ffd", "ddd"] {
            assert_eq!(of(one), [(3, false, 4.0)], "{one}");
        }
        assert_eq!(of("fod"), [(1, true, 7.0), (1, false, 4.0)]);
    }
    #[test]
    fn a_capsule_sinks_under_a_window_and_rises_again() {
        let s = Scene {
            rest: Some(Rest::Detail),
            follows: Follows::Bar(Hide::Never),
            edge: true,
            covered: false,
            pointed: false,
            open: false,
            news: false,
            out: false,
            near: false,
            full: false,
            floats: true,
        };
        let over = Scene { covered: true, ..s };
        assert_eq!((Stand::of(s), Stand::of(over)), (Stand::Afloat, Stand::Detail));
        // The two kinds of detail differ in nothing else.
        for s in scenes() {
            let (a, b) = (Stand::of(Scene { floats: true, ..s }), Stand::of(Scene { floats: false, ..s }));
            assert!(a == b || (a, b, s.covered, s.rest) == (Stand::Afloat, Stand::Detail, false, Some(Rest::Detail)), "{s:?}");
        }
    }
    #[test]
    fn the_one_in_the_corner_has_no_neighbours() {
        let mut v = row("dd");
        v.push(Placed { kind: (2, 'd'), x: 1872.0, w: 40.0 });
        let r = found(&v);
        assert_eq!((r.len(), r[0].islands.len(), r[1].islands[0].0), (2, 2, 2));
        assert_eq!(r[1].mark(1920.0), 1846.0, "all of it is on the screen");
        let left = Run { islands: vec![0], x: 8.0, w: 40.0, afloat: false };
        assert_eq!((left.mark(1920.0), left.mark(50.0)), (0.0, 0.0));
    }
    #[test]
    fn only_a_screen_right_behind_the_edge_shares_it() {
        use Edge::{Bottom, Top};
        let main = rect(0.0, 0.0, 1920.0, 1080.0);
        let part = |from: f32, to: f32| rect(from, 500.0, to - from, 4.0);
        let on = |other: Rect, edge, from, to| shared(main, edge, part(from, to), &[main, other]);
        // Side by side, whatever their heights, and corner to corner.
        for other in [rect(1920.0, 0.0, 2560.0, 1440.0), rect(-1080.0, -400.0, 1080.0, 1920.0), rect(1920.0, 1080.0, 800.0, 600.0)] {
            for edge in [Bottom, Top] {
                assert!(!on(other, edge, 0.0, 1920.0), "{other:?}");
            }
        }
        // One above the other. The part of the upper one that reaches further is an outer edge.
        let above = rect(0.0, -1440.0, 2560.0, 1440.0);
        let from_above = |edge, from| shared(above, edge, part(from, from + 74.0), &[main, above]);
        assert!(on(above, Top, 900.0, 974.0) && !on(above, Bottom, 900.0, 974.0));
        assert!(from_above(Bottom, 900.0) && from_above(Bottom, 1900.0) && !from_above(Bottom, 1920.0) && !from_above(Top, 900.0));
        // Below and to the left: they share 0–400.
        let below = rect(-1520.0, 1080.0, 1920.0, 1200.0);
        assert!(on(below, Bottom, 0.0, 74.0) && on(below, Bottom, 399.0, 473.0) && !on(below, Bottom, 400.0, 474.0));
        // With a gap between them the pointer stops.
        assert!(!on(rect(0.0, 1081.0, 1920.0, 1080.0), Bottom, 0.0, 1920.0) && !on(rect(0.0, -1081.0, 1920.0, 1080.0), Top, 0.0, 1920.0));
        // Alone, there is nowhere to go.
        assert!(!shared(main, Bottom, part(0.0, 1920.0), &[main]) && !shared(main, Top, part(0.0, 1920.0), &[main]));
        // Any one of several.
        assert!(shared(main, Bottom, part(1000.0, 1074.0), &[main, rect(0.0, 1080.0, 960.0, 600.0), rect(960.0, 1080.0, 960.0, 600.0)]));
    }
    #[test]
    fn at_the_side_another_screen_can_be_beside_it() {
        let (main, right) = (rect(0.0, 0.0, 1920.0, 1080.0), rect(1920.0, 300.0, 1080.0, 1920.0));
        let on = |screen: Rect, edge, y: f32| shared(screen, edge, rect(screen.x, y, 4.0, 74.0), &[main, right]);
        // They share 300–1080, and one pixel of that is enough.
        assert_eq!([226.0, 227.0, 700.0].map(|y| on(main, Edge::Right, y)), [false, true, true]);
        assert_eq!([1079.0, 1080.0, 300.0].map(|y| on(right, Edge::Left, y)), [true, false, true]);
        // On the other side there is none, nor above and below.
        assert!(!on(main, Edge::Left, 700.0) && !on(right, Edge::Right, 700.0) && !on(main, Edge::Bottom, 700.0) && !on(right, Edge::Top, 300.0));
        // One below is not beside it.
        assert!(!shared(main, Edge::Right, rect(1916.0, 1000.0, 4.0, 74.0), &[main, rect(0.0, 1080.0, 1920.0, 1080.0)]));
    }
}
