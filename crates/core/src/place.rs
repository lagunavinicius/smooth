//! Islands that stand anywhere on the screen: where that is, what draws them there, and which way they open.
//!
//! `area` is always the screen within its margins, in units of the interface.
use crate::config::Edge;
use crate::{rect, Rect};
use serde::{Deserialize, Deserializer, Serialize};

/// How close to a line the magnet takes an island.
pub const REACH: f32 = 12.0;
/// How far an island is pulled out of the row before it comes loose, and how close it gets to be one of the row again.
/// Were they the same, it would jump in and out at the limit.
const LEAVE: f32 = 32.0;
pub const DOCK: f32 = 16.0;
/// How far the middle of an island is from the edge of the screen it stands upright on.
const HALF: f32 = 20.0;

/// A point of the screen, and the same point of an island.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Anchor {
    TopLeft,
    Top,
    TopRight,
    Left,
    Middle,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}
impl Anchor {
    /// In rows, from the top left.
    pub const ALL: [Anchor; 9] = [Anchor::TopLeft, Anchor::Top, Anchor::TopRight, Anchor::Left, Anchor::Middle, Anchor::Right, Anchor::BottomLeft, Anchor::Bottom, Anchor::BottomRight];
    /// How far along the width and the height it is, 0–1.
    fn share(self) -> (f32, f32) {
        ((self as usize % 3) as f32 / 2.0, (self as usize / 3) as f32 / 2.0)
    }
}

/// Where a free island stands: next to an anchor, so that it keeps its place when the screen or the island changes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub anchor: Anchor,
    /// From the anchor inwards; from the middle to the right and down.
    #[serde(deserialize_with = "offset")]
    pub x: f32,
    #[serde(deserialize_with = "offset")]
    pub y: f32,
}

fn offset<'de, D: Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
    let v = f32::deserialize(d)?;
    // No desktop of Windows is larger than this. What is no number is not less than anything either.
    if v.abs() <= 32768.0 {
        Ok(v)
    } else {
        Err(serde::de::Error::custom("not a place on a screen"))
    }
}

impl Place {
    /// Kept as it is, even if part of it is not on the screen.
    pub fn of(r: Rect, area: Rect) -> Place {
        let ((col, x), (row, y)) = (anchored(r.x - area.x, r.w, area.w), anchored(r.y - area.y, r.h, area.h));
        Place { anchor: Anchor::ALL[row * 3 + col], x, y }
    }
    /// Where an island of that size is now, always on the screen.
    pub fn lay(self, size: (f32, f32), area: Rect) -> Rect {
        let (across, down) = self.anchor.share();
        let along = |share: f32, off: f32, room: f32| room * share + if share == 1.0 { -off } else { off };
        within(rect(area.x + along(across, self.x, area.w - size.0), area.y + along(down, self.y, area.h - size.1), size.0, size.1), area)
    }
}

impl Place {
    /// The middle of the upper edge, where the music hangs from the beginning.
    pub const TOP: Place = Place { anchor: Anchor::Top, x: 0.0, y: 0.0 };
    /// The edge it is nearer to, so that whatever opens there opens away from that. In the very middle it is the upper one.
    pub fn side(self) -> Edge {
        match self.anchor as usize / 3 {
            0 => Edge::Top,
            1 if self.y <= 0.0 => Edge::Top,
            _ => Edge::Bottom,
        }
    }
    /// The same for something of it that is as deep as that, where an island is only as deep as `line`: it opens away from its side
    /// and lies over all of the island. Dropped files need that, or Windows says that they have left as soon as it opens.
    pub fn open(self, (w, h): (f32, f32), line: f32, area: Rect) -> Rect {
        let r = self.lay((w, line), area);
        within(rect(r.x, if self.side() == Edge::Bottom { r.bottom() - h } else { r.y }, w, h), area)
    }
    /// The edge it is at, on every screen and in every size. In a corner that is the upper or the lower one, unless that is `taken`,
    /// by the bar. Only the distance counts: something high up at the side is there as well as something in the middle of it.
    pub fn edge(self, taken: Edge) -> Option<Edge> {
        let near = |third: usize, off: f32, first: Edge, last: Edge| (third != 1 && off <= REACH).then_some(if third == 0 { first } else { last });
        let (column, row) = (self.anchor as usize % 3, self.anchor as usize / 3);
        [near(row, self.y, Edge::Top, Edge::Bottom), near(column, self.x, Edge::Left, Edge::Right)].into_iter().flatten().find(|e| *e != taken)
    }
}

/// In one direction: which anchor, and how far from it. The third its middle is in decides, unless the island is
/// exactly at one of the anchors: a very wide one can touch the left margin with its middle in the second third.
fn anchored(at: f32, len: f32, span: f32) -> (usize, f32) {
    let offs = [at, at + (len - span) / 2.0, span - at - len];
    let third = ((at + len / 2.0) / span * 3.0).clamp(0.0, 2.0) as usize;
    let i = [1, 0, 2].into_iter().find(|i| offs[*i].abs() < 0.01).unwrap_or(third);
    (i, offs[i])
}

/// Moved onto the screen. What is larger than that begins at its top left.
pub fn within(r: Rect, area: Rect) -> Rect {
    let clamp = |v: f32, a: f32, b: f32| v.clamp(a, b.max(a));
    rect(clamp(r.x, area.x, area.right() - r.w), clamp(r.y, area.y, area.bottom() - r.h), r.w, r.h)
}

/// Where something goes that belongs to an island but does not cover it, like its name or a menu: with its middle at `x`, above or
/// below on the side with more room, where a panel of it would open too. If it is too high for that it goes beside the island, and over
/// it only if there is no other place at all. Never off the screen.
pub fn beside(of: Rect, x: f32, size: (f32, f32), area: Rect, gap: f32) -> Rect {
    let (w, h) = size;
    let up = of.y - area.y > area.bottom() - of.bottom();
    let y = if up { of.y - gap - h } else { of.bottom() + gap };
    if y >= area.y && y + h <= area.bottom() {
        return within(rect(x - w / 2.0, y, w, h), area);
    }
    let across = if of.cx() < area.cx() { of.right() + gap } else { of.x - gap - w };
    let fits = across >= area.x && across + w <= area.right();
    within(rect(if fits { across } else { x - w / 2.0 }, of.cy() - h / 2.0, w, h), area)
}

/// Whether a dragged island is on its own. `was`: it is already. `want` is where the pointer wants it, and `row` all of the row.
pub fn loose(was: bool, want: Rect, row: Rect) -> bool {
    let x = (row.x - want.right()).max(want.x - row.right()).max(0.0);
    let y = (row.y - want.bottom()).max(want.y - row.bottom()).max(0.0);
    x.hypot(y) > if was { DOCK } else { LEAVE }
}

/// Whether a side of the screen has caught a dragged island, so that it stands upright there. `was`: the one that has it already. That
/// is asked of the pointer and never of the island, which is wide while it lies and narrow when it does not. Where it lies along one
/// of the `other` edges, the way into the corner is that of a detail there.
pub fn side(was: Option<Edge>, e: Edge, at: (f32, f32), screen: Rect, mut other: impl Iterator<Item = Edge>) -> bool {
    // From the middle of what stands there.
    let off = |e: Edge| {
        let ((_, from), (_, size)) = (e.turn((at.0 - screen.x, at.1 - screen.y)), e.turn((screen.w, screen.h)));
        (if matches!(e, Edge::Top | Edge::Left) { from } else { size - from }) - HALF
    };
    if was == Some(e) {
        off(e) <= LEAVE
    } else {
        off(e) <= DOCK && other.all(|o| off(o) > DOCK)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snap {
    pub to: Rect,
    /// The lines that caught it, to draw them: the `x` of one from top to bottom, the `y` of one across.
    pub lines: (Option<f32>, Option<f32>),
}

/// Draws an island to the margins and the middle of the screen and to other free islands. `want` is where the pointer wants it, not
/// where it was drawn to: that is what lets it go again without a jolt.
pub fn snap(want: Rect, area: Rect, others: &[Rect]) -> Snap {
    let want = within(want, area);
    // Each line with the part of the island that goes there: 0 its beginning, 0.5 its middle, 1 its end.
    let screen = |at: f32, len: f32| vec![(at, 0.0), (at + len / 2.0, 0.5), (at + len, 1.0)];
    let island = |at: f32, len: f32| [(at, 0.0), (at, 1.0), (at + len / 2.0, 0.5), (at + len, 0.0), (at + len, 1.0)];
    let (mut across, mut down) = (screen(area.x, area.w), screen(area.y, area.h));
    for o in others {
        across.extend(island(o.x, o.w));
        down.extend(island(o.y, o.h));
    }
    let (x, v) = pull(want.x, want.w, across);
    let (y, h) = pull(want.y, want.h, down);
    Snap { to: rect(x, y, want.w, want.h), lines: (v, h) }
}

/// One of the row, held in the hand: along the bar it goes where that is, and only its middle is drawn to the line of the others,
/// which runs from top to bottom for an upright bar.
pub fn on_line(want: Rect, area: Rect, line: f32, upright: bool) -> Rect {
    let want = within(want, area);
    if upright {
        rect(pull(want.x, want.w, vec![(line, 0.5)]).0, want.y, want.w, want.h)
    } else {
        rect(want.x, pull(want.y, want.h, vec![(line, 0.5)]).0, want.w, want.h)
    }
}

/// In one direction: where the nearest line takes it, and that line. Never off the screen, because the margin is always nearer than
/// what lies behind it.
fn pull(at: f32, len: f32, lines: Vec<(f32, f32)>) -> (f32, Option<f32>) {
    let near = lines.into_iter().map(|(line, part)| (line - len * part, line)).filter(|(to, _)| (to - at).abs() <= REACH);
    // Of two that are equally near the one further left or up wins, in whatever order the islands come.
    let best = near.min_by(|a, b| (a.0 - at).abs().total_cmp(&(b.0 - at).abs()).then(a.1.total_cmp(&b.1)));
    best.map_or((at, None), |(to, line)| (to, Some(line)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Island;
    use std::collections::BTreeMap;

    fn areas() -> [Rect; 4] {
        [rect(0.0, 0.0, 1920.0, 1080.0), rect(-1707.0, 360.0, 1707.0, 1067.0), rect(0.0, 0.0, 420.0, 300.0), rect(0.0, -1920.0, 1080.0, 1920.0)].map(|s| s.inset(8.0, 8.0))
    }
    /// Ordinary islands, and some that are wider or taller than usual.
    const SIZES: [(f32, f32); 6] = [(40.0, 40.0), (230.5, 46.0), (346.0, 40.0), (380.0, 60.0), (1000.0, 46.0), (60.0, 250.0)];
    /// Every size on every screen it fits on.
    fn fitting() -> Vec<(Rect, (f32, f32))> {
        areas().into_iter().flat_map(|a| SIZES.map(|s| (a, s))).filter(|(a, s)| s.0 <= a.w && s.1 <= a.h).collect()
    }
    /// Many places on a screen, the nine anchors among them.
    fn spots(size: (f32, f32), area: Rect) -> Vec<Rect> {
        let at = |n: i32, from: f32, room: f32| from + room * n as f32 / 12.0;
        (0..=12).flat_map(|x| (0..=12).map(move |y| rect(at(x, area.x, area.w - size.0), at(y, area.y, area.h - size.1), size.0, size.1))).collect()
    }
    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }
    fn same(a: Rect, b: Rect) -> bool {
        close(a.x, b.x) && close(a.y, b.y) && close(a.w, b.w) && close(a.h, b.h)
    }
    fn covers(a: Rect, b: Rect) -> bool {
        a.x <= b.x + 0.01 && a.y <= b.y + 0.01 && a.right() >= b.right() - 0.01 && a.bottom() >= b.bottom() - 0.01
    }

    #[test]
    fn a_place_is_measured_inwards_from_its_corner() {
        let area = areas()[0];
        for (r, anchor, x, y) in [
            (rect(20.0, 30.0, 100.0, 40.0), Anchor::TopLeft, 12.0, 22.0),
            (rect(1720.0, 1000.0, 100.0, 40.0), Anchor::BottomRight, 92.0, 32.0),
            (rect(900.0, 530.0, 100.0, 40.0), Anchor::Middle, -10.0, 10.0),
            (rect(930.0, 1032.0, 100.0, 40.0), Anchor::Bottom, 20.0, 0.0),
            (rect(1812.0, 400.0, 100.0, 40.0), Anchor::Right, 0.0, -120.0),
            // Partly beside the screen. That is kept too.
            (rect(-50.0, 1060.0, 100.0, 40.0), Anchor::BottomLeft, -58.0, -28.0),
        ] {
            assert_eq!(Place::of(r, area), Place { anchor, x, y });
        }
    }
    #[test]
    fn there_and_back() {
        for (area, size) in fitting() {
            for r in spots(size, area) {
                let p = Place::of(r, area);
                let back = p.lay(size, area);
                assert!(same(back, r), "{r:?} {back:?} {p:?}");
                let again = Place::of(back, area);
                assert!(again.anchor == p.anchor && close(again.x, p.x) && close(again.y, p.y), "{p:?} {again:?}");
            }
        }
    }
    #[test]
    fn who_is_at_an_anchor_stays_there_on_every_screen_and_in_every_width() {
        for (area, size) in fitting() {
            for anchor in Anchor::ALL {
                let p = Place::of(Place { anchor, x: 0.0, y: 0.0 }.lay(size, area), area);
                assert_eq!(p.anchor, anchor, "{size:?} on {area:?}");
                let (across, down) = anchor.share();
                for (other, size) in fitting() {
                    let r = p.lay(size, other);
                    let on = |at: f32, len: f32, from: f32, span: f32, share: f32| (at + len * share - from - span * share).abs() < 0.02;
                    assert!(on(r.x, r.w, other.x, other.w, across) && on(r.y, r.h, other.y, other.h, down), "{anchor:?} {r:?} on {other:?}");
                }
            }
        }
    }
    #[test]
    fn a_smaller_screen_does_not_change_the_place() {
        let (large, small) = (areas()[0], areas()[2]);
        for size in [(230.0, 46.0), (40.0, 40.0), (900.0, 46.0), (60.0, 500.0)] {
            for r in spots(size, large) {
                let p = Place::of(r, large);
                let there = p.lay(size, small);
                assert!(there.x >= small.x && there.y >= small.y, "{there:?}");
                assert!(size.0 > small.w || there.right() <= small.right() + 0.01, "{there:?}");
                assert!(size.1 > small.h || there.bottom() <= small.bottom() + 0.01, "{there:?}");
                assert!(same(p.lay(size, large), r));
            }
        }
    }
    #[test]
    fn numbers_that_are_no_place_are_not_read() {
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct Kept {
            #[serde(deserialize_with = "crate::stand::each")]
            free: BTreeMap<Island, Place>,
        }
        let entry = |x: &str| format!("anchor = \"bottom-left\"\nx = {x}\ny = 4\n");
        for bad in ["nan", "-nan", "inf", "-inf", "1e300", "1e6", "-40000", "9223372036854775807", "\"left\""] {
            let c: Kept = toml::from_str(&format!("[free.cpu]\n{}[free.pill]\n{}[free.ai]\nanchor = \"moon\"\nx = 0\ny = 0\n", entry(bad), entry("-2.5"))).unwrap();
            assert_eq!(c.free, BTreeMap::from([(Island::Pill, Place { anchor: Anchor::BottomLeft, x: -2.5, y: 4.0 })]), "{bad}");
            assert_eq!(toml::from_str::<Kept>(&toml::to_string_pretty(&c).unwrap()).unwrap(), c);
        }
    }

    #[test]
    fn a_panel_lies_over_its_island_and_on_the_screen() {
        for (area, size) in fitting() {
            let panels = [size, (size.0, size.1 + 200.0), (456.0, 700.0), (384.0, 250.0), (1100.0, 280.0), (404.0, 284.0)];
            for to in panels.into_iter().filter(|p| p.0 >= size.0 && p.1 >= size.1) {
                for from in spots(size, area) {
                    let r = Place::of(from, area).open(to, size.1, area);
                    assert_eq!((r.w, r.h), to);
                    assert!(covers(r, from), "{r:?} {from:?} on {area:?}");
                    assert!(to.0 > area.w || r.x >= area.x && r.right() <= area.right() + 0.01, "{r:?} on {area:?}");
                    assert!(to.1 > area.h || r.y >= area.y && r.bottom() <= area.bottom() + 0.01, "{r:?} on {area:?}");
                }
            }
        }
    }
    #[test]
    fn a_panel_opens_to_where_there_is_room() {
        let area = areas()[0];
        for anchor in Anchor::ALL {
            for inwards in [0.0, 100.0] {
                let from = Place { anchor, x: inwards, y: inwards }.lay((230.0, 46.0), area);
                let r = Place::of(from, area).open((456.0, 500.0), 46.0, area);
                match anchor as usize % 3 {
                    0 => assert_eq!(r.x, from.x),
                    1 => assert_eq!(r.cx(), from.cx()),
                    _ => assert_eq!(r.right(), from.right()),
                }
                // A little below the middle there is more room above.
                let down = anchor as usize / 3 == 0 || anchor as usize / 3 == 1 && inwards == 0.0;
                assert_eq!((r.y == from.y, r.bottom() == from.bottom()), (down, !down), "{anchor:?} {inwards}");
            }
        }
    }

    #[test]
    fn a_place_knows_its_edge_without_a_screen() {
        for (area, size) in fitting() {
            for r in spots(size, area) {
                let p = Place::of(r, area);
                let off = |e: &Edge| match e {
                    Edge::Top => r.y - area.y,
                    Edge::Bottom => area.bottom() - r.bottom(),
                    Edge::Left => r.x - area.x,
                    Edge::Right => area.right() - r.right(),
                };
                // Of one that is as large as the screen the third decides about the anchor, although it may touch the edge.
                let meant = |e: &Edge| p.anchor as usize / if e.upright() { 1 } else { 3 } % 3 != 1;
                let near = |e: &Edge| meant(e) && off(e) <= REACH && Edge::ALL.iter().all(|o| o.upright() != e.upright() || off(e) <= off(o));
                for taken in Edge::ALL {
                    // The upper and the lower edge first.
                    let there = [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right].into_iter().filter(|e| e != taken).find(near);
                    assert_eq!(p.edge(*taken), there, "{p:?} {r:?} on {area:?}, bar {taken:?}");
                }
            }
        }
    }
    #[test]
    fn at_the_side_the_distance_counts_and_in_a_corner_the_upper_or_the_lower_edge() {
        for (n, anchor) in Anchor::ALL.into_iter().enumerate() {
            let (row, side) = ([Some(Edge::Top), None, Some(Edge::Bottom)][n / 3], [Some(Edge::Left), None, Some(Edge::Right)][n % 3]);
            let at = |x: f32, y: f32, taken| Place { anchor, x, y }.edge(taken);
            for &bar in Edge::ALL {
                let (row, side) = (row.filter(|e| *e != bar), side.filter(|e| *e != bar));
                assert_eq!([0.0, 12.0, 12.5, -5.0].map(|y| at(50.0, y, bar)), [row, row, None, row], "{anchor:?} {bar:?}");
                // High or low at the side it hangs there too, and in the corner next to the bar.
                assert_eq!([0.0, 12.0, 12.5, -5.0].map(|x| at(x, 200.0, bar)), [side, side, None, side], "{anchor:?} {bar:?}");
                assert_eq!(at(0.0, 0.0, bar), row.or(side), "{anchor:?} {bar:?}");
            }
        }
    }
    #[test]
    fn a_place_opens_away_from_the_edge_it_is_nearer_to() {
        for (area, size) in fitting() {
            for r in spots(size, area) {
                // What is at the edge although its middle is in the second third is so high that both are near.
                let p = Place::of(r, area);
                let down = area.bottom() - r.bottom() >= r.y - area.y;
                assert!((p.side() == Edge::Top) == down || (r.cy() - area.cy()).abs() < 0.01, "{p:?} {r:?} on {area:?}");
                assert!(p.edge(Edge::Left).is_none_or(|e| e.upright() || e == p.side()));
            }
        }
        assert_eq!((Place::TOP.side(), Place::TOP.edge(Edge::Bottom)), (Edge::Top, Some(Edge::Top)));
    }
    #[test]
    fn in_the_row_it_is_drawn_to_the_line_of_that_whichever_way_it_runs() {
        let area = areas()[0];
        assert_eq!(on_line(rect(300.0, 1020.0, 100.0, 40.0), area, 1049.0, false), rect(300.0, 1029.0, 100.0, 40.0));
        assert_eq!(on_line(rect(20.0, 300.0, 40.0, 100.0), area, 31.0, true), rect(11.0, 300.0, 40.0, 100.0));
        assert_eq!(on_line(rect(60.0, 300.0, 40.0, 100.0), area, 31.0, true), rect(60.0, 300.0, 40.0, 100.0), "pulled away from it");
    }
    #[test]
    fn what_belongs_to_an_island_is_beside_it_and_on_the_screen() {
        let apart = |a: Rect, b: Rect| a.right() <= b.x + 0.01 || b.right() <= a.x + 0.01 || a.bottom() <= b.y + 0.01 || b.bottom() <= a.y + 0.01;
        for (area, size) in fitting() {
            for to in [(90.0, 30.0), (240.0, 180.0), (404.0, 284.0), (230.0, 700.0)] {
                for of in spots(size, area) {
                    for x in [of.x + 4.0, of.cx(), of.right() - 4.0] {
                        let r = beside(of, x, to, area, 10.0);
                        assert!(to.0 > area.w || r.x >= area.x && r.right() <= area.right() + 0.01, "{r:?} on {area:?}");
                        assert!(to.1 > area.h || r.y >= area.y && r.bottom() <= area.bottom() + 0.01, "{r:?} on {area:?}");
                        let room = (of.y - area.y).max(area.bottom() - of.bottom()) >= to.1 + 10.0 || (of.x - area.x).max(area.right() - of.right()) >= to.0 + 10.0;
                        assert!(apart(r, of) || !room, "{r:?} over {of:?} on {area:?}");
                    }
                }
            }
        }
        // At every anchor it goes to the same side as the panel.
        let area = areas()[0];
        for anchor in Anchor::ALL {
            let place = Place { anchor, x: 0.0, y: 0.0 };
            let of = place.lay((230.0, 46.0), area);
            let (small, large) = (beside(of, of.cx(), (90.0, 30.0), area, 10.0), place.open((456.0, 500.0), 46.0, area));
            assert_eq!(small.y < of.y, large.y < of.y, "{anchor:?}");
        }
    }

    #[test]
    fn an_island_leaves_the_row_later_than_it_comes_back() {
        let row = rect(500.0, 1026.0, 900.0, 46.0);
        for (gap, leaves, stays) in [(-46.0, false, false), (0.0, false, false), (16.0, false, false), (17.0, false, true), (32.0, false, true), (33.0, true, true)] {
            // Above, below and at both ends.
            for (x, y) in [(700.0, 980.0 - gap), (700.0, 1072.0 + gap), (400.0 - gap, 1026.0), (1400.0 + gap, 1026.0)] {
                let r = rect(x, y, 100.0, 46.0);
                assert_eq!((loose(false, r, row), loose(true, r, row)), (leaves, stays), "{gap} {r:?}");
            }
        }
        // Across a corner it is the way there that counts.
        let corner = |d: f32| rect(1400.0 + d, 980.0 - d, 100.0, 46.0);
        assert!(loose(false, corner(25.0), row) && !loose(false, corner(20.0), row));
    }

    #[test]
    fn the_magnet_knows_its_lines() {
        let area = areas()[0];
        let other = rect(300.0, 500.0, 200.0, 60.0);
        let to = |x: f32, y: f32| {
            let s = snap(rect(x, y, 100.0, 40.0), area, &[other]);
            (s.to.x, s.to.y, s.lines)
        };
        assert_eq!(to(19.0, 200.0), (8.0, 200.0, (Some(8.0), None)));
        assert_eq!(to(1801.0, 19.0), (1812.0, 8.0, (Some(1912.0), Some(8.0))));
        assert_eq!(to(905.0, 514.0), (910.0, 510.0, (Some(960.0), Some(530.0))), "the other island is nearer than the middle");
        // Each end of the other one with each end of this one, and the middles.
        for (x, line) in [(200.0, 300.0), (300.0, 300.0), (350.0, 400.0), (400.0, 500.0), (500.0, 500.0)] {
            for d in [-12.0, -5.0, 0.0, 5.0, 12.0] {
                assert_eq!(to(x + d, 200.0), (x, 200.0, (Some(line), None)), "{x} {d}");
            }
            assert_eq!(to(x + 12.5, 200.0), (x + 12.5, 200.0, (None, None)));
        }
        // Beside the screen it is at the margin.
        assert_eq!(to(-500.0, 3000.0), (8.0, 1032.0, (Some(8.0), Some(1072.0))));
    }
    #[test]
    fn the_nearest_line_wins_and_a_draw_always_ends_alike() {
        let of = |others: &[Rect]| snap(rect(100.0, 200.0, 40.0, 40.0), areas()[0], others);
        let (left, right, nearer) = (rect(95.0, 600.0, 200.0, 40.0), rect(105.0, 700.0, 300.0, 40.0), rect(103.0, 800.0, 400.0, 40.0));
        assert_eq!((of(&[left, right]).to.x, of(&[right, left]).to.x), (95.0, 95.0));
        assert_eq!((of(&[left, right, nearer]).to.x, of(&[nearer, right, left]).to.x), (103.0, 103.0));
        // Two that draw it to the same place: which line is shown does not depend on their order either.
        let (a, b) = (rect(30.0, 700.0, 73.0, 40.0), rect(143.0, 800.0, 90.0, 40.0));
        assert_eq!((of(&[a, b]), of(&[a, b]).lines.0), (of(&[b, a]), Some(103.0)));
    }
    #[test]
    fn the_magnet_lets_go_and_never_leaves_the_screen() {
        for area in areas() {
            let others = [rect(area.x, area.y + 60.0, 230.0, 46.0), rect(area.right() - 50.0, area.y + 100.0, 50.0, 120.0)];
            for size in [(40.0, 40.0), (230.0, 46.0)] {
                for n in 0..=2000 {
                    // A slow way across the screen.
                    let t = n as f32 / 2000.0;
                    let want = rect(area.x + (area.w - size.0) * t, area.y + (area.h - size.1) * t, size.0, size.1);
                    let s = snap(want, area, &others);
                    assert!((s.to.x - want.x).abs() <= REACH && (s.to.y - want.y).abs() <= REACH, "{want:?} {s:?}");
                    assert!(covers(area, s.to), "{s:?} on {area:?}");
                    let touches = |line: f32, at: f32, len: f32| [0.0, 0.5, 1.0].iter().any(|p| close(at + len * p, line));
                    assert!(s.lines.0.map_or(s.to.x == want.x, |l| touches(l, s.to.x, s.to.w)), "{want:?} {s:?}");
                    assert!(s.lines.1.map_or(s.to.y == want.y, |l| touches(l, s.to.y, s.to.h)), "{want:?} {s:?}");
                }
            }
        }
    }
}
