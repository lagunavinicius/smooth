#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod acts;
mod app;
mod arranging;
mod ask;
mod clips;
mod drop;
mod engine;
mod guard;
mod icons;
mod input;
mod install;
mod jobs;
mod layout;
mod lyrics;
mod overlay;
mod pick;
mod render;
mod search;
mod spotify;
mod start;
mod state;
mod surface;
mod take;
mod ui;
mod uia;
mod update;
mod views;
mod win;

use smooth_platform::{keys, taskbar, tray, util, veil};
use std::time::{Duration, Instant};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::UI::HiDpi::*;

const HELP: &str = "smooth [option]
  (nothing)     start, or open the settings of the running copy
  --try         start beside the Windows taskbar: nothing is hidden, no keys are taken
  --quit        end the running copy
  --restore     bring the Windows taskbar back
  --install     copy to your programs, with a shortcut
  --uninstall   remove that copy
  --version";

/// How long to wait for Explorer where there is nothing else to do.
const PATIENCE: Duration = Duration::from_secs(2);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map_or("", |s| s.as_str());
    let first = arg(0);
    if matches!(first, "--render" | "--help" | "-h" | "/?" | "--version") {
        // A program without a console can still write to the one it was started from.
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
    let end = |r: windows::core::Result<()>| {
        if let Err(e) = r {
            install::failed(&e);
            std::process::exit(1);
        }
    };
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    smooth_core::i18n::set_language(util::system_look().language);
    match first {
        "" | "--try" => run(first == "--try"),
        "--render" => {
            if let Err(e) = render::run(&args[1..]) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        "--guard" => guard::detach(arg(1).parse().unwrap_or(0)),
        "--watch" => guard::watch(arg(1).parse().unwrap_or(0)),
        "--handover" => update::hand_over(arg(1).parse().unwrap_or(0), arg(2), &args[3.min(args.len())..]),
        "--restore" => guard::give_back(),
        "--quit" => {
            // Come back only when it is gone, so that whatever follows can start a new one.
            if let Some(pid) = win::call(win::Call::Quit) {
                guard::ended(pid, Duration::from_secs(10));
            }
        }
        "--install" => end(install::install()),
        "--uninstall" => end(install::uninstall()),
        "--claude-statusline" => install::claude_line(),
        "--version" => println!("{} {}", smooth_core::APP, env!("CARGO_PKG_VERSION")),
        "--help" | "-h" | "/?" => println!("{HELP}"),
        other => {
            eprintln!("unknown option: {other}\n{HELP}");
            std::process::exit(2);
        }
    }
}

fn run(trial: bool) {
    let since = Instant::now();
    while !guard::alone() {
        // One that is about to end no longer answers. Then this one takes its place.
        if win::call(win::Call::Show).is_some() || since.elapsed() > Duration::from_secs(5) {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let var = |k: &str| std::env::var(k).ok();
    let screens = var("SMOOTH_SCREEN").map_or(0, |s| s.split(',').filter_map(|n| n.trim().parse::<u32>().ok()).filter(|n| *n < 32).fold(0, |bits, n| bits | 1 << n));
    let how = app::Run { trial, hands_off: var("SMOOTH_TEST").is_some(), screens };
    // A copy that did not end properly may have left the taskbar hidden. A trial puts it back too, because the guard of that copy
    // leaves as soon as it sees another one.
    taskbar::give_back(PATIENCE);
    // The same for their Start, but nobody waits for that.
    util::thread("veil", veil::restore);
    if !trial {
        guard::start();
        if !how.hands_off {
            install::mend_autostart();
        }
    }
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        let text = format!("{} {}\n{p}\n{}\n", smooth_core::APP, env!("CARGO_PKG_VERSION"), std::backtrace::Backtrace::force_capture());
        let _ = std::fs::write(util::data_dir().join("crash.txt"), text);
        before(p);
        thread_local!(static AGAIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
        if ends_all(std::thread::current().name(), AGAIN.replace(true)) {
            panicked()
        }
    }));
    match std::panic::catch_unwind(|| app::start(how)) {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            taskbar::give_back(PATIENCE);
            install::failed(&e);
            std::process::exit(1);
        }
        Err(_) => panicked(),
    }
}

/// Whether a panic ends the program where it stands. Otherwise it goes back up the stack, which closes and frees what the thread
/// had: our own threads have names, and each does one thing. That one stops then, the rest goes on.
fn ends_all(thread: Option<&str>, again: bool) -> bool {
    // Without the icons or the keys nothing would be left of the bar that is hidden. One of the threads of Windows has no name, and
    // the second panic is about the first not getting any further, because Windows is waiting for an answer.
    again || thread.is_none_or(|n| [tray::NAME, keys::NAME].contains(&n))
}
/// The end after a panic. Nothing that was to be written is lost, and the guard starts another one.
fn panicked() -> ! {
    smooth_core::store::finish_writing();
    taskbar::give_back(PATIENCE);
    util::end_process(guard::PANIC)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_panic_ends_the_program_only_where_nothing_would_be_left() {
        for name in ["main", "weather", "spotify", "writer", "taskbar"] {
            assert!(!ends_all(Some(name), false) && ends_all(Some(name), true), "{name}");
        }
        assert!([Some("tray"), Some("keys"), None].iter().all(|n| ends_all(*n, false)));
        // Everything above relies on it.
        assert!(!include_str!("../../../Cargo.toml").contains("panic = \"abort\""));
    }
    #[test]
    fn a_thread_that_panics_leaves_its_doors_closed() {
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = door.local_addr().unwrap();
        let (to, news) = std::sync::mpsc::channel::<()>();
        util::thread("weather", move || {
            let _held = (door, to);
            panic!("a test");
        });
        // Whoever waits for it hears that it is gone, and the port is free.
        assert!(news.recv_timeout(Duration::from_secs(10)).is_err_and(|e| e == std::sync::mpsc::RecvTimeoutError::Disconnected));
        assert!(std::net::TcpListener::bind(at).is_ok());
    }
}
