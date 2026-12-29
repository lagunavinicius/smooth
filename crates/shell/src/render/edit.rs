//! How arranging the islands on the whole screen could look. Only a picture, painted from a made-up state: nothing of it is in the
//! program yet, and the words are not in the language files. It can go again with this file and its two lines in `render.rs`.
//!
//! `edit`: nothing is held. `edit-drag`: an island is on its way, and the panel has made room.
use super::{glass, seam, view};
use crate::layout::{self, GAP, MARGIN};
use crate::state::*;
use crate::ui::*;
use crate::views::{self, bar};
use smooth_compose::{Bitmap, Gfx, Painter, Solid};
use smooth_core::color::Color;
use smooth_core::config::{Edge, Island};
use smooth_core::{rect, Rect};
use smooth_platform::image::{self, Pixels};
use std::rc::Rc;
use windows::core::Result;

const EYE: char = '\u{E7B3}';
const UNDO: char = '\u{E7A7}';
const REDO: char = '\u{E7A6}';
const MOVE: char = '\u{E7C2}';

/// How dark the screen gets, so that the islands stand out from it.
const DIM: f32 = 0.45;
const TAG: f32 = 26.0;
/// How far the frame of an island is from it. Neighbours have theirs side by side.
const FRAME: f32 = 3.0;

/// The accent as it can be seen on a darkened screen, in either theme.
fn ink(st: &State) -> Color {
    st.black.accent.mix(Color::WHITE, 0.2)
}

struct Piece {
    i: Island,
    r: Rect,
    held: bool,
}

pub fn paint(gfx: &Rc<Gfx>, st: &mut State, name: &str, wall: Option<&str>, (w, h): (f32, f32), scale: f32) -> Result<(u32, u32, Vec<u8>)> {
    let drag = name == "edit-drag";
    (st.code, st.toast) = (None, None);
    let st = &*st;
    let sharp = wall.and_then(|f| image::load(f, 4096).ok());
    // What the glass shows: the darkened screen, blurred.
    let soft = wall.and_then(|f| image::load(f, 960).ok()).map(|mut p| {
        p.blur(18);
        p
    });
    let sharp = sharp.map(|p| Bitmap::new(p.w, p.h, p.bgra));
    let ctx = Ctx { apps: 8, monitor: 1, w, h };
    let pieces = pieces(st, gfx, ctx, drag);
    let size = ((w * scale) as u32, (h * scale) as u32);
    let px = gfx.offscreen(size.0, size.1, scale, |p| {
        match &sharp {
            Some(b) => p.image(b, p.area(), 0.0, 1.0),
            None => p.fill_gradient(p.area(), 0.0, &[(0.0, smooth_core::color::rgb(0x3a4a7a)), (1.0, smooth_core::color::rgb(0xb0688c))], true),
        }
        p.fill(p.area(), 0.0, Color::BLACK.alpha(DIM));
        grid(p, w, h);
        rows(p, st, &pieces, w, h);
        if drag {
            // Where it was taken from, and the lines that have caught it.
            let from = pieces.iter().find(|x| x.held).map(|x| home(x.r, w));
            from.iter().for_each(|r| dashes(p, *r, 23.0, Color::WHITE.alpha(0.4)));
            for x in pieces.iter().filter(|x| x.held) {
                p.fill(rect(x.r.right() - 0.5, 0.0, 1.0, h), 0.0, ink(st));
                p.fill(rect(0.0, x.r.cy() - 0.5, w, 1.0), 0.0, ink(st));
            }
        }
        for x in &pieces {
            lit(p, st, x, ctx, size, scale, soft.as_ref(), (w, h));
        }
        tags(p, st, &pieces, w, h);
        let s = if drag { (HINT, 52.0) } else { (PANEL, panel_height()) };
        let r = rect(((w - s.0) / 2.0).round(), ((h - s.1) / 2.0 - 12.0).round(), s.0, s.1);
        backdrop(p, soft.as_ref(), r, 28.0f32.min(s.1 / 2.0), (w, h));
        glass(p, st, r, 28.0f32.min(s.1 / 2.0));
        p.inner(r, |p| {
            let mut ui = Ui::new(p, st, ctx);
            if drag {
                hint(&mut ui);
            } else {
                panel(&mut ui);
            }
        });
    })?;
    Ok((size.0, size.1, px))
}

/// One row at each end and one in the middle, and some islands that stand on their own.
fn pieces(st: &State, gfx: &Rc<Gfx>, ctx: Ctx, drag: bool) -> Vec<Piece> {
    use Island::*;
    let size = |i: Island| {
        let (w, h) = bar::size(st, &gfx.shared, ctx, i);
        (w, if i == Pill { bar::pill_height(st, ctx.monitor) } else { h })
    };
    let line = ctx.h - MARGIN - bar::PILL_H / 2.0;
    let mut all = vec![];
    let mut row = |islands: &[Island], from: &dyn Fn(f32) -> f32| {
        let mut x = from(islands.iter().map(|i| size(*i).0).sum::<f32>() + GAP * (islands.len() - 1) as f32).round();
        for i in islands {
            let (w, h) = size(*i);
            all.push(Piece { i: *i, r: rect(x, line - h / 2.0, w, h), held: false });
            x += w + GAP;
        }
    };
    row(&[Apps], &|_| MARGIN);
    row(&[Pill], &|w| (ctx.w - w) / 2.0);
    row(&[Disk, Ai, Status, ShowDesktop], &|w| ctx.w - MARGIN - w);
    let mut free = |i: Island, at: &dyn Fn((f32, f32)) -> (f32, f32), held| {
        let s = size(i);
        let (x, y) = at(s);
        all.push(Piece { i, r: rect(x.round(), y.round(), s.0, s.1), held });
    };
    free(Music, &|s| ((ctx.w - s.0) / 2.0, 0.0), false);
    free(Cpu, &|s| (ctx.w - MARGIN - s.0, MARGIN), false);
    if drag {
        // Against the right margin, with its middle on the middle of the screen.
        free(Memory, &|s| (ctx.w - MARGIN - s.0, (ctx.h - s.1) / 2.0), true);
    } else {
        free(Memory, &|s| (ctx.w - MARGIN - s.0, MARGIN + s.1 + GAP), false);
    }
    free(Github, &|_| (MARGIN, MARGIN), false);
    all
}
/// Where the held one was before.
fn home(r: Rect, w: f32) -> Rect {
    rect(w - MARGIN - r.w, MARGIN + r.h + GAP, r.w, r.h)
}

/// Lines from the middle outwards, so that the middle is one of them on every screen.
fn grid(p: &Painter, w: f32, h: f32) {
    const STEP: f32 = 60.0;
    let shade = |n: i32| Color::WHITE.alpha(if n == 0 { 0.16 } else { 0.055 });
    let reach = |len: f32| (len / 2.0 / STEP) as i32;
    for n in -reach(w)..=reach(w) {
        p.fill(rect((w / 2.0 + n as f32 * STEP).floor(), 0.0, 1.0, h), 0.0, shade(n));
    }
    for n in -reach(h)..=reach(h) {
        p.fill(rect(0.0, (h / 2.0 + n as f32 * STEP).floor(), w, 1.0), 0.0, shade(n));
    }
}
/// The places of the three rows, also where they are empty.
fn rows(p: &Painter, st: &State, pieces: &[Piece], w: f32, h: f32) {
    let third = (w - 2.0 * GAP) / 3.0;
    for (n, name) in ["Esquerda", "Meio", "Direita"].into_iter().enumerate() {
        let r = rect(n as f32 * (third + GAP), h - layout::strip(st), third, layout::strip(st) + 24.0).inset(1.0, 0.0);
        p.fill(r, 18.0, Color::WHITE.alpha(0.07));
        dashes(p, r, 18.0, Color::WHITE.alpha(0.26));
        // Beside the islands that are there, if they leave room.
        let (at, align) = match n {
            0 => (rect(r.right() - 86.0, h - layout::strip(st), 70.0, layout::strip(st)), smooth_compose::Align::Right),
            _ => (rect(r.x + 16.0, h - layout::strip(st), 70.0, layout::strip(st)), smooth_compose::Align::Left),
        };
        if pieces.iter().any(|x| x.r.x < at.right() && at.x < x.r.right() && x.r.bottom() > at.y) {
            continue;
        }
        p.text(name, at, Ui::style(12.5, 600, st.black.text.alpha(0.6), align));
    }
}
/// A broken line around something.
fn dashes(p: &Painter, r: Rect, radius: f32, ink: Color) {
    let q = radius.min(r.h / 2.0).min(r.w / 2.0);
    let along = |from: f32, to: f32, put: &dyn Fn(f32, f32)| {
        let n = ((to - from) / 10.0).round().max(1.0);
        let step = (to - from) / n;
        (0..n as i32).for_each(|i| put(from + step * (i as f32 + 0.25), step * 0.5));
    };
    along(r.x + q, r.right() - q, &|x, l| {
        p.fill(rect(x, r.y, l, 1.2), 0.0, ink);
        p.fill(rect(x, r.bottom() - 1.2, l, 1.2), 0.0, ink);
    });
    along(r.y + q, r.bottom() - q, &|y, l| {
        p.fill(rect(r.x, y, 1.2, l), 0.0, ink);
        p.fill(rect(r.right() - 1.2, y, 1.2, l), 0.0, ink);
    });
    for (x, y, from) in [(r.x + q, r.y + q, 0.75), (r.right() - q, r.y + q, 0.0), (r.right() - q, r.bottom() - q, 0.25), (r.x + q, r.bottom() - q, 0.5)] {
        for i in 0..3 {
            let a = from + (i as f32 + 0.25) / 12.0;
            p.arc(x, y, q - 0.6, 1.2, a, a + 0.5 / 12.0, ink);
        }
    }
}

/// The blurred screen under some glass.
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
            out.extend(s.bgra[at..at + 3].iter().map(|v| (*v as f32 * (1.0 - DIM)) as u8));
            out.push(255);
        }
    }
    p.image(&Bitmap::new(cw, ch, out), r, radius, 1.0);
}

/// An island as it is, with a frame around it that says that it can be taken.
#[allow(clippy::too_many_arguments)]
fn lit(p: &mut Painter, st: &State, x: &Piece, ctx: Ctx, size: (u32, u32), scale: f32, soft: Option<&Pixels>, screen: (f32, f32)) {
    let what = What::Island(x.i);
    let radius = views::radius(st, &what, (x.r.w, x.r.h));
    let accent = ink(st);
    if x.i == Island::Music {
        seam(p, size, st, x.r, radius, Edge::Top, true, [false; 2], scale, Some(Solid::Black));
        let r = rect(x.r.x - FRAME, -30.0, x.r.w + 2.0 * FRAME, x.r.bottom() + 30.0 + FRAME);
        p.stroke(r, radius + FRAME, 1.5, accent.alpha(0.8));
    } else {
        if x.held {
            p.fill(x.r.inset(-9.0, -9.0), radius + 9.0, accent.alpha(0.2));
        }
        backdrop(p, soft, x.r, radius, screen);
        glass(p, st, x.r, radius);
        p.stroke(x.r.inset(-FRAME, -FRAME), radius + FRAME, if x.held { 2.5 } else { 1.5 }, accent.alpha(if x.held { 1.0 } else { 0.8 }));
    }
    view(p, st, ctx, &what, x.r, 0.0);
}

/// The name of each island and its eye, on as many lines as they need. Who cannot be put away has none.
fn tags(p: &Painter, st: &State, pieces: &[Piece], w: f32, h: f32) {
    let c = st.black;
    let mut taken: Vec<Rect> = vec![];
    for x in pieces {
        let name = views::settings::island_name(x.i);
        let mark = if x.held {
            Some(MOVE)
        } else if x.i.fixed() {
            None
        } else {
            Some(EYE)
        };
        let long = p.measure(name, 12.5, 600) + 24.0 + if mark.is_some() { 21.0 } else { 0.0 };
        let below = x.r.cy() < h / 2.0;
        let at = |level: f32| {
            let gap = 14.0 + level * (TAG + 6.0);
            rect((x.r.cx() - long / 2.0).clamp(MARGIN, w - MARGIN - long).round(), if below { x.r.bottom() + gap } else { x.r.y - gap - TAG }, long, TAG)
        };
        // Those that stand one over the other have theirs at the side.
        let crowded = |r: Rect| taken.iter().any(|t| r.x < t.right() + 6.0 && t.x < r.right() + 6.0 && r.y < t.bottom() + 4.0 && t.y < r.bottom() + 4.0);
        let covers = |r: Rect| pieces.iter().any(|o| r.x < o.r.right() + 6.0 && o.r.x < r.right() + 6.0 && r.y < o.r.bottom() + 6.0 && o.r.y < r.bottom() + 6.0);
        let side = rect(x.r.x - long - 14.0, x.r.cy() - TAG / 2.0, long, TAG);
        let stacked = covers(at(0.0)) || below && x.r.right() > w - MARGIN - 1.0;
        let r = if stacked { side } else { (0..5).map(|n| at(n as f32)).find(|r| !crowded(*r)).unwrap_or(at(0.0)) };
        if !stacked {
            let (a, b) = if below { (x.r.bottom() + FRAME, r.y) } else { (r.bottom(), x.r.y - FRAME) };
            p.fill(rect(x.r.cx() - 0.75, a, 1.5, b - a), 0.0, ink(st).alpha(0.8));
        }
        let (back, ink) = if x.held { (ink(st), st.black.on_accent) } else { (Color::BLACK.alpha(0.72), c.text) };
        p.fill(r, TAG / 2.0, back);
        if !x.held {
            p.stroke(r, TAG / 2.0, 1.0, c.rim.0);
        }
        let mut a = r.inset(12.0, 0.0);
        if let Some(gl) = mark {
            p.icon(gl, a.cut_left(15.0), 14.0, if x.held { ink } else { c.dim });
            a.cut_left(6.0);
        }
        p.text(name, a, Ui::style(12.5, 600, ink, smooth_compose::Align::Left));
        taken.push(r);
    }
}

const PANEL: f32 = 560.0;
const HINT: f32 = 384.0;
const PAD: f32 = 26.0;
const AWAY: [Island; 5] = [Island::Network, Island::Batteries, Island::ScreenTime, Island::Wallpaper, Island::Tray];
fn panel_height() -> f32 {
    PAD + 36.0 + 34.0 + 26.0 + 42.0 + 20.0 + 26.0 + 3.0 * 50.0 + 14.0 + 62.0 + 20.0 + 40.0 + PAD
}
fn panel(ui: &mut Ui) {
    let c = ui.c;
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut head = a.cut_top(36.0);
    // Nothing has been undone yet.
    ui.p.icon(REDO, head.cut_right(34.0), 15.0, c.faint);
    ui.p.fill(head.cut_right(34.0).center(34.0, 34.0), 17.0, c.track);
    ui.p.icon(UNDO, rect(head.right(), head.y, 34.0, 36.0), 15.0, c.text);
    ui.text("Organizar as ilhas", head, 21.0, 600, c.text);
    ui.para("Arraste para onde quiser. Perto das bordas, do meio e de outras ilhas, elas encaixam.", a.cut_top(34.0).inset(0.0, 2.0), 13.0, c.dim);

    ui.text("Modos prontos", a.cut_top(26.0), 12.5, 600, c.dim);
    ui.segments(a.cut_top(42.0), &[("Completo".into(), true, Act::None), ("Resumido".into(), false, Act::None), ("Tela limpa".into(), false, Act::None)]);
    a.cut_top(20.0);

    let top = a.cut_top(26.0);
    ui.text("Guardadas", top, 12.5, 600, c.dim);
    ui.right("Arraste para a tela ou toque no olho", top, 12.0, 400, c.faint);
    for two in AWAY.chunks(2) {
        for (i, cell) in two.iter().zip(a.cut_top(50.0).columns(2, 8.0)) {
            let r = cell.inset(0.0, 3.0);
            ui.p.fill(r, 14.0, c.card);
            let mut q = r.inset(13.0, 0.0);
            ui.p.icon(views::island::glyph(*i), q.cut_left(17.0), 15.0, c.dim);
            q.cut_left(9.0);
            ui.p.icon(g::HIDE, q.cut_right(16.0), 14.0, c.faint);
            ui.text(views::settings::island_name(*i), q, 12.5, 400, c.text);
        }
    }
    a.cut_top(14.0);

    let r = a.cut_top(62.0).inset(0.0, 3.0);
    ui.card(r);
    let q = r.inset(16.0, 0.0);
    ui.p.icon(g::LOCK, rect(q.x, q.y, 18.0, q.h), 16.0, c.dim);
    ui.text("Travar ilhas", rect(q.x + 31.0, q.y + 9.0, q.w - 90.0, 20.0), 13.5, 400, c.text);
    ui.text("Fora desta tela, nenhuma sai do lugar por acidente", rect(q.x + 31.0, q.y + 29.0, q.w - 90.0, 18.0), 12.0, 400, c.faint);
    ui.toggle(r, 16.0, 16.0, false, "Travar ilhas", Act::None);
    a.cut_top(20.0);

    let mut foot = a.cut_top(40.0);
    ui.button(foot.cut_right(112.0), None, "Salvar", Kind::Primary, Act::None);
    foot.cut_right(8.0);
    ui.button(foot.cut_right(112.0), None, "Cancelar", Kind::Normal, Act::None);
    let w = ui.p.measure("Restaurar o padrão", 13.0, 600) + 34.0;
    ui.button(foot.cut_left(w), Some(g::REFRESH), "Restaurar o padrão", Kind::Quiet, Act::None);
}
/// All that is left of the panel while something is held.
fn hint(ui: &mut Ui) {
    let c = ui.c;
    let mut a = ui.p.area().inset(20.0, 0.0);
    ui.p.icon(MOVE, a.cut_left(18.0), 15.0, c.accent);
    a.cut_left(10.0);
    let (here, back) = ("Solte para encaixar aqui", "volta para o lugar");
    ui.right(back, a, 13.0, 400, c.dim);
    a.cut_right(ui.p.measure(back, 13.0, 400) + 9.0);
    let k = a.cut_right(34.0).center(34.0, 22.0);
    ui.p.fill(k, 7.0, c.track);
    ui.center("Esc", k, 11.5, 600, c.text);
    ui.text(here, a, 13.5, 600, c.text);
}
