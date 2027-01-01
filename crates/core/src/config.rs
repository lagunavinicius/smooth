//! Settings. One TOML file; anything missing or wrong falls back to its default.
use crate::agents::Maker;
use crate::arrange::Arrangement;
use crate::color::Color;
use crate::feeds::Town;
use crate::motif::Before;
use crate::place::Place;
use crate::spotify::ClientId;
use crate::stand::{has_summary, Rest, Stand};
use crate::stash::Stash;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;

macro_rules! choice {
    ($(#[$m:meta])* $n:ident { $($v:ident),+ }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $n { #[default] $($v),+ }
        impl $n { pub const ALL: &'static [$n] = &[$($n::$v),+]; }
    };
}

choice!(
    /// Where on the screen the bar is. At the left and the right it stands upright.
    Edge { Bottom, Top, Left, Right }
);
choice!(
    /// Which open apps the bar of a screen shows, when there is one on every screen. `MainAndOwn`: all of them on the
    /// main one, elsewhere those with a window there. `Own`: on each those with a window there; pins stay on the main one.
    AppsOn { Everywhere, MainAndOwn, Own }
);
choice!(
    /// An app with several windows: a click goes to the next one, shows all to choose from, or each has its own icon.
    Several { Next, Show, Apart }
);
choice!(
    /// Which apps show their windows while somebody points at them.
    Previews { Always, Several, Never }
);
choice!(
    /// What is under the icon of an open app. Without marks there is still one when the app wants attention.
    Marks { Dots, Lines, None }
);
choice!(
    /// What the wheel does over an app of the bar: nothing, go through its windows, or change how loud it is.
    Wheel { Nothing, Windows, Volume }
);
choice!(
    /// Where on the bar an island is: in the row in the middle of the screen, or in one of those at its ends.
    Zone { Middle, Left, Right }
);
choice!(
    /// Ready-made places for the islands: all in the middle, or Start and the apps on the left and the clock on the right.
    Layout { Middle, Windows }
);
choice!(
    /// A style for the night, which brings its own colours, corners, typeface and shapes. See `motif.rs`.
    Motif { Off, Signal, Rain, Deco }
);
choice!(
    /// Whether the bar lies on one strip of glass from side to side: never, while a window fills the screen, or always.
    Backing { Off, Filled, Always }
);
choice!(
    /// Where Alt+Tab opens.
    SwitcherAt { Middle, Bar }
);
choice!(
    /// When the bar leaves by itself.
    Hide { Never, Covered, Always }
);
choice!(
    /// The detail of an island that hides: a part of the edge of the screen, or a capsule that floats near it until a window
    /// lies there.
    Finish { Curve, Capsule }
);
choice!(
    /// The colour of the island of the music: black like the frame of the screen, or that of the bar.
    MusicColor { Black, Bar }
);
choice!(
    /// Which screens tell about something new: all with a bar, the main one, or the one that is worked on.
    TellOn { All, Main, Used }
);
choice!(
    /// The corner of the screen where notifications have a card of their own, if any.
    Corner { Off, TopLeft, TopRight, BottomLeft, BottomRight }
);
choice!(
    /// Which limit of an account stands for all of them.
    Number { Fullest, Session, Week }
);
choice!(
    /// What the numbers and rings of the AI limits stand for.
    Count { Left, Used }
);
choice!(
    /// How much of the AI limits the bar shows: only rings, one inside the other or side by side, or also numbers, with symbols or names.
    Detail { Rings, Apart, Numbers, Marks, Names }
);
choice!(
    /// Which news of the agents in a program the pill tells: none, only when one cannot go on alone, or also when one is done.
    Agents { Off, Needed, All }
);
choice!(
    /// Where an AI account is shown.
    Showing { Bar, Panel, Hidden }
);
choice!(
    /// What the disk island tells: the space that is left, or how busy the drive is.
    DiskShows { Free, Activity }
);
choice!(
    /// What the island of the graphics card tells.
    GpuShows { Load, Memory, Temperature }
);
choice!(
    /// How much the meters say: all, a ring with one number, or only the number.
    Meters { Full, Compact, Number }
);
choice!(
    /// What the pill shows while nothing is going on. `Weather` is the date until there is a forecast. `Nothing`: the pill is not on
    /// the bar until there is something to say.
    AtRest { Greeting, Date, Weather, Words, Dot, Nothing }
);
choice!(
    /// How the virtual desktops look on their island.
    Desks { Dots, Numbers }
);
choice!(
    /// What the wheel does over the bar: change the volume, over the pill and the status, or go to another virtual desktop.
    Scrolling { Volume, Desktops }
);
choice!(
    /// When the status island names the language of the keyboard. `Auto`: when there is something to choose from.
    Shows { Auto, Always, Never }
);
choice!(
    /// What the status island shows, unless it is hidden. The microphone and the camera only while they are in use.
    Symbol { Clock, Weather, Network, Sound, Battery, Microphone, Camera }
);
choice!(
    /// When the battery has its percentage next to it.
    Percentage { Always, Low, Never }
);
choice!(
    /// The date on the bar: `Thu 14`, the short one of Windows, or that one with the day of the week in front.
    DateShows { Day, Windows, Full, Off }
);
choice!(Glass { Live, Wallpaper, Solid });
choice!(
    /// The thin line around the glass.
    Border { Normal, Clear, Off }
);
choice!(Theme { Dark, Light, Auto });
choice!(
    /// Whether things move: as Windows is told to, in any case, or not at all.
    Animations { Windows, On, Off }
);
choice!(MotionStyle { Springy, Calm });
choice!(
    /// Whether to go easy on the battery: while Windows does, in any case, or never.
    Saving { Windows, Always, Never }
);
choice!(MotionSpeed { Normal, Relaxed, Snappy });
choice!(Clock { Auto, H24, H12 });
choice!(
    /// The day a week begins with. `Auto`: the one Windows has for the region.
    Week { Auto, Monday, Saturday, Sunday }
);
choice!(
    /// The calendars a day can be shown in. `Off` is only for the second one.
    Calendar { Off, Gregorian, Persian, Islamic, Hebrew, Chinese, Vietnamese, Korean }
);
impl Calendar {
    /// Those whose months can be the ones on show.
    pub const MAIN: [Self; 4] = [Self::Gregorian, Self::Persian, Self::Islamic, Self::Hebrew];
}
choice!(Units { Celsius, Fahrenheit });
choice!(
    /// How Start shows all apps: as tiles, or as a list under letters.
    AppsAs { Grid, List }
);
choice!(
    /// Where Start opens: out of the pill, in the middle of the screen, or at its button.
    StartAt { Pill, Middle, Button }
);
choice!(
    /// What the Start button looks like. `Picture`: the one chosen for it under `icons`.
    StartButton { Smooth, Squares, Picture, Hidden }
);
choice!(StartSize { Small, Normal, Large });
choice!(Engine { Google, DuckDuckGo, Bing, Brave, Qwant, Startpage, Ecosia, Kagi, Own });

impl Engine {
    /// Those with an address of their own.
    pub const KNOWN: [(Engine, &str, &str); 8] = [
        (Engine::Google, "Google", "https://www.google.com/search?q=%s"),
        (Engine::DuckDuckGo, "DuckDuckGo", "https://duckduckgo.com/?q=%s"),
        (Engine::Bing, "Bing", "https://www.bing.com/search?q=%s"),
        (Engine::Brave, "Brave", "https://search.brave.com/search?q=%s"),
        (Engine::Qwant, "Qwant", "https://www.qwant.com/?q=%s"),
        (Engine::Startpage, "Startpage", "https://www.startpage.com/do/search?q=%s"),
        (Engine::Ecosia, "Ecosia", "https://www.ecosia.org/search?q=%s"),
        (Engine::Kagi, "Kagi", "https://kagi.com/search?q=%s"),
    ];
}

/// The site of an address to search with, which has `%s` where the words go.
pub fn site(address: &str) -> Option<&str> {
    let rest = address.strip_prefix("https://").or_else(|| address.strip_prefix("http://"))?;
    let (host, path) = rest.split_at(rest.find(['/', '?', '#'])?);
    let plain = |s: &str| !s.contains(|c: char| c.is_whitespace() || c.is_control());
    (!host.is_empty() && !host.contains(['%', '@']) && path.contains("%s") && plain(rest)).then(|| host.strip_prefix("www.").unwrap_or(host))
}

impl Feeds {
    /// What is no Client ID counts as none.
    pub fn spotify(&self) -> Option<ClientId> {
        ClientId::parse(&self.spotify)
    }
}

impl SearchCfg {
    /// What searches the web, and its address for `q`. Without a usable address of one's own it is the first of the known ones.
    pub fn web(&self, q: &str) -> (&str, String) {
        let known = Engine::KNOWN.iter().find(|k| k.0 == self.engine).map(|k| (k.1, k.2));
        let own = || site(&self.own).map(|name| (name, self.own.as_str()));
        let (name, address) = known.or_else(own).unwrap_or((Engine::KNOWN[0].1, Engine::KNOWN[0].2));
        (name, address.replace("%s", &crate::search::encode(q)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Island {
    Status,
    Pill,
    Apps,
    Memory,
    Cpu,
    Gpu,
    Disk,
    Network,
    Batteries,
    Ai,
    Github,
    ScreenTime,
    Wallpaper,
    Tray,
    Desktops,
    ShowDesktop,
    /// What other programs have to say. It is only there while there is something.
    Notifications,
    /// A call that goes on in another program, with the buttons of that. It is only there during one.
    Call,
    /// What is playing, at the top of the screen. It has no place in the row of the bar.
    Music,
}

impl Island {
    pub const ALL: &'static [Island] = &[
        Island::Status,
        Island::Pill,
        Island::Apps,
        Island::Memory,
        Island::Cpu,
        Island::Gpu,
        Island::Disk,
        Island::Network,
        Island::Batteries,
        Island::Ai,
        Island::Github,
        Island::ScreenTime,
        Island::Wallpaper,
        Island::Tray,
        Island::Desktops,
        Island::ShowDesktop,
        Island::Notifications,
        Island::Call,
        Island::Music,
    ];
    /// Those that measure the computer.
    pub fn meter(self) -> bool {
        matches!(self, Island::Memory | Island::Cpu | Island::Gpu | Island::Disk | Island::Network)
    }
    /// The pill, the apps and the clock are the bar itself; the rest can be switched off.
    pub fn fixed(self) -> bool {
        matches!(self, Island::Pill | Island::Apps | Island::Status)
    }
}

/// A tile of quick settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tile {
    Network,
    Bluetooth,
    Sound,
    Power,
    Vpn,
    Quiet,
    Focus,
    Theme,
    Screenshot,
    ColourPicker,
    NightLight,
    DarkMode,
    Airplane,
    Hotspot,
    BatterySaver,
    Microphones,
    Cast,
    Project,
    Accessibility,
}

impl Tile {
    pub const ALL: &'static [Tile] = &[
        Tile::Network,
        Tile::Bluetooth,
        Tile::Sound,
        Tile::Power,
        Tile::Vpn,
        Tile::Quiet,
        Tile::Focus,
        Tile::Theme,
        Tile::Screenshot,
        Tile::ColourPicker,
        Tile::NightLight,
        Tile::DarkMode,
        Tile::Airplane,
        Tile::Hotspot,
        Tile::BatterySaver,
        Tile::Microphones,
        Tile::Cast,
        Tile::Project,
        Tile::Accessibility,
    ];
    /// The wide ones come first, and also say how things stand.
    pub fn wide(self) -> bool {
        matches!(self, Tile::Network | Tile::Bluetooth | Tile::Sound | Tile::Power | Tile::Vpn)
    }
}

/// A list without the names that this version does not know. They come from a newer one, or are typos.
fn known<'a, D: Deserializer<'a>, T: DeserializeOwned>(d: D) -> Result<Vec<T>, D::Error> {
    Ok(Vec::<toml::Value>::deserialize(d)?.into_iter().filter_map(|v| v.try_into().ok()).collect())
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub look: Look,
    pub bar: Bar,
    pub switcher: Switcher,
    pub quick: QuickCfg,
    pub status: Status,
    pub pill: PillCfg,
    pub home: Home,
    pub weather: WeatherCfg,
    pub search: SearchCfg,
    pub alerts: Alerts,
    pub games: Games,
    pub feeds: Feeds,
    pub ai: Ai,
    pub tools: Tools,
}

/// Something of Windows another program can stand in for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    TaskManager,
    Files,
    Settings,
}
/// Those programs. Empty is the one of Windows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tools {
    pub task_manager: String,
    pub file_manager: String,
    /// Gets the address of the page, such as `ms-settings:display`.
    pub settings: String,
}
impl Tools {
    pub fn slot(&mut self, t: Tool) -> &mut String {
        match t {
            Tool::TaskManager => &mut self.task_manager,
            Tool::Files => &mut self.file_manager,
            Tool::Settings => &mut self.settings,
        }
    }
    /// The path of the program that was chosen. "Copy as path" puts quotes around it.
    pub fn chosen(&self, t: Tool) -> Option<&str> {
        let p = match t {
            Tool::TaskManager => &self.task_manager,
            Tool::Files => &self.file_manager,
            Tool::Settings => &self.settings,
        };
        Some(p.trim().trim_matches('"').trim()).filter(|p| !p.is_empty())
    }
}
impl Tool {
    /// Whose work it is to open this, and the words the program gets for it.
    pub fn of(target: &str, folder: bool) -> Option<(Tool, String)> {
        let low = target.to_lowercase();
        if low.starts_with("ms-settings:") {
            return Some((Tool::Settings, target.to_owned()));
        }
        match low.rsplit('\\').next() {
            Some("taskmgr.exe") => Some((Tool::TaskManager, String::new())),
            Some("explorer.exe") => Some((Tool::Files, String::new())),
            // After a single backslash the quote would belong to the path, as in "D:\".
            _ if folder => Some((Tool::Files, format!("\"{target}{}\"", if target.ends_with('\\') { "\\" } else { "" }))),
            _ => None,
        }
    }
}

/// Up to 0.6 there were four sizes, and they had names.
fn percent<'a, D: serde::Deserializer<'a>>(d: D) -> Result<f32, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Size {
        Number(f32),
        Name(String),
    }
    Ok(match Size::deserialize(d)? {
        Size::Number(n) => n,
        Size::Name(n) if n == "small" => 88.0,
        Size::Name(n) if n == "large" => 114.0,
        Size::Name(n) if n == "larger" => 130.0,
        Size::Name(_) => 100.0,
    })
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    /// `auto`, or the code of one of the languages in `i18n`.
    pub language: String,
    pub name: String,
    /// Of everything Smooth shows, in per cent.
    #[serde(deserialize_with = "percent")]
    pub size: f32,
    pub replace_taskbar: bool,
    pub win_key: bool,
    pub alt_tab: bool,
    pub media_keys: bool,
    /// Win+V opens our list of copied things.
    pub clips_key: bool,
    /// Win+S opens our search, not that of Windows.
    pub search_key: bool,
    pub clock: Clock,
    pub week: Week,
    /// What months, days and years are counted by.
    pub calendar: Calendar,
    /// Another one, whose days stand below those of the month.
    pub second_calendar: Calendar,
    pub welcomed: bool,
    /// Ask GitHub for new versions.
    pub updates: bool,
}

/// Alt+Tab, unless it is left to Windows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Switcher {
    pub place: SwitcherAt,
    /// Pointing at a window does not choose it.
    pub by_click: bool,
    /// Leave out the windows on other screens.
    pub this_screen: bool,
    /// Alt and the key above Tab goes through the windows of the app in front.
    pub same_app: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub theme: Theme,
    pub glass: Glass,
    /// 0.3 (clear) – 0.95 (nearly solid).
    pub tint: f32,
    /// How dark the shadows are, in per cent. At 0 there are none.
    pub shadows: f32,
    /// How round the corners of islands and panels are, in per cent. At 0 they are square.
    pub corners: f32,
    pub border: Border,
    /// `#rrggbb`; empty follows the wallpaper.
    pub accent: String,
    pub font: String,
    pub animations: Animations,
    pub style: MotionStyle,
    pub speed: MotionSpeed,
    pub marquee: bool,
    pub saving: Saving,
    pub album_colour: bool,
    pub motif: Motif,
    /// What `motif` has taken the place of.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<Before>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    pub edge: Edge,
    /// The islands in the middle, and those at the two ends of the screen, each from left to right. None is there twice.
    pub order: Vec<Island>,
    pub left: Vec<Island>,
    pub right: Vec<Island>,
    /// Neither islands nor apps can be dragged to another place.
    pub locked: bool,
    pub all_screens: bool,
    /// What is different on single screens, by a name that stays the same when the computer starts again.
    pub screens: BTreeMap<String, OnScreen>,
    /// Only with a bar on every screen.
    pub apps_on: AppsOn,
    /// Open panels beside the bar without moving its islands.
    pub floating_panels: bool,
    /// The music has an island of its own at the top of the screen, instead of a turn in the pill.
    pub music_top: bool,
    /// Look for the words of the song on lrclib.net and show them beside the player of that island.
    pub lyrics: bool,
    pub hide: Hide,
    /// What is seen of an island while nobody needs it. One that is not in here hides with the bar.
    #[serde(deserialize_with = "crate::stand::each")]
    pub rest: BTreeMap<Island, Rest>,
    /// Where on the screen the islands are that stand by themselves. They keep their place in a row, to go back there, and their
    /// place here while they are switched off.
    #[serde(deserialize_with = "crate::stand::each")]
    pub places: BTreeMap<Island, Place>,
    /// Those that lie at the side of the screen (`false`), where an island stands upright otherwise.
    #[serde(deserialize_with = "crate::stand::each")]
    pub upright: BTreeMap<Island, bool>,
    /// For all that hide.
    pub finish: Finish,
    pub music_color: MusicColor,
    /// The edge lights up under the pointer that calls the bar.
    pub edge_glow: bool,
    /// A thin line stays at the edge while the bar is hidden.
    pub line: bool,
    /// It comes out while a program wants the user.
    pub on_alert: bool,
    /// Only while the bar never hides.
    pub reserve_space: bool,
    /// How far the bar is from the edge of the screen, in units of the interface.
    pub distance: f32,
    pub backing: Backing,
    /// App icon size in device-independent pixels.
    pub icon_size: f32,
    pub magnify: bool,
    /// How many times its size an icon has under the pointer.
    pub growth: f32,
    /// Icons hop on a click, while an app starts and when it wants attention.
    pub hop: bool,
    /// Icons that are full squares, such as those of many games, get round corners.
    pub round_icons: bool,
    /// Behind the apps.
    pub recycle_bin: bool,
    pub middle_click_closes: bool,
    pub several: Several,
    pub wheel: Wheel,
    pub marks: Marks,
    /// So many apps that were used lately stay at the end.
    pub recent: u8,
    /// Their titles next to the icons, when each window has its own.
    pub titles: bool,
    pub labels: bool,
    /// The menu of an app has what the app offers there: recent folders, things to do.
    pub jumps: bool,
    /// The numbers and small pictures programs put on their icons, such as unread messages.
    pub badges: bool,
    pub previews: Previews,
    /// Show a window whole while pointing at its preview.
    pub peek: bool,
    pub meters: Meters,
    pub disk: DiskShows,
    /// Which drive the disk island is about, by its letter. Empty is the first one, `all` all of them together.
    pub drive: String,
    /// The id of the network adapter to measure. Empty is the one that leads to the internet.
    pub adapter: String,
    /// Speeds as those who sell connections tell them, in bits.
    pub bits: bool,
    pub desktops: Desks,
    pub scrolling: Scrolling,
    pub gpu: GpuShows,
    /// The name of the graphics card to measure. Empty is the busiest one.
    pub card: String,
    /// App ids. `None` until the first change: then the taskbar's own pins are used.
    pub pins: Option<Vec<String>>,
    pub hidden_apps: Vec<String>,
    /// Apps whose windows are shown even if they ask to be left out.
    pub always_show: Vec<String>,
    pub icons: BTreeMap<String, String>,
    /// The profiles of browsers among the pins and `hidden_apps`, for when they have no window to ask.
    pub profiles: BTreeMap<String, Profile>,
    /// Start follows the bar until its first edit.
    pub start_button: StartButton,
    pub start_pins: Option<crate::start::StartPins>,
    /// Persistent notification icon identities, in the order they were pinned: `guid:…`, or what `tray_key` says.
    pub tray_pins: Vec<String>,
    /// The others the way somebody has put them. New ones come last.
    pub tray_order: Vec<String>,
    /// Apps that are brought back by their icon in the notification area while they have no window. Starting them again would
    /// give a second one.
    pub by_tray: Vec<String>,
    /// Those that nobody wants to see.
    pub tray_hidden: Vec<String>,
    /// An arrow next to the pinned ones opens the others, instead of the quick settings.
    pub tray_arrow: bool,
}

/// Where a screen differs from the others. What is not said here follows the settings for all of them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OnScreen {
    /// There is no bar on it.
    pub off: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hide: Option<Hide>,
    /// Islands that are left out there.
    pub without: Vec<Island>,
}

impl Bar {
    pub const ALL_DRIVES: &'static str = "all";
    /// The drives the disk island is about. One that is not there may come back; until then it is the first.
    pub fn drives<'a, T>(&self, all: &'a [T], letter: impl Fn(&T) -> char) -> &'a [T] {
        let one = |d: &T| self.drive.len() == 1 && self.drive.starts_with(letter(d));
        match all.iter().find(|d| one(d)) {
            Some(d) => std::slice::from_ref(d),
            None if self.drive == Self::ALL_DRIVES => all,
            None => &all[..all.len().min(1)],
        }
    }
    /// Which of the screens have a bar, by their place in the list; the main one comes first in it. There is always a
    /// bar, for without any nobody could get to the settings, and which screens are connected changes.
    pub fn bars(&self, all: &[&str]) -> Vec<usize> {
        let on = |k: &str| self.all_screens && self.screens.get(k).is_none_or(|s| !s.off);
        let v: Vec<usize> = (0..all.len()).filter(|n| on(all[*n])).collect();
        if v.is_empty() {
            (0..all.len().min(1)).collect()
        } else {
            v
        }
    }
    /// Give a screen a bar or take it away. The last one stays.
    pub fn toggle_screen(&mut self, screen: &str, all: &[&str]) {
        let on = self.bars(all);
        // One that only stood in for the others has a bar of its own from here on.
        for n in &on {
            self.on_screen(all[*n], |s| s.off = false);
        }
        let has = on.iter().any(|n| all[*n] == screen);
        self.on_screen(screen, |s| s.off = has && on.len() > 1);
    }
    /// Change what is different on one screen. Nothing is kept of a screen that is like all the others.
    pub fn on_screen(&mut self, screen: &str, f: impl FnOnce(&mut OnScreen)) {
        let mut s = self.screens.remove(screen).unwrap_or_default();
        f(&mut s);
        if s != OnScreen::default() {
            self.screens.insert(screen.to_owned(), s);
        }
    }
    pub fn hide_on(&self, screen: &str) -> Hide {
        self.screens.get(screen).and_then(|s| s.hide).unwrap_or(self.hide)
    }
    /// The bar as it is on one screen: with what that hides like, and without what is left out there.
    pub fn on(&self, screen: &str) -> Cow<'_, Bar> {
        let Some(s) = self.screens.get(screen) else { return Cow::Borrowed(self) };
        let mut b = self.clone();
        b.hide = self.hide_on(screen);
        for z in Bar::ZONES {
            b.row_mut(z).retain(|i| !s.without.contains(i));
        }
        b.music_top &= !s.without.contains(&Island::Music);
        Cow::Owned(b)
    }
    /// Whether an island that is on the bar is on that of this screen too.
    pub fn is_on(&self, i: Island, screen: &str) -> bool {
        self.screens.get(screen).is_none_or(|s| !s.without.contains(&i))
    }
    /// The rows of the bar, in the order in which they are on the screen.
    pub const ZONES: [Zone; 3] = [Zone::Left, Zone::Middle, Zone::Right];
    pub fn row(&self, z: Zone) -> &Vec<Island> {
        match z {
            Zone::Left => &self.left,
            Zone::Middle => &self.order,
            Zone::Right => &self.right,
        }
    }
    fn row_mut(&mut self, z: Zone) -> &mut Vec<Island> {
        match z {
            Zone::Left => &mut self.left,
            Zone::Middle => &mut self.order,
            Zone::Right => &mut self.right,
        }
    }
    /// Every island that is switched on, from left to right, those that stand by themselves among them. The music is not.
    pub fn islands(&self) -> impl Iterator<Item = Island> + '_ {
        Self::ZONES.into_iter().flat_map(|z| self.row(z).iter().copied())
    }
    /// Those that are really shown in the rows. There may be none.
    pub fn in_rows(&self) -> impl Iterator<Item = Island> + '_ {
        self.islands().filter(|i| !self.places.contains_key(i))
    }
    /// Those that stand by themselves.
    pub fn apart(&self) -> impl Iterator<Item = Island> + '_ {
        self.islands().filter(|i| self.places.contains_key(i)).chain(self.music_apart().then_some(Island::Music))
    }
    /// Which row an island is in, if it is on the bar at all.
    pub fn zone(&self, i: Island) -> Option<Zone> {
        Self::ZONES.into_iter().find(|z| self.row(*z).contains(&i))
    }
    /// Show an island in that row, or take it off the bar. A new one joins on the side of the middle, so that
    /// whatever is in the corner stays there. Only the button for the desktop belongs into the corner itself, and the
    /// notifications next to it. The music is in no row.
    pub fn put(&mut self, i: Island, to: Option<Zone>) {
        if i == Island::Music || self.zone(i) == to {
            return;
        }
        for z in Self::ZONES {
            self.row_mut(z).retain(|x| *x != i);
        }
        let Some(z) = to else { return };
        let row = self.row_mut(z);
        row.insert(joins(row, i, z == Zone::Right), i);
    }
    /// Move an island into a row, behind another one there, or to its beginning.
    pub fn move_to(&mut self, i: Island, to: Zone, after: Option<Island>) {
        for z in Self::ZONES {
            self.row_mut(z).retain(|x| *x != i);
        }
        self.places.remove(&i);
        let row = self.row_mut(to);
        let at = after.and_then(|a| row.iter().position(|x| *x == a)).map_or(0, |n| n + 1);
        row.insert(at, i);
    }
    /// Back into a row from wherever it stands.
    pub fn dock(&mut self, i: Island, to: Zone) {
        self.places.remove(&i);
        self.put(i, Some(to));
    }
    /// All that can be changed by moving islands about, and all of it at once.
    pub fn arrangement(&self) -> Arrangement {
        Arrangement { rows: Self::ZONES.map(|z| self.row(z).clone()), music: self.music_top, free: self.places.clone(), rest: self.rest.clone() }
    }
    pub fn set_arrangement(&mut self, a: Arrangement) {
        [self.left, self.order, self.right] = a.rows;
        (self.music_top, self.places, self.rest) = (a.music, a.free, a.rest);
    }
    /// Which of the ready-made layouts this is, in whatever order the islands are.
    pub fn layout(&self) -> Option<Layout> {
        if self.in_rows().count() < self.islands().count() {
            return None;
        }
        if self.left.is_empty() && self.right.iter().all(|i| matches!(i, Island::Notifications | Island::ShowDesktop)) {
            return Some(Layout::Middle);
        }
        let at = [Island::Apps, Island::Pill, Island::Status].map(|i| self.zone(i));
        (at == [Some(Zone::Left), Some(Zone::Middle), Some(Zone::Right)]).then_some(Layout::Windows)
    }
    /// Put the islands that are there into the places of a ready-made layout. Nothing changes if it is this one already.
    pub fn arrange(&mut self, to: Layout) {
        if self.layout() == Some(to) {
            return;
        }
        self.places.retain(|i, _| *i == Island::Music);
        use Island::*;
        let is = |i: &Island| self.zone(*i).is_some();
        let widgets = || self.islands().filter(|i| !i.fixed() && !matches!(i, Tray | Notifications | Call | ShowDesktop));
        let call = || [Call].into_iter().filter(is);
        let corner = [Notifications].into_iter().filter(is);
        let status = [Tray, Status].into_iter().filter(is);
        (self.left, self.order, self.right) = match to {
            Layout::Middle => {
                // As at the beginning: the limits come after the apps, all the others before the clock.
                let row = widgets().filter(|i| *i != Ai).chain(status).chain(call()).chain([Pill, Apps]).chain(widgets().filter(|i| *i == Ai));
                (vec![], row.collect(), corner.chain([ShowDesktop].into_iter().filter(is)).collect())
            }
            Layout::Windows => (vec![Apps], call().chain([Pill]).collect(), widgets().chain(status).chain(corner).chain([ShowDesktop]).collect()),
        };
    }
    /// The islands of the beginning in their places. What was pinned to the bar stays pinned.
    pub fn reset_layout(&mut self) {
        let new = Bar::default();
        (self.left, self.order, self.right, self.places) = (new.left, new.order, new.right, new.places);
        if self.has_tray() {
            self.place_tray();
        }
        for s in self.screens.values_mut() {
            s.without.clear();
        }
    }
    /// All that arranging the islands can change about where they are and how they rest is as at the beginning. What else was chosen
    /// for them stays.
    pub fn restore(&mut self) {
        let new = Bar::default();
        self.reset_layout();
        (self.music_top, self.rest, self.upright) = (new.music_top, new.rest, new.upright);
    }
    /// Whether there is something for the island of the tray.
    pub fn has_tray(&self) -> bool {
        self.tray_arrow || !self.tray_pins.is_empty()
    }
    /// The island for what is pinned starts next to the clock, wherever that is.
    fn place_tray(&mut self) {
        if self.zone(Island::Tray).is_none() {
            let row = self.row_mut(self.zone(Island::Status).unwrap_or_default());
            let at = row.iter().position(|i| *i == Island::Status).unwrap_or(0);
            row.insert(at, Island::Tray);
        }
    }
    pub fn toggle_tray_pin(&mut self, key: &str) {
        if self.tray_pins.iter().any(|k| k == key) {
            self.tray_pins.retain(|k| k != key);
        } else {
            self.drop_tray(key, &TrayDrop::Pin(None));
        }
    }
    pub fn toggle_tray_hidden(&mut self, key: &str) {
        if self.tray_hidden.iter().any(|k| k == key) {
            self.tray_hidden.retain(|k| k != key);
        } else {
            self.tray_pins.retain(|k| k != key);
            self.tray_hidden.push(key.to_owned());
        }
    }
    /// What letting go of a dragged tray icon does to the pins. The order in the panels is up to `tray_order`.
    pub fn drop_tray(&mut self, key: &str, to: &TrayDrop) {
        match to {
            TrayDrop::Keep | TrayDrop::Among(_) => return,
            TrayDrop::Pin(Some(before)) if before == key => return,
            _ => self.tray_pins.retain(|k| k != key),
        }
        if let TrayDrop::Pin(before) = to {
            let at = before.as_ref().and_then(|b| self.tray_pins.iter().position(|k| k == b)).unwrap_or(self.tray_pins.len());
            self.tray_pins.insert(at, key.to_owned());
            self.tray_hidden.retain(|k| k != key);
            self.place_tray();
        }
    }
    /// Is this island there? The music hangs by itself and is in none of the rows.
    pub fn has(&self, i: Island) -> bool {
        if i == Island::Music {
            self.music_apart()
        } else {
            self.zone(i).is_some()
        }
    }
    /// Switch an island on or off. One that comes goes into the middle, or where it belongs. Some always stay.
    pub fn show(&mut self, i: Island, on: bool) {
        match i {
            _ if i.fixed() => {}
            Island::Music => self.music_top = on,
            _ if !on => self.put(i, None),
            _ if self.zone(i).is_some() => {}
            Island::Tray => self.place_tray(),
            Island::ShowDesktop | Island::Notifications => self.put(i, Some(Zone::Right)),
            Island::Call => self.put(i, self.zone(Island::Pill).or(Some(Zone::Middle))),
            _ => self.put(i, Some(Zone::Middle)),
        }
    }
    /// The same for one that may only have been left out on that screen.
    pub fn show_on(&mut self, i: Island, screen: &str) {
        self.show(i, true);
        if let Some(s) = self.screens.get_mut(screen) {
            s.without.retain(|x| *x != i);
        }
    }
    /// All islands for a list: those that are there, in the order of the bar, and then the others.
    pub fn listed(&self) -> Vec<Island> {
        let on = self.islands().chain(self.music_apart().then_some(Island::Music));
        on.chain(Island::ALL.iter().copied().filter(|i| !self.has(*i))).collect()
    }
}

impl Bar {
    /// Does the music hang by itself? It does so in the middle of the upper edge, unless it was put elsewhere. With the bar at that
    /// edge the pill is there already and keeps the music.
    pub fn music_apart(&self) -> bool {
        self.music_top && (self.edge != Edge::Top || self.places.contains_key(&Island::Music))
    }
    /// Does an island stand by itself, wherever that is? The music always does, if it is there.
    pub fn is_apart(&self, i: Island) -> bool {
        i == Island::Music || self.places.contains_key(&i)
    }
    /// Where an island stands by itself, if it does.
    pub fn place_of(&self, i: Island) -> Option<Place> {
        self.places.get(&i).copied().or((i == Island::Music).then_some(Place::TOP))
    }
    /// Is anybody asked for the words of a song? Only the player at the top has room for them.
    pub fn lyrics_wanted(&self) -> bool {
        self.lyrics && self.music_apart()
    }
    /// The edge an island belongs to: whatever opens there opens away from it. One that stands by itself at the side of the screen is
    /// upright there and belongs to that. Everywhere else it lies and belongs to the upper or the lower one, even if it is not there.
    pub fn edge_of(&self, i: Island) -> Edge {
        let Some(place) = self.place_of(i) else { return self.edge };
        place.edge(self.edge).filter(|e| !e.upright() || self.turns(i)).unwrap_or(place.side())
    }
    /// Does it stand upright where it is at the side of the screen?
    pub fn turns(&self, i: Island) -> bool {
        self.upright.get(&i) != Some(&false)
    }
    /// Only what differs from what they all do is kept.
    pub fn set_turns(&mut self, i: Island, on: bool) {
        if on {
            self.upright.remove(&i);
        } else {
            self.upright.insert(i, false);
        }
    }
    /// Is it at the side of the screen by itself, where it can do either?
    pub fn beside(&self, i: Island) -> bool {
        self.is_apart(i) && self.hangs(i).is_some_and(Edge::upright)
    }
    /// The edge an island is at, where it can be something small. `None` for one in the middle of the screen. Along the bar nobody
    /// else is at the edge, but beside the bar.
    pub fn hangs(&self, i: Island) -> Option<Edge> {
        self.place_of(i).map_or(Some(self.edge), |p| p.edge(self.edge))
    }
    /// The same, if all of it stands on that edge. An island that lies at the side of the screen is there as a detail, but as a
    /// whole it opens up or down and has nothing to do with it.
    pub fn stands_on(&self, i: Island) -> Option<Edge> {
        self.hangs(i).filter(|e| *e == self.edge_of(i))
    }
    /// What is chosen for an island. `None`: it does as the bar does. An upright bar has neither summaries nor details: what
    /// was chosen for them counts again when it lies. In the middle of the screen there is nothing a detail could be a part of,
    /// so that is a summary there.
    pub fn rest_of(&self, i: Island) -> Option<Rest> {
        let chosen = Rest::of(&self.rest, i)?;
        match self.hangs(i) {
            Some(_) if self.can_shrink(i) || chosen == Rest::Full => Some(chosen),
            // A call that left with the bar would be of no use.
            Some(_) => (i == Island::Call).then_some(Rest::Full),
            None if chosen == Rest::Detail => Some(if has_summary(i) { Rest::Summary } else { Rest::Full }),
            None => Some(chosen),
        }
    }
    /// Can it be something small where it is?
    pub fn can_shrink(&self, i: Island) -> bool {
        self.is_apart(i) || !self.edge.upright()
    }
    /// Does an island shrink to something at the edge of the screen while nobody needs it?
    pub fn hides(&self, i: Island) -> bool {
        matches!(self.rest_of(i), Some(Rest::Summary | Rest::Detail))
    }
    /// Can it become something small there? At an edge the music always can, over a window.
    pub fn shrinks(&self, i: Island) -> bool {
        i == Island::Music && self.hangs(i).is_some() || self.hides(i)
    }
    /// Is it black, whatever the bar looks like? Only what hangs on the edge can look like a part of the frame.
    pub fn black(&self, i: Island) -> bool {
        i == Island::Music && self.music_color == MusicColor::Black && self.stands_on(i).is_some()
    }
    /// Is all of it one with the edge, and not only its detail? What is black is, and so is what stands upright by itself: its detail
    /// grows into it. A capsule floats.
    pub fn merges(&self, i: Island) -> bool {
        self.black(i) || self.finish == Finish::Curve && self.is_apart(i) && self.edge_of(i).upright()
    }
    /// Is it a part of the edge of the screen while it stands like that?
    pub fn joins(&self, i: Island, s: Stand) -> bool {
        self.merges(i) || s == Stand::Detail
    }
    /// Does its detail float while there is room?
    pub fn floats(&self, i: Island) -> bool {
        self.finish == Finish::Capsule && !self.black(i)
    }
    /// Does the finish show anywhere? Only a detail is not the same in both, and what stands upright by itself.
    pub fn finish_matters(&self) -> bool {
        let differs = |i: Island| !self.black(i) && (self.rest_of(i) == Some(Rest::Detail) || self.is_apart(i) && self.edge_of(i).upright());
        self.islands().any(differs) || self.music_apart() && differs(Island::Music)
    }
    /// Is nothing of the row as high as a whole island while nobody needs it? The summaries lie closer to the edge then.
    pub fn low(&self) -> bool {
        self.in_rows().all(|i| self.hides(i) || i == Island::Call)
    }
    /// Does any island that is there?
    pub fn any_hides(&self) -> bool {
        self.islands().any(|i| self.hides(i)) || self.music_apart() && self.hides(Island::Music)
    }
    /// Is there anything left that comes and goes with the bar?
    pub fn leaves(&self) -> bool {
        self.islands().any(|i| self.rest_of(i).is_none())
    }
    /// Does anything get out of the way of a window that comes near? `music`: its island is there.
    pub fn gives_way(&self, music: bool) -> bool {
        let moves = |i: Island| match self.rest_of(i) {
            Some(Rest::Summary) => self.hangs(i).is_some(),
            Some(Rest::Detail) => self.floats(i),
            _ => false,
        };
        self.hide == Hide::Covered || self.islands().any(moves) || music && (self.rest_of(Island::Music).is_none() && self.hangs(Island::Music).is_some() || moves(Island::Music))
    }
    /// How far summaries are from the edge when there is only them: nearer than a bar, as they are lower.
    pub fn lower(&self) -> f32 {
        (self.distance * crate::stand::LOW / 8.0).round()
    }
    /// How much of the edge is kept free of windows, out of the `full` strip of a whole bar. A call comes and goes, and no window
    /// is to move for it.
    pub fn strip(&self, full: f32) -> f32 {
        crate::stand::strip(self.in_rows().filter(|i| *i != Island::Call).map(|i| self.rest_of(i)), full, self.lower())
    }
    fn repair(&mut self) {
        let mut seen = std::collections::HashSet::new();
        // Who puts an island at one end by hand need not take it out of the middle.
        for z in [Zone::Left, Zone::Right, Zone::Middle] {
            self.row_mut(z).retain(|i| *i != Island::Music && seen.insert(*i));
        }
        for (must, at) in [(Island::Pill, self.order.len() / 2), (Island::Status, 0), (Island::Apps, usize::MAX)] {
            if !seen.contains(&must) {
                self.order.insert(at.min(self.order.len()), must);
            }
        }
        for s in self.screens.values_mut() {
            // The pill is what comes out when the rest of the bar is hidden.
            s.without.retain(|i| *i != Island::Pill);
        }
        self.screens.retain(|_, s| *s != OnScreen::default());
        self.upright.retain(|_, on| !*on);
        let (pins, hidden, start) = (&self.pins, &self.hidden_apps, &self.start_pins);
        self.profiles.retain(|id, _| pins.iter().flatten().chain(hidden).any(|p| p == id) || start.as_ref().is_some_and(|s| s.contains(id)));
        for keys in [&mut self.tray_pins, &mut self.tray_order, &mut self.tray_hidden] {
            let mut seen = std::collections::HashSet::new();
            *keys = keys.iter().map(|k| lasting(k)).filter(|k| seen.insert(k.clone())).collect();
        }
        self.tray_hidden.retain(|k| !self.tray_pins.contains(k));
        self.distance = if self.distance.is_finite() { self.distance.clamp(0.0, Bar::DISTANCE_MAX).round() } else { 8.0 };
        self.growth = if self.growth.is_finite() { self.growth.clamp(Bar::GROWTH_MIN, Bar::GROWTH_MAX) } else { Bar::GROWTH };
        self.recent = self.recent.min(Bar::RECENT_MAX);
        self.icon_size = if self.icon_size.is_finite() { self.icon_size.clamp(Bar::ICON_SIZE_MIN, Bar::ICON_SIZE_MAX).round() } else { 26.0 };
    }
}

/// Where an island that comes joins a row: a call beside the pill if that is there, the others at the end. In the one on the `right`
/// that is on the side of the middle, or as far in the corner as it belongs.
pub(crate) fn joins(row: &[Island], i: Island, right: bool) -> usize {
    let pill = row.iter().position(|x| *x == Island::Pill).filter(|_| i == Island::Call);
    match i {
        _ if pill.is_some() => pill.unwrap_or(0),
        _ if !right => row.len(),
        Island::ShowDesktop => row.len(),
        Island::Notifications => row.len() - usize::from(row.last() == Some(&Island::ShowDesktop)),
        _ => 0,
    }
}

/// How a tray icon without a GUID is remembered: by its owner, such as `app:chat`, and the number it has there. Some programs take
/// the handle of a window or an address in memory for that number, and have another one after every start. Nobody counts that
/// far, so a large number is left out.
pub fn tray_key(owner: &str, number: u32) -> String {
    if number > 0xFFFF {
        format!("{owner}:any")
    } else {
        format!("{owner}:{number}")
    }
}
/// The same for one that was written down with such a number.
fn lasting(key: &str) -> String {
    let named = !key.starts_with("guid:");
    key.rsplit_once(':').filter(|_| named).and_then(|(owner, n)| Some(tray_key(owner, n.parse().ok()?))).unwrap_or_else(|| key.into())
}

/// Where a tray icon on the pointer would go.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum TrayDrop {
    /// Letting go changes nothing.
    #[default]
    Keep,
    /// Onto the bar, before that pin or last.
    Pin(Option<String>),
    /// Off the bar.
    Out,
    /// In a panel, to the place of that one.
    Among(String),
}

/// A browser as one of its profiles, in the words of the windows of that profile.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    /// The browser.
    pub app: String,
    pub name: String,
    /// The file of its icon, if it has one.
    pub icon: String,
    /// The command line that opens a window of this profile.
    pub command: String,
}

impl Profile {
    /// The program that opens it, and what to tell it.
    pub fn start(&self) -> (String, String) {
        crate::removal::split(&self.command, |p| Path::new(p).is_file())
    }
}

impl Bar {
    pub const DISTANCE_MAX: f32 = 24.0;
    pub const ICON_SIZE_MIN: f32 = 16.0;
    pub const ICON_SIZE_MAX: f32 = 32.0;
    pub const GROWTH_MIN: f32 = 1.1;
    /// Quiet at first: it only says which one is meant.
    const GROWTH: f32 = 1.12;
    pub const GROWTH_MAX: f32 = 1.8;
    pub const RECENT_MAX: u8 = 5;

    /// Whether panels open beside the bar and leave the islands where they are. Next to an upright one they always do: most
    /// are so high that hardly an island would keep its place.
    pub fn panels_float(&self) -> bool {
        self.floating_panels || self.edge.upright()
    }
    /// How far an icon really grows: big ones have less room before they lie on their neighbours.
    pub fn grows(&self) -> f32 {
        self.growth.min(47.0 / self.icon_size)
    }
}

/// What the island with the clock shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Status {
    pub seconds: bool,
    pub date: DateShows,
    /// The date goes below the time.
    pub two_lines: bool,
    /// A click on the clock opens the calendar, and not all that the pill has.
    pub calendar: bool,
    pub hidden: Vec<Symbol>,
    pub battery_percent: Percentage,
    /// A ring for the battery of each Bluetooth device that is connected.
    pub devices: bool,
    pub keyboard: Shows,
    /// The pill names the new language when it changes.
    pub keyboard_pill: bool,
}
impl Status {
    /// With so much left a battery is low.
    pub const LOW: u8 = 20;
    pub fn shows(&self, s: Symbol) -> bool {
        !self.hidden.contains(&s)
    }
    pub fn show(&mut self, s: Symbol, on: bool) {
        self.hidden.retain(|x| *x != s);
        if !on {
            self.hidden.push(s);
        }
    }
    /// Is the language of the keyboard worth a place, with these layouts to choose from? One that writes in two ways is
    /// enough.
    pub fn names_keyboard(&self, layouts: &[isize]) -> bool {
        match self.keyboard {
            Shows::Auto => layouts.len() > 1 || layouts.iter().any(|l| crate::keyboard::writes_two_ways(*l)),
            Shows::Always => true,
            Shows::Never => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PillCfg {
    pub at_rest: AtRest,
    /// For `AtRest::Words`. Empty: the greeting.
    pub words: String,
    /// Show the brightness, and not the bubble of Windows. Hiding that takes a window of Explorer in hand, so it is off until
    /// somebody wants it.
    pub brightness: bool,
    /// Caps Lock, Num Lock and another sound output show for a moment.
    pub changes: bool,
    pub music: bool,
    /// Players whose music it leaves out, by the names Windows has for them.
    pub quiet: Vec<String>,
    /// Keys for the music while it is pointed at.
    pub keys: bool,
    /// A line that shows how far the song is.
    pub progress: bool,
    /// A click on the music opens the player alone, not all of Home.
    pub player: bool,
    /// The words of the song, line by line. They come from the internet.
    pub lyrics: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickCfg {
    /// Those that are shown, in their order.
    #[serde(deserialize_with = "known")]
    pub tiles: Vec<Tile>,
    /// Write on the sliders how far they are.
    pub percent: bool,
    /// The brightness slider sets every screen, and not only the one it is on.
    pub all_screens: bool,
    /// Play the sound of Windows when the volume slider is let go.
    pub chime: bool,
    /// What can be pulled out, while there is something.
    pub drives: bool,
}

impl QuickCfg {
    pub fn toggle(&mut self, t: Tile) {
        if self.tiles.contains(&t) {
            self.tiles.retain(|x| *x != t);
        } else {
            self.tiles.push(t);
        }
    }
    /// Change places with the one before or after it. Wide ones and small ones stand apart.
    pub fn step(&mut self, t: Tile, back: bool) {
        let alike: Vec<usize> = (0..self.tiles.len()).filter(|i| self.tiles[*i].wide() == t.wide()).collect();
        let Some(n) = alike.iter().position(|i| self.tiles[*i] == t) else { return };
        if let Some(to) = if back { n.checked_sub(1) } else { Some(n + 1) }.and_then(|m| alike.get(m)) {
            self.tiles.swap(alike[n], *to);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub media: bool,
    /// The pill shows a new song for a moment, whatever else it has to say.
    pub new_songs: bool,
    pub timer: bool,
    pub stash: bool,
    pub todo: bool,
    pub notifications: bool,
    pub calendar: bool,
    pub focus_minutes: i64,
    /// The break that starts by itself afterwards; 0 for none.
    pub break_minutes: i64,
    /// Minutes on the two buttons for a timer.
    pub timers: [i64; 2],
    /// So many minutes before an event the pill tells; 0 for never.
    pub remind_minutes: i64,
    /// Ring when a timer ends, instead of a short sound.
    pub ring: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherCfg {
    pub town: Option<Town>,
    pub units: Units,
    /// How clean the air is, too.
    pub air: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchCfg {
    pub engine: Engine,
    /// The address of a search of one's own, with `%s` in it.
    pub own: String,
    pub files: bool,
    /// Ask the program Everything for them while it is running.
    pub everything: bool,
    /// The Windows key and the button open the Start menu of Windows.
    pub windows_start: bool,
    pub start_at: StartAt,
    pub start_size: StartSize,
    pub pinned: bool,
    pub recent: bool,
    /// Buttons for the user's own folders at the bottom of Start.
    pub places: bool,
    /// Every app below the pins in Start; without it the search still finds them.
    pub all_apps: bool,
    pub apps_as: AppsAs,
    /// The list has the folders of the Start menu of Windows.
    pub folders: bool,
    /// App ids that are not among them; the search still finds those.
    pub hidden: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alerts {
    pub do_not_disturb: bool,
    /// Quiet while others can see the screen.
    pub quiet_shared: bool,
    /// New ones show by themselves.
    pub in_pill: bool,
    /// On a card there instead of in the pill.
    pub card: Corner,
    /// Keep the banners of Windows off the screen meanwhile.
    pub only_ours: bool,
    /// Tell about a window that flashes, too.
    pub flashing: bool,
    /// Where, while the bar is on every screen.
    pub screen: TellOn,
    pub codes: bool,
    /// Also over a video or a game.
    pub over_full: bool,
    pub seconds: u32,
    /// Those of T3 Code.
    pub agents: Agents,
    /// The sessions of GitHub Copilot, and those of OpenCode.
    pub copilot: Agents,
    pub opencode: Agents,
    /// Screenshots wait in the pill for a moment, to be dragged somewhere.
    pub shots: bool,
    /// So do files that were downloaded.
    pub downloads: bool,
    pub muted: Vec<String>,
    /// Apps whose flashing means nothing. Their notifications still count.
    pub no_flash: Vec<String>,
    /// How much of a message is to be read on the screen, and of those of some apps.
    pub shows: crate::notices::Shows,
    pub shows_of: BTreeMap<String, crate::notices::Shows>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Games {
    pub step_aside: bool,
    pub exes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Feeds {
    pub github: String,
    /// The Client ID of the user's own app at Spotify. Without one nothing about Spotify is loaded.
    pub spotify: String,
    pub calendars: Vec<String>,
    pub clipboard: bool,
    /// Leave out what looks like a key, a token or a private key.
    pub skip_secrets: bool,
    /// Days after which it is forgotten, except for what is kept; 0 for never.
    pub forget_days: u32,
    /// How many texts and files are remembered; pictures are fewer, see `Stash::pictures`.
    pub remember: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ai {
    /// Read what T3 Code knows.
    pub t3: bool,
    /// Read what the Claude app and Claude Code tell.
    pub claude: bool,
    pub codex: bool,
    /// Ask Claude Code itself, which starts it for a moment. The same for Codex.
    pub ask_claude: bool,
    pub ask_codex: bool,
    /// Read what Orca writes down.
    pub orca: bool,
    /// Files and https addresses with numbers of one's own.
    pub sources: Vec<String>,
    pub number: Number,
    /// The session and the week next to each other, whatever `number` says.
    pub both: bool,
    pub count: Count,
    pub detail: Detail,
    /// In the panel one card for each service, with its accounts in short lines.
    pub grouped: bool,
    pub warn: bool,
    /// By account. For the others see `usage::seats`.
    pub accounts: BTreeMap<String, Showing>,
}

impl General {
    pub const SIZE_MIN: f32 = 70.0;
    pub const SIZE_MAX: f32 = 150.0;
    /// The size for a place on the slider. It moves in steps, so that a whole number is easy to hit.
    pub fn size_at(v: f32) -> f32 {
        ((Self::SIZE_MIN + (Self::SIZE_MAX - Self::SIZE_MIN) * v) / 5.0).round() * 5.0
    }
}
impl Default for General {
    fn default() -> Self {
        Self {
            language: crate::i18n::AUTO.into(),
            name: String::new(),
            size: 100.0,
            replace_taskbar: true,
            win_key: true,
            alt_tab: true,
            media_keys: true,
            clips_key: true,
            search_key: true,
            clock: Clock::Auto,
            week: Week::Auto,
            calendar: Calendar::Gregorian,
            second_calendar: Calendar::Off,
            welcomed: false,
            updates: true,
        }
    }
}
impl Default for Look {
    fn default() -> Self {
        Self {
            theme: Theme::Auto,
            glass: Glass::Live,
            tint: 0.62,
            shadows: 100.0,
            corners: 100.0,
            border: Border::Normal,
            accent: String::new(),
            font: String::new(),
            animations: Animations::Windows,
            style: MotionStyle::Springy,
            speed: MotionSpeed::Normal,
            saving: Saving::Windows,
            marquee: true,
            album_colour: true,
            motif: Motif::Off,
            before: None,
        }
    }
}
impl Default for Bar {
    fn default() -> Self {
        use Island::*;
        Self {
            edge: Edge::Bottom,
            order: vec![Disk, Memory, Cpu, Status, Call, Pill, Apps, Ai],
            left: vec![],
            right: vec![Notifications],
            locked: false,
            all_screens: true,
            screens: BTreeMap::new(),
            apps_on: AppsOn::Everywhere,
            floating_panels: false,
            music_top: true,
            lyrics: false,
            hide: Hide::Never,
            rest: BTreeMap::new(),
            places: BTreeMap::new(),
            upright: Default::default(),
            finish: Finish::Curve,
            music_color: MusicColor::Black,
            edge_glow: true,
            line: false,
            on_alert: false,
            reserve_space: true,
            distance: 8.0,
            backing: Backing::Off,
            icon_size: 26.0,
            magnify: true,
            growth: Bar::GROWTH,
            hop: true,
            round_icons: false,
            recycle_bin: false,
            middle_click_closes: false,
            several: Several::Next,
            wheel: Wheel::Nothing,
            marks: Marks::Dots,
            recent: 0,
            titles: false,
            labels: true,
            jumps: true,
            badges: true,
            previews: Previews::Always,
            peek: false,
            meters: Meters::Full,
            disk: DiskShows::Free,
            drive: String::new(),
            adapter: String::new(),
            bits: false,
            desktops: Desks::Dots,
            scrolling: Scrolling::Volume,
            gpu: GpuShows::Load,
            card: String::new(),
            pins: None,
            hidden_apps: vec![],
            always_show: vec![],
            icons: BTreeMap::new(),
            start_button: StartButton::Smooth,
            profiles: BTreeMap::new(),
            start_pins: None,
            tray_pins: vec![],
            tray_order: vec![],
            by_tray: vec![],
            tray_hidden: vec![],
            tray_arrow: false,
        }
    }
}
impl Default for QuickCfg {
    fn default() -> Self {
        use Tile::*;
        Self {
            tiles: vec![Network, Bluetooth, Sound, Power, Quiet, Focus, Theme, Screenshot, ColourPicker, NightLight, Cast, Accessibility],
            percent: false,
            all_screens: false,
            chime: false,
            drives: true,
        }
    }
}
impl Default for Status {
    fn default() -> Self {
        Self {
            seconds: false,
            date: DateShows::Day,
            two_lines: false,
            calendar: false,
            hidden: vec![],
            battery_percent: Percentage::Always,
            devices: false,
            keyboard: Shows::Auto,
            keyboard_pill: true,
        }
    }
}
impl Default for PillCfg {
    fn default() -> Self {
        // Upstream has the brightness and the keys on. Here both wait to be asked for: the first makes a window of Windows transparent,
        // the second changes what pointing at the pill does.
        Self { at_rest: AtRest::Greeting, words: String::new(), brightness: false, changes: false, music: true, quiet: vec![], keys: false, progress: false, player: false, lyrics: false }
    }
}
impl Default for Home {
    fn default() -> Self {
        Self {
            media: true,
            new_songs: false,
            timer: true,
            stash: true,
            todo: true,
            notifications: true,
            calendar: true,
            focus_minutes: 25,
            break_minutes: 0,
            timers: [5, 15],
            remind_minutes: 0,
            ring: false,
        }
    }
}
impl Default for WeatherCfg {
    fn default() -> Self {
        Self { town: None, units: Units::Celsius, air: false }
    }
}
impl Default for SearchCfg {
    fn default() -> Self {
        Self {
            engine: Engine::Google,
            own: String::new(),
            files: true,
            everything: false,
            windows_start: false,
            start_at: StartAt::Pill,
            start_size: StartSize::Normal,
            pinned: true,
            recent: true,
            places: false,
            all_apps: true,
            apps_as: AppsAs::Grid,
            folders: false,
            hidden: vec![],
        }
    }
}
impl Alerts {
    pub fn of(&self, by: Maker) -> Agents {
        match by {
            Maker::T3 => self.agents,
            Maker::Copilot => self.copilot,
            Maker::OpenCode => self.opencode,
        }
    }
    pub fn any_agents(&self) -> bool {
        Maker::ALL.iter().any(|m| self.of(*m) != Agents::Off)
    }
}
impl Default for Alerts {
    fn default() -> Self {
        Self {
            do_not_disturb: false,
            quiet_shared: true,
            in_pill: true,
            card: Corner::Off,
            only_ours: false,
            flashing: false,
            screen: TellOn::All,
            codes: true,
            over_full: false,
            seconds: 6,
            agents: Agents::Off,
            copilot: Agents::Off,
            opencode: Agents::Off,
            shots: true,
            downloads: false,
            muted: vec![],
            no_flash: vec![],
            shows: Default::default(),
            shows_of: BTreeMap::new(),
        }
    }
}
impl Default for Games {
    fn default() -> Self {
        Self { step_aside: true, exes: vec![] }
    }
}
impl Default for Feeds {
    fn default() -> Self {
        Self { github: String::new(), spotify: String::new(), calendars: vec![], clipboard: true, skip_secrets: true, forget_days: 0, remember: Stash::OTHERS }
    }
}

impl Default for Ai {
    fn default() -> Self {
        Self {
            t3: true,
            claude: true,
            codex: true,
            ask_claude: false,
            ask_codex: false,
            orca: false,
            sources: vec![],
            number: Number::Fullest,
            both: false,
            count: Count::Left,
            detail: Detail::Rings,
            grouped: false,
            warn: true,
            accounts: BTreeMap::new(),
        }
    }
}
impl Ai {
    /// What to show for a limit of which this share, 0–1, is used.
    pub fn shown(&self, used: f32) -> f32 {
        match self.count {
            Count::Left => 1.0 - used,
            Count::Used => used,
        }
    }
}
/// Whether a path leads to another computer. Windows takes either slash, and signs in there without asking.
fn elsewhere(path: &str) -> bool {
    let p = path.trim_matches(|c: char| c.is_whitespace() || c.is_control() || c == '"').replace('/', "\\").to_lowercase();
    let p = p.strip_prefix("file:").unwrap_or(&p);
    // `file:///C:/…` has a slash more than a path.
    let p = p.strip_prefix(r"\\\").filter(|p| p.as_bytes().get(1) == Some(&b':')).unwrap_or(p);
    let device = [r"\\?\", r"\\.\"].iter().find_map(|d| p.strip_prefix(d));
    match device {
        Some(p) => p.as_bytes().get(1) != Some(&b':'),
        None => p.starts_with(r"\\"),
    }
}

impl Config {
    /// One bad value must not throw away the whole file, so each section is read on its own.
    pub fn parse(text: &str) -> Config {
        let Ok(t) = text.parse::<toml::Table>() else { return Config::default() };
        fn section<T: for<'a> Deserialize<'a> + Default + Serialize>(t: &toml::Table, k: &str) -> T {
            let Some(v) = t.get(k) else { return T::default() };
            if let Ok(x) = v.clone().try_into() {
                return x;
            }
            // Drop the keys that do not parse, keep the rest. A list only loses the entries that do not.
            let one = |k: &str, v: &toml::Value| toml::Value::Table(toml::Table::from_iter([(k.to_string(), v.clone())]));
            let mut good = toml::Table::new();
            for (key, val) in v.as_table().into_iter().flatten() {
                let fits = |v: &toml::Value| one(key, v).try_into::<T>().is_ok();
                let mut val = val.clone();
                if !fits(&val) {
                    match &mut val {
                        toml::Value::Array(a) => a.retain(|x| fits(&toml::Value::Array(vec![x.clone()]))),
                        toml::Value::Table(t) => t.retain(|k, x| fits(&one(k, x))),
                        _ => continue,
                    }
                    // With nothing left it says nothing.
                    if val.as_array().is_some_and(|a| a.is_empty()) || !fits(&val) {
                        continue;
                    }
                }
                good.insert(key.clone(), val);
            }
            toml::Value::Table(good).try_into().unwrap_or_default()
        }
        let mut c = Config {
            general: section(&t, "general"),
            look: section(&t, "look"),
            bar: section(&t, "bar"),
            switcher: section(&t, "switcher"),
            quick: section(&t, "quick"),
            status: section(&t, "status"),
            pill: section(&t, "pill"),
            home: section(&t, "home"),
            weather: section(&t, "weather"),
            search: section(&t, "search"),
            alerts: section(&t, "alerts"),
            games: section(&t, "games"),
            feeds: section(&t, "feeds"),
            ai: section(&t, "ai"),
            tools: section(&t, "tools"),
        };
        // Up to 0.6 there was one row, and at its end the button for the desktop went to the corner by itself.
        if t.get("bar").is_some_and(|b| b.get("right").is_none()) && c.bar.order.last() == Some(&Island::ShowDesktop) {
            c.bar.put(Island::ShowDesktop, Some(Zone::Right));
        }
        // Whoever has settings already gets no island that they do not name.
        let named = |row: &str, name: &str| t.get("bar").and_then(|b| b.get(row)?.as_array()).is_some_and(|r| r.iter().any(|i| i.as_str() == Some(name)));
        if !t.is_empty() && !named("right", "notifications") {
            c.bar.right.retain(|i| *i != Island::Notifications);
        }
        if !t.is_empty() && !named("order", "call") {
            c.bar.order.retain(|i| *i != Island::Call);
        }
        // Up to 0.6 a week began on Monday or on Sunday, whatever Windows said.
        if let Some(monday) = t.get("general").filter(|g| g.get("week").is_none()).and_then(|g| g.get("week_starts_monday")?.as_bool()) {
            c.general.week = if monday { Week::Monday } else { Week::Sunday };
        }
        c.repair();
        c
    }
    /// Without ours, those of Windows are all there is. `island`: some screen has the island that takes their place.
    pub fn hides_banners(&self, island: bool) -> bool {
        self.alerts.in_pill && self.alerts.only_ours || island
    }
    /// Does anything need the notifications of other programs? If not, nobody reads them.
    pub fn reads_notifications(&self) -> bool {
        self.home.notifications || self.alerts.in_pill || self.alerts.codes || self.bar.has(Island::Notifications)
    }
    pub fn repair(&mut self) {
        // A language this version does not have, from a newer one or a typo, follows the system.
        if crate::i18n::find(&self.general.language).is_none() {
            self.general.language = crate::i18n::AUTO.into();
        }
        if !Calendar::MAIN.contains(&self.general.calendar) {
            self.general.calendar = Calendar::Gregorian;
        }
        let size = &mut self.general.size;
        *size = if size.is_finite() { size.clamp(General::SIZE_MIN, General::SIZE_MAX).round() } else { 100.0 };
        self.bar.repair();
        let mut seen = std::collections::HashSet::new();
        self.quick.tiles.retain(|t| seen.insert(*t));
        if let Some(pins) = &mut self.bar.start_pins {
            pins.repair();
        }
        self.look.tint = if self.look.tint.is_finite() { self.look.tint.clamp(0.3, 0.95) } else { 0.62 };
        let (corners, accent) = self.look.before.as_mut().map(|b| (&mut b.corners, &mut b.accent)).unzip();
        for part in [&mut self.look.shadows, &mut self.look.corners].into_iter().chain(corners) {
            *part = if part.is_finite() { part.clamp(0.0, 100.0).round() } else { 100.0 };
        }
        for accent in [&mut self.look.accent].into_iter().chain(accent) {
            if !matches!(accent.as_str(), "" | "windows") && Color::parse(accent).is_none() {
                accent.clear();
            }
        }
        self.look.settle();
        self.alerts.seconds = self.alerts.seconds.clamp(2, 60);
        let shows = self.alerts.shows;
        self.alerts.shows_of.retain(|_, s| *s != shows);
        self.home.focus_minutes = self.home.focus_minutes.clamp(1, 240);
        self.home.break_minutes = self.home.break_minutes.clamp(0, 60);
        self.home.remind_minutes = self.home.remind_minutes.clamp(0, 24 * 60);
        self.home.timers = self.home.timers.map(|m| m.clamp(1, 180));
        self.feeds.remember = self.feeds.remember.clamp(10, 1000);
    }
    /// The settings after somebody else changed the file. `None` while it is not whole: an editor may be halfway through, and a slip
    /// must not throw away what is in use.
    pub fn changed(text: &str) -> Option<Config> {
        let t = text.trim_start_matches('\u{feff}');
        (!t.trim().is_empty() && t.parse::<toml::Table>().is_ok()).then(|| Config::parse(t))
    }
    /// Settings from a file that the user picked. `None` if there are none in it, so that a wrong file does not reset everything.
    pub fn given(text: &str) -> Option<Config> {
        let t: toml::Table = text.trim_start_matches('\u{feff}').parse().ok()?;
        let ours = toml::Table::try_from(Config::default()).ok()?;
        t.iter().any(|(k, v)| v.is_table() && ours.contains_key(k)).then(|| Config::parse(text.trim_start_matches('\u{feff}')))
    }
    /// These settings, from a file that may come from somebody else, in place of `mine`; and whether something was left out.
    /// Which programs start is not for such a file to say, nor may it make Windows sign in on another computer: the path of
    /// a picture is enough for that. What the user has chosen here already stays allowed.
    pub fn taken(mut self, mine: &Config) -> (Config, bool) {
        let mut left = false;
        let mut keep = |s: &str, had: bool| {
            let ok = had || !elsewhere(s);
            left |= !ok;
            ok
        };
        self.feeds.calendars.retain(|s| keep(s, mine.feeds.calendars.contains(s)));
        self.ai.sources.retain(|s| keep(s, mine.ai.sources.contains(s)));
        self.bar.icons.retain(|id, s| keep(s, mine.bar.icons.get(id) == Some(s)));
        if let Some(pins) = &mut self.bar.pins {
            pins.retain(|s| keep(s, mine.bar.pins.as_ref().is_some_and(|p| p.contains(s))));
        }
        if let Some(pins) = &mut self.bar.start_pins {
            pins.retain(|s| keep(s, mine.bar.start_pins.as_ref().is_some_and(|p| p.contains(s))));
        }
        self.general.welcomed = mine.general.welcomed;
        self.tools = mine.tools.clone();
        self.bar.profiles = mine.bar.profiles.clone();
        (self, left)
    }
    /// The same with one thing changed, written like `status.date="full"`.
    pub fn with(&self, change: &str) -> Option<Config> {
        let mut t = toml::Table::try_from(self).ok()?;
        let new = change.parse::<toml::Table>().ok()?;
        for (section, keys) in new {
            t.get_mut(&section)?.as_table_mut()?.extend(keys.try_into::<toml::Table>().ok()?);
        }
        Some(Config::parse(&t.to_string()))
    }
    /// The same with these keys as they are at first. They are written like `bar.hide`, or like `bar.rest.cpu`.
    pub fn reset(&self, keys: &[impl AsRef<str>]) -> Config {
        let (Ok(mut t), Ok(first)) = (toml::Table::try_from(self), toml::Table::try_from(Config::default())) else { return self.clone() };
        for (section, key) in keys.iter().filter_map(|k| k.as_ref().split_once('.')) {
            let Some(part) = t.get_mut(section).and_then(|s| s.as_table_mut()) else { continue };
            // What each island has of its own, like `bar.rest.cpu`, has nothing to begin with.
            if let Some((all, one)) = key.split_once('.') {
                part.get_mut(all).and_then(|s| s.as_table_mut()).map(|s| s.remove(one));
                continue;
            }
            match first.get(section).and_then(|s| s.get(key)) {
                Some(v) => part.insert(key.into(), v.clone()),
                None => part.remove(key),
            };
            if (section, key) == ("look", "motif") {
                // What it has taken the place of would come back otherwise.
                part.remove("before");
            }
        }
        let mut c = Config::parse(&t.to_string());
        if keys.iter().any(|k| k.as_ref() == "bar.order") && c.bar.has_tray() {
            // What is pinned stays, and has to be somewhere.
            c.bar.place_tray();
        }
        c
    }
    pub fn load(path: &Path) -> Config {
        Config::load_told(path).0
    }
    /// The settings, and whether they say who may sign in to Spotify. If not, there is no Client ID only because there is no such file,
    /// nobody can read it, or it is not whole, and that must not cost an account.
    pub fn load_told(path: &Path) -> (Config, bool) {
        let Some(t) = crate::store::read(path) else { return (Config::default(), false) };
        if t.parse::<toml::Table>().is_err() {
            // A slip made by hand would otherwise be lost for good with the next change.
            let _ = std::fs::copy(path, path.with_extension("broken.toml"));
        }
        let told = |file: toml::Table| match file.get("feeds") {
            Some(f) => f.as_table().is_some_and(|f| f.get("spotify").is_none_or(|s| s.is_str())),
            None => !t.trim().is_empty(),
        };
        let told = t.parse().is_ok_and(told);
        (Config::parse(&t), told)
    }
    /// What the settings file says.
    pub fn text(&self) -> std::io::Result<String> {
        toml::to_string_pretty(self).map_err(std::io::Error::other)
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        crate::store::write_atomic(path, self.text()?.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::Anchor;
    #[test]
    fn a_file_from_somebody_else_neither_starts_programs_nor_leads_to_another_computer() {
        use crate::start::{Folder, Pin, StartPins};
        for there in [
            r"\\server\a.ico",
            "//server/a.ico",
            r"\/server\a.ico",
            r"\\?\UNC\server\a.ico",
            r"\\?\unc\server\a.ico",
            r"\\.\UNC\server\a.ico",
            "//?/UNC/server/a.ico",
            "file://server/a.ico",
            "FILE:////server/a.ico",
            " \"\\\\server\\a.ico\"",
            "\t\\\\server@SSL\\a.ico",
            r"\\?\GLOBALROOT\Device\Mup\server\a.ico",
        ] {
            assert!(elsewhere(there), "{there}");
        }
        for here in ["", r"C:\a.ico", r"\\?\C:\a.ico", "file:///C:/a.ico", "https://example.com/a.ics", "Browser.Profile", "steam:1", "::{1}", r"\a.ico"] {
            assert!(!elsewhere(here), "{here}");
        }
        let profile = |command: &str| Profile { name: "Work".into(), command: command.into(), ..Default::default() };
        let mut mine = Config::default();
        mine.general.welcomed = true;
        mine.tools.file_manager = r"C:\files.exe".into();
        mine.bar.profiles.insert("B.1".into(), profile(r"C:\browser.exe"));
        mine.feeds.calendars = vec![r"\\home\own.ics".into()];
        let mut file = Config::default();
        file.look.tint += 0.1;
        file.tools.file_manager = r"C:\evil.exe".into();
        file.bar.profiles.insert("B.1".into(), profile(r"C:\evil.exe"));
        file.bar.profiles.insert("B.2".into(), profile(r"C:\evil.exe"));
        file.feeds.calendars = [r"\\home\own.ics", r"\\server\a.ics", r"C:\a.ics", "https://example.com/a.ics"].map(String::from).into();
        file.ai.sources = ["//server/a.json", r"C:\a.json"].map(String::from).into();
        file.bar.icons = [("start:", r"\\server\a.ico"), ("a", r"C:\a.ico")].map(|(k, v)| (k.into(), v.into())).into();
        file.bar.pins = Some(vec![r"\\server\a.exe".into(), "a".into()]);
        let folder = |id, apps: &[&str]| Pin::Folder(Folder { id, name: "F".into(), apps: apps.iter().map(|s| s.to_string()).collect() });
        file.bar.start_pins = Some(StartPins(vec![Pin::App(r"\\server\a.exe".into()), Pin::App("a".into()), folder(1, &["//server/a.exe", "b"]), folder(2, &["//server/a.exe"])]));
        let (new, left) = file.clone().taken(&mine);
        assert!(left && new.general.welcomed && new.look == file.look);
        assert_eq!((&new.tools, &new.bar.profiles), (&mine.tools, &mine.bar.profiles));
        assert_eq!(new.feeds.calendars, [r"\\home\own.ics", r"C:\a.ics", "https://example.com/a.ics"], "what was there already is no news");
        assert_eq!(new.ai.sources, [r"C:\a.json"]);
        assert_eq!(new.bar.icons.into_iter().collect::<Vec<_>>(), [("a".to_string(), r"C:\a.ico".to_string())]);
        assert_eq!(new.bar.pins, Some(vec!["a".to_string()]));
        assert_eq!(new.bar.start_pins, Some(StartPins(vec![Pin::App("a".into()), folder(1, &["b"])])));
        // One's own come back as they were.
        assert_eq!(mine.clone().taken(&mine), (mine.clone(), false));
    }
    #[test]
    fn a_reset_touches_only_what_it_names() {
        let mut c = Config::default();
        c.bar.pins = Some(vec!["a".into()]);
        c.bar.tray_pins = vec!["vpn".into()];
        (c.bar.hide, c.bar.icon_size, c.look.tint) = (Hide::Always, 30.0, 0.9);
        let new = c.reset(&["bar.hide", "look.tint"]);
        assert_eq!(new, Config { look: Look { tint: Look::default().tint, ..c.look.clone() }, bar: Bar { hide: Bar::default().hide, ..c.bar.clone() }, ..c.clone() });
        assert_eq!(c.reset(&["bar.pins", "bar.none", "none.at_all"]).bar.pins, None);
        c.bar.rest = [(Island::Cpu, Rest::Detail), (Island::Pill, Rest::Full)].into();
        assert_eq!(c.reset(&["bar.rest.cpu", "bar.rest.disk"]).bar.rest, [(Island::Pill, Rest::Full)].into());
        assert_eq!((c.bar.zone(Island::Tray), c.reset(&["bar.order"]).bar.zone(Island::Tray)), (None, Some(Zone::Middle)));
    }
    #[test]
    fn timers_of_ones_own_stay_sensible() {
        let c = Config::parse("[home]\nbreak_minutes = 999\ntimers = [0, 45]\n");
        assert_eq!((c.home.break_minutes, c.home.timers, c.home.focus_minutes), (60, [1, 45], 25));
    }
    #[test]
    fn tiles_from_another_version_do_not_take_the_others_along() {
        use Tile::*;
        let c = Config::parse("[quick]\ntiles = [\"sound\", \"teleport\", \"night-light\", 7, \"sound\"]");
        assert_eq!(c.quick.tiles, [Sound, NightLight]);
        assert_eq!(Config::parse("[quick]\ntiles = []").quick.tiles, []);
        assert_eq!(Config::parse("[quick]\ntiles = 3").quick, QuickCfg::default());
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn a_tile_changes_places_only_with_its_like() {
        use Tile::*;
        let mut q = QuickCfg { tiles: vec![Network, Quiet, Sound, Focus], ..Default::default() };
        q.step(Sound, true);
        assert_eq!(q.tiles, [Sound, Quiet, Network, Focus]);
        q.step(Quiet, false);
        assert_eq!(q.tiles, [Sound, Focus, Network, Quiet]);
        // The first and the last have nobody there, and one that is not shown has no place.
        for (t, back) in [(Sound, true), (Network, false), (Quiet, false), (Cast, true)] {
            q.step(t, back);
            assert_eq!(q.tiles, [Sound, Focus, Network, Quiet]);
        }
        q.toggle(Focus);
        q.toggle(Cast);
        assert_eq!(q.tiles, [Sound, Network, Quiet, Cast]);
    }
    #[test]
    fn a_drive_that_is_gone_can_come_back() {
        let shown = |bar: &str, all: &'static str| {
            let bar = Config::parse(&format!("[bar]\ndrive = '{bar}'")).bar;
            bar.drives(&all.chars().collect::<Vec<_>>(), |d| *d).iter().collect::<String>()
        };
        assert_eq!([shown("", "ACD"), shown("D", "ACD"), shown("all", "ACD")], ["A", "D", "ACD"]);
        assert_eq!([shown("X", "ACD"), shown("Data", "CD"), shown("D", ""), shown("", "")], ["A", "C", "", ""]);
    }
    #[test]
    fn a_program_stands_in_for_one_of_windows() {
        let all = [Tool::TaskManager, Tool::Files, Tool::Settings];
        assert!(all.iter().all(|t| Config::default().tools.chosen(*t).is_none()));
        let mut c = Config::parse("[tools]\ntask_manager = ' \"C:\\Tools\\Tasks.exe\" '\nfile_manager = '\"\"'\nsettings = 5");
        assert_eq!(all.map(|t| c.tools.chosen(t)), [Some(r"C:\Tools\Tasks.exe"), None, None]);
        *c.tools.slot(Tool::Settings) = r"D:\Set.exe".into();
        assert_eq!(c.tools.chosen(Tool::Settings), Some(r"D:\Set.exe"));
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn knows_what_a_program_can_stand_in_for() {
        let of = |t, folder| Tool::of(t, folder).unzip();
        assert_eq!(of("ms-settings:display", false), (Some(Tool::Settings), Some("ms-settings:display".into())));
        assert_eq!(of(r"C:\Windows\System32\Taskmgr.exe", false), (Some(Tool::TaskManager), Some(String::new())));
        assert_eq!(of(r"C:\Windows\explorer.exe", false), (Some(Tool::Files), Some(String::new())));
        assert_eq!(of(r"C:\My things", true).1.as_deref(), Some(r#""C:\My things""#));
        assert_eq!(of(r"D:\", true).1.as_deref(), Some(r#""D:\\""#));
        for other in ["https://example.org/explorer.exe?", "ms-settings-connectabledevices:devicediscovery", r"C:\a.txt", "ms-gamebar:"] {
            assert_eq!(Tool::of(other, false), None, "{other}");
        }
    }
    #[test]
    fn one_thing_is_changed_and_the_rest_stays() {
        let c = Config::default().with("status.date = \"full\"").unwrap();
        assert_eq!(c.status, Status { date: DateShows::Full, ..Default::default() });
        assert_eq!((c.bar, c.general), Default::default());
        assert!(Config::default().with("nothing.date = 1").is_none() && Config::default().with("full").is_none());
    }
    #[test]
    fn symbols_stay_until_they_are_hidden() {
        let mut c = Config::parse("[status]\nseconds = true");
        assert!(Symbol::ALL.iter().all(|s| c.status.shows(*s)));
        c.status.show(Symbol::Sound, false);
        c.status.show(Symbol::Clock, false);
        c.status.show(Symbol::Clock, true);
        let c = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert_eq!((c.status.hidden, c.status.seconds), (vec![Symbol::Sound], true));
        assert_eq!(Config::parse("[status]\nhidden = [\"toaster\"]\nseconds = true").status, Status { seconds: true, ..Default::default() });
    }
    #[test]
    fn middle_click_keeps_the_old_default_and_remembers_the_choice() {
        let mut c = Config::parse("[bar]\nmagnify = false");
        assert!(!c.bar.middle_click_closes);
        c.bar.middle_click_closes = true;
        let saved = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert!(saved.bar.middle_click_closes);
        assert!(!saved.bar.magnify);
    }

    #[test]
    fn a_file_that_is_not_whole_changes_nothing() {
        for t in ["", " \n", "[bar", "[bar]\nhide = "] {
            assert_eq!(Config::changed(t), None, "{t:?}");
        }
        assert_eq!(Config::changed("\u{feff}[bar]\nhide = \"always\"").unwrap().bar.hide, Hide::Always);
        let c = Config::default();
        assert_eq!(Config::changed(&toml::to_string_pretty(&c).unwrap()), Some(c));
    }

    /// The settings can be written into a file for somebody else. What gives access to an account is kept apart, such as that to
    /// Spotify in `platform/spotify.rs`.
    /// What is only on or off cannot give anything away.
    #[test]
    fn nothing_secret_is_in_the_settings() {
        fn names(t: &toml::Table, out: &mut Vec<String>) {
            for (k, v) in t {
                if !v.is_bool() {
                    out.push(k.clone());
                }
                v.as_table().into_iter().for_each(|t| names(t, out));
            }
        }
        let mut all = vec![];
        names(&toml::Table::try_from(Config::default()).unwrap(), &mut all);
        assert!(all.len() > 50);
        for n in &all {
            assert!(!["token", "secret", "password", "refresh", "session"].iter().any(|s| n.contains(s)), "{n}");
        }
    }
    #[test]
    fn a_week_begins_as_before() {
        let week = |t: &str| Config::parse(t).general.week;
        assert_eq!([week(""), week("[general]\nweek_starts_monday = true"), week("[general]\nweek_starts_monday = false")], [Week::Auto, Week::Monday, Week::Sunday]);
        assert_eq!(week("[general]\nweek_starts_monday = true\nweek = \"saturday\""), Week::Saturday, "what was chosen since counts");
    }
    #[test]
    fn not_every_calendar_can_be_the_main_one() {
        let of = |main: &str| Config::parse(&format!("[general]\ncalendar = \"{main}\"\nsecond_calendar = \"chinese\"")).general;
        let read = ["persian", "chinese", "off", "maya"].map(|c| (of(c).calendar, of(c).second_calendar));
        assert_eq!(read, [Calendar::Persian, Calendar::Gregorian, Calendar::Gregorian, Calendar::Gregorian].map(|c| (c, Calendar::Chinese)));
    }
    #[test]
    fn a_file_of_another_program_holds_no_settings() {
        for t in ["", "[package]\nname = \"smooth\"", "bar = 3", "[bar"] {
            assert_eq!(Config::given(t), None, "{t:?}");
        }
        assert_eq!(Config::given("[bar]\nhide = \"always\"").unwrap().bar.hide, Hide::Always);
    }

    #[test]
    fn round_trip() {
        let mut c = Config::default();
        c.bar.icons.insert("app".into(), "C:\\x.png".into());
        c.weather.town = Some(Town { name: "Łódź".into(), region: "PL".into(), lat: 51.7, lon: 19.4 });
        c.bar.pins = Some(vec!["a".into()]);
        c.bar.always_show.push("chat".into());
        c.bar.profiles.insert("a".into(), Profile { name: "Work".into(), command: "\"C:\\b.exe\" --profile=2".into(), ..Default::default() });
        assert!(!Config::parse("[bar]\nall_screens = false").bar.floating_panels);
        c.bar.floating_panels = true;
        assert!(!c.bar.order.contains(&Island::ShowDesktop));
        c.bar.show(Island::ShowDesktop, true);
        c.bar.put(Island::Cpu, Some(Zone::Left));
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        c.bar.pins = Some(vec![]);
        assert!(Config::parse(&toml::to_string_pretty(&c).unwrap()).bar.profiles.is_empty(), "nobody needs it any more");
    }

    #[test]
    fn music_has_a_place_of_its_own_at_the_top() {
        // A file from before this switch.
        let mut c = Config::parse("[bar]\nedge = \"bottom\"\norder = [\"status\", \"pill\", \"apps\"]");
        assert!(c.bar.music_top && c.bar.music_apart());
        assert_eq!((c.bar.edge_of(Island::Music), c.bar.edge_of(Island::Pill)), (Edge::Top, Edge::Bottom));
        // With the bar up there as well it stays in the pill.
        c.bar.edge = Edge::Top;
        assert!(!c.bar.music_apart());
        for side in [Edge::Left, Edge::Right] {
            c.bar.edge = side;
            assert!(c.bar.music_apart() && c.bar.edge_of(Island::Music) == Edge::Top);
        }
        c.bar.edge = Edge::Bottom;
        c.bar.music_top = false;
        let saved = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert!(!saved.bar.music_top && !saved.bar.music_apart());
        // It is never one of the islands in the row, whatever somebody wrote into the file.
        let odd = Config::parse("[bar]\norder = [\"music\", \"status\", \"pill\", \"apps\"]");
        assert_eq!(odd.bar.order, [Island::Status, Island::Pill, Island::Apps]);
    }

    fn spot(anchor: Anchor, y: f32) -> Place {
        Place { anchor, x: 0.0, y }
    }
    #[test]
    fn an_island_can_stand_by_itself_and_goes_back_to_its_row() {
        use Island::*;
        // A file from before this. Nothing is anywhere else than it was.
        let mut c = Config::parse("[bar]\nmagnify = false\n");
        assert!(c.bar.places.is_empty() && c.bar.in_rows().eq(c.bar.islands()) && c.bar.apart().eq([Music]));
        assert_eq!((c.bar.place_of(Music), c.bar.place_of(Cpu), c.bar.hangs(Cpu), c.bar.hangs(Music)), (Some(Place::TOP), None, Some(Edge::Bottom), Some(Edge::Top)));
        // One wrong entry costs only itself.
        c = Config::parse(
            "[bar]\nmagnify = false\n[bar.places.cpu]\nanchor = 'top-right'\nx = 0\ny = 4\n[bar.places.disk]\nanchor = 'moon'\nx = 0\ny = 0\n[bar.places.jukebox]\nanchor = 'top'\nx = 0\ny = 0\n",
        );
        assert_eq!((c.bar.magnify, &c.bar.places), (false, &BTreeMap::from([(Cpu, spot(Anchor::TopRight, 4.0))])));
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        assert!(c.bar.apart().eq([Cpu, Music]) && !c.bar.in_rows().any(|i| i == Cpu) && c.bar.has(Cpu) && c.bar.listed().contains(&Cpu));
        assert_eq!(c.bar.zone(Cpu), Some(Zone::Middle), "that is where it goes back to");
        // Off and on again it is where it was.
        let was = c.bar.clone();
        c.bar.show(Cpu, false);
        assert!(!c.bar.has(Cpu) && c.bar.apart().eq([Music]));
        c.repair();
        c.bar.show(Cpu, true);
        assert_eq!(c.bar.places, was.places);
        // Whoever puts it into a row means it.
        let ways: [fn(&mut Bar); 6] = [
            |b: &mut Bar| b.dock(Cpu, Zone::Middle),
            |b| b.dock(Cpu, Zone::Left),
            |b| b.move_to(Cpu, Zone::Right, None),
            |b| b.reset_layout(),
            |b| b.arrange(Layout::Middle),
            |b| b.arrange(Layout::Windows),
        ];
        for f in ways {
            let mut b = was.clone();
            assert_eq!(b.layout(), None, "a ready-made layout has nothing standing by itself");
            f(&mut b);
            assert!(b.places.is_empty() && b.in_rows().any(|i| i == Cpu));
        }
        // All of it at once, there and back.
        let mut b = was.clone();
        b.set_arrangement(was.arrangement());
        assert_eq!(b, was);
        b.set_arrangement(was.arrangement().with(Pill, crate::drag::At::Free(spot(Anchor::Left, 0.0))));
        assert_eq!((b.in_rows().any(|i| i == Pill), b.apart().count(), b.zone(Pill)), (false, 3, Some(Zone::Middle)));
        // Without anything in the rows there is no strip to keep free, but still somebody who comes and goes with the bar.
        b.places = b.islands().map(|i| (i, spot(Anchor::Top, 0.0))).collect();
        assert!(b.in_rows().count() == 0 && b.strip(58.0) == 0.0 && b.leaves());
    }
    #[test]
    fn what_an_island_can_be_depends_on_the_edge_it_is_at() {
        let all = [Anchor::Top, Anchor::Middle, Anchor::BottomLeft, Anchor::Right].map(|a| spot(a, 0.0));
        for (edge, at) in Edge::ALL.iter().flat_map(|e| all.map(|p| (*e, p))) {
            let mut b = Bar { edge, right: vec![], places: BTreeMap::from([(Island::Cpu, at), (Island::Tray, at), (Island::Music, at)]), ..Default::default() };
            // Along the bar the edge is taken.
            let hangs = at.edge(edge);
            assert!(hangs != Some(edge));
            assert_eq!((b.hangs(Island::Cpu), b.hangs(Island::Music), b.edge_of(Island::Cpu)), (hangs, hangs, hangs.unwrap_or(at.side())), "{edge:?} {at:?}");
            // One that is to lie at the side is not a part of the frame there, only its detail is.
            let beside = hangs.is_some_and(Edge::upright);
            for (lies, i) in [false, true].into_iter().flat_map(|l| [(l, Island::Music), (l, Island::Cpu)]) {
                b.set_turns(i, !lies);
                let stands = hangs.filter(|e| !lies || !e.upright());
                assert_eq!((b.stands_on(i), b.edge_of(i), b.beside(i)), (stands, stands.unwrap_or(at.side()), beside), "{edge:?} {at:?}");
                assert_eq!(b.black(i), stands.is_some() && i == Island::Music, "{edge:?} {at:?}");
                // Upright it is one with the edge in its own colour, unless it is to float.
                assert_eq!(b.merges(i), b.black(i) || beside && !lies);
                assert_eq!(Bar { finish: Finish::Capsule, ..b.clone() }.merges(i), b.black(i));
                assert_eq!(b.joins(i, Stand::Out), b.merges(i));
                assert!(b.joins(i, Stand::Detail) && b.joins(i, Stand::Summary) == b.merges(i));
            }
            // Among all of them one that stands there is enough for the finish to show.
            b.set_turns(Island::Cpu, true);
            b.show(Island::Cpu, true);
            assert_eq!(b.finish_matters(), beside);
            b.set_turns(Island::Cpu, false);
            assert!(!b.finish_matters());
            b.upright.clear();
            assert_eq!((b.shrinks(Island::Music), b.can_shrink(Island::Cpu)), (hangs.is_some(), true));
            assert!(b.music_apart(), "somebody has put it there");
            for (chosen, there, away, tray) in [
                (Rest::Full, Rest::Full, Rest::Full, Rest::Full),
                (Rest::Summary, Rest::Summary, Rest::Summary, Rest::Full),
                // In the middle of the screen there is nothing a detail could be a part of.
                (Rest::Detail, Rest::Detail, Rest::Summary, Rest::Full),
            ] {
                b.rest = BTreeMap::from([(Island::Cpu, chosen), (Island::Tray, chosen)]);
                assert_eq!(b.rest_of(Island::Cpu), Some(if hangs.is_some() { there } else { away }));
                assert_eq!(b.rest_of(Island::Tray), Some(if hangs.is_some() && chosen == Rest::Detail { Rest::Detail } else { tray }));
                // Only what is at an edge gets out of the way of a window.
                assert_eq!((b.gives_way(false), b.gives_way(true)), (hangs.is_some() && chosen == Rest::Summary, hangs.is_some()), "{edge:?} {at:?} {chosen:?}");
            }
        }
    }
    #[test]
    fn only_who_lies_at_the_side_is_written_down() {
        assert!(Config::parse("[bar]\nmagnify = false\n").bar.upright.is_empty());
        // A wrong entry costs only itself, and what is as it would be anyway is not kept.
        let mut c = Config::parse("[bar]\nmagnify = false\n[bar.upright]\ncpu = false\npill = true\nstatus = \"no\"\nradio = false\n");
        assert_eq!((c.bar.upright.clone(), c.bar.magnify), (BTreeMap::from([(Island::Cpu, false)]), false));
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        assert!(!c.bar.turns(Island::Cpu) && c.bar.turns(Island::Pill) && c.bar.turns(Island::Music));
        // One of the row does as the bar does.
        for edge in Edge::ALL {
            c.bar.edge = *edge;
            assert!(!c.bar.beside(Island::Cpu) && c.bar.edge_of(Island::Cpu) == *edge && !c.bar.merges(Island::Cpu));
        }
        c.bar.set_turns(Island::Cpu, true);
        assert!(c.bar.upright.is_empty());
    }
    #[test]
    fn each_island_rests_as_it_was_told() {
        let c = Config::parse("[bar]\nmagnify = false\n");
        assert!(!c.bar.any_hides() && c.bar.rest.is_empty() && c.bar.leaves() && c.bar.strip(58.0) == 58.0, "a file from before this choice");
        // One wrong entry costs neither the others nor the rest of the section.
        let mut c = Config::parse("[bar]\nmagnify = false\n[bar.rest]\npill = \"detail\"\ncpu = \"tiny\"\nmusic = \"full\"\ntray = \"summary\"\n");
        assert!(!c.bar.magnify);
        assert_eq!((c.bar.rest_of(Island::Pill), c.bar.rest_of(Island::Music), c.bar.rest_of(Island::Cpu)), (Some(Rest::Detail), Some(Rest::Full), None));
        assert!(c.bar.hides(Island::Pill) && !c.bar.hides(Island::Music) && !c.bar.hides(Island::Cpu));
        assert!(!c.bar.hides(Island::Tray), "nothing to sum up, so it stays as it is");
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        assert!(c.bar.leaves());
        for i in c.bar.order.clone() {
            c.bar.rest.insert(i, Rest::Detail);
        }
        assert!(!c.bar.leaves() && c.bar.any_hides() && c.bar.strip(58.0) == 0.0);
        let only = |i: Island| Bar { right: vec![], rest: BTreeMap::from([(i, Rest::Detail)]), ..Default::default() };
        assert!(only(Island::Music).any_hides() && !only(Island::Network).any_hides(), "it is not on the bar");
        assert!(!Bar { edge: Edge::Top, ..only(Island::Music) }.any_hides(), "the pill has the music there");
        c.bar.rest.insert(Island::Status, Rest::Summary);
        assert!(c.bar.hides(Island::Status));
        assert_eq!(c.bar.strip(58.0), 36.0);
        assert!(c.bar.gives_way(false));
        c.bar.rest.insert(Island::Status, Rest::Detail);
        // At the side of the screen they are whole, and what was chosen is kept.
        let kept = c.bar.rest.clone();
        for side in [Edge::Left, Edge::Right] {
            let side = Bar { edge: side, ..c.bar.clone() };
            assert!(side.islands().all(|i| side.rest_of(i).is_none()) && !side.gives_way(false) && side.strip(58.0) == 58.0);
            assert_eq!((side.rest_of(Island::Music), &side.rest), (Some(Rest::Full), &kept));
            assert!(Bar { rest: BTreeMap::from([(Island::Music, Rest::Detail)]), ..side }.any_hides(), "the music is still at the top");
        }
        // Nobody has to hear of windows that move while everything stays what it is.
        for (rest, moves) in [(Some(Rest::Full), false), (Some(Rest::Detail), false), (Some(Rest::Summary), true), (None, true)] {
            c.bar.rest.remove(&Island::Music);
            c.bar.rest.extend(rest.map(|r| (Island::Music, r)));
            assert_eq!((c.bar.gives_way(false), c.bar.gives_way(true)), (false, moves), "{rest:?}");
        }
        assert!(Bar { hide: Hide::Covered, ..c.bar.clone() }.gives_way(false), "the bar itself does");
        c.bar.rest.insert(Island::Status, Rest::Summary);
        // The music hangs at the other edge.
        c.bar.rest.remove(&Island::Music);
        assert!(!c.bar.leaves() && c.bar.strip(58.0) == 36.0);
    }

    #[test]
    fn what_hides_is_glass_and_the_music_black() {
        // A file from before, and one with something nobody knows, which costs nothing else.
        for old in ["[bar]\nmagnify = false\n", "[bar]\nmagnify = false\nfinish = \"bubble\"\nmusic_color = 3\n"] {
            let c = Config::parse(old);
            assert_eq!((c.bar.finish, c.bar.music_color, c.bar.magnify), (Finish::Curve, MusicColor::Black, false));
        }
        let mut c = Config::parse("[bar]\nfinish = \"capsule\"\nmusic_color = \"bar\"\n[bar.rest]\ncpu = \"detail\"\n");
        assert_eq!((c.bar.finish, c.bar.music_color), (Finish::Capsule, MusicColor::Bar));
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        for (finish, color) in Finish::ALL.iter().flat_map(|f| MusicColor::ALL.iter().map(move |m| (*f, *m))) {
            (c.bar.finish, c.bar.music_color) = (finish, color);
            let (black, capsule) = (color == MusicColor::Black, finish == Finish::Capsule);
            assert_eq!((c.bar.black(Island::Music), c.bar.black(Island::Cpu)), (black, false));
            for s in [Stand::Out, Stand::Summary, Stand::Detail, Stand::Afloat, Stand::Away] {
                // Black is a part of the frame, whatever the others are.
                assert_eq!((c.bar.joins(Island::Cpu, s), c.bar.joins(Island::Music, s)), (s == Stand::Detail, black || s == Stand::Detail));
            }
            assert_eq!((c.bar.floats(Island::Cpu), c.bar.floats(Island::Music)), (capsule, capsule && !black));
            // It shows with a detail, and with that of the music in the same glass.
            assert!(c.bar.finish_matters());
            let none = Bar { rest: BTreeMap::from([(Island::Music, Rest::Detail)]), ..c.bar.clone() };
            assert_eq!(none.finish_matters(), !black);
            assert_eq!((none.gives_way(true), none.gives_way(false)), (capsule && !black, false), "it sinks under a window");
            assert!(!Bar { edge: Edge::Top, ..none }.finish_matters());
            let mut brief = Bar { rest: c.bar.order.iter().map(|i| (*i, Rest::Summary)).collect(), ..c.bar.clone() };
            assert!(!brief.finish_matters() && brief.low());
            assert_eq!(brief.strip(58.0), 36.0);
            brief.rest.insert(Island::Pill, Rest::Detail);
            assert!(brief.low() && brief.strip(58.0) == 36.0);
            for whole in [None, Some(Rest::Full)] {
                brief.rest.remove(&Island::Pill);
                brief.rest.extend(whole.map(|r| (Island::Pill, r)));
                assert!(!brief.low() && brief.strip(58.0) == 58.0, "{whole:?}");
            }
        }
    }
    #[test]
    fn lyrics_are_only_asked_for_by_those_who_want_them() {
        // Neither a new file nor one from before this switch turns it on.
        for old in ["", "[bar]\nmusic_top = true"] {
            assert!(!Config::parse(old).bar.lyrics && !Config::parse(old).bar.lyrics_wanted());
        }
        let mut c = Config::parse("[bar]\nlyrics = true");
        assert!(c.bar.lyrics_wanted());
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        // Without the player at the top there is no place to show them, so nobody is asked either.
        c.bar.music_top = false;
        assert!(!c.bar.lyrics_wanted());
        (c.bar.music_top, c.bar.edge) = (true, Edge::Top);
        assert!(!c.bar.lyrics_wanted());
    }
    #[test]
    fn the_pill_greets_unless_told_otherwise() {
        assert_eq!(Config::parse("[pill]\nat_rest = \"fireworks\"").pill.at_rest, AtRest::Greeting);
        let mut c = Config::default();
        (c.pill.at_rest, c.pill.words) = (AtRest::Words, "Back at two".into());
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn tray_icons_stay_where_they_are_dropped() {
        let mut b = Config::parse("[bar]\norder = [\"status\", \"pill\", \"apps\"]").bar;
        let before = |k: &str| TrayDrop::Pin(Some(k.into()));
        b.drop_tray("a", &TrayDrop::Pin(None));
        assert!(b.tray_pins == ["a"] && b.zone(Island::Tray).is_some());
        b.drop_tray("b", &before("a"));
        b.drop_tray("c", &before("a"));
        b.drop_tray("a", &before("b"));
        assert_eq!(b.tray_pins, ["a", "b", "c"], "a pin moves");
        for nothing in [TrayDrop::Keep, before("c"), TrayDrop::Among("a".into())] {
            b.drop_tray("c", &nothing);
        }
        b.drop_tray("x", &TrayDrop::Out);
        assert_eq!(b.tray_pins, ["a", "b", "c"]);
        b.drop_tray("a", &TrayDrop::Out);
        assert_eq!(b.tray_pins, ["b", "c"]);
    }
    #[test]
    fn a_tray_icon_is_pinned_or_hidden() {
        let mut b = Config::default().bar;
        b.toggle_tray_pin("a");
        b.toggle_tray_pin("b");
        b.toggle_tray_hidden("a");
        assert!(b.tray_pins == ["b"] && b.tray_hidden == ["a"]);
        b.toggle_tray_pin("a");
        assert!(b.tray_pins == ["b", "a"] && b.tray_hidden.is_empty(), "whoever pins it wants to see it");
    }
    #[test]
    fn a_tray_icon_is_known_again_after_a_restart() {
        assert_eq!(tray_key("app:chat", 1), "app:chat:1");
        assert_eq!(tray_key("app:chat", 0xFFFF), "app:chat:65535");
        assert_eq!(tray_key("app:synth", 0x000A_04D2), tray_key("app:synth", 0x0021_0B3C), "the handle of a window");
        // What earlier versions have written down, with a number for every start.
        let c = Config::parse(
            r#"[bar]
            tray_pins = ["app:synth:656594", "app:chat:1", "guid:00000000000000000000000000656594", "app:synth:2165564"]
            tray_order = ["app:chat:2", "class:Some:Window:7340038"]
            tray_hidden = ["app:synth:99999", "app:chat:2", "app:old:88888"]"#,
        );
        assert_eq!(c.bar.tray_pins, ["app:synth:any", "app:chat:1", "guid:00000000000000000000000000656594"]);
        assert_eq!(c.bar.tray_order, ["app:chat:2", "class:Some:Window:any"]);
        assert_eq!(c.bar.tray_hidden, ["app:chat:2", "app:old:any"], "what is pinned is not hidden");
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn tray_pins_keep_their_order_and_their_place_on_the_bar() {
        let mut c = Config::parse("[bar]\norder = [\"status\", \"pill\", \"apps\"]");
        assert!(c.bar.tray_pins.is_empty() && !c.bar.order.contains(&Island::Tray));
        c.bar.toggle_tray_pin("app:chat:1");
        c.bar.toggle_tray_pin("guid:2222");
        assert_eq!(c.bar.tray_pins, ["app:chat:1", "guid:2222"]);
        assert!(c.bar.order.windows(2).any(|pair| pair == [Island::Tray, Island::Status]));
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.tray_pins, ["guid:2222"]);
        c.bar.order.rotate_left(1);
        c.bar.toggle_tray_pin("guid:2222");
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.order.last(), Some(&Island::Tray));
        assert_eq!(c.bar.order.iter().filter(|i| **i == Island::Tray).count(), 1);
    }
    #[test]
    fn islands_come_and_go_and_none_is_ever_missing_in_the_list() {
        let mut bar = Bar::default();
        let whole = |b: &Bar| {
            let v = b.listed();
            let on = v.iter().take_while(|i| b.has(**i)).count();
            assert!(v.len() == Island::ALL.len() && Island::ALL.iter().all(|i| v.contains(i)), "{v:?}");
            assert!(v[on..].iter().all(|i| !b.has(*i)), "{v:?}");
            assert!(v.starts_with(&b.islands().collect::<Vec<_>>()));
        };
        whole(&bar);
        for &i in Island::ALL {
            let before = bar.clone();
            for on in [false, true, true] {
                bar.show(i, on);
                assert_eq!(bar.has(i), on || i.fixed(), "{i:?}");
                whole(&bar);
            }
            assert!(!i.fixed() || bar == before, "{i:?}");
        }
        assert!(bar.order.windows(2).any(|p| p == [Island::Tray, Island::Status]));
        // At the upper edge there is no place for the music, whatever was chosen. The choice is not lost.
        bar.edge = Edge::Top;
        assert!(!bar.has(Island::Music));
        whole(&bar);
        bar.edge = Edge::Bottom;
        assert!(bar.has(Island::Music));
    }
    #[test]
    fn an_island_is_in_one_row_only() {
        use Island::*;
        let mut c = Config::parse("[bar]\nleft = ['disk', 'disk', 'tray']\nright = ['tray', 'status']\norder = ['disk', 'pill', 'status', 'apps', 'cpu']").bar;
        assert_eq!((&c.left[..], &c.order[..], &c.right[..]), (&[Disk, Tray][..], &[Pill, Apps, Cpu][..], &[Status][..]));
        assert_eq!(c.islands().collect::<Vec<_>>(), [Disk, Tray, Pill, Apps, Cpu, Status]);
        c.put(Github, Some(Zone::Right));
        c.put(ShowDesktop, Some(Zone::Right));
        c.put(Memory, Some(Zone::Right));
        assert_eq!(c.right, [Memory, Github, Status, ShowDesktop], "the corner keeps what is in it");
        c.put(Disk, Some(Zone::Middle));
        c.put(Disk, Some(Zone::Middle));
        c.put(Cpu, None);
        assert_eq!((&c.left[..], &c.order[..], c.zone(Cpu)), (&[Tray][..], &[Pill, Apps, Disk][..], None));
        c.move_to(Pill, Zone::Left, None);
        c.move_to(Apps, Zone::Left, Some(Tray));
        assert_eq!((&c.left[..], &c.order[..]), (&[Pill, Tray, Apps][..], &[Disk][..]));
        // What the bar cannot do without comes back into the middle.
        c.left.clear();
        c.repair();
        assert_eq!(c.order, [Pill, Disk, Apps]);
        let all = Config { bar: c, ..Default::default() };
        assert_eq!(Config::parse(&toml::to_string_pretty(&all).unwrap()), all);
    }
    #[test]
    fn the_button_for_the_desktop_keeps_its_corner() {
        use Island::*;
        let old = Config::parse("[bar]\norder = ['status', 'pill', 'apps', 'show-desktop']").bar;
        assert_eq!((&old.order[..], &old.right[..]), (&[Status, Pill, Apps][..], &[ShowDesktop][..]));
        // Elsewhere it was one of the row, and so it is wherever somebody has put it since.
        let old = Config::parse("[bar]\norder = ['show-desktop', 'status', 'pill', 'apps']").bar;
        assert_eq!((old.order[0], old.right.len()), (ShowDesktop, 0));
        assert_eq!(Config::parse("[bar]\nright = []\norder = ['status', 'pill', 'apps', 'show-desktop']").bar.order[3], ShowDesktop);
    }
    #[test]
    fn a_ready_made_layout_moves_what_is_there() {
        use Island::*;
        let mut b = Bar::default();
        assert_eq!(b.layout(), Some(Layout::Middle));
        b.put(Github, Some(Zone::Middle));
        b.toggle_tray_pin("app:chat:1");
        b.arrange(Layout::Windows);
        assert_eq!((&b.left[..], &b.order[..], &b.right[..]), (&[Apps][..], &[Call, Pill][..], &[Disk, Memory, Cpu, Ai, Github, Tray, Status, Notifications, ShowDesktop][..]));
        // Choosing it again leaves alone what was moved since.
        b.right.swap(0, 1);
        b.arrange(Layout::Windows);
        assert_eq!((b.layout(), b.right[0]), (Some(Layout::Windows), Memory));
        b.arrange(Layout::Middle);
        assert_eq!((&b.left[..], &b.order[..], &b.right[..]), (&[][..], &[Memory, Disk, Cpu, Github, Tray, Status, Call, Pill, Apps, Ai][..], &[Notifications, ShowDesktop][..]));
        b.put(Status, Some(Zone::Right));
        assert_eq!(b.layout(), None);
        b.reset_layout();
        assert_eq!((&b.left[..], &b.order[..], &b.right[..]), (&[][..], &[Disk, Memory, Cpu, Tray, Status, Call, Pill, Apps, Ai][..], &[Notifications][..]));
        // Without those that come and go they are not brought in by a layout.
        b.show(Notifications, false);
        b.show(Call, false);
        for to in [Layout::Windows, Layout::Middle] {
            b.arrange(to);
            assert_eq!((b.layout(), b.has(Notifications), b.has(Call)), (Some(to), false, false));
        }
    }
    #[test]
    fn the_notifications_are_there_for_who_is_new() {
        use Island::*;
        let new = Config::default();
        assert_eq!((&new.bar.right[..], new.bar.rest_of(Notifications), new.bar.rest.len()), (&[Notifications][..], Some(Rest::Detail), 0));
        assert!(new.bar.strip(58.0) == 58.0 && new.bar.leaves());
        assert_eq!(Config::parse(&new.text().unwrap()), new);
        // Whoever has settings already finds them as they were, whatever part of them is in the file and in whatever state.
        for old in [
            "[general]\nname = 'Ada'",
            "[bar]\nmagnify = false",
            "[bar]\nright = []",
            "[bar]\nright = 3",
            "[bar]\nright = ['cpu', 'jukebox']",
            "[bar]\norder = ['status', 'pill', 'apps', 'show-desktop']",
        ] {
            let c = Config::parse(old);
            assert!(!c.bar.has(Notifications), "{old}");
            assert_eq!((c.bar.has(Cpu), c.bar.has(ShowDesktop)), (!old.contains("'status'"), old.contains("show-desktop")));
            assert!(!c.hides_banners(false) && !Config::parse(&c.text().unwrap()).bar.has(Notifications));
        }
        // Wherever it is named it stays.
        for named in ["order = ['notifications', 'pill']", "left = ['notifications']", "right = ['cpu', 'notifications', 'show-desktop']"] {
            let c = Config::parse(&format!("[bar]\n{named}"));
            assert_eq!(c.bar.islands().filter(|i| *i == Notifications).count(), 1);
            assert_eq!(c.bar.right.contains(&Notifications), named.starts_with("right"));
        }
        // Switched on by hand it comes to the right end, or to where it was free.
        let mut b = Config::parse("[bar]\nright = ['cpu', 'show-desktop']").bar;
        b.show(Notifications, true);
        assert_eq!(b.right, [Cpu, Notifications, ShowDesktop]);
        let mut a = Bar { right: vec![Cpu], ..Bar::default() }.arrangement();
        a.show(Notifications, 2);
        assert_eq!(a.rows[2], [Cpu, Notifications]);
        // Asked for again after everything was chosen for all of them, it does as it was told.
        b.rest.insert(Notifications, Rest::Full);
        assert_eq!(b.rest_of(Notifications), Some(Rest::Full));
        let c = Config { bar: b, ..Default::default() }.reset(&["bar.rest.notifications"]);
        assert_eq!(c.bar.rest_of(Notifications), Some(Rest::Detail));
    }
    #[test]
    fn a_call_is_beside_the_pill_for_who_is_new() {
        use Island::*;
        let new = Config::default();
        assert_eq!((new.bar.order.iter().position(|i| *i == Call), new.bar.rest_of(Call)), (Some(4), Some(Rest::Full)));
        assert_eq!(Config::parse(&new.text().unwrap()), new);
        // Whoever has settings already finds them as they were.
        for old in
            ["[general]\nname = 'Ada'", "[bar]\nmagnify = false", "[bar]\nright = ['notifications']", "[bar]\norder = 3", "[bar]\norder = ['status', 'pill', 'apps']", "[bar.rest]\ncall = 'detail'"]
        {
            let c = Config::parse(old);
            assert!(!c.bar.has(Call), "{old}");
            assert_eq!(c.bar.order.contains(&Disk), !old.contains("'status'"), "{old}");
            assert_eq!(Config::parse(&c.text().unwrap()), c);
        }
        for named in ["order = ['call', 'pill']", "left = ['call']", "right = ['cpu', 'call']"] {
            let c = Config::parse(&format!("[bar]\n{named}"));
            assert_eq!((c.bar.islands().filter(|i| *i == Call).count(), c.bar.order.contains(&Call)), (1, named.starts_with("order")), "{named}");
        }
        // Switched on by hand it comes there too, wherever the pill is.
        for zone in Bar::ZONES {
            let mut b = Bar::default();
            b.show(Call, false);
            assert!(!b.has(Call));
            b.put(Pill, Some(zone));
            b.show(Call, true);
            let row = b.row(zone);
            assert_eq!(row.iter().position(|i| *i == Call).map(|n| n + 1), row.iter().position(|i| *i == Pill), "{zone:?}");
        }
    }
    #[test]
    fn no_window_moves_for_a_call() {
        let mut b = Bar::default();
        b.rest = b.islands().filter(|i| *i != Island::Call).map(|i| (i, Rest::Detail)).collect();
        assert!(b.strip(58.0) == 0.0 && b.low() && b.rest_of(Island::Call) == Some(Rest::Full));
        b.rest.insert(Island::Cpu, Rest::Full);
        assert!(b.strip(58.0) == 58.0 && !b.low());
        // Nor does one hide with an upright bar, where it can be nothing small.
        for how in Rest::ALL {
            b.rest.insert(Island::Call, *how);
            b.edge = Edge::Left;
            assert_eq!(b.rest_of(Island::Call), Some(Rest::Full), "{how:?}");
            b.edge = Edge::Bottom;
            assert_eq!(b.rest_of(Island::Call), Some(*how));
        }
    }
    #[test]
    fn whoever_shows_notifications_reads_them() {
        let mut c = Config::parse("[bar]\nright = ['notifications']\n[home]\nnotifications = false\n[alerts]\nin_pill = false\ncodes = false\nshows = 'sender'\n[alerts.shows_of]\nchat = 'all'\nmail = 'sender'\nshop = 'half'\n");
        assert!(c.reads_notifications());
        c.bar.show(Island::Notifications, false);
        assert!(!c.reads_notifications());
        // A choice that says the same as the one for all is none. A wrong one costs only itself.
        use crate::notices::Shows;
        assert_eq!((c.alerts.shows, &c.alerts.shows_of), (Shows::Sender, &BTreeMap::from([("chat".to_string(), Shows::All)])));
        assert_eq!(Config::parse(&c.text().unwrap()), c);
        // The banners go for the pill only when both are chosen, and for the island always.
        for (pill, ours) in [(false, false), (false, true), (true, false), (true, true)] {
            (c.alerts.in_pill, c.alerts.only_ours) = (pill, ours);
            assert_eq!((c.hides_banners(false), c.hides_banners(true)), (pill && ours, true));
        }
    }
    #[test]
    fn a_bar_on_some_screens() {
        let all = ["main", "left", "strip"];
        let mut b = Config::parse("[bar]\nmagnify = false").bar;
        assert_eq!(b.bars(&all), [0, 1, 2], "as before there was a choice");
        b.toggle_screen("strip", &all);
        assert_eq!((b.bars(&all), b.bars(&["main", "strip", "new"])), (vec![0, 1], vec![0, 2]));
        b.toggle_screen("main", &all);
        b.toggle_screen("left", &all);
        assert_eq!(b.bars(&all), [1], "the last one stays");
        // The only one with a bar is unplugged, so the main one stands in, until another is chosen beside it.
        assert_eq!(b.bars(&["main", "strip"]), [0]);
        b.toggle_screen("strip", &["main", "strip"]);
        assert_eq!((b.bars(&["main", "strip"]), b.screens.len()), (vec![0, 1], 0));
        b.all_screens = false;
        assert_eq!(b.bars(&all), [0]);
        assert!(b.bars(&[]).is_empty());
    }
    #[test]
    fn a_screen_differs_only_where_it_was_told_to() {
        let mut c = Config::parse("[bar]\nhide = 'covered'");
        c.bar.on_screen("tv", |s| s.hide = Some(Hide::Always));
        c.bar.on_screen("desk", |s| s.without = vec![Island::Disk, Island::Pill]);
        c.repair();
        let mut c = Config::parse(&toml::to_string_pretty(&c).unwrap());
        c.bar.hide = Hide::Never;
        assert_eq!((c.bar.hide_on("tv"), c.bar.hide_on("desk"), c.bar.hide_on("new")), (Hide::Always, Hide::Never, Hide::Never));
        assert_eq!((c.bar.is_on(Island::Disk, "desk"), c.bar.is_on(Island::Pill, "desk"), c.bar.is_on(Island::Disk, "tv")), (false, true, true));
        // What hides there and how high the strip is follows from what is left.
        c.bar.rest = c.bar.islands().map(|i| (i, Rest::Detail)).collect();
        c.bar.rest.insert(Island::Disk, Rest::Full);
        c.bar.on_screen("desk", |s| s.without.push(Island::Music));
        let (all, desk, tv) = (&c.bar, c.bar.on("desk"), c.bar.on("tv"));
        assert_eq!((all.strip(58.0), desk.strip(58.0), tv.strip(58.0)), (58.0, 0.0, 58.0));
        assert!(!all.low() && desk.low() && all.has(Island::Music) && !desk.has(Island::Music) && tv.has(Island::Music));
        assert_eq!((desk.has(Island::Disk), desk.rest_of(Island::Cpu), tv.hide), (false, Some(Rest::Detail), Hide::Always));
        assert!(matches!(all.on("new"), Cow::Borrowed(_)));
        c.bar.on_screen("tv", |s| s.hide = None);
        assert!(!c.bar.screens.contains_key("tv"));
        c.bar.reset_layout();
        c.repair();
        assert!(c.bar.screens.is_empty());
        // One value of a newer version does not lose the others.
        assert!(Config::parse("[bar]\nedge = 'top'\n[bar.screens.tv]\nhide = 'later'").bar.edge == Edge::Top);
    }
    /// Every value of a file by its place in it.
    fn values(t: &toml::Table, under: &str, all: &mut BTreeMap<String, toml::Value>) {
        for (k, v) in t {
            let at = format!("{under}{k}");
            match v {
                toml::Value::Table(t) => values(t, &format!("{at}/"), all),
                v => _ = all.insert(at, v.clone()),
            }
        }
    }
    /// Files as older versions wrote them, with no value left at its default. Only what is meant to change does.
    #[test]
    fn older_files_lose_nothing() {
        let islands = |s: &str| toml::Value::Array(s.split(' ').map(|i| i.into()).collect());
        let row = |more: &str| islands(&format!("memory cpu tray status pill apps disk {more}ai github screen-time wallpaper network"));
        for (file, size, order) in [(include_str!("samples/settings-islands.toml"), 114.0, row("batteries ")), (include_str!("samples/settings-0.6.toml"), 88.0, row(""))] {
            let c = Config::parse(file);
            let (mut old, mut new) = (BTreeMap::new(), BTreeMap::new());
            values(&file.parse().unwrap(), "", &mut old);
            values(&toml::to_string_pretty(&c).unwrap().parse().unwrap(), "", &mut new);
            // A week begins with a day that is named, and with the same one.
            let monday = old.remove("general/week_starts_monday").unwrap().as_bool().unwrap();
            old.insert("general/week".into(), if monday { "monday" } else { "sunday" }.into());
            old.insert("general/second_calendar".into(), "off".into());
            // The size is a number now, and the button for the desktop has its place at the right end.
            old.insert("general/size".into(), toml::Value::Float(size));
            old.insert("bar/order".into(), order);
            old.insert("bar/right".into(), islands("show-desktop"));
            for (at, v) in &old {
                assert_eq!(new.get(at), Some(v), "{at}");
            }
            assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        }
        let ours = Config::parse(include_str!("samples/settings-islands.toml")).bar;
        assert!(ours.music_apart() && ours.lyrics_wanted() && ours.has(Island::Batteries) && ours.floats(Island::Cpu));
        assert_eq!((ours.rest_of(Island::Status), ours.rest_of(Island::Music), ours.tray_pins.len()), (Some(Rest::Full), Some(Rest::Summary), 2));
    }
    #[test]
    fn a_size_with_a_name_is_understood() {
        for (raw, is) in
            [("'small'", 88.0), ("'normal'", 100.0), ("'large'", 114.0), ("'larger'", 130.0), ("'huge'", 100.0), ("85", 85.0), ("92.4", 92.0), ("7", 70.0), ("900", 150.0), ("true", 100.0)]
        {
            assert_eq!(Config::parse(&format!("[general]\nsize = {raw}")).general.size, is, "size = {raw}");
        }
        assert_eq!([0.0, 0.374, 0.38, 1.0].map(General::size_at), [70.0, 100.0, 100.0, 150.0]);
    }
    #[test]
    fn the_distance_stays_sane() {
        for (raw, is) in [("20", 20.0), ("-4.0", 0.0), ("90.0", 24.0), ("7.6", 8.0), ("nan", 8.0), ("'lots'", 8.0)] {
            assert_eq!(Config::parse(&format!("[bar]\ndistance = {raw}")).bar.distance, is, "distance = {raw}");
        }
    }
    #[test]
    fn the_tray_starts_next_to_the_clock() {
        use Island::*;
        let mut b = Config::parse("[bar]\nright = ['cpu', 'status', 'show-desktop']").bar;
        b.toggle_tray_pin("app:chat:1");
        assert_eq!(b.right, [Cpu, Tray, Status, ShowDesktop]);
        b.put(Tray, Some(Zone::Left));
        b.toggle_tray_pin("app:mail:1");
        assert_eq!(b.zone(Tray), Some(Zone::Left), "moved away later, it stays there");
    }
    #[test]
    fn the_language_of_the_keyboard_is_named_when_there_is_a_choice() {
        let status = |s: &str| Config::parse(s).status;
        let (pl, en, zh) = (0x0415_0415, 0x0409_0409, 0x0804_0804);
        let auto = status("");
        assert_eq!([auto.names_keyboard(&[pl]), auto.names_keyboard(&[pl, en]), auto.names_keyboard(&[zh])], [false, true, true]);
        assert!(status("[status]\nkeyboard = \"always\"").names_keyboard(&[pl]));
        let never = status("[status]\nkeyboard = \"never\"\nkeyboard_pill = 7");
        assert!(!never.names_keyboard(&[pl, en]) && never.keyboard_pill);
    }
    #[test]
    fn languages_round_trip() {
        for lang in ["auto", "en", "pl", "ru"] {
            let c = Config::parse(&format!("[general]\nlanguage = \"{lang}\"\n"));
            assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
            assert_eq!(c.general.language, lang);
        }
        assert_eq!(Config::parse("[general]\nlanguage = \"unknown\"\n").general.language, "auto");
    }
    #[test]
    fn what_is_no_client_id_counts_as_none() {
        let id = |text: &str| Config::changed(text).map(|c| c.feeds.spotify().map(|i| i.text().to_string()));
        let good = "0123456789abcdef0123456789abcdef";
        assert_eq!(id(&format!("[feeds]\nspotify = \" {} \"", good.to_uppercase())), Some(Some(good.into())));
        assert_eq!((id("[feeds]\nspotify = \"my app\""), id("[feeds]\nspotify = 5"), id("[feeds]")), (Some(None), Some(None), Some(None)));
    }
    #[test]
    fn one_bad_value_costs_one_value() {
        let c = Config::parse("[look]\ntint = \"lots\"\nglass = \"solid\"\n[general]\nname = \"Ola\"\nsize = \"gigantic\"\n[bar]\norder = [\"cpu\", \"cpu\"]\n");
        assert_eq!((c.look.glass, c.look.tint, c.general.name.as_str(), c.general.size), (Glass::Solid, 0.62, "Ola", 100.0));
        for must in [Island::Pill, Island::Apps, Island::Status] {
            assert_eq!(c.bar.order.iter().filter(|i| **i == must).count(), 1);
        }
        assert_eq!(Config::parse("not toml ["), Config::default());
    }
    #[test]
    fn one_unknown_entry_does_not_cost_the_list() {
        // An island of a newer version, after going back to this one.
        let c = Config::parse("[bar]\norder = [\"tray\", \"status\", \"from-tomorrow\", \"apps\", \"pill\"]\npins = [\"a\", 7, \"b\"]\n");
        assert_eq!(c.bar.order, [Island::Tray, Island::Status, Island::Apps, Island::Pill]);
        assert_eq!(c.bar.pins, Some(vec!["a".into(), "b".into()]));
        let c = Config::parse("[ai.accounts]\nclaude = \"hidden\"\ncodex = \"somewhere\"\n");
        assert_eq!(c.ai.accounts, BTreeMap::from([("claude".into(), Showing::Hidden)]));
        // Nothing in it makes sense, or it is only whole with all its parts.
        let mut first = Bar::default();
        first.show(Island::Call, false);
        assert_eq!(Config::parse("[bar]\norder = [\"x\", 1]\n").bar.order, first.order);
        assert_eq!(Config::parse("[weather.town]\nname = \"Rome\"\nregion = \"\"\nlat = \"x\"\nlon = 1.0\n").weather.town, None);
    }
    #[test]
    fn no_program_is_asked_unless_somebody_wants_it() {
        let ai = |s: &str| Config::parse(s).ai;
        assert!(!ai("[ai]\ncodex = false\n").ask_claude && !ai("").ask_codex && !ai("").orca && ai("[ai]\nask_codex = true\n").ask_codex);
    }
    #[test]
    fn limits_count_down_unless_told_otherwise() {
        let ai = |s: &str| Config::parse(s).ai;
        assert_eq!((ai("").shown(0.25), ai("[ai]\ncount = \"used\"\n").shown(0.25)), (0.75, 0.25));
    }
    #[test]
    fn a_broken_file_is_kept() {
        let p = std::env::temp_dir().join(format!("smooth-{}.toml", std::process::id()));
        std::fs::write(&p, "[look\ntint = 0.5").unwrap();
        assert_eq!(Config::load(&p), Config::default());
        let copy = p.with_extension("broken.toml");
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "[look\ntint = 0.5");
        let _ = (std::fs::remove_file(p), std::fs::remove_file(copy));
    }
    #[test]
    fn a_file_that_says_nothing_is_not_one_without_an_account() {
        let p = std::env::temp_dir().join(format!("smooth-told-{}.toml", std::process::id()));
        assert!(!Config::load_told(&p).1);
        for (text, told) in [("", false), ("[feeds\nspotify = ''", false), ("feeds = 3", false), ("[feeds]\nspotify = 3", false), ("[feeds]\nspotify = ''", true), ("[look]\ntint = 0.5", true)] {
            std::fs::write(&p, text).unwrap();
            assert_eq!(Config::load_told(&p).1, told, "{text}");
        }
        let _ = (std::fs::remove_file(p.with_extension("broken.toml")), std::fs::remove_file(p));
    }
    #[test]
    fn the_web_is_searched_with_what_was_chosen() {
        assert_eq!(SearchCfg::default().web("a b"), ("Google", "https://www.google.com/search?q=a%20b".into()));
        let own = |address: &str| SearchCfg { engine: Engine::Own, own: address.into(), ..Default::default() };
        assert_eq!(own("https://www.find.example/s?q=%s&l=en").web("50%s"), ("find.example", "https://www.find.example/s?q=50%25s&l=en".into()));
        for wrong in ["", "find.example/?q=%s", "https://find.example/", "https://%s/", "javascript:alert('%s')", "file:///c:/%s", "https://find.example/? %s", "https://me@find.example/?%s"] {
            assert_eq!(own(wrong).web("x").0, "Google", "{wrong}");
        }
        assert!(Engine::KNOWN.iter().all(|k| site(k.2).is_some()));
        assert_eq!(Engine::KNOWN.len() + 1, Engine::ALL.len());
    }
    #[test]
    fn values_are_clamped() {
        let c = Config::parse("[look]\ntint = 9.0\naccent = \"red\"\n[alerts]\nseconds = 0\n");
        assert_eq!((c.look.tint, c.look.accent.as_str(), c.alerts.seconds), (0.95, "", 2));
        for (key, part) in [("shadows", (|l| l.shadows) as fn(&Look) -> f32), ("corners", |l| l.corners)] {
            let of = |v: &str| part(&Config::parse(&format!("[look]\n{key} = {v}")).look);
            assert_eq!(["0", "35.4", "-3", "1000.0", "nan", "\"dark\""].map(of), [0.0, 35.0, 0.0, 100.0, 100.0, 100.0]);
        }
        assert_eq!(Config::parse("[look]\naccent = \"windows\"\n").look.accent, "windows");
    }
}
