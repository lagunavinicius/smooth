//! A hem for what is black and hangs on the upper or the lower edge of the screen: its far side is cut like a cape, like torn cloth
//! or like the steps of a tower. A panel has all of it, an island none, and a mark a small one.
//!
//! The same points are drawn by the compositor, where the hem follows the springs of the glass, and by `drawn` for those who have
//! none. Under the glass the black goes on, so its round corners fill up; the line of the glass ends where that begins.
use crate::gfx::Gfx;
use crate::glass::{ui_color, Glass};
use crate::notch::Way;
use crate::seam::{Path, Seam};
use smooth_shapes::color::Color;
use smooth_shapes::Rect;
use windows::core::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::UI::Composition::*;
use windows_numerics::Vector2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cut {
    Cape,
    Torn,
    Steps,
}
/// What the hem looks like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hem {
    pub cut: Cut,
    /// The line along it, if it is not that of the rest of the outline.
    pub line: Option<Color>,
    /// That of a mark, and of everything around the mark.
    pub mark: Color,
}

/// Up to the first of these heights there is no hem, and from the second on there is all of it, in units of the interface.
const GROWS: (f32, f32) = (60.0, 130.0);
/// How deep it is at the most.
pub const DEEP: f32 = 28.0;
/// More than the thickness of the line along the glass.
const LINE: f32 = 2.0;
/// Further than it, where it is hidden by the glass.
const UNDER: f32 = 1.0;

/// From left to right as a part of the width, and how deep in units of the interface.
type Point = (f32, f32);
fn points(cut: Cut, small: bool) -> Vec<Point> {
    // `half`: the other one is the same. `up`: how far the curves between two points are drawn back, seen from the higher one. Cloth tears in straight lines.
    let (half, whole, up): (&[Point], &[Point], f32) = match (cut, small) {
        (Cut::Cape, false) => (&[(0.0, 17.0), (0.17, 7.0), (0.33, 13.0), (0.5, 27.0)], &[], 9.0),
        (Cut::Torn, false) => (
            &[],
            &[
                (0.0, DEEP),
                (0.03, 14.0),
                (0.055, 17.0),
                (0.085, 7.0),
                (0.12, 10.0),
                (0.15, 4.0),
                (0.2, 19.0),
                (0.215, 12.0),
                (0.235, 14.0),
                (0.265, 5.0),
                (0.32, 2.0),
                (0.35, 9.0),
                (0.37, 6.0),
                (0.415, 16.0),
                (0.43, 8.0),
                (0.48, 3.0),
                (0.53, 6.0),
                (0.56, 13.0),
                (0.575, 9.0),
                (0.62, 27.0),
                (0.64, 15.0),
                (0.66, 17.0),
                (0.69, 6.0),
                (0.74, 3.0),
                (0.78, 11.0),
                (0.8, 7.0),
                (0.84, 18.0),
                (0.855, 10.0),
                (0.9, 4.0),
                (0.93, 8.0),
                (0.965, 15.0),
                (1.0, 25.0),
            ],
            0.0,
        ),
        (Cut::Steps, false) => (&[(0.0, 1.0), (0.2, 1.0), (0.2, 7.0), (0.32, 7.0), (0.32, 13.0), (0.42, 13.0), (0.42, 19.0), (0.5, 25.0)], &[], 0.0),
        (Cut::Cape, true) => (&[(0.0, 0.0), (0.17, 2.4), (0.33, 2.8), (0.5, 5.2)], &[], 1.4),
        (Cut::Torn, true) => (
            &[],
            &[
                (0.0, 0.0),
                (0.08, 1.0),
                (0.13, 3.4),
                (0.16, 1.8),
                (0.25, 1.0),
                (0.3, 2.6),
                (0.33, 1.4),
                (0.41, 4.4),
                (0.44, 2.2),
                (0.53, 1.2),
                (0.6, 5.4),
                (0.64, 2.6),
                (0.72, 1.2),
                (0.79, 3.6),
                (0.82, 1.8),
                (0.92, 0.8),
                (1.0, 0.0),
            ],
            0.0,
        ),
        (Cut::Steps, true) => (&[(0.0, 0.0), (0.2, 0.0), (0.2, 1.5), (0.36, 1.5), (0.36, 3.0), (0.42, 3.0), (0.5, 5.0)], &[], 0.0),
    };
    let mut all = [half, whole].concat();
    all.extend(half.iter().rev().filter(|p| p.0 < 0.5).map(|p| (1.0 - p.0, p.1)));
    if up == 0.0 {
        return all;
    }
    let mut out = vec![all[0]];
    for to in &all[1..] {
        let from = out[out.len() - 1];
        let bend = ((from.0 + to.0) / 2.0, (from.1.min(to.1) - up).max(-from.1.min(to.1)));
        out.extend((1..=10).map(|i| {
            let (b, a) = (i as f32 / 10.0, 1.0 - i as f32 / 10.0);
            let at = |p: f32, q: f32, r: f32| a * a * p + 2.0 * a * b * q + b * b * r;
            (at(from.0, bend.0, to.0), at(from.1, bend.1, to.1).max(0.0))
        }));
    }
    out
}

/// How much there is of it on something so high, and of the small one. Both in units of the interface.
fn grown(high: f32) -> (f32, f32) {
    let part = |from: f32, to: f32| ((high - from) / (to - from)).clamp(0.0, 1.0);
    (part(GROWS.0, GROWS.1), 1.0 - part(7.0, 18.0))
}
/// Lines, or outlines if `filled`, in a colour.
pub struct Drawn {
    pub points: Vec<(f32, f32)>,
    pub color: Color,
    pub filled: bool,
}
/// The hem of something at rest that is so large and hangs there, in the order in which it is painted over that. `k`: pixels to a unit
/// of the interface, `line`: what the line along the rest of it is drawn in.
pub fn drawn(hem: &Hem, r: Rect, radius: f32, k: f32, way: Way, line: Color) -> Vec<Drawn> {
    let (big, small) = grown(r.h / k);
    if way.upright() || big.max(small) <= 0.5 {
        return vec![];
    }
    let (deep, ink) = if small > 0.5 { (1.0, hem.mark) } else { (big, hem.line.unwrap_or(line)) };
    let side = if small > 0.5 { hem.mark } else { line };
    let (edge, up) = if way.up() > 0.0 { (r.bottom(), 1.0) } else { (r.y, -1.0) };
    let cut: Vec<_> = points(hem.cut, small > 0.5).iter().map(|p| (p.0, edge + p.1 * k * deep * up)).collect();
    // The line lies inside of the black.
    let at = |inset: f32| cut.iter().map(move |p| (r.x + inset + p.0 * (r.w - 2.0 * inset), p.1)).collect::<Vec<_>>();
    let top = edge - radius.max(LINE * k).min(r.h / 2.0) * up;
    let mut fill = at(0.0);
    fill.extend([(r.right(), top), (r.x, top)]);
    let lines = at(k / 2.0);
    let (first, last) = (lines[0], lines[lines.len() - 1]);
    let sides = [first, last].map(|p| Drawn { points: vec![(p.0, top), (p.0, edge)], color: side, filled: false });
    let ends = [first, last].map(|p| Drawn { points: vec![(p.0, edge), p], color: side, filled: false });
    [Drawn { points: fill, color: Color::BLACK, filled: true }].into_iter().chain(sides).chain(ends).chain([Drawn { points: lines, color: ink, filled: false }]).collect()
}

/// A path of straight lines for the compositor: a unit wide, and as deep as it is.
fn path(gfx: &Gfx, all: &[&[(f32, f32)]], filled: bool) -> Result<CompositionPathGeometry> {
    let at = |p: &(f32, f32)| Vector2 { X: p.0, Y: p.1 };
    unsafe {
        let g = gfx.factory.CreatePathGeometry()?;
        let s = g.Open()?;
        for o in all {
            s.BeginFigure(at(&o[0]), if filled { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
            o[1..].iter().for_each(|p| s.AddLine(at(p)));
            s.EndFigure(if filled { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
        }
        s.Close()?;
        let path: windows::Graphics::IGeometrySource2D = Path(g.cast()?).into();
        gfx.compositor.CreatePathGeometryWithPath(&CompositionPath::Create(&path)?)
    }
}

/// The hem of a piece of glass.
pub(crate) struct Trim {
    /// Below the glass, and above it.
    under: ContainerVisual,
    over: ContainerVisual,
    shapes: Vec<ShapeVisual>,
}
impl Trim {
    /// `line`: what the rest of the outline is drawn in. `ink`: the brush for that, which is another one for a mark.
    pub fn new(glass: &Glass, seam: &Seam, hem: &Hem, line: Color, ink: &CompositionBrush) -> Result<Trim> {
        let (gfx, c) = (&glass.gfx, &glass.gfx.compositor);
        let (x, y) = ("(g.px - g.w * g.ax)", "(g.py - g.h * g.ay)");
        // From the middle of the screen to its edge everything is the other way round on the lower one.
        let up = glass.up();
        let (edge, corner) = if up > 0.0 { (format!("({y} + g.h)"), format!("({y} + g.h - {ROUND})")) } else { (y.to_string(), y.to_string()) };
        let expr = |e: String| seam.expr(glass, &e);
        let plain = |col: Color| c.CreateColorBrushWithColor(ui_color(col));
        let mut trim = Trim { under: c.CreateContainerVisual()?, over: c.CreateContainerVisual()?, shapes: vec![] };
        let size = glass.rim.Size()?;

        let sides = c.CreateSpriteVisual()?;
        sides.SetBrush(&plain(Color::BLACK)?)?;
        sides.StartAnimation(h!("Offset"), &expr(format!("Vector3({x}, {corner}, 0)"))?)?;
        sides.StartAnimation(h!("Size"), &expr(format!("Vector2(g.w, {ROUND})"))?)?;
        sides.StartAnimation(h!("Opacity"), &expr(SEEN.into())?)?;
        trim.under.Children()?.InsertAtTop(&sides)?;
        for left in [x.to_string(), format!("({x} + g.w - j.line)")] {
            let v = c.CreateSpriteVisual()?;
            v.SetBrush(ink)?;
            // It can be a pixel and a half wide.
            v.SetBorderMode(CompositionBorderMode::Soft)?;
            v.StartAnimation(h!("Offset"), &expr(format!("Vector3({left}, {corner}, 0)"))?)?;
            v.StartAnimation(h!("Size"), &expr(format!("Vector2(j.line, {ROUND})"))?)?;
            v.StartAnimation(h!("Opacity"), &expr(SEEN.into())?)?;
            trim.over.Children()?.InsertAtTop(&v)?;
        }
        for small in [false, true] {
            let cut = points(hem.cut, small);
            let (from, to) = (cut[0], cut[cut.len() - 1]);
            let body = [&[(0.0, -UNDER)], &cut[..], &[(1.0, -UNDER)]].concat();
            let ends = [[(from.0, 0.0), from], [(to.0, 0.0), to]];
            let (ink, side) = if small { (hem.mark, hem.mark) } else { (hem.line.unwrap_or(line), line) };
            let (deep, seen) = if small { ("1", "j.low") } else { ("j.hem", "Clamp(j.hem * 4, 0, 1)") };
            let parts =
                [(path(gfx, &[&body], true)?, Color::BLACK, &trim.under), (path(gfx, &ends.each_ref().map(|e| &e[..]), false)?, side, &trim.over), (path(gfx, &[&cut], false)?, ink, &trim.over)];
            for (n, (geometry, colour, on)) in parts.into_iter().enumerate().filter(|(n, _)| *n != 1 || from.1 > 0.0) {
                let shape = c.CreateSpriteShapeWithGeometry(&geometry)?;
                // The line lies inside of the black.
                let inset = if n == 0 {
                    shape.SetFillBrush(&plain(colour)?)?;
                    "0"
                } else {
                    shape.SetStrokeBrush(&plain(colour)?)?;
                    shape.SetIsStrokeNonScaling(true)?;
                    shape.StartAnimation(h!("StrokeThickness"), &expr("j.line".into())?)?;
                    "j.line"
                };
                shape.StartAnimation(h!("Offset"), &expr(format!("Vector2({x} + {inset} / 2, {edge})"))?)?;
                shape.StartAnimation(h!("Scale"), &expr(format!("Vector2(Max(g.w - {inset}, 0.01), Max({deep} * g.k, 0.001) * {up})"))?)?;
                let v = c.CreateShapeVisual()?;
                v.SetSize(size)?;
                v.SetBorderMode(CompositionBorderMode::Soft)?;
                v.Shapes()?.Append(&shape)?;
                v.StartAnimation(h!("Opacity"), &expr(seen.into())?)?;
                on.Children()?.InsertAtTop(&v)?;
                trim.shapes.push(v);
            }
        }
        let kids = glass.whole.Children()?;
        kids.InsertAbove(&trim.under, &glass.shadow)?;
        kids.InsertBelow(&trim.over, &glass.above)?;
        Ok(trim)
    }
    pub fn resize(&self, size: Vector2) -> Result<()> {
        self.shapes.iter().try_for_each(|v| v.SetSize(size))
    }
    pub fn remove(&self, glass: &Glass) -> Result<()> {
        let kids = glass.whole.Children()?;
        kids.Remove(&self.under)?;
        kids.Remove(&self.over)
    }
}
/// How far up the corners of the glass reach, for formulas. Square ones leave room for the line along them, as in `LINE`.
const ROUND: &str = "Min(Max(g.r, 2 * g.k), g.h / 2)";
/// Whether there is a hem at all, the small one or the other.
const SEEN: &str = "Max(j.low, Clamp(j.hem * 4, 0, 1))";
/// How much there is of the large one.
pub(crate) fn grows() -> String {
    format!("Clamp((g.h - {} * g.k) / ({} * g.k), 0, 1)", GROWS.0, GROWS.1 - GROWS.0)
}
/// How high the line along the glass goes, which the hem has one of its own instead of.
pub(crate) fn line_ends() -> String {
    format!("((j.hem > 0.125 || j.low > 0.5) ? Max(g.h - j.high - {ROUND}, 0) : g.h)")
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_shapes::rect;
    const CUTS: [Cut; 3] = [Cut::Cape, Cut::Torn, Cut::Steps];

    #[test]
    fn it_goes_from_side_to_side_and_not_too_deep() {
        for (cut, small) in CUTS.into_iter().flat_map(|c| [(c, false), (c, true)]) {
            let p = points(cut, small);
            assert!(p[0].0 == 0.0 && (p[p.len() - 1].0 - 1.0).abs() < 0.001, "{cut:?}");
            assert!(p.windows(2).all(|w| w[0].0 <= w[1].0 + 0.0001), "{cut:?} never turns back");
            let deep = p.iter().map(|p| p.1).fold(0.0, f32::max);
            assert!(p.iter().all(|p| p.1 >= 0.0) && deep <= if small { 6.0 } else { DEEP }, "{cut:?}: {deep}");
        }
        for cut in [Cut::Cape, Cut::Steps] {
            let p = points(cut, false);
            assert!(p.iter().zip(p.iter().rev()).all(|(a, b)| (a.0 - (1.0 - b.0)).abs() < 0.001 && (a.1 - b.1).abs() < 0.001), "{cut:?} is the same on both sides");
        }
    }
    #[test]
    fn a_panel_has_all_of_it_an_island_none_and_a_mark_a_small_one() {
        let hem = Hem { cut: Cut::Cape, line: None, mark: Color::WHITE };
        let of = |h: f32, way: Way| {
            let y = if way == Way::Bottom { 700.0 - h } else { 0.0 };
            drawn(&hem, rect(40.0, y, 200.0, h), 20.0, 1.0, way, Color::WHITE)
        };
        for h in [26.0, 27.0, 36.0, 44.0, 56.0] {
            assert!(of(h, Way::Top).is_empty(), "{h}");
        }
        assert!(of(178.0, Way::Left).is_empty() && of(178.0, Way::Right).is_empty());
        for (h, most) in [(178.0, 27.0), (148.0, 27.0), (4.0, 5.2)] {
            let (top, low) = (of(h, Way::Top), of(h, Way::Bottom));
            let far = |all: &[Drawn], f: fn(f32, f32) -> f32, from: f32| all.iter().flat_map(|d| &d.points).map(|p| p.1).fold(from, f);
            assert!((far(&top, f32::max, 0.0) - h - most).abs() < 0.01);
            assert!((700.0 - h - far(&low, f32::min, 900.0) - most).abs() < 0.01, "it points up at the lower edge");
        }
    }
}
