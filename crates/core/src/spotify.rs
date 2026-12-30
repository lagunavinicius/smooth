//! A Spotify account of the user's own: what is asked, what the answers mean, and what the browser
//! brings back from the sign-in. Nothing here sends anything; `platform/spotify.rs` does.
use crate::search::encode;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

const API: &str = "https://api.spotify.com/v1";
const ACCOUNTS: &str = "https://accounts.spotify.com";
/// Where the browser comes back to. The user registers it with a port, but any port is let through.
const BACK: &str = "/callback";
/// The address the user has to register for the app. It is told in the settings, to be copied.
pub const REDIRECT: &str = "http://127.0.0.1:8000/callback";
/// Where the user registers it.
pub const DASHBOARD: &str = "https://developer.spotify.com/dashboard";
/// Seeing and changing what is liked, seeing the player with its queue and devices, moving it.
const SCOPES: &str = "user-library-read user-library-modify user-read-playback-state user-modify-playback-state";

/// Something nobody may read in a log or a panic. It has to be asked for by name.
#[derive(Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);
impl Secret {
    pub fn new(s: impl Into<String>) -> Secret {
        Secret(s.into())
    }
    pub fn show(&self) -> &str {
        &self.0
    }
    /// Takes as long for a near miss as for a wild guess.
    pub fn is(&self, other: &str) -> bool {
        self.0.len() == other.len() && self.0.bytes().zip(other.bytes()).fold(0, |d, (a, b)| d | (a ^ b)) == 0
    }
    /// Whether it can be part of a header or a form without becoming something else there.
    fn plain(&self) -> bool {
        (1..=8192).contains(&self.0.len()) && self.0.bytes().all(|b| b.is_ascii_graphic())
    }
}
impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Secret")
    }
}

/// What Spotify calls the app the user has registered. It is not a secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientId(String);
impl ClientId {
    pub fn parse(s: &str) -> Option<ClientId> {
        let s = s.trim();
        (s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())).then(|| ClientId(s.to_ascii_lowercase()))
    }
    pub fn text(&self) -> &str {
        &self.0
    }
}

/// Everything that can go wrong, for the interface to put into words. None of it carries a text of Spotify's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// Nobody has signed in.
    SignedOut,
    /// The sign-in was taken back or has run out. It takes a new one.
    Ended,
    /// The user said no on Spotify's page.
    Declined,
    Cancelled,
    /// Nobody came back from the browser in time.
    TooLate,
    NoBrowser,
    /// Windows gave no port, no random numbers or no encryption, or the file could not be written.
    Local,
    /// Spotify does not know this Client ID.
    BadClient,
    Offline,
    /// Spotify has a problem of its own.
    Theirs,
    /// Not without Premium, or this account may not use this app.
    Forbidden,
    /// The device is gone.
    NotFound,
    /// Too many requests at once. Seconds until the next one may be sent.
    Busy(u64),
    /// What the account may ask for is used up, for this kind of request. Seconds as above, often many.
    Quota(u64),
    /// Spotify plays nothing that could be liked.
    Nothing,
    /// Spotify plays something else than Windows says.
    OtherSong,
    /// An answer that makes no sense.
    Unclear,
}

/// What a request is about. Quotas are counted by groups like these, but which ones is not published.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Tokens,
    Playing,
    Library,
    Queue,
    Devices,
    Player,
}

/// One request. The addresses are all written down here: none is ever taken from an answer.
pub struct Ask {
    pub place: Place,
    pub method: &'static str,
    pub url: String,
    pub body: String,
}
impl fmt::Debug for Ask {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Ask({:?})", self.place)
    }
}
impl Ask {
    fn api(place: Place, method: &'static str, path: &str) -> Ask {
        Ask { place, method, url: format!("{API}{path}"), body: String::new() }
    }
    fn library(method: &'static str, path: &str, song: &SongId) -> Ask {
        Ask::api(Place::Library, method, &format!("/me/library{path}?uris={}", encode(&format!("spotify:track:{}", song.0))))
    }
    fn tokens(fields: &[(&str, &str)]) -> Ask {
        Ask { place: Place::Tokens, method: "POST", url: format!("{ACCOUNTS}/api/token"), body: form(fields) }
    }
    pub fn playing() -> Ask {
        Ask::api(Place::Playing, "GET", "/me/player/currently-playing?additional_types=track,episode")
    }
    pub fn queue() -> Ask {
        Ask::api(Place::Queue, "GET", "/me/player/queue")
    }
    pub fn devices() -> Ask {
        Ask::api(Place::Devices, "GET", "/me/player/devices")
    }
    /// What plays goes on there, what is paused stays paused: without `play` Spotify keeps it as it is. It takes one device.
    pub fn move_to(device: &str) -> Ask {
        Ask { body: serde_json::json!({ "device_ids": [device] }).to_string(), ..Ask::api(Place::Player, "PUT", "/me/player") }
    }
    pub fn liked(song: &SongId) -> Ask {
        Ask::library("GET", "/contains", song)
    }
    pub fn like(song: &SongId, on: bool) -> Ask {
        Ask::library(if on { "PUT" } else { "DELETE" }, "", song)
    }
    /// The code from the browser for the first pair of tokens.
    pub fn exchange(client: &ClientId, code: &Secret, verifier: &Secret, port: u16) -> Ask {
        let back = redirect(port);
        Ask::tokens(&[("grant_type", "authorization_code"), ("code", code.show()), ("redirect_uri", &back), ("client_id", client.text()), ("code_verifier", verifier.show())])
    }
    pub fn renew(client: &ClientId, refresh: &Secret) -> Ask {
        Ask::tokens(&[("grant_type", "refresh_token"), ("refresh_token", refresh.show()), ("client_id", client.text())])
    }
    /// An access token may only travel with these.
    pub fn takes_token(&self) -> bool {
        self.place != Place::Tokens && self.url.strip_prefix(API).is_some_and(|p| p.starts_with('/'))
    }
    pub fn content_type(&self) -> &'static str {
        if self.place == Place::Tokens {
            "application/x-www-form-urlencoded"
        } else {
            "application/json"
        }
    }
}

fn form(fields: &[(&str, &str)]) -> String {
    fields.iter().map(|(k, v)| format!("{k}={}", encode(v))).collect::<Vec<_>>().join("&")
}
fn redirect(port: u16) -> String {
    format!("http://127.0.0.1:{port}{BACK}")
}
/// The page the browser is sent to. `challenge` is the SHA-256 of the verifier, which stays here.
pub fn sign_in_page(client: &ClientId, port: u16, state: &Secret, challenge: &[u8]) -> String {
    let fields = [
        ("client_id", client.text()),
        ("response_type", "code"),
        ("redirect_uri", &redirect(port)),
        ("state", state.show()),
        ("scope", SCOPES),
        ("code_challenge_method", "S256"),
        ("code_challenge", &base64url(challenge)),
    ];
    format!("{ACCOUNTS}/authorize?{}", form(&fields))
}
/// Base64 for addresses, without padding.
pub fn base64url(b: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for c in b.chunks(3) {
        let n = c.iter().fold(0u32, |n, b| n << 8 | *b as u32) << (8 * (3 - c.len()));
        out.extend((0..=c.len()).map(|i| SIGNS[(n >> (18 - 6 * i) & 63) as usize] as char));
    }
    out
}

/// What a request to our own port was.
#[derive(Debug)]
pub enum Heard {
    /// Not what we wait for: another page, another method, no HTTP at all.
    Nothing,
    /// The right page, but it does not come from the sign-in we started.
    Stranger,
    Code(Secret),
    Declined,
    Failed,
}
/// Reads the request with which the browser comes back. Whoever does not know the state learns and changes nothing.
pub fn heard(request: &[u8], state: &Secret) -> Heard {
    let line = request.split(|b| *b == b'\r' || *b == b'\n').next().unwrap_or_default();
    let Some(line) = std::str::from_utf8(line).ok().filter(|l| l.bytes().all(|b| b == b' ' || b.is_ascii_graphic())) else { return Heard::Nothing };
    let [method, target, version] = line.split(' ').collect::<Vec<_>>()[..] else { return Heard::Nothing };
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if method != "GET" || path != BACK || !["HTTP/1.1", "HTTP/1.0"].contains(&version) {
        return Heard::Nothing;
    }
    // Something that is there twice could be read in two ways, so it counts as not there.
    let field = |name: &str| {
        let mut all = query.split('&').filter_map(|p| p.split_once('=')).filter(|(k, _)| *k == name);
        all.next().filter(|_| all.next().is_none()).and_then(|(_, v)| decode(v))
    };
    if !field("state").is_some_and(|s| state.is(&s)) {
        return Heard::Stranger;
    }
    match (field("error").as_deref(), field("code").map(Secret)) {
        (None, Some(c)) if c.plain() => Heard::Code(c),
        (Some("access_denied"), _) => Heard::Declined,
        _ => Heard::Failed,
    }
}
fn decode(s: &str) -> Option<String> {
    let mut out = vec![];
    let mut b = s.bytes();
    while let Some(c) = b.next() {
        out.push(match c {
            b'%' => {
                let mut digit = || (b.next()? as char).to_digit(16);
                (digit()? * 16 + digit()?) as u8
            }
            b'+' => b' ',
            c => c,
        });
    }
    String::from_utf8(out).ok()
}

/// The two sentences the browser can show, in the language of the user.
#[derive(Clone, Debug)]
pub struct Words {
    /// The browser is done and the user can go back. Whether it worked is not known yet.
    pub done: String,
    /// The user said no, or Spotify did.
    pub failed: String,
}
/// The whole answer to a request. Nothing of the request is in it.
pub fn reply(h: &Heard, words: &Words) -> String {
    let (status, text) = match h {
        Heard::Nothing => ("404 Not Found", ""),
        Heard::Stranger => ("400 Bad Request", ""),
        Heard::Code(_) => ("200 OK", words.done.as_str()),
        Heard::Declined | Heard::Failed => ("200 OK", words.failed.as_str()),
    };
    let text = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let page = format!("<!doctype html><meta charset=utf-8><title>{}</title><p>{text}</p>", crate::APP);
    let head = "Content-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'none'\r\nConnection: close";
    format!("HTTP/1.1 {status}\r\n{head}\r\nContent-Length: {}\r\n\r\n{page}", page.len())
}

/// Both tokens, with the app they belong to.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tokens {
    client: String,
    access: Secret,
    refresh: Secret,
    /// When they came and until when the first one is good, in seconds by the clock of this computer.
    got: i64,
    until: i64,
}
impl Tokens {
    /// The answer to `Ask::exchange` or `Ask::renew`. Not every renewal brings a new refresh token; then the
    /// `old` one stays.
    pub fn read(answer: &str, client: &ClientId, old: Option<&Secret>, now: i64) -> Option<Tokens> {
        let v: Value = serde_json::from_str(answer).ok()?;
        let secret = |k: &str| v.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(Secret::new);
        let t = Tokens {
            client: client.0.clone(),
            access: secret("access_token")?,
            refresh: secret("refresh_token").or_else(|| old.cloned())?,
            got: now,
            until: now + v.get("expires_in").and_then(Value::as_i64).unwrap_or(3600).clamp(0, 86400),
        };
        (v.get("token_type")?.as_str()?.eq_ignore_ascii_case("bearer") && t.whole()).then_some(t)
    }
    fn whole(&self) -> bool {
        self.access.plain() && self.refresh.plain()
    }
    /// What was kept. Tokens of another app are of no use.
    pub fn load(b: &[u8], client: &ClientId) -> Option<Tokens> {
        serde_json::from_slice(b).ok().filter(|t: &Tokens| t.client == client.0 && t.whole())
    }
    /// Whether these are tokens, but of another app. What cannot be understood is nobody's.
    pub fn of_another(b: &[u8], client: &ClientId) -> bool {
        serde_json::from_slice(b).is_ok_and(|t: Tokens| t.client != client.0)
    }
    pub fn save(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }
    /// Time for a new access token. If the clock was put back since, nothing is known about the old one.
    pub fn due(&self, now: i64) -> bool {
        now >= self.until.saturating_sub(60) || now < self.got
    }
    pub fn access(&self) -> &Secret {
        &self.access
    }
    pub fn refresh(&self) -> &Secret {
        &self.refresh
    }
}

fn error(body: &str) -> Value {
    serde_json::from_str::<Value>(body).ok().and_then(|mut v| v.get_mut("error").map(Value::take)).unwrap_or_default()
}
/// Why an answer is not what was asked for. `wait` is the header `Retry-After`.
pub fn trouble(place: Place, code: u32, body: &str, wait: Option<&str>) -> Trouble {
    let error = error(body);
    let wait = wait.and_then(|w| w.trim().parse::<u64>().ok());
    match (code, place) {
        (429, _) if error.get("reason").and_then(Value::as_str) == Some("QUOTA_EXCEEDED") => Trouble::Quota(wait.unwrap_or(3600)),
        (429, _) => Trouble::Busy(wait.unwrap_or(30)),
        (500.., _) => Trouble::Theirs,
        (_, Place::Tokens) => match error.as_str() {
            Some("invalid_grant") => Trouble::Ended,
            Some("invalid_client" | "unauthorized_client") => Trouble::BadClient,
            _ => Trouble::Unclear,
        },
        (401, _) => Trouble::Ended,
        (403, _) => Trouble::Forbidden,
        (404, _) => Trouble::NotFound,
        _ => Trouble::Unclear,
    }
}

/// Requests that Spotify asked to wait with. Times are seconds on a clock that only goes forward.
#[derive(Debug, Default)]
pub struct Rests(Vec<(Place, u64, Trouble)>);
impl Rests {
    pub fn note(&mut self, place: Place, t: Trouble, now: u64) {
        if let Trouble::Busy(s) | Trouble::Quota(s) = t {
            self.0.retain(|r| r.1 > now);
            self.0.push((place, now.saturating_add(s), t));
        }
    }
    /// What to answer without asking. A quota is about one kind of request, too much at once about all of them;
    /// tokens come from another address, which counts for itself.
    pub fn check(&self, place: Place, now: u64) -> Option<Trouble> {
        let all = |t: &Trouble, p: Place| matches!(t, Trouble::Busy(_)) && p != Place::Tokens && place != Place::Tokens;
        let r = self.0.iter().filter(|r| r.1 > now && (r.0 == place || all(&r.2, r.0))).max_by_key(|r| r.1)?;
        let left = r.1 - now;
        Some(if matches!(r.2, Trouble::Quota(_)) { Trouble::Quota(left) } else { Trouble::Busy(left) })
    }
}

/// A track in Spotify's catalogue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SongId(String);
impl SongId {
    /// Files of the user's own, adverts and podcasts have other addresses and cannot be liked here.
    fn of(uri: &str) -> Option<SongId> {
        let id = uri.strip_prefix("spotify:track:")?;
        (id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| SongId(id.into()))
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    /// `None` for what cannot be liked.
    pub id: Option<SongId>,
    pub title: String,
    /// For an episode of a podcast, the name of the podcast.
    pub artists: Vec<String>,
    pub album: String,
    pub seconds: u32,
    /// Address of a small picture.
    pub cover: Option<String>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Queue {
    pub now: Option<Song>,
    pub next: Vec<Song>,
}
/// What a device is, as far as it matters for a picture and a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Computer,
    /// Or a tablet.
    Phone,
    /// Also what stands between a player and its speakers.
    Speaker,
    Tv,
    Other,
}
impl Kind {
    /// Spotify names three in its documentation and has more. It writes them in capitals or not.
    fn of(s: &str) -> Kind {
        match s.to_ascii_lowercase().as_str() {
            "computer" | "chromebook" => Kind::Computer,
            "smartphone" | "tablet" => Kind::Phone,
            "speaker" | "avr" | "audiodongle" | "castaudio" => Kind::Speaker,
            "tv" | "stb" | "castvideo" => Kind::Tv,
            _ => Kind::Other,
        }
    }
}
/// What people call their devices is personal: it is shown to them and goes nowhere else.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    /// Lasts only so long. Empty if Spotify gives none.
    pub id: String,
    pub name: String,
    pub kind: Kind,
    /// It is playing, or would be.
    pub active: bool,
    /// It takes no orders, or has no name for them, so nothing can be moved there.
    pub locked: bool,
}

fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}
fn list<'a>(v: &'a Value, k: &str) -> impl Iterator<Item = &'a Value> {
    v.get(k).and_then(Value::as_array).into_iter().flatten()
}
fn yes(v: &Value, k: &str) -> bool {
    v.get(k).and_then(Value::as_bool).unwrap_or(false)
}
fn song(v: &Value) -> Option<Song> {
    let title = Some(text(v, "name")).filter(|t| !t.is_empty())?;
    let named = |v: &Value| Some(text(v, "name")).filter(|n| !n.is_empty());
    let from = ["album", "show"].iter().find_map(|k| v.get(k)).unwrap_or(&Value::Null);
    let mut artists: Vec<String> = list(v, "artists").filter_map(named).collect();
    artists.extend(v.get("show").and_then(named));
    // The smallest one that is not blurred at the size of a list.
    let pictures = list(from, "images").chain(list(v, "images")).filter(|i| text(i, "url").starts_with("https://"));
    let size = |i: &&Value| i.get("width").and_then(Value::as_u64).map_or(u64::MAX, |w| if w < 64 { u64::MAX - w } else { w });
    Some(Song {
        id: SongId::of(&text(v, "uri")).filter(|_| !yes(v, "is_local")),
        title,
        artists,
        album: text(from, "name"),
        seconds: (v.get("duration_ms").and_then(Value::as_u64).unwrap_or(0) / 1000).min(u32::MAX as u64) as u32,
        cover: pictures.min_by_key(size).map(|i| text(i, "url")),
    })
}
/// The answer to `Ask::playing`. It is empty if nothing plays, and during an advert there is no item.
pub fn playing(json: &str) -> Result<Option<Song>, Trouble> {
    if json.trim().is_empty() {
        return Ok(None);
    }
    match serde_json::from_str::<Value>(json).ok().as_ref().and_then(|v| v.get("item")) {
        Some(Value::Null) => Ok(None),
        item => item.and_then(song).map(Some).ok_or(Trouble::Unclear),
    }
}
pub fn queue(json: &str) -> Option<Queue> {
    let v: Value = serde_json::from_str(json).ok()?;
    v.get("queue")?.as_array()?;
    Some(Queue { now: v.get("currently_playing").and_then(song), next: list(&v, "queue").filter_map(song).take(50).collect() })
}
pub fn devices(json: &str) -> Option<Vec<Device>> {
    let v: Value = serde_json::from_str(json).ok()?;
    v.get("devices")?.as_array()?;
    let one = |d: &Value| {
        let id = text(d, "id");
        Device { name: text(d, "name"), kind: Kind::of(&text(d, "type")), active: yes(d, "is_active"), locked: yes(d, "is_restricted") || id.is_empty(), id }
    };
    // One that nobody could tell from another, by name or by id, is none.
    Some(list(&v, "devices").map(one).filter(|d| !d.id.is_empty() || !d.name.is_empty()).take(50).collect())
}
/// Whether it surely plays somewhere else than on this computer. Of two computers nobody can say which one this is.
pub fn elsewhere(all: &[Device]) -> bool {
    all.iter().any(|d| d.active && d.kind != Kind::Computer)
}
/// The answer to `Ask::liked`: a list with one yes or no.
pub fn liked(json: &str) -> Option<bool> {
    match serde_json::from_str::<Vec<bool>>(json).ok()?[..] {
        [b] => Some(b),
        _ => None,
    }
}

/// Whether the player that Windows names is Spotify's own app: the installed one, or the one from the Store. A browser with
/// Spotify in it is not.
pub fn own_app(player: &str) -> bool {
    let store = |p: &str| p.split_once('!').is_some_and(|(family, _)| family.to_ascii_lowercase().starts_with("spotifyab.spotifymusic_"));
    player.rsplit('\\').next().is_some_and(|f| f.eq_ignore_ascii_case("spotify.exe")) || store(player)
}

impl Queue {
    /// What is up next once this song has begun, if it was the next one. Spotify may tell it a moment late.
    pub fn after(&self, title: &str, artist: &str) -> Option<Queue> {
        let (now, rest) = self.next.split_first()?;
        same_song(title, artist, now).then(|| Queue { now: Some(now.clone()), next: rest.to_vec() })
    }
    /// The queue as it is while this song plays, and whether it is that one. If not, Spotify is at another song.
    pub fn during(self, title: &str, artist: &str) -> (Queue, bool) {
        if self.now.as_ref().is_some_and(|s| same_song(title, artist, s)) {
            return (self, true);
        }
        match self.after(title, artist) {
            Some(q) => (q, true),
            None => {
                let nobody_says = self.now.is_none();
                (self, nobody_says)
            }
        }
    }
}

/// Whether what Windows says is playing is this song. Both have it from Spotify, so the title has to be the
/// same to the letter: “Song” and “Song - Live” are two. Of the artists Windows may be told only the first ones.
pub fn same_song(title: &str, artist: &str, s: &Song) -> bool {
    let tidy = |s: &str| s.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
    let (title, artist) = (tidy(title), tidy(artist));
    let mut names = s.artists.iter().map(|a| tidy(a)).filter(|a| !a.is_empty());
    let Some(mut rest) = names.next().and_then(|first| artist.strip_prefix(&first).map(str::to_string)) else { return false };
    for n in names {
        // The names are looked for whole, because some have a comma in them.
        if let Some(r) = [", ", "; ", " & ", " / "].iter().find_map(|sign| rest.strip_prefix(sign)?.strip_prefix(&n)) {
            rest = r.to_string();
        }
    }
    !title.is_empty() && title == tidy(&s.title) && rest.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0123456789abcdef0123456789abcdef";
    fn client() -> ClientId {
        ClientId::parse(ID).unwrap()
    }
    fn state() -> Secret {
        Secret::new("right-state")
    }
    fn get(target: &str) -> Heard {
        heard(format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").as_bytes(), &state())
    }
    fn track(title: &str, artists: &[&str]) -> Song {
        Song { id: None, title: title.into(), artists: artists.iter().map(|a| a.to_string()).collect(), album: String::new(), seconds: 0, cover: None }
    }

    #[test]
    fn client_ids() {
        assert_eq!(ClientId::parse(&format!("  {} \n", ID.to_uppercase())), Some(client()));
        for bad in ["", "abc", &ID[1..], &format!("{ID}0"), &ID.replace('0', "&"), &ID.replace('0', "ż"), "https://open.spotify.com/user/xx"] {
            assert_eq!(ClientId::parse(bad), None, "{bad}");
        }
    }
    #[test]
    fn the_app_itself_and_nothing_that_is_called_like_it() {
        for app in ["Spotify.exe", "SPOTIFY.EXE", r"C:\U\Spotify\Spotify.exe", "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"] {
            assert!(own_app(app), "{app}");
        }
        for app in ["", "Spotify", "MySpotify.exe", "MSEdge", "Chrome.App.Spotify", "SpotifyAB.SpotifyMusic_zpdnekdrzrea0", r"C:\Spotify.exe\other.exe", "Other.SpotifyAB.SpotifyMusic_x!Spotify"] {
            assert!(!own_app(app), "{app}");
        }
    }
    #[test]
    fn a_queue_moves_on_with_the_song() {
        let q = Queue { now: Some(track("One", &["A"])), next: vec![track("Two", &["A", "B"]), track("Three", &["C"])] };
        assert_eq!(q.after("Two", "A, B"), Some(Queue { now: Some(track("Two", &["A", "B"])), next: vec![track("Three", &["C"])] }));
        assert_eq!((q.after("One", "A"), q.after("Three", "C"), Queue::default().after("One", "A")), (None, None, None), "the same one, a leap, nothing");
        let later = q.after("Two", "A, B").unwrap();
        assert_eq!((q.clone().during("One", "A"), q.clone().during("Two", "A, B"), q.clone().during("Three", "C")), ((q.clone(), true), (later, true), (q, false)));
        assert_eq!(Queue::default().during("One", "A"), (Queue::default(), true), "it does not say what plays");
    }
    /// The bytes of the example in appendix A of RFC 7636, and the vectors of RFC 4648 without padding.
    #[test]
    fn base64() {
        let b = [3, 236, 255, 224, 193];
        assert_eq!(base64url(&b), "A-z_4ME");
        for (a, b) in [("", ""), ("f", "Zg"), ("fo", "Zm8"), ("foo", "Zm9v"), ("foob", "Zm9vYg"), ("fooba", "Zm9vYmE"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64url(a.as_bytes()), b);
        }
        assert_eq!(base64url(&[0; 32]).len(), 43);
    }
    #[test]
    fn the_page_to_sign_in() {
        let p = sign_in_page(&client(), 54321, &state(), b"foo");
        assert_eq!(
            p,
            format!("https://accounts.spotify.com/authorize?client_id={ID}&response_type=code&redirect_uri=http%3A%2F%2F127.0.0.1%3A54321%2Fcallback&state=right-state&scope=user-library-read%20user-library-modify%20user-read-playback-state%20user-modify-playback-state&code_challenge_method=S256&code_challenge=Zm9v")
        );
    }
    #[test]
    fn comes_back_with_a_code() {
        let Heard::Code(c) = get("/callback?code=AQ%2Dx_1&state=right-state") else { panic!() };
        assert_eq!(c.show(), "AQ-x_1");
        assert!(matches!(get("/callback?state=right-state&iss=x&code=a"), Heard::Code(_)));
        // What the user is told to register is where the browser comes back to, but for the port.
        assert_eq!(REDIRECT, redirect(8000));
        assert!(matches!(get("/callback?error=access_denied&state=right-state"), Heard::Declined));
        assert!(matches!(get("/callback?error=server_error&state=right-state"), Heard::Failed));
        // An error counts for more than a code.
        assert!(matches!(get("/callback?error=server_error&code=a&state=right-state"), Heard::Failed));
        for bad in ["", "&code=", "&code=a%0D%0AHost:%20x", "&code=%zz", "&code=%F", "&code=a&code=b", "&code=%C5%BC"] {
            assert!(matches!(get(&format!("/callback?state=right-state{bad}")), Heard::Failed), "{bad}");
        }
    }
    /// The state comes first: without it neither a code nor a refusal means anything.
    #[test]
    fn strangers() {
        for q in [
            "",
            "?",
            "?code=a",
            "?code=a&state=",
            "?code=a&state=wrong-state",
            "?code=a&state=right-stat",
            "?code=a&state=right-state2",
            "?code=a&state=RIGHT-STATE",
            "?error=access_denied&state=x",
            "?state=right-state&code=a&state=right-state",
            "?code=a&State=right-state",
        ] {
            assert!(matches!(get(&format!("/callback{q}")), Heard::Stranger), "{q}");
        }
    }
    #[test]
    fn other_requests() {
        const Q: &str = "code=a&state=right-state";
        for t in ["/", "/favicon.ico", "/callback/", "/Callback", "/callback2", "//callback", "/x/../callback", "/%63allback", "http://127.0.0.1/callback"] {
            assert!(matches!(get(&format!("{t}?{Q}")), Heard::Nothing), "{t}");
        }
        for r in [
            format!("POST /callback?{Q} HTTP/1.1\r\n\r\n"),
            format!("get /callback?{Q} HTTP/1.1\r\n\r\n"),
            format!("HEAD /callback?{Q} HTTP/1.1\r\n\r\n"),
            format!("GET /callback?{Q}\r\n\r\n"),
            format!("GET /callback?{Q} HTTP/2\r\n\r\n"),
            format!("GET  /callback?{Q} HTTP/1.1\r\n\r\n"),
            format!("GET /callback?{Q}\0 HTTP/1.1\r\n\r\n"),
            format!("\r\nGET /callback?{Q} HTTP/1.1\r\n\r\n"),
            String::new(),
        ] {
            assert!(matches!(heard(r.as_bytes(), &state()), Heard::Nothing), "{r}");
        }
        assert!(matches!(heard(b"\x16\x03\x01\x02\x00\xff\xfe", &state()), Heard::Nothing));
    }
    #[test]
    fn answers_show_nothing_of_the_request() {
        let words = Words { done: "Fertig <b>&".into(), failed: "Nein".into() };
        let r = reply(&get("/callback?code=THECODE&state=right-state"), &words);
        assert!(r.starts_with("HTTP/1.1 200 OK\r\n") && r.contains("<p>Fertig &lt;b&gt;&amp;</p>") && !r.contains("THECODE") && !r.contains("right-state"));
        let (head, page) = r.split_once("\r\n\r\n").unwrap();
        assert!(head.ends_with(&format!("Content-Length: {}", page.len())));
        for (q, status) in [("/callback?code=THECODE&state=x", "400"), ("/THECODE", "404")] {
            let r = reply(&get(q), &words);
            assert!(r.starts_with(&format!("HTTP/1.1 {status} ")) && r.contains("<p></p>") && !r.contains("THECODE"), "{r}");
        }
    }
    #[test]
    fn asks() {
        let id = SongId::of("spotify:track:7a3LWj5xSFhFRYmztS8wgK").unwrap();
        let a = Ask::like(&id, true);
        assert_eq!((a.method, a.url.as_str(), a.body.as_str()), ("PUT", "https://api.spotify.com/v1/me/library?uris=spotify%3Atrack%3A7a3LWj5xSFhFRYmztS8wgK", ""));
        assert_eq!(Ask::like(&id, false).method, "DELETE");
        assert_eq!(Ask::liked(&id).url, "https://api.spotify.com/v1/me/library/contains?uris=spotify%3Atrack%3A7a3LWj5xSFhFRYmztS8wgK");
        assert_eq!(Ask::move_to("a\"]}").body, r#"{"device_ids":["a\"]}"]}"#);
        let e = Ask::exchange(&client(), &Secret::new("a&b=c"), &Secret::new("v"), 8000);
        assert_eq!(e.url, "https://accounts.spotify.com/api/token");
        assert_eq!(e.body, format!("grant_type=authorization_code&code=a%26b%3Dc&redirect_uri=http%3A%2F%2F127.0.0.1%3A8000%2Fcallback&client_id={ID}&code_verifier=v"));
        assert_eq!(Ask::renew(&client(), &Secret::new("r")).body, format!("grant_type=refresh_token&refresh_token=r&client_id={ID}"));
    }
    #[test]
    fn a_token_travels_only_to_the_api() {
        let id = SongId::of("spotify:track:7a3LWj5xSFhFRYmztS8wgK").unwrap();
        for a in [Ask::playing(), Ask::queue(), Ask::devices(), Ask::move_to("x"), Ask::liked(&id), Ask::like(&id, true)] {
            assert!(a.takes_token(), "{a:?}");
        }
        assert!(!Ask::renew(&client(), &state()).takes_token());
        for url in [
            "https://api.spotify.com.evil.example/v1/me",
            "https://api.spotify.com/v1.evil.example",
            "http://api.spotify.com/v1/me",
            "https://evil.example/v1/me",
            "https://api.spotify.com@evil.example/v1/",
        ] {
            assert!(!Ask { url: url.into(), ..Ask::playing() }.takes_token(), "{url}");
        }
    }
    #[test]
    fn secrets_are_not_printed() {
        let t = Tokens::read(r#"{"access_token":"ACCESS","token_type":"Bearer","expires_in":3600,"refresh_token":"REFRESH"}"#, &client(), None, 0).unwrap();
        let ask = Ask::exchange(&client(), &Secret::new("CODE"), &Secret::new("VERIFIER"), 1);
        let all = format!("{t:?} {t:#?} {:?} {ask:?} {:?}", t.access(), Heard::Code(Secret::new("CODE")));
        for s in ["ACCESS", "REFRESH", "CODE", "VERIFIER"] {
            assert!(!all.contains(s), "{all}");
        }
    }
    #[test]
    fn tokens() {
        let old = Secret::new("old");
        let read = |s: &str, old| Tokens::read(s, &client(), old, 1000);
        let full = read(r#"{"access_token":"a","token_type":"bearer","expires_in":3600,"refresh_token":"new"}"#, Some(&old)).unwrap();
        assert_eq!((full.access().show(), full.refresh().show()), ("a", "new"));
        let kept = read(r#"{"access_token":"a","token_type":"Bearer","expires_in":3600}"#, Some(&old)).unwrap();
        assert_eq!(kept.refresh().show(), "old");
        for bad in [
            r#"{"access_token":"a","token_type":"Bearer","expires_in":3600}"#,
            r#"{"access_token":"","token_type":"Bearer","refresh_token":"r"}"#,
            r#"{"access_token":"a\r\nX: y","token_type":"Bearer","refresh_token":"r"}"#,
            r#"{"access_token":"a","token_type":"mac","refresh_token":"r"}"#,
            r#"{"access_token":"a","refresh_token":"r"}"#,
            "<html>",
            "[]",
            "",
        ] {
            assert!(read(bad, None).is_none(), "{bad}");
        }
        let back = Tokens::load(&full.save(), &client()).unwrap();
        assert_eq!((back.access().show(), back.refresh().show(), back.until), ("a", "new", 4600));
        assert!(Tokens::load(&full.save(), &ClientId::parse(&ID.replace('0', "1")).unwrap()).is_none(), "tokens of another app");
        assert!(Tokens::load(b"{}", &client()).is_none() && Tokens::load(b"\xff", &client()).is_none());
    }
    #[test]
    fn when_a_token_is_due() {
        let read = |secs: &str| Tokens::read(&format!(r#"{{"access_token":"a","token_type":"Bearer","expires_in":{secs},"refresh_token":"r"}}"#), &client(), None, 10_000).unwrap();
        let t = read("3600");
        assert!(!t.due(10_000) && !t.due(13_539) && t.due(13_540) && t.due(99_999));
        assert!(t.due(9_999), "the clock was put back");
        // Numbers nobody can mean.
        assert!(read("-5").due(10_000) && read("9223372036854775807").due(100_000) && read("\"x\"").due(13_600));
    }
    #[test]
    fn troubles() {
        let api = |code, body: &str, wait| trouble(Place::Queue, code, body, wait);
        assert_eq!(api(429, r#"{"error":{"status":429,"message":"Too many requests","reason":"QUOTA_EXCEEDED"}}"#, Some("7200")), Trouble::Quota(7200));
        assert_eq!(api(429, r#"{"error":{"status":429,"message":"Too many requests"}}"#, Some(" 7 ")), Trouble::Busy(7));
        assert_eq!((api(429, "", None), api(429, "[]", Some("Wed, 21 Oct"))), (Trouble::Busy(30), Trouble::Busy(30)));
        assert_eq!(
            [401, 403, 404, 500, 503, 302, 400].map(|c| api(c, "x", None)),
            [Trouble::Ended, Trouble::Forbidden, Trouble::NotFound, Trouble::Theirs, Trouble::Theirs, Trouble::Unclear, Trouble::Unclear]
        );
        let sign = |code, body: &str| trouble(Place::Tokens, code, body, None);
        assert_eq!(sign(400, r#"{"error":"invalid_grant","error_description":"Refresh token revoked"}"#), Trouble::Ended);
        assert_eq!(sign(400, r#"{"error":"invalid_client"}"#), Trouble::BadClient);
        // Only a plain word from Spotify ends a sign-in, not a page of some network in between.
        assert_eq!([sign(401, ""), sign(403, "<html>"), sign(302, "")], [Trouble::Unclear; 3]);
        assert_eq!(sign(503, r#"{"error":"invalid_grant"}"#), Trouble::Theirs);
    }
    #[test]
    fn waits_as_long_as_it_was_told() {
        let mut r = Rests::default();
        r.note(Place::Queue, Trouble::Quota(100), 10);
        assert_eq!((r.check(Place::Queue, 20), r.check(Place::Library, 20), r.check(Place::Queue, 110)), (Some(Trouble::Quota(90)), None, None));
        r.note(Place::Library, Trouble::Busy(5), 20);
        assert_eq!((r.check(Place::Devices, 21), r.check(Place::Tokens, 21), r.check(Place::Devices, 25)), (Some(Trouble::Busy(4)), None, None));
        assert_eq!(r.check(Place::Queue, 21), Some(Trouble::Quota(89)));
        r.note(Place::Tokens, Trouble::Busy(u64::MAX), 30);
        assert!(r.check(Place::Tokens, 1 << 40).is_some() && r.check(Place::Playing, 31).is_none());
        r.note(Place::Playing, Trouble::Offline, 30);
        assert_eq!(r.check(Place::Playing, 31), None);
    }
    #[test]
    fn what_plays() {
        let json = r#"{"is_playing":true,"currently_playing_type":"track","item":{"type":"track","name":"One","uri":"spotify:track:7a3LWj5xSFhFRYmztS8wgK","is_local":false,"duration_ms":183999,
            "artists":[{"name":"A"},{"name":"B"}],"album":{"name":"Al","images":[{"url":"https://i.scdn.co/640","width":640},{"url":"https://i.scdn.co/300","width":300},{"url":"https://i.scdn.co/64","width":64},{"url":"http://i.scdn.co/70","width":70}]}}}"#;
        let s = playing(json).unwrap().unwrap();
        assert_eq!((s.title.as_str(), &s.artists[..], s.album.as_str(), s.seconds, s.cover.as_deref()), ("One", &["A".to_string(), "B".into()][..], "Al", 183, Some("https://i.scdn.co/64")));
        assert_eq!(s.id, SongId::of("spotify:track:7a3LWj5xSFhFRYmztS8wgK"));
        assert_eq!(playing(&json.replace("\"is_local\":false", "\"is_local\":true")).unwrap().unwrap().id, None);
        for uri in ["spotify:local:A:Al:One:183", "spotify:episode:7a3LWj5xSFhFRYmztS8wgK", "spotify:track:7a3LWj5xSFhFRYmztS8wg,", "spotify:track:"] {
            assert_eq!(playing(&json.replace("spotify:track:7a3LWj5xSFhFRYmztS8wgK", uri)).unwrap().unwrap().id, None, "{uri}");
        }
        // An advert, and nothing at all.
        assert_eq!((playing(r#"{"currently_playing_type":"ad","item":null}"#), playing("")), (Ok(None), Ok(None)));
        // A podcast is something, even if it cannot be liked.
        let e = playing(r#"{"currently_playing_type":"episode","item":{"type":"episode","name":"Ep","uri":"spotify:episode:7a3LWj5xSFhFRYmztS8wgK","show":{"name":"Pod"}}}"#).unwrap().unwrap();
        assert_eq!((e.title.as_str(), &e.artists[..], e.id), ("Ep", &["Pod".to_string()][..], None));
        for bad in ["<html>", "[]", "{}", r#"{"item":{}}"#, r#"{"item":7}"#] {
            assert_eq!(playing(bad), Err(Trouble::Unclear), "{bad}");
        }
    }
    #[test]
    fn queue_and_devices() {
        let q = queue(r#"{"currently_playing":null,"queue":[{"name":"One","artists":[{"name":"A"}]},{"name":"Ep","type":"episode","show":{"name":"Pod","images":[{"url":"https://i.scdn.co/x"}]}},{"uri":"x"},7]}"#).unwrap();
        assert_eq!((q.now, q.next.len()), (None, 2));
        assert_eq!((q.next[1].artists.as_slice(), q.next[1].cover.as_deref(), &q.next[1].id), (&["Pod".to_string()][..], Some("https://i.scdn.co/x"), &None));
        assert_eq!(queue(r#"{"queue":[]}"#), Some(Queue::default()));
        assert_eq!((queue("{}"), queue("null"), devices("{}"), devices("")), (None, None, None, None));
        let d =
            devices(r#"{"devices":[{"id":"a","is_active":true,"is_restricted":false,"name":"PC","type":"Computer"},{"id":null,"name":"Kitchen","type":"TV"},{"id":"b","is_restricted":true,"name":"Box"},{"id":null},7]}"#).unwrap();
        assert_eq!(d.len(), 3);
        assert_eq!(d[0], Device { id: "a".into(), name: "PC".into(), kind: Kind::Computer, active: true, locked: false });
        // One that takes no orders, and one that cannot be named in any. Both are there to be seen.
        assert_eq!((d[1].kind, d[1].locked, d[2].kind, d[2].locked, d[2].active), (Kind::Tv, true, Kind::Other, true, false));
        assert_eq!((liked("[true]"), liked("[false]"), liked("[]"), liked("[true,false]"), liked("true")), (Some(true), Some(false), None, None, None));
    }
    #[test]
    fn kinds_of_devices() {
        for (kinds, is) in [
            (&["Computer", "computer", "Chromebook"][..], Kind::Computer),
            (&["Smartphone", "Tablet"], Kind::Phone),
            (&["Speaker", "AVR", "AudioDongle", "CastAudio"], Kind::Speaker),
            (&["TV", "STB", "CastVideo"], Kind::Tv),
            (&["", "Automobile", "GameConsole", "Unknown", "speaker "], Kind::Other),
        ] {
            assert!(kinds.iter().all(|k| Kind::of(k) == is), "{is:?}");
        }
    }
    #[test]
    fn elsewhere_is_only_what_is_sure() {
        let one = |kind, active| Device { id: "a".into(), name: "Kitchen".into(), kind, active, locked: false };
        assert!(elsewhere(&[one(Kind::Computer, false), one(Kind::Speaker, true)]) && elsewhere(&[one(Kind::Other, true)]));
        for here in [vec![], vec![one(Kind::Phone, false)], vec![one(Kind::Computer, true), one(Kind::Phone, false)]] {
            assert!(!elsewhere(&here), "{here:?}");
        }
    }
    #[test]
    fn the_same_song() {
        let s = track("Midnight City", &["M83"]);
        assert!(same_song("Midnight City", "M83", &s) && same_song(" midnight  CITY ", "m83", &s));
        let three = track("Song", &["Tyler, The Creator", "Kali Uchis", "Żabson"]);
        for a in ["Tyler, The Creator", "Tyler, The Creator, Kali Uchis", "Tyler, The Creator, Kali Uchis, Żabson", "Tyler, The Creator, Żabson", "Tyler, The Creator; Kali Uchis"] {
            assert!(same_song("Song", a, &three), "{a}");
        }
        for a in ["", "Tyler", "Tyler, The Creator, ", "Kali Uchis", "Tyler, The Creator, Kali Uchis, Other", "Tyler, The CreatorKali Uchis", "Tyler, The Creators"] {
            assert!(!same_song("Song", a, &three), "{a}");
        }
        for t in ["", "Midnight", "Midnight City - Live", "Midnight City (Remix)", "Midnight City!"] {
            assert!(!same_song(t, "M83", &s), "{t}");
        }
        assert!(!same_song("Midnight City", "Other", &s));
        // Nothing equals nothing, and that must not count.
        assert!(!same_song("", "", &track("", &[])) && !same_song("Song", "", &track("Song", &[])) && !same_song("Song", "", &track("Song", &[" "])));
    }
}
