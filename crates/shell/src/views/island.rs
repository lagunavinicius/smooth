//! What can be chosen for one island, written down once. Its page in the settings shows it, and so does the menu of a
//! right-click, so the two cannot offer different things.
use crate::state::*;
use crate::ui::g;
use smooth_core::config::{AppsOn, Bar, Config, DiskShows, Edge, Island, MusicColor, Zone};
use smooth_core::i18n::tr;
use smooth_core::stand::{has_summary, Rest};
use smooth_core::tasks::Aside;
use std::rc::Rc;

/// One thing that can be chosen. How it looks is up to whoever shows it.
pub enum Row {
    /// Whether the island is there at all. `off`: what taking it away is called.
    There {
        title: &'static str,
        sub: &'static str,
        on: bool,
        off: &'static str,
        act: Act,
    },
    /// Those that belong to a part can become many.
    Switch {
        part: Option<Part>,
        title: String,
        sub: &'static str,
        on: bool,
        act: Act,
    },
    /// One out of a few.
    Pick {
        part: Part,
        sub: &'static str,
        items: Vec<(&'static str, bool, Act)>,
    },
    /// `value` from 0 to 1, and what that is in words.
    Slide {
        title: &'static str,
        value: f32,
        shown: String,
        slide: Slide,
    },
    /// Something that is done with one click. Those that belong to a part can become many.
    Do {
        part: Option<Part>,
        title: String,
        sub: &'static str,
        label: &'static str,
        act: Act,
    },
    /// More about it is on another page of the settings.
    Lead {
        page: Page,
        sub: &'static str,
    },
    Note(&'static str),
    /// What the rows below it are about.
    Head(&'static str),
}

pub fn glyph(i: Island) -> char {
    match i {
        Island::Status => g::CLOCK,
        Island::Pill => g::HOME,
        Island::Apps => g::APPS,
        Island::Memory => g::MEMORY,
        Island::Cpu => g::CPU,
        Island::Disk => g::DISK,
        Island::Network => g::NETWORK,
        Island::Batteries => g::BATTERY[8],
        Island::Ai => g::BOLT,
        Island::Github => g::CODE,
        Island::ScreenTime => g::TIMER,
        Island::Wallpaper => g::PICTURE,
        Island::Tray => g::PIN,
        Island::ShowDesktop => g::SCREEN,
        Island::Music => g::MUSIC,
    }
}

/// What can be chosen for an island while nobody needs it, in words.
pub fn rests(i: Island) -> Vec<(Option<Rest>, &'static str)> {
    // The music has never had to do with the bar.
    let unset = if i == Island::Music { tr("A line over windows") } else { tr("As the bar does") };
    let mut v = vec![(None, unset), (Some(Rest::Full), tr("Always visible"))];
    if has_summary(i) {
        v.push((Some(Rest::Summary), tr("Summary")));
    }
    v.push((Some(Rest::Detail), tr("Only a detail")));
    v
}

/// How an island stands at the moment, in a few words.
pub fn state(bar: &Bar, i: Island) -> &'static str {
    match i {
        _ if !bar.has(i) => tr("Off"),
        Island::Tray if bar.tray_pins.is_empty() => tr("No icon is pinned"),
        _ => rests(i).into_iter().find(|r| r.0 == bar.rest_of(i)).map_or("", |r| r.1),
    }
}

fn set(f: impl Fn(&mut Config) + 'static) -> Act {
    Act::Set(Rc::new(f))
}

fn switch(title: &str, sub: &'static str, on: bool, f: impl Fn(&mut Config) + 'static) -> Row {
    Row::Switch { part: None, title: title.into(), sub, on, act: set(f) }
}

/// The apps with windows that ask to be left out, each with a switch for showing them all the same.
fn left_out(st: &State) -> Vec<Row> {
    let shown = &st.cfg.bar.always_show;
    // Those that were chosen stay in the list while they are closed, or they could not be switched off.
    let closed = shown.iter().filter(|id| !st.left_out.iter().any(|a| a.0 == **id)).map(|id| (id, ""));
    let open = st.left_out.iter().map(|(id, why)| match why {
        Aside::Asked => (id, tr("Asks to be left out")),
        Aside::ClickThrough => (id, tr("Lets clicks through")),
    });
    let apps = open.chain(closed).map(|(id, sub)| {
        let (k, on) = (id.clone(), shown.contains(id));
        let act = set(move |c| if on { c.bar.always_show.retain(|x| *x != k) } else { c.bar.always_show.push(k.clone()) });
        Row::Switch { part: Some(Part::Always), title: st.app_name(id), sub, on, act }
    });
    let mut v: Vec<Row> = apps.collect();
    if !v.is_empty() {
        v.insert(0, Row::Head(part_name(Part::Always)));
        v.insert(1, Row::Note(tr("Windows of these apps stay out of the bar and Alt+Tab, as in Windows. Switch on the ones you miss.")));
    }
    v
}

/// Whether an island is there. The pill, the apps and the clock always are.
pub fn there(bar: &Bar, i: Island) -> Option<Row> {
    let on = bar.has(i);
    let act = set(move |c| c.bar.show(i, !on));
    match i {
        _ if i.fixed() => None,
        // No switch brings it to the edge where the bar is.
        Island::Music if bar.edge == Edge::Top => None,
        Island::Music => Some(Row::There { title: tr("Music at the top of the screen"), sub: tr("On an island of its own instead of in the pill"), on, off: tr("Show in the pill"), act }),
        _ => Some(Row::There { title: tr("Show this island"), sub: "", on, off: tr("Take off the bar"), act }),
    }
}

/// All that is about this island and no other. What would change nothing while it is off is left out.
pub fn rows(st: &State, i: Island) -> Vec<Row> {
    let bar = &st.cfg.bar;
    let mut v: Vec<Row> = there(bar, i).into_iter().collect();
    if let Some(now) = bar.zone(i) {
        let items = [(tr("Left"), Zone::Left), (tr("Middle"), Zone::Middle), (tr("Right"), Zone::Right)];
        let items = items.map(|(label, z)| (label, now == z, set(move |c| c.bar.put(i, Some(z)))));
        v.push(Row::Pick { part: Part::Place, sub: "", items: items.into() });
    }
    if bar.has(i) {
        let items = rests(i).into_iter().map(|(how, label)| {
            let act = set(move |c| {
                match how {
                    Some(how) => c.bar.rest.insert(i, how),
                    None => c.bar.rest.remove(&i),
                };
            });
            (label, bar.rest_of(i) == how, act)
        });
        v.push(Row::Pick { part: Part::Rest, sub: "", items: items.collect() });
        v.push(Row::Note(tr("Point at a summary or a detail and the island comes out. Under a window a summary becomes a detail.")));
    }
    match i {
        Island::Status => v.extend([Row::Lead { page: Page::Feeds, sub: tr("Weather") }, Row::Lead { page: Page::General, sub: tr("Clock") }]),
        Island::Pill => v.extend([
            switch(tr("Show new songs in the pill"), tr("For a moment, also while it shows something else"), st.cfg.home.new_songs, |c| c.home.new_songs ^= true),
            Row::Lead { page: Page::Home, sub: tr("What the pill opens") },
            Row::Lead { page: Page::Alerts, sub: tr("Show in the pill") },
        ]),
        Island::Apps => {
            if bar.all_screens {
                let items = [(tr("All"), AppsOn::Everywhere), (tr("All on main"), AppsOn::MainAndOwn), (tr("Only its own"), AppsOn::Own)];
                let items = items.map(|(label, on)| (label, bar.apps_on == on, set(move |c| c.bar.apps_on = on)));
                v.push(Row::Pick { part: Part::OpenApps, sub: tr("On the bar of each screen"), items: items.into() });
            }
            v.push(switch(tr("Middle-click to close an app"), tr("Closes all its windows instead of opening a new one"), bar.middle_click_closes, |c| c.bar.middle_click_closes ^= true));
            let value = (bar.icon_size - Bar::ICON_SIZE_MIN) / (Bar::ICON_SIZE_MAX - Bar::ICON_SIZE_MIN);
            v.push(Row::Slide { title: tr("App icon size"), value, shown: format!("{} px", bar.icon_size as u32), slide: Slide::IconSize });
            v.push(switch(tr("Magnify icons"), "", bar.magnify, |c| c.bar.magnify ^= true));
            v.push(switch(tr("Show names while pointing"), "", bar.labels, |c| c.bar.labels ^= true));
            v.push(switch(tr("Peek at windows"), tr("Shows a window whole while pointing at its preview"), bar.peek, |c| c.bar.peek ^= true));
            v.extend(bar.hidden_apps.iter().map(|id| {
                let gone = id.clone();
                let act = set(move |c| c.bar.hidden_apps.retain(|x| *x != gone));
                Row::Do { part: Some(Part::Hidden), title: st.app_name(id), sub: tr("Hidden from the bar"), label: tr("Show again"), act }
            }));
            v.extend(left_out(st));
        }
        Island::Disk if bar.has(i) => {
            let items = [(tr("Free space"), DiskShows::Free), (tr("Activity"), DiskShows::Activity)];
            let items = items.map(|(label, on)| (label, bar.disk == on, set(move |c| c.bar.disk = on)));
            v.push(Row::Pick { part: Part::Disk, sub: "", items: items.into() });
        }
        // Whoever pins one sees the island come, so this is there without it too.
        Island::Tray => {
            let sub = if bar.tray_pins.is_empty() { tr("There is nothing to see of this island until an icon is pinned") } else { "" };
            v.push(Row::Do { part: None, title: tr("Pin icons").into(), sub, label: tr("Choose"), act: Act::Open(What::Quick(Quick::Tray)) });
        }
        Island::Ai => v.push(Row::Lead { page: Page::Ai, sub: tr("How much to show") }),
        Island::Github => v.push(Row::Lead { page: Page::Feeds, sub: "GitHub" }),
        Island::Music => {
            if bar.edge == Edge::Top {
                v.push(Row::Note(tr("The bar is at the top, so the pill shows the music. With the bar at the bottom, the music can have an island of its own.")));
                v.push(Row::Lead { page: Page::Bar, sub: tr("Place on the screen") });
            }
            if bar.has(i) {
                let items = [(tr("Black"), MusicColor::Black), (tr("As the bar"), MusicColor::Bar)];
                let items = items.map(|(label, on)| (label, bar.music_color == on, set(move |c| c.bar.music_color = on)));
                v.push(Row::Pick { part: Part::Colour, sub: "", items: items.into() });
                v.push(switch(tr("Lyrics beside the player"), tr("Sends title, artist and length of each song to lrclib.net"), bar.lyrics, |c| c.bar.lyrics ^= true));
            }
            v.push(Row::Lead { page: Page::Look, sub: tr("Colour from the album cover") });
        }
        Island::Memory | Island::Cpu | Island::Disk | Island::Network | Island::Batteries | Island::ScreenTime | Island::Wallpaper | Island::ShowDesktop => {}
    }
    v
}

/// What a choice that opens by itself is called.
pub fn part_name(p: Part) -> &'static str {
    match p {
        Part::Place => tr("Place on the screen"),
        Part::Rest => tr("When not in use"),
        Part::Colour => tr("Colour"),
        Part::Disk => tr("On the disk island"),
        Part::OpenApps => tr("Open apps"),
        Part::Hidden => tr("Hidden from the bar"),
        Part::Always => tr("Always show"),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::views::engine::tests::state as fresh;

    /// Everything there is to choose, on both edges, with all islands and with none.
    pub fn cases() -> Vec<State> {
        let mut v = vec![];
        for (edge, on) in [(Edge::Bottom, true), (Edge::Bottom, false), (Edge::Top, true), (Edge::Top, false)] {
            let mut st = fresh();
            let bar = &mut st.cfg.bar;
            (bar.edge, bar.all_screens, bar.hidden_apps) = (edge, true, vec!["a".into(), "b".into()]);
            Island::ALL.iter().for_each(|i| bar.show(*i, on));
            // One of them is open, one is not, and one was never chosen.
            bar.always_show = vec!["c".into(), "d".into()];
            st.left_out = vec![("d".into(), Aside::Asked), ("e".into(), Aside::ClickThrough)];
            v.push(st);
        }
        v
    }
    /// What the settings are after each choice.
    pub fn after<'a>(cfg: &Config, acts: impl Iterator<Item = &'a Act>) -> Vec<Config> {
        let made = |a: &Act| {
            let Act::Set(f) = a else { return None };
            let mut c = cfg.clone();
            f(&mut c);
            Some(c)
        };
        acts.filter_map(made).collect()
    }
    pub fn acts<'a>(rows: &'a [Row]) -> Vec<&'a Act> {
        let of = |r: &'a Row| match r {
            Row::There { act, .. } | Row::Switch { act, .. } | Row::Do { act, .. } => vec![act],
            Row::Pick { items, .. } => items.iter().map(|i| &i.2).collect(),
            Row::Slide { .. } | Row::Lead { .. } | Row::Note(_) | Row::Head(_) => vec![],
        };
        rows.iter().flat_map(of).collect()
    }

    #[test]
    fn an_island_can_be_taken_away_and_brought_back() {
        for mut st in cases() {
            for &i in Island::ALL {
                let was = st.cfg.bar.has(i);
                let press = |st: &mut State| match there(&st.cfg.bar, i) {
                    Some(Row::There { on, act: Act::Set(f), .. }) => {
                        assert_eq!(on, st.cfg.bar.has(i));
                        f(&mut st.cfg);
                        true
                    }
                    _ => false,
                };
                let can = press(&mut st);
                assert_eq!(can, !(i.fixed() || i == Island::Music && st.cfg.bar.edge == Edge::Top), "{i:?}");
                assert_eq!(st.cfg.bar.has(i), was != can, "{i:?}");
                assert_eq!(state(&st.cfg.bar, i) == "Off", !st.cfg.bar.has(i));
                press(&mut st);
                assert_eq!(st.cfg.bar.has(i), was, "{i:?}");
                if !can && !i.fixed() {
                    assert!(rows(&st, i).iter().any(|r| matches!(r, Row::Note(_))), "nothing says why there is no switch");
                }
            }
        }
    }
    #[test]
    fn every_choice_of_a_rest_can_be_made_and_taken_back() {
        let mut st = cases().remove(0);
        for &i in Island::ALL {
            let count = rests(i).len();
            assert_eq!(count, if has_summary(i) { 4 } else { 3 }, "{i:?}");
            let items = |st: &State| rows(st, i).into_iter().find_map(|r| if let Row::Pick { part: Part::Rest, items, .. } = r { Some(items) } else { None }).unwrap();
            for n in (0..count).rev() {
                let Act::Set(f) = &items(&st)[n].2 else { panic!("{i:?}") };
                f(&mut st.cfg);
                assert_eq!(st.cfg.bar.rest_of(i), rests(i)[n].0);
                assert!(items(&st).iter().enumerate().all(|(k, x)| x.1 == (k == n)), "{i:?} {n}");
            }
        }
        assert!(st.cfg.bar.rest.is_empty(), "nothing is left of a choice that was taken back");
    }
    /// The page of the bar had all of these before.
    #[test]
    fn no_choice_has_got_lost() {
        let st = cases().remove(0);
        let all: Vec<Row> = Island::ALL.iter().flat_map(|i| rows(&st, *i)).collect();
        let made = after(&st.cfg, acts(&all).into_iter());
        assert!(made.iter().any(|c| c.home.new_songs != st.cfg.home.new_songs));
        type Get = fn(&Bar) -> String;
        let old: [(&str, Get); 14] = [
            ("colour of the music", |b| format!("{:?}", b.music_color)),
            ("music at the top", |b| format!("{}", b.music_top)),
            ("lyrics", |b| format!("{}", b.lyrics)),
            ("open apps", |b| format!("{:?}", b.apps_on)),
            ("disk", |b| format!("{:?}", b.disk)),
            ("middle-click", |b| format!("{}", b.middle_click_closes)),
            ("magnify", |b| format!("{}", b.magnify)),
            ("names", |b| format!("{}", b.labels)),
            ("hidden apps", |b| format!("{:?}", b.hidden_apps)),
            ("windows shown whole", |b| format!("{}", b.peek)),
            ("windows left out", |b| format!("{:?}", b.always_show)),
            ("rest", |b| format!("{:?}", b.rest)),
            ("islands", |b| format!("{:?}", b.listed())),
            ("rows", |b| format!("{:?}{:?}{:?}", b.left, b.order, b.right)),
        ];
        for (name, get) in old {
            assert!(made.iter().any(|c| get(&c.bar) != get(&st.cfg.bar)), "{name}");
        }
        assert!(all.iter().any(|r| matches!(r, Row::Slide { slide: Slide::IconSize, .. })));
        assert!(all.iter().any(|r| matches!(r, Row::Do { act: Act::Open(What::Quick(Quick::Tray)), .. })));
    }
}
