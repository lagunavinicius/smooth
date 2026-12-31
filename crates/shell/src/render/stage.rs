//! The islands being arranged, one layer over the other as `Overlay` has them. `edit`, or with `-drag`, `-over`, `-choices`, `-restore`,
//! `-leave`, `-none` and `-many`.
use super::{glass, island, view};
use crate::layout::{self, Ground};
use crate::overlay::Lifted;
use crate::state::*;
use crate::ui::*;
use crate::views::{self, edit};
use smooth_compose::{Bitmap, Gfx, Painter};
use smooth_core::arrange::{Arrangement, Slot};
use smooth_core::color::rgb;
use smooth_core::config::Island;
use smooth_core::drag::{At, Drag};
use smooth_core::place::{Anchor, Place};
use smooth_core::stand::Rest;
use smooth_core::{rect, Rect};
use smooth_platform::image::{self, Pixels};
use std::rc::Rc;
use windows::core::Result;

/// An arrangement with some of everything.
pub fn arrange(st: &mut State, name: &str) {
    use Island::*;
    let bar = &mut st.cfg.bar;
    (bar.left, bar.order, bar.right) = (vec![Apps], vec![Call, Pill], vec![Disk, Ai, Status, ShowDesktop, Cpu, Memory, Github]);
    if name == "edit-none" {
        bar.right.extend([Network, Batteries, ScreenTime, Wallpaper, Tray]);
    }
    let at = |anchor, x, y| Place { anchor, x, y };
    bar.places = [(Github, at(Anchor::TopLeft, 0.0, 0.0)), (Cpu, at(Anchor::TopRight, 0.0, 0.0)), (Memory, at(Anchor::TopRight, 0.0, 47.0))].into();
    bar.set_turns(Memory, false);
    bar.rest = [(Github, Rest::Summary), (Cpu, Rest::Detail)].into();
    if name == "edit-many" {
        (bar.right, bar.music_top) = (vec![Status], false);
        bar.places.clear();
    }
}

pub fn paint(gfx: &Rc<Gfx>, st: &mut State, name: &str, wall: Option<&str>, (w, h): (f32, f32), scale: f32) -> Result<(u32, u32, Vec<u8>)> {
    let (sh, mut ctx) = (&gfx.shared, Ctx { apps: 8, monitor: 1, w, h });
    (st.code, st.toast) = (None, None);
    let all = Arranging { monitor: ctx.monitor, undo: true, changed: true, ..Default::default() };
    let ask = [("edit-restore", Question::Restore), ("edit-leave", Question::Leave)].into_iter().find(|q| q.0 == name).map(|q| q.1);
    st.arranging = Some(Arranging { ask, ..all });
    let before = st.cfg.clone();
    let held = matches!(name, "edit-drag" | "edit-over").then(|| lift(gfx, st, &mut ctx, name == "edit-over")).flatten();
    let look = &*st;
    let places = places(look, gfx, &mut ctx, held);
    *look.arranging.as_ref().unwrap().pieces.borrow_mut() = places.iter().map(|p| Piece { i: p.0, r: p.1 }).collect();

    let sharp = wall.and_then(|f| image::load(f, 4096).ok()).map(|p| Bitmap::new(p.w, p.h, p.bgra));
    let soft = wall.and_then(|f| image::load(f, 960).ok()).map(|mut p| {
        p.blur(18);
        p
    });
    let size = ((w * scale) as u32, (h * scale) as u32);
    let out = gfx.offscreen(size.0, size.1, scale, |p| {
        match &sharp {
            Some(b) => p.image(b, p.area(), 0.0, 1.0),
            None => p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x3a4a7a)), (1.0, rgb(0xb0688c))], true),
        }
        edit::ground(p, look, ctx);
        let ink = edit::ink(&look.black);
        if let Some(h_) = held {
            h_.lines.0.iter().for_each(|x| p.fill(rect(x - 0.5, 0.0, 1.0, h), 0.0, ink));
            h_.lines.1.iter().for_each(|y| p.fill(rect(0.0, y - 0.5, w, 1.0), 0.0, ink));
        }
        for (i, r) in &places {
            let what = What::Island(*i);
            let radius = views::radius(look, &what, (r.w, r.h));
            if !look.cfg.bar.black(*i) {
                backdrop(p, soft.as_ref(), *r, radius, (w, h));
            }
            island(p, size, look, *r, radius, layout::joint(look, *i), [false; 2], None, scale);
            view(p, look, ctx, &what, *r, 0.0);
        }
        for x in look.arranging.as_ref().unwrap().pieces.borrow().iter() {
            let up = held.is_some_and(|h| h.island == x.i);
            if up {
                let (r, q) = edit::frame(look, ctx, x, edit::LIGHT);
                p.stroke(r, q, edit::LIGHT, ink.alpha(0.22));
            }
            let (r, q) = edit::frame(look, ctx, x, 0.0);
            p.stroke(r, q, if up { edit::THICK } else { edit::LINE }, ink);
        }
        // In the colours for what is dark, as the surface of it has them.
        let mut ui = Ui::new(p, look, ctx);
        ui.c = look.black;
        views::draw(&mut ui, &What::Stage);
        let (dots, others): (Vec<_>, Vec<_>) = ui.done().sprites.into_iter().partition(|s| matches!(s.draw, Drawn::Dot(_)));
        for s in dots.iter().chain(&others) {
            p.inner(s.r, |p| {
                p.mirror(look.rtl && matches!(s.draw, Drawn::Tag(_)));
                draw_sprite(p, &look.black, &s.draw, p.area())
            });
        }
        let mut open = |what: What, r: Rect| {
            let radius = views::radius(look, &what, (r.w, r.h));
            backdrop(p, soft.as_ref(), r, radius, (w, h));
            glass(p, look, r, radius);
            view(p, look, ctx, &what, r, 0.0);
        };
        open(What::Edit, edit::place(look, sh, ctx));
        if name == "edit-choices" {
            let what = What::Menu(Menu::Choices(Island::Cpu));
            let r = edit::beside(look, ctx, Island::Cpu, views::size(look, sh, ctx, &what));
            open(what, r);
        }
    })?;
    (st.cfg, st.arranging) = (before, None);
    Ok((size.0, size.1, out))
}

/// Take one to the middle of the right side, the way it is dragged. `away`: onto what is left of the panel.
fn lift(gfx: &Rc<Gfx>, st: &mut State, ctx: &mut Ctx, away: bool) -> Option<Lifted> {
    let (sh, i) = (&gfx.shared, if away { Island::Cpu } else { Island::Memory });
    let from = places(st, gfx, ctx, None).into_iter().find(|p| p.0 == i)?.1;
    let before: Arrangement = st.cfg.bar.arrangement();
    let ground = Ground::new(st, sh, *ctx, i);
    let at = from.center_point();
    let mut drag: Drag<Slot> = Drag::press(before.at(i)?, from, at, st.cfg.bar.edge_of(i));
    let to = if away { (ctx.w / 2.0 + 60.0, ctx.h * 0.25 + 30.0) } else { (ctx.w - 26.0, layout::free(st, *ctx).cy() + 4.0) };
    let h = drag.moved(to, ground.sizes, &ground.around(), |_| Slot::In { row: 1, after: None })?;
    st.cfg.bar.set_arrangement(before.with(i, h.at));
    st.arranging.as_mut()?.taken = Some(Taken { i, home: Some(from), over: away });
    Some(Lifted { monitor: ctx.monitor, island: i, row: (!matches!(h.at, At::Free(_))).then_some(h.rect), lines: h.lines, leap: (0.0, 0.0) })
}
/// Where all of them are, each as a whole.
fn places(st: &State, gfx: &Rc<Gfx>, ctx: &mut Ctx, held: Option<Lifted>) -> Vec<(Island, Rect)> {
    let mut all = layout::islands(st, &gfx.shared, ctx, None);
    all.extend(layout::all_apart(st, &gfx.shared, *ctx, None, &Default::default()).0);
    if let Some((p, to)) = held.and_then(|h| Some((all.iter_mut().find(|p| p.0 == h.island)?, h.row?))) {
        p.1 = layout::held(st, *ctx, p.0, p.1, to);
    }
    all
}
/// The blurred screen under some glass. That is the one below our windows, which knows nothing of the shade.
fn backdrop(p: &Painter, soft: Option<&Pixels>, r: Rect, radius: f32, (w, h): (f32, f32)) {
    let Some(s) = soft else { return };
    let (kx, ky) = (s.w as f32 / w, s.h as f32 / h);
    let (cw, ch) = ((r.w * kx).ceil().max(1.0) as u32, (r.h * ky).ceil().max(1.0) as u32);
    let mut out = Vec::with_capacity((cw * ch * 4) as usize);
    for y in 0..ch {
        for x in 0..cw {
            let sx = ((r.x * kx) as i64 + x as i64).clamp(0, s.w as i64 - 1) as usize;
            let sy = ((r.y * ky) as i64 + y as i64).clamp(0, s.h as i64 - 1) as usize;
            let at = (sy * s.w as usize + sx) * 4;
            out.extend_from_slice(&s.bgra[at..at + 3]);
            out.push(255);
        }
    }
    p.image(&Bitmap::new(cw, ch, out), r, radius, 1.0);
}
