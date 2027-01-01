//! What each piece of glass shows. Views only read the state; clicking returns an `Act`.
pub mod bar;
pub mod brief;
pub mod call;
pub mod clips;
pub mod drop;
pub mod edit;
pub mod engine;
pub mod home;
pub mod island;
pub mod marks;
pub mod menu;
pub mod music;
pub mod note;
pub mod notices;
pub mod quick;
pub mod settings;
pub mod start;
pub mod switcher;
pub mod update;
pub mod welcome;
pub mod widgets;
pub mod wings;

use crate::state::*;
use crate::ui::{Ctx, Ui};
use smooth_compose::painter::Shared;
use smooth_core::color::Palette;

/// Parts of the state. A view is painted again only when one of its parts changed.
pub mod topic {
    pub const CLOCK: u64 = 1;
    pub const MEDIA: u64 = 1 << 1;
    pub const SOUND: u64 = 1 << 2;
    pub const NET: u64 = 1 << 3;
    pub const POWER: u64 = 1 << 4;
    pub const CPU: u64 = 1 << 5;
    pub const APPS: u64 = 1 << 6;
    pub const ICONS: u64 = 1 << 7;
    pub const NOTES: u64 = 1 << 8;
    pub const TRAY: u64 = 1 << 9;
    pub const WEATHER: u64 = 1 << 10;
    pub const AGENDA: u64 = 1 << 11;
    pub const LISTS: u64 = 1 << 12;
    pub const TIMER: u64 = 1 << 13;
    pub const SEARCH: u64 = 1 << 14;
    pub const LIMITS: u64 = 1 << 15;
    pub const GITHUB: u64 = 1 << 16;
    pub const SCREEN: u64 = 1 << 17;
    pub const WALL: u64 = 1 << 18;
    pub const EDIT: u64 = 1 << 19;
    pub const PRIVACY: u64 = 1 << 20;
    pub const PILL: u64 = 1 << 21;
    pub const VIEW: u64 = 1 << 22;
    pub const UPDATE: u64 = 1 << 23;
    pub const PLAYERS: u64 = 1 << 24;
    pub const MEMORY: u64 = 1 << 25;
    pub const DISKS: u64 = 1 << 26;
    pub const TRAFFIC: u64 = 1 << 27;
    pub const GPU: u64 = 1 << 32;
    pub const STATS: u64 = CPU | MEMORY | DISKS | TRAFFIC | GPU;
    pub const PERIPHERALS: u64 = 1 << 30;
    pub const LYRICS: u64 = 1 << 31;
    pub const KEYBOARD: u64 = 1 << 28;
    pub const CALLS: u64 = 1 << 33;
    pub const SPOTIFY: u64 = 1 << 34;
    /// Another second on the clock of the bar.
    pub const SECOND: u64 = 1 << 29;
    pub const ALL: u64 = u64::MAX;
}

/// What a surface is called, for those who cannot see it.
pub fn title(st: &State, w: &What) -> String {
    use smooth_core::i18n::{comma, tr};
    match w {
        What::Music => tr("Music").into(),
        What::Home => tr("Home").into(),
        What::Player => tr("Music").into(),
        What::StartFolder(_) => st.start_folder().map_or_else(|| tr("Folder").into(), |f| f.name.clone()),
        What::Calendar => tr("Calendar").into(),
        What::Start => tr("Start").into(),
        What::Code => tr("Login code").into(),
        What::Clips => tr("Clipboard").into(),
        What::Shot => tr("Screenshot").into(),
        What::Drop => tr("Files").into(),
        What::Update => tr("New version").into(),
        What::Quick(_) => tr("Quick settings").into(),
        What::Weather => tr("Weather").into(),
        What::Windows(id) => st.app_name(id),
        What::Carried(w) => st.wins.iter().find(|x| x.hwnd == *w).map_or(String::new(), |x| x.title.clone()),
        What::Settings(Page::Island(i)) => settings::island_name(*i).to_string() + comma() + tr("Settings"),
        What::Settings(_) => tr("Settings").into(),
        What::Welcome(_) => smooth_core::APP.into(),
        What::Switcher => tr("Switch windows").into(),
        What::Menu(Menu::Uninstall(id)) => menu::question(st, id),
        What::Menu(Menu::System) => tr("System tools").into(),
        What::Menu(Menu::Islands) => tr("The islands of the bar").into(),
        What::Menu(Menu::Island(i)) => settings::island_name(*i).to_string() + comma() + tr("Menu"),
        What::Menu(Menu::Choices(i)) => settings::island_name(*i).into(),
        What::Menu(Menu::Part(i, p)) => settings::island_name(*i).to_string() + comma() + island::part_name(*p),
        What::Menu(Menu::End(p)) => menu::ending(st, p),
        What::Menu(Menu::Reset(p)) => settings::reset(*p).0.into(),
        What::Menu(Menu::Gather) => tr("Put all islands back in their places?").into(),
        What::Menu(Menu::Learned) => tr("Forget what the search has learned?").into(),
        What::Menu(Menu::Keyboard) => tr("Keyboard language").into(),
        What::Menu(Menu::Desktops) => tr("Virtual desktops").into(),
        What::Menu(_) => tr("Menu").into(),
        What::Tip(t) => t.clone(),
        What::Note | What::Arrival => tr("Notifications").into(),
        What::Edit => tr("Arrange the islands").into(),
        What::Stage => tr("Islands").into(),
        What::Island(i) | What::Brief(i) | What::Line(i) | What::Widget(i) => settings::island_name(*i).into(),
    }
}

pub fn topics(w: &What) -> u64 {
    use smooth_core::config::Island as I;
    use topic::*;
    match w {
        What::Island(I::Pill) => PILL | MEDIA | TIMER | NOTES | ICONS | AGENDA | CLOCK | SOUND | LISTS | KEYBOARD | WEATHER,
        What::Island(I::Status) => CLOCK | SECOND | NET | SOUND | POWER | WEATHER | PRIVACY | KEYBOARD,
        What::Island(I::Tray) | What::Widget(I::Tray) => TRAY | ICONS,
        What::Island(I::ShowDesktop) => 0,
        What::Island(I::Desktops) => APPS,
        What::Island(I::Apps) | What::Widget(I::Apps) => APPS | ICONS,
        What::Island(I::Memory) => MEMORY,
        What::Island(I::Cpu) => CPU,
        What::Island(I::Gpu) => GPU,
        What::Island(I::Disk) => DISKS,
        What::Island(I::Network) => TRAFFIC,
        What::Widget(I::Memory | I::Cpu | I::Gpu | I::Disk | I::Network) => STATS | ICONS,
        What::Island(I::Ai) | What::Widget(I::Ai) => LIMITS | CLOCK,
        What::Island(I::Github) | What::Widget(I::Github) => GITHUB,
        What::Island(I::ScreenTime) | What::Widget(I::ScreenTime) => SCREEN | ICONS | VIEW,
        What::Island(I::Wallpaper) => WALL | ICONS,
        What::Widget(I::Wallpaper) => WALL | ICONS | EDIT,
        What::Island(I::Batteries) | What::Widget(I::Batteries) => PERIPHERALS,
        // Its times go by.
        What::Widget(I::Notifications) => NOTES | ICONS | CLOCK | VIEW,
        What::Island(I::Call) => CALLS | ICONS,
        // Its window can be put away meanwhile.
        What::Widget(I::Call) => CALLS | ICONS | APPS,
        What::Widget(_) => VIEW,
        What::Island(I::Notifications) | What::Arrival => NOTES | ICONS,

        What::Island(I::Music) | What::Line(I::Music) => MEDIA | ICONS,
        // A summary has no seconds.
        What::Brief(I::Status) => CLOCK | WEATHER,
        What::Brief(i) => topics(&What::Island(*i)),
        What::Line(I::Pill) => PILL | MEDIA | NOTES | LISTS,
        // Nothing of it is painted, so what an island shows does not matter here.
        What::Line(_) => VIEW,
        What::Music => MEDIA | ICONS | APPS | VIEW | LYRICS | SPOTIFY,
        What::Home => MEDIA | LYRICS | SOUND | TIMER | NOTES | ICONS | AGENDA | CLOCK | LISTS | EDIT | VIEW | UPDATE,
        What::Player => MEDIA | LYRICS | SOUND | ICONS | VIEW,
        What::Start | What::StartFolder(_) => SEARCH | ICONS | APPS | EDIT | VIEW,
        What::Calendar => AGENDA | CLOCK | EDIT | VIEW,
        What::Code => PILL | VIEW,
        What::Clips => LISTS | ICONS | EDIT | VIEW | CLOCK,
        What::Shot => PILL | LISTS | ICONS | VIEW,
        What::Drop => VIEW,
        What::Update => UPDATE | VIEW,
        What::Switcher => VIEW | ICONS | EDIT,
        What::Quick(_) => SOUND | NET | POWER | PRIVACY | TRAY | ICONS | VIEW | EDIT | TIMER,
        What::Weather => WEATHER | VIEW,
        What::Windows(_) => APPS | ICONS | PLAYERS | MEDIA,
        What::Carried(_) => APPS | ICONS,
        What::Menu(Menu::Keyboard) => VIEW | KEYBOARD,
        What::Menu(Menu::Desktops) => VIEW | APPS,
        What::Menu(_) => VIEW | SPOTIFY,
        What::Tip(_) => 0,
        What::Note => NOTES | ICONS,
        What::Settings(_) | What::Welcome(_) => VIEW | EDIT | ICONS | UPDATE | PLAYERS | SPOTIFY,
        What::Edit | What::Stage => VIEW,
    }
}

/// What a surface is, in two parts: the panel around the list, and the list in it. The month
/// in Home is in neither: opening it only makes the panel taller, painted in place.
pub struct Key {
    shell: String,
    content: String,
}

/// How much of a surface a change replaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// The same list: paint in place.
    InPlace,
    /// The same panel, another list in it: the chrome stays, only the list cross-fades. An island has no list: what is
    /// different on it cross-fades.
    Content,
    /// Another panel: the whole page cross-fades.
    Page,
}

pub fn change(old: &Key, new: &Key) -> Change {
    if old.shell != new.shell {
        Change::Page
    } else if old.content != new.content {
        Change::Content
    } else {
        Change::InPlace
    }
}

pub fn key(st: &State, w: &What, monitor: isize) -> Key {
    use smooth_core::config::Island as I;
    let (shell, content) = match w {
        What::Island(I::Pill) => (
            match st.pill(monitor) {
                Pill::Media => format!("m{}", st.track.as_ref().map_or("", |t| t.title.as_str())),
                Pill::Shot => format!("s{}", st.shot.map_or(0, |s| s.id)),
                Pill::Toast => st.toast.as_ref().map_or(String::new(), |t| format!("t{}{}", t.note.id, t.note.title)),
                Pill::Hint => st.hint.as_ref().map_or(String::new(), |h| format!("h{}{}", h.what, h.how)),
                Pill::Idle => format!("{:?}", st.cfg.pill.at_rest),
                p => format!("{p:?}"),
            },
            match st.keys {
                _ if st.pill(monitor) != Pill::Media => String::new(),
                Some(k) if k.monitor == monitor => "keys".into(),
                _ => {
                    if bar::singing(st) {
                        "words".into()
                    } else {
                        String::new()
                    }
                }
            } + if st.pill_lies(monitor) { " lies" } else { "" },
        ),
        What::Island(I::Music) => (format!("{w:?}{}", st.track.as_ref().map_or("", |t| t.title.as_str())), String::new()),
        What::Island(I::Call) => (format!("call {}", st.calls.newest().map_or(0, |c| c.window)), String::new()),
        What::Brief(i) => (format!("brief {}", key(st, &What::Island(*i), monitor).shell), String::new()),
        What::Music => music::key(st),
        What::Island(i) => (format!("{i:?}"), String::new()),
        What::Note => (st.toast.as_ref().map_or(String::new(), |t| format!("note{}{}", t.note.id, t.note.title)), String::new()),
        // Another one that joins it only changes the words.
        What::Arrival => (
            match st.arrived(monitor) {
                Some(smooth_core::notices::Shown::Message { newest, .. }) => format!("arrival {} {}", newest.app, newest.from),
                s => format!("arrival {}", s.is_some()),
            },
            String::new(),
        ),
        What::Home => ("home".into(), format!("{:?}", st.tab)),
        What::Player => ("player".into(), (st.tab == Tab::Lyrics).to_string()),
        What::Clips => (format!("clips{}", st.peek), format!("{:?}", st.sort)),
        What::Widget(I::Wallpaper) => ("wallpaper".into(), format!("{:?}", st.engine.side())),
        // The results are chrome, not a list, and the panel changes size: a page change.
        What::Start => (format!("start{}", st.draft(Field::Search).trim().is_empty()), String::new()),
        What::Update => (format!("update{:?}", std::mem::discriminant(&st.update.stage)), String::new()),
        What::Settings(_) if settings::finding(st) => ("settings".into(), "find".into()),
        What::Settings(p) => ("settings".into(), format!("{p:?}")),
        What::Tip(_) => ("tip".into(), String::new()),
        What::Edit => (format!("edit {}", st.arranging.as_ref().is_some_and(|a| a.taken.is_some())), String::new()),
        w => (format!("{w:?}"), String::new()),
    };
    Key { shell, content }
}

/// Size in units of the interface, before scaling.
pub fn size(st: &State, sh: &Shared, ctx: Ctx, w: &What) -> (f32, f32) {
    use smooth_core::config::Island as I;
    match w {
        What::Island(i) => bar::size(st, sh, ctx, *i),
        What::Brief(i) => brief::size(st, sh, ctx, *i),
        What::Line(i) => crate::layout::home(&st.cfg.bar, *i).turn(bar::line(st.cfg.bar.merges(*i))),
        What::Music => music::size(st, ctx),
        What::Home => home::size(st, ctx),
        What::Player => home::player_size(st),
        What::Calendar => home::month_size(st, ctx),
        What::Start => start::size(st, ctx),
        What::StartFolder(_) => start::folder_size(st, ctx),
        What::Code => bar::CODE_SIZE,
        What::Clips => clips::size(ctx),
        What::Shot => clips::shot_size(st),
        What::Drop => drop::size(st, sh, ctx),
        What::Update => update::size(st, sh, ctx),
        What::Switcher => switcher::size(st, ctx),
        What::Quick(q) => quick::size(st, ctx, *q),
        What::Widget(I::Notifications) => notices::size(st, sh, ctx),
        What::Arrival => notices::card_size(st, sh, ctx),
        What::Widget(I::Call) => call::size(st, ctx),
        What::Widget(_) | What::Weather | What::Windows(_) => widgets::size(st, ctx, w),
        What::Carried(_) => widgets::PREVIEW,
        What::Menu(m) => menu::size(st, sh, ctx, m),
        What::Note => note::size(st, sh),
        What::Tip(t) => (sh.measure(t, 12.5, 400, None).0.min(640.0).ceil() + 22.0 + if swatch(t).is_some() { 22.0 } else { 0.0 }, 30.0),
        What::Settings(_) => (settings::W.min(ctx.w - 24.0), settings::H.min(ctx.h - 90.0)),
        What::Welcome(_) => welcome::SIZE,
        What::Edit => edit::size(st, sh, ctx),
        What::Stage => (ctx.w, ctx.h),
    }
}

/// Whether one simply takes the place of the other, as colours under a moving pointer do.
pub fn flows(a: &What, b: &What) -> bool {
    matches!((a, b), (What::Tip(a), What::Tip(b)) if swatch(a).is_some() && swatch(b).is_some())
}
/// A tip that names a colour shows it too.
fn swatch(t: &str) -> Option<smooth_core::color::Color> {
    t.starts_with('#').then(|| smooth_core::color::Color::parse(t)).flatten()
}

/// The colours a surface is painted in. The music can be black like the frame of the screen, whatever the theme, and so is
/// what grows out of it then.
pub fn palette(st: &State, w: &What) -> Palette {
    let owner = match w {
        What::Island(i) | What::Brief(i) | What::Line(i) => Some(*i),
        w => crate::overlay::grows_from(st, w),
    };
    if *w == What::Stage || owner.is_some_and(|i| st.cfg.bar.black(i)) {
        st.black
    } else {
        st.pal
    }
}

/// How round the live picture of a window is, and what stands in its place.
pub const PICTURE_ROUND: f32 = 9.0;

/// Corner radius of glass of that size.
pub fn radius(st: &State, what: &What, (w, h): (f32, f32)) -> f32 {
    let round = match what {
        What::Island(_) | What::Brief(_) | What::Line(_) => (w.min(h) / 2.0).min(24.0),
        What::Menu(_) | What::Widget(smooth_core::config::Island::Tray) => 18.0,
        What::Carried(_) => widgets::PREVIEW_ROUND,
        What::Tip(_) => 11.0,
        What::Widget(_) | What::Weather | What::Calendar | What::Note | What::Arrival => 24.0,
        What::Windows(_) => widgets::PREVIEWS_ROUND,
        What::Music => music::ROUND,
        What::Stage => 0.0,
        _ => 28.0,
    };
    round * st.cfg.look.corners / 100.0
}

pub fn draw(ui: &mut Ui, w: &What) {
    ui.c = palette(ui.st, w);
    match w {
        What::Island(i) => bar::draw(ui, *i),
        What::Brief(i) => brief::draw(ui, *i),
        What::Line(i) => bar::whole_button(ui, *i),
        What::Music => music::draw(ui),
        What::Home => home::draw(ui),
        What::Player => home::draw_player(ui),
        What::Calendar => home::month(ui),
        What::Start => start::draw(ui),
        What::StartFolder(_) => start::folder(ui),
        What::Code => bar::code(ui),
        What::Clips => clips::draw(ui),
        What::Shot => clips::shot(ui),
        What::Drop => drop::draw(ui),
        What::Update => update::draw(ui),
        What::Switcher => switcher::draw(ui),
        What::Quick(q) => quick::draw(ui, *q),
        What::Widget(smooth_core::config::Island::Notifications) => notices::draw(ui),
        What::Arrival => notices::draw_card(ui),
        What::Widget(smooth_core::config::Island::Call) => call::draw(ui),
        What::Widget(_) | What::Weather | What::Windows(_) | What::Carried(_) => widgets::draw(ui, w),
        What::Menu(m) => menu::draw(ui, m),
        What::Note => note::draw(ui),
        What::Tip(t) => {
            let mut a = ui.p.area();
            if let Some(c) = swatch(t) {
                a.cut_left(9.0);
                ui.p.fill(a.cut_left(16.0).center(16.0, 16.0), 5.0, c);
            }
            ui.center(t, a.inset(6.0, 0.0), 12.5, 400, ui.c.text)
        }
        What::Settings(p) => settings::draw(ui, *p),
        What::Welcome(n) => welcome::draw(ui, *n),
        What::Edit => edit::draw(ui),
        What::Stage => edit::stage(ui),
    }
}

pub use bar::singing;
pub use home::{crowded_out, day, day_row};
/// The scrolled part, if `draw` declared one. The area is as wide as the window onto it.
pub fn body(ui: &mut Ui, w: &What) {
    ui.c = palette(ui.st, w);
    match w {
        What::Home | What::Player => home::body(ui),
        What::Start => start::body(ui),
        What::StartFolder(_) => start::folder_body(ui),
        What::Clips => clips::body(ui),
        What::Quick(q) => quick::body(ui, *q),
        What::Settings(p) => settings::body(ui, *p),
        What::Update => update::body(ui),
        What::Music => music::body(ui),
        What::Edit => edit::body(ui),
        What::Menu(m) => menu::body(ui, m),
        What::Widget(smooth_core::config::Island::Notifications) => notices::body(ui),
        What::Widget(_) | What::Weather | What::Windows(_) => widgets::body(ui, w),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_music_is_black_with_all_that_grows_out_of_it() {
        use smooth_core::config::{Finish, Island as I, MusicColor};
        use smooth_core::stand::Rest;
        let look = smooth_platform::util::SystemLook { dark: false, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.pal = smooth_core::color::Palette::new(false, st.accent, st.cfg.look.tint);
        assert!(!st.pal.dark && st.black.dark);
        let black = |st: &State, w: What| palette(st, &w).dark;
        assert!(black(&st, What::Island(I::Music)) && black(&st, What::Line(I::Music)) && black(&st, What::Music));
        // What hides on the bar looks like the rest of it.
        for finish in [Finish::Curve, Finish::Capsule] {
            st.cfg.bar.finish = finish;
            for rest in [Rest::Detail, Rest::Summary, Rest::Full] {
                st.cfg.bar.rest.insert(I::Pill, rest);
                assert!(![What::Line(I::Pill), What::Brief(I::Pill), What::Island(I::Pill), What::Home, What::Start].into_iter().any(|w| black(&st, w)));
            }
            st.cfg.bar.music_color = MusicColor::Bar;
            assert!(![What::Island(I::Music), What::Brief(I::Music), What::Line(I::Music), What::Music].into_iter().any(|w| black(&st, w)));
            st.cfg.bar.music_color = MusicColor::Black;
            assert!(black(&st, What::Music));
        }
    }
    #[test]
    fn only_the_list_changes_under_the_same_chrome() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let home = key(&st, &What::Home, 0);
        st.tab = Tab::Todo;
        let todo = key(&st, &What::Home, 0);
        assert_eq!(change(&home, &todo), Change::Content);
        st.month = true;
        assert_eq!(change(&todo, &key(&st, &What::Home, 0)), Change::InPlace);
        assert_eq!(change(&key(&st, &What::Settings(Page::General), 0), &key(&st, &What::Settings(Page::Look), 0)), Change::Content);
        let clips = key(&st, &What::Clips, 0);
        st.sort = smooth_core::stash::Sort::Pictures;
        assert_eq!(change(&clips, &key(&st, &What::Clips, 0)), Change::Content);
        let start = key(&st, &What::Start, 0);
        st.start_folder = Some(1);
        assert_eq!(change(&start, &key(&st, &What::Start, 0)), Change::InPlace);
        assert_eq!(change(&key(&st, &What::Quick(Quick::Main), 0), &key(&st, &What::Quick(Quick::Wifi), 0)), Change::Page);
        assert_eq!(change(&key(&st, &What::Welcome(0), 0), &key(&st, &What::Welcome(1), 0)), Change::Page);
        assert_eq!(change(&home, &key(&st, &What::Settings(Page::General), 0)), Change::Page);
        let tip = |t: &str| What::Tip(t.into());
        assert_eq!(change(&key(&st, &tip("12 MB/s"), 0), &key(&st, &tip("13 MB/s"), 0)), Change::InPlace);
        assert!(flows(&tip("#ff0000"), &tip("#ff0011")) && !flows(&tip("One icon"), &tip("Another")));
        let pill = |st: &State, monitor| key(st, &What::Island(smooth_core::config::Island::Pill), monitor);
        st.cfg.bar.music_top = false;
        st.track = Some(smooth_platform::media::Track { artist: "Band".into(), duration: 200.0, ..crate::state::tests::track("player", true) });
        let plain = pill(&st, 1);
        st.keys = Some(Keys { monitor: 1, width: 200.0, hold: false });
        assert_eq!((change(&plain, &pill(&st, 1)), change(&plain, &pill(&st, 2))), (Change::Content, Change::InPlace));
        // The words take the place of the title, and that of the next line is no news.
        let line = |at| smooth_core::lyrics::Line { at, text: "La".into(), words: vec![] };
        st.cfg.pill.lyrics = true;
        let id = st.song().unwrap();
        st.lyrics.made_up(id, vec![line(0.0), line(1.0)]);
        let words = pill(&st, 2);
        assert_eq!((change(&plain, &words), change(&words, &pill(&st, 1))), (Change::Content, Change::Content));
        st.track.as_mut().unwrap().position = 1.5;
        assert_eq!(change(&words, &pill(&st, 2)), Change::InPlace);
    }
}
