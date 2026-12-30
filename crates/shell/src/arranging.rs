//! Arranging the islands on the whole screen. All of it is tried out in a draft of the settings, and kept only when it is saved.
use crate::app::{App, Tick};
use crate::input::Grab;
use crate::layout;
use crate::overlay::Slot;
use crate::state::*;
use crate::ui::{Ctx, Role};
use crate::views::topic;
use smooth_core::arrange::Arrangement;
use smooth_core::config::{Config, Island};
use smooth_core::drag::At;
use smooth_core::draft::{back, Back, Draft};
use smooth_core::i18n::tr;
use smooth_core::place::{within, Place};
use smooth_core::Rect;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// How far an arrow key moves an island that stands by itself, and with Shift.
const STEP: f32 = 8.0;
const LEAP: f32 = 64.0;

/// How a change of the settings counts that comes from whoever arranges the islands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trying {
    /// By itself, as one step that can be taken back.
    Step,
    /// As a part of one that is not finished: a slider is still moving.
    Touch,
}

/// Change the settings while there may be a draft of them. Says whether what is in the file is different then, and has to be written.
pub fn put(cfg: &mut Config, draft: Option<&mut Draft>, how: Option<Trying>, f: impl FnOnce(&mut Config)) -> bool {
    let Some(d) = draft else {
        let was = cfg.clone();
        f(cfg);
        cfg.repair();
        return was != *cfg;
    };
    let news = match how {
        Some(Trying::Step) => {
            d.edit(f);
            false
        }
        Some(Trying::Touch) => {
            d.touch(f);
            false
        }
        // Somebody else, who knows nothing of this.
        None => d.outside(f),
    };
    *cfg = d.now().clone();
    news
}

/// Where the islands are once an arrow key has moved one that is at `r` now. In a row it changes places with its neighbours, and away
/// from the edge it leaves the row; by itself it goes a step further, and into the row again when it is pushed against that edge.
pub fn moved(st: &State, ctx: Ctx, i: Island, r: Rect, (dx, dy): (f32, f32), far: bool) -> Option<Arrangement> {
    let bar = &st.cfg.bar;
    let all = bar.arrangement();
    let (edge, area) = (bar.edge_of(i), layout::free(st, ctx));
    let free = matches!(all.at(i)?, At::Free(_));
    let step = if far { LEAP } else { STEP };
    if !free && i != Island::Music {
        let (along, _) = edge.turn((dx, dy));
        if along != 0.0 {
            return all.step(i, along > 0.0, |x| !st.islands_on(ctx.monitor).any(|y| y == x));
        }
    }
    let home = if i == Island::Music { smooth_core::config::Edge::Top } else { bar.edge };
    let (ax, ay) = home.inward(1.0);
    let to_it = ax * dx + ay * dy < 0.0;
    if !free && to_it {
        return None;
    }
    let to = within(r.offset(dx * step, dy * step), area);
    let was = within(r, area);
    if free && to_it && (to.x, to.y) == (was.x, was.y) {
        // The bar at that edge has the music itself.
        let mut a = all.clone();
        a.dock(i);
        return (i != Island::Music || bar.edge != home).then_some(a);
    }
    let a = all.with(i, At::Free(Place::of(to, area)));
    (a != all).then_some(a)
}

impl App {
    /// The screen they are arranged on.
    fn stage(&self) -> Option<usize> {
        let id = self.st.arranging.as_ref()?.monitor;
        self.screens.iter().position(|s| s.m.id == id)
    }
    /// Whether something that is done there belongs to it.
    pub fn tries(&self, monitor: isize, slot: Slot) -> Option<Trying> {
        (self.draft.is_some() && self.st.arranges(monitor) && matches!(slot, Slot::Menu | Slot::Sheet | Slot::Stage)).then_some(Trying::Step)
    }

    pub fn arrange_islands(&mut self, a: Arrange, monitor: isize) {
        let Some(at) = self.st.arranging.as_ref().map(|x| x.monitor) else {
            if a == Arrange::Start {
                self.begin(monitor);
            }
            return;
        };
        // Whatever else is done there answers a question with no.
        self.ask(if let Arrange::Ask(q) = a { Some(q) } else { None });
        match a {
            Arrange::Start | Arrange::No | Arrange::Ask(_) => {}
            Arrange::Choices(i) => self.choices(i),
            Arrange::Show(i, on) => {
                let f = self.st.shown(at, i, on);
                self.try_out(f);
            }
            Arrange::Undo => self.travel(Draft::undo),
            Arrange::Redo => self.travel(Draft::redo),
            Arrange::Mode(m) => self.try_out(|c| {
                let mut a = c.bar.arrangement();
                a.choose(m);
                c.bar.set_arrangement(a);
            }),
            Arrange::Lock(on) => self.try_out(|c| c.bar.locked = on),
            Arrange::Restore => self.try_out(|c| c.bar.restore()),
            Arrange::Save => self.end(true),
            Arrange::Cancel => self.end(false),
        }
    }
    /// Change the draft by one step.
    pub fn try_out(&mut self, f: impl FnOnce(&mut Config)) {
        let was = self.trying.replace(Trying::Step);
        self.set(f);
        self.trying = was;
    }
    fn travel(&mut self, go: fn(&mut Draft) -> bool) {
        self.put_back();
        let was = self.st.cfg.clone();
        let Some(d) = &mut self.draft else { return };
        if go(d) {
            self.st.cfg = d.now().clone();
            self.changed(was);
        }
    }
    fn ask(&mut self, q: Option<Question>) {
        if let Some(a) = self.st.arranging.as_mut().filter(|a| a.ask != q) {
            a.ask = q;
            self.dirty |= topic::VIEW;
        }
    }
    /// Tell the panel what has become of the draft, and close the choices of an island that is no longer there.
    pub fn tried(&mut self) {
        let (Some(d), Some(a)) = (&self.draft, &mut self.st.arranging) else { return };
        (a.undo, a.redo, a.changed) = (d.can_undo(), d.can_redo(), d.changed());
        let monitor = a.monitor;
        let about = |p: &crate::overlay::Panel| match p.what {
            What::Menu(Menu::Choices(i) | Menu::Part(i, _)) => Some(i),
            _ => None,
        };
        if self.shown.menu.as_ref().and_then(about).is_some_and(|i| self.st.put_away(monitor).contains(&i)) {
            self.close_menu();
        }
    }

    fn begin(&mut self, monitor: isize) {
        if self.draft.is_some() || self.screen(monitor).is_none() {
            return;
        }
        self.put_back();
        // The keyboard goes back to the same window as from what is open now.
        let before = self.before;
        self.close(false);
        self.before = before;
        let was = self.st.cfg.clone();
        // What had to give way to something in full screen goes on where it was.
        let d = match self.waits.take() {
            Some(mut d) => {
                let now = was.clone();
                d.outside(|c| *c = now);
                d
            }
            None => Draft::new(was.clone()),
        };
        self.st.cfg = d.now().clone();
        self.draft = Some(d);
        self.st.arranging = Some(Arranging { monitor, ..Default::default() });
        self.called = None;
        self.changed(was);
        self.tried();
        self.open(What::Edit, Some(monitor), None);
        self.look_around();
        self.dirty = topic::ALL;
    }
    /// Leave it. `keep`: write down what was tried out; otherwise all is as it was.
    fn end(&mut self, keep: bool) {
        self.put_back();
        let Some(d) = self.draft.take() else { return };
        self.st.arranging = None;
        self.trying = None;
        let was = self.st.cfg.clone();
        self.close(true);
        self.st.cfg = if keep { d.now() } else { d.kept() }.clone();
        self.changed(was);
        if keep && d.changed() {
            self.unsaved.config = true;
            self.after(Tick::Save, 0);
        }
        self.reserve();
        self.look_around();
        self.dirty = topic::ALL;
    }
    /// Something else wants the screen or the keyboard. It has them at once if nothing would be lost; otherwise the panel asks.
    pub fn may_leave(&mut self) -> bool {
        if self.draft.as_ref().is_some_and(Draft::changed) {
            self.put_back();
            self.close_menu();
            self.ask(Some(Question::Leave));
            return false;
        }
        self.end(false);
        true
    }
    /// Something is full screen there now. What was tried out waits until the islands are arranged again.
    pub fn give_way(&mut self) {
        let d = self.draft.clone().filter(Draft::changed);
        self.end(false);
        self.waits = d;
    }
    /// The screens are new ones. It goes on, on another one if its own is gone.
    pub fn go_on(&mut self) {
        let here = self.here();
        let there = |id: isize| self.screens.iter().any(|s| s.m.id == id);
        let Some(a) = &mut self.st.arranging else { return };
        if !self.screens.is_empty() && !there(a.monitor) {
            a.monitor = here;
        }
        (a.taken, a.pieces) = (None, Default::default());
        let monitor = a.monitor;
        self.open(What::Edit, Some(monitor), None);
    }

    /// The choices of an island, beside it.
    fn choices(&mut self, i: Island) {
        let Some((n, r)) = self.stage().and_then(|n| Some((n, self.screens[n].island(i)?))) else { return };
        self.open_menu(What::Menu(Menu::Choices(i)), self.screens[n].m.id, None, r.cx(), r.cy());
    }
    /// Which island something on the stage is about, or a card in the panel.
    pub fn piece(a: &Act) -> Option<Island> {
        match a {
            Act::Arrange(Arrange::Choices(i) | Arrange::Show(i, _)) => Some(*i),
            _ => None,
        }
    }
    /// Is the pointer over what is left of the panel?
    pub fn over_panel(&self, n: usize, at: (f32, f32)) -> bool {
        let s = &self.screens[n];
        crate::views::edit::place(&self.st, &self.gfx.shared, s.ctx).contains(at.0, at.1)
    }

    /// Keys that mean something else there than anywhere else.
    pub fn arranging_key(&mut self, k: VIRTUAL_KEY, ctrl: bool, shift: bool) -> bool {
        let Some(a) = &self.st.arranging else { return false };
        let monitor = a.monitor;
        if self.shown.menu.as_ref().is_some_and(|m| m.monitor != monitor) {
            return false;
        }
        match k {
            VK_ESCAPE => self.step_back(),
            VK_Z | VK_Y if ctrl => {
                self.close_menu();
                self.arrange_islands(if k == VK_Y || shift { Arrange::Redo } else { Arrange::Undo }, monitor);
            }
            _ if ctrl || self.shown.menu.is_some() => return false,
            VK_DELETE | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN => {
                let Some((_, Slot::Stage, _)) = self.focus else { return false };
                let Some(i) = Self::piece(&self.focus_act) else { return false };
                let put_away = matches!(self.focus_act, Act::Arrange(Arrange::Show(..)));
                match k {
                    VK_DELETE if i.fixed() => {}
                    VK_DELETE => self.arrange_islands(Arrange::Show(i, false), monitor),
                    _ if put_away => return false,
                    _ => {
                        let by = match k {
                            VK_LEFT => (-1.0, 0.0),
                            VK_RIGHT => (1.0, 0.0),
                            VK_UP => (0.0, -1.0),
                            _ => (0.0, 1.0),
                        };
                        let Some((n, r)) = self.stage().and_then(|n| Some((n, self.screens[n].island(i)?))) else { return true };
                        if let Some(a) = moved(&self.st, self.screens[n].ctx, i, r, by, shift) {
                            self.ask(None);
                            self.try_out(|c| c.bar.set_arrangement(a));
                        }
                    }
                }
            }
            _ => return false,
        }
        self.key_used = true;
        true
    }
    /// One thing after another, the innermost first.
    fn step_back(&mut self) {
        let Some(a) = &self.st.arranging else { return };
        match back(matches!(self.grab, Grab::Island(_)), self.shown.menu.is_some(), a.ask.is_some(), a.changed) {
            Back::Drop => self.put_back(),
            Back::Choices => {
                let of = self.shown.menu.as_ref().and_then(|m| if let What::Menu(Menu::Choices(i) | Menu::Part(i, _)) = m.what { Some(i) } else { None });
                self.close_menu();
                if let Some((n, i)) = self.stage().zip(of) {
                    self.look_at(n, Slot::Stage, crate::views::settings::island_name(i));
                }
            }
            Back::Question => self.ask(None),
            Back::Ask => {
                self.ask(Some(Question::Leave));
                self.focus_later = Some(tr("Keep arranging"));
            }
            Back::Leave => self.end(false),
        }
    }
    /// Put the keyboard on whatever is called that.
    pub fn look_at(&mut self, n: usize, slot: Slot, name: &str) {
        let Some(s) = self.screens[n].surface(slot) else { return };
        let is = |p: &crate::surface::Place| s.page.spot(*p).is_some_and(|s| s.label == name && s.role != Role::Part);
        if let Some(p) = s.page.stops().into_iter().find(is) {
            self.show_focus(Some((self.screens[n].input, slot, p)));
        }
    }
}
