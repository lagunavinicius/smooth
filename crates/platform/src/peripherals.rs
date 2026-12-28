//! Batteries of wireless devices. Windows knows those of Bluetooth devices. Those behind a receiver of their own speak
//! the language of their maker, and we never talk to a device ourselves: BatteryHub knows them, where it is installed.
use crate::{net, util, Post};
use smooth_core::battery::{self, Peripheral};
use std::fs::File;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

const MAX_BYTES: u64 = 1024 * 1024;
const FRESH: Duration = Duration::from_secs(5 * 60);
const PATIENCE: Duration = Duration::from_secs(20);
/// One device that comes or goes is many changes in a row.
const SETTLE: Duration = Duration::from_secs(1);

pub enum Cmd {
    /// Whether anybody can see the readings. While nobody can, nothing is asked and nothing is listened to.
    Show(bool),
    Changed,
}

/// The program, only from where its own installer says it is.
fn installed() -> Option<PathBuf> {
    const ENTRY: &str = r"Microsoft\Windows\CurrentVersion\Uninstall\{7E0B5C2A-3F4D-4C8E-9B61-2D5A8F1C4E93}_is1";
    [(HKEY_LOCAL_MACHINE, r"SOFTWARE\"), (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\"), (HKEY_CURRENT_USER, r"SOFTWARE\")]
        .into_iter()
        .filter_map(|(root, key)| util::reg_text(root, &format!("{key}{ENTRY}"), "InstallLocation"))
        .map(|dir| PathBuf::from(dir).join("BatteryHub.exe"))
        .find(|exe| exe.is_absolute() && exe.is_file())
}

fn limited(from: impl Read) -> Option<Vec<u8>> {
    let mut b = vec![];
    from.take(MAX_BYTES + 1).read_to_end(&mut b).ok()?;
    (b.len() as u64 <= MAX_BYTES).then_some(b)
}

/// What a program writes, unless it takes too long or writes too much. Then it is ended.
fn output(mut c: Command, patience: Duration) -> Option<Vec<u8>> {
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn().ok()?;
    let out = child.stdout.take()?;
    let (tx, rx) = channel();
    util::thread("program output", move || {
        let _ = tx.send(limited(out));
    });
    let b = rx.recv_timeout(patience).ok().flatten();
    if b.is_none() {
        let _ = child.kill();
    }
    b
}

/// BatteryHub writes down what it knows while it runs. Otherwise it is started for one answer.
fn hub(exe: PathBuf) -> Option<Vec<Peripheral>> {
    let written = || {
        let f = File::open(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"WirelessBattery\status.json")).ok()?;
        let age = f.metadata().ok()?.modified().ok()?.elapsed().ok()?;
        battery::snapshot(&limited(f).filter(|_| age <= FRESH)?)
    };
    written().or_else(|| {
        let mut c = Command::new(exe);
        c.arg("--json");
        battery::poll(&output(c, PATIENCE)?)
    })
}

fn bluetooth() -> Vec<Peripheral> {
    if !net::bluetooth_on() {
        return vec![];
    }
    net::paired().into_iter().filter_map(|d| Some(Peripheral { name: d.name, kind: d.kind, percent: Some(d.battery?), live: true, ..Default::default() })).collect()
}

pub fn start(post: Post<Vec<Peripheral>>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    util::thread("device batteries", move || {
        let mut watch = None;
        let mut next: Option<Instant> = None;
        // What BatteryHub said, and when.
        let mut asked: Option<(Instant, Option<Vec<Peripheral>>)> = None;
        loop {
            let cmd = match next {
                Some(t) => rx.recv_timeout(t.saturating_duration_since(Instant::now())),
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match cmd {
                Ok(Cmd::Show(on)) => {
                    let own = own.clone();
                    watch = on.then(|| {
                        net::watch_devices(move || {
                            let _ = own.send(Cmd::Changed);
                        })
                    });
                    next = on.then(Instant::now);
                }
                // One that was on its way when the watching ended is of no use.
                Ok(Cmd::Changed) if watch.is_none() => {}
                Ok(Cmd::Changed) => {
                    let soon = Instant::now() + SETTLE;
                    next = Some(next.map_or(soon, |t| t.min(soon)));
                }
                Err(RecvTimeoutError::Timeout) => {
                    match installed() {
                        None => asked = None,
                        Some(exe) => {
                            if asked.as_ref().is_none_or(|(at, said)| at.elapsed() >= battery::hub_rest(said.is_some())) {
                                let said = hub(exe);
                                asked = Some((Instant::now(), said));
                            }
                        }
                    }
                    let said = asked.as_ref().map(|(_, said)| said);
                    let devices = battery::joined(said.cloned().flatten().unwrap_or_default(), bluetooth());
                    next = battery::next_look(said.map(|s| s.is_some()), !devices.is_empty()).map(|d| Instant::now() + d);
                    post(devices);
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_has_so_much_time_and_room_for_its_answer() {
        let cmd = |line: &str| {
            let mut c = Command::new(PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\cmd.exe"));
            c.args(["/d", "/c", line]);
            c
        };
        assert_eq!(output(cmd("echo []"), PATIENCE).as_deref(), Some(b"[]\r\n".as_slice()));
        let before = Instant::now();
        assert_eq!(output(cmd("pause"), Duration::ZERO), None);
        assert!(before.elapsed() < PATIENCE);
        assert_eq!(limited(std::io::repeat(b' ')), None);
        assert_eq!(limited(&vec![b' '; MAX_BYTES as usize][..]).map(|b| b.len() as u64), Some(MAX_BYTES));
    }
}
