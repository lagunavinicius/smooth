//! Wallpaper Engine: whether it is there, what it has, and telling it what to show, all through its own
//! command line and files. Nothing in its folder is written. Every call here reads the disk or looks through
//! the processes, so it belongs on a worker thread.
use crate::apps::steam_libs;
use crate::util::{process_path, reg_text, text};
use crate::{wins, Post};
use smooth_core::wallpaper_engine as core;
pub use smooth_core::wallpaper_engine::Wallpaper;
use std::io::Read;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use windows::core::HSTRING;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::*;

/// The error of starting a program that is set to run as administrator.
const ELEVATION_REQUIRED: i32 = 740;
/// The longest a start is waited for.
const START_MS: u32 = 15_000;

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Missing,
    Closed,
    Running,
    /// Running as administrator while we do not: it shows its wallpapers, but takes no orders from us.
    Elevated,
}

/// How an order went.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Done {
    /// Handed over. Wallpaper Engine does not answer; `watch` tells when a wallpaper has changed.
    Sent,
    Missing,
    NotRunning,
    Elevated,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Control {
    Pause,
    Play,
    /// The next one of the playlist, on the screen with this number or on all of them.
    Next(Option<u32>),
}

/// The program of Wallpaper Engine in this session, the 64-bit one first.
fn process() -> Option<(u32, PathBuf)> {
    let mut found: Vec<(usize, u32)> = vec![];
    let mut ours = 0;
    unsafe {
        let _ = ProcessIdToSessionId(std::process::id(), &mut ours);
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            let name = text(&e.szExeFile);
            let mut session = 0;
            if let Some(rank) = core::EXES.iter().position(|x| name.eq_ignore_ascii_case(x)) {
                if ProcessIdToSessionId(e.th32ProcessID, &mut session).is_ok() && session == ours {
                    found.push((rank, e.th32ProcessID));
                }
            }
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    found.sort_unstable();
    found.into_iter().find_map(|(_, pid)| Some((pid, PathBuf::from(process_path(pid)?))).filter(|(_, p)| core::is_engine(p)))
}

fn out_of_reach(pid: u32) -> bool {
    wins::elevated(pid) && !wins::elevated(std::process::id())
}

/// Its program on the disk, for when it is not running.
fn installed() -> Option<PathBuf> {
    let noted = reg_text(HKEY_CURRENT_USER, r"Software\WallpaperEngine", "installPath").map(PathBuf::from);
    let noted = noted.into_iter().flat_map(|p| if p.is_dir() { core::EXES.map(|e| p.join(e)).to_vec() } else { vec![p] });
    let usual = steam_libs().into_iter().flat_map(|l| core::EXES.map(|e| l.join(r"steamapps\common\wallpaper_engine").join(e)));
    noted.chain(usual).find(|p| p.is_absolute() && core::is_engine(p) && p.is_file())
}

fn program() -> Option<PathBuf> {
    process().map(|p| p.1).or_else(installed)
}

pub fn state() -> State {
    match process() {
        Some((pid, _)) if out_of_reach(pid) => State::Elevated,
        Some(_) => State::Running,
        None if installed().is_some() => State::Closed,
        None => State::Missing,
    }
}

fn read(path: &Path, max: u64) -> Option<String> {
    let mut s = String::new();
    std::fs::File::open(path).ok()?.take(max + 1).read_to_string(&mut s).ok()?;
    (s.len() as u64 <= max).then_some(s)
}

fn config(install: &Path, user: &str) -> Option<core::Config> {
    core::config(&read(&install.join("config.json"), core::MAX_CONFIG)?, user, install)
}

fn user() -> String {
    std::env::var("USERNAME").unwrap_or_default()
}

/// Every wallpaper on this computer: the ones shown first, then the recent ones, then the rest by title.
/// Opens a file for each, so with hundreds it takes a while the first time.
pub fn list() -> Vec<Wallpaper> {
    let Some(install) = program().and_then(|exe| exe.parent().map(Path::to_path_buf)) else { return vec![] };
    let mut roots = vec![install.join(r"projects\myprojects"), install.join(r"projects\defaultprojects")];
    roots.extend(steam_libs().into_iter().map(|l| l.join(r"steamapps\workshop\content").join(core::APP_ID)));
    let mut out: Vec<Wallpaper> = vec![];
    let mut seen = std::collections::HashSet::new();
    for dir in roots.into_iter().flat_map(|r| std::fs::read_dir(r).into_iter().flatten().flatten()).map(|e| e.path()) {
        if !seen.insert(core::key(&dir)) {
            continue;
        }
        let file = dir.join("project.json");
        let Some(p) = read(&file, core::MAX_PROJECT).and_then(|j| core::project(&j, &dir, Path::is_file)) else { continue };
        let title = p.title.unwrap_or_else(|| dir.file_name().unwrap_or_default().to_string_lossy().into_owned());
        out.push(Wallpaper { project: file, title, preview: p.preview, active: false, screens: vec![], recent: None });
    }
    core::arrange(&mut out, &config(&install, &user()).unwrap_or_default());
    out
}

/// Arguments go one by one to the program itself, never through a shell.
fn start(exe: &Path, args: &[&str]) -> Result<std::process::Child, Done> {
    let mut c = Command::new(exe);
    c.args(args);
    if let Some(dir) = exe.parent() {
        c.current_dir(dir);
    }
    c.spawn().map_err(|e| if e.raw_os_error() == Some(ELEVATION_REQUIRED) { Done::Elevated } else { Done::Failed })
}

fn order(exe: &Path, args: &[&str], screen: Option<u32>) -> Done {
    let number = screen.map(|n| n.to_string());
    let mut all = vec!["-control"];
    all.extend(args);
    if let Some(n) = &number {
        all.extend(["-monitor", n]);
    }
    start(exe, &all).map_or_else(|why| why, |_| Done::Sent)
}

/// Start it, unless it runs, and wait until it listens, for up to 15 s or as long as `wanted`.
pub fn start_up(wanted: impl Fn() -> bool) -> Done {
    if process().is_none() {
        let Some(exe) = installed() else { return Done::Missing };
        match start(&exe, &[]) {
            // Returns as soon as the new program waits for messages.
            Ok(child) => unsafe { WaitForInputIdle(HANDLE(child.as_raw_handle()), START_MS) },
            Err(why) => return why,
        };
    }
    // Steam may start it once more, and then there is none for a moment.
    let since = std::time::Instant::now();
    loop {
        match process() {
            Some((pid, _)) if out_of_reach(pid) => return Done::Elevated,
            Some(_) => return Done::Sent,
            // It was started, and nobody waits for the rest.
            None if !wanted() => return Done::Sent,
            None if since.elapsed().as_millis() >= START_MS as u128 => return Done::Failed,
            None => std::thread::sleep(std::time::Duration::from_millis(250)),
        }
    }
}

/// The copy that can be told something.
fn listening() -> Result<PathBuf, Done> {
    match process() {
        Some((pid, _)) if out_of_reach(pid) => Err(Done::Elevated),
        Some((_, exe)) => Ok(exe),
        None if installed().is_some() => Err(Done::NotRunning),
        None => Err(Done::Missing),
    }
}

/// Show a wallpaper from `list`, on one screen, or where Wallpaper Engine puts it. Does not start it.
pub fn set(project: &Path, screen: Option<u32>) -> Done {
    let Ok(file) = std::fs::canonicalize(project) else { return Done::Failed };
    if !file.file_name().is_some_and(|n| n.eq_ignore_ascii_case("project.json")) {
        return Done::Failed;
    }
    match listening() {
        Ok(exe) => order(&exe, &["openWallpaper", "-file", &core::argument(&file.to_string_lossy())], screen),
        Err(why) => why,
    }
}

/// Pause, play or next. Does not start Wallpaper Engine.
pub fn control(what: Control) -> Done {
    let exe = match listening() {
        Ok(exe) => exe,
        Err(why) => return why,
    };
    match what {
        Control::Pause => order(&exe, &["pause"], None),
        Control::Play => order(&exe, &["play"], None),
        Control::Next(screen) => order(&exe, &["nextWallpaper"], screen),
    }
}

/// Start it, or start it again, which brings up its window.
pub fn open() -> Done {
    let exe = match process() {
        Some((pid, _)) if out_of_reach(pid) => return Done::Elevated,
        Some((_, exe)) => exe,
        None => match installed() {
            Some(exe) => exe,
            None => return Done::Missing,
        },
    };
    start(&exe, &[]).map_or_else(|why| why, |_| Done::Sent)
}

struct Event(isize);
impl Event {
    fn handle(&self) -> HANDLE {
        HANDLE(self.0 as _)
    }
}
impl Drop for Event {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle());
        }
    }
}

/// Watching lasts as long as this does.
pub struct Watch(Arc<Event>);
impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            let _ = SetEvent(self.0.handle());
        }
    }
}

/// Calls `post` whenever another wallpaper is shown, and sleeps in between. `None` without Wallpaper Engine.
pub fn watch(post: Post<()>) -> Option<Watch> {
    watch_in(program()?.parent()?.to_path_buf(), user(), post)
}

fn watch_in(install: PathBuf, user: String, post: Post<()>) -> Option<Watch> {
    let stop = Arc::new(Event(unsafe { CreateEventW(None, true, false, None) }.ok()?.0 as isize));
    let what = FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_SIZE;
    let change = unsafe { FindFirstChangeNotificationW(&HSTRING::from(install.as_os_str()), false, what) }.ok()?.0 as isize;
    let selected = move || config(&install, &user).map(|c| c.selected);
    let mut last = selected();
    let ours = stop.clone();
    crate::util::thread("we-watch", move || {
        let (stop, change) = (ours.handle(), HANDLE(change as _));
        loop {
            if unsafe { WaitForMultipleObjects(&[stop, change], false, INFINITE) }.0 != WAIT_OBJECT_0.0 + 1 {
                break;
            }
            // Writing a file is several changes. Asked for the next one before reading, so none gets lost.
            if unsafe { WaitForSingleObject(stop, 200) } != WAIT_TIMEOUT || unsafe { FindNextChangeNotification(change) }.is_err() {
                break;
            }
            // Half written, it says nothing; the rest of the writing is a change of its own.
            let now = selected();
            if now.is_some() && now != last {
                last = now;
                post(());
            }
        }
        unsafe {
            let _ = FindCloseChangeNotification(change);
        }
    });
    Some(Watch(stop))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, RecvTimeoutError};
    use std::time::{Duration, Instant};

    fn shows(n: u32, volume: u32) -> String {
        format!(r#"{{"Ada":{{"general":{{"volume":{volume},"wallpaperconfig":{{"selectedwallpapers":{{"Monitor0":{{"file":"C:/ws/{n}/scene.pkg"}}}}}}}}}}}}"#)
    }

    #[test]
    fn watching_tells_of_another_wallpaper_and_ends_when_dropped() {
        let dir = std::env::temp_dir().join(format!("smooth-we-watch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("config.json");
        std::fs::write(&file, shows(1, 1)).unwrap();
        let (tx, rx) = channel();
        let watch = watch_in(
            dir.clone(),
            "Ada".into(),
            Arc::new(move |()| {
                let _ = tx.send(());
            }),
        )
        .unwrap();
        let quiet = || rx.recv_timeout(Duration::from_millis(600)) == Err(RecvTimeoutError::Timeout);
        std::fs::write(&file, shows(1, 2)).unwrap();
        assert!(quiet(), "other settings are of no interest");
        std::fs::write(&file, &shows(2, 2)[..40]).unwrap();
        assert!(quiet(), "half written");
        std::fs::write(&file, shows(2, 2)).unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(3)).is_ok());
        drop(watch);
        // The thread has the only sender, so this is how its end shows.
        assert_eq!(rx.recv_timeout(Duration::from_secs(3)), Err(RecvTimeoutError::Disconnected));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "reads the Wallpaper Engine of this computer"]
    fn reads_the_installation_here() {
        let t = Instant::now();
        let s = state();
        println!("state {s:?} in {:?}", t.elapsed());
        for _ in 0..2 {
            let t = Instant::now();
            let all = list();
            let count = |f: fn(&Wallpaper) -> bool| all.iter().filter(|w| f(w)).count();
            println!("{} wallpapers, {} with a preview, {} shown, {} recent, in {:?}", all.len(), count(|w| w.preview.is_some()), count(|w| w.active), count(|w| w.recent.is_some()), t.elapsed());
        }
    }
}
