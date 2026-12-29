//! What can be done with files that are being dragged over the pill.
use crate::layout::MARGIN;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::config::{Edge, Island};
use smooth_core::drops::{Offer, SMALLER};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

const PAD: f32 = 10.0;
const GAP: f32 = 8.0;
const TILE: (f32, f32) = (96.0, 84.0);
const KEEP: f32 = 60.0;

fn others(st: &State) -> usize {
    st.offers.iter().filter(|o| **o != Offer::Keep).count().max(1)
}
/// Never narrower than the pill is or was: files over its end would suddenly be over the program behind it.
pub fn size(st: &State, sh: &Shared, ctx: Ctx) -> (f32, f32) {
    let n = others(st) as f32;
    let w = (n * (TILE.0 + GAP) - GAP + 2.0 * PAD)
        .max(240.0)
        // A little more, since both are put on whole pixels.
        .max(st.reach.max(super::bar::size(st, sh, ctx, Island::Pill).0) + 2.0);
    (w.min(ctx.w - 2.0 * MARGIN), PAD + TILE.1 + GAP + KEEP + PAD)
}

/// Keeping is where the pill was, so whoever drops files there without looking gets what they always got.
pub fn draw(ui: &mut Ui) {
    let st = ui.st;
    let mut a = ui.p.area().inset(PAD, PAD);
    let low = st.cfg.bar.place_of(Island::Pill).map_or(st.cfg.bar.edge, |p| p.side()) == Edge::Bottom;
    let keep = if low { a.cut_bottom(KEEP) } else { a.cut_top(KEEP) };
    let row = if low { rect(a.x, a.y, a.w, TILE.1) } else { rect(a.x, a.y + GAP, a.w, TILE.1) };

    let on = tile(ui, Offer::Keep, keep);
    let (name, sub) = words(Offer::Keep);
    let w = ui.p.measure(name, 13.5, 600).max(ui.p.measure(&sub, 11.5, 400)).ceil() + 2.0;
    let mut r = keep.center((24.0 + 12.0 + w).min(keep.w - 24.0), 40.0);
    ui.p.icon(glyph(Offer::Keep), r.cut_left(24.0), 20.0, on);
    r.cut_left(12.0);
    ui.text(name, rect(r.x, r.y + 2.0, r.w, 19.0), 13.5, 600, ui.c.text);
    ui.text(&sub, rect(r.x, r.y + 21.0, r.w, 16.0), 11.5, 400, ui.c.dim);

    for (o, r) in st.offers.iter().filter(|o| **o != Offer::Keep).zip(row.columns(others(st), GAP)) {
        let on = tile(ui, *o, r);
        let (name, sub) = words(*o);
        ui.p.icon(glyph(*o), rect(r.x, r.y + 11.0, r.w, 24.0), 20.0, on);
        ui.center(name, rect(r.x + 4.0, r.y + 41.0, r.w - 8.0, 18.0), 13.0, 600, ui.c.text);
        ui.center(&sub, rect(r.x + 4.0, r.y + 59.0, r.w - 8.0, 16.0), 11.5, 400, ui.c.dim);
    }
}
/// The ground of an offer. Returns the colour of its sign.
fn tile(ui: &mut Ui, o: Offer, r: Rect) -> smooth_core::color::Color {
    let c = ui.c;
    let on = ui.st.over == o;
    ui.p.fill(r, 18.0, if on { c.accent.alpha(0.16) } else { c.card });
    if on {
        ui.out.ring = Some((r, 18.0));
    }
    let (name, sub) = words(o);
    let s = ui.spot(r, name, 18.0, Act::Offer(o));
    s.role = Role::Radio(on);
    s.detail = sub;
    if on {
        c.accent
    } else {
        c.dim
    }
}

pub fn glyph(o: Offer) -> char {
    match o {
        Offer::Keep => g::STASH,
        Offer::Zip => g::ZIP,
        Offer::Png | Offer::Jpg => g::PICTURE,
        Offer::Smaller => g::SHRINK,
    }
}
/// What an offer is called, and a word more.
pub fn words(o: Offer) -> (&'static str, String) {
    match o {
        Offer::Keep => (tr("Stash"), tr("Keep for later").into()),
        Offer::Zip => ("ZIP", tr("One file").into()),
        Offer::Png => ("PNG", tr("Convert").into()),
        Offer::Jpg => ("JPG", tr("Convert").into()),
        Offer::Smaller => (tr("Smaller"), format!("{SMALLER} px")),
    }
}
