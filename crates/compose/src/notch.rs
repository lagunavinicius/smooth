//! The shape of what hangs on the edge of the screen, with soft ends where it meets the edge and round corners on the
//! other side. A line, an island and a panel are the same shape in different sizes, so all of it is worked out from the
//! width, the height and the corner radius; `seam` tells the compositor. Lengths are physical pixels, `k` of them to a
//! unit of the interface.
//!
//! All of it is said for the upper and the lower edge. At the left and the right one it is the same shape with x and y
//! exchanged, and `Way` is what exchanges them, for numbers and for formulas.
use crate::glass::Sides;
use smooth_shapes::Rect;

/// What is low has wider curves than high ones: by this much, up to this height, and less and less up to the other.
const SOFT: f32 = 6.5;
const LOW: f32 = 4.0;
const HIGH: f32 = 24.0;
/// The soft ends grow with the height, from this.
const END: f32 = 8.0;
const GROWTH: f32 = 0.1;

/// The edge of the screen that something hangs on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Way {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}
impl Way {
    /// 1 if numbers grow from the edge on, and -1 if they do towards it.
    pub fn up(self) -> f32 {
        if matches!(self, Way::Top | Way::Left) {
            1.0
        } else {
            -1.0
        }
    }
    pub(crate) fn upright(self) -> bool {
        matches!(self, Way::Left | Way::Right)
    }
    /// What is along the edge and what is across it become what is across the screen and what is down it, and the other way round.
    pub fn turn<T>(self, (along, across): (T, T)) -> (T, T) {
        if self.upright() {
            (across, along)
        } else {
            (along, across)
        }
    }
    pub(crate) fn turned(self, r: Rect) -> Rect {
        let ((x, y), (w, h)) = (self.turn((r.x, r.y)), self.turn((r.w, r.h)));
        Rect { x, y, w, h }
    }
    /// The same for the numbers of a `Glass`: place, size and radius.
    pub(crate) fn numbers(self, [px, py, w, h, r]: [f32; 5]) -> [f32; 5] {
        let ((px, py), (w, h)) = (self.turn((px, py)), self.turn((w, h)));
        [px, py, w, h, r]
    }

    /// Where the glass begins along the edge and across it, in formulas.
    pub(crate) fn from(self) -> (&'static str, &'static str) {
        self.turn(("g.px - g.w * g.ax", "g.py - g.h * g.ay"))
    }
    /// How long it is there, and how high above the edge.
    pub(crate) fn size(self) -> (&'static str, &'static str) {
        self.turn(("g.w", "g.h"))
    }
    /// A point or a size, from what it is along the edge and across it.
    pub(crate) fn pair(self, along: &str, across: &str) -> String {
        let (x, y) = self.turn((along, across));
        format!("Vector2({x}, {y})")
    }
    pub(crate) fn place(self, along: &str, across: &str) -> String {
        let (x, y) = self.turn((along, across));
        format!("Vector3({x}, {y}, 0)")
    }
}

/// By how much the curves of something `h` high are wider than high.
fn soft(h: f32, k: f32) -> f32 {
    SOFT * k * ((HIGH * k - h) / ((HIGH - LOW) * k)).clamp(0.0, 1.0)
}
/// Width and height of a soft end.
pub fn end(h: f32, k: f32) -> (f32, f32) {
    let high = (h / 2.0).min(END * k + GROWTH * h);
    (high + soft(h, k), high)
}

/// The same for the compositor, over the numbers of a `Glass`. `g.up` is that of its `Way`, and 0 for glass that hangs
/// nowhere, whose corners are as round as ever.
pub(crate) fn soft_expr(way: Way) -> String {
    format!("Abs(g.up) * {SOFT} * g.k * {}", low_expr(way))
}
pub(crate) fn end_expr(way: Way) -> (String, String) {
    let h = way.size().1;
    let high = format!("Min({h} / 2, {END} * g.k + {GROWTH} * {h})");
    (format!("{high} + {}", soft_expr(way)), high)
}

/// How much the soft end is the one of something low.
fn low_expr(way: Way) -> String {
    format!("Clamp(({HIGH} * g.k - {}) / ({} * g.k), 0, 1)", way.size().1, HIGH - LOW)
}

/// Where the outline of glass runs that can be small, or of what hangs on the edge, for those who have no compositor.
pub struct Outline {
    way: Way,
    /// Turned to where all of this is said for.
    r: Rect,
    /// As for its way, or 0 if it hangs nowhere.
    up: f32,
    corner: (f32, f32),
    /// Width and height of the soft ends.
    end: (f32, f32),
    shared: [bool; 2],
}
impl Outline {
    /// `hangs`: on the edge of `way`, or it only lies near it.
    pub fn new(r: Rect, radius: f32, k: f32, way: Way, hangs: bool, shared: Sides) -> Outline {
        let r = way.turned(r);
        let q = radius.min(r.h / 2.0);
        let (up, soft, end) = if hangs { (way.up(), soft(r.h, k), end(r.h, k)) } else { (0.0, 0.0, (0.0, 0.0)) };
        Outline { way, r, up, corner: (q + soft, q), end, shared }
    }
    /// How far this is beyond its side, negative inside, and which side that is.
    fn beside(&self, x: f32) -> (f32, usize) {
        let (left, right) = (self.r.x - x, x - self.r.right());
        if left > right {
            (left, 0)
        } else {
            (right, 1)
        }
    }
    pub fn inside(&self, x: f32, y: f32) -> bool {
        self.within(self.way.turn((x, y)))
    }
    fn within(&self, (x, y): (f32, f32)) -> bool {
        let r = self.r;
        // From the edge it hangs on, or from its middle.
        let v = match self.up {
            u if u > 0.0 => y - r.y,
            u if u < 0.0 => r.bottom() - y,
            _ => (y - r.cy()).abs() + r.h / 2.0,
        };
        if v >= r.h {
            return false;
        }
        let (d, side) = self.beside(x);
        if d >= 0.0 {
            let (w, h) = self.end;
            return !self.shared[side] && d < w && v < h && ((w - d) / w).hypot((h - v.max(0.0)) / h) >= 1.0;
        }
        // Corners can be square.
        let part = |x: f32, of: f32| if x > 0.0 { x / of } else { 0.0 };
        let (cx, cy) = (part(self.corner.0 + d, self.corner.0), part(v - (r.h - self.corner.1), self.corner.1));
        self.shared[side] || cx.hypot(cy) <= 1.0
    }
    /// Whether the line along it, so thick, goes there. There is none along the edge of the screen and on a side that is shared.
    pub fn line(&self, x: f32, y: f32, thick: f32) -> bool {
        const AROUND: u32 = 12;
        let (x, y) = self.way.turn((x, y));
        let open = |x: f32, y: f32| {
            let (d, side) = self.beside(x);
            let beyond = self.up > 0.0 && y < self.r.y || self.up < 0.0 && y > self.r.bottom();
            beyond || self.shared[side] && d >= 0.0
        };
        let step = |i: u32| (i as f32 / AROUND as f32 * std::f32::consts::TAU).sin_cos();
        self.within((x, y)) && (0..AROUND).map(step).any(|(s, c)| !open(x + thick * c, y + thick * s) && !self.within((x + thick * c, y + thick * s)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_shapes::rect;
    #[test]
    fn the_line_is_soft_and_a_panel_is_round() {
        for k in [1.0, 1.5, 2.25] {
            // 57 wide with ends of 8.5, and corners as wide as those: 74 in all and 40 of it flat.
            assert_eq!((end(4.0 * k, k), soft(4.0 * k, k)), ((8.5 * k, 2.0 * k), 6.5 * k));
            // From the height of an island on the curves are parts of circles.
            for h in [40.0, 180.0] {
                let (w, high) = end(h * k, k);
                assert!(w == high && high < h * k / 2.0);
            }
        }
    }
    #[test]
    fn it_is_wide_at_the_edge_and_the_same_on_both() {
        let (w, h) = (120, 12);
        let top = Outline::new(rect(31.0, 0.0, 57.0, 4.0), 2.0, 1.0, Way::Top, true, [false; 2]);
        let low = Outline::new(rect(31.0, 8.0, 57.0, 4.0), 2.0, 1.0, Way::Bottom, true, [false; 2]);
        let a = |x: u32, y: u32| top.inside(x as f32 + 0.5, y as f32 + 0.5);
        let row = |y: u32| (0..w).filter(|x| a(*x, y)).count();
        // Narrow at its other side, the same on the left and the right, and nothing below.
        assert!(row(0) > 57 && row(0) > row(1) && row(1) > row(3) && row(3) >= 40, "{} {} {}", row(0), row(1), row(3));
        assert!((0..h).all(|y| (0..w - 1).all(|x| a(x, y) == a(w - 2 - x, y))));
        assert_eq!((row(4), a(59, 0), a(59, 3)), (0, true, true));
        assert!((0..h).all(|y| (0..w).all(|x| a(x, y) == low.inside(x as f32 + 0.5, h as f32 - y as f32 - 0.5))));
    }
    #[test]
    fn square_corners_belong_to_it() {
        for (up, hangs) in [Way::Top, Way::Bottom, Way::Left, Way::Right].into_iter().flat_map(|w| [(w, true), (w, false)]) {
            let o = Outline::new(rect(20.0, 20.0, 60.0, 180.0), 0.0, 1.0, up, hangs, [false; 2]);
            assert!([(20.1, 20.1), (79.9, 20.1), (20.1, 199.9), (79.9, 199.9), (50.0, 100.0)].iter().all(|(x, y)| o.inside(*x, *y)), "{up:?}");
        }
    }
    #[test]
    fn parts_side_by_side_are_one_outline() {
        for (hangs, y, h) in [(true, 56.0, 4.0), (false, 49.0, 6.0)] {
            let of = |x: f32, w: f32, shared| Outline::new(rect(x, y, w, h), h / 2.0, 1.0, Way::Bottom, hangs, shared);
            let whole = of(20.0, 57.0, [false; 2]);
            let parts = [of(20.0, 19.0, [false, true]), of(39.0, 19.0, [true; 2]), of(58.0, 19.0, [true, false])];
            for (x, y) in (0..240).flat_map(|y| (0..400).map(move |x| (x as f32 / 4.0 + 0.1, y as f32 / 4.0 + 0.1))) {
                assert_eq!(parts.iter().filter(|p| p.inside(x, y)).count(), whole.inside(x, y) as usize, "{x} {y}");
                assert_eq!(parts.iter().any(|p| p.line(x, y, 1.0)), whole.line(x, y, 1.0), "{x} {y}");
            }
            // Open along the edge of the screen.
            assert_eq!((whole.line(48.0, y + h - 0.2, 1.0), whole.line(48.0, y + 0.2, 1.0)), (!hangs, true));
        }
    }
    #[test]
    fn at_the_side_it_is_the_same_shape_turned() {
        for (lying, upright) in [(Way::Top, Way::Left), (Way::Bottom, Way::Right)] {
            for (w, h, radius) in [(57.0, 4.0, 2.0), (19.0, 6.0, 3.0), (120.0, 40.0, 20.0), (300.0, 180.0, 28.0)] {
                for (hangs, k, shared) in [(true, 1.0, [false; 2]), (true, 1.5, [false, true]), (false, 1.25, [true, false])] {
                    let r = rect(31.0, 12.0, w, h);
                    let (a, b) = (Outline::new(r, radius, k, lying, hangs, shared), Outline::new(upright.turned(r), radius, k, upright, hangs, shared));
                    for (x, y) in (0..210).flat_map(|y| (0..370).map(move |x| (x as f32 + 0.5, y as f32 + 0.5))) {
                        assert_eq!((a.inside(x, y), a.line(x, y, 1.0)), (b.inside(y, x), b.line(y, x, 1.0)), "{upright:?} {r:?} {x} {y}");
                    }
                }
            }
        }
    }
    #[test]
    fn formulas_name_what_is_along_the_edge_first() {
        assert_eq!((Way::Bottom.from(), Way::Bottom.size()), (("g.px - g.w * g.ax", "g.py - g.h * g.ay"), ("g.w", "g.h")));
        assert_eq!((Way::Right.from(), Way::Right.size()), (("g.py - g.h * g.ay", "g.px - g.w * g.ax"), ("g.h", "g.w")));
        // What is told to the compositor is said along and across, and comes out as x and y.
        assert_eq!((Way::Top.pair("a", "b"), Way::Left.pair("a", "b")), ("Vector2(a, b)".into(), "Vector2(b, a)".into()));
        assert_eq!((Way::Top.place("a", "b"), Way::Left.place("a", "b")), ("Vector3(a, b, 0)".into(), "Vector3(b, a, 0)".into()));
        assert!(soft_expr(Way::Left).contains("g.w") && !soft_expr(Way::Left).contains("g.h"));
        // As at the top, so on the left: numbers grow away from the edge.
        assert_eq!([Way::Top, Way::Bottom, Way::Left, Way::Right].map(Way::up), [1.0, -1.0, 1.0, -1.0]);
    }
}
