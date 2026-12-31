//! Right-click menus.
use super::island::{self, Row};
use crate::search;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::config::{Calendar, Config, Engine, Island};
use smooth_core::i18n::tr;
use smooth_core::jumps;
use smooth_core::notices::Shows;
use smooth_core::removal::{self, Remove};
use smooth_core::start::Tile;
use smooth_core::stash::StashKind;
use smooth_core::{rect, Rect};
use smooth_platform::stats::{may_end, Process};
use smooth_platform::util;
use std::rc::Rc;

struct Item {
    glyph: char,
    label: String,
    act: Act,
    bad: bool,
    /// Whether it is chosen, for those who cannot see the mark, and what it is a choice for.
    role: Role,
    detail: String,
    /// Where a slider in it stands.
    slide: Option<f32>,
}
impl Item {
    fn new(glyph: char, label: &str, act: Act) -> Item {
        Item { glyph, label: label.into(), act, bad: false, role: Role::Button, detail: String::new(), slide: None }
    }
    /// One of several, of which one is chosen.
    fn choice(on: bool, label: &str, act: Act) -> Item {
        Item { role: Role::Radio(on), ..Item::new(if on { g::CHECK } else { NONE }, label, act) }
    }
    /// Does it lead to another menu?
    fn leads(&self) -> bool {
        matches!(self.act, Act::Open(What::Menu(Menu::Power | Menu::Part(..))))
    }
}
const ROW: f32 = 34.0;
const GAP: f32 = 9.0;
/// Marks a line that only says something.
const QUESTION: char = ' ';
/// Marks a line that says what those below it are about.
const HEAD: char = '\u{1}';
/// And one below it that says more.
const NOTE: char = '\u{2}';
const NOTE_H: f32 = 22.0;
/// Leaves the place of the icon empty.
const NONE: char = '\0';
/// How wide a slider is, with the space in front of it.
const SLIDER: f32 = 132.0;

/// Names what the uninstaller belongs to, which may be more than the app that was clicked.
pub fn question(st: &State, id: &str) -> String {
    let name = match st.app(id).map(|a| &a.remove) {
        Some(Remove::Entry(e)) => removal::title(&st.app_name(id), e),
        _ => st.app_name(id),
    };
    tr("Uninstall {}?").replace("{}", &name)
}
/// What can be chosen for an island, as lines of a menu. What is about another page, or only explains, stays on the page of
/// the island, which is the last line. What can get long opens by itself.
fn own(st: &State, i: Island) -> Vec<Option<Item>> {
    let mut v: Vec<Option<Item>> = vec![];
    // After a list of choices comes a line, or what follows would look like one more of them.
    let mut listed = false;
    let mut add = |new: Vec<Item>, list: bool| {
        if new.is_empty() {
            return;
        }
        if std::mem::replace(&mut listed, list) {
            v.push(None);
        }
        v.extend(new.into_iter().map(Some));
    };
    let mut opened = vec![];
    let arranging = st.arranging.is_some();
    // Those that would make the menu long are one line of it.
    let behind = |p: Part| match p {
        Part::Place => Some(g::SCREEN),
        Part::OpenApps => Some(g::WINDOW),
        Part::StartButton => Some(g::APPS),
        Part::Several => Some(g::COPY),
        Part::Wheel => Some(g::MOUSE),
        Part::Previews => Some(g::SEE),
        Part::Colour => Some(g::BRUSH),
        Part::Battery => Some(g::BATTERY[8]),
        Part::Date | Part::Click => Some(g::CALENDAR),
        Part::Keyboard => Some(g::KEYBOARD),
        Part::AtRest => Some(g::HOME),
        Part::Meters => Some(g::SPEED),
        Part::Limits => Some(g::SPEED),
        Part::Card => Some(g::CARD),
        Part::Drive => Some(g::DISK),
        Part::Adapter => Some(g::NETWORK),
        _ => None,
    };
    for row in island::rows(st, i) {
        let list = matches!(row, Row::Pick { part, .. } if behind(part).is_none());
        let new = match row {
            Row::There { title, on, off, act, .. } => vec![if on { Item::new(g::HIDE, off, act) } else { Item::new(g::ADD, title, act) }],
            // All of them are behind one line.
            Row::Do { part: Some(p), .. } | Row::Switch { part: Some(p), .. } | Row::Slide { part: Some(p), .. } => {
                let glyph = match p {
                    Part::Always => g::WINDOW,
                    Part::Symbols if i == Island::Apps => g::INFO,
                    Part::Symbols => g::CLOCK,
                    Part::Icons => g::PICTURE,
                    Part::Music | Part::Players => g::MUSIC,
                    _ => g::HIDE,
                };
                let new = !opened.contains(&p);
                opened.push(p);
                new.then(|| Item::new(glyph, island::part_name(p), Act::Open(What::Menu(Menu::Part(i, p))))).into_iter().collect()
            }
            Row::Switch { title, on, act, .. } => vec![toggle(on, &title, act)],
            Row::Pick { part, .. } if island::within(part).is_some() => vec![],
            Row::Pick { part, .. } => match behind(part) {
                Some(glyph) => {
                    opened.push(part);
                    vec![Item::new(glyph, island::part_name(part), Act::Open(What::Menu(Menu::Part(i, part))))]
                }
                None => std::iter::once(Item::new(HEAD, island::part_name(part), Act::None)).chain(choices(st, i, part).into_iter().flatten()).collect(),
            },
            Row::Slide { title, value, slide, .. } => vec![slider(title, value, slide)],
            // Another panel would close the one the islands are being arranged with.
            Row::Do { act: Act::Open(_) | Act::Spotify(_), .. } if arranging => vec![],
            Row::Do { title, act: act @ Act::Spotify(_), .. } => vec![Item::new(g::MUSIC, &title, act)],
            Row::Do { title, act, .. } => vec![Item::new(g::PIN, &title, act)],
            Row::Lead { .. } | Row::Write { .. } | Row::Only { .. } | Row::Note(_) | Row::Warn(_) | Row::Head(_) => vec![],
        };
        add(new, list);
    }
    if arranging {
        return v;
    }
    add(vec![Item::new(island::glyph(i), tr("All settings of this island"), Act::Open(What::Settings(Page::of(i))))], false);
    v
}
/// One of the choices for an island.
fn choices(st: &State, i: Island, part: Part) -> Vec<Option<Item>> {
    let mut v: Vec<Option<Item>> = vec![];
    let mut picked = false;
    // What more than one thing is about has a name above it.
    let head = |v: &mut Vec<Option<Item>>| {
        if v.is_empty() {
            v.push(Some(Item::new(HEAD, island::part_name(part), Act::None)));
        }
    };
    for row in island::rows(st, i) {
        match row {
            Row::Pick { part: p, items, .. } if p == part => {
                picked = true;
                v.extend(items.into_iter().map(|(label, on, act)| Some(Item { detail: island::part_name(part).into(), ..Item::choice(on, &label, act) })));
            }
            Row::Do { part: Some(p), title, label, act, .. } if p == part => {
                if v.is_empty() {
                    v.push(Some(Item::new(HEAD, label, Act::None)));
                }
                v.push(Some(Item { detail: label.into(), ..Item::new(NONE, &title, act) }));
            }
            Row::Switch { part: Some(p), title, on, act, .. } if p == part => {
                head(&mut v);
                // What can be on or off does not belong to those of which one is on.
                if std::mem::take(&mut picked) {
                    v.push(None);
                }
                v.push(Some(Item { detail: island::part_name(part).into(), ..toggle(on, &title, act) }));
            }
            Row::Slide { part: Some(p), title, value, slide, .. } if p == part => {
                head(&mut v);
                v.push(Some(slider(title, value, slide)));
            }
            Row::Pick { part: p, .. } if island::within(p) == Some(part) => {
                head(&mut v);
                v.push(Some(Item::new(NONE, island::part_name(p), Act::Open(What::Menu(Menu::Part(i, p))))));
            }
            _ => {}
        }
    }
    v
}
fn slider(title: &str, value: f32, slide: Slide) -> Item {
    Item { slide: Some(value), ..Item::new(g::SHRINK, title, Act::Slide(slide)) }
}
fn toggle(on: bool, label: &str, act: Act) -> Item {
    Item { role: Role::Toggle(on), ..Item::new(if on { g::CHECK } else { NONE }, label, act) }
}
pub fn ending(st: &State, p: &Process) -> String {
    tr("End {}?").replace("{}", &st.app_name(&p.exe))
}
/// What can be done with a program from a list of the hungriest: nothing with most of what belongs to Windows.
pub fn program(p: &Process) -> Option<Act> {
    p.exe.contains('\\').then(|| Act::Open(What::Menu(Menu::Program(p.clone()))))
}
fn items(st: &State, ctx: Ctx, m: &Menu) -> Vec<Option<Item>> {
    let i = |glyph, label: &str, act| Some(Item::new(glyph, label, act));
    let bad = |glyph, label: &str, act| Some(Item { bad: true, ..Item::new(glyph, label, act) });
    let says = |glyph, label: String| Some(Item::new(glyph, &label, Act::None));
    match m {
        Menu::App(id) => {
            let t = st.tasks.iter().find(|t| t.id == *id);
            let windows = st.windows_on(id, ctx.monitor).len();
            let open = windows > 0;
            let game = id.starts_with("steam:");
            let mut v = vec![];
            // Above the rest, as on the taskbar of Windows. The other lines need about 400 pixels.
            let most = (((ctx.h - 480.0) / ROW) as usize).clamp(3, 12);
            for group in jumps::fit(&st.jumps, most, &["New window", tr("New window")]) {
                let glyph = if group.title.is_empty() { g::RIGHT } else { g::CLOCK };
                if !group.title.is_empty() {
                    v.push(i(HEAD, &group.title, Act::None));
                }
                let act = |j: &jumps::Jump| if j.exe.is_empty() { Act::Document(id.clone(), j.args.clone()) } else { Act::Jump(j.exe.clone(), j.args.clone()) };
                v.extend(group.jumps.iter().map(|j| i(glyph, &j.label, act(j))));
                v.push(None);
            }
            if open && !game {
                v.push(i(g::ADD, tr("New window"), Act::NewWindow(id.clone())));
            } else if !open {
                v.push(i(g::WINDOW, tr("Open"), Act::Launch(id.clone())));
            }
            if st.in_tray {
                let (k, on) = (id.clone(), st.cfg.bar.by_tray.contains(id));
                let act = Act::Set(std::rc::Rc::new(move |c: &mut Config| if on { c.bar.by_tray.retain(|x| *x != k) } else { c.bar.by_tray.push(k.clone()) }));
                v.push(i(if on { g::CHECK } else { NONE }, tr("Open by its tray icon"), act));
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
            v.push(i(g::PICTURE, tr("Change icon…"), Act::ChooseIcon(id.clone())));
            if st.cfg.bar.icons.contains_key(id) {
                v.push(i(g::RESTART, tr("Original icon"), Act::ResetIcon(id.clone())));
            }
            v.push(i(g::HIDE, tr("Hide from the bar"), Act::HideApp(id.clone())));
            if open {
                v.push(None);
                // Explorer is also the desktop.
                if !id.eq_ignore_ascii_case(smooth_core::tasks::EXPLORER) {
                    v.push(bad(g::STOP, tr("End task"), Act::EndTask(id.clone())));
                }
                // Last, where Windows has it.
                v.push(i(g::CLOSE, if windows > 1 { tr("Close all windows") } else { tr("Close") }, Act::CloseApp(id.clone())));
            }
            v
        }
        Menu::One(id, window) => {
            let mut v = items(st, ctx, &Menu::App(id.clone()));
            if st.windows_on(id, ctx.monitor).len() > 1 {
                v.push(i(g::CLOSE, tr("Close window"), Act::CloseWindow(*window)));
            }
            v
        }
        Menu::StartApp(id) => {
            let [run, pins, gone] = search::with_app(st, id);
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::Launch(id.clone()))];
            v.extend(run.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            v.push(None);
            let start = st.start_pins();
            if let Some(f) = st.start_folder().filter(|f| f.apps.contains(id)) {
                v.push(i(g::BACK, tr("Move out of folder"), Act::MoveOut(f.id, id.clone())));
            } else if let Some(next) = start.neighbour(id) {
                // What dragging does, for the keyboard.
                v.extend(start.folders().take(4).map(|f| i(g::FOLDER, &tr("Move to {}").replacen("{}", &f.name, 1), Act::Group(id.clone(), Tile::Folder(f.id)))));
                v.push(i(g::ADD, &tr("New folder with {}").replacen("{}", &st.app_name(next), 1), Act::Group(id.clone(), Tile::App(next.into()))));
            }
            v.extend(pins.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            if st.cfg.search.all_apps && !start.contains(id) {
                let (k, hidden) = (id.clone(), st.cfg.search.hidden.contains(id));
                let act = Act::Set(std::rc::Rc::new(move |c: &mut Config| if hidden { c.search.hidden.retain(|x| *x != k) } else { c.search.hidden.push(k.clone()) }));
                v.push(if hidden { i(g::APPS, tr("Show again"), act) } else { i(g::HIDE, tr("Hide from Start"), act) });
            }
            if !gone.is_empty() {
                v.push(None);
                v.extend(gone.into_iter().map(|(glyph, label, act)| bad(glyph, label, act)));
            }
            v
        }
        Menu::Letters => vec![],
        Menu::StartFolder(id) => {
            vec![i(g::FOLDER, tr("Open folder"), Act::StartTile(smooth_core::start::Tile::Folder(*id))), i(g::EDIT, tr("Rename"), Act::EditFolder(*id)), i(g::APPS, tr("Ungroup"), Act::Ungroup(*id))]
        }
        Menu::Uninstall(id) => {
            // The question comes first, right under the pointer, so a second click hits nothing.
            vec![i(QUESTION, &question(st, id), Act::None), None, bad(g::DELETE, tr("Uninstall"), Act::Uninstall(id.clone())), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::Program(p) => {
            let mut v = vec![i(g::FOLDER, tr("Show in folder"), Act::Reveal(p.exe.clone()))];
            if may_end(p) {
                v.extend([None, bad(g::STOP, tr("End task"), Act::Open(What::Menu(Menu::End(p.clone()))))]);
            }
            v
        }
        Menu::Reset(p) => {
            let (what, keys) = super::settings::reset(*p);
            let does = Act::Set(std::rc::Rc::new(move |c| *c = c.reset(&keys)));
            vec![says(QUESTION, what.into()), says(NOTE, tr("What you pinned, hid or named stays").into()), None, bad(g::RESTART, tr("Reset"), does), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::Gather => {
            let does = Act::Set(std::rc::Rc::new(|c: &mut Config| c.bar.places.clear()));
            let kept = says(NOTE, tr("What you chose for them stays").into());
            vec![says(QUESTION, tr("Put all islands back in their places?").into()), kept, None, i(g::RESTART, tr("Put back"), does), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::Learned => {
            let kept = says(NOTE, tr("Your apps, files and settings stay as they are").into());
            vec![says(QUESTION, tr("Forget what the search has learned?").into()), kept, None, bad(g::DELETE, tr("Clear everything"), Act::ForgetLearned), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::End(p) => {
            let lost = says(NOTE, tr("What is not saved in it is lost").into());
            vec![says(QUESTION, ending(st, p)), lost, None, bad(g::STOP, tr("End task"), Act::EndProgram(p.clone())), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::File(path) => {
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::Url(path.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(path.clone())), i(g::COPY, tr("Copy the path"), Act::Copy(path.clone()))];
            // The search finds files that are on no list.
            if st.recent.iter().any(|r| r.1.eq_ignore_ascii_case(path)) {
                v.extend([None, i(g::CLOSE, tr("Remove from the list"), Act::Unlist(path.clone()))]);
            }
            v
        }
        // There it is the way through all of them, and one can go back.
        Menu::Part(island, part) if st.arranging.is_some() => {
            let first = [i(g::BACK, tr("Back"), Act::Open(What::Menu(Menu::Choices(*island)))), None];
            // A picture is chosen in a window of its own, for which all of this would have to go.
            let here = |i: &Option<Item>| !i.as_ref().is_some_and(|i| matches!(i.act, Act::ChooseIcon(_)));
            first.into_iter().chain(choices(st, *island, *part).into_iter().filter(here)).collect()
        }
        Menu::Part(island, part) => choices(st, *island, *part),
        Menu::Choices(island) => [i(HEAD, super::settings::island_name(*island), Act::None)].into_iter().chain(own(st, *island)).collect(),
        Menu::Islands => {
            let order = st.islands_on(ctx.monitor).chain(st.apart_on(ctx.monitor));
            // What the pill happens to say may be gone by the time it is chosen.
            let open = |island| if island == Island::Pill { Some(Act::Toggle(What::Home)) } else { super::bar::main(st, island, ctx.monitor).map(|m| m.1) };
            let all = order.filter_map(|island| i(NONE, super::settings::island_name(island), open(island)?)).map(Some);
            all.chain([None, i(g::MOVE, tr("Arrange the islands"), Act::Arrange(Arrange::Start))]).collect()
        }
        Menu::Island(island) => {
            // First what was clicked, then the program.
            let mut v: Vec<_> = own(st, *island).into_iter().chain([None]).collect();
            if st.update.newer().is_some() {
                v.push(i(g::DOWNLOAD, tr("Update Smooth"), Act::Open(What::Update)));
            }
            if !super::bar::opens_quick(st) {
                v.extend([i(g::WIFI[4], tr("Quick settings"), Act::Open(What::Quick(Quick::Main))), None]);
            }
            v.extend([
                i(g::ISLANDS, tr("What is on the bar"), Act::Open(What::Settings(Page::Islands))),
                i(g::MOVE, tr("Arrange the islands"), Act::Arrange(Arrange::Start)),
                Some(toggle(st.cfg.bar.locked, tr("Lock the layout"), Act::Set(std::rc::Rc::new(|c: &mut Config| c.bar.locked ^= true)))),
                i(g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General))),
                i(g::SPEED, tr("Task Manager"), Act::Url(util::system("taskmgr.exe"))),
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
                Some(Item::choice(now == code, label, act))
            };
            let mut v = vec![line(smooth_core::i18n::AUTO, tr("Auto"))];
            v.extend(smooth_core::i18n::locales().iter().map(|l| line(l.code, l.name())));
            v
        }
        Menu::Calendar => {
            let line = |of: Calendar| {
                i(if st.cfg.general.calendar == of { g::CHECK } else { NONE }, super::settings::calendar_name(of), Act::Set(std::rc::Rc::new(move |c: &mut Config| c.general.calendar = of)))
            };
            Calendar::MAIN.map(line).into()
        }
        Menu::SecondCalendar => {
            let line = |of: Calendar| {
                i(
                    if st.cfg.general.second_calendar == of { g::CHECK } else { NONE },
                    super::settings::calendar_name(of),
                    Act::Set(std::rc::Rc::new(move |c: &mut Config| c.general.second_calendar = of)),
                )
            };
            Calendar::ALL.iter().filter(|of| **of != st.cfg.general.calendar).map(|of| line(*of)).collect()
        }
        Menu::Fonts => {
            let now = st.cfg.look.font.as_str();
            let line = |font: &str, label: &str| {
                let chosen = font.to_string();
                let act = Act::Set(std::rc::Rc::new(move |c: &mut Config| c.look.font = chosen.clone()));
                Some(Item::choice(now.eq_ignore_ascii_case(font), label, act))
            };
            // The one in use comes first, even if it is not installed any more.
            let used = Some(now).filter(|n| !n.is_empty()).map(|n| line(n, n));
            let others = st.fonts.iter().filter(|f| !f.eq_ignore_ascii_case(now)).map(|f| line(f, f));
            [line("", tr("Like Windows"))].into_iter().chain(used).chain([None]).chain(others).collect()
        }
        Menu::Engine => {
            let now = st.cfg.search.engine;
            let line = |e: Engine, label: &str| Some(Item::choice(now == e, label, Act::Set(std::rc::Rc::new(move |c: &mut Config| c.search.engine = e))));
            Engine::KNOWN.iter().map(|k| line(k.0, k.1)).chain([None, line(Engine::Own, tr("Another one"))]).collect()
        }
        Menu::System => {
            let tools = ["Installed apps", "Power options", "Event Viewer", "About this PC", "Device Manager", "Network connections", "Disk Management", "Computer Management"];
            let mut v: Vec<_> = tools.into_iter().filter_map(search::tool).map(|(glyph, label, act)| i(glyph, label, act)).collect();
            v.extend([
                i(g::CODE, tr("Terminal"), Act::Terminal(false)),
                i(g::SHIELD, tr("Terminal (Admin)"), Act::Terminal(true)),
                None,
                i(g::SPEED, tr("Task Manager"), Act::Url(util::system("taskmgr.exe"))),
                i(g::SETTINGS, tr("Windows settings"), Act::Url("ms-settings:".into())),
                i(g::FOLDER, tr("File Explorer"), Act::Url(util::files())),
                i(g::SEARCH, tr("Search"), Act::Open(What::Start)),
                i(g::WINDOW, tr("Run"), Act::RunDialog),
                None,
                i(g::POWER, tr("Shut down or sign out"), Act::Open(What::Menu(Menu::Power))),
                i(g::HIDE, tr("Show desktop"), Act::ShowDesktop),
            ]);
            v
        }
        Menu::Screens => {
            let now = st.only().map(|d| &d.key);
            let line = |key: Option<&String>, label: &str| i(if now == key { g::CHECK } else { NONE }, label, Act::Only(key.cloned()));
            [line(None, tr("All screens"))].into_iter().chain(st.choice().iter().map(|d| line(Some(&d.key), &d.name))).collect()
        }
        Menu::Keyboard => {
            let now = &st.keyboard;
            let mut v: Vec<_> = now.layouts.iter().map(|l| i(if l.id == now.id { g::CHECK } else { NONE }, &l.name, Act::Keyboard(l.id))).collect();
            v.extend([None, i(g::SETTINGS, tr("Language settings"), Act::Url("ms-settings:regionlanguage".into()))]);
            v
        }
        Menu::Desktops => {
            let desks = &st.desks;
            let mut v: Vec<_> = (0..desks.all.len()).map(|n| i(if n == desks.shown { g::CHECK } else { NONE }, &super::bar::desk_name(st, n), Act::Desktop(n))).collect();
            v.extend([None, i(g::ADD, tr("New desktop"), Act::NewDesktop)]);
            if desks.all.len() > 1 {
                v.push(i(g::CLOSE, tr("Close desktop"), Act::CloseDesktop));
            }
            v.extend([i(g::TASK_VIEW, tr("Task View"), Act::TaskView), None]);
            v.extend(own(st, Island::Desktops));
            v
        }
        Menu::RecycleBin => {
            vec![i(g::FOLDER, tr("Open"), Act::Url(super::bar::BIN.into())), None, bad(g::DELETE, tr("Empty Recycle Bin"), Act::EmptyRecycleBin)]
        }
        Menu::Power => {
            let mut v = vec![i(g::LOCK, tr("Lock"), Act::Session(Session::Lock)), i(g::MOON, tr("Sleep"), Act::Session(Session::Sleep))];
            if st.can_hibernate {
                v.push(i(g::HIBERNATE, tr("Hibernate"), Act::Session(Session::Hibernate)));
            }
            v.extend([
                i(g::SIGN_OUT, tr("Sign out"), Act::Session(Session::SignOut)),
                None,
                i(g::RESTART, tr("Restart"), Act::Session(Session::Restart)),
                i(g::POWER, tr("Shut down"), Act::Session(Session::ShutDown)),
            ]);
            v
        }
        Menu::Tray(pid, key) => {
            let (glyph, label) = if st.cfg.bar.tray_pins.contains(key) { (g::UNPIN, tr("Unpin from the bar")) } else { (g::PIN, tr("Pin to the bar")) };
            let mut rows = vec![i(glyph, label, super::quick::toggle_pin(key.clone())), i(g::HIDE, tr("Hide this icon"), super::quick::toggle_hidden(key.clone()))];
            if let Some(pid) = pid {
                rows.push(bad(g::STOP, tr("End task"), Act::EndProcess(*pid)));
            }
            rows
        }
        Menu::Sender(id, flash) => {
            let mut v = vec![i(if st.cfg.alerts.muted.contains(id) { g::CHECK } else { g::MUTE }, &tr("Keep {} quiet").replace("{}", &st.app_name(id)), Act::Hush(id.clone(), false))];
            if *flash {
                v.push(i(g::HIDE, tr("Ignore when it flashes"), Act::Hush(id.clone(), true)));
            } else {
                let hides = st.shows(id) == Shows::Sender;
                let k = id.clone();
                let act = Act::Set(Rc::new(move |c| {
                    let how = if hides { Shows::All } else { Shows::Sender };
                    c.alerts.shows_of.retain(|x, _| *x != k);
                    if c.alerts.shows != how {
                        c.alerts.shows_of.insert(k.clone(), how);
                    }
                }));
                v.push(i(if hides { g::CHECK } else { g::HIDE }, tr("Show only who it is from"), act));
            }
            v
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
                StashKind::Text(_) if x.color().is_some() => v.extend(x.color().into_iter().flat_map(|c| [c.css_rgb(), c.css_hsl()]).map(|t| i(g::COPY, &t, Act::Copy(t.clone())))),
                StashKind::Text(_) if x.link().is_some() => v.extend(x.link().map(|l| i(g::GLOBE, tr("Open link"), Act::Url(l.into())))),
                StashKind::Image(p) => {
                    v.extend([i(g::WINDOW, tr("Open"), Act::Url(p.clone())), i(g::EDIT, tr("Draw on it"), Act::Edit(p.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(p.clone()))]);
                    if st.reads == Some(true) {
                        v.push(i(g::TEXT, tr("Copy the text in it"), Act::Words(p.clone())));
                    }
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

/// The letters stand in rows, so that they are close to each other.
const LETTER: f32 = 38.0;
const LETTERS: usize = 7;

fn letters(ui: &mut Ui) {
    let mut a = ui.p.area().inset(7.0, 7.0);
    let all = crate::views::start::letters(ui.st);
    for row in all.chunks(LETTERS) {
        let mut line = a.cut_top(LETTER);
        for (l, _) in row {
            let (r, l) = (line.cut_left(LETTER), l.to_string());
            ui.spot(r.inset(1.0, 1.0), &l, 11.0, Act::Letter(l.chars().next().unwrap_or_default()));
            ui.center(&l, r, 14.0, 600, ui.c.text);
        }
    }
}

/// So much of a list without end is seen at once. The half row says that there is more.
const SEEN: f32 = 10.5 * ROW;
fn scrolls(m: &Menu) -> bool {
    *m == Menu::Fonts
}
/// The languages are read down one column after the other, so that all of them are seen at once.
fn columns(m: &Menu) -> usize {
    match m {
        Menu::Language => 3,
        _ => 1,
    }
}
fn tall(i: &Option<Item>, row: f32) -> f32 {
    match i {
        None => GAP,
        Some(i) if i.glyph == NOTE => NOTE_H,
        Some(_) => row,
    }
}
fn height(items: &[Option<Item>], row: f32) -> f32 {
    items.iter().map(|i| tall(i, row)).sum()
}
/// Long menus get lower rows where the screen is small, down to what can still be read and hit.
fn row_height(st: &State, ctx: Ctx, items: &[Option<Item>]) -> f32 {
    let count = items.iter().flatten().count().max(1) as f32;
    let room = ctx.h - crate::layout::strip(st) - 26.0 - (items.len() as f32 - count) * GAP;
    (room / count).floor().clamp(18.0, ROW)
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, m: &Menu) -> (f32, f32) {
    if *m == Menu::Letters {
        let n = crate::views::start::letters(st).len().max(1);
        return (n.min(LETTERS) as f32 * LETTER + 14.0, n.div_ceil(LETTERS) as f32 * LETTER + 14.0);
    }
    let v = items(st, ctx, m);
    let width = |i: &Item| match i.glyph {
        QUESTION => sh.measure(&i.label, 13.0, 600, None).0 - 28.0,
        NOTE => sh.measure(&i.label, 12.0, 400, None).0 - 28.0,
        HEAD => sh.measure(&i.label, 12.0, 600, None).0 - 28.0,
        _ => {
            sh.measure(&i.label, 13.0, 400, None).0
                + if i.slide.is_some() {
                    SLIDER
                } else if i.leads() {
                    20.0
                } else {
                    0.0
                }
        }
    };
    let cols = columns(m);
    let w = v.iter().flatten().map(width).fold(if cols > 1 { 0.0 } else { 120.0 }, f32::max).min(if matches!(m, Menu::App(_)) { 400.0 } else { 320.0 });
    let first = &v[..v.len().div_ceil(cols)];
    let h = if scrolls(m) { height(&v, ROW).min(SEEN) } else { height(first, row_height(st, ctx, first)) };
    ((w.ceil() + 54.0) * cols as f32 + 14.0, h + 14.0)
}

pub fn draw(ui: &mut Ui, m: &Menu) {
    if *m == Menu::Letters {
        return letters(ui);
    }
    let mut a = ui.p.area().inset(7.0, 7.0);
    let mut items = items(ui.st, ui.ctx, m);
    if scrolls(m) {
        ui.out.body = Some((a, height(&items, ROW)));
        return;
    }
    let (n, w) = (items.len().div_ceil(columns(m)), a.w / columns(m) as f32);
    let row = row_height(ui.st, ui.ctx, &items[..n]);
    while !items.is_empty() {
        let rest = items.split_off(n.min(items.len()));
        rows(ui, a.cut_left(w), std::mem::replace(&mut items, rest), row);
    }
}
/// The rows of a menu that scrolls.
pub fn body(ui: &mut Ui, m: &Menu) {
    rows(ui, ui.p.area(), items(ui.st, ui.ctx, m), ROW);
}
fn rows(ui: &mut Ui, mut a: Rect, items: Vec<Option<Item>>, row: f32) {
    let c = ui.c;
    for i in items {
        let r = a.cut_top(tall(&i, row));
        let Some(i) = i else {
            ui.p.fill(rect(r.x + 8.0, r.cy() - 0.5, r.w - 16.0, 1.0), 0.0, c.line);
            continue;
        };
        if i.glyph == NOTE {
            ui.text(&i.label, rect(r.x + 11.0, r.y - 5.0, r.w - 22.0, 18.0), 12.0, 400, c.dim);
            continue;
        }
        if i.glyph == QUESTION {
            ui.text(&i.label, r.inset(11.0, 0.0), 13.0, 600, c.text);
            continue;
        }
        if i.glyph == HEAD {
            ui.text(&i.label, r.inset(11.0, 0.0), 12.0, 600, c.dim);
            continue;
        }
        let mut q = r.inset(11.0, 0.0);
        let leads = i.leads();
        match (i.slide, i.act) {
            (Some(value), Act::Slide(s)) => {
                let bar = q.cut_right(SLIDER).center(SLIDER, 20.0);
                ui.slider(rect(bar.x + 12.0, bar.y, bar.w - 12.0, bar.h), value, None, &i.label, s);
            }
            (_, act) => {
                let s = ui.spot(r, &i.label, 11.0, act);
                (s.role, s.detail) = (i.role, i.detail);
            }
        }
        if leads {
            ui.p.icon(g::RIGHT, q.cut_right(12.0), 10.0, c.dim);
        }
        let col = if i.bad { c.bad } else { c.text };
        let place = q.cut_left(16.0);
        if i.glyph != NONE {
            ui.sign(i.glyph, place, 14.0, if i.bad { c.bad } else { c.dim });
        }
        q.cut_left(12.0);
        ui.text(&i.label, q, 13.0, 400, col);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const HERE: Ctx = Ctx { apps: 10, monitor: 0, w: 1920.0, h: 1080.0 };
    #[test]
    fn every_island_can_be_reached_without_a_pointer() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.cfg.bar.order = Island::ALL.iter().copied().filter(|i| *i != Island::Music).collect();
        st.cfg.bar.right.retain(|i| *i != Island::Notifications);
        st.track = Some(crate::state::tests::song(true));
        st.notices_open = true;
        crate::views::call::tests::call(&mut st, 5, "Chat", &["Mute"], true);
        let v: Vec<Item> = items(&st, HERE, &Menu::Islands).into_iter().flatten().collect();
        let names: Vec<_> = v.iter().map(|i| i.label.as_str()).collect();
        assert!(names.len() == Island::ALL.len() + 1 && Island::ALL.iter().all(|i| names.contains(&super::super::settings::island_name(*i))), "{names:?}");
        assert!(v.iter().all(|i| !matches!(i.act, Act::None)));
    }
    /// Its page is made of the same rows, so this is all that could differ.
    #[test]
    fn a_right_click_offers_all_that_the_page_of_the_island_does() {
        use super::super::island::tests::{acts, after, cases};
        for st in cases() {
            for &island in Island::ALL {
                let page = island::rows(&st, island);
                let mut menu: Vec<Item> = items(&st, HERE, &Menu::Island(island)).into_iter().flatten().collect();
                assert!(menu.iter().any(|i| matches!(i.act, Act::Open(What::Settings(p)) if p == Page::of(island))), "{island:?}");
                // Those that open lead on to others.
                let mut at = 0;
                while at < menu.len() {
                    if let Act::Open(What::Menu(m @ Menu::Part(..))) = &menu[at].act {
                        let v: Vec<Item> = items(&st, HERE, m).into_iter().flatten().collect();
                        assert!(!v.is_empty(), "{m:?}");
                        menu.extend(v);
                    }
                    at += 1;
                }
                let slides = menu.iter().filter(|i| i.slide.is_some() && matches!(i.act, Act::Slide(_))).count();
                assert_eq!(slides, page.iter().filter(|r| matches!(r, Row::Slide { .. })).count());
                // The lock is for all of them and stands with what is about the program.
                let own = menu.iter().filter(|i| i.label != "Lock the layout");
                let (page, menu) = (after(&st.cfg, acts(&page).into_iter()), after(&st.cfg, own.map(|i| &i.act)));
                assert!(page.len() == menu.len() && page.iter().all(|c| menu.contains(c)), "{island:?}: {} on the page, {} in the menu", page.len(), menu.len());
            }
        }
    }
    #[test]
    fn the_colour_of_the_music_takes_one_line() {
        let mut st = super::super::engine::tests::state();
        st.cfg.bar.show(Island::Music, true);
        let v: Vec<Item> = own(&st, Island::Music).into_iter().flatten().collect();
        assert_eq!(v.iter().filter(|i| i.leads() && matches!(i.act, Act::Open(What::Menu(Menu::Part(Island::Music, Part::Colour))))).count(), 1);
        assert!(v.iter().all(|i| i.label != tr("Black") && i.label != tr("As the bar")));
        assert_eq!(choices(&st, Island::Music, Part::Colour).len(), 2);
    }
    /// The way to an account is on the page of the island. Only for the last step nobody has to go there.
    #[test]
    fn a_right_click_only_connects_spotify() {
        use crate::spotify::{Ask, Stage};
        let mut st = super::super::engine::tests::state();
        st.cfg.bar.show(Island::Music, true);
        let mut count = |stage, arranging: bool| {
            st.spotify.stage = stage;
            st.arranging = arranging.then(Arranging::default);
            let all: Vec<Item> = items(&st, HERE, &if arranging { Menu::Choices(Island::Music) } else { Menu::Island(Island::Music) }).into_iter().flatten().collect();
            assert!(!all.iter().any(|i| matches!(&i.act, Act::Copy(_) | Act::Spotify(Ask::Cancel | Ask::Leave)) || matches!(&i.act, Act::Url(u) if u.contains("spotify"))));
            all.iter().filter(|i| matches!(i.act, Act::Spotify(Ask::Connect))).count()
        };
        assert_eq!([Stage::None, Stage::Waiting, Stage::In, Stage::Out(None)].map(|s| count(s, false)), [0, 0, 0, 1]);
        assert_eq!(count(Stage::Out(None), true), 0);
    }
    /// What is chosen there is only tried out, and the panel in the middle stays.
    #[test]
    fn while_the_islands_are_arranged_their_choices_only_change_the_settings() {
        use super::super::island::tests::cases;
        for mut st in cases() {
            for &island in Island::ALL {
                st.arranging = None;
                let usual = |st: &State| -> usize { items(st, HERE, &Menu::Island(island)).iter().flatten().filter(|i| matches!(i.act, Act::Set(_))).count() };
                let before = usual(&st);
                st.arranging = Some(Arranging::default());
                let mut all: Vec<Item> = items(&st, HERE, &Menu::Choices(island)).into_iter().flatten().collect();
                // The lock is in the panel.
                assert_eq!(all.iter().filter(|i| matches!(i.act, Act::Set(_))).count(), before - 1, "{island:?}");
                let mut at = 0;
                while at < all.len() {
                    match &all[at].act {
                        Act::Open(What::Menu(m @ Menu::Part(..))) => {
                            let v: Vec<Item> = items(&st, HERE, m).into_iter().flatten().collect();
                            assert!(matches!(v[0].act, Act::Open(What::Menu(Menu::Choices(i))) if i == island), "the first line leads back");
                            all.extend(v);
                        }
                        Act::None | Act::Set(_) | Act::Slide(_) | Act::Open(What::Menu(Menu::Choices(_))) => {}
                        _ => panic!("{island:?}: {} leads somewhere else", all[at].label),
                    }
                    at += 1;
                    assert!(at < 500);
                }
            }
        }
    }
    #[test]
    fn the_program_is_still_there_below_the_island() {
        let st = super::super::engine::tests::state();
        for &island in Island::ALL {
            let v = items(&st, HERE, &Menu::Island(island));
            let last = v.iter().position(|i| i.as_ref().is_some_and(|i| matches!(i.act, Act::Open(What::Settings(p)) if p == Page::of(island)))).unwrap();
            assert!(v[last + 1].is_none(), "{island:?}");
            let below: Vec<_> = v[last..].iter().flatten().skip(1).map(|i| i.label.as_str()).collect();
            assert_eq!(below, ["What is on the bar", "Arrange the islands", "Lock the layout", "Settings", "Task Manager", "Restart Explorer", "Quit"], "{island:?}");
        }
    }
    #[test]
    fn the_layout_can_be_locked_from_every_island() {
        let mut st = super::super::engine::tests::state();
        for (on, &island) in [false, true].into_iter().flat_map(|on| Island::ALL.iter().map(move |i| (on, i))) {
            st.cfg.bar.locked = on;
            let lock = items(&st, HERE, &Menu::Island(island)).into_iter().flatten().find(|i| i.label == "Lock the layout").unwrap();
            assert!(lock.role == Role::Toggle(on), "{island:?}");
            let Act::Set(f) = lock.act else { panic!() };
            let mut c = st.cfg.clone();
            f(&mut c);
            assert_eq!(c.bar.locked, !on);
        }
    }
    #[test]
    fn all_islands_go_back_only_after_a_question() {
        let mut st = super::super::engine::tests::state();
        let at = smooth_core::place::Place { anchor: smooth_core::place::Anchor::Left, x: 0.0, y: 0.0 };
        st.cfg.bar.places = [Island::Pill, Island::Music, Island::Github].map(|i| (i, at)).into();
        st.cfg.bar.rest.insert(Island::Pill, smooth_core::stand::Rest::Full);
        st.cfg.bar.order.reverse();
        let v = items(&st, HERE, &Menu::Gather);
        // A second click where the first one was hits only the question.
        assert!(matches!(v[0].as_ref().unwrap().act, Act::None));
        let does: Vec<_> = v.iter().flatten().filter_map(|i| if let Act::Set(f) = &i.act { Some(f) } else { None }).collect();
        assert_eq!(does.len(), 1);
        let mut c = st.cfg.clone();
        does[0](&mut c);
        assert!(c.bar.places.is_empty(), "also of one that is switched off");
        assert_eq!((&c.bar.rest, &c.bar.order), (&st.cfg.bar.rest, &st.cfg.bar.order));
    }
    #[test]
    fn the_search_forgets_only_after_a_question() {
        let v = items(&super::super::engine::tests::state(), HERE, &Menu::Learned);
        assert!(matches!(v[0].as_ref().unwrap().act, Act::None), "a second click hits nothing");
        assert_eq!(v.iter().flatten().filter(|i| matches!(i.act, Act::ForgetLearned)).count(), 1);
    }
    #[test]
    fn the_tools_of_windows_start_by_their_full_path() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let st = State::new(Default::default(), look);
        let full = |p: &str| p.contains(r":\") && std::path::Path::new(p).exists();
        let v: Vec<Item> = items(&st, HERE, &Menu::System).into_iter().flatten().collect();
        assert_eq!(v.len(), 17, "none of them has got lost");
        for i in &v {
            if let Act::Url(u) = &i.act {
                assert!(["ms-settings:", "shell:::{"].iter().any(|s| u.starts_with(s)) || full(u), "{u}");
            }
        }
        // Rights are asked for only where it says so.
        let admin: Vec<_> = v.iter().filter(|i| matches!(i.act, Act::Admin(_) | Act::Terminal(true))).map(|i| i.label.as_str()).collect();
        assert_eq!(admin, [tr("Terminal (Admin)")]);
        // What a right-click on Start offered before.
        assert!(v.iter().any(|i| matches!(i.act, Act::Open(What::Menu(Menu::Power)))));
    }
    #[test]
    fn the_typeface_in_use_comes_first_and_only_once() {
        let mut st = crate::ui::tests::state();
        st.fonts = ["Arial", "Consolas", "Georgia"].map(String::from).into();
        let mut list = |font: &str| {
            st.cfg.look.font = font.into();
            let all = items(&st, crate::ui::tests::screen(1080.0), &Menu::Fonts);
            let chosen: Vec<_> = all.iter().flatten().filter(|i| i.glyph == g::CHECK).map(|i| i.label.clone()).collect();
            (chosen, all.into_iter().flatten().skip(1).map(|i| i.label).collect::<Vec<_>>())
        };
        assert_eq!(list(""), (vec!["Like Windows".into()], vec!["Arial".into(), "Consolas".into(), "Georgia".into()]));
        assert_eq!(list("georgia"), (vec!["georgia".into()], vec!["georgia".into(), "Arial".into(), "Consolas".into()]));
        assert_eq!(list("Gone").1.len(), 4, "one that is not there any more can be seen and left");
    }
}
