//! A piece of glass: backdrop, tint, rim, shadow and content that all follow one shape.
//!
//! The shape is five numbers in one property set. Springs run on those numbers inside the
//! compositor, and everything else is an expression of them, so no part can lag behind another.
use crate::effect::Effect;
use crate::gfx::Gfx;
use crate::hem::{Hem, Trim};
use crate::notch::{self, Way};
use crate::seam::Seam;
use smooth_motion::{Animated, Fade, Spring, FULL};
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::{IReference, PropertyValue, TimeSpan};
use windows::Graphics::Effects::IGraphicsEffectSource;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

pub fn ui_color(c: Color) -> windows::UI::Color {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    windows::UI::Color { A: q(c.a), R: q(c.r), G: q(c.g), B: q(c.b) }
}
pub fn single(v: f32) -> Result<IReference<f32>> {
    PropertyValue::CreateSingle(v)?.cast()
}
pub fn span(d: Duration) -> TimeSpan {
    TimeSpan { Duration: (d.as_nanos() / 100) as i64 }
}

/// How the glass is made; shared by all pieces on one screen.
#[derive(Clone)]
pub enum Backdrop {
    /// What is behind the window, blurred live by the compositor.
    Live,
    /// The wallpaper, blurred once. Placed at the origin of the overlay.
    Wallpaper(CompositionBrush),
    Solid,
}

#[derive(Clone)]
pub struct GlassStyle {
    pub backdrop: Backdrop,
    /// None at all, if nobody wants one.
    shadow: Option<CompositionNineGridBrush>,
    shadow_reach: f32,
    /// How far it falls, and which way.
    shadow_drop: (f32, f32),
    /// The far side of what is black.
    hem: Option<Hem>,
}

impl GlassStyle {
    /// `round`: 1 for a shadow of round corners, 0 for one of square ones. `way`: where it falls, `(0, 1)` is down.
    pub fn new(gfx: &Rc<Gfx>, backdrop: Backdrop, scale: f32, (strength, round): (f32, f32), way: (f32, f32)) -> Result<GlassStyle> {
        let (reach, corner) = ((34.0 * scale).round(), (22.0 * scale * round).round());
        let make = || -> Result<CompositionNineGridBrush> {
            let inset = reach + corner;
            let n = (inset * 2.0) as u32 + 2;
            let px = shadow_pixels(n, reach, corner, strength);
            let layer = gfx.layer()?;
            layer.paint(n as f32, n as f32, 1.0, |p| p.raw(n, n, &px))?;
            layer.stretch()?;
            let nine = gfx.compositor.CreateNineGridBrush()?;
            nine.SetInsets(inset)?;
            nine.SetSource(layer.brush())?;
            Ok(nine)
        };
        let shadow = if strength > 0.0 { Some(make()?) } else { None };
        let drop = (reach * 0.18).round();
        Ok(GlassStyle { backdrop, shadow, shadow_reach: reach, shadow_drop: (way.0 * drop, way.1 * drop), hem: None })
    }
    /// The same, where the far side of what is black has a hem.
    pub fn hemmed(self, hem: Option<Hem>) -> GlassStyle {
        GlassStyle { hem, ..self }
    }
    /// The same for what lies at another edge of the screen, `way` as for `new`.
    pub fn falling(&self, way: (f32, f32)) -> GlassStyle {
        let drop = self.shadow_drop.0.abs().max(self.shadow_drop.1.abs());
        GlassStyle { shadow_drop: (way.0 * drop, way.1 * drop), ..self.clone() }
    }
}

fn shadow_pixels(n: u32, reach: f32, corner: f32, strength: f32) -> Vec<u8> {
    let half = n as f32 / 2.0;
    let edge = half - reach;
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let (px, py) = ((x as f32 + 0.5 - half).abs(), (y as f32 + 0.5 - half).abs());
            let (qx, qy) = (px - edge + corner, py - edge + corner);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - corner;
            // A wide soft fall-off plus a tight contact shadow.
            let soft = (1.0 - (d / reach + 0.12).clamp(0.0, 1.0)).powi(3) * 0.62;
            let tight = (1.0 - (d / (reach * 0.22)).clamp(0.0, 1.0)).powi(2) * 0.30;
            let a = ((soft + tight) * strength).clamp(0.0, 1.0);
            out.extend_from_slice(&[0, 0, 0, (a * 255.0).round() as u8]);
        }
    }
    out
}

/// Where a piece of glass is, in physical pixels of its overlay. `ax`/`ay` say which point of it
/// stays put while it grows: `(0.5, 1.0)` is the middle of the bottom edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub rect: Rect,
    pub radius: f32,
}

/// On which side, left and right, the next piece goes on as if the two were one: no corners and no line there. At the side of the
/// screen that is above and below.
pub type Sides = [bool; 2];

/// What hangs on the edge of the screen is no glass, but of one colour with a line along it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Solid {
    /// As if it were a part of the frame of the screen.
    Black,
    /// All that is left of an island: a mark in the colours of the bar.
    Mark,
}
impl Solid {
    /// The colour, and that of the line for what is as low as a mark and for what is higher.
    pub fn colors(self, p: &Palette) -> (Color, Color, Color) {
        match self {
            // Nothing is black in a contrast theme that is not.
            Solid::Black if p.edge.is_some() => {
                let (fill, line) = p.mark();
                (fill, line, line)
            }
            Solid::Black => (Color::BLACK, Color::WHITE.alpha(0.40), Color::WHITE.alpha(0.22)),
            Solid::Mark => {
                let (fill, line) = p.mark();
                (fill, line, line)
            }
        }
    }
}

/// What takes the place of glass that has become small at the edge of the screen.
struct Mark {
    glass: Box<Glass>,
    /// 1 while there is only the glass, 0 while there is only the mark.
    fade: Fade,
    /// Where it hangs, seen from the glass.
    hangs: Cell<Hangs>,
}
/// What of a mark is different from the glass it stands for, which may lie a little off the edge.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Hangs {
    /// The edge of the screen, and which one that is. All that follows is along that edge and across it.
    edge: f32,
    way: Way,
    /// How far its middle is from that of the glass, and how much wider it is, once both have come to rest.
    aside: f32,
    wider: f32,
    /// How high it is then, and how much higher both are when they are as wide as each other.
    high: f32,
    over: f32,
}
impl Hangs {
    fn new(glass: Rect, mark: Rect, way: Way, k: f32) -> Hangs {
        let (glass, mark) = (way.turned(glass), way.turned(mark));
        let edge = if way.up() > 0.0 { mark.y } else { mark.bottom() };
        Hangs { edge, way, aside: mark.cx() - glass.cx(), wider: mark.w - glass.w, high: mark.h, over: FLAT * k }
    }
    /// The numbers of a mark that reaches from the edge to the other side of the glass: place, size and radius. Each is a sum of
    /// those of the glass, so on the same spring the two stay together, wherever they are and however fast they move.
    /// `speed`: that is how fast they change, not what they are.
    fn of(self, numbers: [f32; 5], anchor: (f32, f32), speed: bool) -> [f32; 5] {
        let (way, up) = (self.way, self.way.up());
        let ([px, py, w, h, r], (ax, ay)) = (way.numbers(numbers), way.turn(anchor));
        let (edge, one, high) = if speed { (0.0, 0.0, 0.0) } else { (self.edge, 1.0, self.high) };
        // Higher up than that it is too wide, but there nobody sees it.
        let part = one - (h - high) / self.over;
        let x = px + w * (0.5 - ax) + self.aside * part;
        let far = if up > 0.0 { py + h * (1.0 - ay) } else { py - h * ay };
        way.numbers([x, edge, w + self.wider * part, (far - edge) * up, r])
    }
}

/// How close glass has to be to the edge before its mark takes its place, and how close to the height of that, in units of the
/// interface. Any later, and it would be a line of its own beside the edge.
const NEAR: f32 = 5.0;
const FLAT: f32 = 12.0;
/// How much a side is shared, in formulas. Those are the sides along the edge, whichever it is.
const LEFT: &str = "Clamp(j.sl, 0, 1)";
const RIGHT: &str = "Clamp(j.sr, 0, 1)";
fn corner(way: Way) -> String {
    format!("(g.r + {})", notch::soft_expr(way))
}
fn stroke(v: &ShapeVisual) -> Result<CompositionSpriteShape> {
    v.Shapes()?.GetAt(0)?.cast()
}

pub struct Glass {
    pub(crate) gfx: Rc<Gfx>,
    pub root: ContainerVisual,
    /// All of it, but not its mark.
    pub(crate) whole: ContainerVisual,
    pub(crate) props: CompositionPropertySet,
    pub(crate) backdrop: SpriteVisual,
    pub(crate) tint: SpriteVisual,
    /// Hardly a trace of white, and only while the glass is drawn anew.
    veil: SpriteVisual,
    pub(crate) shadow: SpriteVisual,
    pub(crate) rim: ShapeVisual,
    /// Clipped to the shape; its origin is the overlay's origin.
    pub content: ContainerVisual,
    /// Not clipped; its origin is the overlay's origin too.
    pub above: ContainerVisual,
    anchor: Cell<(f32, f32)>,
    values: RefCell<[Animated; 5]>,
    visible: Cell<bool>,
    pressed: Cell<bool>,
    bare: Cell<bool>,
    lifted: Cell<(f32, f32)>,
    fade_until: Cell<Option<Instant>>,
    /// Its outline, and the line along it.
    outline: CompositionRoundedRectangleGeometry,
    pub(crate) line: CompositionRoundedRectangleGeometry,
    /// The edge of the screen that it hangs on, or its mark.
    way: Cell<Way>,
    /// It hangs there itself, and does not leave that edge: 1 or -1, as `Way::up` says. Else 0.
    joined: Cell<f32>,
    unit: Cell<f32>,
    solid: Cell<Option<Solid>>,
    /// What is known about its sides, if it can be small.
    seam: RefCell<Option<Seam>>,
    mark: RefCell<Option<Mark>>,
    trim: RefCell<Option<Trim>>,
    /// Blurs what other glass of the same window shows underneath.
    frost: RefCell<Option<SpriteVisual>>,
}

const NAMES: [&HSTRING; 5] = [h!("px"), h!("py"), h!("w"), h!("h"), h!("r")];

impl Glass {
    pub fn new(gfx: &Rc<Gfx>, overlay: (f32, f32)) -> Result<Glass> {
        let c = &gfx.compositor;
        let props = c.CreatePropertySet()?;
        for n in NAMES.iter().chain(&[h!("ax"), h!("ay"), h!("up")]) {
            props.InsertScalar(n, 0.0)?;
        }
        props.InsertScalar(h!("k"), 1.0)?;
        let expr = |e: &HSTRING| -> Result<ExpressionAnimation> {
            let x = c.CreateExpressionAnimationWithExpression(e)?;
            x.SetReferenceParameter(h!("g"), &props)?;
            Ok(x)
        };
        // Joined to the edge of the screen, the outline goes on beyond it, with the round corners out of sight.
        let pos2 = expr(h!("Vector2(g.px - g.w * g.ax, g.py - g.h * g.ay - Max(g.up, 0) * g.r)"))?;
        let outline = expr(h!("Vector2(g.w, g.h + Abs(g.up) * g.r)"))?;
        let pos3 = expr(&HSTRING::from("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?;
        let size = expr(h!("Vector2(g.w, g.h)"))?;
        let radius = expr(&HSTRING::from(format!("Vector2(Min(g.r, Min(g.w, g.h) / 2) + {}, Min(g.r, Min(g.w, g.h) / 2))", notch::soft_expr(Way::Top))))?;

        let geo = c.CreateRoundedRectangleGeometry()?;
        geo.StartAnimation(h!("Offset"), &pos2)?;
        geo.StartAnimation(h!("Size"), &outline)?;
        geo.StartAnimation(h!("CornerRadius"), &radius)?;

        let root = c.CreateContainerVisual()?;
        let shadow = c.CreateSpriteVisual()?;
        let body = c.CreateContainerVisual()?;
        body.SetSize(Vector2 { X: overlay.0, Y: overlay.1 })?;
        body.SetClip(&c.CreateGeometricClipWithGeometry(&geo)?)?;
        let (backdrop, tint, veil) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
        veil.SetBrush(&c.CreateColorBrushWithColor(windows::UI::Color { A: 1, R: 255, G: 255, B: 255 })?)?;
        veil.SetOpacity(0.0)?;
        for v in [&backdrop, &tint, &veil] {
            v.StartAnimation(h!("Offset"), &pos3)?;
            v.StartAnimation(h!("Size"), &size)?;
            body.Children()?.InsertAtTop(v)?;
        }
        let content = c.CreateContainerVisual()?;
        body.Children()?.InsertAtTop(&content)?;
        let above = c.CreateContainerVisual()?;

        let rim = c.CreateShapeVisual()?;
        rim.SetSize(Vector2 { X: overlay.0, Y: overlay.1 })?;
        let line = c.CreateRoundedRectangleGeometry()?;
        line.StartAnimation(h!("Offset"), &expr(h!("Vector2(g.px - g.w * g.ax + 0.5, g.py - g.h * g.ay + 0.5)"))?)?;
        line.StartAnimation(h!("Size"), &expr(h!("Vector2(Max(g.w - 1, 0), Max(g.h - 1, 0))"))?)?;
        line.StartAnimation(h!("CornerRadius"), &expr(h!("Vector2(Max(Min(g.r, Min(g.w, g.h) / 2) - 0.5, 0), Max(Min(g.r, Min(g.w, g.h) / 2) - 0.5, 0))"))?)?;
        let shape = c.CreateSpriteShapeWithGeometry(&line)?;
        shape.SetStrokeThickness(1.0)?;
        rim.Shapes()?.Append(&shape)?;

        let whole = c.CreateContainerVisual()?;
        root.Children()?.InsertAtTop(&whole)?;
        let kids = whole.Children()?;
        kids.InsertAtTop(&shadow)?;
        kids.InsertAtTop(&body)?;
        kids.InsertAtTop(&rim)?;
        kids.InsertAtTop(&above)?;
        root.SetIsVisible(false)?;
        Ok(Glass {
            gfx: gfx.clone(),
            root,
            whole,
            props,
            backdrop,
            tint,
            veil,
            shadow,
            rim,
            content,
            above,
            outline: geo,
            line,
            anchor: Cell::new((0.0, 0.0)),
            values: RefCell::new([Animated::new(0.0); 5]),
            visible: Cell::new(false),
            pressed: Cell::new(false),
            bare: Cell::new(false),
            lifted: Cell::new((0.0, 0.0)),
            fade_until: Cell::new(None),
            way: Cell::default(),
            joined: Cell::new(0.0),
            unit: Cell::new(1.0),
            solid: Cell::new(None),
            seam: RefCell::new(None),
            mark: RefCell::new(None),
            trim: RefCell::new(None),
            frost: RefCell::new(None),
        })
    }

    /// For glass that lies on other glass. The live backdrop only knows what is behind the window, so
    /// without this the text underneath would shine through. Call it before `style`.
    pub fn over(&self) -> Result<()> {
        let v = self.gfx.compositor.CreateSpriteVisual()?;
        v.StartAnimation(h!("Offset"), &self.expr(h!("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?)?;
        v.StartAnimation(h!("Size"), &self.expr(h!("Vector2(g.w, g.h)"))?)?;
        self.backdrop.Parent()?.Children()?.InsertAbove(&v, &self.backdrop)?;
        self.frost.replace(Some(v));
        Ok(())
    }
    /// A formula in which `g` is the shape.
    fn expr(&self, e: &HSTRING) -> Result<ExpressionAnimation> {
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(e)?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        Ok(x)
    }

    pub fn style(&self, s: &GlassStyle, p: &Palette) -> Result<()> {
        let c = &self.gfx.compositor;
        match &s.backdrop {
            Backdrop::Live => {
                if let Ok(behind) = c.CreateHostBackdropBrush() {
                    // Raw blur washes colours out; put some life back.
                    let src = CompositionEffectSourceParameter::Create(h!("behind"))?;
                    let fx = Effect::saturation(src.cast::<IGraphicsEffectSource>()?, if p.dark { 1.55 } else { 1.35 });
                    let brush = c.CreateEffectFactory(&fx)?.CreateBrush()?;
                    brush.SetSourceParameter(h!("behind"), &behind)?;
                    self.backdrop.SetBrush(&brush)?;
                } else {
                    self.backdrop.SetBrush(&c.CreateColorBrushWithColor(ui_color(p.solid))?)?;
                }
            }
            Backdrop::Wallpaper(b) => self.backdrop.SetBrush(b)?,
            Backdrop::Solid => self.backdrop.SetBrush(&c.CreateColorBrushWithColor(ui_color(p.solid))?)?,
        }
        if let Some(f) = &*self.frost.borrow() {
            let live = matches!(s.backdrop, Backdrop::Live);
            if live {
                let src = CompositionEffectSourceParameter::Create(h!("below"))?;
                let brush = c.CreateEffectFactory(&Effect::blur(src.cast::<IGraphicsEffectSource>()?, s.shadow_reach * 0.6))?.CreateBrush()?;
                brush.SetSourceParameter(h!("below"), &c.CreateBackdropBrush()?)?;
                f.SetBrush(&brush)?;
            }
            f.SetIsVisible(live)?;
        }
        // The wallpaper is drawn as if the sprite were the whole screen.
        let expr = |e: &HSTRING| self.expr(e);
        if let Backdrop::Wallpaper(_) = s.backdrop {
            self.backdrop.StopAnimation(h!("Offset"))?;
            self.backdrop.StopAnimation(h!("Size"))?;
            self.backdrop.SetOffset(Vector3::default())?;
            self.backdrop.SetSize(self.rim.Size()?)?;
        } else {
            self.backdrop.StartAnimation(h!("Offset"), &expr(h!("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?)?;
            self.backdrop.StartAnimation(h!("Size"), &expr(h!("Vector2(g.w, g.h)"))?)?;
        }
        let tint = c.CreateLinearGradientBrush()?;
        tint.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        tint.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
        tint.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(0.0, ui_color(p.tint.0))?)?;
        tint.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(1.0, ui_color(p.tint.1))?)?;
        self.tint.SetBrush(&tint)?;

        let rim = c.CreateLinearGradientBrush()?;
        rim.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        rim.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
        rim.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(0.0, ui_color(p.rim.0))?)?;
        rim.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(1.0, ui_color(p.rim.1))?)?;
        let line = self.rim.Shapes()?.GetAt(0)?.cast::<CompositionSpriteShape>()?;
        line.SetStrokeBrush(&rim)?;
        line.SetStrokeThickness(if p.edge.is_some() { 2.0 } else { 1.0 })?;

        match &s.shadow {
            Some(shadow) => self.shadow.SetBrush(shadow)?,
            None => self.shadow.SetBrush(None::<&CompositionBrush>)?,
        }
        let (r, (dx, dy)) = (s.shadow_reach, s.shadow_drop);
        self.shadow.StartAnimation(h!("Offset"), &expr(&HSTRING::from(format!("Vector3(g.px - g.w * g.ax - {}, g.py - g.h * g.ay - {}, 0)", r - dx, r - dy)))?)?;
        self.shadow.StartAnimation(h!("Size"), &expr(&HSTRING::from(format!("Vector2(g.w + {}, g.h + {})", r * 2.0, r * 2.0)))?)?;
        if let Some(m) = &*self.mark.borrow() {
            m.glass.style(s, p)?;
        }
        if let Some(seam) = &*self.seam.borrow() {
            seam.thick(self, if p.edge.is_some() { 2.0 } else { 1.0 })?;
        }
        match (&*self.seam.borrow(), self.solid.get()) {
            (Some(seam), Some(solid)) => {
                let hem = s.hem.filter(|_| solid == Solid::Black && p.edge.is_none() && !self.way().upright());
                self.harden(seam, solid.colors(p), hem)
            }
            (Some(seam), None) => self.sew(seam, s, p),
            _ => Ok(()),
        }
    }

    pub fn resize_overlay(&self, w: f32, h: f32) -> Result<()> {
        let s = Vector2 { X: w, Y: h };
        self.rim.SetSize(s)?;
        if let Some(t) = &*self.trim.borrow() {
            t.resize(s)?;
        }
        self.content.Parent()?.cast::<Visual>()?.SetSize(s)
    }

    /// Tie content of size `w`×`h` to the resting point: while the glass grows from its bottom
    /// edge the content stays on that edge and is only uncovered.
    pub fn pin(&self, v: &ContainerVisual, w: f32, h: f32) -> Result<()> {
        v.SetSize(Vector2 { X: w, Y: h })?;
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3(g.px - {w} * g.ax, g.py - {h} * g.ay, 0)")))?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        v.StartAnimation(h!("Offset"), &x)
    }

    fn numbers(&self, s: Shape) -> [f32; 5] {
        let (ax, ay) = self.anchor.get();
        [s.rect.x + s.rect.w * ax, s.rect.y + s.rect.h * ay, s.rect.w, s.rect.h, s.radius]
    }

    /// From now on it hangs on this edge of the screen, with soft ends there, and is no glass any more. `k`: pixels to a unit of
    /// the interface.
    pub fn join(&self, way: Way, k: f32, solid: Solid, s: &GlassStyle, p: &Palette) -> Result<()> {
        self.way.set(way);
        self.joined.set(way.up());
        self.solid.set(Some(solid));
        self.props.InsertScalar(h!("up"), way.up())?;
        self.measure(k)?;
        let mut seam = Seam::new(self)?;
        seam.cut(self)?;
        self.seam.replace(Some(seam));
        self.style(s, p)
    }
    /// It can become as small as a mark. That lies near the edge of the screen, or hangs on it: glass cannot do that, so then
    /// another shape takes its place. `way` and `k` as for `join`.
    pub fn shrink(&self, way: Way, k: f32, s: &GlassStyle, p: &Palette) -> Result<()> {
        self.way.set(way);
        self.measure(k)?;
        let seam = Seam::new(self)?;
        let size = self.rim.Size()?;
        let mark = Glass::new(&self.gfx, (size.X, size.Y))?;
        mark.style(s, p)?;
        let (ax, ay) = way.turn((0.5, if way.up() > 0.0 { 0.0 } else { 1.0 }));
        mark.set_anchor(ax, ay)?;
        mark.join(way, k, Solid::Mark, s, p)?;
        mark.show()?;
        let there = self.gfx.compositor.CreateContainerVisual()?;
        there.Children()?.InsertAtTop(&mark.root)?;
        self.root.Children()?.InsertAtBottom(&there)?;
        there.StartAnimation(h!("Opacity"), &seam.expr(self, &format!("Min((1 - j.whole) * {FULL}, 1)"))?)?;
        self.whole.StartAnimation(h!("Opacity"), &seam.expr(self, &format!("Min(j.whole * {FULL}, 1)"))?)?;
        self.seam.replace(Some(seam));
        self.mark.replace(Some(Mark { glass: Box::new(mark), fade: Fade::new(true), hangs: Cell::default() }));
        self.style(s, p)
    }
    fn measure(&self, k: f32) -> Result<()> {
        self.unit.set(k);
        self.props.InsertScalar(h!("k"), k)
    }
    /// What is beside something that can be small, with a spring like that of `move_to`, after which this is called.
    pub fn sides(&self, shared: Sides, spring: Option<Spring>) -> Result<()> {
        match &*self.seam.borrow() {
            Some(seam) => seam.go(self, shared, spring),
            None => Ok(()),
        }
    }
    /// Whether the mark is there instead of the glass, and where. `move_to` has sent the glass to the same place, or away from it.
    /// `time`: how long one takes to follow the other.
    pub fn mark(&self, at: Option<Shape>, shared: Sides, spring: Option<Spring>, time: Duration) -> Result<()> {
        let mut mark = self.mark.borrow_mut();
        let (Some(m), Some(seam)) = (&mut *mark, &*self.seam.borrow()) else { return Ok(()) };
        let now = Instant::now();
        if let Some(at) = at {
            m.hangs.set(Hangs::new(self.target().rect, at.rect, self.way(), self.unit.get()));
            if spring.is_some() && m.fade.value(now) >= 1.0 {
                // Nobody sees it yet, so it can set out from where the glass is, and as fast.
                self.lend(m, now)?;
                m.glass.sides([false; 2], None)?;
            }
            m.glass.move_to(at, spring)?;
            m.glass.sides(shared, spring)?;
        } else if spring.is_some() && !m.fade.target() {
            // It grows with the glass as long as there is something of it.
            m.glass.go_to(m.hangs.get().of(self.values.borrow().map(|v| v.target()), self.anchor.get(), false), spring)?;
            m.glass.sides(shared, spring)?;
        }
        if m.fade.target() == at.is_none() {
            return Ok(());
        }
        let (wait, time) = if spring.is_some() { (self.lands(now, m.hangs.get()), time) } else { (Duration::ZERO, Duration::ZERO) };
        seam.follow(m.fade.go(now, at.is_none(), wait, time))
    }
    /// Let the mark be where the glass is now, but hang on the edge.
    fn lend(&self, m: &Mark, now: Instant) -> Result<()> {
        let (hangs, anchor, mine) = (m.hangs.get(), self.anchor.get(), self.values.borrow());
        let (at, speed) = (hangs.of(mine.map(|v| v.at(now).0), anchor, false), hangs.of(mine.map(|v| v.at(now).1), anchor, true));
        for (i, a) in m.glass.values.borrow_mut().iter_mut().enumerate() {
            drive(&self.gfx.compositor, &m.glass.props, NAMES[i], a, at[i], None, now)?;
            a.catch(now, at[i], speed[i]);
        }
        Ok(())
    }
    /// How long until the glass is so low and so close to the edge that nobody sees its mark take over.
    fn lands(&self, now: Instant, hangs: Hangs) -> Duration {
        let v = self.values.borrow();
        let k = self.unit.get();
        // Its place across the edge, and how high it is there.
        let (place, high) = if hangs.way.upright() { (&v[0], &v[2]) } else { (&v[1], &v[3]) };
        // The side towards the edge moves with both.
        let ay = hangs.way.turn(self.anchor.get()).1;
        let part = if hangs.way.up() > 0.0 { ay } else { 1.0 - ay };
        let near = place.left(now, NEAR * k).max(if part > 0.0 { high.left(now, NEAR * k / part) } else { Duration::ZERO });
        near.max(high.left(now, FLAT * k))
    }
    /// What is solid has no shine, no shadow and nothing behind it.
    fn harden(&self, seam: &Seam, (fill, low, high): (Color, Color, Color), hem: Option<Hem>) -> Result<()> {
        self.backdrop.SetBrush(&self.gfx.compositor.CreateColorBrushWithColor(ui_color(fill))?)?;
        let way = self.way();
        let ((x, y), (w, h)) = (way.from(), way.size());
        self.backdrop.StartAnimation(h!("Offset"), &seam.expr(self, &way.place(&format!("{x} - j.wide"), y))?)?;
        self.backdrop.StartAnimation(h!("Size"), &seam.expr(self, &way.pair(&format!("{w} + 2 * j.wide"), h))?)?;
        self.tint.SetIsVisible(false)?;
        self.veil.SetIsVisible(false)?;
        self.shadow.SetIsVisible(false)?;
        let brush = self.gfx.compositor.CreateColorBrush()?;
        brush.StartAnimation(h!("Color"), &self.ink(seam, high, hem.map_or(low, |h| h.mark))?)?;
        for v in seam.rims.iter().chain([&self.rim]) {
            stroke(v)?.SetStrokeBrush(&brush)?;
        }
        self.trace(seam)?;
        if let Some(old) = self.trim.take() {
            old.remove(self)?;
        }
        seam.hem(self, hem.is_some())?;
        if let Some(hem) = hem {
            self.trim.replace(Some(Trim::new(self, seam, &hem, high, &brush.cast()?)?));
        }
        seam.close(self, 0.0, false, hem.is_some())
    }
    /// The colour of the line along it, which is another one for a mark.
    fn ink(&self, seam: &Seam, usual: Color, mark: Color) -> Result<ExpressionAnimation> {
        let x = seam.expr(self, "ColorLerp(usual, mark, j.low)")?;
        x.SetColorParameter(h!("usual"), ui_color(usual))?;
        x.SetColorParameter(h!("mark"), ui_color(mark))?;
        Ok(x)
    }
    /// Lead the line along the outline. On a side that is shared both go on, and are cut off there.
    fn trace(&self, seam: &Seam) -> Result<()> {
        let (expr, way) = (|e: String| seam.expr(self, &e), self.way());
        let (((x, y), (w, h)), corner) = ((way.from(), way.size()), corner(way));
        let grown = format!("({corner} * ({LEFT} + {RIGHT}))");
        for v in seam.rims.iter().chain([&self.rim]) {
            stroke(v)?.StartAnimation(h!("StrokeThickness"), &expr("j.line".into())?)?;
        }
        self.line.StartAnimation(h!("Offset"), &expr(way.pair(&format!("{x} - {corner} * {LEFT} + j.line / 2"), &format!("{y} - Max(g.up, 0) * g.r + j.line / 2")))?)?;
        self.line.StartAnimation(h!("Size"), &expr(way.pair(&format!("Max({w} + {grown} - j.line, 0)"), &format!("Max({h} + Abs(g.up) * g.r - j.line, 0)")))?)
    }
    /// Everything of glass that has to know the sides, and how small it is.
    fn sew(&self, seam: &Seam, s: &GlassStyle, p: &Palette) -> Result<()> {
        let (expr, way) = (|e: String| seam.expr(self, &e), self.way());
        let (((x, y), (w, h)), corner) = ((way.from(), way.size()), corner(way));
        self.outline.StartAnimation(h!("Offset"), &expr(way.pair(&format!("{x} - {corner} * {LEFT}"), y))?)?;
        self.outline.StartAnimation(h!("Size"), &expr(way.pair(&format!("{w} + {corner} * ({LEFT} + {RIGHT})"), h))?)?;
        // As a mark it is solid, and has a line that can be seen.
        let (fill, line) = p.mark();
        seam.fill.SetBrush(&self.gfx.compositor.CreateColorBrushWithColor(ui_color(fill))?)?;
        let stops = stroke(&self.rim)?.StrokeBrush()?.cast::<CompositionLinearGradientBrush>()?.ColorStops()?;
        for (i, col) in [p.rim.0, p.rim.1].into_iter().enumerate() {
            stops.GetAt(i as u32)?.StartAnimation(h!("Color"), &self.ink(seam, col, line)?)?;
        }
        self.trace(seam)?;
        // The shadow is that of all of it.
        let (o, (along, across)) = (s.shadow_reach, way.turn(s.shadow_drop));
        self.shadow.StartAnimation(h!("Offset"), &expr(way.place(&format!("{x} - {} - {o} * {LEFT}", o - along), &format!("{y} - {o} + {across}")))?)?;
        self.shadow.StartAnimation(h!("Size"), &expr(way.pair(&format!("{w} + {o} * (2 + {LEFT} + {RIGHT})"), &format!("{h} + {o} * 2")))?)?;
        // A mark lies on the ground, and what still belongs together throws none on each other.
        self.shadow.StartAnimation(h!("Opacity"), &expr(format!("(1 - j.low) * (1 - Max({LEFT}, {RIGHT}))"))?)?;
        seam.close(self, o, matches!(s.backdrop, Backdrop::Wallpaper(_)), false)
    }
    /// The edge that it or its mark hangs on.
    pub(crate) fn way(&self) -> Way {
        self.way.get()
    }
    /// Whether it does so itself, as in `joined`.
    pub(crate) fn up(&self) -> f32 {
        self.joined.get()
    }
    /// Change the resting point without moving anything.
    pub fn set_anchor(&self, ax: f32, ay: f32) -> Result<()> {
        if self.anchor.get() == (ax, ay) {
            return Ok(());
        }
        let now = Instant::now();
        let shape = self.shape(now);
        self.anchor.set((ax, ay));
        self.props.InsertScalar(h!("ax"), ax)?;
        self.props.InsertScalar(h!("ay"), ay)?;
        self.move_to(shape, None)
    }

    /// Head for a shape. `None` jumps there.
    pub fn move_to(&self, s: Shape, spring: Option<Spring>) -> Result<()> {
        self.go_to(self.numbers(s), spring)
    }
    fn go_to(&self, target: [f32; 5], spring: Option<Spring>) -> Result<()> {
        let now = Instant::now();
        let mut vals = self.values.borrow_mut();
        for (i, a) in vals.iter_mut().enumerate() {
            if a.target() == target[i] && (spring.is_some() || a.settled(now)) {
                continue;
            }
            drive(&self.gfx.compositor, &self.props, NAMES[i], a, target[i], spring, now)?;
        }
        Ok(())
    }
    /// Put what has arrived where it belongs once more. A spring that runs while the screen is off can get
    /// stuck on its way, and nothing tells.
    pub fn settle(&self) -> Result<()> {
        let now = Instant::now();
        for (a, name) in self.values.borrow_mut().iter_mut().zip(NAMES) {
            if a.settled(now) {
                let to = a.target();
                drive(&self.gfx.compositor, &self.props, name, a, to, None, now)?;
            }
        }
        if let Some(seam) = &*self.seam.borrow() {
            seam.settle(self, now)?;
            if let Some(m) = &*self.mark.borrow() {
                m.glass.settle()?;
                if m.fade.settled(now) {
                    seam.follow(&[(0.0, m.fade.value(now))])?;
                }
            }
        }
        Ok(())
    }
    /// Where it is on screen right now.
    pub fn shape(&self, now: Instant) -> Shape {
        let v = self.values.borrow();
        let [px, py, w, h, r] = [0, 1, 2, 3, 4].map(|i| v[i].value(now));
        let (ax, ay) = self.anchor.get();
        Shape { rect: rect(px - w * ax, py - h * ay, w, h), radius: r }
    }
    pub fn target(&self) -> Shape {
        let v = self.values.borrow();
        let [px, py, w, h, r] = [0, 1, 2, 3, 4].map(|i| v[i].target());
        let (ax, ay) = self.anchor.get();
        Shape { rect: rect(px - w * ax, py - h * ay, w, h), radius: r }
    }
    /// How long until nothing of it is more than a pixel from where it belongs.
    pub fn left(&self, now: Instant) -> Duration {
        self.within(now, 1.0)
    }
    fn within(&self, now: Instant, eps: f32) -> Duration {
        self.values.borrow().iter().map(|v| v.left(now, eps)).max().unwrap_or_default()
    }
    pub fn settled(&self, now: Instant) -> bool {
        self.values.borrow().iter().all(|v| v.settled(now))
    }
    pub fn visible(&self) -> bool {
        self.visible.get()
    }
    pub fn show(&self) -> Result<()> {
        self.visible.set(true);
        self.fade_until.set(None);
        self.root.SetIsVisible(true)?;
        fade(&self.root, None, 1.0, Duration::ZERO, Duration::ZERO)?;
        scale(&self.root, None, 1.0, None, Duration::ZERO)
    }
    pub fn hide(&self) -> Result<()> {
        self.visible.set(false);
        self.fade_until.set(None);
        self.root.SetIsVisible(false)
    }
    /// Have all of it drawn again for a moment. Windows keeps the blur it has until something in front of
    /// it changes, even one that was made while other glass was open.
    pub fn freshen(&self) -> Result<()> {
        fade(&self.veil, Some(1.0), 0.0, Duration::from_millis(1500), Duration::ZERO)
    }
    /// Only what is in it can be seen, because it lies on glass that is there for several.
    pub fn bare(&self, on: bool, time: Duration) -> Result<()> {
        if self.bare.replace(on) == on {
            return Ok(());
        }
        let parts: [Visual; 3] = [self.backdrop.cast()?, self.tint.cast()?, self.rim.cast()?];
        if self.seam.borrow().is_some() {
            // There a formula says how much is to be seen of the shadow, and has to go on doing so.
            self.shadow.SetIsVisible(!on)?;
        } else {
            fade(&self.shadow, None, if on { 0.0 } else { 1.0 }, time, Duration::ZERO)?;
        }
        parts.iter().try_for_each(|v| fade(v, None, if on { 0.0 } else { 1.0 }, time, Duration::ZERO))
    }
    /// It ends where windows begin, so it throws no shadow on them.
    pub fn flat(&self) -> Result<()> {
        self.shadow.SetIsVisible(false)
    }
    /// Give way a little under the finger.
    pub fn press(&self, down: bool, on: Option<Spring>) -> Result<()> {
        if self.pressed.replace(down) == down {
            return Ok(());
        }
        let (r, way) = (self.target().rect, self.way());
        let off = way.turn((0.0, self.joined.get() * way.turn((r.w, r.h)).1 / 2.0));
        self.root.SetCenterPoint(Vector3 { X: r.cx() - off.0, Y: r.cy() - off.1, Z: 0.0 })?;
        scale(&self.root, None, if down { 0.955 } else { 1.0 }, on, Duration::ZERO)
    }
    /// Rise towards the pointer by so many pixels; none to lie down again. What hangs on the edge would come off it.
    pub fn lift(&self, by: (f32, f32), on: Option<Spring>) -> Result<()> {
        let by = if self.joined.get() == 0.0 { by } else { (0.0, 0.0) };
        let was = self.lifted.replace(by);
        if was.0 != by.0 {
            go(&self.root, h!("Offset.X"), None, by.0, on, Duration::ZERO)?;
        }
        if was.1 != by.1 {
            go(&self.root, h!("Offset.Y"), None, by.1, on, Duration::ZERO)?;
        }
        Ok(())
    }
    /// It has just been put `by` pixels further on its own, at once: show that as a movement, from where it was.
    pub fn leap(&self, by: (f32, f32), on: Option<Spring>) -> Result<()> {
        self.lifted.set((0.0, 0.0));
        [(h!("Offset.X"), by.0), (h!("Offset.Y"), by.1)].into_iter().filter(|p| p.1 != 0.0).try_for_each(|(n, by)| go(&self.root, n, Some(-by), 0.0, on, Duration::ZERO))
    }
    /// The point that stays while the glass grows, for expressions about it.
    pub(crate) fn rest(&self, v: &Visual) -> Result<()> {
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(h!("Vector3(g.px, g.py, 0)"))?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        v.StartAnimation(h!("CenterPoint"), &x)
    }
    pub fn anchor(&self) -> (f32, f32) {
        self.anchor.get()
    }
    /// Fade and scale in from the point nearest its owner.
    pub fn pop_in(&self, from: (f32, f32), time: Duration) -> Result<()> {
        self.show()?;
        if time.is_zero() {
            return Ok(());
        }
        self.root.SetCenterPoint(Vector3 { X: from.0, Y: from.1, Z: 0.0 })?;
        fade(&self.root, Some(0.0), 1.0, time, Duration::ZERO)?;
        zoom(&self.root, Some(0.93), 1.0, time)
    }
    pub fn pop_out(&self, time: Duration) -> Result<()> {
        if time.is_zero() || !self.visible() {
            return self.hide();
        }
        self.fade_out(time)?;
        zoom(&self.root, None, 0.96, time)
    }
    /// Appear in place. On its way out it turns around where it is.
    pub fn fade_in(&self, time: Duration) -> Result<()> {
        let from = (!self.leaving()).then_some(0.0);
        self.visible.set(true);
        self.fade_until.set(None);
        self.root.SetIsVisible(true)?;
        fade(&self.root, from, 1.0, time, Duration::ZERO)
    }
    pub fn fade_out(&self, time: Duration) -> Result<()> {
        self.visible.set(false);
        self.fade_until.set(Some(Instant::now() + time));
        fade(&self.root, None, 0.0, time, Duration::ZERO)
    }
    /// On its way out, but still to be seen.
    pub fn leaving(&self) -> bool {
        self.fade_until.get().is_some()
    }
    /// Finish a `pop_out`. Returns when to call again.
    pub fn tick(&self, now: Instant) -> Result<Option<Instant>> {
        match self.fade_until.get() {
            Some(t) if now >= t => self.hide().map(|_| None),
            other => Ok(other),
        }
    }
}

/// Run one number on a spring in the compositor, starting from where it is and how fast it moves.
pub fn drive(c: &Compositor, props: &CompositionPropertySet, name: &HSTRING, a: &mut Animated, target: f32, spring: Option<Spring>, now: Instant) -> Result<()> {
    let from = a.value(now);
    let v = a.go(now, target, spring);
    match spring {
        Some(s) if !a.settled(now) => {
            let x = c.CreateSpringScalarAnimation()?;
            x.SetDampingRatio(s.zeta)?;
            x.SetPeriod(span(s.period()))?;
            x.SetInitialValue(&single(from)?)?;
            x.SetInitialVelocity(v)?;
            x.SetFinalValue(&single(target)?)?;
            props.StartAnimation(name, &x)
        }
        _ => {
            props.InsertScalar(name, target)?;
            put(props, name, target)
        }
    }
}

pub fn fade(v: &impl Interface, from: Option<f32>, to: f32, time: Duration, delay: Duration) -> Result<()> {
    fade_by(ease, v, from, to, time, delay)
}
/// Stays in sight for most of the time, for what should be seen leaving.
pub fn fade_late(v: &impl Interface, to: f32, time: Duration, delay: Duration) -> Result<()> {
    fade_by(|c| c.CreateCubicBezierEasingFunction(Vector2 { X: 0.4, Y: 0.0 }, Vector2 { X: 0.85, Y: 1.0 }), v, None, to, time, delay)
}
fn fade_by(ease: impl Fn(&Compositor) -> Result<CubicBezierEasingFunction>, v: &impl Interface, from: Option<f32>, to: f32, time: Duration, delay: Duration) -> Result<()> {
    let v: Visual = v.cast()?;
    if time.is_zero() {
        v.SetOpacity(to)?;
        return put(&v, h!("Opacity"), to);
    }
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    if let Some(f) = from {
        a.InsertKeyFrame(0.0, f)?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, to, &ease(&c)?)?;
    a.SetDuration(span(time))?;
    if !delay.is_zero() {
        a.SetDelayTime(span(delay))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    v.StartAnimation(h!("Opacity"), &a)
}

/// Both sides of a visual's size, each animated on its own: other movements touch only one of them.
const SIDES: [&HSTRING; 2] = [h!("Scale.X"), h!("Scale.Y")];

pub fn zoom(v: &impl Interface, from: Option<f32>, to: f32, time: Duration) -> Result<()> {
    let v: Visual = v.cast()?;
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    if let Some(f) = from {
        a.InsertKeyFrame(0.0, f)?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, to, &ease(&c)?)?;
    a.SetDuration(span(time.max(Duration::from_millis(1))))?;
    SIDES.iter().try_for_each(|n| v.StartAnimation(n, &a))
}

/// Set one number of something that may be moving, at once. An animation surely takes the place of
/// the one before. A value set after stopping that one can get lost, because the compositor skips
/// what it believes to be there already and does not know where the animation has got to.
pub fn put(o: &impl Interface, name: &HSTRING, v: f32) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    let a = o.Compositor()?.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrame(0.0, v)?;
    a.InsertKeyFrame(1.0, v)?;
    a.SetDuration(span(Duration::from_millis(1)))?;
    o.StartAnimation(name, &a)
}

/// Send one number of something to a value: on a spring that starts from where it is, as fast as it
/// moves, or from `from`; without a spring at once. It sets out `after` a while.
pub fn go(o: &impl Interface, name: &HSTRING, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
    go_at(o, name, from, to, on, after, None)
}
/// The same with a speed of its own to set out with.
pub fn go_at(o: &impl Interface, name: &HSTRING, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration, speed: Option<f32>) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    let c = o.Compositor()?;
    // A spring without a way to go would not even start, and leave everything as it is.
    let Some(s) = on.filter(|_| from != Some(to)) else {
        return put(&o, name, to);
    };
    let a = c.CreateSpringScalarAnimation()?;
    a.SetDampingRatio(s.zeta)?;
    a.SetPeriod(span(s.period()))?;
    a.SetFinalValue(&single(to)?)?;
    if let Some(f) = from {
        a.SetInitialValue(&single(f)?)?;
    }
    if let Some(v) = speed {
        a.SetInitialVelocity(v)?;
    }
    if !after.is_zero() {
        a.SetDelayTime(span(after))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    o.StartAnimation(name, &a)
}
pub fn scale(v: &impl Interface, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
    SIDES.iter().try_for_each(|n| go(v, n, from, to, on, after))
}

/// Quick start, long soft landing.
pub fn ease(c: &Compositor) -> Result<CubicBezierEasingFunction> {
    c.CreateCubicBezierEasingFunction(Vector2 { X: 0.16, Y: 1.0 }, Vector2 { X: 0.3, Y: 1.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The numbers glass of that shape has, as `Glass::numbers` gives them.
    fn numbers(r: Rect, radius: f32, (ax, ay): (f32, f32)) -> [f32; 5] {
        [r.x + r.w * ax, r.y + r.h * ay, r.w, r.h, radius]
    }
    #[test]
    fn a_mark_hangs_on_the_edge_all_the_way_and_ends_in_its_place() {
        // The upper edge, the lower one, and one that lies between others on the same mark.
        let down = (rect(100.0, 0.0, 74.0, 4.0), rect(109.0, 0.0, 57.0, 4.0), Way::Top, 0.0);
        let up = (rect(100.0, 696.0, 74.0, 4.0), rect(109.0, 696.0, 57.0, 4.0), Way::Bottom, 700.0);
        let shared = (rect(100.0, 696.0, 25.0, 4.0), rect(109.0, 696.0, 19.0, 4.0), Way::Bottom, 700.0);
        for (glass, mark, way, edge) in [down, up, shared] {
            let side = way.up();
            let anchor = (0.5, if side > 0.0 { 0.0 } else { 1.0 });
            let h = Hangs::new(glass, mark, way, 1.0);
            let [x, y, w, high, _] = h.of(numbers(glass, 2.0, anchor), anchor, false);
            assert_eq!((x, y, w, high), (mark.cx(), edge, mark.w, mark.h), "at rest it is the mark");
            // As far off the edge as an island is, and as large.
            let island = rect(60.0, if side > 0.0 { 11.0 } else { 649.0 }, 160.0, 40.0);
            let [_, y, _, high, radius] = h.of(numbers(island, 20.0, anchor), anchor, false);
            assert_eq!((y, high, radius), (edge, 51.0, 20.0), "from the edge to its other side");
            // Where it takes over, so much higher than it will be, it is as wide as the glass.
            let low = rect(80.0, if side > 0.0 { 5.0 } else { 679.0 }, 100.0, mark.h + FLAT);
            let [x, _, w, _, _] = h.of(numbers(low, 6.0, anchor), anchor, false);
            assert!((x - low.cx()).abs() < 0.01 && (w - low.w).abs() < 0.01);
        }
    }
    #[test]
    fn at_the_side_a_mark_moves_as_at_the_top() {
        let (glass, mark) = (rect(100.0, 0.0, 74.0, 4.0), rect(109.0, 0.0, 57.0, 4.0));
        let (at, speed) = ([140.0, 9.0, 120.0, 30.0, 15.0], [-30.0, -90.0, -400.0, -300.0, -120.0]);
        for (lying, upright, ay) in [(Way::Top, Way::Left, 0.0), (Way::Bottom, Way::Right, 1.0)] {
            let (a, b) = (Hangs::new(glass, mark, lying, 1.0), Hangs::new(upright.turned(glass), upright.turned(mark), upright, 1.0));
            for (n, s) in [(at, false), (speed, true)] {
                assert_eq!(upright.numbers(a.of(n, (0.5, ay), s)), b.of(upright.numbers(n), (ay, 0.5), s), "{upright:?}");
            }
        }
    }
    #[test]
    fn the_speed_of_a_mark_is_that_of_its_numbers() {
        let h = Hangs::new(rect(100.0, 0.0, 74.0, 4.0), rect(109.0, 0.0, 57.0, 4.0), Way::Top, 1.25);
        let (at, speed, anchor) = ([140.0, 9.0, 120.0, 30.0, 15.0], [-30.0, -90.0, -400.0, -300.0, -120.0], (0.5, 0.0));
        let later: [f32; 5] = std::array::from_fn(|i| at[i] + speed[i] * 0.01);
        let (a, b, v) = (h.of(at, anchor, false), h.of(later, anchor, false), h.of(speed, anchor, true));
        for i in 0..5 {
            assert!((a[i] + v[i] * 0.01 - b[i]).abs() < 0.001, "{i}");
        }
    }
}
