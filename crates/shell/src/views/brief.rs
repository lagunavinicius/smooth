//! What is left of an island at the edge of the screen when it is told to be a summary: the one thing that matters of it.
use super::bar::*;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::config::{AtRest, DiskShows, GpuShows, Island, Symbol};
use smooth_core::date::{minutes, Date};
use smooth_core::i18n::{span, tr};
use smooth_core::stand;
use smooth_platform::stats::Gpu;

/// What a number needs more when it is below its sign: from one side to the other then.
const WIDER: f32 = 8.0;
/// How thick it is: how high, or how wide where it stands upright.
fn thick(st: &State, i: Island) -> f32 {
    let h = if st.cfg.bar.black(i) { stand::BRIEF_BLACK } else { stand::BRIEF };
    h + if upright(st, i) { WIDER } else { 0.0 }
}
/// At the side of the screen it is one above the other, as the whole island is there.
fn upright(st: &State, i: Island) -> bool {
    st.cfg.bar.is_apart(i) && st.cfg.bar.edge_of(i).upright()
}
/// How long a title may get.
const TITLE: f32 = 140.0;

pub fn size(st: &State, sh: &Shared, ctx: Ctx, i: Island) -> (f32, f32) {
    let mut f = Flow { ui: None, sh, c: st.pal, x: 0.0, h: thick(st, i), down: upright(st, i) };
    island(&mut f, st, ctx, i);
    f.size()
}

pub fn draw(ui: &mut Ui, i: Island) {
    let (st, ctx, c) = (ui.st, ui.ctx, ui.c);
    whole_button(ui, i);
    let sh = ui.p.shared();
    island(&mut Flow { ui: Some(ui), sh, c, x: 0.0, h: thick(st, i), down: upright(st, i) }, st, ctx, i);
}

fn island(f: &mut Flow, st: &State, ctx: Ctx, i: Island) {
    let c = f.c;
    let end = if f.down { 9.0 } else { 12.0 };
    f.gap(end);
    match i {
        Island::Pill => pill(f, st, ctx.monitor),
        Island::Music => song(f, st),
        Island::Status => {
            if let Some(w) = st.weather.as_ref().filter(|_| st.cfg.status.shows(Symbol::Weather)) {
                f.text(sky_glyph(w.sky, w.day), 12.0, 400, c.text);
                f.step(4.0);
                f.text(&degrees(st, w.temp), 12.0, 600, c.text);
                f.gap(if f.down { 6.0 } else { 10.0 });
            }
            if f.down {
                return clock(f, st, end);
            }
            f.sized(&st.clock(minutes(st.now)), &st.clock(20 * 60), 12.5, 600, c.text);
        }
        Island::Apps => match st.apps_on(ctx.monitor).into_iter().find(|t| st.alert(t)) {
            Some(t) => {
                let id = t.id.clone();
                f.add(18.0, |ui, r| ui.picture(&IconRef::App(id), r.center(18.0, 18.0)));
                f.gap(if f.down { 4.0 } else { 6.0 });
                f.add(6.0, |ui, r| ui.p.circle(r.cx(), r.cy(), 3.0, c.warn));
            }
            None => {
                let open = st.apps_on(ctx.monitor).iter().filter(|t| !t.windows.is_empty()).count();
                glyph(f, g::APPS, c.dim);
                f.sized(&open.to_string(), "8", 12.0, 600, c.text);
            }
        },
        Island::Memory => {
            let s = &st.stats;
            glyph(f, g::MEMORY, c.dim);
            load(f, part(s.mem_used, s.mem_total));
        }
        Island::Cpu => {
            glyph(f, g::CPU, c.dim);
            load(f, st.stats.cpu);
        }
        Island::Gpu => {
            glyph(f, g::CARD, c.dim);
            match gpu(st) {
                (Some(g), GpuShows::Memory) => load(f, part(g.used, g.total)),
                (Some(Gpu { celsius: Some(t), .. }), GpuShows::Temperature) => f.sized(&temperature(st, *t), &temperature(st, 88.0), 12.0, 600, c.text),
                (Some(g), _) => load(f, g.load),
                (None, _) => f.text("–", 12.0, 600, c.dim),
            }
        }
        Island::Disk => {
            let d = disk(st).unwrap_or_default();
            glyph(f, g::DISK, c.dim);
            match st.cfg.bar.disk {
                DiskShows::Free => parts(f, &bytes(d.free), c.text),
                DiskShows::Activity => load(f, d.busy),
            }
        }
        Island::Network => {
            let s = &st.stats;
            let (arrow, v) = if s.up > s.down { ("↑", s.up) } else { ("↓", s.down) };
            f.text(arrow, 12.0, 600, c.accent);
            if f.down {
                parts(f, &speed(&st.cfg.bar, v), c.text);
                return f.gap(end);
            }
            f.gap(4.0);
            f.sized(&speed(&st.cfg.bar, v), &wide_speed(&st.cfg.bar), 12.0, 400, c.text);
        }
        Island::Batteries => {
            let all = st.device_batteries();
            // The one that has to be charged first. What is not connected now may have been charged since.
            match all.iter().filter(|d| d.percent.is_some()).min_by_key(|d| (!d.live, d.percent)).or(all.first()) {
                Some(d) => {
                    let col = peripheral_color(d, &c);
                    glyph(f, peripheral_glyph(d), col);
                    let level = device_level(d);
                    let parts: Vec<_> = if f.down { level.split(", ").collect() } else { vec![&level] };
                    parts.into_iter().for_each(|l| f.text(l, 12.0, 600, col));
                }
                None => f.icon(g::BATTERY[0], 14.0, c.dim),
            }
        }
        Island::Ai => match on_bar(st).flat_map(|x| x.1).max_by(|a, b| a.used.total_cmp(&b.used)) {
            Some(w) => {
                let (v, cfg) = (w.used / 100.0, &st.cfg.ai);
                f.add(15.0, |ui, r| ui.p.ring(r.cx(), r.cy(), 6.2, 2.4, cfg.shown(v), load_color(&c, v), load_track(&c, v)));
                f.gap(if f.down { 3.0 } else { 6.0 });
                f.sized(&percent(cfg.shown(v)), &percent(0.88), 12.0, 600, c.text);
            }
            // Somebody may only pay by use.
            None => match on_bar(st).find_map(|(p, _)| p.balance.as_ref()) {
                Some(b) => {
                    glyph(f, g::BOLT, c.dim);
                    f.text(&b.text(), 12.0, 600, if b.amount > 0.0 { c.text } else { c.bad });
                }
                None => f.icon(g::BOLT, 13.0, c.dim),
            },
        },
        Island::Github => {
            let day = Date::of(st.now);
            glyph(f, g::CODE, c.dim);
            f.text(&st.github.iter().find(|d| d.0 == day).map_or(0, |d| d.2).to_string(), 12.0, 600, c.text);
        }
        Island::ScreenTime => {
            glyph(f, g::CLOCK, c.dim);
            parts(f, &span(st.screen.total(Date::of(st.now))), c.text);
        }
        Island::Notifications => super::notices::at_rest(f, st, true),
        Island::Call => super::call::at_rest(f, st, true),
        // These have none, and never ask for one.
        Island::Tray | Island::Wallpaper | Island::Desktops | Island::ShowDesktop => {}
    }
    f.gap(end);
}
/// The hours above the minutes, and whatever else there is of a time.
fn clock(f: &mut Flow, st: &State, end: f32) {
    let (time, c) = (st.clock(minutes(st.now)), f.c);
    for (n, part) in time.split([':', '.', ' ', '\u{202f}', '\u{a0}']).filter(|p| !p.is_empty()).enumerate() {
        let (size, weight, col) = if n < 2 { (14.0, 600, c.text) } else { (10.0, 400, c.dim) };
        f.sized(part, "", size, weight, col);
    }
    f.gap(end);
}
/// A number and its unit, which has a line of its own where they stand upright.
fn parts(f: &mut Flow, s: &str, col: smooth_core::color::Color) {
    if !f.down {
        return f.text(s, 12.0, 600, col);
    }
    for part in s.split([' ', '\u{202f}', '\u{a0}']) {
        let number = part.starts_with(|c: char| c.is_ascii_digit());
        f.text(part, if number { 12.0 } else { 10.0 }, if number { 600 } else { 400 }, if number { col } else { f.c.dim });
    }
}

fn glyph(f: &mut Flow, glyph: char, col: smooth_core::color::Color) {
    f.icon(glyph, 13.0, col);
    f.step(5.0);
}
fn load(f: &mut Flow, v: f32) {
    let col = if v > 0.8 { load_color(&f.c, v) } else { f.c.text };
    f.sized(&percent(v), &percent(0.88), 12.0, 600, col);
}
/// As much of it as there is room for. That is none where it stands upright, and what they are about has a sign.
fn words(f: &mut Flow, s: &str) {
    if f.down {
        return;
    }
    let (w, c) = (f.sh.measure(s, 12.0, 600, None).0.ceil() + 1.0, f.c);
    f.add(w.min(TITLE), |ui, r| ui.text(s, r, 12.0, 600, c.text));
}

fn song(f: &mut Flow, st: &State) {
    let Some(t) = &st.track else { return };
    let line = f.c.track;
    f.add(18.0, |ui, r| {
        let r = r.center(18.0, 18.0);
        match &st.cover {
            Some(k) => {
                ui.p.image(&k.1, r, 5.0, 1.0);
                ui.p.stroke(r, 5.0, 1.0, line);
            }
            None => ui.picture(&IconRef::App(t.app.clone()), r),
        }
    });
    if f.down {
        return;
    }
    f.gap(7.0);
    words(f, &t.title);
}

fn pill(f: &mut Flow, st: &State, monitor: isize) {
    let c = f.c;
    match st.pill(monitor) {
        Pill::Idle => match (st.cfg.pill.at_rest, &st.weather) {
            (AtRest::Weather, Some(w)) => {
                f.text(sky_glyph(w.sky, w.day), 13.0, 400, c.text);
                f.step(5.0);
                f.text(&degrees(st, w.temp), 12.0, 600, c.text);
            }
            (AtRest::Date | AtRest::Weather, _) if f.down => {
                let day = Date::of(st.now);
                f.text(smooth_core::i18n::weekday_alone(day.weekday()), 10.0, 400, c.dim);
                f.text(&st.day_number(day), 14.0, 600, c.text);
            }
            (AtRest::Date | AtRest::Weather, _) => words(f, &resting(st)),
            (AtRest::Words, _) if !f.down && !st.cfg.pill.words.trim().is_empty() => words(f, &resting(st)),
            _ => f.add(10.0, |ui, r| ui.p.circle(r.cx(), r.cy(), 3.5, c.accent)),
        },
        Pill::Media => song(f, st),
        Pill::Agents => {
            let list = st.busy_agents();
            let waits = list.iter().any(|a| a.phase.waits());
            glyph(f, g::CODE, if waits { c.warn } else { c.dim });
            f.text(&list.len().to_string(), 12.0, 600, if waits { c.warn } else { c.text });
        }
        Pill::Timer => {
            let Some(t) = &st.timer else { return };
            glyph(f, if t.focus { g::FOCUS } else { g::TIMER }, if t.paused.is_some() { c.dim } else { c.accent });
            let (time, _) = t.shown();
            f.sized(&time, &t.widest(), 12.5, 600, c.text);
        }
        Pill::Next(start, _) => {
            let min = (start - st.now + 59) / 60;
            glyph(f, g::CALENDAR, c.accent);
            if f.down && min > 0 {
                return parts(f, &format!("{min} {}", tr("min")), c.text);
            }
            f.text(&if min > 0 { tr("in {}").replace("{}", &format!("{min} {}", tr("min"))) } else { tr("now").to_string() }, 12.0, 600, c.text);
        }
        Pill::Making => {
            let Some(m) = st.at_work() else { return };
            glyph(f, super::drop::glyph(m.offer), c.accent);
            words(f, &m.from);
        }
        Pill::Volume => {
            glyph(f, volume_glyph(st), c.text);
            f.sized(&percent(if st.sound.muted { 0.0 } else { st.sound.volume }), &percent(1.0), 12.0, 600, c.text);
        }
        Pill::Light => {
            let Some((v, _)) = st.light else { return };
            glyph(f, g::SUN, c.text);
            f.sized(&percent(v), &percent(1.0), 12.0, 600, c.text);
        }
        Pill::Keyboard => {
            let Some(l) = st.keyboard.layout() else { return };
            glyph(f, g::KEYBOARD, c.dim);
            words(f, &l.name);
        }
        Pill::Hint => {
            let Some(Hint { glyph: sign, what, how, .. }) = &st.hint else { return };
            glyph(f, *sign, c.dim);
            words(f, if how.is_empty() { what } else { how });
        }
        // These come out by themselves. This is only for the moment in which they go back.
        Pill::Toast => f.icon(g::BELL, 14.0, c.text),
        Pill::Prompt => f.icon(g::SHIELD, 14.0, c.warn),
        Pill::Shot => f.icon(g::PICTURE, 14.0, c.text),
        Pill::Code => f.icon(g::KEY, 14.0, c.text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn at_the_side_a_summary_is_narrower_than_its_island_and_not_much_longer() {
        use smooth_core::config::{Edge, MusicColor};
        use smooth_core::place::{Anchor, Place};
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let ctx = Ctx { apps: 0, monitor: 0, w: 1280.0, h: 800.0 };
        st.track = Some(crate::state::tests::song(true));
        for (&i, color) in Island::ALL.iter().filter(|i| stand::has_summary(**i)).flat_map(|i| MusicColor::ALL.iter().map(move |c| (i, *c))) {
            (st.cfg.bar.music_color, st.cfg.bar.places) = (color, [(i, Place { anchor: Anchor::Left, x: 0.0, y: 0.0 })].into());
            assert_eq!(st.cfg.bar.edge_of(i), Edge::Left);
            let (brief, whole) = (size(&st, &sh, ctx, i), super::super::bar::size(&st, &sh, ctx, i));
            assert!(brief.0 < whole.0 && whole.0 <= PILL_H && brief.1 >= 24.0 && brief.1 <= whole.1.max(75.0), "{i:?} {brief:?} {whole:?}");
        }
    }
    #[test]
    fn a_summary_is_shorter_than_its_island() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let ctx = Ctx { apps: 0, monitor: 0, w: 1280.0, h: 800.0 };
        st.track = Some(crate::state::tests::song(true));
        for &i in Island::ALL.iter().filter(|i| stand::has_summary(**i)) {
            let (brief, whole) = (size(&st, &sh, ctx, i), super::super::bar::size(&st, &sh, ctx, i));
            // Some have nothing to show yet, and are not much more than their frame.
            assert!(brief.0 > 30.0 && brief.0 <= whole.0.max(70.0) && brief.1 < whole.1, "{i:?} {brief:?} {whole:?}");
        }
    }
}
