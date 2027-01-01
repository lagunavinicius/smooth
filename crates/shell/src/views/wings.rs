//! The sign of the styles for the night: a bat with its wings spread. It is a drawing of our own, and the same in every language.
use crate::state::State;
use smooth_compose::{Cut, Hem, Painter};
use smooth_core::color::Color;
use smooth_core::config::Motif;
use smooth_core::{rect, Rect};

/// A part of the outline: straight to a point, or drawn towards one or two others on the way there.
enum To {
    Line(f32, f32),
    Bend((f32, f32), (f32, f32)),
    Curve((f32, f32), (f32, f32), (f32, f32)),
}
use To::*;
/// Its right half, from the middle of the head to the tail, on a grid that is 240 wide.
const HEAD: (f32, f32) = (0.0, -14.0);
const HALF: [To; 8] = [
    Line(5.0, -15.0),
    Line(13.0, -40.0),
    Bend((20.0, -24.0), (22.0, -10.0)),
    Bend((36.0, -8.0), (50.0, -24.0)),
    Curve((84.0, -34.0), (112.0, -14.0), (120.0, 32.0)),
    Bend((104.0, 8.0), (82.0, 28.0)),
    Bend((66.0, 4.0), (44.0, 36.0)),
    Bend((30.0, 20.0), (0.0, 60.0)),
];
const WIDE: f32 = 240.0;
const TOP: f32 = -40.0;
const HIGH: f32 = 100.0;
/// It is drawn a little taller than on the grid, as it is always small.
pub const TALL: f32 = 0.53;

/// All of it, counted from the corner of a place that it fills.
fn outline((w, h): (f32, f32)) -> Vec<(f32, f32)> {
    let mut half = vec![HEAD];
    for to in HALF {
        let from = half[half.len() - 1];
        // Small as it is, nobody sees that the curves are lines.
        match to {
            Line(x, y) => half.push((x, y)),
            Bend(a, to) => half.extend((1..=6).map(|i| along([from, a, to], i as f32 / 6.0))),
            Curve(a, b, to) => half.extend((1..=10).map(|i| {
                let t = i as f32 / 10.0;
                mix(along([from, a, b], t), along([a, b, to], t), t)
            })),
        }
    }
    let left: Vec<_> = half.iter().rev().filter(|p| p.0 > 0.0).map(|p| (-p.0, p.1)).collect();
    half.extend(left);
    half.into_iter().map(|(x, y)| ((x / WIDE + 0.5) * w, (y - TOP) / HIGH * h)).collect()
}
fn mix(a: (f32, f32), b: (f32, f32), t: f32) -> (f32, f32) {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}
fn along([a, b, c]: [(f32, f32); 3], t: f32) -> (f32, f32) {
    mix(mix(a, b, t), mix(b, c, t), t)
}

/// So wide around that point. `gap`: a line around it in that colour, so that it stands apart from what is below.
pub fn draw(p: &Painter, (x, y): (f32, f32), wide: f32, col: Color, gap: Option<Color>) {
    let r = rect(x, y, 0.0, 0.0).center(wide, wide * TALL);
    let shape = [outline((r.w, r.h))];
    if let Some(g) = gap {
        p.trace(&shape, true, r, 3.0, g);
    }
    p.contours(&shape, r, col);
}

/// How large the sign on a card is, and how far its light reaches.
const SIGN: f32 = 27.0;
const LIGHT: f32 = 26.0;
/// Closer than that nothing may be. Further out the light is so faint that nobody sees it on a word.
const NEAR: f32 = 20.0;
/// The middle of the sign at the lower right of a card, if none of these is too close.
pub fn corner(card: Rect, taken: &[Rect]) -> Option<(f32, f32)> {
    let at = (card.right() - 25.0, card.bottom() - 21.0);
    let touches = |r: &Rect| {
        let near = (at.0.clamp(r.x, r.right()) - at.0, at.1.clamp(r.y, r.bottom()) - at.1);
        r.w > 0.0 && near.0.hypot(near.1) < NEAR
    };
    (!taken.iter().any(touches)).then_some(at)
}
/// The sign with its light.
pub fn sign(p: &Painter, at: (f32, f32), col: Color) {
    p.light(at, LIGHT, col.alpha(0.45));
    draw(p, at, SIGN, col, None);
}

/// The hem of what is black, which belongs to the same style.
pub fn hem(st: &State) -> Option<Hem> {
    let (cut, line) = match st.motif() {
        Motif::Off => return None,
        Motif::Signal => (Cut::Cape, None),
        Motif::Rain => (Cut::Torn, None),
        Motif::Deco => (Cut::Steps, Some(st.black.accent.alpha(0.75))),
    };
    Some(Hem { cut, line, mark: st.black.accent.alpha(0.9) })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn it_fills_its_place_and_is_the_same_on_both_sides() {
        let all = outline((240.0, 100.0));
        let (x, y): (Vec<f32>, Vec<f32>) = all.iter().copied().unzip();
        let ends = |v: &[f32]| (v.iter().copied().fold(f32::MAX, f32::min), v.iter().copied().fold(f32::MIN, f32::max));
        assert_eq!((ends(&x), ends(&y)), ((0.0, 240.0), (0.0, 100.0)));
        assert!(all.iter().all(|p| all.iter().any(|q| (q.0 - (240.0 - p.0)).abs() < 0.01 && (q.1 - p.1).abs() < 0.01)));
    }
    #[test]
    fn it_gives_way_to_whatever_is_on_the_card() {
        let card = rect(0.0, 0.0, 340.0, 83.0);
        let line = |w: f32| rect(70.0, 51.0, w, 17.0);
        assert!(corner(card, &[]).is_some() && corner(card, &[line(220.0)]).is_some());
        assert!(corner(card, &[line(228.0)]).is_none() && corner(card, &[line(252.0)]).is_none());
        // A line with nothing in it takes no room.
        assert!(corner(card, &[rect(300.0, 51.0, 0.0, 17.0)]).is_some());
    }
}
