//! Right-click menus.
use crate::search;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::config::{Config, Island};
use smooth_core::i18n::tr;
use smooth_core::rect;
use smooth_core::removal::{self, Remove};
use smooth_core::stand::{has_summary, Rest};
use smooth_core::stash::StashKind;

struct Item {
    glyph: char,
    label: String,
    act: Act,
    bad: bool,
}
/// Windows Terminal, where it is installed.
const TERMINAL: &str = "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App";
const ROW: f32 = 34.0;
const GAP: f32 = 9.0;
/// Marks a line that only says something.
const QUESTION: char = ' ';
/// Leaves the place of the icon empty.
const NONE: char = '\0';

/// Names what the uninstaller belongs to, which may be more than the app that was clicked.
pub fn question(st: &State, id: &str) -> String {
    let name = match st.app(id).map(|a| &a.remove) {
        Some(Remove::Entry(e)) => removal::title(&st.app_name(id), e),
        _ => st.app_name(id),
    };
    tr("Uninstall {}?").replace("{}", &name)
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
fn items(st: &State, monitor: isize, m: &Menu) -> Vec<Option<Item>> {
    let i = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: false });
    let bad = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: true });
    match m {
        Menu::App(id) => {
            let t = st.tasks.iter().find(|t| t.id == *id);
            let windows = st.windows_on(id, monitor).len();
            let open = windows > 0;
            let game = id.starts_with("steam:");
            let mut v = vec![];
            if open && !game {
                v.push(i(g::ADD, tr("New window"), Act::NewWindow(id.clone())));
            } else if !open {
                v.push(i(g::WINDOW, tr("Open"), Act::Launch(id.clone())));
            }
            if !game {
                v.push(i(g::SHIELD, tr("Run as administrator"), Act::Admin(id.clone())));
            }
            v.extend(search::place(st, id).map(|(glyph, label, act)| i(glyph, label, act)));
            if windows > 1 {
                // The way to them without a mouse to hover with.
                v.push(i(g::APPS, tr("All windows"), Act::Windows(id.clone())));
            }
            v.push(None);
            v.push(if t.is_some_and(|t| t.pinned) { i(g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.clone())) } else { i(g::PIN, tr("Pin to the bar"), Act::Pin(id.clone())) });
            v.push(if st.cfg.bar.icons.contains_key(id) { i(g::RESTART, tr("Original icon"), Act::ResetIcon(id.clone())) } else { i(g::PICTURE, tr("Change icon…"), Act::ChooseIcon(id.clone())) });
            v.push(i(g::HIDE, tr("Hide from the bar"), Act::HideApp(id.clone())));
            if open {
                v.push(None);
                v.push(i(g::CLOSE, if windows > 1 { tr("Close all windows") } else { tr("Close") }, Act::CloseApp(id.clone())));
                // Explorer is also the desktop.
                if !id.eq_ignore_ascii_case(smooth_core::tasks::EXPLORER) {
                    v.push(bad(g::STOP, tr("End task"), Act::EndTask(id.clone())));
                }
            }
            v
        }
        Menu::StartApp(id) => {
            let [run, pins, gone] = search::with_app(st, id);
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::Launch(id.clone()))];
            v.extend(run.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            v.push(None);
            v.extend(pins.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            if !gone.is_empty() {
                v.push(None);
                v.extend(gone.into_iter().map(|(glyph, label, act)| bad(glyph, label, act)));
            }
            v
        }
        Menu::Uninstall(id) => {
            // The question comes first, right under the pointer, so a second click hits nothing.
            let first = Item { glyph: QUESTION, label: question(st, id), act: Act::None, bad: false };
            vec![Some(first), None, bad(g::DELETE, tr("Uninstall"), Act::Uninstall(id.clone())), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::File(path) => {
            vec![i(g::WINDOW, tr("Open"), Act::Url(path.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(path.clone())), i(g::COPY, tr("Copy the path"), Act::Copy(path.clone()))]
        }
        Menu::Rest(island) => {
            let (island, now) = (*island, st.cfg.bar.rest_of(*island));
            let line = |(how, label): (Option<Rest>, &str)| {
                let act = Act::Set(std::rc::Rc::new(move |c: &mut Config| {
                    match how {
                        Some(how) => c.bar.rest.insert(island, how),
                        None => c.bar.rest.remove(&island),
                    };
                }));
                i(if now == how { g::CHECK } else { NONE }, label, act)
            };
            rests(island).into_iter().map(line).collect()
        }
        Menu::Islands => {
            let order = st.cfg.bar.order.iter().copied().chain(st.music_shown().then_some(Island::Music));
            // What the pill happens to say may be gone by the time it is chosen.
            let open = |island| if island == Island::Pill { Some(Act::Toggle(What::Home)) } else { super::bar::main(st, island).map(|m| m.1) };
            order.filter_map(|island| i(NONE, super::settings::island_name(island), open(island)?)).map(Some).collect()
        }
        Menu::Island(island) => {
            let mut v = vec![];
            if st.update.newer().is_some() {
                v = vec![i(g::DOWNLOAD, tr("Update Smooth"), Act::Open(What::Update)), None];
            }
            v.extend([
                i(g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General))),
                i(g::APPS, tr("What is on the bar"), Act::Open(What::Settings(Page::Bar))),
                i(g::HIDE, tr("When not in use"), Act::Open(What::Menu(Menu::Rest(*island)))),
                None,
                i(g::SPEED, tr("Task Manager"), Act::Url("taskmgr.exe".into())),
                i(g::RESTART, tr("Restart Explorer"), Act::RestartExplorer),
                None,
                i(g::CLOSE, tr("Quit"), Act::Quit),
            ]);
            v
        }
        Menu::Language => {
            let now = st.cfg.general.language.as_str();
            let line = |code: &str, label: &str| {
                let chosen = code.to_string();
                let act = Act::Set(std::rc::Rc::new(move |c: &mut Config| c.general.language = chosen.clone()));
                i(if now == code { g::CHECK } else { NONE }, label, act)
            };
            let mut v = vec![line(smooth_core::i18n::AUTO, tr("Auto"))];
            v.extend(smooth_core::i18n::locales().iter().map(|l| line(l.code, l.name())));
            v
        }
        Menu::System => {
            // In full, so that nothing of the same name elsewhere is started, and not from the environment, which programs can change.
            let windows = smooth_platform::util::windows_dir();
            let tool = |name| Act::Url(format!(r"{windows}\System32\{name}"));
            let terminal = if st.app(TERMINAL).is_some() { TERMINAL.into() } else { format!(r"{windows}\System32\WindowsPowerShell\v1.0\powershell.exe") };
            vec![
                i(g::APPS, tr("Installed apps"), Act::Url("ms-settings:appsfeatures".into())),
                i(g::BOLT, tr("Power settings"), Act::Url("ms-settings:powersleep".into())),
                i(g::FILE, tr("Event Viewer"), tool("eventvwr.msc")),
                i(g::INFO, tr("System"), Act::Url("ms-settings:about".into())),
                i(g::CPU, tr("Device Manager"), tool("devmgmt.msc")),
                i(g::NETWORK, tr("Network settings"), Act::Url("ms-settings:network".into())),
                i(g::DISK, tr("Disk Management"), tool("diskmgmt.msc")),
                i(g::SCREEN, tr("Computer Management"), tool("compmgmt.msc")),
                i(g::CODE, tr("Terminal"), Act::Launch(terminal.clone())),
                i(g::SHIELD, tr("Terminal (Admin)"), Act::Admin(terminal)),
                None,
                i(g::SPEED, tr("Task Manager"), tool("taskmgr.exe")),
                i(g::SETTINGS, tr("Windows settings"), Act::Url("ms-settings:".into())),
                i(g::FOLDER, tr("File Explorer"), Act::Url(format!(r"{windows}\explorer.exe"))),
                i(g::SEARCH, tr("Search"), Act::Open(What::Start)),
                i(g::WINDOW, tr("Run"), Act::RunDialog),
                None,
                i(g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power))),
                i(g::HIDE, tr("Show desktop"), Act::ShowDesktop),
            ]
        }
        Menu::Power => vec![
            i(g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
            i(g::MOON, tr("Sleep"), Act::Session(Session::Sleep)),
            i(g::SIGN_OUT, tr("Sign out"), Act::Session(Session::SignOut)),
            None,
            i(g::RESTART, tr("Restart"), Act::Session(Session::Restart)),
            i(g::POWER, tr("Shut down"), Act::Session(Session::ShutDown)),
        ],
        Menu::Tray(pid, key) => {
            let (glyph, label) = if st.cfg.bar.tray_pins.contains(key) { (g::UNPIN, tr("Unpin from the bar")) } else { (g::PIN, tr("Pin to the bar")) };
            let mut rows = vec![i(glyph, label, super::quick::toggle_pin(key.clone()))];
            if let Some(pid) = pid {
                rows.push(bad(g::STOP, tr("End task"), Act::EndProcess(*pid)));
            }
            rows
        }
        Menu::Stash(id) => {
            let Some(x) = st.stash.items.iter().find(|i| i.id == *id) else { return vec![] };
            let mut v = vec![
                i(g::PASTE, tr("Paste"), Act::Paste(*id)),
                i(g::COPY, tr("Copy"), Act::StashCopy(*id)),
                i(if x.pinned { g::UNPIN } else { g::PIN }, if x.pinned { tr("Unpin") } else { tr("Keep") }, Act::StashPin(*id)),
                None,
            ];
            match &x.kind {
                StashKind::Files(f) => {
                    if let Some(f) = f.first() {
                        v.push(i(g::WINDOW, tr("Open"), Act::Url(f.clone())));
                        v.push(i(g::FOLDER, tr("Show in folder"), Act::Reveal(f.clone())));
                    }
                }
                StashKind::Text(_) if x.link().is_some() => v.extend(x.link().map(|l| i(g::GLOBE, tr("Open link"), Act::Url(l.into())))),
                StashKind::Image(p) => {
                    v.extend([i(g::WINDOW, tr("Open"), Act::Url(p.clone())), i(g::EDIT, tr("Draw on it"), Act::Edit(p.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(p.clone()))])
                }
                _ => {}
            }
            if v.last().is_some_and(|l| l.is_some()) {
                v.push(None);
            }
            v.push(bad(g::DELETE, tr("Delete"), Act::StashDelete(*id)));
            v
        }
    }
}

/// Long menus get lower rows where the screen is small, down to what can still be read and hit.
fn row_height(ctx: Ctx, items: &[Option<Item>]) -> f32 {
    let count = items.iter().flatten().count().max(1) as f32;
    let room = ctx.h - crate::layout::STRIP - 26.0 - (items.len() as f32 - count) * GAP;
    (room / count).floor().clamp(20.0, ROW)
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, m: &Menu) -> (f32, f32) {
    let v = items(st, ctx.monitor, m);
    let w = v.iter().flatten().map(|i| sh.measure(&i.label, 13.0, if i.glyph == QUESTION { 600 } else { 400 }, None).0 - if i.glyph == QUESTION { 28.0 } else { 0.0 });
    let w = w.fold(120.0, f32::max).min(320.0);
    let row = row_height(ctx, &v);
    (w.ceil() + 68.0, v.iter().map(|i| if i.is_some() { row } else { GAP }).sum::<f32>() + 14.0)
}

pub fn draw(ui: &mut Ui, m: &Menu) {
    let c = ui.c;
    let mut a = ui.p.area().inset(7.0, 7.0);
    let items = items(ui.st, ui.ctx.monitor, m);
    let row = row_height(ui.ctx, &items);
    for i in items {
        let Some(i) = i else {
            let r = a.cut_top(GAP);
            ui.p.fill(rect(r.x + 8.0, r.cy() - 0.5, r.w - 16.0, 1.0), 0.0, c.line);
            continue;
        };
        let r = a.cut_top(row);
        if i.glyph == QUESTION {
            ui.text(&i.label, r.inset(11.0, 0.0), 13.0, 600, c.text);
            continue;
        }
        ui.spot(r, &i.label, 11.0, i.act);
        let mut q = r.inset(11.0, 0.0);
        let col = if i.bad { c.bad } else { c.text };
        let place = q.cut_left(16.0);
        if i.glyph != NONE {
            ui.p.icon(i.glyph, place, 14.0, if i.bad { c.bad } else { c.dim });
        }
        q.cut_left(12.0);
        ui.text(&i.label, q, 13.0, 400, col);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_island_can_be_reached_without_a_pointer() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.cfg.bar.order = Island::ALL.iter().copied().filter(|i| *i != Island::Music).collect();
        st.track = Some(crate::state::tests::song(true));
        let v: Vec<Item> = items(&st, 0, &Menu::Islands).into_iter().flatten().collect();
        let names: Vec<_> = v.iter().map(|i| i.label.as_str()).collect();
        assert!(names.len() == Island::ALL.len() && Island::ALL.iter().all(|i| names.contains(&super::super::settings::island_name(*i))), "{names:?}");
        assert!(v.iter().all(|i| !matches!(i.act, Act::None)));
    }
    #[test]
    fn every_choice_for_an_island_can_be_made_and_taken_back() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        for &island in Island::ALL {
            let count = rests(island).len();
            assert_eq!(count, if has_summary(island) { 4 } else { 3 }, "{island:?}");
            for n in (0..count).rev() {
                let v: Vec<Item> = items(&st, 0, &Menu::Rest(island)).into_iter().flatten().collect();
                let Act::Set(f) = &v[n].act else { panic!("{island:?}") };
                f(&mut st.cfg);
                assert_eq!(st.cfg.bar.rest_of(island), rests(island)[n].0);
                let v: Vec<Item> = items(&st, 0, &Menu::Rest(island)).into_iter().flatten().collect();
                assert!(v.iter().enumerate().all(|(k, i)| (i.glyph == g::CHECK) == (k == n)), "{island:?} {n}");
            }
        }
        assert!(st.cfg.bar.rest.is_empty(), "nothing is left of a choice that was taken back");
    }
    #[test]
    fn the_tools_of_windows_start_by_their_full_path() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let full = |p: &str| p.contains(r":\") && std::path::Path::new(p).is_file();
        for terminal in [false, true] {
            if terminal {
                st.apps = vec![smooth_platform::apps::App { id: TERMINAL.into(), ..Default::default() }];
            }
            let v: Vec<Item> = items(&st, 0, &Menu::System).into_iter().flatten().collect();
            for i in &v {
                match &i.act {
                    Act::Url(u) => assert!(u.starts_with("ms-settings:") || full(u), "{u}"),
                    Act::Launch(id) | Act::Admin(id) => assert!(if terminal { id == TERMINAL } else { full(id) }, "{id}"),
                    _ => {}
                }
            }
            // Rights are asked for only where it says so.
            let admin: Vec<_> = v.iter().filter(|i| matches!(i.act, Act::Admin(_))).map(|i| i.label.as_str()).collect();
            assert_eq!(admin, [tr("Terminal (Admin)")]);
            // What a right-click on Start offered before.
            assert!(v.iter().any(|i| matches!(i.act, Act::Open(What::Menu(Menu::Power)))));
        }
    }
}
