//! One screen: its two windows, the islands and whatever is open above them.
use crate::clips::Flight;
use crate::layout::{self, Joint};
use crate::state::*;
use crate::surface::{px, Cx, Place, Surface};
use crate::ui::{Ctx, Spot};
use crate::views;
use crate::win;
use smooth_compose::glass::fade;
use smooth_compose::painter::Shared;
use smooth_compose::parts::{Frame, Lens};
use smooth_compose::play::{Away, Carrier, Held, Touch};
use smooth_compose::{Backdrop, Bitmap, Gfx, Glass, GlassStyle, Layer, Shape, Thumbs};
use smooth_core::color::Color;
use smooth_core::config::{Backing, Bar, Corner, Edge, Island, StartAt, SwitcherAt, TrayDrop};
use smooth_core::layout::{Placed, Seat};
use smooth_core::stand::{self, Follows, Rest, Run, Stand};
use smooth_core::{rect, Rect};
use smooth_motion::{Motion, Spring};
use smooth_platform::taskbar::{strip_rect, Strip};
use smooth_platform::util::Monitor;
use smooth_platform::wins::Landing;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::RECT;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// The three buttons of a window together, in pixels at 100 % scaling.
const BUTTONS: f32 = 138.0;
/// How high they are at most.
const BUTTONS_HIGH: f32 = 48.0;

/// Pixels of an edge those buttons take on a screen. They follow its scaling, not the size chosen for the bar.
fn buttons(edge: Edge, scale: f32, whole: i32) -> i32 {
    ((if edge.upright() { BUTTONS_HIGH } else { BUTTONS } * scale).round() as i32).min(whole)
}

/// Something open on a screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub what: What,
    pub monitor: isize,
    /// What it belongs to: an island, a button, the point of a click.
    pub from: Rect,
    /// For a tip or a menu: the island that it is about, if that stands by itself.
    pub owner: Option<Island>,
}

/// A window taken from the bar by its picture, on its way to another place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cargo {
    pub win: isize,
    /// The pointer, on the desktop, and where on the picture it holds it, in units of the interface.
    pub at: (i32, i32),
    pub grip: (f32, f32),
    /// The part of the desktop where letting go puts it back.
    pub home: Rect,
    /// Where it goes when it is let go now, if anywhere.
    pub to: Option<Landing>,
}

/// Which island a panel grows out of, if it does.
pub fn grows_from(st: &State, w: &What) -> Option<Island> {
    // The music moves no island of the bar, so where it lies it has no reason to float.
    panel_owner(w).filter(|_| !floats(st, w))
}
/// Whether a panel that could grow out of an island opens beside the bar instead. Start can do so on its own.
pub fn floats(st: &State, w: &What) -> bool {
    let bar = &st.cfg.bar;
    // One that lies by itself can grow, even next to an upright bar. One that is upright has no room for that, as in the column.
    let upright = |i: Island| bar.is_apart(i) && bar.edge_of(i).upright();
    let beside = |i: Island| if bar.is_apart(i) { bar.floating_panels } else { bar.panels_float() };
    panel_owner(w).is_some_and(|i| upright(i) || i != Island::Music && (beside(i) || *w == What::Start && st.cfg.search.start_at != StartAt::Pill))
}

/// The island that normally expands, even when the panel is set to float.
pub fn panel_owner(w: &What) -> Option<Island> {
    match w {
        What::Home | What::Player | What::Start | What::Code | What::Clips | What::Shot | What::Drop | What::Update => Some(Island::Pill),
        What::Quick(_) => Some(Island::Status),
        What::Music => Some(Island::Music),
        _ => layout::widget_owner(w),
    }
}
/// The island a panel belongs to, wherever it opens.
pub fn belongs_to(st: &State, w: &What) -> Option<Island> {
    match w {
        What::Widget(i) => Some(*i),
        What::Weather | What::Calendar => Some(Island::Status),
        What::Windows(_) => Some(Island::Apps),
        // A pill that is upright by itself still has it, only beside it.
        What::Start if floats(st, w) && !(st.cfg.search.start_at == StartAt::Pill && st.cfg.bar.beside(Island::Pill)) => Some(Island::Apps),
        w => panel_owner(w),
    }
}
/// The island of a screen that stands by itself and has this open, beside it or out of it.
pub fn loner(st: &State, monitor: isize, p: &Panel) -> Option<Island> {
    let i = match &p.what {
        What::Tip(_) | What::Menu(_) => p.owner,
        w if in_the_middle(w) || centred(st, w) => None,
        w => belongs_to(st, w),
    }?;
    st.apart_on(monitor).any(|a| a == i).then_some(i)
}
/// Has the island of a panel just been taken away? `was`: the bar before.
pub fn orphaned(st: &State, was: &Bar, w: &What) -> bool {
    belongs_to(st, w).is_some_and(|i| was.has(i) && !st.cfg.bar.has(i))
}
/// The places of the islands while that is open. The pill of an upright bar says less where it would lie down on it.
pub fn arrange(st: &State, sh: &Shared, ctx: &mut Ctx, open: Option<&Panel>, grown: Option<(Island, (f32, f32))>, stands: &layout::Stands) -> layout::Row {
    if st.no_place.get() == Some(ctx.monitor) {
        st.no_place.set(None);
    }
    let row = layout::standing(st, sh, ctx, grown, stands);
    let alone = || st.apart_on(ctx.monitor).any(|i| i == Island::Pill).then(|| layout::whole(st, sh, *ctx, Island::Pill));
    let pill = st.pill_lies(ctx.monitor).then(|| row.places.iter().find(|p| p.0 == Island::Pill).map(|p| p.1).or_else(alone)).flatten();
    let Some((p, b)) = open.zip(pill) else { return row };
    // Its own panels open beside it as it is without that.
    st.no_place.set(Some(ctx.monitor));
    let a = place_of(st, sh, *ctx, &Panel { from: layout::anchored(&p.what, p.from, &row.places), ..p.clone() });
    if a.x >= b.right() || b.x >= a.right() || a.y >= b.bottom() || b.y >= a.bottom() {
        st.no_place.set(None);
        return row;
    }
    layout::standing(st, sh, ctx, grown, stands)
}

/// Can the island grow for a notification, or does that lie beside it? Nobody asked for it, so no other island is to move.
pub fn arriving(st: &State, sh: &Shared, ctx: Ctx, stands: &layout::Stands) -> Arrives {
    let own = Island::Notifications;
    if floats(st, &What::Arrival) {
        return Arrives::Beside;
    }
    if st.cfg.bar.is_apart(own) {
        return Arrives::Grown;
    }
    let others = |grown| {
        let mut row = layout::standing(st, sh, &mut ctx.clone(), grown, stands).places;
        let had = row.iter().any(|p| p.0 == own);
        row.retain(|p| p.0 != own);
        (had, row)
    };
    let (there, now) = others(None);
    if there && others(Some((own, views::size(st, sh, ctx, &What::Arrival)))) == (true, now) {
        Arrives::Grown
    } else {
        Arrives::Beside
    }
}

/// Where something goes that is open.
pub fn place_of(st: &State, sh: &Shared, ctx: Ctx, p: &Panel) -> Rect {
    let s = views::size(st, sh, ctx, &p.what);
    let own = loner(st, ctx.monitor, p);
    let whole = |i: Island| layout::whole(st, sh, ctx, i);
    match &p.what {
        What::Settings(_) => layout::aside(ctx, s, st.settings_at).0,
        What::Switcher if st.cfg.switcher.place == SwitcherAt::Bar => {
            let (edge, screen) = (st.cfg.bar.edge, (ctx.w, ctx.h));
            let middle = Seat { at: edge.turn(screen).0 / 2.0, ..Default::default() };
            layout::above(st, ctx, None, edge.place(screen, middle), s, 10.0)
        }
        What::Edit => views::edit::place(st, sh, ctx),
        // A menu that is opened for one of them there stands beside it.
        What::Menu(Menu::Choices(i)) => views::edit::beside(st, ctx, *i, s),
        w if in_the_middle(w) => layout::middle(ctx, s),
        w if centred(st, w) => views::start::middle(st, ctx, s),
        What::StartFolder(_) => p.from.center(s.0, s.1),
        What::Note => p.from,
        What::Menu(_) => layout::at(st, ctx, own.map(|i| (i, whole(i))), p.from.x, p.from.y, s),
        What::Tip(_) => layout::above(st, ctx, own, p.from, s, 9.0),
        w if floats(st, w) => own.map_or_else(
            || layout::popover(st, ctx, p.from, s),
            |i| {
                let place = |s| layout::popover_apart(st, ctx, i, whole(i), p.from, s);
                let r = place(s);
                // The words are added below, so that the keys stay under the pointer when they come.
                let top = if *w == What::Music { place(views::music::alone(st, ctx)).y.min(ctx.h - layout::MARGIN - r.h) } else { r.y };
                rect(r.x, top, r.w, r.h)
            },
        ),
        _ => layout::above(st, ctx, own, p.from, s, 10.0),
    }
}

/// Start can open in the middle of the screen too.
fn centred(st: &State, w: &What) -> bool {
    *w == What::Start && st.cfg.search.start_at == StartAt::Middle
}
pub fn in_the_middle(w: &What) -> bool {
    matches!(w, What::Settings(_) | What::Welcome(_) | What::Switcher | What::Edit)
}

/// Room around the bar for its shadow, for magnified apps and for the light where the pointer calls it.
const REACH: f32 = 40.0;

/// Tie what is drawn to the edge of the window that stays where it is when the window gets larger or smaller.
fn pin(desk: &ContainerVisual, edge: Edge, m: &Monitor) -> Result<()> {
    let (x, y) = match edge {
        Edge::Bottom => (0.0, 1.0),
        Edge::Right => (1.0, 0.0),
        Edge::Top | Edge::Left => (0.0, 0.0),
    };
    desk.SetRelativeOffsetAdjustment(Vector3 { X: x, Y: y, Z: 0.0 })?;
    desk.SetOffset(Vector3 { X: -x * m.w as f32, Y: -y * m.h as f32, Z: 0.0 })
}

/// How much of the bar a screen shows: of the islands that come and go with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Here,
    /// Only the pill, because it has something to say.
    Pill,
    /// Nothing of it, but there is a panel in the middle of the screen.
    Panel,
    /// Nothing at all, and the window is gone too.
    Gone,
}

/// What decides about that.
#[derive(Clone, Copy, Debug, Default)]
pub struct Scene {
    /// The bar is not wanted right now.
    pub away: bool,
    /// The pointer called it back.
    pub revealed: bool,
    /// Something belonging to the bar is open.
    pub used: bool,
    pub middle: bool,
    pub news: bool,
}
impl Side {
    pub fn of(s: Scene) -> Side {
        match s {
            _ if !s.away || s.revealed || s.used => Side::Here,
            _ if s.news => Side::Pill,
            _ if s.middle => Side::Panel,
            _ => Side::Gone,
        }
    }
    pub fn shows(self, i: Island) -> bool {
        match self {
            Side::Here => true,
            Side::Pill => i == Island::Pill,
            Side::Panel | Side::Gone => false,
        }
    }
}

/// What is known about an island on a screen, besides what was chosen for it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Known {
    /// A window reaches the place where it would lie.
    pub covered: bool,
    /// The pointer called it, or one it shares its curve with.
    pub pointed: bool,
    /// Something of it is open.
    pub open: bool,
    pub news: bool,
    /// It is out now, and the pointer is on the row or has only just left it.
    pub out: bool,
    pub near: bool,
    /// Something is full screen here, or a game is on.
    pub full: bool,
}
/// How an island stands. One of the row for which nothing is chosen comes and goes with the bar. Only the notifications come out
/// all the same, when there is a new one.
pub fn stand(bar: &Bar, i: Island, side: Side, k: Known) -> Stand {
    let rest = bar.rest_of(i);
    let music = i == Island::Music;
    if rest.is_none() && !music {
        return if side.shows(i) || i == Island::Notifications && k.news { Stand::Out } else { Stand::Away };
    }
    let follows = if music { Follows::Itself } else { Follows::Bar(bar.hide) };
    // Away from any edge there is nothing it could be a detail of.
    let edge = bar.hangs(i).is_some();
    // Its player closes when something becomes full screen, so there it is never needed.
    let needed = !(music && k.full);
    let (open, news) = (k.open && needed, k.news && needed);
    Stand::of(stand::Scene { rest, follows, edge, covered: k.covered, pointed: k.pointed, open, news, out: k.out, near: k.near, full: k.full, floats: bar.floats(i) })
}

#[derive(Default, Clone)]
pub struct Shown {
    pub panel: Option<Panel>,
    pub menu: Option<Panel>,
    pub tip: Option<Panel>,
    /// The colour preview outlives hover and the bar itself.
    pub picker: Option<Panel>,
    pub held: Option<Lifted>,
    pub cargo: Option<Cargo>,
}

/// An island that is being dragged. On the other screens it only changes places.
#[derive(Clone, Copy, Debug)]
pub struct Lifted {
    pub monitor: isize,
    pub island: Island,
    /// Where it is held while it is one of the row. By itself it stands where the settings say.
    pub row: Option<Rect>,
    /// What has caught it: a line from top to bottom, and one across.
    pub lines: (Option<f32>, Option<f32>),
    /// How far it has jumped on its own since it was shown last.
    pub leap: (f32, f32),
}

/// The layers of a screen, from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Menu,
    Note,
    /// A notification beside the island for them, where that cannot grow.
    Arrival,
    Sheet,
    Pop,
    /// The names around the islands while they are arranged, and the islands themselves as things to take.
    Stage,
    Bar(Island),
}

/// How a notification shows: its island grows for it, or it lies beside that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrives {
    Grown,
    Beside,
}

/// How often to ask again for the same strip. Explorer may have its reasons, and asking moves maximised windows.
const STRIP_TRIES: u8 = 5;
/// A strip that was there for so long without a break has held. If it was not, another program may be taking it away each time.
const STRIP_HELD: Duration = Duration::from_secs(60);

/// How often a lost strip was asked for, and since when it is there.
#[derive(Default)]
struct Tries {
    asked: u8,
    there: Option<Instant>,
}
impl Tries {
    /// Whether to ask Explorer for the strip once more. It gets a few tries, and all of them again once the strip has held.
    fn again(&mut self, lost: bool, now: Instant) -> bool {
        if !lost {
            let since = *self.there.get_or_insert(now);
            if now.saturating_duration_since(since) >= STRIP_HELD {
                self.asked = 0;
            }
            return false;
        }
        self.there = None;
        let ask = self.asked < STRIP_TRIES;
        self.asked += ask as u8;
        ask
    }
}

/// Takes the clicks on an island that stands by itself, for the other window.
struct Outer {
    island: Island,
    win: isize,
    bounds: (i32, i32, i32, i32),
    region: Vec<Patch>,
}

pub struct Overlay {
    pub m: Monitor,
    pub scale: f32,
    pub ctx: Ctx,
    pub show: isize,
    /// How much of the screen `show` covers, from the edge of the bar.
    reach: i32,
    pub edge: Edge,
    /// How far the bar reaches from the edge, in units of the interface.
    depth: f32,
    pub input: isize,
    pub input_bounds: (i32, i32, i32, i32),
    /// Made when there is one that needs it, and kept.
    outer: Vec<Outer>,
    gfx: Rc<Gfx>,
    _target: DesktopWindowTarget,
    /// A point of glass above the bar, see `feel`.
    feeler: SpriteVisual,
    /// One piece of glass from side to side, under the islands.
    band: Option<Glass>,
    /// A window fills this screen, up to the bar.
    pub filled: bool,
    /// The thin line where a hidden bar is, and its colour.
    line: Option<(Frame, Color)>,
    /// Below the islands while they are arranged: the darkened screen, what it was painted for, and until when it fades.
    veil: ContainerVisual,
    ground: Option<(Layer, String)>,
    lifting: Option<Instant>,
    /// The islands, and what opens above them.
    bars: ContainerVisual,
    /// The lines around the islands meanwhile, and the light around the one on the pointer.
    frames: ContainerVisual,
    outlines: Vec<(Island, Frame, bool)>,
    light: Option<Frame>,
    stage: Option<Surface>,
    panels: ContainerVisual,
    touch: Touch,
    style: GlassStyle,
    wall: Option<Layer>,
    lens: Lens,
    thumbs: Thumbs,
    thumbs_at: Option<Instant>,
    thumbs_for: Vec<(isize, Rect)>,
    /// How long they take to appear then.
    thumbs_fade: Duration,
    strip: Option<Strip>,
    strip_tries: Tries,
    pub bar: Vec<(Island, Surface)>,
    /// What takes each of them over the edge and back.
    carriers: Vec<(Island, Carrier)>,
    pop: Option<Surface>,
    sheet: Option<Surface>,
    menu: Option<Surface>,
    note: Option<Surface>,
    arrival: Option<Surface>,
    tip: Option<Surface>,
    /// The picture under the pointer, and the outline and the shade of the place the window goes to.
    cargo: Option<Surface>,
    target: Option<[Frame; 2]>,
    /// The lines that have caught an island which is being dragged.
    guides: Option<[Frame; 2]>,
    /// That island. Its glass is made for where it stands once it is let go.
    lifted: Option<Island>,
    leaving: Vec<(Surface, Option<Carrier>)>,
    /// Drag previews fading out after a drop, and when to remove them.
    fading_drags: Vec<(ContainerVisual, Instant)>,
    /// Only one screenshot can own the pill. Fading clipboard drags are independent.
    shot_flight: Option<ContainerVisual>,
    /// What is being dragged out of the stash.
    held: Option<Held>,
    region: Vec<Patch>,
    pub side: Side,
    /// How each island stands here. What is not in there has no place on this screen.
    stands: BTreeMap<Island, Stand>,
    /// How they look, which they still do on their way out of sight.
    looks: layout::Stands,
    /// The row while nothing is out, and the curves in it.
    row: Vec<Placed<Island>>,
    /// It has changed since anyone asked, so windows may lie under other summaries now.
    pub moved: bool,
    runs: Vec<Run<Island>>,
    /// What the glass of each island was made for.
    joints: Vec<(Island, Made)>,
    /// Where each grows from, and where its shadow falls.
    ways: Vec<(Island, Stays)>,
    /// The islands that stand by themselves and have what floats, and the menu.
    owners: [Option<Island>; 2],
    /// The pill is out without the others, so it takes the middle of the screen.
    alone: bool,
    /// What was out of sight goes to its new place unseen.
    unseen: bool,
    /// Something is full screen here, and the edge belongs to it.
    kept_off: bool,
    /// Every click on this screen ends up with us.
    covers: bool,
    /// Pixels at the end of that edge which are left to the buttons of a window.
    spared: i32,
    /// What a tray icon has opened, while this is to stay below it.
    guest: isize,
    hide_at: Option<Instant>,
    /// The showing window is gone from the screen.
    dark: bool,
}

impl Overlay {
    /// `covered`: something is full screen there, so it starts out of sight. `game`: as after `vanish`.
    pub fn new(gfx: &Rc<Gfx>, st: &State, m: &Monitor, covered: bool, game: bool) -> Result<Overlay> {
        let (show, input) = win::pair(m.x, m.y, m.w, m.h)?;
        Self::inside(gfx, st, m, [show, input], covered, game).inspect_err(|_| {
            win::destroy(input);
            win::destroy(show);
        })
    }
    fn inside(gfx: &Rc<Gfx>, st: &State, m: &Monitor, [show, input]: [isize; 2], covered: bool, game: bool) -> Result<Overlay> {
        let (scale, edge) = (m.scale * st.cfg.general.size / 100.0, st.cfg.bar.edge);
        let c = &gfx.compositor;
        // Not the topmost layer: live pictures of windows go above it.
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(smooth_platform::util::hwnd(show), false)? };
        let root = c.CreateContainerVisual()?;
        root.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
        target.SetRoot(&root)?;
        // Holds everything at its place on the screen, whatever the size of `show`.
        let desk = c.CreateContainerVisual()?;
        root.Children()?.InsertAtTop(&desk)?;
        pin(&desk, edge, m)?;
        let (bars, panels) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let (veil, frames) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let touch = Touch::new(gfx, edge.turn((620.0 * scale, 150.0 * scale)), Self::glow(st))?;
        let feeler = c.CreateSpriteVisual()?;
        feeler.SetSize(Vector2 { X: 1.0, Y: 1.0 })?;
        desk.Children()?.InsertAtTop(&feeler)?;
        desk.Children()?.InsertAtTop(&touch.visual)?;
        desk.Children()?.InsertAtTop(&veil)?;
        desk.Children()?.InsertAtTop(&bars)?;
        desk.Children()?.InsertAtTop(&frames)?;
        desk.Children()?.InsertAtTop(&panels)?;
        let o = Overlay {
            ctx: Ctx { apps: 0, monitor: m.id, w: m.w as f32 / scale, h: m.h as f32 / scale },
            m: m.clone(),
            scale,
            show,
            reach: if edge.upright() { m.w } else { m.h },
            edge,
            depth: layout::strip(st),
            input,
            input_bounds: (0, 0, 1, 1),
            outer: vec![],
            gfx: gfx.clone(),
            _target: target,
            feeler,
            band: None,
            line: None,
            filled: false,
            veil,
            ground: None,
            lifting: None,
            frames,
            outlines: vec![],
            light: None,
            stage: None,
            bars,
            panels,
            touch,
            style: GlassStyle::new(gfx, Backdrop::Solid, scale, Self::shadow(st), edge.inward(-1.0))?.hemmed(crate::views::wings::hem(st)),
            wall: None,
            lens: Lens::new(gfx)?,
            thumbs: Thumbs::new(show),
            thumbs_at: None,
            thumbs_for: vec![],
            thumbs_fade: Duration::ZERO,
            strip: None,
            strip_tries: Tries::default(),
            bar: vec![],
            carriers: vec![],
            pop: None,
            sheet: None,
            menu: None,
            note: None,
            arrival: None,
            tip: None,
            cargo: None,
            target: None,
            guides: None,
            lifted: None,
            leaving: vec![],
            fading_drags: vec![],
            shot_flight: None,
            held: None,
            region: vec![],
            side: if covered { Side::Gone } else { Side::Here },
            stands: BTreeMap::new(),
            looks: Default::default(),
            row: vec![],
            moved: false,
            runs: vec![],
            joints: vec![],
            ways: vec![],
            owners: [None; 2],
            alone: false,
            unseen: false,
            kept_off: covered,
            covers: false,
            spared: 0,
            guest: 0,
            hide_at: None,
            dark: covered,
        };
        if !covered {
            win::visible(show, true);
        }
        if !game {
            win::visible(input, true);
        }
        Ok(o)
    }
    /// Where the icon of an app rests, in pixels of the desktop. While the island is small, all of it stands for the icon.
    pub fn icon(&self, id: &str) -> Option<[i16; 4]> {
        let bar = self.surface(Slot::Bar(Island::Apps)).filter(|_| self.shows(Island::Apps))?;
        let r = match self.stand(Island::Apps) {
            Stand::Out => bar.page.out.sprites.iter().find(|s| s.key == id)?.r.offset(bar.rect.x, bar.rect.y),
            _ => bar.rect,
        };
        pixels(r, self.scale, (self.m.x, self.m.y))
    }
    /// How strong the shadows are, and how round.
    fn shadow(st: &State) -> (f32, f32) {
        (if st.pal.edge.is_some() { 0.0 } else { st.cfg.look.shadows / 100.0 } * if st.pal.dark { 1.0 } else { 0.55 }, st.cfg.look.corners / 100.0)
    }
    fn glow(st: &State) -> Color {
        st.pal.accent.alpha(0.55)
    }
    /// Pixels of the window as units of the interface.
    pub fn point(&self, x: i32, y: i32) -> (f32, f32) {
        (x as f32 / self.scale, y as f32 / self.scale)
    }
    /// The keyboard on the screen covers this part of the desktop: everything moves above it.
    pub fn make_room(&mut self, keyboard: Option<(i32, i32, i32, i32)>) {
        let m = &self.m;
        let free = keyboard.map_or(m.h, |r| smooth_core::layout::above_keyboard((m.x, m.y, m.x + m.w, m.y + m.h), r));
        self.ctx.h = free as f32 / self.scale;
    }
    fn whole_screen(&self) -> (f32, f32) {
        (self.m.w as f32, self.m.h as f32)
    }
    /// A place on this screen as the bar sees it, in units of the interface.
    pub fn seat(&self, r: Rect) -> Seat {
        self.edge.seat((self.ctx.w, self.ctx.h), r)
    }
    /// Pixels of the desktop as units of the interface on this screen.
    pub fn desktop_point(&self, sx: i32, sy: i32) -> (f32, f32) {
        self.point(sx - self.m.x, sy - self.m.y)
    }
    /// Where along the bar a place on the desktop is.
    pub fn along(&self, (sx, sy): (i32, i32)) -> f32 {
        self.edge.turn(self.desktop_point(sx, sy)).0
    }
    /// How many pixels a place on the desktop is away from the edge of the bar.
    pub fn off_edge(&self, (sx, sy): (i32, i32)) -> i32 {
        self.edge.seat(self.whole_screen(), rect((sx - self.m.x) as f32, (sy - self.m.y) as f32, 0.0, 0.0)).off as i32
    }
    /// The other way round: a point, and the rectangle it is in.
    pub fn on_desktop(&self, at: (f32, f32), r: Rect) -> (i32, i32, RECT) {
        let point = |x: f32, y: f32| (self.m.x + (x * self.scale).round() as i32, self.m.y + (y * self.scale).round() as i32);
        let ((x, y), (left, top), (right, bottom)) = (point(at.0, at.1), point(r.x, r.y), point(r.right(), r.bottom()));
        (x, y, RECT { left, top, right, bottom })
    }

    /// Glass made of a blurred picture of the wallpaper; `None` for live blur or a plain colour.
    pub fn restyle(&mut self, st: &State, motion: Motion, solid: bool, wall: Option<&Rc<Bitmap>>) -> Result<()> {
        let backdrop = match wall {
            _ if solid => Backdrop::Solid,
            Some(b) => {
                let l = self.gfx.layer()?;
                l.paint(b.w as f32, b.h as f32, 1.0, |p| p.image(b, p.area(), 0.0, 1.0))?;
                l.stretch()?;
                let brush = l.brush().cast()?;
                self.wall = Some(l);
                Backdrop::Wallpaper(brush)
            }
            None => Backdrop::Live,
        };
        self.style = GlassStyle::new(&self.gfx, backdrop, self.scale, Self::shadow(st), self.edge.inward(-1.0))?.hemmed(crate::views::wings::hem(st));
        self.feel(st)?;
        let mut done = Ok(());
        let cx = Cx { gfx: &self.gfx, st, pal: st.pal, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens, edge: self.edge };
        // As in `refresh`, one that fails does not keep the others from it.
        for (i, s) in &mut self.bar {
            done = done.and(s.redo(&cx, &style_at(&self.style, st, *i)));
        }
        for s in [&mut self.pop, &mut self.sheet, &mut self.menu, &mut self.note, &mut self.arrival, &mut self.tip, &mut self.cargo].into_iter().flatten() {
            done = done.and(s.redo(&cx, &self.style));
        }
        if let Some(s) = &mut self.stage {
            done = done.and(s.redo(&cx, &self.style));
        }
        if let Some(b) = &self.band {
            b.style(&self.style, &st.pal)?;
        }
        self.target = None;
        self.frames.Children()?.RemoveAll()?;
        (self.outlines, self.light) = (vec![], None);
        if let Some((l, _)) = self.line.take() {
            self.bars.Children()?.Remove(&l.visual)?;
        }
        done.and(self.touch.tint(Self::glow(st)))
    }

    /// How high the strip is that is kept free of windows, in pixels. What is only a curve needs none.
    fn strip_height(&self, st: &State) -> i32 {
        (st.bar_on(self.m.id).strip(layout::strip(st)) * self.scale).round() as i32
    }
    /// Keep maximised windows off the bar.
    pub fn reserve(&mut self, st: &State, on: bool) {
        let height = self.strip_height(st);
        if !on || height == 0 {
            self.forget_strip();
            return;
        }
        self.strip.get_or_insert_with(|| Strip::new(self.show, win::STRIP)).set(&self.m, self.edge, height);
    }
    /// Reserve the strip again if Explorer dropped it from this screen's work area. As a new one, since the old one may still
    /// be on Explorer's list without counting.
    pub fn check_strip(&mut self, st: &State) {
        // With several screens Explorer takes seconds for all of them. A strip it has not come to yet is not lost.
        if self.strip.is_none() || !smooth_platform::taskbar::calm(Duration::from_secs(1)) {
            return;
        }
        let height = self.strip_height(st);
        let Some(work) = smooth_platform::taskbar::work_area(self.m.id) else { return };
        if self.strip_tries.again(smooth_platform::taskbar::strip_uncovered(work, &self.m, self.edge, height), Instant::now()) {
            self.strip = None;
            self.reserve(st, true);
        }
    }
    /// The part of the monitor the bar needs, down to the edge: `left, top, right, bottom`.
    pub fn area(&self, st: &State) -> (i32, i32, i32, i32) {
        let r = strip_rect(&self.m, self.edge, ((st.cfg.bar.distance + views::bar::PILL_H) * self.scale).round() as i32);
        (r.left, r.top, r.right, r.bottom)
    }
    /// Where an island that stands by itself goes on the desktop while it is closed, whether it is there or not:
    /// `left, top, right, bottom`.
    pub fn whole_area(&self, st: &State, i: Island) -> (i32, i32, i32, i32) {
        let r = px(layout::whole(st, &self.gfx.shared, self.ctx, i), self.scale).offset(self.m.x as f32, self.m.y as f32);
        (r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32)
    }
    /// Where a summary, or a detail that floats, goes on the desktop, whatever is there now. `None` for an island that stays as it
    /// is when a window comes.
    pub fn rest_area(&self, st: &State, i: Island) -> Option<(i32, i32, i32, i32)> {
        let r = match st.cfg.bar.rest_of(i)? {
            Rest::Summary if st.cfg.bar.is_apart(i) => layout::apart(st, self.ctx, i, Stand::Summary, views::size(st, &self.gfx.shared, self.ctx, &What::Brief(i))),
            Rest::Summary => {
                let p = self.row.iter().find(|p| p.kind == i)?;
                layout::stands_at(st, self.ctx, i, Stand::Summary, p.x, (p.w, stand::BRIEF))
            }
            Rest::Detail if !st.cfg.bar.floats(i) => return None,
            Rest::Detail => {
                let s = layout::home(&st.cfg.bar, i).turn((stand::LONG, stand::HIGH));
                if st.cfg.bar.is_apart(i) {
                    layout::apart(st, self.ctx, i, Stand::Afloat, s)
                } else {
                    let run = self.runs.iter().find(|r| r.islands.contains(&i))?;
                    layout::stands_at(st, self.ctx, i, Stand::Afloat, run.mark(self.ctx.w).round(), s)
                }
            }
            Rest::Full => return None,
        };
        let r = px(r, self.scale).offset(self.m.x as f32, self.m.y as f32);
        Some((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32))
    }
    pub fn stand(&self, i: Island) -> Stand {
        self.stands.get(&i).copied().unwrap_or(Stand::Away)
    }
    /// How much of the row an island takes that is only a detail now.
    pub fn wide(&self, i: Island) -> Option<f32> {
        self.row.iter().find(|p| p.kind == i && self.stand(i).small()).map(|p| p.w)
    }
    /// Is there anything to be seen of this island?
    pub fn shows(&self, i: Island) -> bool {
        self.stand(i) != Stand::Away
    }
    /// Do these two share a curve? They come out together then.
    pub fn together(&self, a: Island, b: Island) -> bool {
        a == b || self.runs.iter().any(|r| r.islands.contains(&a) && r.islands.contains(&b))
    }
    /// Can the pointer go on to another screen where this island is, instead of resting there?
    pub fn shared(&self, st: &State, i: Island, screens: &[Rect]) -> bool {
        let (Some(mut r), Some(edge)) = (self.island(i), st.cfg.bar.hangs(i)) else { return false };
        if let Some(run) = self.runs.iter().find(|r| self.stand(i).small() && r.islands.contains(&i)) {
            // Its part of a detail may be just a few pixels, but all of that calls it.
            (r.x, r.w) = (run.mark(self.ctx.w), stand::LONG);
        }
        let on = |m: &Monitor| rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32);
        let r = px(r, self.scale).offset(self.m.x as f32, self.m.y as f32);
        stand::shared(on(&self.m), edge, r, screens)
    }
    /// Is anything of us on this screen that needs its window?
    fn out(&self) -> bool {
        self.side != Side::Gone || self.stands.values().any(|s| *s != Stand::Away)
    }
    pub fn forget_strip(&mut self) {
        self.strip = None;
        self.strip_tries = Tries::default();
    }

    /// The bar is one piece now. What is full screen has nothing of the kind next to it.
    fn united(&self, st: &State) -> bool {
        let wanted = match st.cfg.bar.backing {
            Backing::Off => false,
            Backing::Filled => self.filled,
            Backing::Always => !self.kept_off,
        };
        wanted && self.side == Side::Here && self.strip_height(st) > 0
    }
    /// All that is kept free for the bar, in pixels: exactly as deep as `reserve` has it, or a line of the desktop would show.
    /// `over`: so much larger on all sides but the one towards the windows.
    fn band_place(&self, st: &State, over: f32) -> Rect {
        let (all, deep) = (self.whole_screen(), self.strip_height(st) as f32);
        self.edge.place(all, Seat { at: -over, len: self.edge.turn(all).0 + 2.0 * over, off: -over, deep: deep + over })
    }
    /// Is this point, in units of the interface, on the bar while that is one piece? There may be no island there.
    pub fn on_band(&self, st: &State, x: f32, y: f32) -> bool {
        self.united(st) && self.band_place(st, 0.0).contains(x * self.scale, y * self.scale)
    }
    /// Has this no glass of its own while the bar is one piece? What is deeper than that has, and so do panels, details, which
    /// are a part of the edge, and whoever stands by itself.
    fn lies_in(&self, st: &State, i: Island, what: &What, r: Rect) -> bool {
        !st.cfg.bar.is_apart(i) && matches!(what, What::Island(_) | What::Brief(_)) && (self.edge.turn((r.w, r.h)).1 * self.scale).round() as i32 <= self.strip_height(st)
    }
    /// Live glass is blurred together with what lies around it, but only as far as there is glass in the same window. The
    /// islands would get brighter or darker whenever something opens above them, so a point of it lies there at all times.
    fn feel(&self, st: &State) -> Result<()> {
        let live = matches!(self.style.backdrop, Backdrop::Live) && self.side == Side::Here;
        if live {
            let (all, off) = (self.whole_screen(), (layout::strip(st) + REACH - 2.0) * self.scale);
            let r = self.edge.place(all, Seat { at: self.edge.turn(all).0 / 2.0, off, ..Default::default() });
            self.feeler.SetOffset(Vector3 { X: r.x.round(), Y: r.y.round(), Z: 0.0 })?;
            if let (Err(_), Ok(b)) = (self.feeler.Brush(), self.gfx.compositor.CreateHostBackdropBrush()) {
                self.feeler.SetBrush(&b)?;
            }
        }
        self.feeler.SetIsVisible(live)
    }
    /// One strip of glass with everything on it, or a piece for each island.
    fn unite(&mut self, st: &State, motion: Motion, held: Option<Island>) -> Result<()> {
        let (whole, time) = (self.united(st), motion.popover());
        if whole && self.band.is_none() {
            let b = Glass::new(&self.gfx, (self.m.w as f32, self.m.h as f32))?;
            b.style(&self.style, &st.pal)?;
            b.flat()?;
            self.bars.Children()?.InsertAtBottom(&b.root)?;
            self.band = Some(b);
        }
        if let Some(b) = &self.band {
            // Past the edges of the screen, so that its rim only shows towards the windows.
            b.move_to(Shape { rect: self.band_place(st, 4.0), radius: 0.0 }, None)?;
            match (whole, b.visible()) {
                (true, false) => b.fade_in(time)?,
                (false, true) => b.fade_out(time)?,
                _ => {}
            }
        }
        for (i, s) in &self.bar {
            // Islands that are leaving with the bar stay as they are. One that hides by itself is still there without it.
            if self.side == Side::Gone && st.cfg.bar.rest_of(*i).is_none() {
                continue;
            }
            // What hangs on the pointer has glass of its own too.
            s.glass.bare(whole && self.lies_in(st, *i, &s.what, s.rect) && held != Some(*i), time)?;
        }
        Ok(())
    }

    /// Leave a thin line where the bar went, or take it away. The window stays with it.
    fn trace(&mut self, st: &State, motion: Motion) -> Result<()> {
        // Where the pill still is, or its mark, nothing has to stand for it.
        let (wanted, time) = (st.cfg.bar.line && !self.kept_off && !self.shows(Island::Pill), motion.popover());
        if !self.out() {
            if !wanted {
                self.hide_at = self.hide_at.or((!self.dark).then(|| Instant::now() + time));
            } else if self.dark {
                self.wake();
            } else {
                self.hide_at = None;
            }
        }
        if !wanted {
            return self.line.as_ref().map_or(Ok(()), |l| l.0.hide(time));
        }
        // The island that would turn amber is away, so the line does.
        let color = if st.alerts(self.m.id) { st.pal.warn } else { st.pal.accent.alpha(0.8) };
        if self.line.is_none() {
            let f = Frame::new(&self.gfx, (self.m.w as f32, self.m.h as f32), 0.0, color)?;
            self.bars.Children()?.InsertAtBottom(&f.visual)?;
            self.line = Some((f, color));
        }
        let Some((line, was)) = &mut self.line else { return Ok(()) };
        if std::mem::replace(was, color) != color {
            line.color(&self.gfx, color)?;
        }
        // Where the pill comes out.
        const SIZE: (f32, f32) = (120.0, 3.0);
        let place = Seat { at: layout::alone(st, self.ctx, SIZE.0), len: SIZE.0, off: SIZE.1, deep: SIZE.1 };
        line.go(px(self.edge.place((self.ctx.w, self.ctx.h), place), self.scale), SIZE.1 * self.scale / 2.0, None, time)
    }

    /// Bring everything on this screen in line with the state.
    pub fn refresh(&mut self, st: &State, motion: Motion, shown: &Shown, dirty: u64) -> Result<()> {
        let sh = self.gfx.shared.clone();
        let mine = |p: &Option<Panel>| p.clone().filter(|p| p.monitor == self.m.id);
        let (panel, menu, tip) = (mine(&shown.panel), mine(&shown.menu), mine(&shown.picker).or_else(|| mine(&shown.tip)));
        let card = self.card(st).map(|c| Panel { what: What::Note, monitor: self.m.id, from: layout::corner(st, self.ctx, c, views::size(st, &sh, self.ctx, &What::Note)), owner: None });
        // On a screen where its island is left out, a panel floats.
        let bar = st.bar_on(self.m.id);
        let owner = |w: &What| grows_from(st, w).filter(|i| bar.has(*i));
        let opened = panel.as_ref().and_then(|p| Some((owner(&p.what)?, views::size(st, &sh, self.ctx, &p.what))));
        // A notification makes its island grow as a panel does, if nothing is open already.
        let arrives = self.arrives(st, panel.as_ref());
        let comes = (arrives == Some(Arrives::Grown)).then(|| (Island::Notifications, views::size(st, &sh, self.ctx, &What::Arrival)));
        let grown = opened.or(comes);
        let edge = self.edge;
        let row = arrange(st, &sh, &mut self.ctx, panel.as_ref(), grown.filter(|g| !st.cfg.bar.is_apart(g.0)), &self.looks);
        let (mut places, mut marks) = (row.places, row.marks);
        // What lies beneath one is asked for the place it has now.
        self.moved |=
            (&self.row, &self.runs) != (&row.rest, &row.runs) && row.rest.iter().any(|p| st.cfg.bar.rest_of(p.kind) == Some(Rest::Summary) || st.cfg.bar.hides(p.kind) && st.cfg.bar.floats(p.kind));
        (self.row, self.runs) = (row.rest, row.runs);
        // Adding a pin changes the width of the whole bar. Keep the switches under the pointer.
        if let Some(what @ What::Quick(Quick::Tray | Quick::Main)) = panel.as_ref().map(|p| &p.what) {
            if let Some(x) = self.surface(Slot::Bar(Island::Status)).filter(|s| s.what == *what).map(|s| s.rect.x) {
                layout::hold(st, self.ctx, &mut places, Island::Status, x, |i| self.looks.of(st, i).small());
            }
        }
        if self.alone {
            if let Some(p) = places.iter_mut().find(|p| p.0 == Island::Pill) {
                p.1 = edge.slide(p.1, layout::alone(st, self.ctx, edge.turn((p.1.w, p.1.h)).0));
            }
        }
        let held = shown.held.filter(|h| h.monitor == self.m.id);
        let is_held = |i: Island| held.is_some_and(|h| h.island == i);
        let hold = |places: &mut Vec<(Island, Rect)>| {
            if let (Some(p), Some(to)) = (places.iter_mut().find(|p| is_held(p.0)), held.and_then(|h| h.row)) {
                p.1 = layout::held(st, self.ctx, p.0, p.1, to);
            }
        };
        hold(&mut places);
        self.depth = layout::strip(st);
        if self.united(st) {
            let (x, y) = edge.inward(-layout::sink(&bar));
            for (i, r) in &mut places {
                let what = if grown.is_some_and(|g| g.0 == *i) { &What::Home } else { &self.looks.what(st, *i) };
                // A pill that lies down on an upright bar starts where the others are.
                if edge.upright() || self.lies_in(st, *i, what, *r) {
                    *r = r.offset(x, y);
                }
            }
        }
        let (mut apart, their_marks) = layout::all_apart(st, &sh, self.ctx, grown, &self.looks);
        hold(&mut apart);
        let shared = layout::shared(&places).into_iter().chain(apart.iter().map(|_| [false; 2])).collect::<Vec<_>>();
        places.extend(apart);
        marks.extend(their_marks);
        let mark = |i: Island| marks.iter().find(|m| m.0 == i).map(|m| Shape { rect: px(m.1, self.scale), radius: stand::HIGH / 2.0 * self.scale });
        // Glass on the pointer stays what it was made for until it is let go, or there would be new one at every line it crosses. What
        // is one with the edge cannot be anything else, and what stands upright is painted anew in any case.
        let made_for = |i: Island| {
            let solid = |j: Joint| matches!(j, Joint::Joined(..));
            let is = (layout::joint(st, i), st.cfg.bar.edge_of(i).upright());
            self.joints.iter().find(|j| j.0 == i && is_held(i) && j.1 .1 == is.1 && !solid(j.1 .0) && !solid(is.0)).map_or(is, |j| j.1)
        };
        let joints: Vec<_> = places.iter().map(|p| (p.0, made_for(p.0))).collect();
        let ways: Vec<_> = places.iter().map(|p| (p.0, stays(&st.cfg.bar, p.0))).collect();
        // The point of a place that is closest to that edge.
        let foot = |e: Edge, r: Rect| (r.x + r.w * e.anchor().0, r.y + r.h * e.anchor().1);
        let grow = edge.anchor();
        // Beside an upright bar a panel comes out of its island and goes back into it.
        let scale = self.scale;
        let here: Vec<Island> = self.stands.iter().filter(|s| *s.1 != Stand::Away).map(|s| *s.0).collect();
        let source = |w: &What, bar: &[(Island, Surface)]| {
            let upright = |i: Island| edge.upright() && i != Island::Music || st.cfg.bar.edge_of(i).upright();
            let i = panel_owner(w).filter(|i| upright(*i) && *w != What::Start && here.contains(i))?;
            let r = bar.iter().find(|b| b.0 == i).map(|b| b.1.rect)?;
            Some(Shape { rect: px(r, scale), radius: views::radius(st, &What::Island(i), (r.w, r.h)) * scale })
        };
        let source_was = panel.as_ref().and_then(|p| source(&p.what, &self.bar));
        let cx = Cx { gfx: &self.gfx, st, pal: st.pal, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens, edge: self.edge };
        let size = (self.m.w as f32, self.m.h as f32);
        let first = self.bar.is_empty();
        let unseen = std::mem::take(&mut self.unseen);

        // One island that cannot be painted must not take the others with it: each one stays known, or it could never be
        // taken away again. The first thing that went wrong is told at the end.
        let mut failed = Ok(());
        let mut note = |r: Result<()>| {
            if failed.is_ok() {
                failed = r;
            }
        };
        let mut shut = false;
        // Glass is made for what an island can become, so one that is told to rest in another way, or in another colour, gets a new
        // one.
        let (mut old, turned): (Vec<_>, Vec<_>) = std::mem::take(&mut self.bar).into_iter().partition(|b| self.joints.contains(&(b.0, made_for(b.0))));
        let put = self.lifted.filter(|i| !is_held(*i));
        let mut put_from = None;
        let mut swapped = None;
        for (i, s) in turned {
            if is_held(i) && self.lifted == Some(i) && self.joints.iter().any(|j| j.0 == i && j.1 .1 != st.cfg.bar.edge_of(i).upright()) {
                // It has turned on the pointer. The new one is there at once, and comes from where this one was.
                swapped = Some(i);
                if let Some(k) = self.carriers.iter().position(|c| c.0 == i) {
                    note(self.bars.Children().and_then(|c| c.Remove(&self.carriers.remove(k).1.visual)));
                }
                continue;
            }
            if put == Some(i) {
                // It has just been let go. Nobody is to see that there is another one in its place.
                put_from = Some(s.rect);
                if let Some(k) = self.carriers.iter().position(|c| c.0 == i) {
                    note(self.bars.Children().and_then(|c| c.Remove(&self.carriers.remove(k).1.visual)));
                }
                continue;
            }
            note(part(&mut self.carriers, &mut self.leaving, motion, i, s, None));
        }
        for (((i, r), shared), (_, (joint, _))) in places.iter().zip(shared).zip(&joints) {
            let what = match &panel {
                Some(p) if opened.is_some_and(|(owner, _)| owner == *i) => p.what.clone(),
                _ if comes.is_some_and(|(owner, _)| owner == *i) => What::Arrival,
                _ => self.looks.what(st, *i),
            };
            match old.iter().position(|b| b.0 == *i) {
                Some(k) => {
                    let (_, mut s) = old.remove(k);
                    let held = held.filter(|h| h.island == *i);
                    let opens = s.what.closed() && !what.closed();
                    shut |= !s.what.closed() && what.closed();
                    // Growing swings a little, going back does not.
                    let spring = match panel {
                        _ if held.is_some() || unseen => None,
                        None if r.w <= s.rect.w && r.h <= s.rect.h => motion.retreat(),
                        _ => motion.panel(),
                    };
                    let mut update = || -> Result<()> {
                        let now = stays(&st.cfg.bar, *i);
                        if self.ways.iter().any(|w| w.0 == *i && w.1 != now) {
                            s.glass.set_anchor(now.0 .0, now.0 .1)?;
                            s.redo(&cx, &style_at(&self.style, st, *i))?;
                        }
                        // It is raised in any case: when painting is tried again, it counts as open already.
                        let painted = s.update(&cx, &what, *r, dirty, spring);
                        s.glass.sides(shared, spring)?;
                        s.glass.mark(mark(*i), shared, spring, motion.swap())?;
                        if opens || held.is_some() {
                            s.glass.lift((0.0, 0.0), motion.feedback())?;
                            if let Some((x, y)) = held.map(|h| h.leap) {
                                s.glass.leap((x * self.scale, y * self.scale), motion.follow())?;
                            }
                            // Panels lie above the other islands.
                            if let Some((_, c)) = self.carriers.iter().find(|c| c.0 == *i) {
                                self.bars.Children()?.Remove(&c.visual)?;
                                self.bars.Children()?.InsertAtTop(&c.visual)?;
                            }
                        }
                        if *i == Island::Apps {
                            s.page.turn(&cx, panel.as_ref().is_some_and(|p| p.what == What::Start))?;
                        }
                        painted
                    };
                    note(update());
                    self.bar.push((*i, s));
                }
                None => {
                    let style = style_at(&self.style, st, *i);
                    // Over the edge, as when it comes alone, once the others have begun to make room.
                    let slides = *i == Island::Pill && what == What::Island(*i);
                    let from = put_from.take_if(|_| put == Some(*i));
                    let make = || -> Result<(Surface, Carrier)> {
                        let s = Surface::new(&cx, &style, size, &what, from.unwrap_or(*r), layout::root(&st.cfg.bar, *i))?;
                        match joint {
                            Joint::Plain => {}
                            Joint::Joined(e, solid) => s.glass.join(layout::way(*e), self.scale, *solid, &style, &st.pal)?,
                            Joint::Small(e) => s.glass.shrink(layout::way(*e), self.scale, &style, &st.pal)?,
                        }
                        s.glass.sides(shared, None)?;
                        s.glass.mark(mark(*i), shared, None, Duration::ZERO)?;
                        let c = Carrier::new(&self.gfx, &s.glass)?;
                        self.bars.Children()?.InsertAtTop(&c.visual)?;
                        Ok((s, c))
                    };
                    let enter = |s: &Surface, c: &Carrier| -> Result<()> {
                        if from.is_some() {
                            return s.glass.show();
                        }
                        if swapped == Some(*i) {
                            s.glass.show()?;
                            let (x, y) = held.map_or((0.0, 0.0), |h| h.leap);
                            return s.glass.leap((x * self.scale, y * self.scale), motion.follow());
                        }
                        if first || slides || !self.shows(*i) {
                            c.stow()?;
                            s.glass.show()?;
                            if !first && self.shows(*i) {
                                c.enter(self.away(st, *i, *r, 0.0, 0.5), motion.emerge(0.4), motion.content_out(), motion.content_out())?;
                            }
                            return Ok(());
                        }
                        // A panel that brings the pill back comes from the edge, and so does what hangs there.
                        let hangs = st.cfg.bar.hangs(*i).filter(|_| *i == Island::Pill || layout::lift(st, self.ctx, *i, *r) == 0.0);
                        let from = hangs.map_or(r.center_point(), |e| foot(e, *r));
                        s.glass.pop_in((from.0 * self.scale, from.1 * self.scale), motion.popover())
                    };
                    match make() {
                        Ok((mut s, c)) => {
                            note(enter(&s, &c));
                            if from.is_some() {
                                note(s.update(&cx, &what, *r, 0, motion.panel()));
                            }
                            self.carriers.push((*i, c));
                            self.bar.push((*i, s));
                        }
                        Err(e) => note(Err(e)),
                    }
                }
            }
        }
        if shut {
            self.freshen();
        }
        for (i, s) in old {
            let over = (i == Island::Pill).then(|| self.away(st, i, s.rect, 0.0, 0.72));
            note(part(&mut self.carriers, &mut self.leaving, motion, i, s, over));
        }
        (self.joints, self.ways, self.lifted) = (joints, ways, held.map(|h| h.island));

        if st.arranges(self.m.id) {
            // All that is drawn around them goes by where they are now.
            if let Some(a) = &st.arranging {
                *a.pieces.borrow_mut() = places.iter().map(|(i, r)| Piece { i: *i, r: *r }).collect();
            }
        }
        self.arranged(st, motion, held, dirty)?;
        self.guide(st, motion, held.map(|h| h.lines).unwrap_or_default())?;
        self.unite(st, motion, self.lifted)?;
        self.trace(st, motion)?;
        self.feel(st)?;
        if first {
            self.carry(st, motion, None, |i| self.shows(i).then_some(true));
        }
        let cx = Cx { gfx: &self.gfx, st, pal: st.pal, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens, edge: self.edge };

        // What floats: at most one popover, one sheet, one menu, one tooltip.
        // A panel belongs to its island as it is when it is out, also while less is left of it.
        let out: Vec<_> = places.iter().map(|(i, r)| (*i, self.whole(st, *i, *r))).collect();
        let floating = |p: &Option<Panel>, sheet: bool| p.clone().filter(|p| opened.is_none() && in_the_middle(&p.what) == sheet).map(|p| Panel { from: layout::anchored(&p.what, p.from, &out), ..p });
        let at_bar = st.cfg.switcher.place == SwitcherAt::Bar && panel.as_ref().is_some_and(|p| p.what == What::Switcher);
        let previews = floating(&panel, false).filter(|p| matches!(p.what, What::Windows(_))).map(|p| place_of(st, &sh, cx.ctx, &p));
        let in_previews = |p: &Panel| matches!(p.what, What::Tip(_)) && previews.is_some_and(|r| r.contains(p.from.cx(), p.from.cy()));
        let rect_of = |p: &Panel| if in_previews(p) { layout::under(cx.ctx, p.from, views::size(st, &sh, cx.ctx, &p.what), 6.0) } else { place_of(st, &sh, cx.ctx, p) };
        // What belongs to an island by itself comes out of that, to whichever side it is.
        let edge_of = |p: &Panel| match loner(st, self.m.id, p) {
            _ if in_previews(p) => Edge::Top,
            Some(i) if st.cfg.bar.edge_of(i).upright() => st.cfg.bar.edge_of(i),
            Some(_) if rect_of(p).cy() > p.from.cy() => Edge::Top,
            Some(_) => Edge::Bottom,
            None => edge,
        };
        let tip_foot = tip.as_ref().map_or(edge, edge_of).anchor();
        // Start itself stays in the bar or the popover. Its folder gets the sheet above it.
        let mut sheet = floating(&panel, true);
        let mut folder_icon = None;
        if let Some(p) = panel.as_ref().filter(|p| p.what == What::Start) {
            if let Some(f) = st.start_folder() {
                let from = opened.and_then(|(i, _)| self.island(i)).unwrap_or_else(|| rect_of(p));
                sheet = Some(Panel { what: What::StartFolder(f.id), monitor: p.monitor, from, owner: None });
            }
            // On close, the state no longer carries the id but the retiring sheet still does.
            let change = sheet.as_ref().map(|p| &p.what).xor(self.sheet.as_ref().map(|s| &s.what));
            if let Some(What::StartFolder(id)) = change {
                let parent = self.surface(opened.map_or(Slot::Pop, |(i, _)| Slot::Bar(i)));
                folder_icon = parent.and_then(|s| s.folder_icon(*id, self.scale));
            }
        }
        let popover = floating(&panel, false);
        let grows = popover.as_ref().map_or(grow, |p| if centred(st, &p.what) { (0.5, 0.5) } else { edge_of(p).anchor() });
        self.owners = [&popover, &menu].map(|p| p.as_ref().and_then(|p| loner(st, self.m.id, p)));
        // Where the island has no room in the row, it comes from the end of that.
        let last = if layout::mirrored(st) { 0.0 } else { edge.turn((cx.ctx.w, cx.ctx.h)).0 };
        let end = || edge.place((cx.ctx.w, cx.ctx.h), Seat { at: last, ..Default::default() });
        let from = out.iter().find(|p| p.0 == Island::Notifications).map_or_else(end, |p| p.1);
        let arrival = (arrives == Some(Arrives::Beside)).then_some(Panel { what: What::Arrival, monitor: self.m.id, from, owner: None });
        // What is open is not to be covered by it.
        let taken = popover.as_ref().map(rect_of).or_else(|| opened.and_then(|o| out.iter().find(|p| p.0 == o.0)).map(|p| p.1));
        let rect_of = |p: &Panel| match taken {
            Some(t) if p.what == What::Arrival => layout::clear(cx.ctx, rect_of(p), t),
            _ => rect_of(p),
        };
        let arrival_foot = arrival.as_ref().map_or(edge, edge_of).anchor();
        let slots = [
            (&mut self.pop, popover, grows),
            (&mut self.sheet, sheet, if at_bar { grow } else { (0.5, 0.5) }),
            // It opens to where one reads on.
            (&mut self.menu, menu, (st.rtl as u8 as f32, 0.0)),
            (&mut self.note, card, (0.5, 0.5)),
            (&mut self.arrival, arrival, arrival_foot),
            (&mut self.tip, tip, tip_foot),
        ];
        for (slot, want, anchor) in slots {
            match (slot.as_mut(), want) {
                (Some(s), Some(p)) => {
                    let r = rect_of(&p);
                    let jump = matches!(p.what, What::Menu(_)) && s.what != p.what;
                    // From one app to the next the pointer is waiting for the pictures.
                    let quick = s.what == p.what || matches!((&s.what, &p.what), (What::Windows(_), What::Windows(_)));
                    note(s.update(&cx, &p.what, r, dirty, if jump { None } else { motion.follow().filter(|_| quick).or(motion.panel()) }));
                }
                (None, Some(p)) => {
                    let r = rect_of(&p);
                    if matches!(p.what, What::StartFolder(_)) {
                        let mut make = || -> Result<Surface> {
                            let s = match self.leaving.iter().position(|(s, _)| s.what == p.what) {
                                Some(i) => {
                                    let mut s = self.leaving.remove(i).0;
                                    self.panels.Children()?.Remove(&s.glass.root)?;
                                    s.update(&cx, &p.what, r, views::topic::ALL, motion.panel())?;
                                    s
                                }
                                None => Surface::new(&cx, &self.style, size, &p.what, r, anchor)?,
                            };
                            self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                            s.unfold(&cx, folder_icon)?;
                            Ok(s)
                        };
                        match make() {
                            Ok(s) => *slot = Some(s),
                            Err(e) => note(Err(e)),
                        }
                        continue;
                    }
                    let make = || -> Result<Surface> {
                        let s = Surface::new(&cx, &self.style, size, &p.what, r, anchor)?;
                        // A notification must not cover what somebody has opened.
                        let all = self.panels.Children()?;
                        if matches!(p.what, What::Note | What::Arrival) {
                            all.InsertAtBottom(&s.glass.root)?
                        } else {
                            all.InsertAtTop(&s.glass.root)?
                        }
                        Ok(s)
                    };
                    let s = match make() {
                        Ok(s) => s,
                        Err(e) => {
                            note(Err(e));
                            continue;
                        }
                    };
                    if let Some(from) = source_was.filter(|_| panel.as_ref().is_some_and(|open| open.what == p.what)) {
                        note(s.unfold(&cx, Some(from)));
                        *slot = Some(s);
                        continue;
                    }
                    let at = match &p.what {
                        What::Menu(_) => (p.from.x, p.from.y),
                        _ if anchor == (0.5, 0.5) => (r.cx(), r.cy()),
                        What::Switcher => foot(edge, r),
                        _ => {
                            let e = edge_of(&p);
                            e.turn((e.turn(p.from.center_point()).0, e.turn(foot(e, r)).1))
                        }
                    };
                    // Alt+Tab has waited already, and somebody is waiting for it.
                    let time = if p.what == What::Switcher { motion.popover().mul_f32(0.4) } else { motion.popover() };
                    note(s.glass.pop_in((at.0 * self.scale, at.1 * self.scale), time));
                    *slot = Some(s);
                }
                (Some(_), None) => {
                    let s = slot.take().unwrap();
                    note(match s.what {
                        What::StartFolder(_) => s.fold(motion, folder_icon),
                        _ => match source(&s.what, &self.bar) {
                            Some(to) => s.fold(motion, Some(to)),
                            None => s.glass.pop_out(motion.popover().mul_f32(0.8)),
                        },
                    });
                    self.leaving.push((s, None));
                }
                (None, None) => {}
            }
        }
        note(self.haul(st, motion, shown.cargo.as_ref(), dirty));
        if self.cargo.is_none() {
            self.pictures(motion);
        }
        self.mask(st);
        failed
    }

    /// Show which lines of the screen or of another island have caught the one on the pointer.
    fn guide(&mut self, st: &State, motion: Motion, lines: (Option<f32>, Option<f32>)) -> Result<()> {
        if lines == (None, None) && self.guides.is_none() {
            return Ok(());
        }
        let (w, h) = self.whole_screen();
        if self.guides.is_none() {
            let f = [0, 1].map(|_| Frame::new(&self.gfx, (w, h), 0.0, st.pal.accent));
            let f = match f {
                [Ok(a), Ok(b)] => [a, b],
                [a, b] => return a.and(b).map(|_| ()),
            };
            for f in &f {
                self.bars.Children()?.InsertAtBottom(&f.visual)?;
            }
            self.guides = Some(f);
        }
        let (thick, time) = (self.scale.round().max(1.0), motion.popover().mul_f32(0.6));
        let on = |at: f32, all: f32| (at * self.scale - thick / 2.0).round().clamp(0.0, all - thick);
        let places = [lines.0.map(|x| rect(on(x, w), 0.0, thick, h)), lines.1.map(|y| rect(0.0, on(y, h), w, thick))];
        for (f, r) in self.guides.iter().flatten().zip(places) {
            match r {
                Some(r) => {
                    f.color(&self.gfx, if st.arranges(self.m.id) { views::edit::ink(&st.black) } else { st.pal.accent })?;
                    f.go(r, 0.0, None, time)?;
                }
                None => f.hide(time)?,
            }
        }
        Ok(())
    }

    /// What there is besides the islands while they are arranged here: the darkened screen, their frames and their names.
    fn arranged(&mut self, st: &State, motion: Motion, held: Option<Lifted>, dirty: u64) -> Result<()> {
        let on = st.arranges(self.m.id);
        let time = motion.popover();
        if !on && self.stage.is_none() {
            return Ok(());
        }
        let k = self.scale;
        let ctx = Ctx { h: self.m.h as f32 / k, ..self.ctx };
        if !on {
            if let Some(s) = self.stage.take() {
                s.glass.fade_out(time)?;
                self.leaving.push((s, None));
            }
            for f in self.outlines.iter().map(|o| &o.1).chain(&self.light) {
                f.hide(time)?;
            }
            fade(&self.veil, None, 0.0, time, Duration::ZERO)?;
            self.lifting = Some(Instant::now() + time);
            return Ok(());
        }
        let sh = self.gfx.shared.clone();
        let key = views::edit::ground_key(st, &sh, ctx);
        if self.ground.as_ref().is_none_or(|g| g.1 != key || g.0.stale()) {
            let layer = match self.ground.take() {
                Some(g) => g.0,
                None => {
                    let l = self.gfx.layer()?;
                    self.veil.Children()?.InsertAtTop(&l.visual)?;
                    l
                }
            };
            layer.paint(ctx.w, ctx.h, k, |p| views::edit::ground(p, st, ctx))?;
            self.ground = Some((layer, key));
        }
        let (what, all) = (What::Stage, rect(0.0, 0.0, ctx.w, ctx.h));
        let cx = Cx { gfx: &self.gfx, st, pal: st.pal, motion, ctx, scale: k, lens: &self.lens, edge: self.edge };
        match &mut self.stage {
            Some(s) => s.update(&cx, &what, all, dirty, None)?,
            None => {
                self.lifting = None;
                fade(&self.veil, Some(0.0), 1.0, time, Duration::ZERO)?;
                let s = Surface::new(&cx, &self.style, self.whole_screen(), &what, all, (0.5, 0.5))?;
                // There is no glass to be seen, only what lies on it.
                s.glass.bare(true, Duration::ZERO)?;
                self.panels.Children()?.InsertAtBottom(&s.glass.root)?;
                s.glass.fade_in(time)?;
                self.stage = Some(s);
            }
        }
        let ink = views::edit::ink(&st.black);
        let pieces = st.arranging.as_ref().map(|a| a.pieces.borrow().clone()).unwrap_or_default();
        self.outlines.retain(|o| pieces.iter().any(|p| p.i == o.0) || o.1.hide(time).is_err() || o.1.seen().is_some());
        for p in &pieces {
            let up = held.filter(|h| h.island == p.i);
            let (r, round) = views::edit::frame(st, ctx, p, 0.0);
            let (r, round) = (px(r, k), round * k);
            // With the glass of the island: at once while it is on the pointer, and with a spring where it goes by itself.
            let spring = match up {
                Some(h) if h.leap == (0.0, 0.0) => None,
                Some(_) => motion.follow(),
                None => motion.panel(),
            };
            let line = if up.is_some() { views::edit::THICK } else { views::edit::LINE };
            let same = self.outlines.iter().position(|o| o.0 == p.i && o.2 == up.is_some());
            let n = match same {
                Some(n) => n,
                None => {
                    if let Some(n) = self.outlines.iter().position(|o| o.0 == p.i) {
                        self.frames.Children()?.Remove(&self.outlines.remove(n).1.visual)?;
                    }
                    let f = Frame::new(&self.gfx, self.whole_screen(), (line * k).round().max(1.0), ink)?;
                    self.frames.Children()?.InsertAtTop(&f.visual)?;
                    self.outlines.push((p.i, f, up.is_some()));
                    self.outlines.len() - 1
                }
            };
            self.outlines[n].1.go(r, round, spring, time)?;
            if up.is_some() {
                if self.light.is_none() {
                    let f = Frame::new(&self.gfx, self.whole_screen(), (views::edit::LIGHT * k).round(), ink.alpha(0.22))?;
                    self.frames.Children()?.InsertAtBottom(&f.visual)?;
                    self.light = Some(f);
                }
                let (r, round) = views::edit::frame(st, ctx, p, views::edit::LIGHT);
                self.light.as_ref().unwrap().go(px(r, k), round * k, spring, time)?;
            }
        }
        if let Some(f) = self.light.as_ref().filter(|_| held.is_none()) {
            f.hide(time)?;
        }
        Ok(())
    }

    /// Take the settings along with the pointer, without a spring. Returns how far from the middle they are now.
    pub fn move_settings(&mut self, st: &State, motion: Motion, by: (f32, f32)) -> (f32, f32) {
        let Some(s) = self.sheet.as_mut().filter(|s| matches!(s.what, What::Settings(_))) else { return by };
        let (r, by) = layout::aside(self.ctx, (s.rect.w, s.rect.h), by);
        if r != s.rect {
            let what = s.what.clone();
            let cx = Cx { gfx: &self.gfx, st, pal: st.pal, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens, edge: self.edge };
            let _ = s.update(&cx, &what, r, 0, None);
            self.mask(st);
        }
        by
    }

    /// The corner of this screen that a notification shows in now, if it has a card.
    pub fn card(&self, st: &State) -> Option<Corner> {
        st.card(self.m.id).filter(|_| !self.kept_off || st.cfg.alerts.over_full)
    }

    /// How a notification shows on this screen now, if there is one for the island: `open` is the panel that is open. Something
    /// full screen keeps it away, unless they are wanted there too.
    pub fn arrives(&self, st: &State, open: Option<&Panel>) -> Option<Arrives> {
        st.arrived(self.m.id).filter(|_| !self.kept_off || st.cfg.alerts.over_full)?;
        let taken = open.is_some_and(|p| p.monitor == self.m.id && !in_the_middle(&p.what));
        Some(if taken { Arrives::Beside } else { arriving(st, &self.gfx.shared, self.ctx, &self.looks) })
    }

    /// The picture of a carried window, if any of it is on this screen.
    fn carried(&self, c: &Cargo) -> Option<Rect> {
        let (x, y) = self.point(c.at.0 - self.m.x, c.at.1 - self.m.y);
        let (w, h) = views::widgets::PREVIEW;
        let r = rect(x - c.grip.0, y - c.grip.1, w, h);
        (r.right() > 0.0 && r.x < self.ctx.w && r.bottom() > 0.0 && r.y < self.ctx.h).then_some(r)
    }
    pub fn concerns(&self, c: &Cargo) -> bool {
        c.to.is_some_and(|l| l.monitor == self.m.id) || self.carried(c).is_some()
    }
    /// The pointer moves with a window, or without one again. Screens next to each other each show
    /// their part of the picture.
    pub fn haul(&mut self, st: &State, motion: Motion, cargo: Option<&Cargo>, dirty: u64) -> Result<()> {
        if cargo.is_none() && self.cargo.is_none() && self.target.is_none() {
            return Ok(());
        }
        let cx = Cx { gfx: &self.gfx, st, pal: st.pal, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens, edge: self.edge };
        let size = (self.m.w as f32, self.m.h as f32);
        let card = cargo.and_then(|c| Some((What::Carried(c.win), self.carried(c)?)));
        match (self.cargo.as_mut(), &card) {
            (Some(s), Some((what, r))) => s.update(&cx, what, *r, dirty, None)?,
            (None, Some((what, r))) => {
                // At once: it takes the place of what the pointer was on.
                let s = Surface::new(&cx, &self.style, size, what, *r, (0.0, 0.0))?;
                self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                let shown = s.glass.show();
                self.cargo = Some(s);
                shown?;
            }
            (Some(_), None) => {
                let s = self.cargo.take().unwrap();
                let gone = s.glass.pop_out(motion.popover());
                self.leaving.push((s, None));
                self.thumbs.clear();
                self.thumbs_for.clear();
                gone?;
            }
            (None, None) => {}
        }
        if self.cargo.is_some() {
            self.thumbs_at = None;
            self.thumbs_for.clear();
            let list = self.wanted_pictures();
            self.thumbs.show(&list, views::PICTURE_ROUND * self.scale, Duration::ZERO);
        }

        let k = self.scale;
        let to = cargo.and_then(|c| c.to).filter(|l| l.monitor == self.m.id).map(|l| l.seen.offset(-self.m.x as f32, -self.m.y as f32).inset(3.0 * k, 3.0 * k));
        match (to, &self.target) {
            (Some(to), t) => {
                if t.is_none() {
                    let accent = st.pal.accent;
                    let f = [Frame::new(&self.gfx, size, (2.0 * k).round(), accent)?, Frame::new(&self.gfx, size, 0.0, accent.alpha(0.12))?];
                    for f in &f {
                        self.panels.Children()?.InsertAtBottom(&f.visual)?;
                    }
                    self.target = Some(f);
                }
                for f in self.target.iter().flatten() {
                    // It opens out of the picture.
                    if let (None, Some((_, r))) = (f.at(), &card) {
                        f.go(px(*r, k), 15.0 * k, None, motion.popover())?;
                    }
                    f.go(to, 11.0 * k, motion.follow(), motion.popover())?;
                }
            }
            (None, Some(t)) => {
                for f in t {
                    f.hide(motion.popover())?;
                }
            }
            (None, None) => {}
        }
        Ok(())
    }
    /// The open popover and what is between it and the edge, or it and its island, on the desktop.
    pub fn nest(&self) -> Option<Rect> {
        let p = self.pop.as_ref()?.rect;
        let s = self.seat(p);
        let r = match self.owners[0].and_then(|i| self.island(i)) {
            Some(i) => both(p, i),
            None => self.edge.place((self.ctx.w, self.ctx.h), Seat { off: 0.0, deep: s.far(), ..s }),
        };
        Some(px(r, self.scale).offset(self.m.x as f32, self.m.y as f32))
    }
    /// Drop the thumbnail composition device after a display or graphics reset and refresh any open preview.
    pub fn recover_thumbs(&mut self) {
        self.thumbs.recover();
        self.thumbs_for.clear();
        let list = self.wanted_pictures();
        if list.is_empty() {
            self.thumbs_at = None;
        } else {
            self.thumbs_for = list;
            self.thumbs_at = Some(Instant::now());
        }
    }
    /// The windows on show here of which Windows has no picture.
    pub fn refused(&self) -> &[isize] {
        self.thumbs.refused()
    }
    /// After the screen was off: nothing may be left halfway.
    pub fn settle(&self) {
        for s in self.bar.iter().map(|b| &b.1).chain([&self.stage, &self.pop, &self.sheet, &self.menu, &self.note, &self.arrival, &self.tip, &self.cargo].into_iter().flatten()) {
            let _ = s.glass.settle();
        }
    }
    /// Rebuild thumbnails only when their composition device has been lost.
    pub fn check_thumbs(&mut self) {
        if !self.thumbs.healthy() {
            self.recover_thumbs();
        }
    }
    /// Live pictures of windows belong to the compositor, not to our glass, so they are placed by hand. They
    /// cannot travel with it: they fade out when it sets out, and in when it has all but arrived. In the middle of the screen
    /// they come at once, as somebody who holds Alt is in a hurry.
    fn pictures(&mut self, motion: Motion) {
        let list = self.wanted_pictures();
        let now = Instant::now();
        let there = self.pop.as_ref().map_or(Duration::ZERO, |s| s.glass.left(now));
        let (delay, fade) = if self.sheet.is_some() { (motion.content_out() / 2, Duration::ZERO) } else { (motion.popover().max(there.saturating_sub(motion.content_in())), motion.content_in()) };
        match plan_thumbs(&list, self.thumbs.shows(&list), self.thumbs_at, &self.thumbs_for, now, delay) {
            ThumbPlan::Clear => {
                self.thumbs.clear();
                self.thumbs_at = None;
                self.thumbs_for.clear();
            }
            ThumbPlan::Shown => {
                self.thumbs_at = None;
                self.thumbs_for.clear();
            }
            ThumbPlan::Keep => {}
            ThumbPlan::Wait(at) => {
                if !self.thumbs.any(&list) {
                    // The windows of another app, whose panel this was a moment ago.
                    self.thumbs.leave(motion.content_out());
                }
                self.thumbs_fade = fade;
                self.thumbs_for = list;
                self.thumbs_at = Some(at);
            }
        }
    }
    fn wanted_pictures(&self) -> Vec<(isize, Rect)> {
        let k = self.scale;
        [&self.sheet, &self.pop, &self.cargo].into_iter().flatten().flat_map(|s| s.page.out.thumbs.iter().map(move |(h, r)| (*h, px(r.offset(s.rect.x, s.rect.y), k)))).collect()
    }

    /// How thick the part of a hidden bar is that waits for the pointer.
    fn strip(&self) -> i32 {
        (2.0 * self.scale).round().max(2.0) as i32
    }

    /// Take clicks exactly where there is glass.
    fn mask(&mut self, st: &State) {
        self.windows(st);
        let k = self.scale;
        let mut v: Vec<(Option<Island>, Patch)> = vec![];
        let editing = st.arranges(self.m.id);
        if self.covers || editing {
            v.push((None, (0, 0, self.m.w, self.m.h, 0)));
        }
        if self.side != Side::Here && !self.kept_off && st.bar_on(self.m.id).leaves() {
            // A thread at the edge brings the bar back.
            let r = strip_rect(&Monitor { x: 0, y: 0, ..self.m.clone() }, self.edge, self.strip());
            let free = match self.edge {
                Edge::Right => (r.left, r.top + self.spared, r.right, r.bottom, 0),
                _ => (r.left, r.top, r.right - self.spared, r.bottom, 0),
            };
            v.push((None, free));
        }
        if self.united(st) {
            let r = self.band_place(st, 0.0);
            v.push((None, (r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, 0)));
        }
        let resting: Vec<_> = self.bar.iter().filter(|b| self.shows(b.0)).filter_map(|b| Some((b.0, layout::to_the_edge(st, &self.gfx.shared, self.ctx, &b.1.what, b.1.rect)?))).collect();
        for (i, r) in resting {
            let r = px(r, k);
            v.push((Some(i), (r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, 0)));
        }
        for (i, r) in self.between(st) {
            v.push((Some(i), patch(r, 0.0, k, (self.ctx.w, self.ctx.h))));
        }
        let islands = self.bar.iter().filter(|b| self.shows(b.0)).map(|b| (Some(b.0), &b.1));
        let [pop, menu] = self.owners;
        for (i, s) in islands.chain([(pop, &self.pop), (None, &self.sheet), (None, &self.note), (None, &self.arrival), (menu, &self.menu)].into_iter().filter_map(|(i, s)| Some((i, s.as_ref()?)))) {
            v.push((i, patch(s.rect, views::radius(st, &s.what, (s.rect.w, s.rect.h)), k, (self.ctx.w, self.ctx.h))));
        }
        // One window has all of the screen then, and the others are not in its way.
        let (bar, mut others) = by_window(v, |i| !editing && st.cfg.bar.is_apart(i) && self.window(i).is_some());
        take(&self.m, self.input, &mut self.region, &mut self.input_bounds, bar);
        let mut came = vec![];
        for o in &mut self.outer {
            let new = others.remove(&o.island).unwrap_or_default();
            let (had, has) = (!o.region.is_empty(), !new.is_empty());
            take(&self.m, o.win, &mut o.region, &mut o.bounds, new);
            if had != has {
                win::visible(o.win, has);
                came.extend(has.then_some(o.win));
            }
        }
        for h in came {
            self.lift_up(h);
        }
    }
    fn window(&self, i: Island) -> Option<isize> {
        self.outer.iter().find(|o| o.island == i).map(|o| o.win)
    }
    /// See that every island that stands by itself has a window for its clicks. Without one the window of the bar takes them.
    fn windows(&mut self, st: &State) {
        for i in st.apart_on(self.m.id) {
            if self.window(i).is_none() {
                let Ok(win) = win::second(self.input) else { continue };
                // Nothing can be dropped on the music.
                if i != Island::Music {
                    crate::drop::accept(win, self.input);
                }
                self.outer.push(Outer { island: i, win, bounds: (0, 0, 1, 1), region: vec![] });
            }
        }
    }

    /// What belongs to the islands of a detail while they are out, besides themselves: what is between them, and where the
    /// detail was. Its middle is where the pointer has called them, and there may be no island there.
    fn between(&self, st: &State) -> Vec<(Island, Rect)> {
        let bottom = st.cfg.bar.edge == Edge::Bottom;
        let hang = |x: f32, w: f32, h: f32| rect(x, if bottom { self.ctx.h - h } else { 0.0 }, w, h);
        // As far from the edge as this one reaches.
        let far = |r: Rect| if bottom { self.ctx.h - r.y } else { r.bottom() };
        let out = |i: Island| self.bar.iter().find(|b| b.0 == i && self.stand(i) == Stand::Out).map(|b| (i, b.1.rect));
        let mut v = vec![];
        for r in &self.runs {
            let there: Vec<_> = r.islands.iter().filter_map(|i| out(*i)).collect();
            if there.len() < r.islands.len() {
                // Only the news of one of them. The others still are a detail.
                continue;
            }
            v.extend(there.windows(2).filter(|p| p[1].1.x > p[0].1.right()).map(|p| (p[0].0, hang(p[0].1.right(), p[1].1.x - p[0].1.right(), far(p[0].1).min(far(p[1].1))))));
            v.extend(there.first().map(|f| (f.0, hang(r.mark(self.ctx.w), stand::LONG, r.reach()))));
        }
        // Of those by themselves the detail alone.
        let alone = self.bar.iter().filter(|b| st.cfg.bar.is_apart(b.0) && self.stand(b.0) == Stand::Out);
        v.extend(alone.filter_map(|b| Some((b.0, layout::its_detail(st, self.ctx, b.0, *self.looks.rest.get(&b.0)?)?))));
        v
    }

    /// The places whose list changed under its chrome since anyone asked.
    pub fn swapped(&mut self) -> Vec<Slot> {
        let mut out = vec![];
        for (i, s) in &mut self.bar {
            if std::mem::take(&mut s.swapped) {
                out.push(Slot::Bar(*i));
            }
        }
        for (slot, s) in [(Slot::Pop, &mut self.pop), (Slot::Sheet, &mut self.sheet), (Slot::Menu, &mut self.menu), (Slot::Note, &mut self.note), (Slot::Arrival, &mut self.arrival)] {
            if let Some(s) = s {
                if std::mem::take(&mut s.swapped) {
                    out.push(slot);
                }
            }
        }
        for s in [&mut self.tip, &mut self.cargo, &mut self.stage].into_iter().flatten() {
            s.swapped = false;
        }
        out
    }
    pub fn surface(&self, s: Slot) -> Option<&Surface> {
        match s {
            Slot::Menu => self.menu.as_ref(),
            Slot::Note => self.note.as_ref(),
            Slot::Arrival => self.arrival.as_ref(),
            Slot::Sheet => self.sheet.as_ref(),
            Slot::Pop => self.pop.as_ref(),
            Slot::Stage => self.stage.as_ref(),
            Slot::Bar(i) => self.bar.iter().find(|b| b.0 == i).map(|b| &b.1),
        }
    }
    /// Do something to a surface that may paint.
    pub fn with<R>(&mut self, st: &State, motion: Motion, s: Slot, f: impl FnOnce(&Cx, &mut Surface) -> R) -> Option<R> {
        let cx = Cx { gfx: &self.gfx, st, pal: st.pal, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens, edge: self.edge };
        let surface = match s {
            Slot::Menu => self.menu.as_mut(),
            Slot::Note => self.note.as_mut(),
            Slot::Arrival => self.arrival.as_mut(),
            Slot::Sheet => self.sheet.as_mut(),
            Slot::Pop => self.pop.as_mut(),
            Slot::Stage => self.stage.as_mut(),
            Slot::Bar(i) => self.bar.iter_mut().find(|b| b.0 == i).map(|b| &mut b.1),
        }?;
        Some(f(&cx.on(&surface.what), surface))
    }
    /// Where a tray icon goes that is let go at this point. `pinned`: it was taken from the bar.
    pub fn tray_drop(&self, st: &State, (x, y): (f32, f32), key: &str, pinned: bool) -> TrayDrop {
        // Open panels are not the bar, even where they lie on it.
        let panels = [&self.menu, &self.sheet, &self.pop].into_iter().flatten().chain(self.bar.iter().map(|b| &b.1).filter(|s| !matches!(s.what, What::Island(_) | What::Brief(_) | What::Line(_))));
        if let Some(s) = panels.into_iter().find(|s| s.rect.contains(x, y)) {
            let over = s.page.out.spots.iter().find(|p| p.drag.is_some() && p.r.inset(-2.0, -2.0).offset(s.rect.x, s.rect.y).contains(x, y));
            return over.and_then(|p| p.drag.clone()).map_or(TrayDrop::Keep, TrayDrop::Among);
        }
        // Of those that stand by themselves only the tray has to do with it.
        let bar = &st.cfg.bar;
        let islands = |apart: bool| {
            let there = self.bar.iter().filter(move |b| bar.is_apart(b.0) == apart && self.stand(b.0) == Stand::Out && matches!(b.1.what, What::Island(_)));
            there.filter(move |b| !apart || b.0 == Island::Tray).map(|b| b.1.rect)
        };
        let all: Vec<_> = islands(false).reduce(both).into_iter().chain(islands(true)).collect();
        if all.is_empty() {
            return TrayDrop::Keep;
        }
        if !all.iter().any(|r| r.inset(-12.0, -12.0).contains(x, y)) {
            return if pinned { TrayDrop::Out } else { TrayDrop::Keep };
        }
        let others: Vec<&String> = st.cfg.bar.tray_pins.iter().filter(|k| *k != key && st.tray.iter().any(|t| t.available() && t.pin_key == **k)).collect();
        // Without pins there is no place of their own yet, so the whole bar takes it.
        if others.is_empty() {
            return if pinned { TrayDrop::Keep } else { TrayDrop::Pin(None) };
        }
        let Some(tray) = self.surface(Slot::Bar(Island::Tray)).filter(|s| s.rect.inset(-14.0, -14.0).contains(x, y)) else { return TrayDrop::Keep };
        // The gap for the one on the pointer does not count.
        let along = |p: (f32, f32)| bar.edge_of(Island::Tray).turn(p).0 * if layout::leftward(st, Island::Tray) { -1.0 } else { 1.0 };
        let centres = tray.page.out.spots.iter().filter_map(|p| Some((p.drag.as_ref()?, along(p.r.offset(tray.rect.x, tray.rect.y).center_point())))).filter(|p| p.0 != key);
        TrayDrop::Pin(centres.filter(|p| p.1 > along((x, y))).map(|p| p.0.clone()).next())
    }
    /// What is at a point, from the top layer down.
    pub fn hit(&self, st: &State, x: f32, y: f32) -> Option<(Slot, Option<Place>)> {
        if st.arranges(self.m.id) {
            return [Slot::Menu, Slot::Sheet, Slot::Stage].into_iter().find_map(|s| {
                let f = self.surface(s)?;
                let (x, y) = f.local(x, y)?;
                Some((s, f.page.hit(x, y)))
            });
        }
        let mut slots = vec![Slot::Menu, Slot::Sheet, Slot::Pop, Slot::Arrival, Slot::Note];
        // An open panel covers its neighbours.
        let (open, rest): (Vec<_>, Vec<_>) = self.bar.iter().filter(|b| self.shows(b.0)).partition(|b| !b.1.what.closed());
        slots.extend(open.into_iter().chain(rest).map(|b| Slot::Bar(b.0)));
        slots
            .into_iter()
            .find_map(|s| {
                let f = self.surface(s)?;
                let below = || {
                    if !layout::to_the_edge(st, &self.gfx.shared, self.ctx, &f.what, f.rect)?.contains(x, y) {
                        return None;
                    }
                    // Out in the corner it is the button next to it that is meant.
                    let edge = if let Slot::Bar(i) = s { layout::home(&st.cfg.bar, i) } else { self.edge };
                    let ((at, _), (len, deep)) = (edge.turn((x - f.rect.x, y - f.rect.y)), edge.turn((f.rect.w, f.rect.h)));
                    let inside = if edge.upright() { deep.min(views::bar::PILL_H) } else { deep } / 2.0;
                    let at = if (0.0..len).contains(&at) { at } else { at.clamp(inside, (len - inside).max(inside)) };
                    let r = edge.place((f.rect.w, f.rect.h), Seat { at, off: inside, ..Default::default() });
                    // Below a panel there is nothing, but it is still over it.
                    let panel = matches!(f.what, What::Drop | What::Music);
                    Some(edge.turn((edge.turn((r.x, r.y)).0, edge.turn(if panel { (x - f.rect.x, y - f.rect.y) } else { (r.x, r.y) }).1)))
                };
                let (lx, ly) = f.local(x, y).or_else(below)?;
                Some((s, f.page.hit(lx, ly)))
            })
            .or_else(|| self.between(st).into_iter().find(|b| b.1.contains(x, y)).map(|b| (Slot::Bar(b.0), None)))
    }
    pub fn spot(&self, s: Slot, p: Place) -> Option<(&Spot, Rect)> {
        let f = self.surface(s)?;
        Some((f.page.spot(p)?, f.page.place(p)?.offset(f.rect.x, f.rect.y)))
    }
    /// Whether a list can be dragged by its edge there, and how far down the mark that is.
    pub fn edge(&self, s: Slot, x: f32, y: f32) -> Option<f32> {
        let f = self.surface(s)?;
        f.page.edge(x - f.rect.x, y - f.rect.y)
    }
    pub fn island(&self, i: Island) -> Option<Rect> {
        self.bar.iter().find(|b| b.0 == i).map(|b| b.1.rect)
    }
    /// Where it is when it is out, so that what opens beside it does so in the right place.
    pub fn place(&self, st: &State, i: Island) -> Option<Rect> {
        self.island(i).map(|r| self.whole(st, i, r))
    }
    /// The same for one that is at `r` now.
    fn whole(&self, st: &State, i: Island, r: Rect) -> Rect {
        let small = self.stand(i) != Stand::Out && st.cfg.bar.shrinks(i);
        if small && st.cfg.bar.is_apart(i) {
            return layout::whole(st, &self.gfx.shared, self.ctx, i);
        }
        match self.row.iter().find(|p| p.kind == i) {
            Some(p) if small => {
                let h = if i == Island::Pill { views::bar::pill_height(st, self.m.id) } else { views::bar::H };
                layout::stands_at(st, self.ctx, i, Stand::Out, p.x, (p.w, h))
            }
            _ => r,
        }
    }
    /// Where an island goes once no panel is open on the bar.
    pub fn resting_island(&self, st: &State, i: Island) -> Option<Rect> {
        let mut ctx = self.ctx;
        let places =
            if st.cfg.bar.is_apart(i) { layout::all_apart(st, &self.gfx.shared, ctx, None, &self.looks).0 } else { layout::standing(st, &self.gfx.shared, &mut ctx, None, &self.looks).places };
        places.into_iter().find(|(k, _)| *k == i).map(|(_, r)| r).or_else(|| self.island(i))
    }

    /// The pill as it is when it is out, or its place at the edge while it is not on the bar.
    pub fn anchor(&self, st: &State) -> Rect {
        let nothing = || match st.cfg.bar.is_apart(Island::Pill) {
            true => layout::apart(st, self.ctx, Island::Pill, Stand::Out, (0.0, views::bar::PILL_H)),
            false => self.edge.place((self.ctx.w, self.ctx.h), Seat { at: layout::alone(st, self.ctx, 0.0), off: st.cfg.bar.distance, ..Default::default() }),
        };
        self.place(st, Island::Pill).unwrap_or_else(nothing)
    }

    /// The pointer is over the apps, there on the screen in units of the interface, or no longer.
    pub fn magnify(&self, st: &State, at: Option<(f32, f32)>, motion: Motion) {
        if let Some(at) = at {
            self.lens_to(st, at);
        }
        let _ = self.lens.strength(at.is_some() as u8 as f32, motion.popover());
    }
    pub fn lens_to(&self, st: &State, (x, y): (f32, f32)) {
        let r = self.island(Island::Apps).unwrap_or_default();
        let _ = self.lens.follow(st.cfg.bar.edge_of(Island::Apps).turn((x - r.x, y - r.y)).0 * self.scale);
    }

    pub fn levels(&self, v: &[f32; 5], time: Duration) {
        for (_, s) in &self.bar {
            s.page.levels(v, time);
        }
    }
    pub fn has_wave(&self) -> bool {
        self.bar.iter().any(|b| self.shows(b.0) && b.1.page.has_wave())
    }

    /// Does it show words that move with the song?
    pub fn sings(&self) -> bool {
        self.surface(Slot::Bar(Island::Music)).is_some_and(|s| s.page.out.follow.is_some())
    }

    /// Where an island goes to be over the edge of the screen, `pull` pixels to the side. A pill that lies on an upright bar
    /// is deeper than all others. Away from any edge it goes nowhere, and only gets smaller as it fades.
    fn away(&self, st: &State, i: Island, r: Rect, pull: f32, scale: f32) -> Away {
        let Some(edge) = st.cfg.bar.hangs(i) else { return Away { x: 0.0, y: 0.0, scale } };
        let far = if edge.upright() { r.w.max(views::bar::PILL_H) + 22.0 } else { 68.0 } + st.cfg.bar.distance;
        let ((x, y), (dx, dy)) = (edge.inward(-far * self.scale), edge.turn((pull, 0.0)));
        Away { x: x + dx, y: y + dy, scale }
    }
    /// Send islands over the edge (`false`) or bring them back (`true`), in a wave that starts at
    /// `from`, a place along the bar, or ends there. Returns how long the last one is on its way.
    fn carry(&self, st: &State, motion: Motion, from: Option<f32>, which: impl Fn(Island) -> Option<bool>) -> Duration {
        let cx = Cx { gfx: &self.gfx, st, pal: st.pal, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens, edge: self.edge };
        let x = from.unwrap_or(self.edge.turn((self.ctx.w, self.ctx.h)).0 / 2.0);
        // The pill alone comes out from below itself, and who stands by itself has nobody beside it.
        let apart = |i: Island| st.cfg.bar.is_apart(i);
        let single = |i: Island| self.alone || apart(i);
        // What hangs on the edge does not slide along it.
        let fixed = |i: Island, r: Rect| layout::lift(st, self.ctx, i, r) == 0.0;
        let far = |i: Island, s: Seat| if single(i) { 0.0 } else { (s.at - x).max(x - s.end()).max(0.0) };
        let list: Vec<_> = self.bar.iter().filter_map(|(i, s)| Some((*i, s, &self.carriers.iter().find(|c| c.0 == *i)?.1, which(*i)?))).collect();
        let (first, last) = list.iter().filter(|l| !apart(l.0)).map(|l| far(l.0, self.seat(l.1.rect))).fold((f32::MAX, 0.0f32), |a, f| (a.0.min(f), a.1.max(f)));
        let mut longest = Duration::ZERO;
        for (i, s, c, on) in list {
            let place = self.seat(s.rect);
            let f = far(i, place);
            // Gathered under the pointer, from where they spread out.
            let pull = if single(i) || fixed(i, s.rect) { 0.0 } else { ((x - place.middle()) * 0.24).clamp(-150.0, 150.0) * self.scale };
            let near = (1.0 - f / 600.0).max(0.0);
            let _ = if on {
                let after = if apart(i) { Duration::ZERO } else { motion.wave((f - first).max(0.0)) };
                if i == Island::Apps {
                    let middle = st.cfg.bar.edge_of(i).turn((s.rect.w, s.rect.h)).0 / 2.0;
                    let _ = s.page.emerge(&cx.on(&s.what), if apart(i) { middle } else { x - place.at }, after);
                }
                // What grows from less swings further, so the place of the pointer stands out.
                c.enter(self.away(st, i, s.rect, pull, 0.66 - 0.36 * near), arrival(motion, fixed(i, s.rect), near), after, motion.content_out())
            } else {
                // The furthest go first, the last one is where the pointer was.
                let after = if apart(i) { Duration::ZERO } else { motion.wave((last - f) * 0.4) };
                longest = longest.max(after);
                // Not beside something full screen, which is to have the edge at once. What hangs there would come off it.
                let run_up = motion.run_up(near).filter(|_| !single(i) && !fixed(i, s.rect) && !self.kept_off);
                c.leave(self.away(st, i, s.rect, pull * 0.6, 0.72), motion.sink(), after, motion.sinking(), run_up)
            };
        }
        longest + motion.sinking()
    }

    /// Step aside, or come back. `from`: where along the bar the pointer is, if it is on this screen.
    /// Says whether anything is different now.
    pub fn step_aside(&mut self, st: &State, motion: Motion, side: Side, (now, rest): (BTreeMap<Island, Stand>, BTreeMap<Island, Stand>), from: Option<f32>) -> bool {
        if (self.side, &self.stands, &self.looks.rest) == (side, &now, &rest) {
            return false;
        }
        let up = self.out();
        let (was, before) = (std::mem::replace(&mut self.side, side), std::mem::replace(&mut self.stands, now));
        self.looks.now.extend(self.stands.iter().filter(|s| *s.1 != Stand::Away));
        self.looks.rest = rest;
        if was != side && side.shows(Island::Pill) {
            let alone = side == Side::Pill && alone(&st.bar_on(self.m.id), &self.stands);
            self.unseen |= !was.shows(Island::Pill) && self.alone != alone;
            self.alone = alone;
        }
        // Without music there is no island to send away, nor without notifications or a call: `refresh` takes it apart.
        let stays = |i: Island| st.there(i, self.m.id);
        let time = self.carry(st, motion, from, |i| Some(self.shows(i)).filter(|on| stays(i) && *on != before.get(&i).is_some_and(|s| *s != Stand::Away)));
        if !self.out() {
            // An island that is taken apart needs its time as well.
            let time = if [Island::Music, Island::Notifications, Island::Call].into_iter().all(stays) { time } else { time.max(motion.popover()) };
            // Gone from the screen altogether, so the system can hand it to the video or the game.
            self.hide_at = Some(Instant::now() + time + Duration::from_millis(60));
            if !self.kept_off {
                self.lift_up(self.input);
            }
        } else if !up {
            self.wake();
        }
        self.mask(st);
        true
    }
    fn wake(&mut self) {
        self.hide_at = None;
        self.dark = false;
        win::visible(self.show, true);
        self.lift_up(self.show);
        self.lift_up(self.input);
        self.outer.iter().for_each(|o| self.lift_up(o.win));
    }
    /// Leave the edge to what is full screen: neither the pointer nor clicks end up with us there.
    /// Returns whether that is news.
    pub fn keep_off(&mut self, st: &State, on: bool) -> bool {
        let news = std::mem::replace(&mut self.kept_off, on) != on;
        if news {
            self.mask(st);
        }
        news
    }
    /// Take the clicks of the whole screen, or only those on what is there. At once, and not with the next picture: what
    /// lies below must never be out of reach for longer than there is something to close.
    pub fn cover(&mut self, st: &State, on: bool) {
        if std::mem::replace(&mut self.covers, on) != on {
            if on {
                self.lift_up(self.input);
            }
            self.mask(st);
        }
    }
    /// The part of the strip that lies over the buttons of a window in the upper right corner.
    pub fn corner(&self) -> (i32, i32, i32, i32) {
        let (m, right) = (&self.m, self.m.x + self.m.w);
        match self.edge {
            Edge::Right => (right - self.strip(), m.y, right, m.y + buttons(self.edge, m.scale, m.h)),
            _ => (right - buttons(self.edge, m.scale, m.w), m.y, right, m.y + self.strip()),
        }
    }
    /// Leave that corner to the window there, so its buttons can be pointed at and clicked.
    pub fn spare(&mut self, st: &State, on: bool) {
        let w = if on { buttons(self.edge, self.m.scale, self.m.w.min(self.m.h)) } else { 0 };
        if std::mem::replace(&mut self.spared, w) != w {
            self.mask(st);
        }
    }
    /// Is this point of the desktop in a corner that was left? A bar that is out has all of its edge.
    pub fn spares(&self, (x, y): (i32, i32)) -> bool {
        self.side != Side::Here && if self.edge == Edge::Right { y < self.m.y + self.spared } else { x >= self.m.x + self.m.w - self.spared }
    }
    /// The pointer touches the edge where the bar is hidden: answer at once. `at`: where along the edge.
    pub fn touched(&mut self, motion: Motion, at: f32) {
        let time = motion.bloom();
        if time.is_zero() || self.side == Side::Here {
            return;
        }
        // With a line there the window is up anyway, and stays.
        if !self.out() && (self.dark || self.hide_at.is_some()) {
            self.wake();
            self.hide_at = Some(Instant::now() + time);
        }
        let r = self.edge.place(self.whole_screen(), Seat { at: at * self.scale, ..Default::default() });
        let _ = self.touch.at(r.x, r.y, time);
    }
    /// An island rises to meet the pointer. What hangs on the edge would come off it, and what is small comes out instead.
    pub fn lift(&self, st: &State, i: Island, up: bool, motion: Motion) {
        if up && (self.stand(i) != Stand::Out || st.cfg.bar.merges(i)) {
            return;
        }
        let Some(s) = self.surface(Slot::Bar(i)).filter(|s| i != Island::Apps && (!up || s.what.closed())) else { return };
        let by = if up && !motion.reduced { (3.0 * self.scale).round() } else { 0.0 };
        let _ = s.glass.lift(st.cfg.bar.edge_of(i).inward(by), motion.follow());
    }
    /// Would something of this size show here, with the pointer there on the desktop?
    pub fn touches(&self, (w, h): (f32, f32), at: (i32, i32)) -> bool {
        // As it leans, it takes a little more.
        let (x, y, r) = (at.0 - self.m.x, at.1 - self.m.y, (w.max(h) * self.scale) as i32 + 40);
        x > -r && x < self.m.w + r && y > -r && y < self.m.h + r
    }
    /// Something of the stash hangs on the pointer. Screens next to each other show their part of it.
    pub fn hold(&mut self, motion: Motion, b: &Bitmap, size: (f32, f32), at: (i32, i32), lean: f32) -> Result<()> {
        let k = self.scale;
        if self.held.is_none() {
            if !self.touches(size, at) {
                return Ok(());
            }
            let (w, h) = ((size.0 * k).round(), (size.1 * k).round());
            // By its lower part, so that the place it goes to can be seen.
            let v = Held::new(&self.gfx, b, (w, h), (w / 2.0, h * 0.86), k, motion.follow())?;
            self.panels.Children()?.InsertAtTop(&v.root)?;
            self.held = Some(v);
            // Over windows that stay on top as well.
            self.raise();
        }
        let v = self.held.as_ref().unwrap();
        v.at((at.0 - self.m.x) as f32, (at.1 - self.m.y) as f32)?;
        v.lean(lean, motion.swing())
    }
    /// The button is up. What was held goes into the program below, or is gone at once.
    pub fn let_go(&mut self, motion: Motion, gently: bool) {
        let Some(v) = self.held.take() else { return };
        let time = if gently { motion.popover() } else { Duration::ZERO };
        if !time.is_zero() {
            let _ = v.leave(motion.retreat(), time);
        }
        self.fading_drags.push((v.root, Instant::now() + time));
    }
    pub fn end_flight(&mut self) -> bool {
        let Some(v) = self.shot_flight.take() else { return false };
        let _ = self.panels.Children().and_then(|c| c.Remove(&v));
        true
    }
    /// The picture of a screenshot flies from the pointer into the pill. Says when it is there; `None`
    /// if it cannot go.
    pub fn fly(&mut self, st: &State, motion: Motion, f: &Flight) -> Option<Duration> {
        // On an upright bar it is not on the pill while that says little.
        if st.pill(self.m.id) != Pill::Shot || st.cfg.bar.edge_of(Island::Pill).upright() && !st.pill_lies(self.m.id) {
            return None;
        }
        let (b, at) = (&f.picture, f.at);
        let time = motion.flight();
        let k = self.scale;
        let pill = self.surface(Slot::Bar(Island::Pill)).filter(|s| !time.is_zero() && self.shows(Island::Pill) && matches!(s.what, What::Island(_)))?.rect;
        let place = views::bar::shot_place(st)?;
        let to = px(if st.rtl { place.mirror(pill.w) } else { place }.offset(pill.x, pill.y), k);
        // As large as the pointer can hold, and all of it on the screen.
        let w = (f.width * k).min(self.m.w as f32 / 3.0);
        let h = w * to.h / to.w;
        let on = |at: i32, size: f32, all: i32| (at as f32 - size / 2.0).clamp(12.0 * k, (all as f32 - size - 12.0 * k).max(12.0 * k));
        let from = rect(on(at.0 - self.m.x, w, self.m.w), on(at.1 - self.m.y, h, self.m.h), w, h);
        let v = smooth_compose::play::fly(&self.gfx, b, k, from, to, views::bar::SHOT_ROUND * k, f.fresh, time).ok()?;
        self.panels.Children().and_then(|c| c.InsertAtTop(&v)).ok()?;
        self.shot_flight = Some(v);
        Some(time)
    }
    /// Something has landed in an island: it gives way for a moment.
    pub fn land(&self, i: Island, motion: Motion) {
        if let Some(s) = self.surface(Slot::Bar(i)).filter(|_| !motion.reduced && self.stand(i) == Stand::Out) {
            let _ = s.glass.press(true, None).and_then(|_| s.glass.press(false, motion.bounce()));
        }
    }
    /// For games: not even the thread at the edge stays.
    pub fn vanish(&self, gone: bool) {
        win::visible(self.input, !gone);
        self.outer.iter().for_each(|o| win::visible(o.win, !gone && !o.region.is_empty()));
    }

    fn span(&mut self, deep: i32) {
        if deep != self.reach {
            self.reach = deep;
            let r = strip_rect(&self.m, self.edge, deep);
            win::place(self.show, r.left, r.top, r.right - r.left, r.bottom - r.top);
        }
    }
    /// Cover no more of the screen than what is drawn needs. Whoever lets you pick a window, like the Snipping Tool,
    /// takes the topmost one under the pointer, and would find nothing but ours. Returns when to look again.
    fn fit(&mut self, now: Instant) -> Option<Instant> {
        let open = [&self.pop, &self.sheet, &self.menu, &self.note, &self.arrival, &self.tip, &self.cargo, &self.stage].into_iter().any(|s| s.is_some())
            || self.lifting.is_some()
            // The music has always hung at the other edge. How far the others reach is asked for below.
            || self.bar.iter().any(|b| b.0 == Island::Music || !b.1.what.closed())
            || !self.leaving.is_empty()
            || !self.fading_drags.is_empty()
            || self.shot_flight.is_some()
            || self.held.is_some()
            || self.lifted.is_some()
            || self.target.iter().flatten().any(|f| f.at().is_some());
        let furthest = self.bar.iter().map(|b| self.seat(b.1.rect).far()).fold(self.depth, f32::max);
        let rest = (!open).then(|| ((furthest + REACH) * self.scale).ceil() as i32);
        let full = if self.edge.upright() { self.m.w } else { self.m.h };
        let left = self.bar.iter().map(|b| b.1.glass.left(now)).max().unwrap_or_default();
        let h = |still| smooth_core::layout::show_height(self.reach, rest, full, still);
        let (to, then) = (h(left.is_zero()), h(true));
        self.span(to);
        (to != then).then(|| now + left)
    }

    /// What was open is gone, but the blur of the islands may still be the one from before.
    fn freshen(&self) {
        if matches!(self.style.backdrop, Backdrop::Live) {
            for (_, s) in &self.bar {
                let _ = s.glass.freshen();
            }
        }
    }
    /// Finish what was scheduled. Returns when to look again.
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        let mut soon = |t: Option<Instant>| {
            if let Some(t) = t {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        };
        for s in self
            .bar
            .iter_mut()
            .map(|b| &mut b.1)
            .chain([&mut self.stage, &mut self.pop, &mut self.sheet, &mut self.menu, &mut self.note, &mut self.arrival, &mut self.tip, &mut self.cargo].into_iter().flatten())
        {
            soon(s.tick(now));
        }
        if self.lifting.is_some_and(|t| now >= t) {
            // It is as large as the screen, so it is not kept.
            self.lifting = None;
            let _ = self.veil.Children().and_then(|c| c.RemoveAll());
            let _ = self.frames.Children().and_then(|c| c.RemoveAll());
            (self.ground, self.outlines, self.light) = (None, vec![], None);
        }
        soon(self.lifting);
        soon(self.band.as_ref().and_then(|b| b.tick(now).ok().flatten()));
        let mut gone = false;
        self.leaving.retain_mut(|(s, c)| {
            let t = s.tick(now);
            soon(t);
            // A surface on its way out lives until its glass is hidden.
            let keep = s.glass.leaving();
            if !keep {
                gone = true;
                let _ = match c {
                    Some(c) => self.bars.Children().and_then(|k| k.Remove(&c.visual)),
                    None => self.panels.Children().and_then(|k| k.Remove(&s.glass.root)),
                };
            }
            keep
        });
        if gone {
            self.freshen();
        }
        if self.thumbs_at.is_some_and(|t| now >= t) {
            self.thumbs_at = None;
            self.thumbs_for.clear();
            let list = self.wanted_pictures();
            self.thumbs.show(&list, views::PICTURE_ROUND * self.scale, self.thumbs_fade);
        }
        soon(self.thumbs_at);
        let panels = &self.panels;
        self.fading_drags.retain(|(v, t)| {
            if now >= *t {
                let _ = panels.Children().and_then(|c| c.Remove(v));
            }
            now < *t
        });
        soon(self.fading_drags.iter().map(|f| f.1).min());
        if self.hide_at.is_some_and(|t| now >= t) {
            self.hide_at = None;
            self.dark = true;
            win::visible(self.show, false);
        }
        soon(self.hide_at);
        soon(self.fit(now));
        next
    }
    pub fn raise(&self) {
        if !self.dark {
            self.lift_up(self.show);
        }
        if self.out() {
            self.outer.iter().for_each(|o| self.lift_up(o.win));
        }
        if self.out() || !self.kept_off {
            self.lift_up(self.input);
        }
    }
    fn lift_up(&self, h: isize) {
        if self.guest != 0 && smooth_platform::wins::exists(self.guest) {
            win::below(h, self.guest);
        } else {
            win::raise(h);
        }
    }
    /// Stay below this window, or go on top again (0).
    pub fn make_way(&mut self, guest: isize) {
        if std::mem::replace(&mut self.guest, guest) != guest {
            self.raise();
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.thumbs.clear();
        self.strip = None;
        crate::uia::forget(self.input);
        crate::drop::refuse(self.input);
        for o in &self.outer {
            crate::drop::refuse(o.win);
            win::destroy(o.win);
        }
        win::destroy(self.input);
        win::destroy(self.show);
    }
}

/// Does the pill, out with its news, have the edge to itself? Then it takes the middle of the screen.
fn alone(bar: &Bar, stands: &BTreeMap<Island, Stand>) -> bool {
    bar.rest_of(Island::Pill).is_none() && !bar.is_apart(Island::Pill) && stands.iter().all(|(i, s)| *i == Island::Pill || bar.is_apart(*i) || *s == Stand::Away)
}
/// An island has no place here any more, or gets another glass: it fades with whatever carries it.
fn part(carriers: &mut Vec<(Island, Carrier)>, leaving: &mut Vec<(Surface, Option<Carrier>)>, motion: Motion, i: Island, s: Surface, over: Option<Away>) -> Result<()> {
    let mut gone = s.glass.pop_out(motion.popover());
    let c = carriers.iter().position(|c| c.0 == i).map(|k| carriers.remove(k).1);
    if let (Some(to), Some(c)) = (over, &c) {
        gone = gone.and(c.leave(to, motion.sink(), Duration::ZERO, motion.popover(), None));
    }
    leaving.push((s, c));
    gone
}

/// The shadow falls towards the edge an island stands on, and down where there is none.
fn falls(bar: &Bar, i: Island) -> Edge {
    bar.stands_on(i).unwrap_or(Edge::Bottom)
}
/// What the glass of an island keeps until it is somewhere else: its fixed point, and where its shadow falls.
type Stays = ((f32, f32), Edge);
/// What the glass of an island is made for, and whether what is on it stands upright.
type Made = (Joint, bool);
fn stays(bar: &Bar, i: Island) -> Stays {
    (layout::root(bar, i), falls(bar, i))
}
fn style_at(bar: &GlassStyle, st: &State, i: Island) -> GlassStyle {
    bar.falling(falls(&st.cfg.bar, i).inward(-1.0))
}
/// The smallest place with these two in it.
fn both(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    rect(x, y, a.right().max(b.right()) - x, a.bottom().max(b.bottom()) - y)
}

/// `left, top, right, bottom, radius` in pixels of the screen.
type Patch = (i32, i32, i32, i32, i32);
/// What each window takes: the one of the bar, and those of the islands that have one of their own. In one window two edges of
/// the screen would make it as large as the screen, and live wallpapers would take that for a program in full screen.
fn by_window(all: Vec<(Option<Island>, Patch)>, own: impl Fn(Island) -> bool) -> (Vec<Patch>, BTreeMap<Island, Vec<Patch>>) {
    let (mut bar, mut others) = (vec![], BTreeMap::<_, Vec<_>>::new());
    for (i, p) in all {
        match i.filter(|i| own(*i)) {
            Some(i) => others.entry(i).or_default().push(p),
            None => bar.push(p),
        }
    }
    (bar, others)
}
/// Let a window take clicks there and nowhere else, and be no larger than that.
fn take(m: &Monitor, win: isize, region: &mut Vec<Patch>, bounds: &mut (i32, i32, i32, i32), v: Vec<Patch>) {
    if v == *region {
        return;
    }
    let b = smooth_core::layout::input_bounds(&v, m.w, m.h);
    if b != *bounds {
        win::place(win, m.x + b.0, m.y + b.1, b.2, b.3);
        *bounds = b;
    }
    win::region(win, (b.0, b.1), &v);
    *region = v;
}

/// How an island comes over the edge; `near` as for `Motion::emerge`. If one that is joined to the edge swung too far,
/// what lies behind would show between the two.
fn arrival(motion: Motion, joined: bool, near: f32) -> Option<Spring> {
    if joined {
        motion.retreat()
    } else {
        motion.emerge(near)
    }
}

/// The part of the input window that belongs to glass at `r`, in pixels, with its corner radius. What hangs on an edge of
/// a screen of that size has no round corners there. The soft ends of what is black are left to the program below: they are
/// thin, and look like the frame.
fn patch(r: Rect, radius: f32, k: f32, (w, h): (f32, f32)) -> Patch {
    let (p, q) = (px(r, k), (radius * k) as i32);
    // A point less at the far ends, since the numbers are not exact there.
    let [left, up, right, down] = [r.x <= 0.0, r.y <= 0.0, r.right() > w - 0.5, r.bottom() > h - 0.5].map(|at| if at { q } else { 0 });
    (p.x as i32 - left, p.y as i32 - up, p.right() as i32 + right, p.bottom() as i32 + down, q)
}

#[derive(Debug, PartialEq)]
enum ThumbPlan {
    Clear,
    Shown,
    Keep,
    Wait(Instant),
}

/// Decide whether live window previews need a new reveal timer. Repeated refreshes while a popover
/// is still opening must keep the first deadline instead of pushing it forward indefinitely.
fn plan_thumbs(list: &[(isize, Rect)], shown: bool, pending_at: Option<Instant>, pending_for: &[(isize, Rect)], now: Instant, delay: Duration) -> ThumbPlan {
    if list.is_empty() {
        return ThumbPlan::Clear;
    }
    if shown {
        return ThumbPlan::Shown;
    }
    if pending_at.is_some() && pending_for == list {
        return ThumbPlan::Keep;
    }
    ThumbPlan::Wait(now + delay)
}

/// A place on a screen as pixels of the desktop, the short numbers Windows wants for it.
fn pixels(r: Rect, scale: f32, (x, y): (i32, i32)) -> Option<[i16; 4]> {
    let at = |from: i32, v: f32| i16::try_from(from + (v * scale).round() as i32).ok();
    Some([at(x, r.x)?, at(y, r.y)?, at(x, r.right())?, at(y, r.bottom())?])
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::config::{Finish, Hide, MusicColor};
    #[test]
    fn an_island_by_itself_rests_as_its_place_allows() {
        use smooth_core::place::{Anchor, Place};
        use Stand::*;
        let i = Island::Cpu;
        for (edge, anchor) in Edge::ALL.iter().flat_map(|e| Anchor::ALL.map(|a| (*e, a))) {
            let place = Place { anchor, x: 0.0, y: 0.0 };
            // The bar has its own edge for itself.
            let hangs = place.edge(edge).is_some();
            let mut bar = Bar { edge, places: [(i, place), (Island::Music, place)].into(), ..Default::default() };
            let under = Known { covered: true, ..Default::default() };
            let now = |bar: &Bar, i, k| stand(bar, i, Side::Here, k);
            // Without a choice it comes and goes with the bar.
            for (side, there) in [(Side::Here, Out), (Side::Pill, Away), (Side::Panel, Away), (Side::Gone, Away)] {
                assert_eq!(stand(&bar, i, side, under), there, "{edge:?} {anchor:?}");
            }
            // The music does so by itself, where there is an edge it can become a line of.
            assert_eq!(now(&bar, Island::Music, Known::default()), Out);
            assert_eq!(now(&bar, Island::Music, under), if hangs { Detail } else { Out }, "{edge:?} {anchor:?}");
            for (rest, open, covered) in
                [(Rest::Full, Out, Out), (Rest::Summary, Summary, if hangs { Detail } else { Summary }), (Rest::Detail, if hangs { Detail } else { Summary }, if hangs { Detail } else { Summary })]
            {
                bar.rest = [(i, rest)].into();
                assert_eq!((now(&bar, i, Known::default()), now(&bar, i, under)), (open, covered), "{edge:?} {anchor:?} {rest:?}");
                // The pointer and whatever it opens bring all of it back, and in full screen all of it is gone.
                for k in [Known { pointed: true, ..under }, Known { open: true, ..under }, Known { news: true, ..under }] {
                    assert_eq!(now(&bar, i, k), Out);
                }
                assert_eq!(now(&bar, i, Known { full: true, ..Default::default() }), Away);
            }
        }
    }
    #[test]
    fn no_window_of_ours_is_as_large_as_the_screen() {
        let size = |v: &[Patch]| smooth_core::layout::input_bounds(v, 1920, 1080);
        // The bar is hidden, so its thread is at the lower edge, and the player is open at the upper one.
        let (thread, player) = ((0, 1078, 1920, 1080, 0), (766, -36, 1154, 178, 36));
        assert_eq!(size(&[thread, player]), (0, 0, 1920, 1080), "in one window they would be");
        let by_window = |v| by_window(v, |i| matches!(i, Island::Music | Island::Cpu | Island::Status));
        let (bar, own) = by_window(vec![(None, thread), (Some(Island::Music), player)]);
        assert_eq!((size(&bar), size(&own[&Island::Music])), ((0, 1078, 1920, 2), (766, 0, 388, 178)));
        // The same with the bar in sight, and a panel over it.
        let (bar, own) = by_window(vec![(Some(Island::Pill), (400, 1020, 1520, 1070, 20)), (Some(Island::Music), player), (None, (760, 420, 1160, 1010, 24))]);
        assert_eq!((size(&bar), size(&own[&Island::Music])), ((400, 420, 1120, 650), (766, 0, 388, 178)));
        // Two islands in opposite corners have a window each, so nothing between them takes clicks.
        let corners = [(Island::Cpu, (8, 11, 98, 51, 20)), (Island::Status, (1700, 900, 1912, 940, 20))];
        let own = by_window(corners.map(|(i, p)| (Some(i), p)).into()).1;
        assert_eq!(corners.map(|(i, _)| size(&own[&i])), [(8, 11, 90, 40), (1700, 900, 212, 40)]);
        assert!(by_window(vec![(None, thread)]).1.is_empty());
    }
    #[test]
    fn nothing_stays_open_of_an_island_that_is_gone() {
        let mut st = crate::views::engine::tests::state();
        let was = st.cfg.bar.clone();
        let panels = [What::Widget(Island::Cpu), What::Music, What::Home, What::Settings(Page::Island(Island::Cpu)), What::Settings(Page::Islands)];
        assert!(!panels.iter().any(|w| orphaned(&st, &was, w)));
        let had = was.has(Island::Music);
        st.cfg.bar.show(Island::Cpu, false);
        st.cfg.bar.show(Island::Music, false);
        // Its page stays, or it could not be brought back there.
        assert_eq!(panels.map(|w| orphaned(&st, &was, &w)), [true, had, false, false, false]);
    }
    #[test]
    fn what_is_joined_to_the_edge_does_not_come_off_it() {
        use smooth_motion::{Speed, Style};
        for style in [Style::Springy, Style::Calm] {
            let motion = Motion { style, speed: Speed::Normal, reduced: false };
            let over = |joined| arrival(motion, joined, 1.0).map_or(0.0, |s| s.overshoot());
            assert_eq!(over(true), 0.0);
            if style == Style::Springy {
                assert!(over(false) > 0.1, "the others may swing");
            }
        }
    }
    #[test]
    fn clicks_beside_what_hangs_on_an_edge_are_not_ours() {
        let (w, h) = views::bar::LINE;
        assert_eq!(patch(rect(100.0, 0.0, w, h), h / 2.0, 1.0, (1920.0, 1080.0)), (100, -2, 157, 4, 2));
        assert_eq!(patch(rect(100.0, 0.0, 260.0, 40.0), 20.0, 1.5, (1280.0, 720.0)), (150, -30, 540, 60, 30));
        // Between the edges everything is as it was.
        assert_eq!(patch(rect(10.0, 50.0, 100.0, 40.0), 20.0, 1.0, (1920.0, 1080.0)), (10, 50, 110, 90, 20));
        // At the lower edge the corners go below the screen, and the window that takes the clicks does not.
        let low = patch(rect(100.0, 1080.0 - h, w, h), h / 2.0, 1.0, (1920.0, 1080.0));
        assert_eq!(low, (100, 1076, 157, 1082, 2));
        assert_eq!(smooth_core::layout::input_bounds(&[low], 1920, 1080), (100, 1076, 57, 4));
    }
    #[test]
    fn an_icon_has_a_place_on_the_desktop() {
        let icon = rect(300.0, 20.0, 24.0, 24.0);
        assert_eq!(pixels(icon, 1.25, (-1920, 120)), Some([-1545, 145, -1515, 175]));
        assert_eq!(pixels(icon, 1.5, (0, -1080)), Some([450, -1050, 486, -1014]));
        assert_eq!(pixels(icon, 1.0, (32700, 0)), None, "never at the other end of the desktop");
    }
    #[test]
    fn a_lost_strip_is_asked_for_a_few_times_only() {
        let (t0, look) = (Instant::now(), Duration::from_secs(2));
        let mut tries = Tries::default();
        assert!(!tries.again(false, t0));
        assert_eq!((0..600).filter(|n| tries.again(true, t0 + look * *n)).count(), STRIP_TRIES as usize);
        // It is back and stays, so the next loss is a new one.
        assert_eq!((600..631).filter(|n| tries.again(false, t0 + look * *n)).count(), 0);
        assert!(tries.again(true, t0 + look * 631));
        // Somebody takes it away as often as it is given.
        let mut tries = Tries::default();
        assert_eq!((0..600).filter(|n| tries.again(n % 2 == 0, t0 + look * *n)).count(), STRIP_TRIES as usize);
    }
    #[test]
    fn the_buttons_of_a_window_follow_the_scaling_of_its_screen() {
        assert_eq!([1.0, 1.25, 1.5, 2.0].map(|k| buttons(Edge::Top, k, 3840)), [138, 173, 207, 276]);
        assert_eq!(buttons(Edge::Top, 2.0, 200), 200);
        assert_eq!(buttons(Edge::Right, 1.5, 2160), 72, "an upright bar only leaves their height");
    }
    #[test]
    fn refreshes_do_not_starve_pending_window_previews() {
        let t0 = Instant::now();
        let delay = Duration::from_millis(180);
        let a = [(1, rect(10.0, 20.0, 160.0, 90.0))];
        let b = [(2, rect(10.0, 20.0, 160.0, 90.0))];

        assert_eq!(plan_thumbs(&a, false, None, &[], t0, delay), ThumbPlan::Wait(t0 + delay));
        // Another refresh arrives before the reveal deadline: keep the original deadline.
        assert_eq!(plan_thumbs(&a, false, Some(t0 + delay), &a, t0 + Duration::from_millis(80), delay), ThumbPlan::Keep);
        // Once shown on a healthy device, no extra timer is armed.
        assert_eq!(plan_thumbs(&a, true, None, &[], t0 + delay, delay), ThumbPlan::Shown);
        // Switching to another app reschedules for the new target.
        assert_eq!(plan_thumbs(&b, false, Some(t0 + delay), &a, t0 + Duration::from_millis(100), delay), ThumbPlan::Wait(t0 + Duration::from_millis(100) + delay));
        // If the preview device is lost (`shown == false`), a refresh schedules recovery immediately.
        assert_eq!(plan_thumbs(&a, false, None, &[], t0 + Duration::from_secs(5), delay), ThumbPlan::Wait(t0 + Duration::from_secs(5) + delay));
        assert_eq!(plan_thumbs(&[], false, Some(t0 + delay), &a, t0, delay), ThumbPlan::Clear);
    }
    #[test]
    fn floating_panels_leave_their_islands_in_place() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        for floating in [false, true, false] {
            st.cfg.bar.floating_panels = floating;
            for what in [What::Start, What::Home, What::Player, What::Clips, What::Code, What::Shot, What::Drop, What::Update] {
                assert_eq!(grows_from(&st, &what), (!floating).then_some(Island::Pill));
            }
            for what in [What::Quick(Quick::Main), What::Weather] {
                assert_eq!(grows_from(&st, &what), (!floating).then_some(Island::Status));
            }
            for i in [Island::Memory, Island::Cpu, Island::Gpu, Island::Disk, Island::Network, Island::Ai, Island::Github, Island::ScreenTime, Island::Wallpaper] {
                assert_eq!(grows_from(&st, &What::Widget(i)), (!floating).then_some(i), "{i:?}");
            }
            assert_eq!(grows_from(&st, &What::Widget(Island::Apps)), None);
            assert_eq!(grows_from(&st, &What::Windows("app".into())), None);
        }
        // An upright bar is too narrow to grow into a panel.
        for edge in [Edge::Left, Edge::Right] {
            st.cfg.bar.edge = edge;
            assert_eq!([What::Home, What::Quick(Quick::Main), What::Widget(Island::Cpu)].map(|w| grows_from(&st, &w)), [None; 3]);
        }
    }
    #[test]
    fn a_pill_never_lies_on_what_is_open_beside_an_upright_bar() {
        let sh = Gfx::fonts().unwrap();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let out = layout::Stands::default();
        for (edge, w, h) in [(Edge::Left, 1920.0, 1080.0), (Edge::Right, 1920.0, 1080.0), (Edge::Left, 1366.0, 768.0), (Edge::Right, 1080.0, 1920.0)] {
            let mut st = State::new(Default::default(), look);
            let mut ctx = Ctx { apps: 0, monitor: 0, w, h };
            st.cfg.bar.edge = edge;
            st.volume_until = Some(Instant::now() + Duration::from_secs(60));
            let place = |all: &[(Island, Rect)], i: Island| all.iter().find(|p| p.0 == i).map(|p| p.1).unwrap();
            let free = arrange(&st, &sh, &mut ctx, None, None, &out).places;
            assert!(st.pill_lies(0) && place(&free, Island::Pill).w > views::bar::PILL_H, "it has room");
            for (what, i) in [(What::Home, Island::Pill), (What::Start, Island::Pill), (What::Quick(Quick::Main), Island::Status), (What::Weather, Island::Status)] {
                let open = Panel { what, monitor: 0, from: place(&free, i), owner: None };
                let now = arrange(&st, &sh, &mut ctx, Some(&open), None, &out).places;
                let (a, b) = (place_of(&st, &sh, ctx, &Panel { from: layout::anchored(&open.what, open.from, &now), ..open.clone() }), place(&now, Island::Pill));
                assert!(a.x >= b.right() || b.x >= a.right() || a.y >= b.bottom() || b.y >= a.bottom(), "{edge:?} {w}x{h} {:?}: {a:?} {b:?}", open.what);
                // The others do not care what it says.
                assert!(now.iter().zip(&free).all(|(n, f)| n.0 == Island::Pill || n == f));
            }
            // It says everything again when that is closed.
            assert_eq!(arrange(&st, &sh, &mut ctx, None, None, &out).places, free);
        }
    }
    #[test]
    fn the_music_is_a_line_over_windows_unless_it_was_told_otherwise() {
        let mut bar = Bar::default();
        // Neither depends on the other: the bar may hide while there is music.
        for side in [Side::Here, Side::Gone] {
            let of = |bar: &Bar, k| stand(bar, Island::Music, side, k);
            let window = Known { covered: true, ..Default::default() };
            bar.rest.clear();
            assert_eq!(of(&bar, Known::default()), Stand::Out);
            assert_eq!(of(&bar, window), Stand::Detail);
            assert_eq!(of(&bar, Known { pointed: true, ..window }), Stand::Out);
            assert_eq!(of(&bar, Known { open: true, ..window }), Stand::Out);
            for (open, pointed) in [(false, false), (true, false), (false, true)] {
                assert_eq!(of(&bar, Known { full: true, open, pointed, news: true, ..window }), Stand::Away);
            }
            bar.rest.insert(Island::Music, Rest::Full);
            assert_eq!((of(&bar, window), of(&bar, Known { full: true, ..window })), (Stand::Out, Stand::Away), "a video still has the screen to itself");
            bar.rest.insert(Island::Music, Rest::Detail);
            assert_eq!((of(&bar, Known::default()), of(&bar, Known { news: true, ..window })), (Stand::Detail, Stand::Out));
            // As a capsule it floats, but only in the glass of the bar.
            for (color, free) in [(MusicColor::Black, Stand::Detail), (MusicColor::Bar, Stand::Afloat)] {
                let bar = Bar { finish: Finish::Capsule, music_color: color, ..bar.clone() };
                assert_eq!((of(&bar, Known::default()), of(&bar, window)), (free, Stand::Detail));
            }
            bar.rest.insert(Island::Music, Rest::Summary);
            assert_eq!((of(&bar, Known::default()), of(&bar, window)), (Stand::Summary, Stand::Detail));
        }
    }
    #[test]
    fn a_notification_moves_no_other_island_and_stays_on_the_screen() {
        use smooth_core::place::{Anchor, Place};
        use views::notices::tests::{note, with};
        let (sh, out) = (Gfx::fonts().unwrap(), layout::Stands::default());
        let own = Island::Notifications;
        let mut ways = [0; 2];
        let anchors = Anchor::ALL.into_iter().map(Some).chain([None]);
        for (edge, anchor, w, turns) in
            Edge::ALL.iter().flat_map(|e| anchors.clone().flat_map(move |a| [1920.0, 1366.0, 1080.0].into_iter().flat_map(move |w| [true, false].map(move |t| (*e, a, w, t)))))
        {
            let mut st = with(vec![note(1, "Chat", "Ola", &"Hello there ".repeat(40))]);
            st.cfg.bar.edge = edge;
            if let Some(anchor) = anchor {
                st.cfg.bar.places.insert(own, Place { anchor, x: 0.0, y: 0.0 });
                st.cfg.bar.set_turns(own, turns);
            }
            let ctx = Ctx { apps: 0, monitor: 1, w, h: 900.0 };
            let size = views::size(&st, &sh, ctx, &What::Arrival);
            let case = format!("{edge:?} {anchor:?} {w} {turns}");
            let how = arriving(&st, &sh, ctx, &out);
            ways[(how == Arrives::Beside) as usize] += 1;
            let r = if how == Arrives::Grown {
                let row = |grown| layout::standing(&st, &sh, &mut ctx.clone(), grown, &out).places;
                let without = |v: Vec<(Island, Rect)>| v.into_iter().filter(|p| p.0 != own).collect::<Vec<_>>();
                let grown = Some((own, size));
                assert_eq!(without(row(grown)), without(row(None)), "{case}");
                let all = if anchor.is_some() { layout::all_apart(&st, &sh, ctx, grown, &out).0 } else { row(grown) };
                all.iter().find(|p| p.0 == own).unwrap().1
            } else {
                let row = layout::standing(&st, &sh, &mut ctx.clone(), None, &out).places;
                // On a full bar it has no place, and the card comes from the end of that.
                let end = edge.place((ctx.w, ctx.h), Seat { at: edge.turn((ctx.w, ctx.h)).0, ..Default::default() });
                let from = if anchor.is_some() { layout::whole(&st, &sh, ctx, own) } else { row.iter().find(|p| p.0 == own).map_or(end, |p| p.1) };
                let r = place_of(&st, &sh, ctx, &Panel { what: What::Arrival, monitor: 1, from, owner: None });
                assert!(r.x >= from.right() || from.x >= r.right() || r.y >= from.bottom() || from.y >= r.bottom(), "it does not lie on its island: {case} {r:?} {from:?}");
                r
            };
            assert!((r.w - size.0).abs() < 1.0 && (r.h - size.1).abs() < 1.0, "{case}: {r:?} {size:?}");
            assert!(r.x >= 0.0 && r.y >= 0.0 && r.right() <= ctx.w && r.bottom() <= ctx.h, "{case}: {r:?}");
        }
        assert!(ways[0] > 20 && ways[1] > 20, "both were there: {ways:?}");
    }
    #[test]
    fn a_notification_gets_out_of_the_way_of_what_is_open() {
        let ctx = Ctx { apps: 0, monitor: 1, w: 1920.0, h: 1080.0 };
        let card = rect(1570.0, 900.0, 340.0, 110.0);
        assert_eq!(layout::clear(ctx, card, rect(700.0, 600.0, 400.0, 400.0)), card, "nothing is in its way");
        for open in [rect(1500.0, 500.0, 410.0, 520.0), rect(1200.0, 700.0, 600.0, 320.0), rect(1540.0, 850.0, 372.0, 170.0)] {
            let r = layout::clear(ctx, card, open);
            assert!(r.right() <= open.x || r.x >= open.right() || r.bottom() <= open.y || r.y >= open.bottom(), "{r:?} {open:?}");
            assert!(r.x >= 0.0 && r.y >= 0.0 && r.right() <= ctx.w && r.bottom() <= ctx.h && (r.w, r.h) == (card.w, card.h));
        }
        // Where there is no room it lies over it, as nothing else is left.
        assert_eq!(layout::clear(ctx, card, rect(10.0, 10.0, 1900.0, 1060.0)), card);
    }
    #[test]
    fn a_choice_for_one_island_changes_nothing_for_the_others() {
        let mut bar = Bar::default();
        bar.rest.insert(Island::Cpu, Rest::Detail);
        bar.rest.insert(Island::Ai, Rest::Full);
        let all = [false, true];
        for hide in [Hide::Never, Hide::Covered, Hide::Always] {
            bar.hide = hide;
            for (side, covered, near, full) in
                [Side::Here, Side::Pill, Side::Panel, Side::Gone].into_iter().flat_map(|s| all.into_iter().flat_map(move |c| all.into_iter().flat_map(move |n| all.map(|f| (s, c, n, f)))))
            {
                let k = Known { covered, near, full, ..Default::default() };
                for i in [Island::Pill, Island::Status, Island::Apps, Island::Memory] {
                    assert_eq!(stand(&bar, i, side, k) == Stand::Out, side.shows(i), "{i:?} {side:?} {k:?}");
                }
                // And the two do not mind what the bar does.
                let (cpu, ai) = if full { (Stand::Away, Stand::Away) } else { (Stand::Detail, Stand::Out) };
                assert_eq!((stand(&bar, Island::Cpu, side, k), stand(&bar, Island::Ai, side, k)), (cpu, ai), "{side:?} {k:?}");
            }
        }
    }
    #[test]
    fn the_pill_takes_the_middle_only_when_nothing_else_is_there() {
        let mut bar = Bar::default();
        let stands = |v: &[(Island, Stand)]| v.iter().copied().collect::<BTreeMap<_, _>>();
        let (pill, music) = ((Island::Pill, Stand::Out), (Island::Music, Stand::Out));
        assert!(alone(&bar, &stands(&[pill, music, (Island::Cpu, Stand::Away)])));
        assert!(!alone(&bar, &stands(&[pill, (Island::Cpu, Stand::Detail)])));
        bar.rest.insert(Island::Pill, Rest::Detail);
        assert!(!alone(&bar, &stands(&[pill, (Island::Cpu, Stand::Away)])), "it comes out of its curve, which is in the row");
    }
    #[test]
    fn the_player_opens_out_of_its_island_even_where_panels_float() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        for on in [false, true] {
            st.cfg.bar.floating_panels = on;
            assert_eq!((grows_from(&st, &What::Music), floats(&st, &What::Music)), (Some(Island::Music), false));
            assert_eq!((grows_from(&st, &What::Home), floats(&st, &What::Home)), ((!on).then_some(Island::Pill), on));
        }
        assert!(floats(&st, &What::Widget(Island::Cpu)) && !floats(&st, &What::Widget(Island::Apps)));
    }
    #[test]
    fn what_belongs_to_an_upright_island_opens_beside_it_and_to_a_lying_one_out_of_it() {
        use smooth_core::place::{Anchor, Place};
        let look = smooth_platform::util::SystemLook { dark: false, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.pal = smooth_core::color::Palette::new(false, st.accent, st.cfg.look.tint);
        let all = [(Island::Music, What::Music), (Island::Pill, What::Home), (Island::Pill, What::Start), (Island::Cpu, What::Widget(Island::Cpu)), (Island::Status, What::Calendar)];
        st.track = Some(crate::state::tests::song(true));
        for (edge, anchor) in [Edge::Bottom, Edge::Top].into_iter().flat_map(|e| [Anchor::Left, Anchor::Right].map(|a| (e, a))) {
            st.cfg.bar.edge = edge;
            for (i, w) in &all {
                st.cfg.bar.places = [(*i, Place { anchor, x: 0.0, y: 0.0 })].into();
                let panel = Panel { what: w.clone(), monitor: 0, from: Rect::default(), owner: None };
                for upright in [true, false] {
                    st.cfg.bar.set_turns(*i, upright);
                    assert_eq!((floats(&st, w), grows_from(&st, w)), (upright, (!upright).then_some(*i)), "{w:?}");
                    assert_eq!(loner(&st, 0, &panel), Some(*i), "{w:?}");
                    // Black is only what grows out of the black, and by default nothing at the side that lies does.
                    assert!(views::palette(&st, w).text == st.pal.text && st.pal.text != st.black.text, "{w:?}");
                    assert_eq!(views::palette(&st, &What::Island(*i)).text == st.black.text, upright && *i == Island::Music);
                }
                st.cfg.bar.set_turns(*i, true);
            }
        }
    }
    #[test]
    fn words_that_come_later_leave_the_upright_player_where_it_is() {
        use smooth_core::place::{Anchor, Place};
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.track = Some(crate::state::tests::song(true));
        let (sh, ctx) = (Gfx::fonts().unwrap(), Ctx { apps: 0, monitor: 0, w: 1920.0, h: 1080.0 });
        let mut still = 0;
        for y in (-500..=500).step_by(50) {
            st.cfg.bar.places = [(Island::Music, Place { anchor: Anchor::Left, x: 0.0, y: y as f32 })].into();
            let from = layout::whole(&st, &sh, ctx, Island::Music);
            let [before, after] = [false, true].map(|beside| {
                st.lyrics.beside = beside;
                place_of(&st, &sh, ctx, &Panel { what: What::Music, monitor: 0, from, owner: None })
            });
            assert!(after.h > before.h && after.x == before.x && after.y <= before.y && after.x >= from.right(), "{y}");
            assert!(after.y >= layout::MARGIN && after.bottom() <= ctx.h - layout::MARGIN, "{y} {after:?}");
            still += (after.y == before.y) as i32;
            // Only at the lower end there is no room for that.
            assert!(after.y == before.y || after.bottom() == ctx.h - layout::MARGIN, "{y}");
        }
        assert!(still > 10);
    }
    #[test]
    fn start_opens_where_it_is_told_to() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        for (floating, edge) in [(false, Edge::Bottom), (true, Edge::Bottom), (true, Edge::Left)] {
            (st.cfg.bar.floating_panels, st.cfg.bar.edge) = (floating && !edge.upright(), edge);
            for at in [StartAt::Pill, StartAt::Middle, StartAt::Button] {
                st.cfg.search.start_at = at;
                assert_eq!(floats(&st, &What::Start), floating || at != StartAt::Pill);
                assert_eq!(floats(&st, &What::Home), floating, "the others do not care");
            }
        }
    }
    #[test]
    fn the_bar_leaves_only_when_nobody_needs_it() {
        let away = Scene { away: true, ..Default::default() };
        assert_eq!(Side::of(Scene { news: true, middle: true, ..Default::default() }), Side::Here);
        assert_eq!(Side::of(away), Side::Gone);
        assert_eq!(Side::of(Scene { revealed: true, ..away }), Side::Here);
        assert_eq!(Side::of(Scene { used: true, news: true, ..away }), Side::Here);
        assert_eq!(Side::of(Scene { news: true, middle: true, ..away }), Side::Pill);
        assert_eq!(Side::of(Scene { middle: true, ..away }), Side::Panel);
        assert!(Side::Pill.shows(Island::Pill) && !Side::Pill.shows(Island::Apps));
    }
}
