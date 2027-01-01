//! Draws any view into a file, without touching the screen: `smooth --render home out.png`.
//! Used to look at the interface while working on it, and for the pictures in the docs.
use crate::layout::{self, Joint};
use crate::overlay::{self, Panel};
use crate::state::*;
use crate::ui::*;
use crate::views;
use smooth_compose::notch::Outline;
use smooth_compose::painter::Shared;
use smooth_compose::{Bitmap, Gfx, Painter, Sides, Solid};
use smooth_core::agents::{Agent, Maker, Phase};
use smooth_core::bluetooth::DeviceKind;
use smooth_core::color::{rgb, Color, Contrast};
use smooth_core::config::{Agents, AppsAs, AtRest, Backing, Config, Edge, Engine, Finish, Island, Layout, MusicColor, Several, Showing, StartButton, StartSize};
use smooth_core::date::{minutes, Date};
use smooth_core::drops::{offered, Offer};
use smooth_core::edit::TextBox;
use smooth_core::feeds::{Day, Hour, Sky, Town, Weather};
use smooth_core::i18n::tr;
use smooth_core::ics::Event;
use smooth_core::layout::Seat;
use smooth_core::lyrics::{Line, Song, Word};
use smooth_core::release::{Note, Release, Version};
use smooth_core::removal::{Entry, Remove};
use smooth_core::stand::{Rest, Stand};
use smooth_core::stash::{Picture, Sort, StashKind};
use smooth_core::store::{OwnEvent, Todo};
use smooth_core::tasks::{Aside, Task};
use smooth_core::usage::{Money, Plan, Window};
use smooth_core::{rect, Rect};
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::WinRT::*;

mod stage;

/// `what out.png [light] [contrast] [top] [detail] [capsule] [music-bar] [12h] [many] [en|pl|ru|…] [scale=1.5] [scroll=300] [set=status.seconds=true] [wall=picture.jpg] [accent=#rrggbb] [screen=1920x1080] [open=home] [lines=960,540]`
/// With an accent the picture is used as it is, so that several views can be put back into one scene. `open`: what is to
/// be open beside the whole bar, or what its pill tells. `lines`: what an island is caught by while it is dragged, either of
/// them may be missing. One stands by itself with `set=bar.places={cpu={anchor="top-right",x=0,y=0}}`. `bar-sides` has some at both sides
/// of the screen, and with `-over` a window reaches them; `set=bar.rest={cpu="detail"}` says how they rest.
pub fn run(args: &[String]) -> Result<()> {
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let has = |f: &str| args.iter().any(|a| a == f);
        let val = |f: &str| args.iter().find_map(|a| a.strip_prefix(f)?.strip_prefix('='));
        smooth_core::i18n::set_language(args.iter().find(|a| smooth_core::i18n::find(a).is_some()).map_or("en", |a| a.as_str()));
        let gfx = Gfx::new()?;
        // `digits=٠` for the ones that the region of Windows would ask for.
        gfx.shared.set_locale(smooth_core::i18n::tag(), val("digits").and_then(|d| d.chars().next()).unwrap_or(smooth_core::i18n::zero()));
        let scale: f32 = val("scale").and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let screen = val("screen").and_then(|s| s.split_once('x')).and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).unwrap_or((1920.0, 1080.0));
        crate::icons::LIGHT.store(has("light"), std::sync::atomic::Ordering::Relaxed);
        let scroll: f32 = val("scroll").and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let mut st = demo(!has("light"), val("wall"), val("accent").and_then(Color::parse));
        let name = args.first().map_or("bar", |s| s.as_str());
        let whole = name == "edit" || name.starts_with("edit-");
        if whole {
            stage::arrange(&mut st, name);
        }
        if has("top") {
            st.cfg.bar.edge = Edge::Top;
        }
        if has("detail") {
            st.cfg.bar.rest.insert(Island::Memory, Rest::Detail);
        }
        if has("capsule") {
            st.cfg.bar.finish = Finish::Capsule;
        }
        if has("music-bar") {
            st.cfg.bar.music_color = MusicColor::Bar;
        }
        if has("12h") {
            st.cfg.general.clock = smooth_core::config::Clock::H12;
        }
        if has("many") {
            many(&mut st);
        }
        for change in args.iter().filter_map(|a| a.strip_prefix("set=")) {
            match st.cfg.with(change) {
                Some(c) => st.cfg = c,
                None => eprintln!("no such setting: {change}"),
            }
        }
        if has("contrast") {
            // Two that come with Windows: Desert and Night sky.
            let [window, text, highlight, highlight_text, link] =
                if has("light") { [0xfffaef, 0x3d3d3d, 0x903909, 0xfff5e3, 0x1c5e75] } else { [0x000000, 0xffffff, 0xd6b4fd, 0x2b2b2b, 0x8080ff] }.map(rgb);
            st.contrast = Some(Contrast { window, text, highlight, highlight_text, link });
        }
        // A style brings its colour; the rest of the settings is as `set=` says.
        if st.cfg.look.motif != smooth_core::config::Motif::Off {
            st.accent = st.told_accent(st.pal.dark).unwrap_or(st.accent);
        }
        st.colour(st.pal.dark, st.accent);
        if !st.cfg.status.names_keyboard(&[1, 2]) {
            st.keyboard = Default::default();
        }
        gfx.shared.set_family(&st.cfg.look.font);
        if name == "menu-fonts" {
            st.fonts = gfx.shared.families();
        }
        if name == "layers" {
            let dir = std::path::PathBuf::from(args.get(1).map_or(".", |s| s.as_str()));
            let names: Vec<_> = args[2.min(args.len())..].iter().filter(|a| *a != "light" && smooth_core::i18n::find(a).is_none() && !a.contains('=')).collect();
            // Sharp enough to be seen from up close.
            crate::icons::SIZE.store(256, std::sync::atomic::Ordering::Relaxed);
            let picture = |f: &str| val(f).and_then(|p| os::image::load(p, 512).ok()).map(|p| Bitmap::new(p.w, p.h, p.bgra));
            let mut icons = std::collections::HashMap::from([("Notes".to_string(), picture("icon"))]);
            icons.insert(format!("{}{}", crate::icons::FACE, val("face").unwrap_or("")), picture("face"));
            let staged = || {
                let mut st = demo(!has("light"), None, val("accent").and_then(Color::parse));
                st.notes[0].face = val("face").map(|f| smooth_core::toast::Face { path: f.into(), round: true });
                if let Some(p) = val("cover").and_then(|p| os::image::load(p, 640).ok()) {
                    let tint = smooth_core::color::accent(&p.rgba());
                    st.cover = Some((Arc::new(p.clone()), Bitmap::new(p.w, p.h, p.bgra), tint));
                }
                st
            };
            return layers(&gfx, staged, icons, &dir, &names, scale);
        }
        let Some(list) = pick(&mut st, if whole { "bar" } else { name }) else {
            eprintln!("unknown view: {name}");
            std::process::exit(2);
        };
        let open = val("open").and_then(|name| pick(&mut st, name)).and_then(|v| v.into_iter().next()).filter(|w| !matches!(w, What::Island(_)));
        // The pill is as wide as before somebody pointed at it.
        if let Some(k) = st.keys.take() {
            let ctx = Ctx { apps: 0, monitor: k.monitor, w: screen.0, h: screen.1 };
            st.keys = Some(Keys { width: views::bar::pill_width(&st, &gfx.shared, ctx), ..k });
        }
        let lines = val("lines").and_then(|l| l.split_once(',')).map_or((None, None), |(x, y)| (x.parse().ok(), y.parse().ok()));
        let out = args.get(1).cloned().unwrap_or("out.png".into());
        // The first pass finds out which pictures are needed.
        for _ in 0..2 {
            gfx.shared.cut();
            let (w, h, px) =
                if whole { stage::paint(&gfx, &mut st, name, val("wall"), screen, scale)? } else { paint(&gfx, &st, &list, open.as_ref(), &resting(&st, name), lines, screen, scale, scroll)? };
            let wanted: Vec<String> = st.wanted.borrow_mut().drain().collect();
            for k in wanted {
                let i = crate::icons::load(&k, None).map(|p| Bitmap::new(p.w, p.h, p.bgra));
                st.icons.borrow_mut().insert(k, i);
            }
            os::image::save_png(std::path::Path::new(&out), &Pixels { w, h, bgra: px })?;
        }
        for s in gfx.shared.cut() {
            eprintln!("does not fit: {s}");
        }
        Ok(())
    }
}

/// Words made up for the picture.
fn read_along(st: &mut State) {
    let words = ["Lamps along the harbour", "Swaying in the rain", "", "Somebody is humming", "Waiting for a train", "All the windows glowing", "Someone waves goodbye"];
    let lines = words.iter().enumerate().map(|(i, w)| Line { at: 70.0 + 6.0 * i as f64, text: w.to_string(), words: vec![] }).collect();
    (st.cfg.pill.lyrics, st.cfg.bar.music_top) = (true, false);
    if let Some(id) = st.song() {
        st.lyrics.made_up(id, lines);
    }
    if let Some(t) = &mut st.track {
        t.position = 89.0;
    }
}
/// What a timer says at its end.
fn over(st: &State) -> Toast {
    let note = os::notify::Note { app: smooth_core::APP.into(), aumid: String::new(), title: tr("Time is up").into(), body: smooth_core::i18n::exact(600), source: None, ..st.notes[0].clone() };
    Toast { note, until: Instant::now() + Duration::from_secs(60), to: To::Timer(false) }
}

fn pick(st: &mut State, name: &str) -> Option<Vec<What>> {
    let page = |s: &str| Page::ALL.into_iter().find(|p| format!("{p:?}").to_lowercase() == s);
    let island = |s: &str| Island::ALL.iter().copied().find(|i| format!("{i:?}").to_lowercase() == s);
    Some(vec![match name {
        "bar" => return Some(vec![]),
        "bar-squares" => {
            st.cfg.bar.start_button = StartButton::Squares;
            return Some(vec![]);
        }
        "bar-no-start" => {
            st.cfg.bar.start_button = StartButton::Hidden;
            return Some(vec![]);
        }
        "bar-apart" | "bar-titles" => {
            (st.cfg.bar.several, st.cfg.bar.titles) = (Several::Apart, name == "bar-titles");
            return Some(vec![]);
        }
        "bar-lines" => {
            st.cfg.bar.marks = smooth_core::config::Marks::Lines;
            st.tasks.iter_mut().filter(|t| t.windows.is_empty()).for_each(|t| t.pinned = true);
            let lately: Vec<String> = st.apps.iter().map(|a| a.id.clone()).collect();
            st.tasks.extend(smooth_core::tasks::recent(&st.tasks, lately.iter().map(String::as_str), 2));
            return Some(vec![]);
        }
        "bar-progress" => {
            use smooth_platform::tray::{Pace, Progress};
            let windows: Vec<isize> = st.tasks.iter().filter_map(|t| t.windows.first().copied()).collect();
            let all = windows.into_iter().zip([(62, Pace::Going), (35, Pace::Paused), (80, Pace::Failed)]);
            st.progress = all.map(|(w, (percent, pace))| (w, Progress { percent, pace })).collect();
            return Some(vec![]);
        }
        "bar-strip" | "bar-windows-strip" | "bar-summaries-strip" | "bar-summary-strip" | "bar-mixed-strip" => {
            pick(st, name.strip_suffix("-strip")?);
            st.cfg.bar.backing = Backing::Always;
            return Some(vec![]);
        }
        "bar-airplane" | "bar-charging" | "bar-saver" | "bar-low" => {
            let b = st.battery.as_mut()?;
            match name {
                "bar-airplane" => st.net.flight = true,
                "bar-charging" => (b.charging, b.plugged) = (true, true),
                "bar-saver" => (b.percent, b.saver) = (18, true),
                _ => b.percent = 8,
            }
            return Some(vec![]);
        }
        "batteries-bar" => {
            st.cfg.bar.order.insert(0, Island::Batteries);
            return Some(vec![]);
        }
        // What is left of the islands at the edge: `-over` with windows under them, `-out` with the pointer on the first.
        "bar-detail" | "bar-detail-over" | "bar-detail-out" | "bar-summary" | "bar-summary-out" => {
            // One between others that are as ever.
            let how = if name.starts_with("bar-detail") { Rest::Detail } else { Rest::Summary };
            st.cfg.bar.rest.insert(Island::Memory, how);
            return Some(vec![]);
        }
        "bar-details" | "bar-details-over" | "bar-summaries" | "bar-summaries-over" | "bar-summaries-out" | "bar-mixed" | "bar-two" | "bar-two-over" | "bar-two-out" | "bar-merged"
        | "bar-merged-out" => {
            if name.starts_with("bar-summaries") {
                // One that is always whole would keep the others up on its line.
                st.cfg.bar.put(Island::Wallpaper, None);
                st.cfg.bar.put(Island::ShowDesktop, None);
            }
            let order: Vec<_> = st.cfg.bar.islands().collect();
            let all = |r: Rest| order.iter().map(|i| (*i, r)).collect::<Vec<_>>();
            st.cfg.bar.rest.extend(match name {
                "bar-details" | "bar-details-over" => all(Rest::Detail),
                "bar-mixed" => vec![
                    (Island::Github, Rest::Detail),
                    (Island::Cpu, Rest::Summary),
                    (Island::Memory, Rest::Summary),
                    (Island::Pill, Rest::Full),
                    (Island::Ai, Rest::Detail),
                    (Island::ShowDesktop, Rest::Detail),
                ],
                "bar-two" | "bar-two-over" | "bar-two-out" => vec![(Island::Cpu, Rest::Detail), (Island::Memory, Rest::Detail)],
                "bar-merged" | "bar-merged-out" => vec![(Island::Cpu, Rest::Detail), (Island::Memory, Rest::Detail), (Island::Status, Rest::Detail)],
                _ => all(Rest::Summary),
            });
            return Some(vec![]);
        }
        "bar-windows" | "bar-windows-details" | "bar-windows-summaries" | "bar-windows-out" => {
            st.cfg.bar.put(Island::Wallpaper, None);
            st.cfg.bar.arrange(Layout::Windows);
            if name != "bar-windows" {
                // Islands hide in all three rows.
                let how = if name == "bar-windows-details" { Rest::Detail } else { Rest::Summary };
                st.cfg.bar.rest = st.cfg.bar.islands().map(|i| (i, how)).collect();
            }
            return Some(vec![]);
        }
        // The whole bar while nothing goes on and the pill is not there.
        "bar-quiet" => {
            quiet(st);
            st.cfg.pill.at_rest = AtRest::Nothing;
            return Some(vec![]);
        }
        "home" | "player" => {
            st.apps.iter_mut().find(|a| a.id == "MSEdge")?.target = r"C:\Apps\msedge.exe".into();
            st.sound.sessions.push(os::audio::Session { exe: r"C:\Apps\msedge.exe".into(), volume: 0.65, muted: false, playing: true });
            if name == "player" {
                What::Player
            } else {
                What::Home
            }
        }
        // Spotify's app shows here what plays on one of the devices.
        "player-far" => {
            spotify(st, "spotify-devices-far")?;
            st.sound.sessions.push(os::audio::Session { exe: r"C:\Apps\Spotify.exe".into(), volume: 0.65, muted: false, playing: false });
            What::Player
        }
        "calendar" => What::Calendar,
        "month" => {
            st.month = true;
            st.tab = Tab::Todo;
            What::Home
        }
        "notes" | "notes-many" | "notes-open" => {
            st.tab = Tab::Notes;
            if name != "notes" {
                let first = st.notes[0].clone();
                st.notes.extend([(3, "Ola Nowak", "The photos are in the shared folder now"), (4, "Newsletter", "Five walks for a rainy weekend")].map(|(id, title, body)| os::notify::Note {
                    id,
                    title: title.into(),
                    body: body.into(),
                    at: first.at - 900 * id as i64,
                    ..first.clone()
                }));
            }
            if name == "notes-open" {
                st.unfolded = st.note_rows()[0].group.clone();
            }
            What::Home
        }
        "notices" => {
            notices(st, 4);
            What::Widget(Island::Notifications)
        }
        "call" => {
            call(st, "")?;
            What::Widget(Island::Call)
        }
        "start" => What::Start,
        "start-small" => {
            st.cfg.search.start_size = StartSize::Small;
            What::Start
        }
        "start-large" => {
            (st.cfg.search.start_size, st.cfg.search.pinned) = (StartSize::Large, false);
            // The one Windows shows for somebody without a picture.
            st.user_picture = Some(r"C:\ProgramData\Microsoft\User Account Pictures\user-192.png".into());
            What::Start
        }
        "start-list" => {
            (st.cfg.search.apps_as, st.cfg.search.folders, st.cfg.search.recent) = (AppsAs::List, true, false);
            for i in [2, 3, 4] {
                st.apps[i].folder = "Accessories".into();
            }
            st.open_folders.insert("Accessories".into());
            What::Start
        }
        "start-folders" | "start-folder" | "start-rename" => {
            use smooth_core::start::Tile;
            let mut pins = st.start_pins();
            let app = |i: usize| Tile::App(st.taskbar_pins[i].clone());
            pins.group(&app(2), &app(1), tr("Apps"));
            pins.group(&app(3), &Tile::Folder(1), tr("Apps"));
            st.cfg.bar.start_pins = Some(pins);
            if name != "start-folders" {
                st.start_folder = Some(1);
            }
            if name == "start-rename" {
                let mut field = TextBox::new(tr("Apps"));
                field.select_all();
                st.field = Some(Field::FolderName);
                st.drafts.insert(Field::FolderName, field);
            }
            What::Start
        }
        "start-new-folder" | "start-insert" => {
            use smooth_core::start::{Drag, Tile, Zone};
            let mut d = Drag::new(&st.start_pins(), None, &Tile::App(st.taskbar_pins[3].clone()))?;
            d.aim(Some(if name == "start-new-folder" { Zone::Over(1) } else { Zone::Between(1) }), false);
            d.arm();
            st.pin_drag = Some(d);
            What::Start
        }
        "search" => {
            st.drafts.insert(Field::Search, TextBox::new("no"));
            st.field = Some(Field::Search);
            st.results = crate::search::results(st, "no");
            What::Start
        }
        "code" => What::Code,
        "update" | "updating" | "updated" | "stuck" => {
            st.update = new_version(name != "updated");
            match name {
                "updating" => st.update.stage = Stage::Fetching(0.46),
                "stuck" => st.update.stage = Stage::Failed(tr("What arrived is not what was published").into()),
                _ => {}
            }
            What::Update
        }
        "clips" | "clips-large" | "clips-picture" | "clips-pictures" | "clips-search" | "clips-empty" | "shot" | "pill-shot" => {
            copy(st);
            if name.ends_with("pictures") {
                st.sort = Sort::Pictures;
            }
            if name.ends_with("search") {
                st.drafts.insert(Field::Clips, TextBox::new("the"));
            }
            if name.ends_with("empty") {
                st.stash = Default::default();
            }
            st.field = Some(Field::Clips);
            st.clips = st.stash.find(st.draft(Field::Clips), st.sort);
            st.selected = st.newest();
            st.peek = name.ends_with("large");
            if name.ends_with("picture") {
                st.selected = st.clips.iter().position(|c| st.stash.get(*c).is_some_and(|i| i.shot())).unwrap_or(0);
            }
            st.reads = Some(true);
            match name {
                "shot" => What::Shot,
                "pill-shot" => {
                    (st.track, st.code) = (None, None);
                    What::Island(Island::Pill)
                }
                _ => What::Clips,
            }
        }
        "drop" | "drop-zip" | "drop-files" | "drop-files-zip" | "drop-music" | "pill-making" | "pill-made" => {
            let files = if name.contains("files") || name == "drop-music" { vec![r"C:\Notes\list.txt".to_string()] } else { vec![r"C:\Notes\harbour.webp".to_string(), r"C:\Notes\pier.png".into()] };
            st.offers = offered(&files);
            if name.ends_with("zip") {
                st.over = Offer::Zip;
            }
            if !name.starts_with("pill") {
                // As wide as the pill was.
                if name == "drop-music" {
                    st.reach = 340.0;
                }
                return Some(vec![What::Drop]);
            }
            (st.track, st.code) = (None, None);
            let from = views::clips::names(&files);
            if name == "pill-making" {
                st.making.push(Making { id: 0, offer: Offer::Jpg, from, stop: Default::default() });
            } else {
                let mut note = st.notes.first()?.clone();
                (note.app, note.aumid, note.face, note.title, note.body) = (smooth_core::APP.into(), String::new(), None, from, tr("Ready in the stash").into());
                st.toast = Some(Toast { note, until: Instant::now() + Duration::from_secs(60), to: To::Stash });
            }
            What::Island(Island::Pill)
        }
        "pill-prompt" => {
            st.prompt = Some(1);
            What::Island(Island::Pill)
        }
        "find" => {
            st.drafts.insert(Field::Find, TextBox::new("wi"));
            st.field = Some(Field::Find);
            What::Settings(Page::General)
        }
        "about" => {
            st.update = new_version(true);
            What::Settings(Page::About)
        }
        "newer" => {
            st.update = new_version(true);
            What::Home
        }
        "switcher" => {
            st.pointed = st.switch.get(st.selected).copied();
            What::Switcher
        }
        "windows" => What::Windows("Notes".into()),
        // Buttons that programs put there: some of each kind, and as they usually are.
        "windows-buttons" => {
            thumb_buttons(st);
            What::Windows("Notes".into())
        }
        "windows-buttons-one" => {
            thumb_buttons(st);
            What::Windows("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into())
        }
        // With some that Windows has no picture of.
        "switcher-missing" | "windows-missing" => {
            st.refused.extend([21, 62]);
            if name == "switcher-missing" {
                What::Switcher
            } else {
                What::Windows("Notes".into())
            }
        }
        "media-preview" | "media-paused" => {
            let id = "MSEdge";
            st.players.push(os::media::Player { key: 1, app: id.into(), playing: name == "media-preview", can_play_pause: true, can_prev: true, can_next: true });
            st.owner.insert(401, id.into());
            st.wins.push(os::wins::Win { hwnd: 401, title: "Northern Lights – The Quiet Hours".into(), aumid: id.into(), exe: String::new(), pid: 1, minimized: true, monitor: 1 });
            What::Windows(id.into())
        }
        "carried" => What::Carried(61),
        "quick" => What::Quick(Quick::Main),
        "quick-drives" => {
            let disk = |letter, label: &str, free: u64| os::stats::Disk { letter, label: label.into(), free: free << 30, total: 256 << 30, busy: 0.0 };
            st.drives = vec![os::drives::Drive { number: 2, disks: vec![disk('E', "Holiday", 28)] }, os::drives::Drive { number: 3, disks: vec![disk('F', "Backup", 81), disk('G', "Photos", 40)] }];
            st.ejecting = vec![3];
            What::Quick(Quick::Main)
        }
        "quick-all" => {
            st.cfg.quick.tiles = smooth_core::config::Tile::ALL.to_vec();
            st.cfg.quick.percent = true;
            What::Quick(Quick::Main)
        }
        "tray-quick" | "tray-pins" | "tray-bar" | "tray-arrow" | "bar-sides" | "bar-sides-over" => {
            for (id, label) in [
                ("Microsoft.Windows.Explorer", "Explorer"),
                (r"C:\Windows\System32\notepad.exe", "Notepad"),
                (r"C:\Windows\System32\Taskmgr.exe", "Task Manager"),
                ("MSEdge", "Microsoft Edge"),
                (r"C:\Windows\System32\SnippingTool.exe", "Snipping Tool"),
                (r"C:\Windows\System32\mstsc.exe", "Remote Desktop"),
            ] {
                let Some(p) = crate::icons::load(id, None) else { continue };
                let i = st.tray.len();
                st.icons.borrow_mut().insert(format!("tray:{i}"), Some(Bitmap::new(p.w, p.h, p.bgra.clone())));
                let mut icon = os::tray::Icon::default();
                icon.tip = label.into();
                icon.pin_key = id.into();
                icon.image = Some(Arc::new(p));
                st.tray.push(icon);
                if matches!(i, 0 | 2 | 3) {
                    st.cfg.bar.toggle_tray_pin(id);
                }
            }
            match name {
                // One of each kind at the left and the right edge of the screen.
                "bar-sides" | "bar-sides-over" => {
                    use smooth_core::place::{Anchor, Place};
                    if st.cfg.bar.places.is_empty() {
                        let at = |i, anchor, y| (i, Place { anchor, x: 0.0, y });
                        let (left, right) = (Anchor::Left, Anchor::Right);
                        st.cfg.bar.places = [
                            at(Island::Music, left, -260.0),
                            at(Island::Cpu, left, -130.0),
                            at(Island::Apps, left, 80.0),
                            at(Island::Pill, right, -260.0),
                            at(Island::Tray, right, -130.0),
                            at(Island::Status, right, 100.0),
                        ]
                        .into();
                    }
                    st.tasks.retain(|t| matches!(t.id.as_str(), "Microsoft.Windows.Explorer" | "MSEdge" | "Notes"));
                    return Some(vec![]);
                }
                "tray-bar" => {
                    for i in [Island::Wallpaper, Island::Github, Island::Ai] {
                        st.cfg.bar.put(i, None);
                    }
                    st.tasks.retain(|t| matches!(t.id.as_str(), "Microsoft.Windows.Explorer" | "MSEdge" | "Notes"));
                    st.code = None;
                    return Some(vec![]);
                }
                "tray-arrow" => {
                    st.cfg.bar.tray_arrow = true;
                    What::Widget(Island::Tray)
                }
                "tray-quick" => What::Quick(Quick::Main),
                _ => What::Quick(Quick::Tray),
            }
        }
        "wifi" | "wifi-refreshing" => {
            st.net.scanning = name == "wifi-refreshing";
            What::Quick(Quick::Wifi)
        }
        "wifi-password" => {
            st.drafts.insert(Field::WifiPassword, TextBox::new("correct horse battery"));
            (st.field, st.wifi_show) = (Some(Field::WifiPassword), true);
            What::Quick(Quick::Wifi)
        }
        "wifi-forget" => {
            st.net.networks[1].known = true;
            (st.wifi_ask, st.wifi_open, st.wifi_forget) = (None, Some("Lighthouse".into()), Some("Harbour Guest".into()));
            What::Quick(Quick::Wifi)
        }
        "wifi-joining" => {
            (st.wifi_ask, st.wifi_open, st.net.joining) = (None, Some("Lighthouse".into()), Some("Library".into()));
            What::Quick(Quick::Wifi)
        }
        "bluetooth" => What::Quick(Quick::Bluetooth),
        "bluetooth-asked" => {
            st.net.asked = [(1, false, false), (2, true, false), (3, true, true)].map(|(n, connect, failed)| os::net::Asked { device: n, connect, failed }).into();
            What::Quick(Quick::Bluetooth)
        }
        "mixer" | "mixer-empty" => {
            st.mixer = true;
            if name == "mixer-empty" {
                st.sound.sessions.clear();
            }
            What::Quick(Quick::Main)
        }
        "vpn" | "vpn-asked" => {
            st.net.dialing = (name == "vpn-asked").then(|| ("Home".into(), true));
            What::Quick(Quick::Vpn)
        }
        "vpn-none" => {
            st.net.vpns.clear();
            What::Quick(Quick::Vpn)
        }
        "sound" => What::Quick(Quick::Sound),
        "player-lyrics" => {
            read_along(st);
            st.tab = Tab::Lyrics;
            What::Player
        }
        "lyrics" => {
            read_along(st);
            st.tab = Tab::Lyrics;
            What::Home
        }
        "power" => What::Quick(Quick::Power),
        "weather" | "weather-day" => {
            st.forecast = if name == "weather" { 0 } else { 2 };
            What::Weather
        }
        "menu" => What::Menu(Menu::App("Notes".into())),
        "menu-recent" => {
            let files = [r"C:\Work\Garden.txt", r"C:\One\Letter.txt", r"C:\Two\Letter.txt"].map(String::from).to_vec();
            st.jumps = vec![smooth_core::jumps::Group { title: tr("Recent").into(), jumps: smooth_core::jumps::documents(files) }];
            What::Menu(Menu::App("Notes".into()))
        }
        "settings-town" => {
            st.cfg.weather.town = None;
            What::Settings(Page::Feeds)
        }
        "menu-sender" => What::Menu(Menu::Sender("Notes".into(), true)),
        "menu-tray" => {
            (st.in_tray, st.cfg.bar.by_tray) = (true, vec!["Notes".into()]);
            What::Menu(Menu::App("Notes".into()))
        }
        "menu-limits" => What::Menu(Menu::Part(Island::Ai, Part::Limits)),
        "menu-engine" => What::Menu(Menu::Engine),
        "search-settings" => {
            (st.cfg.search.engine, st.cfg.search.apps_as) = (Engine::Own, AppsAs::List);
            What::Settings(Page::Search)
        }
        "menu-system" => What::Menu(Menu::System),
        "menu-letters" => What::Menu(Menu::Letters),
        "menu-start" => What::Menu(Menu::StartApp("Notes".into())),
        "menu-language" => What::Menu(Menu::Language),
        "menu-islands" => What::Menu(Menu::Islands),
        "menu-rest" => What::Menu(Menu::Part(Island::Status, Part::Rest)),
        "menu-apps" => What::Menu(Menu::Part(Island::Apps, Part::OpenApps)),
        "menu-music" => What::Menu(Menu::Island(Island::Music)),
        "menu-colour" => What::Menu(Menu::Part(Island::Music, Part::Colour)),
        "menu-hidden" => What::Menu(Menu::Part(Island::Apps, Part::Hidden)),
        "menu-island-apps" => What::Menu(Menu::Island(Island::Apps)),
        "menu-icons" => What::Menu(Menu::Part(Island::Apps, Part::Icons)),
        "menu-island" => What::Menu(Menu::Island(Island::Status)),
        "menu-calendar" => What::Menu(Menu::Calendar),
        "menu-calendars" => What::Menu(Menu::SecondCalendar),
        "menu-fonts" => What::Menu(Menu::Fonts),
        "menu-screens" => What::Menu(Menu::Screens),
        "menu-power" => What::Menu(Menu::Power),
        "menu-date" => What::Menu(Menu::Part(Island::Status, Part::Date)),
        "menu-keyboard" => What::Menu(Menu::Keyboard),
        "menu-drive" => What::Menu(Menu::Part(Island::Disk, Part::Drive)),
        "menu-adapter" => {
            st.cfg.bar.show(Island::Network, true);
            What::Menu(Menu::Part(Island::Network, Part::Adapter))
        }
        "menu-card" => {
            st.cfg.bar.show(Island::Gpu, true);
            What::Menu(Menu::Part(Island::Gpu, Part::Card))
        }
        "menu-bin" => What::Menu(Menu::RecycleBin),
        "menu-idle" => What::Menu(Menu::Part(Island::Pill, Part::AtRest)),
        "menu-desktops" => What::Menu(Menu::Desktops),
        "menu-program" => What::Menu(Menu::Program(st.top.get(1)?.clone())),
        "menu-end" => What::Menu(Menu::End(st.top.get(1)?.clone())),
        "menu-reset" => What::Menu(Menu::Reset(Page::Look)),
        "menu-gather" => What::Menu(Menu::Gather),
        "menu-learned" => What::Menu(Menu::Learned),
        "settings-privacy-new" => {
            st.habits = Default::default();
            What::Settings(Page::Privacy)
        }
        "menu-uninstall" => What::Menu(Menu::Uninstall("Notes".into())),
        "note-over" => {
            st.toast = Some(over(st));
            What::Note
        }
        "note" => {
            st.toast = st.notes.first().map(|n| Toast { note: n.clone(), until: Instant::now() + Duration::from_secs(60), to: To::Sender });
            What::Note
        }
        "tip" => What::Tip("Visual Studio Code".into()),
        "tip-status" => What::Tip(views::bar::status(st).join(" · ")),
        "welcome0" => What::Welcome(0),
        "welcome1" => What::Welcome(1),
        "welcome2" => What::Welcome(2),
        "music" => What::Music,
        "wallpapers" => engine(st, "")?,
        _ => match name.split_once('-') {
            // The island of the music, and its player in every state it can be in.
            Some(("music", mode)) if mode.starts_with("spotify") => {
                spotify(st, mode)?;
                What::Music
            }
            Some(("music", mode)) => {
                if mode.starts_with("words") {
                    sing(st, mode)?;
                }
                let t = st.track.as_mut()?;
                match mode {
                    "island" | "line" => {}
                    _ if mode.starts_with("words") => {}
                    "modes" => (t.shuffle, t.repeat) = (Some(true), Some(os::media::Repeat::One)),
                    "paused" | "rest" => t.playing = false,
                    "one" => (t.sources, t.can_shuffle, t.can_repeat) = (1, false, false),
                    "live" => (t.duration, t.can_seek, t.can_next, t.can_prev, t.can_shuffle, t.can_repeat) = (0.0, false, false, false, false, false),
                    "plain" => {
                        (t.artist, t.title) = (String::new(), "Northern Lights and Other Songs for a Very Long Winter by the Sea".into());
                        st.cover = None;
                    }
                    "bare" => {
                        t.artist.clear();
                        st.cover = None;
                    }
                    // Covers that are hardest to tell from what is around them.
                    "black" | "white" => {
                        let v = if mode == "black" { 6 } else { 250 };
                        let p = Pixels { w: 1, h: 1, bgra: vec![v, v, v, 255] };
                        st.cover = Some((Arc::new(p.clone()), Bitmap::new(p.w, p.h, p.bgra), None));
                    }
                    "long" => {
                        t.title = "Northern Lights and Other Songs for a Very Long Winter by the Sea".into();
                        t.artist = "The Quiet Hours and the Orchestra of the Northern Coast".into();
                    }
                    "brief" => {
                        st.cfg.bar.rest.insert(Island::Music, Rest::Summary);
                    }
                    _ => return None,
                }
                match mode {
                    "island" | "rest" | "bare" | "long" | "black" | "white" => What::Island(Island::Music),
                    "brief" => What::Brief(Island::Music),
                    "line" => What::Line(Island::Music),
                    _ => What::Music,
                }
            }
            // A call, in its place on the bar.
            Some(("bar", mode)) if mode.starts_with("call") => {
                st.cfg.bar.order = vec![Island::Cpu, Island::Status, Island::Pill, Island::Apps];
                call(st, mode.strip_prefix("call")?.trim_start_matches('-'))?;
                return Some(vec![]);
            }
            Some(("call", mode)) => {
                call(st, mode)?;
                What::Widget(Island::Call)
            }
            // What has just come, and the list. The bar has the island for it at its end.
            Some(("bar", mode)) if mode.starts_with("notices") => {
                st.cfg.bar.right = vec![Island::Notifications];
                if mode != "notices-crowded" {
                    st.cfg.bar.order = vec![Island::Cpu, Island::Memory, Island::Status, Island::Pill, Island::Apps];
                }
                notices(st, mode.strip_prefix("notices-").and_then(|n| n.parse().ok()).unwrap_or(4));
                st.notices.hush(true, Instant::now());
                return Some(vec![]);
            }
            Some(("notices", mode)) => {
                match mode {
                    "one" | "who" | "again" | "long" | "more" => {
                        if mode == "who" {
                            st.cfg.alerts.shows = smooth_core::notices::Shows::Sender;
                        }
                        notices(st, if mode == "more" { 4 } else { 1 });
                        if mode == "again" {
                            let more = [(5, "I found the blue folder too"), (6, "And the keys")].map(|(id, body)| os::notify::Note { id, body: body.into(), ..st.notes[0].clone() });
                            st.notes.splice(0..0, more);
                        }
                        if mode == "long" {
                            st.notes[0].title = "The Friends of the Old Harbour and the Lighthouse at the End of the Pier".into();
                            st.notes[0].body = "The harbour office opens at eight. Bring the blue folder and both sets of keys, and ask for the tide table at the desk. ".repeat(4);
                        }
                        if mode == "more" {
                            let more = [(7, "Weather"), (8, "Backup"), (9, "Photos")].map(|(id, app)| os::notify::Note { id, app: app.into(), ..st.notes[3].clone() });
                            st.notes.extend(more);
                        }
                        let new: Vec<u32> = st.notes.iter().map(|n| n.id).collect();
                        arrive(st, &new);
                        while let Some(t) = st.notices.next().filter(|_| mode == "more" && !matches!(st.notices.shown(), Some(smooth_core::notices::Shown::More { .. }))) {
                            st.notices.tick(t);
                        }
                        return Some(vec![What::Arrival]);
                    }
                    "list-who" => {
                        st.cfg.alerts.shows = smooth_core::notices::Shows::Sender;
                        notices(st, 4);
                    }
                    "list-long" => {
                        notices(st, 4);
                        for n in &mut st.notes {
                            n.title = format!("{} and the Friends of the Old Harbour and the Lighthouse", n.title);
                            n.body = "The harbour office opens at eight. Bring the blue folder and both sets of keys, and ask for the tide table at the desk. ".repeat(4);
                        }
                        arrive(st, &[]);
                    }
                    "empty" => notices(st, 0),
                    "denied" => {
                        notices(st, 0);
                        st.notes_denied = true;
                    }
                    _ => return None,
                }
                What::Widget(Island::Notifications)
            }
            Some(("wallpapers", mode)) => engine(st, mode)?,
            Some(("settings", mode)) if mode.starts_with("spotify") => {
                use crate::spotify::Stage;
                use smooth_core::spotify::Trouble;
                let id = if mode == "spotify-bad" { "my own app" } else { "0123456789abcdef0123456789abcdef" };
                let (stage, id) = match mode {
                    "spotify" => (Stage::None, ""),
                    "spotify-bad" => (Stage::None, id),
                    "spotify-ready" => (Stage::Out(None), id),
                    "spotify-waiting" => (Stage::Waiting, id),
                    "spotify-connected" | "spotify-barred" => (Stage::In, id),
                    "spotify-late" => (Stage::Out(Some(Trouble::TooLate)), id),
                    "spotify-ended" => (Stage::Out(Some(Trouble::Ended)), id),
                    "spotify-stuck" => (Stage::Stuck, id),
                    _ => return None,
                };
                (st.spotify.stage, st.spotify.barred, st.cfg.feeds.spotify) = (stage, mode == "spotify-barred", id.into());
                st.drafts.insert(Field::Spotify, TextBox::new(id));
                What::Settings(Page::of(Island::Music))
            }
            Some(("settings", "pill")) => {
                (st.cfg.pill.at_rest, st.cfg.pill.words) = (AtRest::Words, "Back at two".into());
                st.bright = Some(70);
                let player = |key, app: &str| os::media::Player { key, app: app.into(), playing: true, can_play_pause: true, can_prev: true, can_next: true };
                st.players = vec![player(1, "MSEdge"), player(2, "Spotify.exe")];
                st.cfg.pill.quiet = vec!["MSEdge".into()];
                st.drafts.insert(Field::Words, TextBox::new("Back at two"));
                What::Settings(Page::of(Island::Pill))
            }
            Some(("settings", p)) => {
                // `settings-bar-screen`: for one screen alone.
                let one = p.strip_suffix("-screen");
                st.only = one.map(|_| st.displays[1].key.clone());
                let p = one.unwrap_or(p);
                What::Settings(match p.strip_prefix("island-") {
                    Some(i) => {
                        // A page has nothing but its switch while the island is not shown.
                        if i == "call" {
                            st.cfg.bar.show(Island::Call, true);
                        }
                        Page::Island(island(i)?)
                    }
                    None => page(p)?,
                })
            }
            Some(("menu", i)) => {
                let i = island(i.strip_prefix("island-")?)?;
                // As above.
                if i == Island::Call {
                    st.cfg.bar.show(i, true);
                }
                What::Menu(Menu::Island(i))
            }
            Some(("widget", i)) => What::Widget(island(i)?),
            Some(("island", i)) => What::Island(island(i)?),
            Some(("pill", mode)) => {
                if !mode.starts_with("music") {
                    st.track = None;
                }
                st.cfg.bar.music_top = false;
                if mode.starts_with("agent") {
                    // An event that soon begins comes first.
                    st.events.clear();
                    st.own.clear();
                }
                let soon = Instant::now() + Duration::from_secs(60);
                match mode {
                    "over" => st.toast = Some(over(st)),
                    "soon" => {
                        let note = os::notify::Note { title: "Design review".into(), body: format!("{}  Small room", st.clock(990)), ..over(st).note };
                        st.toast = Some(Toast { note, until: soon, to: To::Event(Some("https://meet.jit.si/a".into())) });
                    }
                    "toast" => st.toast = st.notes.first().map(|n| Toast { note: n.clone(), until: soon, to: To::Sender }),
                    "download" => {
                        let note = os::notify::Note { title: "win.ini".into(), body: format!("{} · 2.4 MB", tr("Downloaded")), aumid: String::new(), face: None, source: None, ..st.notes[0].clone() };
                        st.toast = Some(Toast { note, until: soon, to: To::File(r"C:\Windows\win.ini".into()) })
                    }
                    "spotify-ended" | "spotify-failed" => {
                        use smooth_core::spotify::Trouble;
                        let (title, body) = if mode == "spotify-ended" {
                            (tr("Spotify has ended the connection"), tr("Connect again in the settings of the music island").into())
                        } else {
                            (tr("That did not work"), crate::spotify::short(Trouble::Unclear))
                        };
                        let note = os::notify::Note { app: smooth_core::APP.into(), title: title.into(), body, aumid: String::new(), face: None, source: None, ..st.notes[0].clone() };
                        st.toast = Some(Toast { note, until: soon, to: To::Sender });
                    }
                    "agent" => st.agents = Some(vec![agent("Dark theme for the settings", Phase::Question)]),
                    "agents" => st.agents = Some(vec![agent("Dark theme for the settings", Phase::Working), agent("Release notes", Phase::Working)]),
                    "agent-copilot" => st.agents = Some(vec![Agent { by: Maker::Copilot, ..agent("Dark theme for the settings", Phase::Approval) }]),
                    "code" => {}
                    "music-line" => st.cfg.pill.progress = true,
                    "music-lyrics" => read_along(st),
                    "music-keys" => st.keys = Some(Keys { monitor: 1, width: 0.0, hold: false }),
                    "music-long" => {
                        st.track.as_mut()?.title = "Northern Lights over the Old Harbour".into();
                        st.keys = Some(Keys { monitor: 1, width: 0.0, hold: false });
                    }
                    "music-short" => {
                        st.events.clear();
                        st.own.clear();
                        st.agents = None;
                        let t = st.track.as_mut()?;
                        (t.title, t.artist, t.playing, t.can_prev) = ("Lights".into(), "Quiet".into(), false, false);
                        st.keys = Some(Keys { monitor: 1, width: 0.0, hold: true });
                    }
                    "volume" => st.volume_until = Some(soon),
                    "louder" => (st.volume_until, st.louder) = (Some(soon), st.tasks.iter().find(|t| !t.windows.is_empty()).map(|t| (t.id.clone(), 0.4))),
                    "keyboard" => st.keyboard_until = Some(soon),
                    "caps" => st.hint = Some(Hint { glyph: g::KEYBOARD, what: "Caps Lock".into(), how: tr("On"), until: soon }),
                    "output" => st.hint = Some(Hint { glyph: g::HEADPHONES, what: "Headphones (WH-900)".into(), how: "", until: soon }),
                    "light" => st.light = Some((0.7, soon)),
                    "greeting" | "date" | "weather" | "words" | "dot" => {
                        quiet(st);
                        st.cfg.pill.words = "Back at two".into();
                        st.cfg.pill.at_rest = match mode {
                            "date" => AtRest::Date,
                            "weather" => AtRest::Weather,
                            "words" => AtRest::Words,
                            "dot" => AtRest::Dot,
                            _ => AtRest::Greeting,
                        };
                    }
                    "stopwatch" => st.timer = Some(Timer::up(Duration::from_secs(754))),
                    "timer" => st.timer = Some(Timer { total: 1500, ends: Instant::now() + Duration::from_secs(1112), paused: None, focus: true }),
                    _ => {}
                }
                (st.cfg.alerts.agents, st.cfg.alerts.copilot) = (Agents::All, Agents::All);
                if mode != "code" {
                    st.code = None;
                }
                if mode == "call" {
                    (st.events[0].start, st.events[0].link) = (st.now + 240, Some("https://meet.jit.si/a".into()));
                }
                if mode == "next" {
                    st.events[0].start = st.now + 720;
                }
                What::Island(Island::Pill)
            }
            _ => return None,
        },
    }])
}

/// A song with words, none of which has ever been sung.
fn sing(st: &mut State, mode: &str) -> Option<()> {
    let lines = [
        "The kettle sings a quarter tone",
        "",
        "Seven boats and a yellow door",
        "We count the lamps along the quay",
        "One for the baker, one for the clock on the wall",
        "Nobody asks what the tide has to say",
        "Turn the page and leave it there",
        "The morning is late again",
    ];
    let long = [
        "A short one first",
        "This is a line that somebody forgot to break anywhere, so it goes on over the edge and into the next row",
        "And this one never ends: it names every station between the harbour and the hills, the price of the ticket, the colour of the seats, who got off and who stayed, and what the weather was like at each of them",
        "Wirklichkeitswahrnehmungsverschiebungsgeschichten",
        "Then all is well",
    ];
    let scripts = ["光の駅で青い傘を三つ数えて角の時計がまた遅れるのを見ていた", "الباب الأصفر قرب البحر", "שבע סירות ודלת צהובה", "Naïve café 👩‍👩‍👧‍👦 and a flag 🇵🇹 too", "ประตูสีเหลืองริมทะเล"];
    let (text, now): (&[&str], usize) = match mode {
        "words" | "words-lines" | "words-plain" | "words-pause" | "words-first" | "words-paused" | "words-coming" => (&lines, 4),
        "words-long" => (&long, 1),
        "words-longer" => (&long, 2),
        "words-longest" => (&long, 3),
        "words-cjk" => (&scripts, 0),
        "words-arabic" => (&scripts, 1),
        "words-hebrew" => (&scripts, 2),
        "words-emoji" => (&scripts, 3),
        "words-thai" => (&scripts, 4),
        _ => return None,
    };
    let now = if mode == "words-pause" { 1 } else { now };
    let mut song = Song { duration: 214.0, lines: vec![], plain: vec![], instrumental: false };
    if mode == "words-plain" {
        song.plain = text.iter().map(|l| l.to_string()).collect();
    } else {
        song.lines = text.iter().enumerate().map(|(n, l)| Line { at: 20.0 + n as f64 * 10.0, text: l.to_string(), words: vec![] }).collect();
    }
    if !matches!(mode, "words-lines" | "words-pause") {
        for l in &mut song.lines {
            // Where nobody puts spaces, two letters at a time.
            let ends: Vec<usize> = if l.text.contains(' ') { l.text.match_indices(' ').map(|m| m.0 + 1).collect() } else { l.text.char_indices().step_by(2).skip(1).map(|c| c.0).collect() };
            let starts = std::iter::once(0).chain(ends.iter().copied());
            l.words = starts.zip(ends.iter().copied().chain([l.text.len()])).enumerate().map(|(n, (a, b))| Word { at: l.at + n as f64 * 0.8, until: None, text: a..b }).collect();
        }
    }
    let t = st.track.as_mut()?;
    t.position = if mode == "words-first" { 3.0 } else { 20.0 + now as f64 * 10.0 + 3.5 };
    t.playing = mode != "words-paused";
    st.cfg.bar.lyrics = true;
    let id = st.song()?;
    st.lyrics.asked(id.clone());
    if mode != "words-coming" {
        st.lyrics.answered(id, Ok(vec![song]), Instant::now());
    }
    st.lyrics.beside = true;
    Some(())
}

/// Spotify plays, and there is an account. The songs are made up.
fn spotify(st: &mut State, mode: &str) -> Option<()> {
    use crate::spotify::List;
    use smooth_core::spotify::{Device, Kind, Queue, Song, Trouble};
    let song = |title: &str, artists: &[&str], seconds| Song { id: None, title: title.into(), artists: artists.iter().map(|a| a.to_string()).collect(), album: String::new(), seconds, cover: None };
    let next = vec![
        song("Seven Boats", &["The Quiet Hours"], 187),
        song("A Yellow Door", &["Marlow", "The Quiet Hours"], 241),
        song("Lamps along the Quay, as It Was Sung the Very First Time", &["The Orchestra of the Northern Coast"], 402),
        song("Late Tide", &["Ola & Olek"], 95),
        song("The Whole Night in One Piece", &["Harbour Radio"], 4210),
        song("青い傘", &["光の駅"], 214),
        song("One for the Baker", &["Marlow"], 178),
    ];
    let t = st.track.as_mut()?;
    t.app = "Spotify.exe".into();
    if mode.contains("alone") {
        t.sources = 1;
    }
    if let Some(mode) = mode.strip_prefix("spotify-devices") {
        let one = |id: &str, kind, active| Device { id: id.into(), name: id.into(), kind, active, locked: id == "Living room" };
        let mut all = vec![one("Desk", Kind::Computer, true), one("Phone", Kind::Phone, false), one("Kitchen", Kind::Speaker, false), one("Living room", Kind::Tv, false)];
        let to = (mode == "-moving").then_some("Kitchen");
        match mode {
            "" | "-moving" => {}
            "-far" | "-gone" => (all[0].active, all[2].active) = (false, true),
            "-one" => all.truncate(1),
            "-long" => {
                all[1].name = "The Old Loudspeaker with the Wooden Case next to the Window in the Kitchen".into();
                t.artist = "The Orchestra of the Northern Coast, Marlow, The Quiet Hours".into();
            }
            "-many" => all.extend(["Bedroom", "Bathroom", "Garage", "Garden", "Car"].map(|n| one(n, if n == "Car" { Kind::Other } else { Kind::Speaker }, false))),
            "-empty" => all.clear(),
            "-coming" | "-failed" => {}
            _ => return None,
        }
        let list = match mode {
            "-coming" => List::Coming,
            "-failed" => List::Failed(Trouble::Offline),
            _ => List::Here(Rc::new(all)),
        };
        st.made_up_devices(list, to);
        if mode == "-gone" {
            st.made_up_gone();
        }
        return Some(());
    }
    let (liked, queue) = match mode {
        "spotify" | "spotify-alone" => (Some(false), None),
        "spotify-liked" | "spotify-liked-alone" => (Some(true), None),
        "spotify-unknown" => (None, None),
        "spotify-queue" => (Some(true), Some(List::Here(Rc::new(Queue { now: None, next })))),
        "spotify-queue-coming" => (Some(false), Some(List::Coming)),
        "spotify-queue-empty" => (Some(false), Some(List::Here(Rc::default()))),
        "spotify-queue-failed" => (Some(false), Some(List::Failed(Trouble::Offline))),
        _ => return None,
    };
    st.made_up_spotify(liked, queue);
    Some(())
}

/// So many messages of three programs, all made up, the newest first.
fn notices(st: &mut State, n: usize) {
    st.cfg.bar.show(Island::Notifications, true);
    let of = |id, app: &str, aumid: &str, title: &str, body: &str, ago| os::notify::Note {
        id,
        app: app.into(),
        aumid: aumid.into(),
        title: title.into(),
        body: body.into(),
        at: st.notes[0].at + 240 - ago,
        face: None,
        source: None,
        ..st.notes[0].clone()
    };
    let (chat, mail) = ("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "MSEdge");
    let all = [
        of(1, "Chat", chat, "Ola Nowak", "The photos are in the shared folder now", 10),
        of(2, "Chat", chat, "Garden group", "Who brings the ladder?", 130),
        of(3, "Mail", mail, "Olek Kowal", "Are we still on for tomorrow? I can bring the prints.", 900),
        of(4, "Calendar", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Design review", "In the small room", 4000),
    ];
    st.notes = all.into_iter().take(n).collect();
    arrive(st, &[]);
}
fn arrive(st: &mut State, new: &[u32]) {
    let now = Instant::now();
    st.notices.hush(false, now);
    st.file_notices(new, now);
    st.notices.tick(now + Duration::from_secs(1));
}

/// Somebody pays for more than one plan, all of them on the bar.
fn many(st: &mut State) {
    let utc = os::util::now();
    let win = |label: &str, used, left: i64, days: i64| Window { label: label.into(), used, resets_at: utc + left, length: if days == 0 { 18000 } else { days * 86400 }, worth: None };
    let month = |used| win("", used, 12 * 86400, 30);
    let plan = |name: &str, maker: &str, windows| Plan { id: name.into(), name: name.into(), maker: maker.into(), windows, seen: utc, ..Default::default() };
    st.accounts = vec![
        plan("Claude", "Claude", vec![win("", 58.0, 7200, 0), win("", 34.0, 4 * 86400, 7), win("Opus", 12.0, 4 * 86400, 7)]),
        plan("Claude work", "Claude", vec![win("", 22.0, 11400, 0), win("", 88.0, 2 * 86400, 7)]),
        plan("Claude team", "Claude", vec![Window { worth: Money::new(1000.0, "USD"), ..win(tr("Limit"), 25.0, 12 * 86400, 30) }]),
        Plan { spare: 1, seen: utc - 4000, ..plan("Codex", "Codex", vec![win("", 81.0, 9000, 0), win("", 61.0, 2 * 86400, 7)]) },
        plan("Copilot", "Copilot", vec![month(63.0)]),
        plan("Gemini", "Antigravity", vec![win("", 24.0, 9000, 0), win("", 78.0, 5 * 86400, 7)]),
        Plan { balance: Money::new(12.4, "USD"), ..plan("OpenRouter", "OpenRouter", vec![]) },
    ];
    st.cfg.ai.accounts = st.accounts.iter().map(|p| (p.id.clone(), Showing::Bar)).collect();
}
/// A sign in one colour on nothing, 32 by 32, with the middle at 0.
fn sign(ink: [u8; 3], inside: fn(f32, f32) -> bool) -> Option<Arc<Pixels>> {
    // Four by four points in each pixel.
    let points: Vec<bool> = (0..32 * 32 * 16).map(|i| inside((i % 128) as f32 / 4.0 - 15.875, (i / 128) as f32 / 4.0 - 15.875)).collect();
    let a = |i: usize| (0..16).filter(|n| points[(i / 32 * 4 + n / 4) * 128 + i % 32 * 4 + n % 4]).count() as u8 * 15;
    let bgra = (0..1024).flat_map(|i| [ink[2], ink[1], ink[0], 255].map(|c| (c as u32 * a(i) as u32 / 240) as u8)).collect();
    Some(Arc::new(Pixels { w: 32, h: 32, bgra }))
}
/// Somebody is in a call, in a program that does not exist.
fn call(st: &mut State, mode: &str) -> Option<()> {
    use smooth_platform::thumbs::{Button, Row};
    let (white, red) = ([255; 3], [242, 63, 67]);
    let mic: fn(f32, f32) -> bool = |x, y| {
        let cup = x.hypot(y - y.clamp(-7.0, -2.0));
        let arc = x.hypot(y);
        (3.0..5.2).contains(&cup) || (8.0..10.2).contains(&arc) && y > 0.0 || x.abs() < 1.1 && (10.0..14.0).contains(&y)
    };
    let slash: fn(f32, f32) -> bool = |x, y| (x + y).abs() < 1.8 && x.abs() < 11.5;
    let ears: fn(f32, f32) -> bool = |x, y| {
        let band = (10.0..12.2).contains(&x.hypot(y + 1.0)) && y < 0.0 || (10.0..12.2).contains(&x.abs()) && (-1.0..5.0).contains(&y);
        let (dx, dy) = (x.abs() - 9.2, y - 6.5);
        band || (dx.abs() < 3.0 && dy.abs() < 4.6) && !(dx.abs() < 1.0 && dy.abs() < 2.6)
    };
    let hang: fn(f32, f32) -> bool = |x, y| {
        let r = x.hypot(y - 9.0);
        (9.0..14.0).contains(&r) && y < 4.0 || (7.5..13.2).contains(&x.abs()) && (0.0..5.5).contains(&y)
    };
    let film: fn(f32, f32) -> bool = |x, y| (-12.0..4.0).contains(&x) && y.abs() < 7.0 && !((-9.8..1.8).contains(&x) && y.abs() < 4.8) || (5.5..12.0).contains(&x) && y.abs() < 1.5 + (x - 5.5) * 0.8;
    let make = |id: u32, tip: &str, image| Button { id, tip: tip.into(), image, enabled: true, ..Default::default() };
    // A program has one language, and this one the same as the picture.
    let say = |n: usize| {
        let all: [&'static str; 6] = match smooth_core::i18n::language_code() {
            "pt" => ["Mudo", "Ativar som", "Áudio", "Sair", "Câmera", "Sala do porto com um nome comprido"],
            "de" => ["Stummschalten", "Stummschaltung aufheben", "Ton aus", "Verlassen", "Kamera", "Hafenrunde mit einem langen Namen"],
            "ru" => ["Выключить микрофон", "Включить микрофон", "Звук", "Выйти", "Камера", "Портовая комната с длинным именем"],
            _ => ["Mute", "Unmute", "Deafen", "Leave", "Camera", "Harbour voices for everybody"],
        };
        all[n]
    };
    let muted = mode == "muted";
    let first = if muted {
        // Both in one picture, as the program draws it.
        let both: fn(f32, f32) -> bool = |x, y| {
            let cup = x.hypot(y - y.clamp(-7.0, -2.0));
            let mic = (3.0..5.2).contains(&cup) || (8.0..10.2).contains(&x.hypot(y)) && y > 0.0 || x.abs() < 1.1 && (10.0..14.0).contains(&y);
            mic && (x + y).abs() > 4.0 || (x + y).abs() < 1.6 && x.abs() < 11.5
        };
        make(1, say(1), sign(red, both))
    } else {
        make(1, say(0), sign(white, mic))
    };
    let mut few = vec![first, make(2, say(2), sign(white, ears)), make(3, say(3), sign(white, hang))];
    match mode {
        "" | "muted" | "two" | "long" => {}
        "many" => few.extend([make(4, say(4), sign(white, film)), make(5, "Record", None), Button { enabled: false, ..make(6, "Raise a hand", None) }, make(7, "", sign(white, slash))]),
        _ => return None,
    }
    // A bubble on a plate of one colour.
    let icon = |plate: [u8; 3], inside: fn(f32, f32) -> bool| {
        let (back, front) = (sign(plate, |x, y| (x.abs().max(9.0) - 9.0).hypot(y.abs().max(9.0) - 9.0) < 6.5)?, sign([255; 3], inside)?);
        let over = |i: usize| back.bgra[i] as u32 * (255 - front.bgra[i / 4 * 4 + 3] as u32) / 255 + front.bgra[i] as u32;
        Some(Bitmap::new(32, 32, (0..back.bgra.len()).map(|i| over(i).min(255) as u8).collect()))
    };
    let bubble: fn(f32, f32) -> bool = |x, y| (x / 9.5).hypot((y + 1.0) / 7.5) < 1.0 || (-7.0..-1.0).contains(&x) && y > 0.0 && y < 10.0 - (x + 7.0);
    let mut put = |window: isize, name: &str, icon, row: Vec<Button>| {
        let (id, exe) = (format!("call{window}"), format!(r"C:\Apps\{window}.exe"));
        st.wins.push(os::wins::Win { hwnd: window, title: name.into(), aumid: String::new(), exe: exe.clone(), pid: 1, minimized: false, monitor: 1 });
        st.owner.insert(window, id.clone());
        st.names.insert(id.clone(), name.into());
        st.icons.borrow_mut().insert(id, icon);
        let mut all = st.buttons.clone();
        all.insert(window, Row::new(window, 1, row));
        st.take_buttons(all, false);
        st.in_use.microphone.push(exe);
        st.mind_calls(Instant::now());
    };
    if mode == "two" {
        put(402, "Pier Meet", icon([40, 150, 110], film), vec![make(1, say(0), sign(white, mic)), make(2, say(4), sign(white, film))]);
    }
    put(401, if mode == "long" { say(5) } else { "Harbour" }, icon([88, 100, 235], bubble), few);
    st.cfg.bar.show(Island::Call, true);
    Some(())
}
/// Signs in one colour, as most programs have them, and one in several.
fn thumb_buttons(st: &mut State) {
    use smooth_platform::thumbs::{Button, Row};
    let (white, black, red) = ([255; 3], [0; 3], [225, 70, 70]);
    let ring: fn(f32, f32) -> bool = |x, y| (8.0..12.0).contains(&x.hypot(y));
    let play: fn(f32, f32) -> bool = |x, y| x > -8.0 && y.abs() * 1.6 < 11.0 - x;
    let pause: fn(f32, f32) -> bool = |x, y| (3.0..8.0).contains(&x.abs()) && y.abs() < 11.0;
    let cross: fn(f32, f32) -> bool = |x, y| (x.abs() - y.abs()).abs() < 2.6 && x.abs() < 11.0;
    let dot: fn(f32, f32) -> bool = |x, y| x.hypot(y) < 11.0;
    let make = |id: u32, tip: &str, image| Button { id, tip: tip.into(), image, enabled: true, ..Default::default() };
    let few = vec![make(1, "Quieter", sign(white, ring)), make(2, "Go on", sign(black, play)), Button { enabled: false, ..make(3, "Leave", sign(white, cross)) }];
    let many = vec![
        make(1, "Go on", sign(white, play)),
        make(2, "Wait", sign(black, pause)),
        Button { enabled: false, ..make(3, "Leave", sign(black, cross)) },
        make(4, "Record", sign(red, dot)),
        make(5, "Louder", None),
        Button { bare: true, ..make(6, "Around", sign(white, ring)) },
        Button { still: true, ..make(7, "On air", sign(red, ring)) },
    ];
    st.take_buttons([(61, few.clone()), (62, many), (21, few)].map(|(w, b)| (w, Row::new(w, 1, b))).into(), false);
}
/// Nothing is going on.
fn quiet(st: &mut State) {
    (st.track, st.code, st.agents) = (None, None, None);
    st.events.clear();
    st.own.clear();
}

/// Somebody has been copying for a while; the pictures are the ones Windows comes with.
fn copy(st: &mut State) {
    let utc = os::util::now();
    let mut put = |k, ago, p| {
        st.stash.push(k, utc - ago, p);
    };
    let mut at = 86400 * 3;
    for (i, name) in [
        "Screen\\img105",
        "Wallpaper\\ThemeB\\img25",
        "Wallpaper\\ThemeC\\img30",
        "Screen\\img104",
        "Wallpaper\\ThemeD\\img33",
        "Wallpaper\\ThemeA\\img21",
        "Wallpaper\\Windows\\img19",
        "Screen\\img101",
    ]
    .into_iter()
    .enumerate()
    {
        let path = format!("C:\\Windows\\Web\\{name}.jpg");
        if let Ok(Pixels { w, h, .. }) = os::image::load(&path, 4096) {
            let bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
            put(StashKind::Image(path), at, Some(Picture { w, h, bytes, shot: i % 2 == 1 }));
            at /= 3;
        }
    }
    put(StashKind::Text("#2f7cf6".into()), 400, None);
    put(
        StashKind::Text("The harbour office opens at eight. Bring the blue folder and both sets of keys, and ask for the tide table at the desk.\n\nThe boat leaves from the second pier.".into()),
        200,
        None,
    );
    put(StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), r"C:\Windows\win.ini".into()]), 120, None);
    put(StashKind::Text("https://www.rust-lang.org/learn".into()), 50, None);
    if let Some(i) = st.stash.items.iter().find(|i| i.shot()) {
        st.shot = Some(Shot { id: i.id, until: Instant::now() + Duration::from_secs(60), away: false });
    }
}

/// Wallpaper Engine as it may be found, with wallpapers that do not exist.
fn engine(st: &mut State, mode: &str) -> Option<What> {
    use smooth_platform::wallpaper_engine::{State as Is, Wallpaper};
    let e = &mut st.engine;
    e.choose(mode != "windows");
    e.state = Some(match mode {
        "closed" | "starting" => Is::Closed,
        "elevated" => Is::Elevated,
        "missing" => Is::Missing,
        "" | "odd" | "search" | "nothing" | "empty" | "windows" => Is::Running,
        _ => return None,
    });
    e.starting = mode == "starting";
    // Only what comes with Windows: the others may be somebody's own.
    st.wallpapers = ["Windows\\img19", "ThemeA\\img21", "ThemeB\\img25", "ThemeC\\img30", "ThemeD\\img33"].map(|n| format!("C:\\Windows\\Web\\Wallpaper\\{n}.jpg")).into();
    let plain = [
        "Harbour at Dusk",
        "Tide Lines",
        "Northern Lights",
        "Paper Boats",
        "Quiet Hours",
        "Rain on Glass",
        "Lighthouse",
        "Slow Orbit",
        "Pine Ridge",
        "Low Sun",
        "Glass Garden",
        "Drift",
        "Winter Pier",
        "Ember",
    ];
    let odd = [
        "Harbour at Dusk with Rain on the Water and a Very Slow Boat",
        "静かな港の夕暮れとやさしい雨の音",
        "Тихая гавань на закате",
        "Donaudampfschifffahrtsgesellschaftskapitän",
        "مرفأ هادئ عند الغروب",
        "조용한 항구의 저녁",
        "🌊🌙",
        "3041975122",
    ];
    let titles: &[&str] = match mode {
        "odd" => &odd,
        "empty" => &[],
        _ => &plain,
    };
    let mut all = vec![];
    for (i, title) in titles.iter().enumerate() {
        let dir = std::path::Path::new(r"C:\Wallpapers").join(i.to_string());
        let w = Wallpaper {
            project: dir.join("project.json"),
            title: title.to_string(),
            preview: (mode != "odd" || i % 3 != 1).then(|| dir.join("preview.gif")),
            active: i == 0,
            screens: vec![],
            recent: None,
        };
        // A sun over a sea, each in colours of its own.
        let turn = |k: f32| (110.0 + 90.0 * (i as f32 * 1.7 + k).sin()) as u8;
        let (sky, sea) = ([turn(0.0), turn(2.0), turn(4.0)], [turn(1.0) / 3, turn(3.0) / 3, turn(5.0) / 3]);
        let mut bgra = vec![];
        for y in 0..128i32 {
            for x in 0..128i32 {
                let sun = (x - 30 - (i as i32 * 23) % 70).pow(2) + (y - 60).pow(2) < 220 && y < 76;
                let p = if sun {
                    [210, 235, 255]
                } else if y < 76 {
                    sky.map(|v| (v as i32 + y - 40).clamp(0, 255) as u8)
                } else {
                    sea
                };
                bgra.extend([p[0], p[1], p[2], 255]);
            }
        }
        if let Some(p) = &w.preview {
            e.put(p, (mode != "odd" || i % 3 != 2).then_some(Pixels { w: 128, h: 128, bgra }));
        }
        all.push(w);
    }
    if matches!(e.state, Some(Is::Running)) {
        e.all = Some(all);
    }
    if let Some(q) = Some(mode).and_then(|m| [("search", "li"), ("nothing", "volcano")].into_iter().find(|x| x.0 == m)) {
        st.drafts.insert(Field::Wallpapers, TextBox::new(q.1));
        st.field = Some(Field::Wallpapers);
    }
    Some(What::Widget(Island::Wallpaper))
}

/// The parts of views, each in a file of its own and without the glass, for putting them together elsewhere.
/// `layers.json` says where everything goes. A view can have a value: `pill-volume:0.4`, `search:timer 10`.
fn layers(gfx: &Rc<Gfx>, demo: impl Fn() -> State, mut icons: std::collections::HashMap<String, Option<Rc<Bitmap>>>, dir: &std::path::Path, names: &[&String], scale: f32) -> Result<()> {
    let _ = std::fs::create_dir_all(dir);
    let sh = &gfx.shared;
    let four = |r: Rect| serde_json::json!([r.x, r.y, r.w, r.h]);
    let hex = |c: Color| serde_json::json!([c.r, c.g, c.b, c.a]);
    let mut all = serde_json::Map::new();
    for (n, full) in names.iter().enumerate() {
        let (name, value) = full.split_once(':').unwrap_or((full, ""));
        let mut st = demo();
        let Some(list) = pick(&mut st, name) else {
            eprintln!("unknown view: {name}");
            continue;
        };
        let number = value.parse::<f32>().ok();
        match (name, number) {
            ("pill-volume", Some(v)) => st.sound.volume = v,
            ("pill-timer", Some(v)) => st.timer = Some(Timer { total: 600, ends: Instant::now(), paused: None, focus: false }).map(|t| Timer { ends: t.ends + Duration::from_secs_f32(v), ..t }),
            ("switcher", Some(v)) => {
                st.selected = v as usize;
                st.switch.truncate(6);
            }
            ("search", _) if !value.is_empty() => {
                st.drafts.insert(Field::Search, TextBox::new(value));
                st.results = crate::search::results(&st, value);
                st.selected = 0;
            }
            _ => {}
        }
        let mut ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let whole = list.is_empty();
        let parts: Vec<(What, Rect)> = if whole {
            layout::islands(&st, sh, &mut ctx, None).into_iter().map(|(i, r)| (What::Island(i), r)).collect()
        } else {
            let s = views::size(&st, sh, ctx, &list[0]);
            vec![(list[0].clone(), rect(0.0, 0.0, s.0, s.1))]
        };
        for (what, r) in parts {
            let key = match &what {
                What::Island(i) if whole => format!("{full}/{}", format!("{i:?}").to_lowercase()),
                _ => full.to_string(),
            };
            let file = |k: &str| format!("{n}{}{k}.png", if whole { key.rsplit('/').next().unwrap_or("") } else { "" });
            let mut out = Out::default();
            // Twice: the first time finds out which pictures are needed.
            for _ in 0..2 {
                st.icons.borrow_mut().extend(icons.clone());
                let (w, h) = ((r.w * scale).ceil() as u32, (r.h * scale).ceil() as u32);
                let bgra = gfx.offscreen(w, h, scale, |p| {
                    p.inner(rect(0.0, 0.0, r.w, r.h), |p| {
                        let mut ui = Ui::new(p, &st, ctx);
                        views::draw(&mut ui, &what);
                        out = ui.done();
                    });
                    if let Some((a, h)) = out.body {
                        p.clip(a);
                        p.inner(rect(a.x, a.y - out.follow.unwrap_or(0.0), a.w, h), |p| views::body(&mut Ui::new(p, &st, ctx), &what));
                        p.unclip();
                    }
                    if let Some((a, h)) = out.day {
                        p.clip(a);
                        p.inner(rect(a.x, a.y, a.w, h), |p| views::day(&mut Ui::new(p, &st, ctx)));
                        p.unclip();
                    }
                })?;
                os::image::save_png(&dir.join(file("")), &Pixels { w, h, bgra })?;
                for k in st.wanted.borrow_mut().drain() {
                    icons.entry(k.clone()).or_insert_with(|| crate::icons::load(&k, None).map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                }
            }
            let mut sprites = vec![];
            for (i, s) in out.sprites.iter().enumerate() {
                let (w, h) = ((s.r.w * scale * 1.5).ceil() as u32, (s.r.h * scale * 1.5).ceil() as u32);
                let bgra = gfx.offscreen(w, h, scale * 1.5, |p| draw_sprite(p, &st.pal, &s.draw, p.area()))?;
                let name = file(&format!("-{i}"));
                os::image::save_png(&dir.join(&name), &Pixels { w, h, bgra })?;
                sprites.push(serde_json::json!({ "key": s.key, "at": four(s.r), "file": name }));
            }
            let view = serde_json::json!({
                "file": file(""), "at": four(r), "radius": views::radius(&st, &what, (r.w, r.h)), "sprites": sprites,
                "ring": out.ring.map(|(r, q)| serde_json::json!([r.x, r.y, r.w, r.h, q])),
                "wave": out.wave.map(|(r, c)| serde_json::json!({ "at": four(r), "colour": hex(c) })),
                "caret": out.caret.map(four),
                "windows": out.thumbs.iter().map(|(h, r)| serde_json::json!({ "id": h, "at": four(*r) })).collect::<Vec<_>>(),
                "spots": out.spots.iter().map(|s| serde_json::json!({ "name": s.label, "at": four(s.r) })).collect::<Vec<_>>(),
            });
            all.insert(key, view);
        }
        let p = &st.pal;
        all.insert("palette".into(), serde_json::json!({ "accent": hex(p.accent), "text": hex(p.text), "dim": hex(p.dim), "rim": hex(p.rim.0), "top": hex(p.tint.0), "bottom": hex(p.tint.1) }));
    }
    let _ = std::fs::write(dir.join("layers.json"), serde_json::Value::Object(all).to_string());
    Ok(())
}

fn new_version(newer: bool) -> Update {
    let own = Version::own();
    let item = |t: &str| Note::Item(t.into());
    let notes = vec![
        Note::Head("New".into()),
        item("Smooth updates itself: the pill tells when there is a new version, one click brings it."),
        item("Windows can be moved to another screen by dragging their preview."),
        Note::Head("Better".into()),
        item("Alt+Tab lays windows out wider than tall."),
        item("Notifications show the picture of whoever wrote."),
    ];
    let version = if newer { Version(own.0, own.1 + 1, 0) } else { own };
    let release = Release { version, notes, url: String::new(), size: 1, sum: String::new(), page: String::new() };
    Update { release: Some(release), stage: Stage::Rest, looked: Some(Date::new(2026, 5, 14).at(16 * 60)) }
}

fn agent(title: &str, phase: Phase) -> Agent {
    Agent { id: title.into(), title: title.into(), project: "Notes".into(), run: String::new(), phase, by: Maker::T3, within: vec![] }
}

fn glass(p: &mut Painter, st: &State, r: Rect, radius: f32) {
    for i in (1..=SHADE.0).rev().filter(|_| shade(st) > 0.0) {
        let g = i as f32 * SHADE.1;
        p.fill(rect(r.x - g, r.y - g + SHADE.2, r.w + 2.0 * g, r.h + 2.0 * g), radius + g, Color::BLACK.alpha(shade(st)));
    }
    p.fill_gradient(r, radius, &[(0.0, st.pal.tint.0), (1.0, st.pal.tint.1)], false);
    p.stroke(r, radius, if st.pal.edge.is_some() { 2.0 } else { 1.0 }, st.pal.rim.0);
}

/// One view the way the compositor would show it.
pub fn view(p: &mut Painter, st: &State, ctx: Ctx, w: &What, r: Rect, scroll: f32) -> Out {
    let mut out = Out::default();
    p.inner(r, |p| {
        let mut ui = Ui::new(p, st, ctx);
        views::draw(&mut ui, w);
        out = ui.done();
        if let Some((r, q)) = out.ring {
            p.stroke(r, q, 2.0, st.pal.accent);
        }
        // As on the screen, where a dot goes beneath those before it.
        for s in out.sprites.iter().rev() {
            draw_sprite(p, &st.pal, &s.draw, s.r);
            if let Some(b) = &s.badge {
                b.draw(p, b.place(s.r));
            }
        }
        if let Some((r, c)) = out.wave {
            for i in 0..5 {
                let h = r.h * [0.45, 0.8, 1.0, 0.6, 0.3][i];
                p.fill(rect(r.x + i as f32 * 5.6, r.cy() - h / 2.0, 3.4, h), 1.7, c);
            }
        }
        for (r, t, s) in out.marquee.iter().chain(&out.verse) {
            p.mirror(st.rtl);
            p.text(t, if st.rtl { r.mirror(p.size.0) } else { *r }, *s);
            p.mirror(false);
        }
        if let Some(r) = out.caret {
            p.fill(r, 0.8, st.pal.accent);
        }
        for (_, r) in out.thumbs.iter().filter(|t| !st.refused.contains(&t.0)) {
            p.fill_gradient(*r, views::PICTURE_ROUND, &[(0.0, rgb(0x2b3350)), (1.0, rgb(0x10131f))], false);
        }
        if let Some((r, h)) = out.body {
            p.clip(r);
            // What moves by itself is where it has got to.
            let down = out.follow.unwrap_or_else(|| scroll.min(h - r.h).max(0.0));
            p.inner(rect(r.x, r.y - down, r.w, h), |p| {
                let mut ui = Ui::new(p, st, ctx);
                views::body(&mut ui, w);
                if let Some(d) = st.pin_drag.as_ref().filter(|d| d.folder.is_some() == matches!(w, What::StartFolder(_))) {
                    for (i, tile) in d.tiles.iter().enumerate() {
                        if i != d.from {
                            if let Some(&r) = ui.out.pin_cells.get(d.position(i)) {
                                views::start::paint_tile(&ui, r, tile, d.preview(i));
                            }
                        }
                    }
                }
                let o = ui.done();
                if let Some((r, q)) = o.ring {
                    p.stroke(r, q, 2.0, st.pal.accent);
                }
                if let Some(c) = o.caret {
                    p.fill(c, 0.8, st.pal.accent);
                }
            });
            if *w == What::Music && st.cfg.bar.black(Island::Music) && !overlay::floats(st, w) {
                // The compositor fades what is there; on black that looks the same as this. At its beginning nothing fades.
                let (ink, soft) = (Color::BLACK, if out.follow.is_some() { views::music::SOFT } else { 26.0 });
                if out.follow.is_some() {
                    p.fill_gradient(rect(r.x, r.y, r.w, soft), 0.0, &[(0.0, ink), (1.0, ink.alpha(0.0))], false);
                }
                p.fill_gradient(rect(r.x, r.bottom() - soft, r.w, soft), 0.0, &[(0.0, ink.alpha(0.0)), (1.0, ink)], false);
            }
            p.unclip();
        }
        if let Some((r, h)) = out.day {
            p.clip(r);
            p.inner(rect(r.x, r.y, r.w, h), |p| views::day(&mut Ui::new(p, st, ctx)));
            p.unclip();
        }
    });
    out
}
/// Whether it is shown on the upper edge of the screen.
fn hangs(w: &What) -> bool {
    matches!(w, What::Line(_) | What::Brief(_) | What::Music | What::Island(Island::Music))
}
/// How the island of the music stands that shows this.
fn how(st: &State, w: &What) -> Stand {
    match w {
        What::Line(_) if st.cfg.bar.floats(Island::Music) => Stand::Afloat,
        What::Line(_) => Stand::Detail,
        What::Brief(_) => Stand::Summary,
        _ => Stand::Out,
    }
}
/// How the islands of a bar stand in the picture of that name.
fn resting(st: &State, name: &str) -> layout::Stands {
    let how = |i: Island| match st.cfg.bar.rest_of(i) {
        Some(Rest::Summary) if !name.ends_with("-over") => Stand::Summary,
        Some(Rest::Detail) if st.cfg.bar.floats(i) && !name.ends_with("-over") => Stand::Afloat,
        Some(Rest::Summary | Rest::Detail) => Stand::Detail,
        _ => Stand::Out,
    };
    let order: Vec<_> = st.cfg.bar.islands().chain(st.cfg.bar.music_apart().then_some(Island::Music)).collect();
    let rest: std::collections::BTreeMap<_, _> = order.iter().map(|i| (*i, how(*i))).collect();
    let mut now = rest.clone();
    if name.ends_with("-out") {
        // Those that share a curve come out together.
        let first = order.iter().position(|i| st.cfg.bar.hides(*i)).unwrap_or(0);
        let run = order[first..].iter().take_while(|i| rest[i].small()).count().max(1);
        now.extend(order[first..first + run].iter().map(|i| (*i, Stand::Out)));
    }
    layout::Stands { now, rest }
}
/// How many steps the shadow has here, how far apart they are and how much further down it lies.
const SHADE: (i32, f32, f32) = (14, 1.6, 5.0);
fn shade(st: &State) -> f32 {
    match st.pal.edge {
        Some(_) => 0.0,
        None => st.cfg.look.shadows / 100.0 * if st.pal.dark { 0.018 } else { 0.007 },
    }
}
/// Glass that can be small, or something solid that hangs on an edge of the picture.
#[allow(clippy::too_many_arguments)]
fn seam(p: &mut Painter, (pw, ph): (u32, u32), st: &State, r: Rect, radius: f32, edge: Edge, hangs: bool, shared: Sides, k: f32, solid: Option<Solid>) {
    let r = crate::surface::px(r, k);
    let deep = edge.turn((r.w, r.h)).1;
    let radius = (radius * k).min(deep / 2.0);
    let outline = Outline::new(r, radius, k, layout::way(edge), hangs, shared);
    let small = deep <= 7.0 * k;
    let (fill, low, high) = solid.unwrap_or(Solid::Mark).colors(&st.pal);
    let hem = views::wings::hem(st).filter(|_| solid == Some(Solid::Black) && !edge.upright());
    let ink = if small { hem.map_or(low, |h| h.mark) } else { high };
    // Whatever is solid has the same line in all sizes.
    let bare = small || solid.is_some();
    let thick = if bare { k } else { 1.0 };
    let over = |top: Color, a: f32, below: [f32; 4]| {
        let a = top.a * a;
        [top.r, top.g, top.b, 1.0].iter().zip(below).map(|(t, b)| t * a + b * (1.0 - a)).collect::<Vec<_>>().try_into().unwrap_or(below)
    };
    let shadow = |x: f32, y: f32| {
        let (dx, dy) = ((x - r.cx()).abs() - r.w / 2.0 + radius, (y - SHADE.2 * k - r.cy()).abs() - r.h / 2.0 + radius);
        let d = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
        let steps = (1..=SHADE.0).filter(|i| !bare && d < *i as f32 * SHADE.1 * k).count();
        [0.0, 0.0, 0.0, 1.0 - (1.0 - shade(st)).powi(steps as i32)]
    };
    const N: u32 = 4;
    let part = |i: u32| (i as f32 + 0.5) / N as f32;
    let mut out = vec![0; (pw * ph * 4) as usize];
    let reach = SHADE.0 as f32 * SHADE.1 * k + 40.0 * k;
    let (from, to) = ((r.x - reach).max(0.0) as u32, ((r.right() + reach) as u32).min(pw));
    for (x, y) in (0..ph).flat_map(|y| (from..to).map(move |x| (x, y))) {
        let mut sum = [0.0f32; 4];
        for i in 0..N * N {
            let (x, y) = (x as f32 + part(i % N), y as f32 + part(i / N));
            let mut c = shadow(x, y);
            if outline.inside(x, y) {
                // As much shade as shines through the others here. The compositor shows none of it.
                c = [0.0, 0.0, 0.0, if bare { 0.0 } else { 1.0 - (1.0 - shade(st)).powi(SHADE.0) }];
                let t = ((y - r.y) / r.h).clamp(0.0, 1.0);
                if solid.is_none() {
                    c = over(st.pal.tint.0.mix(st.pal.tint.1, t), 1.0, c);
                }
                if bare {
                    c = over(fill, 1.0, c);
                }
                if outline.line(x, y, thick) {
                    c = over(if bare { ink } else { st.pal.rim.0 }, 1.0, c);
                }
            }
            (0..4).for_each(|n| sum[n] += c[n]);
        }
        let at = ((y * pw + x) * 4) as usize;
        for (n, v) in [sum[2], sum[1], sum[0], sum[3]].into_iter().enumerate() {
            out[at + n] = (v / (N * N) as f32 * 255.0).round() as u8;
        }
    }
    p.image(&Bitmap::new(pw, ph, out), p.area(), 0.0, 1.0);
}
/// The glass of an island, or what is there instead. `mark`: where its mark is, if there is only that.
#[allow(clippy::too_many_arguments)]
fn island(p: &mut Painter, size: (u32, u32), st: &State, r: Rect, radius: f32, joint: Joint, shared: Sides, mark: Option<Rect>, scale: f32) {
    match (joint, mark) {
        (Joint::Plain, _) => glass(p, st, r, radius),
        (Joint::Joined(e, solid), _) => {
            seam(p, size, st, r, radius, e, true, shared, scale, Some(solid));
            if let Some(hem) = views::wings::hem(st).filter(|_| solid == Solid::Black) {
                for d in smooth_compose::hem::drawn(&hem, r, radius, 1.0, layout::way(e), solid.colors(&st.pal).2) {
                    let at = rect(0.0, 0.0, p.size.0, p.size.1);
                    if d.filled {
                        p.contours(&[d.points], at, d.color);
                    } else {
                        p.trace(&[d.points], false, at, 1.0, d.color);
                    }
                }
            }
        }
        (Joint::Small(e), Some(r)) => seam(p, size, st, r, r.w.min(r.h) / 2.0, e, true, shared, scale, Some(Solid::Mark)),
        (Joint::Small(e), None) => seam(p, size, st, r, radius, e, false, shared, scale, None),
    }
}
/// Where that would be opened from: its island, or one of the apps.
fn source(st: &State, sh: &Shared, mut ctx: Ctx, w: &What) -> Rect {
    let owner = overlay::panel_owner(w).filter(|_| *w != What::Start).unwrap_or(Island::Apps);
    let r = if st.cfg.bar.is_apart(owner) { layout::whole(st, sh, ctx, owner) } else { layout::islands(st, sh, &mut ctx, None).into_iter().find(|i| i.0 == owner).map_or(Rect::default(), |i| i.1) };
    if owner != Island::Apps {
        return r;
    }
    let (edge, screen) = (st.cfg.bar.edge_of(owner), (ctx.w, ctx.h));
    let s = edge.seat(screen, r);
    let n = if *w == What::Start { 0.0 } else { 2.0 };
    edge.place(screen, Seat { at: s.at + 5.0 + n * views::bar::SLOT, len: views::bar::SLOT, ..s })
}
#[allow(clippy::too_many_arguments)]
fn paint(
    gfx: &Rc<Gfx>,
    st: &State,
    list: &[What],
    open: Option<&What>,
    stands: &layout::Stands,
    lines: (Option<f32>, Option<f32>),
    screen: (f32, f32),
    scale: f32,
    scroll: f32,
) -> Result<(u32, u32, Vec<u8>)> {
    let sh = &gfx.shared;
    let mut ctx = Ctx { apps: 10, monitor: 1, w: screen.0, h: screen.1 };
    let edge = st.cfg.bar.edge;
    // The island for a notification comes out for it, also where that lies beside it.
    let mut out = stands.clone();
    if open == Some(&What::Arrival) {
        out.now.insert(Island::Notifications, Stand::Out);
    }
    let stands = &out;
    let (mut row, mut beside, mut apart) = (layout::Row::default(), None, Default::default());
    // An island that stands by itself is drawn as the panel that has grown out of it.
    let arrives = open == Some(&What::Arrival) && overlay::arriving(st, sh, ctx, stands) == overlay::Arrives::Grown;
    let grown = open.and_then(|w| Some((overlay::grows_from(st, w).filter(|i| if *w == What::Arrival { arrives } else { st.cfg.bar.places.contains_key(i) })?, w)));
    let (w, h) = match list.first() {
        None => {
            let panel = open.filter(|_| grown.is_none()).map(|w| Panel { what: w.clone(), monitor: ctx.monitor, from: source(st, sh, ctx, w), owner: None });
            let in_row = grown.filter(|g| !st.cfg.bar.places.contains_key(&g.0)).map(|(i, w)| (i, views::size(st, sh, ctx, w)));
            row = overlay::arrange(st, sh, &mut ctx, panel.as_ref(), in_row, stands);
            beside = panel.map(|p| (overlay::place_of(st, sh, ctx, &p), p.what));

            if !st.cfg.bar.places.is_empty() {
                apart = layout::all_apart(st, sh, ctx, grown.map(|(i, w)| (i, views::size(st, sh, ctx, w))), stands);
                // What is open lies above the others.
                apart.0.sort_by_key(|p| grown.is_some_and(|g| g.0 == p.0));
            }
            let far = row.places.iter().chain(&apart.0).map(|a| a.1).chain(beside.iter().map(|b| b.0)).map(|r| edge.seat(screen, r).far()).fold(90.0, f32::max);
            let (along, across) = edge.turn(screen);
            edge.turn((along, (far + 40.0).min(across)))
        }
        Some(x) if hangs(x) && !overlay::floats(st, x) => {
            let s = views::size(st, sh, ctx, x);
            (s.0 + 80.0, layout::apart(st, ctx, Island::Music, how(st, x), s).bottom() + 40.0)
        }
        Some(x) => {
            let s = views::size(st, sh, ctx, x);
            (s.0 + 80.0, s.1 + 80.0)
        }
    };
    let (pw, ph) = ((w * scale) as u32, (h * scale) as u32);
    let px = gfx.offscreen(pw, ph, scale, |p| {
        match st.desktops.get(&ctx.monitor) {
            Some(b) => p.image(b, p.area(), 0.0, 1.0),
            None => p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x3a4a7a)), (1.0, rgb(0xb0688c))], true),
        }
        match list.first() {
            None => {
                let strip = st.cfg.bar.strip(layout::strip(st));
                let whole = st.cfg.bar.backing == Backing::Always && strip > 0.0;
                if whole {
                    let r = edge.place((w, h), Seat { at: -4.0, len: edge.turn((w, h)).0 + 8.0, off: -4.0, deep: strip + 4.0 });
                    p.fill_gradient(r, 0.0, &[(0.0, st.pal.tint.0), (1.0, st.pal.tint.1)], false);
                    p.stroke(r, 0.0, 1.0, st.pal.rim.0);
                }
                // The picture only shows the part of the screen at that edge.
                let cut = match edge {
                    Edge::Bottom => (0.0, h - ctx.h),
                    Edge::Right => (w - ctx.w, 0.0),
                    Edge::Top | Edge::Left => (0.0, 0.0),
                };
                let there = |r: Rect| r.offset(cut.0, cut.1);
                let lines = [lines.0.map(|x| rect(x - 0.5, 0.0, 1.0, ctx.h)), lines.1.map(|y| rect(0.0, y - 0.5, ctx.w, 1.0))];
                lines.into_iter().flatten().for_each(|r| p.fill(there(r), 0.0, st.pal.accent));
                let sunk = edge.inward(if whole { -layout::sink(&st.cfg.bar) } else { 0.0 });
                for ((i, r), shared) in row.places.iter().zip(layout::shared(&row.places)) {
                    let (mut r, what) = (there(*r), grown.filter(|g| g.0 == *i).map_or_else(|| stands.what(st, *i), |g| g.1.clone()));
                    let flat = matches!(what, What::Island(_) | What::Brief(_)) && edge.turn((r.w, r.h)).1 <= strip;
                    if whole && (flat || edge.upright()) {
                        r = r.offset(sunk.0, sunk.1);
                    }
                    if whole && flat {
                        view(p, st, ctx, &what, r, 0.0);
                        continue;
                    }
                    let mark = row.marks.iter().find(|m| m.0 == *i).map(|m| there(m.1));
                    island(p, (pw, ph), st, r, views::radius(st, &what, (r.w, r.h)), layout::joint(st, *i), shared, mark, scale);
                    view(p, st, ctx, &what, r, 0.0);
                }
                for (i, r) in &apart.0 {
                    let (r, what) = (there(*r), grown.filter(|g| g.0 == *i).map_or_else(|| stands.what(st, *i), |g| g.1.clone()));
                    let mark = apart.1.iter().find(|m| m.0 == *i).map(|m| there(m.1));
                    island(p, (pw, ph), st, r, views::radius(st, &what, (r.w, r.h)), layout::joint(st, *i), [false; 2], mark, scale);
                    view(p, st, ctx, &what, r, if grown.is_some_and(|g| g.0 == *i) { scroll } else { 0.0 });
                }
                if let Some((r, what)) = &beside {
                    let r = there(*r);
                    glass(p, st, r, views::radius(st, what, (r.w, r.h)));
                    view(p, st, ctx, what, r, scroll);
                }
            }
            Some(x) if hangs(x) && !overlay::floats(st, x) => {
                let s = views::size(st, sh, ctx, x);
                let how = how(st, x);
                let (r, mark) = (layout::apart(st, ctx, Island::Music, how, s), layout::its_mark(st, ctx, Island::Music).filter(|_| how == Stand::Detail));
                let there = |q: Rect| q.offset(40.0 - r.x, 0.0);
                let (r, mark) = (there(r), mark.map(there));
                island(p, (pw, ph), st, r, views::radius(st, x, (r.w, r.h)), layout::joint(st, Island::Music), [false; 2], mark, scale);
                view(p, st, ctx, x, r, scroll);
            }
            Some(x) => {
                let r = rect(40.0, 40.0, w - 80.0, h - 80.0);
                glass(p, st, r, views::radius(st, x, (r.w, r.h)));
                view(p, st, ctx, x, r, scroll);
                if let Some(f) = st.start_folder().filter(|_| *x == What::Start) {
                    let sheet = What::StartFolder(f.id);
                    let (w, h) = views::start::folder_size(st, ctx);
                    let folder = r.center(w, h);
                    let radius = views::radius(st, &sheet, (w, h));
                    p.fill(folder, radius, st.pal.tint.0.alpha(1.0));
                    glass(p, st, folder, radius);
                    view(p, st, ctx, &sheet, folder, scroll);
                }
            }
        }
    })?;
    Ok((pw, ph, px))
}

/// A made-up day, so that every view has something to show.
fn demo(dark: bool, wall: Option<&str>, accent: Option<Color>) -> State {
    let mut cfg = Config::default();
    cfg.general.name = "Ada".into();
    cfg.bar.order = vec![Island::Wallpaper, Island::Github, Island::Cpu, Island::Memory, Island::Status, Island::Pill, Island::Apps, Island::Ai, Island::Disk];
    cfg.bar.right = vec![Island::ShowDesktop];
    cfg.weather.town = Some(Town { name: "Kraków".into(), region: "Małopolskie, Polska".into(), lat: 50.0, lon: 20.0 });
    cfg.feeds.github = "ada".into();
    cfg.bar.hidden_apps = vec!["Hidden".into()];
    cfg.bar.always_show = vec!["Notes".into()];
    let mut st = State::new(cfg, os::util::SystemLook { dark, transparency: true, animations: true, h24: true, language: "en", accent: None });
    st.rtl = smooth_core::i18n::rtl();
    let day = Date::new(2026, 5, 14);
    (st.now, st.day) = (day.at(16 * 60 + 29), day);
    st.user = "Ada Nowak".into();
    let picture = match wall {
        Some(f) => os::image::load(f, if accent.is_some() { 4096 } else { 480 }).ok(),
        None => None,
    };
    if let (None, Some(a)) = (&picture, accent) {
        st.accent = a;
        st.cfg.bar.put(Island::Wallpaper, None);
    }
    if let Some(mut p) = picture {
        match accent {
            Some(a) => {
                st.accent = a;
                st.cfg.bar.put(Island::Wallpaper, None);
            }
            None => {
                st.accent = smooth_core::color::accent(&p.rgba()).unwrap_or(st.accent);
                p.blur(9);
            }
        }
        st.desktops.insert(1, Bitmap::new(p.w, p.h, p.bgra));
    }
    st.colour(dark, st.accent);
    let app = |id: &str, name: &str, t: &str| os::apps::App { id: id.into(), name: name.into(), target: t.into(), ..Default::default() };
    st.apps = vec![
        app("Microsoft.Windows.Explorer", "Explorer", ""),
        app("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Notepad", ""),
        app("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "Calculator", ""),
        app("Microsoft.Paint_8wekyb3d8bbwe!App", "Paint", ""),
        app("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "Terminal", ""),
        app("MSEdge", "Microsoft Edge", ""),
        app("Notes", "Notes", ""),
        app("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel", "Settings", ""),
    ];
    let notes = &mut st.apps[6];
    (notes.target, notes.remove) = (r"C:\Program Files\Notes\notes.exe".into(), Remove::Entry(Entry { name: "Notes".into(), ..Default::default() }));
    let ids: Vec<String> = st.apps.iter().map(|a| a.id.clone()).collect();
    st.taskbar_pins = ids[..5].to_vec();
    let jump = |label: &str| smooth_core::jumps::Jump { label: label.into(), ..Default::default() };
    st.jumps = vec![smooth_core::jumps::Group { title: "Recent Folders".into(), jumps: ["Letters", "Recipes", "garden-planner [SSH: greenhouse]"].map(jump).to_vec() }];
    st.tasks = ids
        .iter()
        .enumerate()
        .map(|(i, id)| Task { id: id.clone(), windows: if i % 2 == 0 { (0..1 + i as isize / 3).map(|k| (i * 10) as isize + k + 1).collect() } else { vec![] }, pinned: i < 5 })
        .collect();
    for t in &st.tasks {
        for w in &t.windows {
            st.owner.insert(*w, t.id.clone());
            let title = match w {
                1 => "Pictures",
                21 => "Calculator",
                41 => "cargo build",
                42 => "~/projects",
                61 => "Packing list",
                62 => "Recipes",
                _ => "Ideas for the garden",
            };
            st.wins.push(os::wins::Win { hwnd: *w, title: title.into(), aumid: t.id.clone(), exe: String::new(), pid: 1, minimized: w % 4 == 3, monitor: 1 });
        }
    }
    st.left_out = vec![("MSEdge".into(), Aside::ClickThrough), ("Notes".into(), Aside::Asked)];
    st.active = 21;
    st.opened = st.wins.iter().map(|w| w.hwnd).collect();
    st.attention.insert(61);
    // A red dot, the plainest badge there is.
    let round: Vec<u8> = (0..1024i32).flat_map(|i| if (i % 32 * 2 - 31).pow(2) + (i / 32 * 2 - 31).pow(2) < 900 { [60, 60, 230, 255] } else { [0; 4] }).collect();
    st.badges.insert(61, Bitmap::new(32, 32, round));
    st.numbers.insert(st.apps[1].id.to_lowercase(), "3".into());
    st.switch = st.wins.iter().map(|w| w.hwnd).collect();
    st.selected = 1;
    let mut cover = vec![];
    for y in 0..96u32 {
        for x in 0..96u32 {
            let d = ((x as f32 - 60.0).hypot(y as f32 - 38.0) / 26.0).min(1.0);
            cover.extend_from_slice(&[(150.0 - 70.0 * d) as u8, (120.0 + 60.0 * (1.0 - d)) as u8, (240.0 - 60.0 * d - y as f32 * 0.6) as u8, 255]);
        }
    }
    let cover = Arc::new(Pixels { w: 96, h: 96, bgra: cover });
    let tint = smooth_core::color::accent(&cover.rgba());
    st.cover = Some((cover.clone(), Bitmap::new(96, 96, cover.bgra.clone()), tint));
    st.track = Some(os::media::Track {
        app: "MSEdge".into(),
        title: "Northern Lights".into(),
        artist: "The Quiet Hours".into(),
        cover: Some(cover),
        playing: true,
        position: 83.0,
        duration: 214.0,
        at: Instant::now(),
        can_next: true,
        can_prev: true,
        can_seek: true,
        shuffle: Some(false),
        repeat: Some(os::media::Repeat::Off),
        can_shuffle: true,
        can_repeat: true,
        source: Some(1),
        sources: 3,
    });
    let dev = |id: &str, name: &str, h| os::audio::Device { id: id.into(), name: name.into(), headphones: h };
    let ses = |exe: &str, volume, muted| os::audio::Session { exe: exe.into(), volume, muted, playing: true };
    st.sound = os::audio::Sound {
        volume: 0.62,
        muted: false,
        quiet: Some(false),
        device: "a".into(),
        devices: vec![dev("a", "Headphones", true), dev("b", "Desk speakers", false)],
        sessions: vec![ses(r"C:\Windows\explorer.exe", 0.8, false), ses(r"C:\Windows\notepad.exe", 0.4, true), ses("", 0.5, false)],
        stepped: None,
    };
    let wifi = |s: &str, signal, secure, known, connected| os::net::Wifi { ssid: s.into(), signal, secure, known, connected, profile: String::new() };
    let bt = |n: u128, name: &str, kind, connected, battery| os::net::Bluetooth { name: name.into(), connected, battery, kind, container: n, audio: n < 4 };
    let vpn = |name: &str, connected| os::vpn::Vpn { name: name.into(), connected };
    st.net = os::net::Net {
        online: true,
        name: "Lighthouse".into(),
        wireless: true,
        bars: 3,
        wifi: Some(true),
        scanning: false,
        bluetooth: Some(true),
        airplane: Some(false),
        flight: false,
        hotspot: Some(false),
        vpns: vec![vpn("Office", true), vpn("Home", false), vpn("University", false)],
        networks: vec![wifi("Lighthouse", 90, true, true, true), wifi("Harbour Guest", 70, false, false, false), wifi("Library", 40, true, false, false)],
        blocked: false,
        joining: None,
        failed: Some("Harbour Guest".into()),
        devices: vec![
            bt(1, "Headphones", DeviceKind::Headphones, true, Some(80)),
            bt(4, "Mouse", DeviceKind::Mouse, true, Some(15)),
            bt(2, "Kitchen speaker", DeviceKind::Speaker, false, None),
            bt(3, "Car", DeviceKind::Speaker, false, None),
            bt(5, "Keyboard", DeviceKind::Keyboard, false, None),
        ],
        ..Default::default()
    };
    let layout = |id, language: &str, region: &str, name: &str| smooth_core::keyboard::Layout { id, language: language.into(), region: region.into(), name: name.into(), ..Default::default() };
    st.keyboard.layouts = vec![layout(1, "en", "US", "English"), layout(2, "pl", "PL", "Polish")];
    smooth_core::keyboard::label(&mut st.keyboard.layouts);
    st.keyboard.id = 1;
    st.desks.all = ["", "Work", ""].iter().enumerate().map(|(n, name)| os::desks::Desk { id: n.to_string(), name: name.to_string() }).collect();
    st.desks.shown = 1;
    st.wifi_ask = Some("Library".into());
    st.battery = Some(os::power::Battery { percent: 78, charging: false, plugged: false, saver: false, minutes: Some(312) });
    use smooth_core::battery::Peripheral;
    st.peripheral_batteries = Some(vec![
        Peripheral { name: "Headphones".into(), kind: DeviceKind::Headphones, detail: "L 40%, R 80%".into(), live: true, ..Default::default() },
        Peripheral { name: "Wireless mouse".into(), kind: DeviceKind::Mouse, percent: Some(12), live: true, ..Default::default() },
        Peripheral { name: "Keyboard".into(), kind: DeviceKind::Keyboard, percent: Some(42), ..Default::default() },
        Peripheral { name: "Controller".into(), kind: DeviceKind::Gamepad, percent: Some(86), live: true, charging: true, ..Default::default() },
    ]);
    st.screens = vec![os::power::Screen { monitor: 1, level: 0.7 }];
    st.displays = [(1, "DELL U2723QE"), (2, "LG ULTRAGEAR (1)"), (3, "LG ULTRAGEAR (2)")].map(|(monitor, name)| Display { monitor, key: name.into(), name: name.into() }).to_vec();
    st.bars = vec![1, 2, 3];
    st.mode = Some(os::power::Mode::Balanced);
    st.can_hibernate = true;
    st.night = Some(true);
    st.plans = vec![os::power::Plan { id: 1, name: "Balanced".into(), active: true }, os::power::Plan { id: 2, name: "High performance".into(), active: false }];
    const GB: u64 = 1 << 30;
    let disk = |letter, label: &str, free, total, busy| os::stats::Disk { letter, label: label.into(), free: free * GB, total: total * GB, busy };
    let gpu = |id, name: &str, load, used, total, celsius| os::stats::Gpu { id, name: name.into(), load, used, total, celsius };
    st.stats = os::stats::Stats {
        cpu: 0.41,
        uptime: 3 * 86400 + 4 * 3600,
        mem_used: 27 * GB,
        mem_total: 32 * GB,
        disks: vec![disk('C', "", 296, 953, 0.23), disk('D', "Games", 120, 1862, 0.04)],
        down: 1.4e6,
        up: 9.2e4,
        adapter: String::new(),
        gpus: vec![gpu(1, "Example Graphics 9000 XT", 0.34, 6 * GB + GB / 5, 24 * GB, Some(52.0)), gpu(2, "Example UHD Graphics", 0.03, GB / 2, 16 * GB, None)],
    };
    st.adapters = [("1", "Ethernet"), ("2", "VPN"), ("3", "Wi-Fi")].map(|(id, name)| os::stats::Adapter { id: id.into(), name: name.into() }).into();
    for i in 0..60 {
        st.gpu.next([(1, 0.22 + 0.12 * (i as f32 * 0.21).sin()), (2, 0.03)].into_iter(), 60);
    }
    st.cpu = (0..60).map(|i| 0.25 + 0.2 * (i as f32 * 0.35).sin().abs() + if i % 13 == 0 { 0.25 } else { 0.0 }).collect();
    st.traffic = (0..60).map(|i| (6e5 + 5e5 * (i as f32 * 0.3).sin(), 1e5 + 8e4 * (i as f32 * 0.5).cos())).collect();
    st.top = [("explorer", 0.12, 900), ("notepad", 0.06, 420), ("regedit", 0.02, 300), ("write", 0.01, 210), ("hh", 0.01, 120), ("splwow64", 0.0, 80)]
        .iter()
        .map(|p| os::stats::Process { exe: format!(r"C:\Windows\{}.exe", p.0), cpu: p.1, memory: p.2 << 20, gpu: p.1 * 2.0, window: true, ..Default::default() })
        .collect();
    let utc = os::util::now();
    let note = |id, app: &str, aumid: &str, title: &str, body: &str, ago| os::notify::Note {
        id,
        app: app.into(),
        aumid: aumid.into(),
        title: title.into(),
        body: body.into(),
        at: utc - ago,
        face: None,
        click: None,
        source: None,
        asks: false,
        tray: None,
        tag: None,
    };
    st.notes = vec![
        note(1, "Mail", "MSEdge", "Olek Kowal", "Are we still on for tomorrow? I can bring the prints.", 240),
        note(2, "Calendar", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Design review", "Starts in 15 minutes in the small room", 3000),
    ];
    st.notes[0].source = Some("example.com".into());
    st.code = Some(Code { digits: "482913".into(), from: "Messages".into(), copied: false, until: Instant::now() + Duration::from_secs(60) });
    for (t, k) in [
        (500, StashKind::Text("https://www.rust-lang.org/learn".into())),
        (90, StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), "b".into()])),
        (40, StashKind::Text("Meet at the north entrance, 13:00".into())),
        (5, StashKind::Code { code: "482913".into(), from: "Messages".into() }),
    ] {
        st.stash.push(k, utc - t, None);
    }
    st.stash.items[1].pinned = true;
    st.todos = [("Send the invoice", false), ("Water the plants", false), ("Book train tickets", true)].iter().map(|t| Todo { text: t.0.into(), done: t.1, day }).collect();
    let ev = |t: &str, place: &str, d: i64, m: i64, len: i64| Event { title: t.into(), place: place.into(), start: day.add(d).at(m), end: day.add(d).at(m + len), all_day: false, link: None };
    st.events = vec![ev("Design review", "Small room", 0, 990, 45), ev("Dinner with Ola", "", 0, 1140, 90), ev("Dentist", "", 2, 600, 30), ev("Release day", "", 4, 540, 60)];
    st.own = vec![OwnEvent { title: "Call the bank".into(), start: day.at(17 * 60 + 30) }];
    st.weather = Some(Weather {
        temp: 17.0,
        feels: 15.4,
        wind: 14.0,
        humidity: 62.0,
        sky: Sky::Partly,
        day: true,
        at: (day, minutes(st.now)),
        air: Some([44.0, 63.0]),
        hours: (0..7 * 24)
            .map(|i| {
                let hour = (i % 24) as u8;
                let warm = 12.0 + i as f32 / 24.0 - 5.0 * ((hour as f32 - 3.0) / 24.0 * std::f32::consts::TAU).cos();
                Hour { date: day.add(i / 24), hour, temp: warm, sky: if i % 5 == 3 { Sky::Rain } else { Sky::Partly }, rain: i as f32 * 7.0 % 60.0, light: (5..21).contains(&hour) }
            })
            .collect(),
        days: (0..7)
            .map(|i| {
                let sky = [Sky::Partly, Sky::Rain, Sky::Clear][i as usize % 3];
                Day { date: day.add(i), low: 6.0 + i as f32, high: 15.0 + (i % 3) as f32 * 2.0, sky, rain: [20.0, 85.0, 0.0][i as usize % 3], uv: Some(5.6), sun: Some((312, 1228)) }
            })
            .collect(),
    });
    let win = |label: &str, used, left, length| Window { label: label.into(), used, resets_at: utc + left, length, worth: None };
    let plan = |id: &str, name: &str, maker: &str, windows, ago| Plan { id: id.into(), name: name.into(), maker: maker.into(), windows, seen: utc - ago, ..Default::default() };
    st.accounts = vec![
        plan("claude", "Claude", "Claude", vec![win("", 58.0, 7200, 18000), win("", 34.0, 4 * 86400, 7 * 86400)], 0),
        plan("codex", "Codex", "Codex", vec![win("", 81.0, 9000, 18000), win("", 61.0, 2 * 86400, 7 * 86400)], 4000),
    ];
    st.found = crate::jobs::Found { t3: Some(2), claude: true, copilot: true, opencode: true, ..Default::default() };
    st.github = (0..200).map(|i| (day.add(i - 199), [0, 2, 1, 3, 4, 0, 1][(i * i) as usize % 7], (i * i) as u32 % 7 * 2)).map(|(d, l, n)| (d, l, if l == 0 { 0 } else { n.max(1) })).collect();
    for d in 0..7 {
        for (i, a) in ids.iter().enumerate().take(5) {
            st.screen.add(day.add(-d), a, 900 * (5 - i as i64) + d * 700);
        }
    }
    st.habits.learn("ed", "notepad.exe", 1);
    st.recent = vec![("notepad.exe".into(), r"C:\Windows\notepad.exe".into()), ("win.ini".into(), r"C:\Windows\win.ini".into())];
    st.wallpapers = os::wallpaper::choices(12);
    st.towns = vec![];
    st
}
