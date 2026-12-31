//! What can be chosen for one island, written down once. Its page in the settings shows it, and so does the menu of a
//! right-click, so the two cannot offer different things.
use crate::spotify::{advice, Ask, Stage};
use crate::state::*;
use crate::ui::g;
use smooth_core::config::{
    AppsOn, AtRest, Bar, Config, DateShows, Desks, Detail, DiskShows, Edge, GpuShows, Island, Marks, Meters, MotionStyle, MusicColor, Percentage, Previews, Several, Shows, StartButton, Status,
    Symbol, Wheel, Zone,
};
use smooth_core::i18n::{percent, tr};
use smooth_core::notices::Shows as Reads;
use smooth_core::spotify::{Trouble, DASHBOARD, REDIRECT};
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
        sub: String,
        items: Vec<(String, bool, Act)>,
    },
    /// `value` from 0 to 1, and what that is in words.
    Slide {
        part: Option<Part>,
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
    /// Words of one's own. A menu has no room for these.
    Write {
        title: &'static str,
        sub: &'static str,
        /// Is that what is wrong with what is in it?
        warn: bool,
        field: Field,
        hint: String,
    },
    /// Something that is done with one click, and has to be explained first. A menu has no room for that.
    Only {
        title: &'static str,
        sub: &'static str,
        label: &'static str,
        act: Act,
    },
    Note(&'static str),
    /// What went wrong, and what to do about it.
    Warn(String),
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
        Island::Gpu => g::CARD,
        Island::Disk => g::DISK,
        Island::Network => g::NETWORK,
        Island::Batteries => g::BATTERY[8],
        Island::Ai => g::BOLT,
        Island::Github => g::CODE,
        Island::ScreenTime => g::TIMER,
        Island::Wallpaper => g::PICTURE,
        Island::Tray => g::PIN,
        Island::Desktops => g::TASK_VIEW,
        Island::ShowDesktop => g::SCREEN,
        Island::Music => g::MUSIC,
        Island::Notifications => g::BELL,
        Island::Call => g::CALL,
    }
}

/// What can be chosen for an island while nobody needs it, in words.
pub fn rests(bar: &Bar, i: Island) -> Vec<(Option<Rest>, &'static str)> {
    // The music has never had to do with the bar. Away from the edges it has nothing to become a line of, and stays.
    let hangs = bar.hangs(i).is_some();
    let unset = match i {
        Island::Music => hangs.then(|| tr("A line over windows")),
        // Unless told otherwise they are a detail, which is a choice of its own.
        Island::Notifications if bar.can_shrink(i) => None,
        // Nor would a call that leaves with the bar be of any use.
        Island::Call => None,
        _ => Some(tr("As the bar does")),
    };
    let mut v: Vec<_> = unset.map(|u| (None, u)).into_iter().chain([(Some(Rest::Full), tr("Always visible"))]).collect();
    if bar.can_shrink(i) {
        v.extend(has_summary(i).then(|| (Some(Rest::Summary), tr("Summary"))));
        v.extend(hangs.then(|| (Some(Rest::Detail), tr("Only a detail"))));
    }
    v
}
/// Which of them it is.
fn rest(bar: &Bar, i: Island) -> Option<Rest> {
    bar.rest_of(i).or((i == Island::Music && bar.hangs(i).is_none()).then_some(Rest::Full))
}

/// How an island stands at the moment, in a few words.
pub fn state(bar: &Bar, i: Island) -> &'static str {
    match i {
        _ if !bar.has(i) => tr("Off"),
        Island::Tray if !bar.has_tray() => tr("No icon is pinned"),
        _ => rests(bar, i).into_iter().find(|r| r.0 == rest(bar, i)).map_or("", |r| r.1),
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

/// What the island with the clock shows.
fn status(st: &State) -> Vec<Row> {
    let cfg = &st.cfg.status;
    let clock = cfg.shows(Symbol::Clock);
    let all = [
        (tr("Clock"), Symbol::Clock, true),
        (tr("Weather"), Symbol::Weather, st.cfg.weather.town.is_some()),
        (tr("Network"), Symbol::Network, true),
        (tr("Sound"), Symbol::Sound, true),
        (tr("Battery"), Symbol::Battery, st.battery.is_some()),
        (tr("Microphone in use"), Symbol::Microphone, true),
        (tr("Camera in use"), Symbol::Camera, true),
    ];
    let mut v = vec![Row::Head(part_name(Part::Symbols))];
    v.extend(all.into_iter().filter(|x| x.2).map(|(title, s, _)| {
        let on = cfg.shows(s);
        Row::Switch { part: Some(Part::Symbols), title: title.into(), sub: "", on, act: set(move |c| c.status.show(s, !on)) }
    }));
    if st.battery.is_some() && cfg.shows(Symbol::Battery) {
        let items = [(tr("Always"), Percentage::Always), (tr("When low"), Percentage::Low), (tr("Never"), Percentage::Never)];
        let items = items.map(|(label, how)| (label.to_string(), cfg.battery_percent == how, set(move |c| c.status.battery_percent = how)));
        let sub = tr("Low is {} or less").replace("{}", &super::bar::percent(Status::LOW as f32 / 100.0));
        v.push(Row::Pick { part: Part::Battery, sub, items: items.into() });
    }
    if st.net.bluetooth.is_some() {
        v.push(switch(tr("Batteries of devices"), tr("A small ring for each one that is connected over Bluetooth"), cfg.devices, |c| c.status.devices ^= true));
    }
    if !super::bar::opens_quick(st) {
        v.push(Row::Note(tr("Right-click the bar to open the quick settings.")));
    }
    v.push(Row::Head(tr("Date and time")));
    if clock {
        v.push(switch(tr("Show seconds"), "", cfg.seconds, |c| c.status.seconds ^= true));
    }
    let items = DateShows::ALL.iter().map(|&d| (date_name(st, d), cfg.date == d, set(move |c| c.status.date = d)));
    v.push(Row::Pick { part: Part::Date, sub: String::new(), items: items.collect() });
    if clock && cfg.date != DateShows::Off {
        v.push(switch(tr("Date below the time"), "", cfg.two_lines, |c| c.status.two_lines ^= true));
    }
    let items = [(tr("Home"), false), (tr("Calendar"), true)].map(|(label, how)| (label.to_string(), cfg.calendar == how, set(move |c| c.status.calendar = how)));
    v.push(Row::Pick { part: Part::Click, sub: String::new(), items: items.into() });
    v.push(Row::Head(tr("Keyboard")));
    let items = [(tr("Automatic"), Shows::Auto), (tr("Always"), Shows::Always), (tr("Never"), Shows::Never)];
    let items = items.map(|(label, how)| (label.to_string(), cfg.keyboard == how, set(move |c| c.status.keyboard = how)));
    v.push(Row::Pick { part: Part::Keyboard, sub: tr("Automatic: when there is more than one").into(), items: items.into() });
    if cfg.keyboard != Shows::Never {
        let act = set(|c| c.status.keyboard_pill ^= true);
        v.push(Row::Switch { part: Some(Part::Keyboard), title: tr("Name it in the pill").into(), sub: tr("For a moment, when the language changes"), on: cfg.keyboard_pill, act });
    }
    v
}

/// What the pill shows.
fn pill(st: &State) -> Vec<Row> {
    let cfg = &st.cfg.pill;
    let all = [
        (tr("Greeting"), AtRest::Greeting),
        (tr("Date"), AtRest::Date),
        (tr("Weather"), AtRest::Weather),
        (tr("Your own words"), AtRest::Words),
        (tr("Only a dot"), AtRest::Dot),
        (tr("Nothing"), AtRest::Nothing),
    ];
    let sub = if cfg.at_rest == AtRest::Nothing { tr("It comes back for music, timers and notifications") } else { tr("What it shows while nothing is going on") };
    let items = all.map(|(label, how)| (label.to_string(), cfg.at_rest == how, set(move |c| c.pill.at_rest = how)));
    let mut v = vec![Row::Pick { part: Part::AtRest, sub: sub.into(), items: items.into() }];
    match cfg.at_rest {
        AtRest::Words => v.push(Row::Write { title: tr("Your own words"), sub: tr("Without any, it greets you"), warn: false, field: Field::Words, hint: super::bar::greeting(st) }),
        AtRest::Weather if st.cfg.weather.town.is_none() => v.push(Row::Lead { page: Page::Feeds, sub: tr("Weather comes from Open-Meteo once you choose one") }),
        _ => {}
    }
    // On an island of its own the music has its choices there.
    let mut music = |title: &str, sub, on, f: fn(&mut Config)| v.push(Row::Switch { part: Some(Part::Music), title: title.into(), sub, on, act: set(f) });
    let here = !st.cfg.bar.music_apart();
    if here {
        music(tr("Music"), tr("What plays is listed below, so that you can leave it out"), cfg.music, |c| c.pill.music ^= true);
    }
    if here && cfg.music {
        music(tr("Keys for the music"), tr("Previous, pause and next while you point at the pill"), cfg.keys, |c| c.pill.keys ^= true);
        music(tr("How far the song is"), tr("A thin line at the bottom of the pill"), cfg.progress, |c| c.pill.progress ^= true);
        music(tr("The player on its own"), tr("A click on the music opens only the player instead of all of Home"), cfg.player, |c| c.pill.player ^= true);
        music(tr("Lyrics"), tr("Sends title, artist and length of each song to lrclib.net"), cfg.lyrics, |c| c.pill.lyrics ^= true);
        v.extend(players(st, Part::Music));
    }
    v.push(switch(tr("Show new songs in the pill"), tr("For a moment, also while it shows something else"), st.cfg.home.new_songs, |c| c.home.new_songs ^= true));
    if st.bright.is_some() {
        v.push(switch(tr("Brightness"), tr("The pill shows it instead of the Windows bubble"), cfg.brightness, |c| c.pill.brightness ^= true));
    }
    v.push(switch(tr("Small changes"), tr("Caps Lock, Num Lock and another sound output show for a moment"), cfg.changes, |c| c.pill.changes ^= true));
    v.extend([Row::Lead { page: Page::Home, sub: tr("What the pill opens") }, Row::Lead { page: Page::Alerts, sub: tr("Show in the pill") }]);
    v
}

/// A switch for each program that plays or was left out. It holds wherever the music is shown.
fn players(st: &State, part: Part) -> Vec<Row> {
    let quiet = &st.cfg.pill.quiet;
    let mut all: Vec<&String> = quiet.iter().chain(st.players.iter().map(|p| &p.app)).collect();
    all.sort();
    all.dedup();
    let row = |app: &String| {
        let (on, app) = (!quiet.contains(app), app.clone());
        let title = tr("Music from {}").replace("{}", &super::home::player_name(st, &app));
        Row::Switch { part: Some(part), title, sub: "", on, act: set(move |c| if on { c.pill.quiet.push(app.clone()) } else { c.pill.quiet.retain(|q| *q != app) }) }
    };
    all.into_iter().map(row).collect()
}

/// How much of a message can be read, for all apps and for those with a choice of their own.
fn messages(st: &State) -> Vec<Row> {
    let alerts = &st.cfg.alerts;
    let items = [(tr("Everything"), Reads::All), (tr("Only who it is from"), Reads::Sender)];
    let own = alerts.shows_of.iter().map(|(id, how)| {
        let k = id.clone();
        let sub = items.iter().find(|i| i.1 == *how).map_or("", |i| i.0);
        let act = set(move |c| {
            c.alerts.shows_of.remove(&k);
        });
        Row::Do { part: Some(Part::Message), title: st.app_name(id), sub, label: tr("Remove"), act }
    });
    let own: Vec<_> = own.collect();
    let items = items.map(|(label, how)| (label.to_string(), alerts.shows == how, set(move |c| c.alerts.shows = how)));
    let mut v = vec![Row::Pick { part: Part::Message, sub: tr("Right-click a message to choose it for one app").into(), items: items.into() }];
    v.extend(own);
    v
}

/// A way to show the date is called what it looks like today.
fn date_name(st: &State, d: DateShows) -> String {
    if d == DateShows::Off {
        tr("Off").into()
    } else {
        st.bar_date(d)
    }
}
/// Whether an island is there. The pill, the apps and the clock always are.
pub fn there(bar: &Bar, i: Island) -> Option<Row> {
    let on = bar.has(i);
    let act = set(move |c| c.bar.show(i, !on));
    match i {
        _ if i.fixed() => None,
        // No switch brings it to the edge where the bar is.
        Island::Music if bar.edge == Edge::Top && !bar.places.contains_key(&i) => None,
        Island::Music if !bar.places.contains_key(&i) => {
            Some(Row::There { title: tr("Music at the top of the screen"), sub: tr("On an island of its own instead of in the pill"), on, off: tr("Show in the pill"), act })
        }
        Island::Notifications => {
            let sub = tr("New ones come out here instead of in the pill");
            Some(Row::There { title: tr("Show this island"), sub, on, off: tr("Take off the bar"), act })
        }
        Island::Call => {
            let sub = tr("Only there during a call, with the buttons of its program");
            Some(Row::There { title: tr("Show this island"), sub, on, off: tr("Take off the bar"), act })
        }
        Island::Music => Some(Row::There { title: tr("Show this island"), sub: tr("On an island of its own instead of in the pill"), on, off: tr("Show in the pill"), act }),
        _ => Some(Row::There { title: tr("Show this island"), sub: "", on, off: tr("Take off the bar"), act }),
    }
}

/// All that is about this island and no other. What would change nothing while it is off is left out.
pub fn rows(st: &State, i: Island) -> Vec<Row> {
    let bar = &st.cfg.bar;
    let mut v: Vec<Row> = there(bar, i).into_iter().collect();
    let free = bar.places.contains_key(&i);
    if free && bar.has(i) {
        // The music has no place in the rows. Its own is at the top, or in the pill if the bar is there.
        let title = if i == Island::Music && bar.edge != Edge::Top { tr("Back to the top of the screen") } else { tr("Back to the bar") };
        let act = set(move |c| {
            c.bar.places.remove(&i);
        });
        v.push(Row::Do { part: None, title: title.into(), sub: tr("It stands where you dragged it"), label: tr("Put back"), act });
    }
    if let Some(now) = bar.zone(i) {
        let ends = match bar.edge.upright() {
            true => [tr("Top"), tr("Bottom")],
            // Where one reads from right to left, the first group is on the right.
            false if smooth_core::i18n::rtl() => [tr("Right"), tr("Left")],
            false => [tr("Left"), tr("Right")],
        };
        let items = [(ends[0], Zone::Left), (tr("Middle"), Zone::Middle), (ends[1], Zone::Right)];
        let items = items.map(|(label, z)| (label.to_string(), now == z && !free, set(move |c| c.bar.dock(i, z))));
        v.push(Row::Pick { part: Part::Place, sub: String::new(), items: items.into() });
    }
    if bar.has(i) && bar.beside(i) {
        let on = bar.turns(i);
        v.push(switch(tr("Upright at the side"), tr("What it says goes one below the other"), on, move |c| c.bar.set_turns(i, !on)));
    }
    if bar.has(i) {
        let items = rests(bar, i).into_iter().map(|(how, label)| {
            let act = set(move |c| {
                match how {
                    Some(how) if Rest::of(&Default::default(), i) != Some(how) => c.bar.rest.insert(i, how),
                    _ => c.bar.rest.remove(&i),
                };
            });
            (label.to_string(), rest(bar, i) == how, act)
        });
        let items: Vec<_> = items.collect();
        if items.len() > 1 {
            v.push(Row::Pick { part: Part::Rest, sub: String::new(), items });
        }
        v.push(Row::Note(if free && bar.hangs(i).is_none() {
            tr("Away from the edges there are no details. Point at a summary and the island comes out.")
        } else if bar.can_shrink(i) {
            tr("Point at a summary or a detail and the island comes out. Under a window a summary becomes a detail.")
        } else {
            tr("On a bar at the side of the screen an island is always whole. Drag it off the bar, and it can be a summary or a detail there too.")
        }));
    }
    match i {
        Island::Status => {
            v.extend(status(st));
            v.extend([Row::Lead { page: Page::Feeds, sub: tr("Weather") }, Row::Lead { page: Page::General, sub: tr("Clock") }]);
        }
        Island::Pill => v.extend(pill(st)),
        Island::Apps => {
            v.push(start_button(st));
            if bar.all_screens {
                let items = [(tr("Every app"), AppsOn::Everywhere), (tr("All on main"), AppsOn::MainAndOwn), (tr("Only its own"), AppsOn::Own)];
                let items = items.map(|(label, on)| (label.to_string(), bar.apps_on == on, set(move |c| c.bar.apps_on = on)));
                v.push(Row::Pick { part: Part::OpenApps, sub: tr("On the bar of each screen").into(), items: items.into() });
            }
            v.extend(apps(st));
            v.extend(left_out(st));
        }
        Island::Disk if bar.has(i) => {
            let items = [(tr("Free space"), DiskShows::Free), (tr("Activity"), DiskShows::Activity)];
            let items = items.map(|(label, on)| (label.to_string(), bar.disk == on, set(move |c| c.bar.disk = on)));
            v.push(Row::Pick { part: Part::Disk, sub: String::new(), items: items.into() });
            // Known since the island measures them.
            let all = &st.stats.disks;
            if all.len() > 1 {
                let (shown, together) = (bar.drives(all, |d| d.letter), bar.drive == Bar::ALL_DRIVES);
                let line = |to: String, label: String, on| (label, on, set(move |c| c.bar.drive = to.clone()));
                let mut items: Vec<_> = all.iter().map(|d| line(d.letter.into(), d.name(), !together && shown.contains(d))).collect();
                items.push(line(Bar::ALL_DRIVES.into(), tr("All together").into(), together));
                v.push(Row::Pick { part: Part::Drive, sub: String::new(), items });
            }
        }
        Island::Gpu if bar.has(i) => {
            let items = [(tr("Load"), GpuShows::Load), (tr("Video memory"), GpuShows::Memory), (tr("Temperature"), GpuShows::Temperature)];
            let items = items.map(|(label, on)| (label.to_string(), bar.gpu == on, set(move |c| c.bar.gpu = on)));
            // One that was chosen may only be asleep.
            let silent = bar.gpu == GpuShows::Temperature && bar.card.is_empty() && st.stats.gpus.first().is_some_and(|g| g.celsius.is_none());
            let sub = if silent { tr("This card does not tell its temperature") } else { "" };
            v.push(Row::Pick { part: Part::Gpu, sub: sub.into(), items: items.into() });
            let cards = st.cards();
            if cards.len() > 1 || !bar.card.is_empty() {
                let line = |to: &str, label: &str| {
                    let to = to.to_string();
                    (label.to_string(), bar.card == to, set(move |c| c.bar.card = to.clone()))
                };
                let mut items = vec![line("", tr("Automatic"))];
                items.extend(cards.iter().map(|c| line(c, c)));
                // Which ones there are is known since somebody looked at them.
                if !items.iter().any(|x| x.1) {
                    items.push(line(&bar.card, if cards.is_empty() { &bar.card } else { tr("Not connected") }));
                }
                v.push(Row::Pick { part: Part::Card, sub: String::new(), items });
            }
        }
        Island::Network if bar.has(i) => {
            let line = |id: &str, label: &str| {
                let to = id.to_string();
                (label.to_string(), bar.adapter == id, set(move |c| c.bar.adapter = to.clone()))
            };
            let mut items = vec![line("", tr("Automatic"))];
            items.extend(st.adapters.iter().map(|a| line(&a.id, &a.name)));
            // The names are known once somebody wants to choose, and before that from measuring. One that is gone stays chosen.
            if !items.iter().any(|x| x.1) {
                items.push(line(&bar.adapter, if st.stats.adapter.is_empty() { tr("Not connected") } else { &st.stats.adapter }));
            }
            v.push(Row::Pick { part: Part::Adapter, sub: String::new(), items });
            let items = [(format!("{}{}", tr("MB"), tr("/s")), false), (tr("Mbps").to_string(), true)];
            let items = items.map(|(label, bits)| (label, bar.bits == bits, set(move |c| c.bar.bits = bits)));
            v.push(Row::Pick { part: Part::Speeds, sub: String::new(), items: items.into() });
        }
        // Whoever pins one sees the island come, so this is there without it too.
        Island::Tray => {
            let sub = if !bar.has_tray() { tr("There is nothing to see of this island until an icon is pinned") } else { "" };
            v.push(Row::Do { part: None, title: tr("Pin icons").into(), sub, label: tr("Choose"), act: Act::Open(What::Quick(Quick::Tray)) });
            v.push(switch(tr("An arrow for the other tray icons"), tr("Opens them next to the bar instead of in quick settings"), bar.tray_arrow, |c| {
                c.bar.tray_arrow ^= true;
                if c.bar.tray_arrow {
                    c.bar.show(Island::Tray, true);
                }
            }));
        }
        Island::Desktops if bar.has(i) => {
            let items = [(tr("Dots"), Desks::Dots), (tr("Numbers"), Desks::Numbers)];
            let items = items.map(|(label, on)| (label.to_string(), bar.desktops == on, set(move |c| c.bar.desktops = on)));
            v.push(Row::Pick { part: Part::Desktops, sub: String::new(), items: items.into() });
        }
        Island::Ai => {
            if bar.has(i) {
                v.extend(limits(st));
            }
            v.push(Row::Lead { page: Page::Ai, sub: tr("Where the numbers come from") });
        }
        Island::Github => v.push(Row::Lead { page: Page::Feeds, sub: "GitHub" }),
        Island::Music => {
            if bar.edge == Edge::Top && !free {
                v.push(Row::Note(tr("The bar is at the top, so the pill shows the music. With the bar at the bottom, the music can have an island of its own.")));
                v.push(Row::Lead { page: Page::Bar, sub: tr("Place on the screen") });
            }
            if bar.has(i) {
                let items = [(tr("Black"), MusicColor::Black), (tr("As the bar"), MusicColor::Bar)];
                let items = items.map(|(label, on)| (label.to_string(), bar.music_color == on, set(move |c| c.bar.music_color = on)));
                v.push(Row::Pick { part: Part::Colour, sub: String::new(), items: items.into() });
                v.push(switch(tr("Lyrics beside the player"), tr("Sends title, artist and length of each song to lrclib.net"), bar.lyrics, |c| c.bar.lyrics ^= true));
                v.extend(players(st, Part::Players));
            }
            v.push(Row::Lead { page: Page::Look, sub: tr("Colour from the album cover") });
            // Whoever has an account can leave it, whether the island is there or not.
            if bar.has(i) || st.spotify.stage != Stage::None {
                v.extend(spotify(st));
            }
        }
        Island::Notifications => {
            if bar.has(i) {
                v.extend(messages(st));
            }
            v.push(Row::Lead { page: Page::Alerts, sub: tr("Do not disturb") });
            if bar.has(i) {
                v.push(Row::Note(tr("Without any the island is not there. While it is on the bar, Windows shows no banners, except for calls, alarms and reminders.")));
            }
        }
        Island::Call => {
            if bar.has(i) {
                v.push(Row::Note(tr("A program that is already open when Smooth starts may have to be restarted once before its calls are seen.")));
            }
        }
        Island::Memory | Island::Cpu | Island::Gpu | Island::Disk | Island::Network | Island::Batteries | Island::ScreenTime | Island::Wallpaper | Island::Desktops | Island::ShowDesktop => {}
    }
    // An upright bar only has room for the compact form.
    if i.meter() && bar.has(i) && !bar.edge_of(i).upright() {
        let items = [(tr("Full"), Meters::Full), (tr("Compact"), Meters::Compact), (tr("Only the number"), Meters::Number)];
        let items = items.map(|(label, how)| (label.to_string(), bar.meters == how, set(move |c| c.bar.meters = how)));
        v.push(Row::Pick { part: Part::Meters, sub: tr("Memory, processor and the like").into(), items: items.into() });
    }
    v
}

/// The account at Spotify, from the app the user has to register there to signing out. What there is to do comes first.
fn spotify(st: &State) -> Vec<Row> {
    let stage = st.spotify.shown();
    let mut v = vec![Row::Head("Spotify")];
    let place = [
        Row::Only { title: tr("Spotify's dashboard for developers"), sub: "developer.spotify.com/dashboard", label: tr("Open"), act: Act::Url(DASHBOARD.into()) },
        Row::Only { title: tr("Redirect address"), sub: REDIRECT, label: tr("Copy"), act: Act::Copy(REDIRECT.into()) },
    ];
    let bad = stage == Stage::None && !st.cfg.feeds.spotify.trim().is_empty();
    let sub = match stage {
        _ if bad => tr("This is not a Client ID. One has 32 letters and digits"),
        Stage::In => tr("Another one disconnects the account"),
        _ => "",
    };
    let own = Row::Write { title: "Client ID", sub, warn: bad, field: Field::Spotify, hint: String::new() };
    if stage == Stage::None {
        v.push(Row::Note(tr(
            "With Spotify Premium the player gets a heart for the song and a list of what is up next. The music can also go on playing on another device, such as a phone or a speaker. For this Spotify wants you to have an app of your own there: create one in the dashboard, tick Web API, give it the redirect address below, and copy its Client ID to here. Nobody asks for the Client Secret.",
        )));
        v.extend(place);
        v.push(own);
        return v;
    }
    v.extend(account(stage));
    if stage == Stage::In && st.spotify.barred {
        v.push(Row::Warn(advice(Trouble::Forbidden)));
    }
    v.push(own);
    // If it did not work, it is one of these.
    if matches!(stage, Stage::Out(_)) {
        v.extend(place);
    }
    v
}
/// How things stand with it, and what can be done about that.
fn account(stage: Stage) -> Vec<Row> {
    let ask = Act::Spotify;
    let mut v = vec![];
    match stage {
        Stage::None | Stage::Opening | Stage::Leaving => {}
        Stage::Out(t) => {
            v.extend(t.map(|t| Row::Warn(advice(t))));
            v.push(Row::Do { part: None, title: tr("Connect Spotify").into(), sub: tr("Its page to sign in opens in your browser"), label: tr("Connect"), act: ask(Ask::Connect) });
        }
        Stage::Waiting => v.push(Row::Only { title: tr("Waiting for the browser…"), sub: tr("Agree on Spotify's page, then come back"), label: tr("Cancel"), act: ask(Ask::Cancel) }),
        Stage::In => v.push(Row::Only { title: tr("Connected to Spotify"), sub: tr("The sign-in is kept encrypted on this PC"), label: tr("Disconnect"), act: ask(Ask::Leave) }),
        Stage::Stuck => {
            v.push(Row::Warn(tr("The sign-in could not be deleted, so the next start would find it. Try again.").into()));
            v.push(Row::Only { title: tr("Not quite disconnected"), sub: "", label: tr("Disconnect"), act: ask(Ask::Leave) });
        }
    }
    v
}

/// How the open and pinned apps look and what they do. A menu has room for a few lines of it only, so most is behind one.
fn apps(st: &State) -> Vec<Row> {
    let bar = &st.cfg.bar;
    let one = |p: Part, title: &str, sub, on, f: fn(&mut Config)| Row::Switch { part: Some(p), title: title.into(), sub, on, act: set(f) };
    let several = |label: &str, to| (label.to_string(), bar.several == to, set(move |c| c.bar.several = to));
    let items = vec![several(tr("Next one"), Several::Next), several(tr("Show all"), Several::Show), several(tr("An icon each"), Several::Apart)];
    let mut v = vec![Row::Pick { part: Part::Several, sub: String::new(), items }];
    let apart = bar.several == Several::Apart;
    if apart && !bar.edge_of(Island::Apps).upright() {
        v.push(one(Part::Several, tr("Titles next to the icons"), tr("While there is room for them"), bar.titles, |c| c.bar.titles ^= true));
    }
    let wheel = |label: &str, to| (label.to_string(), bar.wheel == to, set(move |c| c.bar.wheel = to));
    v.push(Row::Pick { part: Part::Wheel, sub: String::new(), items: vec![wheel(tr("Off"), Wheel::Nothing), wheel(tr("Its windows"), Wheel::Windows), wheel(tr("Volume"), Wheel::Volume)] });
    v.push(switch(tr("Middle-click to close an app"), tr("Closes all its windows instead of opening a new one"), bar.middle_click_closes, |c| c.bar.middle_click_closes ^= true));
    if !apart {
        let look = |label: &str, to| (label.to_string(), bar.previews == to, set(move |c| c.bar.previews = to));
        let items = vec![look(tr("Always"), Previews::Always), look(tr("Several windows"), Previews::Several), look(tr("Off"), Previews::Never)];
        v.push(Row::Pick { part: Part::Previews, sub: tr("While pointing at an app").into(), items });
    }
    v.push(one(Part::Previews, tr("Peek at windows"), tr("Shows a window while pointing at its preview, and the desktop at its button"), bar.peek, |c| c.bar.peek ^= true));
    let value = bar.recent as f32 / Bar::RECENT_MAX as f32;
    v.push(Row::Slide { part: Some(Part::Symbols), title: tr("Recently used apps"), value, shown: bar.recent.to_string(), slide: Slide::Recent });
    v.push(one(Part::Symbols, tr("Recycle Bin"), tr("Behind the apps, to drop files on"), bar.recycle_bin, |c| c.bar.recycle_bin ^= true));
    v.push(one(Part::Symbols, tr("Show names while pointing"), "", bar.labels, |c| c.bar.labels ^= true));
    v.push(one(Part::Symbols, tr("What apps offer in their menu"), tr("Recent folders and the like, on a right click"), bar.jumps, |c| c.bar.jumps ^= true));
    v.push(one(Part::Symbols, tr("Show badges on apps"), tr("Such as unread messages, or how far a copy is"), bar.badges, |c| c.bar.badges ^= true));
    v.extend(bar.hidden_apps.iter().map(|id| {
        let gone = id.clone();
        let act = set(move |c| c.bar.hidden_apps.retain(|x| *x != gone));
        Row::Do { part: Some(Part::Hidden), title: st.app_name(id), sub: tr("Hidden from the bar"), label: tr("Show again"), act }
    }));
    v.push(Row::Head(part_name(Part::Icons)));
    let value = (bar.icon_size - Bar::ICON_SIZE_MIN) / (Bar::ICON_SIZE_MAX - Bar::ICON_SIZE_MIN);
    v.push(Row::Slide { part: Some(Part::Icons), title: tr("App icon size"), value, shown: format!("{} px", bar.icon_size as u32), slide: Slide::IconSize });
    v.push(one(Part::Icons, tr("Magnify icons"), "", bar.magnify, |c| c.bar.magnify ^= true));
    if bar.magnify {
        let value = (bar.growth - Bar::GROWTH_MIN) / (Bar::GROWTH_MAX - Bar::GROWTH_MIN);
        v.push(Row::Slide { part: Some(Part::Icons), title: tr("How much they grow"), value, shown: percent((bar.growth * 100.0).round() as u8), slide: Slide::Growth });
    }
    if st.cfg.look.style == MotionStyle::Springy {
        v.push(one(Part::Icons, tr("Let icons hop"), tr("On a click, while an app starts and when it wants attention"), bar.hop, |c| c.bar.hop ^= true));
    }
    v.push(one(Part::Icons, tr("Round off square icons"), "", bar.round_icons, |c| c.bar.round_icons ^= true));
    let mark = |label: &str, to| (label.to_string(), bar.marks == to, set(move |c| c.bar.marks = to));
    v.push(Row::Pick { part: Part::Marks, sub: String::new(), items: vec![mark(tr("Dots"), Marks::Dots), mark(tr("Lines"), Marks::Lines), mark(tr("Off"), Marks::None)] });
    v
}

/// How much of the AI limits stands on their island. It is a matter of the page about them as well.
pub fn limits(st: &State) -> [Row; 2] {
    let ai = &st.cfg.ai;
    let ways =
        [(tr("Only rings"), Detail::Rings), (tr("A ring for each account"), Detail::Apart), (tr("Numbers"), Detail::Numbers), (tr("Symbols too"), Detail::Marks), (tr("Names too"), Detail::Names)];
    let items = ways.map(|(label, how)| (label.to_string(), ai.detail == how, set(move |c| c.ai.detail = how)));
    let both = switch(tr("Session and week together"), tr("Each account has a ring of its own, the session around the week"), ai.both, |c| c.ai.both ^= true);
    [Row::Pick { part: Part::Limits, sub: tr("A click always shows everything").into(), items: items.into() }, both]
}

/// Behind which other choices one stands in the menu, where there is no room for it.
pub fn within(p: Part) -> Option<Part> {
    (p == Part::Marks).then_some(Part::Icons)
}

/// What the button of Start looks like. It stands on the island of the apps, and is a matter of Start as well.
pub fn start_button(st: &State) -> Row {
    let (now, win) = (st.cfg.bar.start_button, st.cfg.general.win_key);
    let look = |label: &str, to: StartButton| (label.to_string(), now == to, set(move |c| c.bar.start_button = to));
    let mut items = vec![look(smooth_core::APP, StartButton::Smooth), look(tr("Squares"), StartButton::Squares)];
    // Choosing it again is the way to another one.
    items.push((tr("Picture…").into(), now == StartButton::Picture, Act::ChooseIcon(super::bar::START.into())));
    if win {
        items.push(look(tr("No button"), StartButton::Hidden));
    }
    let sub = if now == StartButton::Hidden && win { tr("The Windows key still opens Start") } else { "" };
    Row::Pick { part: Part::StartButton, sub: sub.into(), items }
}

/// What a choice that opens by itself is called.
pub fn part_name(p: Part) -> &'static str {
    match p {
        Part::Place => tr("Place on the screen"),
        Part::Rest => tr("When not in use"),
        Part::Colour => tr("Colour"),
        Part::Symbols => tr("What it shows"),
        Part::Battery => tr("Battery percentage"),
        Part::Date => tr("Date"),
        Part::Click => tr("A click on the clock opens"),
        Part::Keyboard => tr("Keyboard language"),
        Part::AtRest => tr("The pill at rest"),
        Part::StartButton => tr("Start button"),
        Part::Music => tr("Music"),
        Part::Players => tr("Music players"),
        Part::Meters => tr("Meters"),
        Part::Limits => tr("How much to show"),
        Part::Disk => tr("On the disk island"),
        Part::Card => tr("Card to show"),
        Part::Drive => tr("Drive"),
        Part::Gpu => tr("On the graphics card island"),
        Part::Adapter => tr("Network adapter"),
        Part::Speeds => tr("Speeds"),
        Part::Desktops => tr("On the desktops island"),
        Part::OpenApps => tr("Open apps"),
        Part::Several => tr("Several windows of an app"),
        Part::Wheel => tr("Scrolling over an app"),
        Part::Previews => tr("Window previews"),
        Part::Icons => tr("Icons of the apps"),
        Part::Marks => tr("Marks under open apps"),
        Part::Hidden => tr("Apps hidden from the bar"),
        Part::Always => tr("Always show"),
        Part::Message => tr("What a message shows"),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::views::engine::tests::state as fresh;
    use smooth_core::place::{Anchor, Place};

    /// Everything there is to choose, on both edges, with all islands and with none.
    pub fn cases() -> Vec<State> {
        let mut v = vec![];
        for (edge, on) in [(Edge::Bottom, true), (Edge::Bottom, false), (Edge::Top, true), (Edge::Top, false)] {
            let mut st = fresh();
            let bar = &mut st.cfg.bar;
            (bar.edge, bar.all_screens, bar.hidden_apps) = (edge, true, vec!["a".into(), "b".into()]);
            Island::ALL.iter().for_each(|i| bar.show(*i, on));
            if edge == Edge::Top {
                bar.several = Several::Apart;
            }
            // One of them is open, one is not, and one was never chosen.
            bar.always_show = vec!["c".into(), "d".into()];
            st.left_out = vec![("d".into(), Aside::Asked), ("e".into(), Aside::ClickThrough)];
            st.cfg.weather.town = Some(smooth_core::feeds::Town { name: "Lisbon".into(), region: String::new(), lat: 38.7, lon: -9.1 });
            st.battery = Some(smooth_platform::power::Battery { percent: 78, charging: false, plugged: false, saver: false, minutes: None });
            st.net.bluetooth = Some(true);
            st.bright = Some(70);
            st.cfg.pill.quiet = vec!["browser".into()];
            st.stats.disks = ['C', 'D'].map(|letter| smooth_platform::stats::Disk { letter, ..Default::default() }).into();
            st.stats.gpus = ["One", "Two"].map(|name| smooth_platform::stats::Gpu { name: name.into(), ..Default::default() }).into();
            st.adapters = vec![smooth_platform::stats::Adapter { id: "1".into(), name: "VPN".into() }];
            v.push(st);
        }
        // And with some that stand by themselves: at an edge, beside the bar and in the middle of the screen.
        for (edge, anchor) in [Edge::Bottom, Edge::Top, Edge::Left].into_iter().flat_map(|e| [Anchor::TopRight, Anchor::Bottom, Anchor::Middle, Anchor::Right].map(|a| (e, a))) {
            let mut st = fresh();
            st.cfg.bar.edge = edge;
            Island::ALL.iter().for_each(|i| st.cfg.bar.show(*i, true));
            st.cfg.bar.places = FREE.map(|i| (i, Place { anchor, x: 0.0, y: 0.0 })).into();
            v.push(st);
        }
        v
    }
    const FREE: [Island; 5] = [Island::Apps, Island::Cpu, Island::Pill, Island::Tray, Island::Music];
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
            Row::There { act, .. } | Row::Switch { act, .. } | Row::Do { act, .. } | Row::Only { act, .. } => vec![act],
            Row::Pick { items, .. } => items.iter().map(|i| &i.2).collect(),
            Row::Slide { .. } | Row::Lead { .. } | Row::Write { .. } | Row::Note(_) | Row::Warn(_) | Row::Head(_) => vec![],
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
                assert_eq!(can, !(i.fixed() || i == Island::Music && st.cfg.bar.edge == Edge::Top && st.cfg.bar.places.is_empty()), "{i:?}");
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
    fn an_island_that_stands_by_itself_has_a_way_back() {
        for st in cases() {
            for &i in Island::ALL {
                let bar = &st.cfg.bar;
                let all = rows(&st, i);
                let back: Vec<_> = all.iter().filter_map(|r| if let Row::Do { title, act: Act::Set(f), part: None, .. } = r { Some((title.as_str(), f)) } else { None }).collect();
                assert_eq!(back.len(), bar.places.contains_key(&i) as usize, "{i:?}");
                for (title, f) in back {
                    assert_eq!(title == "Back to the bar", i != Island::Music || bar.edge == Edge::Top, "{i:?}");
                    let mut c = st.cfg.clone();
                    f(&mut c);
                    assert!(!c.bar.places.contains_key(&i) && c.bar.places.len() == bar.places.len() - 1);
                    assert_eq!((c.bar.zone(i), &c.bar.rest), (bar.zone(i), &bar.rest), "where it was in the row");
                }
                // None of the rows has it, and it can go into each of them.
                let places = all.iter().find_map(|r| if let Row::Pick { part: Part::Place, items, .. } = r { Some(items) } else { None });
                assert_eq!(places.is_some(), bar.zone(i).is_some());
                for (n, (_, on, act)) in places.into_iter().flatten().enumerate() {
                    let z = [Zone::Left, Zone::Middle, Zone::Right][n];
                    assert_eq!(*on, bar.zone(i) == Some(z) && !bar.places.contains_key(&i), "{i:?}");
                    let c = after(&st.cfg, [act].into_iter()).remove(0);
                    assert!(c.bar.zone(i) == Some(z) && !c.bar.places.contains_key(&i));
                }
            }
        }
    }
    #[test]
    fn a_sign_in_that_waits_can_only_be_cancelled() {
        let mut st = cases().remove(0);
        let asks = |st: &State| -> Vec<char> {
            let all = rows(st, Island::Music);
            assert_eq!(all.iter().filter(|r| matches!(r, Row::Write { field: Field::Spotify, .. })).count(), 1);
            let of = |a: &&Act| match a {
                Act::Spotify(Ask::Connect) => Some('c'),
                Act::Spotify(Ask::Cancel) => Some('x'),
                Act::Spotify(Ask::Leave) => Some('d'),
                _ => None,
            };
            acts(&all).iter().filter_map(of).collect()
        };
        for (stage, there) in [
            (Stage::None, ""),
            (Stage::Opening, ""),
            (Stage::Out(None), "c"),
            (Stage::Out(Some(Trouble::Ended)), "c"),
            (Stage::Waiting, "x"),
            (Stage::In, "d"),
            (Stage::Leaving, ""),
            (Stage::Stuck, "d"),
        ] {
            st.spotify.stage = stage;
            assert_eq!(asks(&st).into_iter().collect::<String>(), there, "{stage:?}");
            let warns = rows(&st, Island::Music).iter().filter(|r| matches!(r, Row::Warn(_))).count();
            assert_eq!(warns, matches!(stage, Stage::Out(Some(_)) | Stage::Stuck) as usize, "{stage:?}");
        }
        // Connected, but there is no heart, and here it says why.
        st.spotify.barred = true;
        for (stage, warns) in [(Stage::In, 1), (Stage::Out(None), 0), (Stage::Waiting, 0)] {
            st.spotify.stage = stage;
            assert_eq!(rows(&st, Island::Music).iter().filter(|r| matches!(r, Row::Warn(_))).count(), warns, "{stage:?}");
        }
        st.spotify.barred = false;
        // Who has an account can leave it without the island too.
        st.cfg.bar.show(Island::Music, false);
        st.spotify.stage = Stage::In;
        assert_eq!(asks(&st), ['d']);
        // What is no Client ID is told as that.
        st.spotify.stage = Stage::None;
        st.cfg.bar.show(Island::Music, true);
        for (typed, wrong) in [("", false), ("  ", false), ("my app", true)] {
            st.cfg.feeds.spotify = typed.into();
            assert!(rows(&st, Island::Music).iter().any(|r| matches!(r, Row::Write { warn, sub, .. } if *warn == wrong && sub.is_empty() != wrong)), "{typed}");
        }
    }
    #[test]
    fn only_at_the_side_can_an_island_be_told_to_lie() {
        let mut seen = 0;
        for mut st in cases() {
            for &i in Island::ALL {
                let row = |st: &State| {
                    rows(st, i).into_iter().find_map(|r| match r {
                        Row::Switch { title, on, act: Act::Set(f), .. } if title == "Upright at the side" => Some((on, f)),
                        _ => None,
                    })
                };
                let Some((on, f)) = row(&st) else {
                    assert!(!(st.cfg.bar.has(i) && st.cfg.bar.beside(i)), "{i:?}");
                    continue;
                };
                seen += 1;
                let was = st.cfg.clone();
                assert!(on && was.bar.edge_of(i).upright());
                f(&mut st.cfg);
                assert!(!st.cfg.bar.edge_of(i).upright() && st.cfg.bar.hangs(i) == was.bar.hangs(i), "it only lies down");
                let (on, f) = row(&st).unwrap();
                assert!(!on);
                f(&mut st.cfg);
                assert!(st.cfg == was, "nothing is left of it");
            }
        }
        assert!(seen >= 2 * FREE.len());
    }
    #[test]
    fn what_is_offered_for_a_rest_is_what_there_can_be() {
        for mut st in cases() {
            for &i in Island::ALL.iter().filter(|i| st.cfg.bar.has(**i)).collect::<Vec<_>>() {
                let all = rests(&st.cfg.bar, i);
                assert_eq!(all.iter().any(|r| r.0 == Some(Rest::Detail)), st.cfg.bar.can_shrink(i) && st.cfg.bar.hangs(i).is_some(), "{i:?}");
                for how in [None, Some(Rest::Full), Some(Rest::Summary), Some(Rest::Detail)] {
                    match how {
                        Some(h) => st.cfg.bar.rest.insert(i, h),
                        None => st.cfg.bar.rest.remove(&i),
                    };
                    let bar = &st.cfg.bar;
                    assert_eq!(all.iter().filter(|r| r.0 == rest(bar, i)).count(), 1, "{i:?} {how:?} {:?} {:?}", bar.edge, bar.places.get(&i));
                    assert!(!state(bar, i).is_empty());
                }
                st.cfg.bar.rest.clear();
            }
        }
    }
    #[test]
    fn every_choice_of_a_rest_can_be_made_and_taken_back() {
        let mut st = cases().remove(0);
        for &i in Island::ALL {
            let count = rests(&st.cfg.bar, i).len();
            // A detail is what the notifications are by themselves, and a call is whole.
            assert_eq!(count, if has_summary(i) && !matches!(i, Island::Notifications | Island::Call) { 4 } else { 3 }, "{i:?}");
            let items = |st: &State| rows(st, i).into_iter().find_map(|r| if let Row::Pick { part: Part::Rest, items, .. } = r { Some(items) } else { None }).unwrap();
            for n in (0..count).rev().chain((i == Island::Notifications).then_some(count - 1)) {
                let Act::Set(f) = &items(&st)[n].2 else { panic!("{i:?}") };
                f(&mut st.cfg);
                assert_eq!(st.cfg.bar.rest_of(i), rests(&st.cfg.bar, i)[n].0);
                assert!(items(&st).iter().enumerate().all(|(k, x)| x.1 == (k == n)), "{i:?} {n}");
            }
        }
        assert!(st.cfg.bar.rest.is_empty(), "nothing is left of a choice that was taken back");
    }
    /// The page of the bar had all of these before.
    #[test]
    fn no_choice_has_got_lost() {
        // The music is on an island of its own in the first, and in the pill in the last.
        let cases = cases();
        let all: Vec<(&State, Vec<Row>)> = [&cases[0], &cases[3]].map(|st| (st, Island::ALL.iter().flat_map(|i| rows(st, *i)).collect())).into();
        let made: Vec<(&State, Config)> = all.iter().flat_map(|(st, all)| after(&st.cfg, acts(all).into_iter()).into_iter().map(|c| (*st, c))).collect();
        type Get = fn(&Config) -> String;
        let old: [(&str, Get); 54] = [
            ("meters", |c| format!("{:?}", c.bar.meters)),
            ("limits", |c| format!("{:?}", c.ai.detail)),
            ("both limits", |c| format!("{}", c.ai.both)),
            ("drive", |c| c.bar.drive.clone()),
            ("adapter", |c| c.bar.adapter.clone()),
            ("bits", |c| format!("{}", c.bar.bits)),
            ("which graphics card", |c| c.bar.card.clone()),
            ("graphics card", |c| format!("{:?}", c.bar.gpu)),
            ("recycle bin", |c| format!("{}", c.bar.recycle_bin)),
            ("start button", |c| format!("{:?}", c.bar.start_button)),
            ("menus of the apps", |c| format!("{}", c.bar.jumps)),
            ("badges", |c| format!("{}", c.bar.badges)),
            ("several windows", |c| format!("{:?}", c.bar.several)),
            ("titles", |c| format!("{}", c.bar.titles)),
            ("wheel over an app", |c| format!("{:?}", c.bar.wheel)),
            ("previews", |c| format!("{:?}", c.bar.previews)),
            ("marks", |c| format!("{:?}", c.bar.marks)),
            ("hop", |c| format!("{}", c.bar.hop)),
            ("round icons", |c| format!("{}", c.bar.round_icons)),
            ("arrow of the tray", |c| format!("{}", c.bar.tray_arrow)),
            ("new songs", |c| format!("{}", c.home.new_songs)),
            ("colour of the music", |c| format!("{:?}", c.bar.music_color)),
            ("music at the top", |c| format!("{}", c.bar.music_top)),
            ("lyrics", |c| format!("{}", c.bar.lyrics)),
            ("open apps", |c| format!("{:?}", c.bar.apps_on)),
            ("disk", |c| format!("{:?}", c.bar.disk)),
            ("desktops", |c| format!("{:?}", c.bar.desktops)),
            ("middle-click", |c| format!("{}", c.bar.middle_click_closes)),
            ("magnify", |c| format!("{}", c.bar.magnify)),
            ("names", |c| format!("{}", c.bar.labels)),
            ("hidden apps", |c| format!("{:?}", c.bar.hidden_apps)),
            ("windows shown whole", |c| format!("{}", c.bar.peek)),
            ("windows left out", |c| format!("{:?}", c.bar.always_show)),
            ("rest", |c| format!("{:?}", c.bar.rest)),
            ("islands", |c| format!("{:?}", c.bar.listed())),
            ("rows", |c| format!("{:?}{:?}{:?}", c.bar.left, c.bar.order, c.bar.right)),
            ("symbols", |c| format!("{:?}", c.status.hidden)),
            ("percentage", |c| format!("{:?}", c.status.battery_percent)),
            ("rings", |c| format!("{}", c.status.devices)),
            ("seconds", |c| format!("{}", c.status.seconds)),
            ("date", |c| format!("{:?}", c.status.date)),
            ("click on the clock", |c| format!("{}", c.status.calendar)),
            ("two lines", |c| format!("{}", c.status.two_lines)),
            ("keyboard", |c| format!("{:?}", c.status.keyboard)),
            ("the pill at rest", |c| format!("{:?}", c.pill.at_rest)),
            ("brightness", |c| format!("{}", c.pill.brightness)),
            ("music in the pill", |c| format!("{}", c.pill.music)),
            ("players left out", |c| format!("{:?}", c.pill.quiet)),
            ("keys", |c| format!("{}", c.pill.keys)),
            ("progress", |c| format!("{}", c.pill.progress)),
            ("the player", |c| format!("{}", c.pill.player)),
            ("lyrics in the pill", |c| format!("{}", c.pill.lyrics)),
            ("small changes", |c| format!("{}", c.pill.changes)),
            ("keyboard in the pill", |c| format!("{}", c.status.keyboard_pill)),
        ];
        for (name, get) in old {
            assert!(made.iter().any(|(st, c)| get(c) != get(&st.cfg)), "{name}");
        }
        let all = &all[0].1;
        for s in [Slide::IconSize, Slide::Growth, Slide::Recent] {
            assert!(all.iter().any(|r| matches!(r, Row::Slide { slide, .. } if *slide == s)));
        }
        assert!(all.iter().any(|r| matches!(r, Row::Do { act: Act::Open(What::Quick(Quick::Tray)), .. })));
    }
}
