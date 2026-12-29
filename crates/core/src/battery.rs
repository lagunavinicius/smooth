//! Batteries of wireless devices: when to look, and what BatteryHub says about them.
use crate::bluetooth::DeviceKind;
use serde::Deserialize;
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Peripheral {
    pub name: String,
    pub kind: DeviceKind,
    pub percent: Option<u8>,
    /// What a device says that knows no percentage, like “Medium”.
    pub level: String,
    /// More than one battery, like “L 40%, R 80%”.
    pub detail: String,
    pub charging: bool,
    /// Asleep or gone, it keeps the last level known.
    pub live: bool,
}

impl Peripheral {
    /// A level in words comes with a number that is only a guess, so the words win.
    pub fn level_label(&self) -> Option<String> {
        let level = self.level.trim();
        if !level.is_empty() {
            return Some(level.to_string());
        }
        self.percent.map(crate::i18n::percent)
    }
}

/// How long BatteryHub is left alone after an answer, or after none. It has to ask the devices themselves.
pub fn hub_rest(answered: bool) -> Duration {
    Duration::from_secs(if answered { 5 * 60 } else { 60 * 60 })
}
/// When to look again without being told. Windows tells of every change of a Bluetooth device; for a driver that keeps
/// quiet about it there is a rare look while there is a level at all. `hub`: whether BatteryHub answered, if it is there.
pub fn next_look(hub: Option<bool>, any: bool) -> Option<Duration> {
    hub.map(hub_rest).into_iter().chain(any.then_some(Duration::from_secs(10 * 60))).min()
}
/// BatteryHub knows more about a device, but not every device.
pub fn joined(mut hub: Vec<Peripheral>, bluetooth: Vec<Peripheral>) -> Vec<Peripheral> {
    for d in bluetooth {
        if !hub.iter().any(|h| h.name.trim().eq_ignore_ascii_case(d.name.trim())) {
            hub.push(d);
        }
    }
    hub
}

/// Those with a ring on the bar. There is room for three, and what is nearly empty matters most.
pub fn rings(devices: &[Peripheral]) -> Vec<(&Peripheral, u8)> {
    let mut all: Vec<_> = devices.iter().filter(|d| d.live).filter_map(|d| Some((d, d.percent?))).collect();
    while all.len() > 3 {
        let fullest = (0..all.len()).max_by_key(|i| all[*i].1).unwrap_or(0);
        all.remove(fullest);
    }
    all
}

#[derive(Deserialize)]
struct Snapshot {
    version: u32,
    devices: Vec<Reading>,
}

#[derive(Deserialize)]
struct Reading {
    name: String,
    #[serde(default)]
    kind: DeviceKind,
    percent: Option<i64>,
    #[serde(default, alias = "levelText")]
    level: String,
    #[serde(default)]
    detail: String,
    #[serde(default)]
    charging: bool,
    #[serde(default)]
    asleep: bool,
    connected: Option<bool>,
    live: Option<bool>,
}

/// The file it writes while it runs.
pub fn snapshot(json: &[u8]) -> Option<Vec<Peripheral>> {
    let snapshot: Snapshot = serde_json::from_slice(json).ok()?;
    (snapshot.version == 1).then(|| readings(snapshot.devices))
}

/// Its answer to `--json`.
pub fn poll(json: &[u8]) -> Option<Vec<Peripheral>> {
    Some(readings(serde_json::from_slice(json).ok()?))
}

fn readings(devices: Vec<Reading>) -> Vec<Peripheral> {
    devices
        .into_iter()
        .filter_map(|d| {
            let percent = d.percent.and_then(|p| u8::try_from(p).ok()).filter(|p| *p <= 100);
            let live = d.connected.unwrap_or(true) && !d.asleep && (d.live.unwrap_or(true) || (percent.is_none() && d.charging));
            let charging = live && d.charging;
            let detail = if live { d.detail } else { String::new() };
            let level = d.level.trim().to_string();
            if d.name.trim().is_empty() || (percent.is_none() && level.is_empty() && detail.is_empty() && !charging) {
                return None;
            }
            Some(Peripheral { name: d.name, kind: d.kind, percent, level, detail, charging, live })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_looks_where_nothing_can_change_unsaid() {
        let min = |m: u64| Some(Duration::from_secs(m * 60));
        assert_eq!(next_look(None, false), None);
        assert_eq!(next_look(None, true), min(10));
        assert_eq!(next_look(Some(true), true), min(5));
        // One that does not answer is not started over and over.
        assert_eq!(next_look(Some(false), true), min(10));
        assert_eq!(next_look(Some(false), false), min(60));
    }

    #[test]
    fn a_device_both_know_is_listed_once() {
        let d = |name: &str, percent| Peripheral { name: name.into(), percent: Some(percent), live: true, ..Default::default() };
        let all = joined(vec![d("Mouse", 81), d("Earbuds", 40)], vec![d("earbuds ", 50), d("Keyboard", 30)]);
        assert_eq!(all, [d("Mouse", 81), d("Earbuds", 40), d("Keyboard", 30)]);
        assert_eq!(joined(vec![], vec![d("Keyboard", 30)]), [d("Keyboard", 30)]);
    }

    #[test]
    fn three_rings_at_most_and_never_without_the_emptiest() {
        let d = |name: &str, live, percent| Peripheral { name: name.into(), live, percent, ..Default::default() };
        let all = [d("a", true, Some(90)), d("b", true, Some(12)), d("c", true, None), d("d", true, Some(100)), d("e", true, Some(50)), d("f", false, Some(1))];
        assert_eq!(rings(&all).iter().map(|(d, v)| (d.name.as_str(), *v)).collect::<Vec<_>>(), [("a", 90), ("b", 12), ("e", 50)]);
    }

    #[test]
    fn snapshot_keeps_last_known_level_without_live_charging() {
        let json = br#"{"version":1,"devices":[
            {"name":"Mouse","kind":"mouse","percent":81,"connected":true,"live":false,"charging":true},
            {"name":"Controller","percent":-1,"levelText":"Full","live":true},
            {"name":"Headset","percent":-1,"live":false,"charging":true}
        ]}"#;
        let devices = snapshot(json).unwrap();
        assert_eq!(devices[0], Peripheral { name: "Mouse".into(), kind: DeviceKind::Mouse, percent: Some(81), ..Default::default() });
        assert_eq!(devices[1].level, "Full");
        assert!(devices[1].live);
        assert!(devices[2].charging && devices[2].percent.is_none());
        assert!(snapshot(br#"{"version":2,"devices":[]}"#).is_none());
    }

    #[test]
    fn one_shot_keeps_low_and_multi_battery_readings() {
        let json = br#"[
            {"name":"Earbuds","kind":"headset","percent":0,"detail":"L 0%, R 82%","charging":true,"connected":true},
            {"name":"Unreported","percent":255},
            {"name":"Charging only","percent":-1,"charging":true},
            {"name":"Sleeping","kind":"future-device","percent":53,"asleep":true}
        ]"#;
        let devices = poll(json).unwrap();
        assert_eq!(devices.len(), 3);
        assert_eq!(devices[0].percent, Some(0));
        assert_eq!(devices[0].kind, DeviceKind::Headphones);
        assert_eq!(devices[0].detail, "L 0%, R 82%");
        assert!(devices[0].charging);
        assert!(devices[1].charging && devices[1].percent.is_none());
        assert!(!devices[2].live);
        assert_eq!(devices[2].kind, DeviceKind::Other);
        assert!(poll(b"[]").unwrap().is_empty());
        assert!(poll(b"bad JSON").is_none());
    }

    #[test]
    fn level_label_prefers_nonempty_text_over_illustrative_percent() {
        let medium = Peripheral { name: "Xbox".into(), kind: DeviceKind::Gamepad, percent: Some(60), level: "Medium".into(), live: true, ..Default::default() };
        let empty = Peripheral { name: "Xbox".into(), kind: DeviceKind::Gamepad, percent: Some(5), level: "Empty".into(), live: true, ..Default::default() };
        let numeric = Peripheral { name: "Mouse".into(), kind: DeviceKind::Mouse, percent: Some(81), level: "   ".into(), live: true, ..Default::default() };
        let detail_only = Peripheral { name: "Earbuds".into(), kind: DeviceKind::Headphones, detail: "L 40%, R 80%".into(), live: true, ..Default::default() };
        assert_eq!(medium.level_label().as_deref(), Some("Medium"));
        assert_eq!(empty.level_label().as_deref(), Some("Empty"));
        assert_eq!(numeric.level_label().as_deref(), Some("81%"));
        assert_eq!(detail_only.level_label(), None);

        let devices = poll(br#"[{"name":"Blank","percent":-1,"levelText":"   "},{"name":"Trimmed","percent":60,"levelText":" Medium "}]"#).unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].level, "Medium");
        assert_eq!(devices[0].percent, Some(60));
    }
}
