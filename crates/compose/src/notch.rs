//! The shape of what grows out of the frame of the screen: solid black, with soft ends where it meets the edge and
//! round corners on the other side. A line, an island and a panel are the same shape in different sizes, so all of
//! it is worked out from the width, the height and the corner radius. Lengths are physical pixels, `k` of them to a
//! unit of the interface.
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

/// How much the soft end is the one of something low; see `end_picture`.
pub(crate) fn low_expr() -> String {
    format!("Clamp(({HIGH} * g.k - g.h) / ({} * g.k), 0, 1)", HIGH - LOW)
}

/// Black pixels, `w`×`h` of them, as far as they are `inside`.
fn pixels(w: u32, h: u32, inside: impl Fn(f32, f32) -> bool) -> Vec<u8> {
    const N: u32 = 4;
    let part = |i: u32| (i as f32 + 0.5) / N as f32;
    let cover = |x: u32, y: u32| (0..N * N).filter(|i| inside(x as f32 + part(i % N), y as f32 + part(i / N))).count() as u32;
    (0..w * h).flat_map(|i| [0, 0, 0, (cover(i % w, i / w) * 255 / (N * N)) as u8]).collect()
}
/// One soft end, to be stretched: black at the corner where it meets the shape, on the edge, and gone towards the
/// others. The large one would lose its smooth outline when squeezed into the end of a line, so there is a `low` one too.
pub(crate) fn end_picture(low: bool, k: f32) -> (u32, u32, Vec<u8>) {
    let (w, h) = end(if low { LOW * k } else { 160.0 * k }, k);
    let (w, h) = (w.ceil() as u32, h.ceil() as u32);
    (w, h, pixels(w, h, |x, y| (1.0 - x / w as f32).hypot(1.0 - y / h as f32) >= 1.0))
}

/// All of it as a picture, for those who have no compositor: `w`×`h` black pixels of which `r`, a rectangle at their
/// upper edge, is the shape without its ends.
pub fn picture(w: u32, h: u32, r: Rect, radius: f32, k: f32) -> Vec<u8> {
    let ((ew, eh), q) = (end(r.h, k), radius.min(r.h / 2.0));
    let qw = q + soft(r.h, k);
    let inside = |x: f32, y: f32| {
        // Beside it, or else within it, as far from its side as this.
        let d = (r.x - x).max(x - r.right());
        if d >= 0.0 {
            return d < ew && y < eh && ((ew - d) / ew).hypot((eh - y) / eh) >= 1.0;
        }
        let (cx, cy) = ((qw + d).max(0.0) / qw, (y - (r.h - q)).max(0.0) / q);
        y < r.h && cx.hypot(cy) <= 1.0
    };
    pixels(w, h, inside)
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
    fn the_picture_is_the_whole_shape() {
        let (w, h) = (120, 12);
        let r = rect(31.0, 0.0, 57.0, 4.0);
        let p = picture(w, h, r, 2.0, 1.0);
        let a = |x: u32, y: u32| p[((y * w + x) * 4 + 3) as usize];
        let row = |y: u32| (0..w).filter(|x| a(*x, y) > 127).count();
        // Wide at the edge, narrow at its other side, the same on the left and the right, and nothing below.
        assert!(row(0) > 57 && row(0) > row(1) && row(1) > row(3) && row(3) >= 40, "{} {} {}", row(0), row(1), row(3));
        assert!((0..h).all(|y| (0..w - 1).all(|x| a(x, y) == a(w - 2 - x, y))));
        assert_eq!((row(4), a(59, 0), a(59, 3)), (0, 255, 255));
    }
    #[test]
    fn an_end_is_black_where_it_meets_the_shape() {
        for (low, k) in [(false, 1.0), (false, 1.5), (true, 1.0), (true, 1.5)] {
            let (w, h, p) = end_picture(low, k);
            let a = |x: u32, y: u32| p[((y * w + x) * 4 + 3) as usize];
            assert!(a(0, 0) > 200 && a(w - 1, h - 1) == 0 && a(w - 1, 0) < 128, "{} {}", a(0, 0), a(w - 1, 0));
            assert!((0..w - 1).all(|x| a(x, 0) >= a(x + 1, 0)) && (0..h - 1).all(|y| a(0, y) >= a(0, y + 1)));
        }
    }
}
