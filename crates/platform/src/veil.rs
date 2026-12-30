//! Keeps the Start menu of Windows from being seen when it opens although the key is ours, for as long as it takes to close it
//! (`start` in the shell). Its search gets the keyboard some 35 ms before the window of Start is there. That is long enough to make
//! the window see-through, and it only is so until it has gone.
use crate::taskbar::{clear, solid};
use crate::util::{file_stem, process_path};
use crate::wins::{class, foreground, pid, start_host};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// It takes a quarter of a second. After this something went wrong, and what has the keyboard has to be seen.
const LONGEST: Duration = Duration::from_secs(1);

/// Theirs is closed whenever it opens, so nobody has to see it.
static ON: AtomicBool = AtomicBool::new(false);
static TO: OnceLock<Sender<Said>> = OnceLock::new();

#[derive(Clone, Copy, Debug, PartialEq)]
enum Said {
    /// Their Start or their search came to the front.
    Came,
    /// The window of their Start is gone.
    Gone,
    /// `ON` is different.
    Look,
}

const CORE: &str = "Windows.UI.Core.CoreWindow";
/// The window of Start itself. Its search has a process of its own, and is left alone.
fn is_start(h: HWND) -> bool {
    class(h) == CORE && process_path(pid(h)).is_some_and(|p| file_stem(&p).eq_ignore_ascii_case("StartMenuExperienceHost"))
}
fn all() -> Vec<HWND> {
    let (name, mut v, mut last) = (HSTRING::from(CORE), vec![], None);
    while let Ok(h) = unsafe { FindWindowExW(None, last, &name, None) } {
        if is_start(h) {
            v.push(h);
        }
        last = Some(h);
    }
    v
}

/// Whether theirs is unwanted. The first time it starts a thread, which costs nothing while nothing happens.
pub fn replace(on: bool) {
    if ON.swap(on, SeqCst) == on {
        return;
    }
    // A thread of its own, because whoever changes a window of another program waits for that program.
    let to = TO.get_or_init(|| {
        let (tx, rx) = channel();
        crate::util::thread("veil", move || run(&rx, |hide| all().into_iter().for_each(|h| if hide { clear(h) } else { solid(h) })));
        tx
    });
    let _ = to.send(Said::Look);
}
/// As Windows made it. Safe to call at any time, from any process.
pub fn restore() {
    all().into_iter().for_each(solid);
}
fn tell(what: Said) {
    if let Some(to) = TO.get() {
        let _ = to.send(what);
    }
}
/// A window came to the front.
pub(crate) fn front(h: HWND) {
    if ON.load(SeqCst) && class(h) == CORE && start_host(h.0 as isize) {
        tell(Said::Came);
    }
}
/// A window was cloaked.
pub(crate) fn cloaked(h: HWND) {
    if ON.load(SeqCst) && is_start(h) {
        tell(Said::Gone);
    }
}

/// What to do with the window, `true` to hide it, and when it is to be seen again at the latest. `said` is `None` once that time has
/// come, and `front` says whether theirs has the keyboard.
fn step(on: bool, said: Option<Said>, until: Option<Instant>, front: bool, now: Instant) -> (Option<bool>, Option<Instant>) {
    match said {
        Some(Said::Came) if on => (Some(true), Some(now + LONGEST)),
        // It was opened again before it was gone.
        Some(Said::Gone) if on && front => (None, until),
        Some(Said::Look) if on => (None, until),
        _ => (Some(false), None),
    }
}
fn run(rx: &Receiver<Said>, hide: impl Fn(bool)) {
    let mut until: Option<Instant> = None;
    loop {
        let said = match until {
            Some(t) => rx.recv_timeout(t.saturating_duration_since(Instant::now())),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        if said == Err(RecvTimeoutError::Disconnected) {
            return hide(false);
        }
        let what;
        (what, until) = step(ON.load(SeqCst), said.ok(), until, start_host(foreground()), Instant::now());
        if let Some(what) = what {
            hide(what);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theirs_is_hidden_while_it_is_replaced_and_seen_again_in_every_other_case() {
        let now = Instant::now();
        let until = Some(now + LONGEST);
        assert_eq!(step(true, Some(Said::Came), None, true, now), (Some(true), until));
        // Gone, whoever has the keyboard then, and also when nobody ever said so.
        assert_eq!(step(true, Some(Said::Gone), until, false, now), (Some(false), None));
        assert_eq!(step(true, None, until, true, now), (Some(false), None));
        // The key was pressed twice: the first one goes while the second one comes. The time goes on.
        assert_eq!(step(true, Some(Said::Gone), until, true, now), (None, until));
        assert_eq!(step(true, Some(Said::Look), until, true, now), (None, until));
        // The key belongs to Windows again.
        for said in [Some(Said::Came), Some(Said::Gone), Some(Said::Look), None] {
            assert_eq!(step(false, said, until, true, now), (Some(false), None), "{said:?}");
        }
    }
    #[test]
    fn it_does_not_stay_hidden_when_nobody_says_that_it_is_gone() {
        let (tx, rx) = channel();
        let (did, done) = channel();
        ON.store(true, SeqCst);
        std::thread::spawn(move || run(&rx, |hide| did.send((hide, Instant::now())).unwrap()));
        tx.send(Said::Came).unwrap();
        let (hidden, since) = done.recv_timeout(Duration::from_secs(5)).unwrap();
        let (seen, when) = done.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(hidden && !seen, "first the one, then the other");
        assert!(when - since > LONGEST / 2 && when - since < 3 * LONGEST);
        // The program ends in between.
        tx.send(Said::Came).unwrap();
        assert!(done.recv_timeout(Duration::from_secs(5)).unwrap().0);
        drop(tx);
        assert!(!done.recv_timeout(LONGEST / 2).unwrap().0);
        ON.store(false, SeqCst);
    }
    #[test]
    #[ignore = "opens the Start menu of Windows for a moment"]
    fn theirs_is_see_through_before_it_is_there() {
        use crate::{taskbar, wins};
        struct Back;
        impl Drop for Back {
            fn drop(&mut self) {
                if wins::start_open() {
                    taskbar::close_start();
                }
                restore();
            }
        }
        let _back = Back;
        let layered = |h: HWND| {
            let (mut a, mut how) = (255, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
            unsafe { GetLayeredWindowAttributes(h, None, Some(&mut a), Some(&mut how)) }.ok().map(|_| a)
        };
        let style = |h: HWND| unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) };
        let h = *all().first().expect("a Start menu");
        let before = style(h);
        assert!(!wins::start_open() && layered(h).is_none());
        replace(true);
        wins::watch(std::sync::Arc::new(|_| {}));
        std::thread::sleep(Duration::from_millis(500));
        let since = Instant::now();
        taskbar::close_start();
        let (mut hidden, mut there, mut gone, mut closed) = (None, None, None, false);
        while since.elapsed() < Duration::from_millis(2500) && gone.is_none() {
            let (a, cloaked, t) = (layered(h), wins::is_cloaked(h), since.elapsed());
            if a == Some(0) {
                hidden.get_or_insert(t);
            }
            if !cloaked && there.is_none() {
                there = Some((t, a));
            } else if cloaked && there.is_some() {
                gone = Some(t);
            }
            // Smooth does this, if it is running.
            if !closed && t > Duration::from_millis(400) && wins::start_open() {
                taskbar::close_start();
                closed = true;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(Duration::from_millis(100));
        println!("see-through after {hidden:?}, there after {there:?}, gone after {gone:?}");
        assert_eq!(there.expect("it opens").1, Some(0));
        assert!(gone.is_some() && style(h) == before && layered(h).is_none(), "as it was");
        replace(false);
    }
}
