//! Where something meets the edge of the screen, or the next piece of a row that looks like one.
//!
//! What hangs on the edge has soft ends there. They are no parts of their own, or a line would show where they begin as soon
//! as anything shines through. Instead one sheet reaches from tip to tip, and four clips, one inside the other, each take
//! away what is outside one of its corners.
use crate::gfx::Gfx;
use crate::glass::{drive, put, span, Glass, Sides};
use crate::notch::{self, Way};
use smooth_motion::{Animated, Spring};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Graphics::{IGeometrySource2D, IGeometrySource2D_Impl};
use windows::Win32::Foundation::E_NOTIMPL;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::System::WinRT::Graphics::Direct2D::*;
use windows::UI::Composition::*;
use windows_numerics::Vector2;

/// The numbers that are told, beside those of the glass: is the left side shared, and the right one? Of what hangs at the side of
/// the screen that is the upper one, and the lower one.
const NAMES: [&HSTRING; 2] = [h!("sl"), h!("sr")];
/// Further than anything on a screen, and for the clips in the size of a corner.
const FAR: f32 = 100_000.0;
/// Up to the first of these heights glass is a mark, which has to be seen on anything, and from the second on glass as ever.
const MARK: (f32, f32) = (7.0, 18.0);
const WIDE: f32 = 4096.0;

/// Tells the compositor about a path of Direct2D.
#[implement(IGeometrySource2D, IGeometrySource2DInterop)]
pub(crate) struct Path(pub ID2D1Geometry);
impl IGeometrySource2D_Impl for Path_Impl {}
impl IGeometrySource2DInterop_Impl for Path_Impl {
    fn GetGeometry(&self) -> Result<ID2D1Geometry> {
        Ok(self.0.clone())
    }
    fn TryGetGeometryUsingFactory(&self, _: Ref<ID2D1Factory>) -> Result<ID2D1Geometry> {
        Err(E_NOTIMPL.into())
    }
}

/// All that is not outside of one corner, which lies in the origin and is one unit large. `side`: 1 if the glass goes on to
/// the right, -1 to the left. `down`: the same for up and down. All of that is turned by `way`.
/// A soft end goes out to the side at the origin, a round corner is cut away there.
fn corner(gfx: &Gfx, way: Way, soft: bool, side: f32, down: f32) -> Result<CompositionPathGeometry> {
    let at = |x: f32, y: f32| {
        let (x, y) = way.turn((x * side, y * down));
        Vector2 { X: x, Y: y }
    };
    let (from, to, rest) = if soft {
        (at(-1.0, 0.0), at(0.0, 1.0), [at(0.0, WIDE), at(WIDE, WIDE), at(WIDE, -WIDE), at(-1.0, -WIDE)])
    } else {
        (at(0.0, 1.0), at(1.0, 0.0), [at(WIDE, 0.0), at(WIDE, WIDE), at(-WIDE, WIDE), at(-WIDE, 1.0)])
    };
    // The way round changes with each side it is turned over to.
    let turn = if (side * down > 0.0) != way.upright() { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE };
    unsafe {
        let g = gfx.factory.CreatePathGeometry()?;
        let s = g.Open()?;
        s.BeginFigure(from, D2D1_FIGURE_BEGIN_FILLED);
        s.AddArc(&D2D1_ARC_SEGMENT { point: to, size: D2D_SIZE_F { width: 1.0, height: 1.0 }, rotationAngle: 0.0, sweepDirection: turn, arcSize: D2D1_ARC_SIZE_SMALL });
        s.AddLines(&rest);
        s.EndFigure(D2D1_FIGURE_END_CLOSED);
        s.Close()?;
        let path: IGeometrySource2D = Path(g.cast()?).into();
        gfx.compositor.CreatePathGeometryWithPath(&CompositionPath::Create(&path)?)
    }
}

pub(crate) struct Seam {
    props: CompositionPropertySet,
    values: RefCell<[Animated; 2]>,
    told: Cell<bool>,
    /// Makes it solid while it is a mark.
    pub fill: SpriteVisual,
    /// The lines along the soft ends.
    pub rims: Vec<ShapeVisual>,
}

impl Seam {
    /// `j` in formulas. `wide` and `high` are the soft ends as they are at the moment, `low` how much it is only a mark, `line`
    /// how thick the line along it is, `hem` how much there is of a hem, and `whole` how much there is of the glass and not of its mark.
    pub fn new(glass: &Glass) -> Result<Seam> {
        let (props, h) = (glass.gfx.compositor.CreatePropertySet()?, glass.way().size().1);
        for n in NAMES.iter().chain(&[h!("wide"), h!("high"), h!("low"), h!("line"), h!("hem")]) {
            props.InsertScalar(n, 0.0)?;
        }
        props.InsertScalar(h!("whole"), 1.0)?;
        let fill = glass.gfx.compositor.CreateSpriteVisual()?;
        let seam = Seam { props, values: RefCell::new([Animated::new(0.0); 2]), told: Cell::new(false), fill, rims: vec![] };
        seam.props.StartAnimation(h!("low"), &seam.expr(glass, &format!("Clamp(({} * g.k - {h}) / ({} * g.k), 0, 1)", MARK.1, MARK.1 - MARK.0))?)?;
        seam.thick(glass, 1.0)?;
        let (wide, high) = notch::end_expr(glass.way());
        seam.props.StartAnimation(h!("high"), &seam.expr(glass, &format!("Abs(g.up) * {high}"))?)?;
        seam.props.StartAnimation(h!("wide"), &seam.expr(glass, &format!("Abs(g.up) * ({wide})"))?)?;
        if glass.up() == 0.0 {
            // Over the tint, and just as large.
            seam.fill.StartAnimation(h!("Offset"), &seam.expr(glass, "Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)")?)?;
            seam.fill.StartAnimation(h!("Size"), &seam.expr(glass, "Vector2(g.w, g.h)")?)?;
            seam.fill.StartAnimation(h!("Opacity"), &seam.expr(glass, "j.low")?)?;
            glass.tint.Parent()?.Children()?.InsertAbove(&seam.fill, &glass.tint)?;
        }
        Ok(seam)
    }
    /// How thick the line is, `by` so much more than usual. What is solid has the same one in all sizes.
    pub fn thick(&self, glass: &Glass, by: f32) -> Result<()> {
        self.props.StartAnimation(h!("line"), &self.expr(glass, &format!("{by} * (1 + (g.k - 1) * Max(j.low, Abs(g.up)))"))?)
    }
    /// A formula in which `g` is the shape and `j` are the sides.
    pub fn expr(&self, glass: &Glass, e: &str) -> Result<ExpressionAnimation> {
        let x = glass.gfx.compositor.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?;
        x.SetReferenceParameter(h!("g"), &glass.props)?;
        x.SetReferenceParameter(h!("j"), &self.props)?;
        Ok(x)
    }

    /// Give what hangs on an edge its outline, and the line along that.
    pub fn cut(&mut self, glass: &Glass) -> Result<()> {
        let (gfx, way, up) = (&glass.gfx, glass.way(), glass.up());
        let c = &gfx.compositor;
        let ((x, y), (w, h)) = (way.from(), way.size());
        let (near, beyond) = (format!("({y})"), format!("({y} + {h})"));
        let (edge, far) = if up > 0.0 { (near, beyond) } else { (beyond, near) };
        let q = &format!("Min(g.r, {h} / 2)");
        let wide = format!("({q} + {})", notch::soft_expr(way));
        let sides = [(&format!("({x})"), 1.0, "sl"), (&format!("({x} + {w})"), -1.0, "sr")];

        let mut inner: ContainerVisual = glass.content.Parent()?;
        let kids = glass.whole.Children()?;
        let size = inner.Size()?;
        kids.Remove(&inner)?;
        for (n, (soft, (x, side, s))) in [true, false].into_iter().flat_map(|soft| sides.map(|s| (soft, s))).enumerate() {
            if n > 0 {
                let outer = c.CreateContainerVisual()?;
                outer.SetSize(size)?;
                outer.Children()?.InsertAtTop(&inner)?;
                inner = outer;
            }
            let clip = c.CreateGeometricClipWithGeometry(&corner(gfx, way, soft, side, if soft { up } else { -up })?)?;
            let (at, large) = if soft {
                (way.pair(x, &edge), way.pair("Max(j.wide, 0.01)", "Max(j.high, 0.01)"))
            } else {
                // On a side that is shared the corner lies out there.
                (way.pair(&format!("{x} - {side} * {wide} * Clamp(j.{s}, 0, 1)"), &far), way.pair(&format!("Max({wide}, 0.01)"), &format!("Max({q}, 0.01)")))
            };
            clip.StartAnimation(h!("Offset"), &self.expr(glass, &at)?)?;
            clip.StartAnimation(h!("Scale"), &self.expr(glass, &large)?)?;
            inner.SetClip(&clip)?;
            // A mark is only a few pixels high. In a window this is what Windows does by itself, but not in a picture of the visuals alone.
            inner.SetBorderMode(CompositionBorderMode::Soft)?;
        }
        kids.InsertAbove(&inner, &glass.shadow)?;
        glass.rim.SetBorderMode(CompositionBorderMode::Soft)?;

        // The line goes round the far corners.
        glass.line.StartAnimation(h!("CornerRadius"), &self.expr(glass, &way.pair(&format!("Max({wide} - j.line / 2, 0)"), &format!("Max({q} - j.line / 2, 0)")))?)?;
        // Each end has a quarter of a line round what it leaves free.
        for (x, side, s) in sides {
            let v = c.CreateShapeVisual()?;
            v.SetBorderMode(CompositionBorderMode::Soft)?;
            let ring = c.CreateEllipseGeometry()?;
            ring.StartAnimation(h!("Radius"), &self.expr(glass, &way.pair("j.wide + j.line / 2", "j.high + j.line / 2"))?)?;
            let centre = (if side > 0.0 { "0" } else { "j.wide + j.line" }, if up > 0.0 { "j.high" } else { "0" });
            ring.StartAnimation(h!("Center"), &self.expr(glass, &way.pair(centre.0, centre.1))?)?;
            let shape = c.CreateSpriteShapeWithGeometry(&ring)?;
            shape.SetStrokeThickness(1.0)?;
            v.Shapes()?.Append(&shape)?;
            v.StartAnimation(h!("Size"), &self.expr(glass, &way.pair("j.wide + j.line", "j.high"))?)?;
            let left = if side > 0.0 { format!("{x} - j.wide") } else { format!("{x} - j.line") };
            let top = if up > 0.0 { edge.to_string() } else { format!("{edge} - j.high") };
            v.StartAnimation(h!("Offset"), &self.expr(glass, &way.place(&left, &top))?)?;
            v.StartAnimation(h!("Opacity"), &self.expr(glass, &format!("1 - Clamp(j.{s}, 0, 1)"))?)?;
            kids.InsertAbove(&v, &glass.rim)?;
            self.rims.push(v);
        }
        Ok(())
    }
    /// Let it have a hem from a certain height on, or none any more.
    pub fn hem(&self, glass: &Glass, on: bool) -> Result<()> {
        if on {
            self.props.StartAnimation(h!("hem"), &self.expr(glass, &crate::hem::grows())?)
        } else {
            put(&self.props, h!("hem"), 0.0)
        }
    }
    /// The outline goes on beyond a side that is shared, but the glass and the line do not, and where there are soft ends the
    /// line stops above them. Until it is no longer shared, nothing goes any further there, not even the shadow. `reach`: how
    /// far that does, `whole`: the backdrop is a picture as large as the screen. `hem`: the line does not go all the way round.
    pub fn close(&self, glass: &Glass, reach: f32, whole: bool, hem: bool) -> Result<()> {
        let (c, way, up) = (&glass.gfx.compositor, glass.way(), glass.up());
        let ((x, y), (w, h)) = (way.from(), way.size());
        let open = c.CreateRectangleGeometry()?;
        let from = match up {
            0.0 => format!("{} - {FAR}", way.turn(("g.px", "g.py")).1),
            _ if up > 0.0 => format!("{y} + j.high"),
            _ => format!("{y} + {h} - j.high - {FAR}"),
        };
        let ends = crate::hem::line_ends();
        let (from, far) = match (hem, up) {
            (true, u) if u > 0.0 => (from, ends),
            (true, _) => (format!("{y} + {h} - j.high - {ends}"), ends),
            (false, 0.0) => (from, (2.0 * FAR).to_string()),
            (false, _) => (from, FAR.to_string()),
        };
        open.StartAnimation(h!("Offset"), &self.expr(glass, &way.pair(x, &from))?)?;
        open.StartAnimation(h!("Size"), &self.expr(glass, &way.pair(w, &far))?)?;
        let open = c.CreateGeometricClipWithGeometry(&open)?;
        glass.rim.SetClip(&open)?;
        if up == 0.0 {
            // A clip moves along with what it belongs to. Any other backdrop is only as large as the glass anyway.
            glass.backdrop.SetClip(whole.then_some(&open.cast::<CompositionClip>()?))?;
        }

        let clip = c.CreateInsetClip()?;
        // Nothing has a size of its own here, so all of it is measured from the origin.
        let free = |s: &str| format!("(1 - Clamp(j.{s}, 0, 1)) * (g.r + j.high + {})", reach * 2.0);
        let (first, last) = if way.upright() {
            clip.SetLeftInset(-FAR)?;
            clip.SetRightInset(-FAR)?;
            (h!("TopInset"), h!("BottomInset"))
        } else {
            clip.SetTopInset(-FAR)?;
            clip.SetBottomInset(-FAR)?;
            (h!("LeftInset"), h!("RightInset"))
        };
        clip.StartAnimation(first, &self.expr(glass, &format!("{x} - {}", free("sl")))?)?;
        clip.StartAnimation(last, &self.expr(glass, &format!("-({x} + {w} + {})", free("sr")))?)?;
        glass.whole.SetClip(&clip)
    }

    /// Head for other sides, now that the glass has set out for another shape.
    pub fn go(&self, glass: &Glass, shared: Sides, spring: Option<Spring>) -> Result<()> {
        let now = Instant::now();
        let spring = spring.filter(|_| self.told.replace(true));
        for ((a, name), to) in self.values.borrow_mut().iter_mut().zip(NAMES).zip(shared.map(|s| s as u8 as f32)) {
            if a.target() != to || spring.is_none() && !a.settled(now) {
                drive(&glass.gfx.compositor, &self.props, name, a, to, spring, now)?;
            }
        }
        Ok(())
    }
    /// Let `whole` go this way: seconds from now, and the value there.
    pub fn follow(&self, path: &[(f32, f32)]) -> Result<()> {
        let end = path[path.len() - 1];
        if end.0 <= 0.0 {
            return put(&self.props, h!("whole"), end.1);
        }
        let c = self.props.Compositor()?;
        let a = c.CreateScalarKeyFrameAnimation()?;
        let even = c.CreateLinearEasingFunction()?;
        for (t, v) in path {
            a.InsertKeyFrameWithEasingFunction((t / end.0).min(1.0), *v, &even)?;
        }
        // Turned round when it had all but arrived, there may be next to nothing left. The compositor takes no less than this.
        a.SetDuration(span(Duration::from_secs_f32(end.0).max(Duration::from_millis(1))))?;
        self.props.StartAnimation(h!("whole"), &a)
    }
    pub fn settle(&self, glass: &Glass, now: Instant) -> Result<()> {
        for (a, name) in self.values.borrow_mut().iter_mut().zip(NAMES) {
            if a.settled(now) {
                let to = a.target();
                drive(&glass.gfx.compositor, &self.props, name, a, to, None, now)?;
            }
        }
        Ok(())
    }
}
