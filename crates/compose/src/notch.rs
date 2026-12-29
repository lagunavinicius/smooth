//! The shape of what hangs on the edge of the screen, with soft ends where it meets the edge and round corners on the
//! other side. A line, an island and a panel are the same shape in different sizes, so all of it is worked out from the
//! width, the height and the corner radius; `seam` tells the compositor. Lengths are physical pixels, `k` of them to a
//! unit of the interface.
use crate::glass::Sides;
use smooth_shapes::Rect;

/// What is low has wider curves than high ones: by this much, up to this height, and less and less up to the other.
const SOFT: f32 = 6.5;
const LOW: f32 = 4.0;
const HIGH: f32 = 24.0;
/// The soft ends grow with the height, from this.
const END: f32 = 8.0;
const GROWTH: f32 = 0.1;

/// By how much the curves of something `h` high are wider than high.
fn soft(h: f32, k: f32) -> f32 {
    SOFT * k * ((HIGH * k - h) / ((HIGH - LOW) * k)).clamp(0.0, 1.0)
}
/// Width and height of a soft end.
pub fn end(h: f32, k: f32) -> (f32, f32) {
    let high = (h / 2.0).min(END * k + GROWTH * h);
    (high + soft(h, k), high)
}

/// The same for the compositor, over the numbers of a `Glass`. `g.up` is 1 on the upper edge, -1 on the lower and 0
/// for glass that hangs nowhere, whose corners are as round as ever.
pub(crate) fn soft_expr() -> String {
    format!("Abs(g.up) * {SOFT} * g.k * {}", low_expr())
}
pub(crate) fn end_expr() -> (String, String) {
    let high = format!("Min(g.h / 2, {END} * g.k + {GROWTH} * g.h)");
    (format!("{high} + {}", soft_expr()), high)
}

/// How much the soft end is the one of something low.
fn low_expr() -> String {
    format!("Clamp(({HIGH} * g.k - g.h) / ({} * g.k), 0, 1)", HIGH - LOW)
}

/// Where the outline of glass runs that can be small, or of what hangs on the edge, for those who have no compositor.
pub struct Outline {
    r: Rect,
    /// The edge it hangs on, as for `Glass::join`, or 0.
    up: f32,
    corner: (f32, f32),
    /// Width and height of the soft ends.
    end: (f32, f32),
    shared: [bool; 2],
}
impl Outline {
    pub fn new(r: Rect, radius: f32, k: f32, up: f32, shared: Sides) -> Outline {
        let q = radius.min(r.h / 2.0);
        let (soft, end) = if up == 0.0 { (0.0, (0.0, 0.0)) } else { (soft(r.h, k), end(r.h, k)) };
        Outline { r, up, corner: (q + soft, q), end, shared }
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
        let open = |x: f32, y: f32| {
            let (d, side) = self.beside(x);
            let beyond = self.up > 0.0 && y < self.r.y || self.up < 0.0 && y > self.r.bottom();
            beyond || self.shared[side] && d >= 0.0
        };
        let step = |i: u32| (i as f32 / AROUND as f32 * std::f32::consts::TAU).sin_cos();
        self.inside(x, y) && (0..AROUND).map(step).any(|(s, c)| !open(x + thick * c, y + thick * s) && !self.inside(x + thick * c, y + thick * s))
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
        let top = Outline::new(rect(31.0, 0.0, 57.0, 4.0), 2.0, 1.0, 1.0, [false; 2]);
        let low = Outline::new(rect(31.0, 8.0, 57.0, 4.0), 2.0, 1.0, -1.0, [false; 2]);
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
        for up in [1.0, 0.0, -1.0] {
            let o = Outline::new(rect(20.0, 20.0, 60.0, 180.0), 0.0, 1.0, up, [false; 2]);
            assert!([(20.1, 20.1), (79.9, 20.1), (20.1, 199.9), (79.9, 199.9), (50.0, 100.0)].iter().all(|(x, y)| o.inside(*x, *y)), "{up}");
        }
    }
    #[test]
    fn parts_side_by_side_are_one_outline() {
        for (up, y, h) in [(-1.0, 56.0, 4.0), (0.0, 49.0, 6.0)] {
            let of = |x: f32, w: f32, shared| Outline::new(rect(x, y, w, h), h / 2.0, 1.0, up, shared);
            let whole = of(20.0, 57.0, [false; 2]);
            let parts = [of(20.0, 19.0, [false, true]), of(39.0, 19.0, [true; 2]), of(58.0, 19.0, [true, false])];
            for (x, y) in (0..240).flat_map(|y| (0..400).map(move |x| (x as f32 / 4.0 + 0.1, y as f32 / 4.0 + 0.1))) {
                assert_eq!(parts.iter().filter(|p| p.inside(x, y)).count(), whole.inside(x, y) as usize, "{x} {y}");
                assert_eq!(parts.iter().any(|p| p.line(x, y, 1.0)), whole.line(x, y, 1.0), "{x} {y}");
            }
            // Open along the edge of the screen.
            assert_eq!((whole.line(48.0, y + h - 0.2, 1.0), whole.line(48.0, y + 0.2, 1.0)), (up == 0.0, true));
        }
    }
}
