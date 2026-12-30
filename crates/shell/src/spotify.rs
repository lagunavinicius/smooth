//! The user's own Spotify account: whether there is one, which songs are liked, what is up next, and on which device it plays. Nothing of
//! it is there without a Client ID in the settings, and nobody is asked before the user has signed in.
//! What takes time runs on threads. Each answer carries the number of its question, and says nothing any more once another
//! account, or none, has taken the place of the one it was about. No name of a song or a device goes into a message.
use crate::app::{App, Tick};
use crate::jobs::{Link, Msg, Turn};
use crate::state::*;
use crate::views::topic;
use smooth_core::i18n::{exact, tr};
use smooth_core::spotify::{elsewhere, own_app, ClientId, Device, Queue, Trouble, Words};
use smooth_platform::media::Track;
use smooth_platform::spotify::{delete, delete_others, file, Account};
use smooth_platform::util::{self, thread};
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long, in milliseconds, a new song has to be there before anybody is asked, as with the words.
const SETTLED: u64 = 700;
/// Spotify may be a moment behind and still name the song before. Then it is asked once more.
const BEHIND: Duration = Duration::from_secs(3);
/// Somebody may have liked the song in Spotify itself, or on a phone. After this long it is asked again when the player opens.
const OLD: Duration = Duration::from_secs(60);
/// So many songs are remembered.
const KEPT: usize = 24;
/// Spotify says yes to another device before it plays there. So many seconds after that, and after each look that was too early, it is
/// asked what is active. Then it is left at that.
const LOOKS: [u64; 3] = [1, 3, 3];
/// If Windows hears nothing more of Spotify's app this soon after a move, that was the reason.
const SOON: Duration = Duration::from_secs(60);
/// How long the player stays then, for the way back.
const STAY: Duration = Duration::from_secs(3 * 3600);

/// Which account the answers are about.
static ACCOUNT: Turn = Turn::new();
/// Which sign-in is waited for.
static SIGN_IN: Turn = Turn::new();
/// The account that is open. Held while it makes way for another, so that this happens one after the other.
static OPEN: Mutex<Option<Arc<Account>>> = Mutex::new(None);

/// What somebody can ask for.
#[derive(Clone)]
pub enum Ask {
    Connect,
    /// Stop waiting for the browser.
    Cancel,
    Leave,
    /// Like the song or take that back, whichever it is not. It is the one that was painted, not what may play by now.
    Like(Id),
    /// Show what is up next, or go back.
    Queue,
    /// Show on which devices it can play, or go back.
    Devices,
    /// Go on playing on the device with this id.
    Move(String),
}
/// What the threads tell. `Signed` is about a sign-in, all the others are about an account.
pub enum News {
    /// The one that is open now, and whether nothing is left of the one before.
    Opened(Option<Arc<Account>>, bool),
    /// Disconnected. Is its file gone too?
    Left(bool),
    Signed(u64, Result<(), Trouble>),
    /// With the number of the question.
    Liked(Id, u64, Result<bool, Trouble>),
    Set(Id, bool, Result<(), Trouble>),
    Queue(Id, Result<Queue, Trouble>),
    /// With the number of the question.
    Devices(u64, Result<Vec<Device>, Trouble>),
    /// With the number of the move, and whether it went to something that is not this computer.
    Moved(u64, bool, Result<(), Trouble>),
}

/// How things stand with the account.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Stage {
    /// There is no Client ID.
    #[default]
    None,
    /// The file is being read.
    Opening,
    /// Nobody is signed in. With what went wrong the last time.
    Out(Option<Trouble>),
    /// For the browser.
    Waiting,
    In,
    Leaving,
    /// Signed out, but the file is still there, so the next start would find it.
    Stuck,
}

/// A song as its player names it. It is not to be printed, so it cannot be.
#[derive(Clone)]
pub struct Id {
    title: String,
    artist: String,
    duration: f64,
}
impl Id {
    fn of(t: &Track) -> Option<Id> {
        // Without both it could not be compared with what Spotify says.
        (!t.title.trim().is_empty() && !t.artist.trim().is_empty()).then(|| Id { title: t.title.clone(), artist: t.artist.clone(), duration: t.duration })
    }
}
impl PartialEq for Id {
    fn eq(&self, o: &Id) -> bool {
        // The exact length may only be known while playing.
        (&self.title, &self.artist) == (&o.title, &o.artist) && (self.duration - o.duration).abs() < 1.5
    }
}

/// Whether a song is liked, as far as anybody knows.
#[derive(Clone, Copy)]
struct Like {
    /// What Spotify had `at` that time. `lost`: it was told something since, and nobody knows whether that arrived.
    sure: bool,
    at: Instant,
    lost: bool,
    /// What the user wants.
    shown: bool,
    /// Spotify is being told.
    sent: bool,
}
/// How things stand with the question whether a song is liked.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    Wanted,
    /// The answer to the question with this number is on its way. `again`: it is the second one.
    Asked {
        n: u64,
        again: bool,
    },
    /// Spotify was at another song. When to ask once more.
    Behind(Instant),
    /// Not before the player is opened again.
    Done,
}
/// `like` is `None` while there is no telling, and for what cannot be liked: a file of the user's own, a podcast, an advert.
struct Known {
    id: Id,
    look: Look,
    like: Option<Like>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Nothing,
    Ask,
    Wait(Duration),
}
#[derive(Default)]
struct Likes {
    known: Vec<Known>,
    /// So many questions have been asked.
    asked: u64,
}
impl Likes {
    fn get(&mut self, id: &Id) -> Option<&mut Known> {
        self.known.iter_mut().find(|k| k.id == *id)
    }
    fn put(&mut self, k: Known) {
        self.known.retain(|o| o.id != k.id);
        if self.known.len() >= KEPT {
            self.known.remove(0);
        }
        self.known.push(k);
    }
    /// The player was opened. What came to nothing may be asked again, and what may have changed elsewhere in the meantime.
    fn opened(&mut self, now: Instant) {
        for k in self.known.iter_mut().filter(|k| k.look == Look::Done) {
            if k.like.is_none_or(|l| l.lost || now.saturating_duration_since(l.at) >= OLD) {
                k.look = Look::Wanted;
            }
        }
    }
    fn step(&self, id: &Id, now: Instant) -> Step {
        let Some(k) = self.known.iter().find(|k| k.id == *id) else { return Step::Ask };
        match k.look {
            // What Spotify is being told is newer than any answer.
            _ if k.like.is_some_and(|l| l.sent) => Step::Nothing,
            Look::Wanted => Step::Ask,
            Look::Behind(at) if at > now => Step::Wait(at - now),
            Look::Behind(_) => Step::Ask,
            Look::Asked { .. } | Look::Done => Step::Nothing,
        }
    }
    /// Returns the number of the question.
    fn asked(&mut self, id: Id) -> u64 {
        self.asked += 1;
        let was = self.get(&id).map(|k| (k.look, k.like));
        let again = matches!(was, Some((Look::Behind(_), _)));
        self.put(Known { id, look: Look::Asked { n: self.asked, again }, like: was.and_then(|w| w.1) });
        self.asked
    }
    fn answered(&mut self, id: &Id, n: u64, r: Result<bool, Trouble>, now: Instant) {
        // The heart may have been pressed since, or it has been asked again.
        let Some(k) = self.get(id) else { return };
        let again = match k.look {
            Look::Asked { n: last, again } if last == n => again,
            _ => return,
        };
        k.look = if matches!(r, Err(Trouble::OtherSong)) && !again { Look::Behind(now + BEHIND) } else { Look::Done };
        if let Ok(on) = r {
            k.like = Some(Like { sure: on, at: now, lost: false, shown: on, sent: false });
        }
    }
    /// The heart was pressed. Returns what Spotify is to be told, unless it is still being told something.
    fn pressed(&mut self, id: &Id) -> Option<bool> {
        let k = self.get(id)?;
        let l = k.like.as_mut()?;
        // An answer that is on its way is older than this.
        k.look = Look::Done;
        l.shown ^= true;
        let tell = !l.sent && (l.lost || l.shown != l.sure);
        l.sent |= tell;
        tell.then_some(l.shown)
    }
    /// Spotify was told. Returns what to tell next, if somebody has pressed again in the meantime.
    fn told(&mut self, id: &Id, on: bool, r: Result<(), Trouble>, now: Instant) -> Option<bool> {
        let l = self.get(id)?.like.as_mut()?;
        match r {
            Ok(()) => (l.sure, l.at, l.lost, l.sent) = (on, now, false, l.shown != on),
            // What did not work is taken back, and not tried again by itself.
            Err(t) => {
                // Here only the answer may have been lost.
                l.lost |= matches!(t, Trouble::Offline | Trouble::Theirs | Trouble::Unclear);
                (l.shown, l.sent) = (l.sure, false);
            }
        }
        l.sent.then_some(l.shown)
    }
    fn shown(&self, id: &Id) -> Option<bool> {
        self.known.iter().find(|k| k.id == *id)?.like.map(|l| l.shown)
    }
}

/// What there is to be shown in the place of the queue, or of the devices.
pub enum List<T = Queue> {
    Coming,
    Here(Rc<T>),
    Failed(Trouble),
}
impl<T> Clone for List<T> {
    fn clone(&self) -> Self {
        match self {
            List::Coming => List::Coming,
            List::Here(t) => List::Here(t.clone()),
            List::Failed(t) => List::Failed(*t),
        }
    }
}
/// What is up next. Closed, it asks for nothing.
#[derive(Default)]
struct Up {
    open: bool,
    /// Just opened: what is there may be old.
    stale: bool,
    list: Option<(Id, List)>,
    /// For which song the answer is on its way, and whether it has been asked before.
    asked: Option<(Id, bool)>,
    /// Spotify was at another song. When to ask once more.
    behind: Option<(Id, Instant)>,
}
impl Up {
    fn toggle(&mut self) {
        self.open = !self.open;
        (self.stale, self.behind) = (self.open, None);
    }
    fn step(&self, id: &Id, now: Instant) -> Step {
        if !self.open || self.asked.as_ref().is_some_and(|a| a.0 == *id) {
            return Step::Nothing;
        }
        match self.behind.as_ref().filter(|b| b.0 == *id) {
            Some((_, at)) if *at > now => Step::Wait(*at - now),
            Some(_) => Step::Ask,
            None if self.stale || self.list.as_ref().is_none_or(|l| l.0 != *id) => Step::Ask,
            None => Step::Nothing,
        }
    }
    /// For a song that has just begun it is what was up next before, without that song.
    fn list(&self, id: &Id) -> List {
        match &self.list {
            Some((of, l)) if of == id => l.clone(),
            Some((_, List::Here(q))) => q.after(&id.title, &id.artist).map_or(List::Coming, |q| List::Here(Rc::new(q))),
            _ => List::Coming,
        }
    }
    fn asked(&mut self, id: Id) {
        // One that failed is not on the screen while it is tried again.
        let list = Some(self.list(&id)).filter(|l| !matches!(l, List::Failed(_))).unwrap_or(List::Coming);
        let again = self.behind.take().is_some_and(|b| b.0 == id);
        (self.list, self.asked, self.stale) = (Some((id.clone(), list)), Some((id, again)), false);
    }
    fn answered(&mut self, id: Id, r: Result<Queue, Trouble>, now: Instant) {
        let Some((_, again)) = self.asked.take_if(|a| a.0 == id) else { return };
        let list = match r.map(|q| q.during(&id.title, &id.artist)) {
            // The names may never be the same, so the second time it is what there is.
            Ok((q, this)) if this || again => List::Here(Rc::new(q)),
            Ok(_) => return self.behind = Some((id, now + BEHIND)),
            Err(t) => List::Failed(t),
        };
        self.list = Some((id, list));
    }
}

/// Where the music is to go.
struct Move {
    to: String,
    /// How often Spotify was asked since whether it has arrived.
    looks: usize,
    /// When to ask next. `None` while Spotify is being told.
    at: Option<Instant>,
}
/// On which devices it can play. Closed, it asks for nothing and has forgotten everything: they come and go.
#[derive(Default)]
struct Devices {
    open: bool,
    list: Option<List<Vec<Device>>>,
    /// The number of the last question or move, and of the question whose answer is on its way.
    n: u64,
    asked: Option<u64>,
    moving: Option<Move>,
    /// The last time anybody said so, it played on something that is not this computer.
    far: bool,
}
impl Devices {
    fn close(&mut self) {
        *self = Devices { n: self.n, far: self.far, ..Default::default() };
    }
    fn toggle(&mut self) {
        let open = !self.open;
        self.close();
        self.open = open;
    }
    fn step(&self, now: Instant) -> Step {
        if !self.open || self.asked.is_some() {
            return Step::Nothing;
        }
        match &self.moving {
            Some(Move { at: Some(at), .. }) if *at > now => Step::Wait(*at - now),
            Some(Move { at: Some(_), .. }) => Step::Ask,
            Some(_) => Step::Nothing,
            None if self.list.is_none() => Step::Ask,
            None => Step::Nothing,
        }
    }
    fn next(&mut self) -> u64 {
        self.n += 1;
        self.n
    }
    fn asked(&mut self) -> u64 {
        let n = self.next();
        self.asked = Some(n);
        n
    }
    /// Returns whether a move has not arrived, and is not waited for any more.
    fn answered(&mut self, n: u64, r: Result<Vec<Device>, Trouble>, now: Instant) -> bool {
        if self.asked.take_if(|a| *a == n).is_none() {
            return false;
        }
        let all = match r {
            Ok(all) => all,
            Err(t) => {
                (self.list, self.moving) = (Some(List::Failed(t)), None);
                return false;
            }
        };
        self.far = elsewhere(&all);
        let mut lost = false;
        if let Some(m) = &mut self.moving {
            let there = all.iter().any(|d| d.active && d.id == m.to);
            match LOOKS.get(m.looks) {
                Some(wait) if !there => (m.looks, m.at) = (m.looks + 1, Some(now + Duration::from_secs(*wait))),
                _ => (self.moving, lost) = (None, !there),
            }
        }
        self.list = Some(List::Here(Rc::new(all)));
        lost
    }
    /// A device was chosen. Returns the number of the move and whether it is to go away from this computer, unless there is one already or it
    /// cannot be moved there.
    fn choose(&mut self, to: &str) -> Option<(u64, bool)> {
        let Some(List::Here(all)) = &self.list else { return None };
        let d = all.iter().find(|d| d.id == to && !d.active && !d.locked).filter(|_| self.moving.is_none())?;
        let far = elsewhere(&[Device { active: true, ..d.clone() }]);
        // What was asked before says how it was before.
        self.asked = None;
        self.moving = Some(Move { to: to.into(), looks: 0, at: None });
        Some((self.next(), far))
    }
    /// Spotify was told. That it agreed counts until somebody has asked, also if the list is closed by now.
    fn moved(&mut self, n: u64, far: bool, r: Result<(), Trouble>, now: Instant) {
        if r.is_ok() {
            self.far = far;
        }
        if self.n != n {
            return;
        }
        let Some(m) = &mut self.moving else { return };
        match r {
            Ok(()) => (m.looks, m.at) = (1, Some(now + Duration::from_secs(LOOKS[0]))),
            Err(t) => {
                self.moving = None;
                // The list is not true any more, or nobody knows whether it is.
                if !matches!(t, Trouble::Forbidden | Trouble::Busy(_) | Trouble::Quota(_)) {
                    self.list = None;
                }
            }
        }
    }
}

/// After a move Spotify's app may tell Windows nothing any more. Then what it showed last stands in for it, or there would be no player left
/// from which to go back.
pub struct Gone {
    pub until: Instant,
    /// What Windows really has.
    real: Option<Track>,
}

#[derive(Default)]
pub struct Spotify {
    pub stage: Stage,
    /// Spotify does not let this account ask about songs. The page says why there is no heart.
    pub barred: bool,
    /// Somebody wants to connect, and it begins once the account is open.
    wish: bool,
    account: Option<Arc<Account>>,
    likes: Likes,
    up: Up,
    devices: Devices,
    /// When it was last to go on elsewhere, unless Spotify has refused.
    moved: Option<Instant>,
    /// The player was open the last time somebody looked.
    there: bool,
    /// The song it showed.
    song: Option<Id>,
}
impl Spotify {
    /// The player opens with the words, not with the queue or the devices.
    pub fn seen(&mut self, there: bool) {
        if there && !std::mem::replace(&mut self.there, there) {
            self.up.open = false;
            self.devices.close();
            self.likes.opened(Instant::now());
        }
        self.there = there;
    }
    /// How things stand for the page. Whoever has pressed Connect waits for the browser, whatever else has to be done first.
    pub fn shown(&self) -> Stage {
        if self.wish {
            Stage::Waiting
        } else {
            self.stage
        }
    }
    /// Somebody wants to connect. Can that begin now?
    fn connect(&mut self) -> bool {
        self.wish = self.stage == Stage::Opening;
        let now = matches!(self.stage, Stage::Out(_));
        if now {
            self.stage = Stage::Waiting;
        }
        now
    }
    /// The account is open, if there is one (`signed_in`: with somebody in it). Is there a sign-in to begin?
    fn opened(&mut self, signed_in: Option<bool>) -> bool {
        self.stage = match signed_in {
            None => Stage::None,
            Some(true) => Stage::In,
            Some(false) => Stage::Out(None),
        };
        std::mem::take(&mut self.wish) && self.connect()
    }
    /// Something went wrong and nobody is signed in any more: Spotify may take the account back at any time, or another copy of the program
    /// has signed out. Is this the news that Spotify has ended it? Of two questions at once, the other one may only have heard that nobody
    /// is there.
    fn lost(&mut self, t: Trouble) -> bool {
        let ended = t == Trouble::Ended && matches!(self.stage, Stage::In | Stage::Out(None));
        if ended || self.stage == Stage::In {
            self.stage = Stage::Out(ended.then_some(t));
        }
        ended
    }
    /// What the last question about a heart has shown. Without an answer from Spotify it is as before.
    fn heard<T>(&mut self, r: &Result<T, Trouble>) {
        match r {
            Ok(_) => self.barred = false,
            Err(Trouble::Forbidden) => self.barred = true,
            Err(_) => {}
        }
    }
}

impl State {
    /// The song that Spotify's own app plays, while there is an account to ask about it.
    pub fn on_spotify(&self) -> Option<Id> {
        self.track.as_ref().filter(|t| self.spotify.stage == Stage::In && self.music_shown() && own_app(&t.app)).and_then(Id::of)
    }
    /// Is the song liked? `None`: nobody knows, or it cannot be.
    pub fn liked(&self) -> Option<bool> {
        self.spotify.likes.shown(&self.on_spotify()?)
    }
    /// What is up next, while it is to be shown.
    pub fn up_next(&self) -> Option<List> {
        self.on_spotify().filter(|_| self.spotify.up.open).map(|id| self.spotify.up.list(&id))
    }
    /// Where it can play, while that is to be shown.
    pub fn devices(&self) -> Option<List<Vec<Device>>> {
        self.on_spotify().filter(|_| self.spotify.devices.open).map(|_| self.spotify.devices.list.clone().unwrap_or(List::Coming))
    }
    /// The id of the device to which it is being moved.
    pub fn moving_to(&self) -> Option<&str> {
        self.spotify.devices.moving.as_ref().map(|m| m.to.as_str())
    }
    /// Whether it plays somewhere else than on this computer, as far as anybody has said. The volume of its app means nothing then.
    pub fn plays_afar(&self) -> bool {
        self.gone.is_some() || self.spotify.devices.far && self.on_spotify().is_some()
    }
    /// What Windows has to say about what plays, or what stands in for it, see `Gone`. A song that somebody plays here always comes first.
    pub fn or_what_is_gone(&mut self, t: Option<Track>, now: Instant) -> Option<Track> {
        let gone = self.gone.take();
        let left = |s: &State| s.on_spotify().is_some() && s.spotify.moved.is_some_and(|m| now.saturating_duration_since(m) < SOON);
        if t.as_ref().is_some_and(|t| t.playing || own_app(&t.app)) || self.spotify.stage != Stage::In || gone.is_none() && !left(self) {
            return t;
        }
        let last = self.track.clone()?;
        // Nobody listens to its keys any more. The others can still be chosen.
        let sources = t.as_ref().map_or(0, |t| t.sources) + 1;
        let last = Track { position: last.now(), at: now, playing: false, can_next: false, can_prev: false, can_seek: false, can_shuffle: false, can_repeat: false, source: None, sources, ..last };
        self.gone = Some(Gone { until: gone.map_or(now + STAY, |g| g.until), real: t });
        Some(last)
    }
    /// Its app has fallen silent after a move.
    pub fn made_up_gone(&mut self) {
        let now = Instant::now();
        self.spotify.moved = Some(now);
        self.track = self.or_what_is_gone(None, now);
    }
    /// The same with devices, one of which it may be on its way to.
    pub fn made_up_devices(&mut self, list: List<Vec<Device>>, to: Option<&str>) {
        self.made_up_spotify(Some(false), None);
        let far = matches!(&list, List::Here(d) if elsewhere(d));
        let moving = to.map(|to| Move { to: to.into(), looks: 0, at: None });
        self.spotify.devices = Devices { open: true, list: Some(list), moving, far, ..Default::default() };
    }
    /// An account nobody has, and something that nobody has said about the song that plays, for pictures and tests.
    pub fn made_up_spotify(&mut self, liked: Option<bool>, queue: Option<List>) {
        self.spotify = Spotify { stage: Stage::In, ..Default::default() };
        let Some(id) = self.track.as_ref().and_then(Id::of) else { return };
        if let Some(on) = liked {
            let like = Like { sure: on, at: Instant::now(), lost: false, shown: on, sent: false };
            self.spotify.likes.put(Known { id: id.clone(), look: Look::Done, like: Some(like) });
        }
        (self.spotify.up.open, self.spotify.up.list) = (queue.is_some(), queue.map(|q| (id, q)));
    }
}

/// What to say about it, and what to do.
pub fn advice(t: Trouble) -> String {
    let wait = |s: u64| tr("Spotify asks for a pause. Try again in {}.").replace("{}", &exact(s.clamp(1, 30 * 86400) as i64));
    match t {
        Trouble::Busy(s) | Trouble::Quota(s) => return wait(s),
        Trouble::SignedOut => tr("Nobody is signed in to Spotify. Connect in the settings of the music island."),
        Trouble::Ended => tr("Spotify has ended the connection, as it does after 180 days. Connect again."),
        Trouble::Declined => tr("You have declined on Spotify's page. If you did not mean to, connect once more."),
        Trouble::Cancelled => tr("The sign-in was cancelled."),
        Trouble::TooLate => tr("Nothing came back from the browser. If it showed an error, compare the Client ID and the redirect address with the dashboard."),
        Trouble::NoBrowser => tr("The browser did not open. Choose a default browser in Windows, then connect once more."),
        Trouble::Local => tr("Windows did not let Smooth wait for the browser or keep the sign-in. Restart Smooth, then connect once more."),
        Trouble::BadClient => tr("Spotify does not know this Client ID. Copy it from the dashboard once more."),
        Trouble::Offline => tr("Spotify cannot be reached. Check the internet connection and try again."),
        Trouble::Theirs => tr("Spotify has a problem of its own. Try again later."),
        Trouble::Forbidden => tr("Spotify does not allow this. It takes Premium, and the account has to be among the users of your app in the dashboard."),
        Trouble::NotFound => tr("Spotify is not active on any device. Play a song there first."),
        Trouble::Nothing => tr("This cannot be liked on Spotify."),
        Trouble::OtherSong => tr("Spotify was at another song. Try again."),
        Trouble::Unclear => tr("Spotify gave an answer that Smooth does not understand. Try again later."),
    }
    .into()
}

/// The same for the pill, which has room for one short line: only what is wrong.
pub fn short(t: Trouble) -> String {
    let all = advice(t);
    match t {
        Trouble::Busy(_) | Trouble::Quota(_) => all,
        _ => all.split_inclusive(['.', '。']).next().unwrap_or_default().into(),
    }
}

/// Why it was not moved, for the pill.
fn not_moved(t: Trouble) -> String {
    match t {
        Trouble::NotFound => tr("This device is gone. Open Spotify on it.").into(),
        Trouble::Forbidden => tr("This takes Premium, or the device does not allow it.").into(),
        t => short(t),
    }
}

/// Let another account, or none, take the place of the one that is open. Returns nothing if there is a newer change, which
/// then does all of this, and otherwise the new one and whether nothing is left of the old one. Tokens may also be left
/// from an earlier run, if the settings have changed since, or if they could not be deleted then. `sure`: without a Client ID
/// there really is none.
fn exchange(open: &Mutex<Option<Arc<Account>>>, client: Option<ClientId>, file: &Path, sure: bool, counts: impl Fn() -> bool) -> Option<(Option<Arc<Account>>, bool)> {
    let mut open = open.lock().unwrap_or_else(PoisonError::into_inner);
    if !counts() {
        return None;
    }
    let gone = match (open.take(), &client) {
        (Some(old), _) => old.disconnect(),
        (None, Some(c)) => delete_others(file, c),
        (None, None) if sure => delete(file),
        (None, None) => Ok(()),
    };
    *open = client.map(|c| Arc::new(Account::open(c, file.into())));
    Some((open.clone(), gone.is_ok()))
}

/// Sign in, unless that was cancelled before this thread got its turn. Then a newer sign-in may be waiting, and beginning would end that one.
fn unless_late(turn: &Turn, sign: u64, begin: impl FnOnce() -> Result<(), Trouble>) -> Result<(), Trouble> {
    if turn.counts(sign) {
        begin()
    } else {
        Err(Trouble::Cancelled)
    }
}

fn send(link: &Link, turn: u64, n: News) {
    link.send(Msg::Spotify(turn, n));
}
/// Ask the account something, on a thread of its own.
fn ask(link: &Link, account: &Arc<Account>, turn: u64, f: impl FnOnce(&Account) -> News + Send + 'static) {
    let (link, account) = (link.clone(), account.clone());
    thread("spotify", move || send(&link, turn, f(&account)));
}

impl App {
    /// This is the start, or the Client ID is another one. `sure`: without one there really is none, and the settings were not only
    /// unreadable.
    pub fn open_spotify(&mut self, sure: bool) {
        let client = self.st.cfg.feeds.spotify();
        if let Some(old) = &self.st.spotify.account {
            old.cancel();
        }
        SIGN_IN.next();
        let turn = ACCOUNT.next();
        self.st.spotify = Spotify { stage: if client.is_some() { Stage::Opening } else { Stage::None }, there: self.st.spotify.there, ..Default::default() };
        self.dirty |= topic::SPOTIFY;
        if client.is_none() && !sure {
            return;
        }
        let link = self.link.clone();
        thread("spotify", move || {
            if let Some((account, gone)) = exchange(&OPEN, client, &file(), sure, || ACCOUNT.counts(turn)) {
                send(&link, turn, News::Opened(account, gone));
            }
        });
    }

    pub fn ask_spotify(&mut self, a: Ask) {
        match a {
            Ask::Connect => {
                // A Client ID that was just typed counts from here on. Left until the browser comes forward, it would end this sign-in.
                self.set_field(None);
                self.dirty |= topic::SPOTIFY;
                if self.st.spotify.connect() {
                    self.connect_spotify();
                }
                return;
            }
            Ask::Cancel if std::mem::take(&mut self.st.spotify.wish) => return self.dirty |= topic::SPOTIFY,
            _ => {}
        }
        let Some(account) = self.st.spotify.account.clone() else { return };
        let stage = self.st.spotify.stage;
        self.dirty |= topic::SPOTIFY;
        match a {
            Ask::Cancel if stage == Stage::Waiting => {
                SIGN_IN.next();
                account.cancel();
                self.st.spotify.stage = Stage::Out(None);
            }
            Ask::Leave if matches!(stage, Stage::In | Stage::Stuck) => {
                self.st.spotify = Spotify { stage: Stage::Leaving, account: Some(account.clone()), there: self.st.spotify.there, ..Default::default() };
                ask(&self.link, &account, ACCOUNT.next(), |a| {
                    // One that is not open any more has gone already, and the file may be that of the next.
                    let open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
                    News::Left(!open.as_ref().is_some_and(|o| std::ptr::eq(o.as_ref(), a)) || a.disconnect().is_ok())
                });
            }
            Ask::Like(id) => {
                if let Some(on) = self.st.spotify.likes.pressed(&id) {
                    self.tell_spotify(id, on);
                }
            }
            Ask::Queue => {
                self.st.spotify.devices.close();
                self.st.spotify.up.toggle();
                self.after(Tick::Spotify, 0);
            }
            Ask::Devices => {
                let s = &mut self.st.spotify;
                if s.up.open {
                    s.up.toggle();
                }
                s.devices.toggle();
                self.after(Tick::Spotify, 0);
            }
            Ask::Move(to) => {
                if let Some((n, far)) = self.st.spotify.devices.choose(&to) {
                    // Its app may fall silent before the answer is here.
                    self.st.spotify.moved = Some(Instant::now());
                    ask(&self.link, &account, ACCOUNT.now(), move |a| News::Moved(n, far, a.move_to(&to)));
                }
            }
            _ => {}
        }
    }
    /// Open Spotify's page and wait for the browser.
    fn connect_spotify(&mut self) {
        let Some(account) = self.st.spotify.account.clone() else { return };
        // The browser is to come forward.
        self.expect();
        let words = Words { done: tr("You can close this page and go back to Smooth.").into(), failed: tr("Smooth was not connected. You can close this page.").into() };
        let (sign, hands_off) = (SIGN_IN.next(), self.run.hands_off);
        ask(&self.link, &account, ACCOUNT.now(), move |a| {
            let begin = || a.sign_in(&words, |page| SIGN_IN.counts(sign) && !hands_off && util::open(page));
            News::Signed(sign, unless_late(&SIGN_IN, sign, begin))
        });
    }
    fn tell_spotify(&self, id: Id, on: bool) {
        let Some(account) = &self.st.spotify.account else { return };
        ask(&self.link, account, ACCOUNT.now(), move |a| {
            let r = a.like(&id.title, &id.artist, on).map(|_| ());
            News::Set(id, on, r)
        });
    }

    /// Whether the player is open, and with which song. Nobody is asked unless that has changed.
    pub fn mind_spotify(&mut self) {
        let id = if self.st.spotify.there { self.st.on_spotify() } else { None };
        if id != self.st.spotify.song {
            let begun = self.st.spotify.song.is_none();
            match &id {
                Some(_) => self.later(Tick::Spotify, if begun { 0 } else { SETTLED }),
                None => self.cancel(Tick::Spotify),
            }
            self.st.spotify.song = id;
        }
    }
    /// What stands in for Spotify's app makes way for what Windows really has.
    pub fn end_of_gone(&mut self) {
        if let Some(g) = self.st.gone.take() {
            self.st.spotify.moved = None;
            self.track(g.real);
        }
    }
    /// Ask about the song in the open player what is not known yet, and about the devices if they are to be seen.
    pub fn look_at_spotify(&mut self) {
        let s = &mut self.st.spotify;
        let Some((id, account)) = s.song.clone().zip(s.account.clone()) else { return };
        let turn = ACCOUNT.now();
        let now = Instant::now();
        let (heart, queue, devices) = (s.likes.step(&id, now), s.up.step(&id, now), s.devices.step(now));
        match queue {
            Step::Nothing => {}
            Step::Wait(d) => self.at(Tick::Spotify, now + d),
            Step::Ask => {
                self.st.spotify.up.asked(id.clone());
                self.dirty |= topic::SPOTIFY;
                let id = id.clone();
                ask(&self.link, &account, turn, move |a| News::Queue(id, a.queue()));
            }
        }
        match devices {
            Step::Nothing => {}
            Step::Wait(d) => self.at(Tick::Spotify, now + d),
            Step::Ask => {
                let n = self.st.spotify.devices.asked();
                ask(&self.link, &account, turn, move |a| News::Devices(n, a.devices()));
            }
        }
        match heart {
            Step::Nothing => {}
            Step::Wait(d) => self.at(Tick::Spotify, now + d),
            Step::Ask => {
                let n = self.st.spotify.likes.asked(id.clone());
                ask(&self.link, &account, turn, move |a| {
                    let r = a.liked(&id.title, &id.artist).map(|(_, on)| on);
                    News::Liked(id, n, r)
                });
            }
        }
    }

    pub fn spotify_says(&mut self, turn: u64, n: News) {
        if !ACCOUNT.counts(turn) {
            return;
        }
        self.dirty |= topic::SPOTIFY;
        // Closed settings do not show how it went.
        let away = !matches!(self.panel(), Some(What::Settings(_)));
        let s = &mut self.st.spotify;
        let signed_in = s.account.as_ref().is_some_and(|a| a.signed_in());
        let mut trouble = None;
        match n {
            News::Opened(a, gone) => {
                let begin = s.opened(a.as_ref().map(|a| a.signed_in()));
                s.account = a;
                if begin {
                    self.connect_spotify();
                }
                if !gone {
                    self.say(tr("The old sign-in could not be deleted"), tr("It is spotify.bin in the folder with your data"));
                }
            }
            News::Left(gone) => s.stage = if gone { Stage::Out(None) } else { Stage::Stuck },
            // Too late to cancel is signed in too.
            News::Signed(..) if signed_in => {
                (s.stage, s.barred) = (Stage::In, false);
                if away {
                    self.say("Spotify", tr("Connected"));
                }
            }
            News::Signed(sign, r) => {
                if let Some(t) = r.err().filter(|_| SIGN_IN.counts(sign)) {
                    s.stage = Stage::Out(Some(t).filter(|t| *t != Trouble::Cancelled));
                    if away && t != Trouble::Cancelled {
                        self.say(tr("Spotify is not connected"), tr("The settings of the music island say why"));
                    }
                }
            }
            News::Liked(id, n, r) => {
                trouble = r.err();
                let (now, here) = (Instant::now(), s.song.as_ref() == Some(&id));
                s.heard(&r);
                s.likes.answered(&id, n, r, now);
                if let (true, Step::Wait(d)) = (here, s.likes.step(&id, now)) {
                    self.at(Tick::Spotify, now + d);
                }
            }
            News::Set(id, on, r) => {
                trouble = r.err();
                match s.likes.told(&id, on, r, Instant::now()) {
                    Some(next) => self.tell_spotify(id, next),
                    // An end is told below.
                    None => {
                        if let Some(t) = r.err().filter(|t| *t != Trouble::Ended) {
                            self.say(tr("That did not work"), &short(t));
                        }
                    }
                }
            }
            News::Queue(id, r) => {
                trouble = r.as_ref().err().copied();
                let (now, here) = (Instant::now(), s.song.as_ref() == Some(&id));
                s.up.answered(id.clone(), r, now);
                if let (true, Step::Wait(d)) = (here, s.up.step(&id, now)) {
                    self.at(Tick::Spotify, now + d);
                }
            }
            News::Devices(n, r) => {
                trouble = r.as_ref().err().copied();
                if s.devices.answered(n, r, Instant::now()) {
                    self.say(tr("That did not work"), tr("Spotify did not confirm it. The list shows what is active."));
                }
                self.after(Tick::Spotify, 0);
            }
            News::Moved(n, far, r) => {
                trouble = r.err();
                let now = Instant::now();
                s.devices.moved(n, far, r, now);
                s.moved = r.is_ok().then_some(now);
                match r {
                    Ok(()) => {}
                    Err(Trouble::Ended) => {}
                    Err(t) => self.say(tr("That did not work"), &not_moved(t)),
                }
                self.after(Tick::Spotify, 0);
            }
        }
        if trouble.is_some_and(|t| !signed_in && self.st.spotify.lost(t)) {
            self.say(tr("Spotify has ended the connection"), tr("Connect again in the settings of the music island"));
        }
        // Without an account there is no way back.
        if self.st.spotify.stage != Stage::In {
            self.end_of_gone();
        }
    }
    /// The program ends.
    pub fn leave_spotify(&self) {
        SIGN_IN.next();
        if let Some(a) = &self.st.spotify.account {
            a.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::song;
    use smooth_core::spotify::{Kind, Song};

    const NEVER: Trouble = Trouble::Offline;
    fn id(title: &str) -> Id {
        Id { title: title.into(), artist: "Band".into(), duration: 200.0 }
    }
    fn next(titles: &[&str]) -> Queue {
        let song = |t: &&str| Song { id: None, title: t.to_string(), artists: vec!["Band".into()], album: String::new(), seconds: 200, cover: None };
        Queue { now: None, next: titles.iter().map(song).collect() }
    }
    fn titles(l: &List) -> Option<Vec<&str>> {
        match l {
            List::Here(q) => Some(q.next.iter().map(|s| s.title.as_str()).collect()),
            _ => None,
        }
    }

    /// Ask about the song, and get this answer.
    fn told_that(l: &mut Likes, id: &Id, r: Result<bool, Trouble>, now: Instant) {
        let n = l.asked(id.clone());
        l.answered(id, n, r, now);
    }

    #[test]
    fn a_song_is_asked_about_once() {
        let (mut l, now) = (Likes::default(), Instant::now());
        let (a, b) = (id("A"), id("B"));
        assert_eq!(l.step(&a, now), Step::Ask);
        let n = l.asked(a.clone());
        assert_eq!((l.step(&a, now), l.shown(&a)), (Step::Nothing, None));
        // Meanwhile another one. The answer stays with the song it is about.
        l.asked(b.clone());
        l.answered(&a, n, Ok(true), now);
        assert_eq!((l.shown(&a), l.shown(&b)), (Some(true), None));
        l.opened(now);
        assert_eq!(l.step(&a, now), Step::Nothing);
        // One that nobody has asked for is thrown away.
        l.answered(&id("C"), n, Ok(true), now);
        assert_eq!(l.shown(&id("C")), None);
        for n in 0..100 {
            l.asked(id(&n.to_string()));
        }
        assert_eq!(l.known.len(), KEPT);
    }
    #[test]
    fn what_came_to_nothing_waits_until_the_player_is_opened_again() {
        let (mut l, a, now) = (Likes::default(), id("A"), Instant::now());
        for t in [Trouble::Offline, Trouble::Nothing, Trouble::Busy(60)] {
            told_that(&mut l, &a, Err(t), now);
            assert_eq!((l.step(&a, now + OLD * 9), l.shown(&a), l.pressed(&a)), (Step::Nothing, None, None));
            l.opened(now);
            assert_eq!(l.step(&a, now), Step::Ask);
        }
    }
    #[test]
    fn spotify_may_be_behind_once() {
        let (mut l, a, now) = (Likes::default(), id("A"), Instant::now());
        told_that(&mut l, &a, Err(Trouble::OtherSong), now);
        assert_eq!((l.step(&a, now), l.step(&a, now + BEHIND)), (Step::Wait(BEHIND), Step::Ask));
        told_that(&mut l, &a, Err(Trouble::OtherSong), now);
        assert_eq!(l.step(&a, now + BEHIND * 9), Step::Nothing);
    }
    #[test]
    fn a_heart_shows_what_was_pressed_and_takes_it_back() {
        let (mut l, a, now) = (Likes::default(), id("A"), Instant::now());
        assert_eq!(l.pressed(&a), None, "nobody knows yet");
        let n = l.asked(a.clone());
        assert_eq!(l.pressed(&a), None);
        l.answered(&a, n, Ok(false), now);
        assert_eq!((l.pressed(&a), l.shown(&a)), (Some(true), Some(true)));
        assert_eq!((l.told(&a, true, Ok(()), now), l.shown(&a)), (None, Some(true)));
        // It did not work.
        assert_eq!((l.pressed(&a), l.shown(&a)), (Some(false), Some(false)));
        assert_eq!((l.told(&a, false, Err(Trouble::OtherSong), now), l.shown(&a)), (None, Some(true)));
        // Pressed again and again: one request at a time, and the last one counts.
        assert_eq!((l.pressed(&a), l.pressed(&a), l.pressed(&a)), (Some(false), None, None));
        assert_eq!((l.told(&a, false, Ok(()), now), l.shown(&a)), (None, Some(false)));
        assert_eq!((l.pressed(&a), l.pressed(&a)), (Some(true), None));
        assert_eq!((l.told(&a, true, Ok(()), now), l.shown(&a)), (Some(false), Some(false)));
        assert_eq!((l.told(&a, false, Ok(()), now), l.pressed(&a)), (None, Some(true)));
        assert_eq!(l.told(&id("gone"), true, Err(Trouble::Offline), now), None);
    }
    /// It was liked on a phone.
    #[test]
    fn an_old_answer_is_checked_when_the_player_opens() {
        let (mut l, a, now) = (Likes::default(), id("A"), Instant::now());
        told_that(&mut l, &a, Ok(false), now);
        let later = now + OLD;
        // Not while it only stays open, and not when it was asked just now.
        assert_eq!(l.step(&a, later), Step::Nothing);
        l.opened(later - Duration::from_secs(1));
        assert_eq!(l.step(&a, later), Step::Nothing);
        l.opened(later);
        assert_eq!((l.step(&a, later), l.shown(&a)), (Step::Ask, Some(false)));
        // What is known stays until the answer is there, also if there is none.
        let n = l.asked(a.clone());
        assert_eq!((l.shown(&a), l.step(&a, later)), (Some(false), Step::Nothing));
        l.answered(&a, n, Err(Trouble::Offline), later);
        assert_eq!((l.shown(&a), l.step(&a, later)), (Some(false), Step::Nothing));
        l.opened(later);
        told_that(&mut l, &a, Ok(true), later);
        assert_eq!((l.shown(&a), l.step(&a, later)), (Some(true), Step::Nothing));
    }
    #[test]
    fn a_press_is_newer_than_the_answer_to_an_earlier_question() {
        let (mut l, a, now) = (Likes::default(), id("A"), Instant::now());
        told_that(&mut l, &a, Ok(false), now);
        l.opened(now + OLD);
        let n = l.asked(a.clone());
        assert_eq!(l.pressed(&a), Some(true));
        l.answered(&a, n, Ok(false), now + OLD);
        assert_eq!(l.shown(&a), Some(true), "while Spotify is being told");
        assert_eq!(l.told(&a, true, Ok(()), now + OLD), None);
        l.answered(&a, n, Ok(false), now + OLD);
        assert_eq!(l.shown(&a), Some(true), "and afterwards");
        // Nobody asks while something is under way.
        assert_eq!(l.pressed(&a), Some(false));
        l.opened(now + OLD * 3);
        assert_eq!(l.step(&a, now + OLD * 3), Step::Nothing);
    }
    #[test]
    fn a_press_whose_answer_was_lost_is_checked() {
        let now = Instant::now();
        for (t, lost) in [(Trouble::Offline, true), (Trouble::Theirs, true), (Trouble::Unclear, true), (Trouble::Forbidden, false), (Trouble::OtherSong, false), (Trouble::Busy(9), false)] {
            let (mut l, a) = (Likes::default(), id("A"));
            told_that(&mut l, &a, Ok(false), now);
            l.pressed(&a);
            assert_eq!((l.told(&a, true, Err(t), now), l.shown(&a), l.step(&a, now)), (None, Some(false), Step::Nothing));
            l.opened(now);
            assert_eq!(l.step(&a, now) == Step::Ask, lost, "{t:?}");
            // It arrived after all.
            if lost {
                told_that(&mut l, &a, Ok(true), now);
                assert_eq!((l.shown(&a), l.pressed(&a)), (Some(true), Some(false)));
            }
        }
        // Until then every press is told, because nobody knows what Spotify has.
        let (mut l, a) = (Likes::default(), id("A"));
        told_that(&mut l, &a, Ok(false), now);
        l.pressed(&a);
        l.told(&a, true, Err(Trouble::Offline), now);
        assert_eq!((l.pressed(&a), l.pressed(&a)), (Some(true), None));
        assert_eq!((l.told(&a, true, Ok(()), now), l.told(&a, false, Ok(()), now)), (Some(false), None));
    }
    #[test]
    fn the_queue_is_asked_for_only_while_it_is_open() {
        let (mut u, a, b, now) = (Up::default(), id("A"), id("B"), Instant::now());
        assert!(u.step(&a, now) == Step::Nothing && matches!(u.list(&a), List::Coming));
        u.toggle();
        assert!(u.step(&a, now) == Step::Ask);
        u.asked(a.clone());
        assert!(u.step(&a, now) == Step::Nothing);
        u.answered(a.clone(), Ok(next(&["B", "C", "D"])), now);
        assert_eq!((u.step(&a, now), titles(&u.list(&a))), (Step::Nothing, Some(vec!["B", "C", "D"])));
        // The next song: its queue is known until there is a newer one.
        assert_eq!((u.step(&b, now), titles(&u.list(&b))), (Step::Ask, Some(vec!["C", "D"])));
        u.asked(b.clone());
        // An answer about the song before says nothing, and a late one of Spotify's still begins with this song.
        u.answered(a.clone(), Ok(next(&["X"])), now);
        assert_eq!(titles(&u.list(&b)), Some(vec!["C", "D"]));
        u.answered(b.clone(), Ok(next(&["B", "C", "D", "E"])), now);
        assert_eq!(titles(&u.list(&b)), Some(vec!["C", "D", "E"]));
        // One that comes out of turn.
        assert!(matches!(u.list(&id("Z")), List::Coming) && u.step(&id("Z"), now) == Step::Ask);
        u.toggle();
        assert!(u.step(&a, now) == Step::Nothing && u.step(&id("Z"), now) == Step::Nothing);
        // Opened again it is asked for again, and what was there stays that long.
        u.toggle();
        assert!(u.step(&b, now) == Step::Ask && titles(&u.list(&b)).is_some());
        u.asked(b.clone());
        u.answered(b.clone(), Err(NEVER), now);
        assert!(matches!(u.list(&b), List::Failed(NEVER)) && u.step(&b, now) == Step::Nothing);
        u.toggle();
        u.toggle();
        u.asked(b.clone());
        assert!(matches!(u.list(&b), List::Coming));
    }
    #[test]
    fn the_queue_of_the_song_before_is_not_this_one() {
        let (mut u, a, b, now) = (Up::default(), id("A"), id("B"), Instant::now());
        let during = |t: &str, titles: &[&str]| Queue { now: next(&[t]).next.pop(), ..next(titles) };
        u.toggle();
        u.asked(a.clone());
        u.answered(a.clone(), Ok(during("Before", &["X", "Y"])), now);
        assert!(matches!(u.list(&a), List::Coming));
        assert_eq!((u.step(&a, now), u.step(&a, now + BEHIND)), (Step::Wait(BEHIND), Step::Ask));
        // Then it is what there is, and that is the end of it.
        u.asked(a.clone());
        u.answered(a.clone(), Ok(during("Before", &["X", "B"])), now);
        assert_eq!((titles(&u.list(&a)), u.step(&a, now + BEHIND * 9)), (Some(vec!["X", "B"]), Step::Nothing));
        // The next one is asked about at once, and what was up next stays meanwhile. One that is there twice does not lose one.
        u.answered(b.clone(), Ok(during("B", &[])), now);
        u.asked(b.clone());
        u.answered(b.clone(), Ok(during("B", &["B", "C"])), now);
        assert_eq!(titles(&u.list(&b)), Some(vec!["B", "C"]));
        // Closed while it waits, nobody asks again.
        u.toggle();
        u.toggle();
        u.asked(b.clone());
        u.answered(b.clone(), Ok(during("A", &[])), now);
        assert_eq!((u.step(&b, now), titles(&u.list(&b))), (Step::Wait(BEHIND), Some(vec!["B", "C"])));
        u.toggle();
        assert_eq!(u.step(&b, now + BEHIND), Step::Nothing);
        u.toggle();
        assert_eq!(u.step(&b, now), Step::Ask);
    }
    #[test]
    fn only_the_player_of_spotify_and_only_with_an_account() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.track = Some(Track { app: "Spotify.exe".into(), artist: "Band".into(), duration: 200.0, ..song(true) });
        assert!(st.on_spotify().is_none(), "nobody is signed in");
        st.made_up_spotify(Some(true), Some(List::Coming));
        assert!(st.liked() == Some(true) && st.up_next().is_some());
        // The answer is about that song.
        st.track.as_mut().unwrap().title = "Another".into();
        assert!(st.on_spotify().is_some() && st.liked().is_none());
        for app in ["SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "MSEdge", "Player"] {
            st.track.as_mut().unwrap().app = app.into();
            assert_eq!((st.on_spotify().is_some(), st.up_next().is_some()), (app.starts_with("Spotify"), app.starts_with("Spotify")), "{app}");
        }
        st.track.as_mut().unwrap().app = "Spotify.exe".into();
        st.cfg.bar.music_top = false;
        assert!(st.on_spotify().is_none(), "there is no player for it");
        st.cfg.bar.music_top = true;
        st.track.as_mut().unwrap().artist.clear();
        assert!(st.on_spotify().is_none(), "nobody could compare it");
        st.track.as_mut().unwrap().artist = "Band".into();
        st.spotify.stage = Stage::Out(Some(Trouble::Ended));
        assert!(st.on_spotify().is_none());
    }
    fn device(id: &str, active: bool) -> Device {
        Device { id: id.into(), name: format!("The {id}"), kind: if id == "pc" { Kind::Computer } else { Kind::Speaker }, active, locked: id == "locked" }
    }
    /// The computer, the kitchen and one that takes no orders. This one is active.
    fn plays_on(id: &str) -> Vec<Device> {
        ["pc", "kitchen", "locked"].map(|d| device(d, d == id)).into()
    }
    fn active(d: &Devices) -> Option<&str> {
        match &d.list {
            Some(List::Here(all)) => all.iter().find(|d| d.active).map(|d| d.id.as_str()),
            _ => None,
        }
    }
    /// Open, with this one active.
    fn opened(id: &str, now: Instant) -> Devices {
        let mut d = Devices::default();
        d.toggle();
        let n = d.asked();
        assert!(!d.answered(n, Ok(plays_on(id)), now));
        d
    }
    #[test]
    fn devices_are_asked_for_once_and_only_while_they_are_open() {
        let (mut d, now) = (Devices::default(), Instant::now());
        assert!(d.step(now) == Step::Nothing);
        d.toggle();
        assert_eq!(d.step(now), Step::Ask);
        let n = d.asked();
        assert!(d.step(now) == Step::Nothing && d.list.is_none());
        // Closed and opened again: the answer from before is not waited for.
        d.toggle();
        assert!(d.step(now) == Step::Nothing);
        d.toggle();
        assert_eq!(d.step(now), Step::Ask);
        let last = d.asked();
        d.answered(n, Ok(vec![]), now);
        assert!(d.list.is_none());
        d.answered(last, Ok(plays_on("pc")), now);
        assert_eq!((active(&d), d.step(now + OLD * 99)), (Some("pc"), Step::Nothing), "no clock repeats it");
        // They come and go, so nothing old is shown.
        d.toggle();
        d.toggle();
        assert!(d.list.is_none() && d.step(now) == Step::Ask);
        let n = d.asked();
        d.answered(n, Err(NEVER), now);
        assert!(matches!(d.list, Some(List::Failed(NEVER))) && d.step(now + OLD) == Step::Nothing);
    }
    #[test]
    fn a_move_is_looked_after_until_it_has_arrived() {
        let now = Instant::now();
        let mut d = opened("pc", now);
        assert_eq!((d.choose("pc"), d.choose("locked"), d.choose("nobody")), (None, None, None), "it is there, it takes no orders, it is not in the list");
        let (n, far) = d.choose("kitchen").unwrap();
        // While Spotify is being told nobody asks, and there is one move at a time.
        assert_eq!((d.step(now + OLD), d.choose("kitchen"), active(&d)), (Step::Nothing, None, Some("pc")));
        d.moved(n, far, Ok(()), now);
        assert_eq!((d.step(now), d.step(now + Duration::from_secs(1))), (Step::Wait(Duration::from_secs(1)), Step::Ask));
        // It has not happened yet, and that is what is shown.
        let n = d.asked();
        assert!(!d.answered(n, Ok(plays_on("pc")), now) && d.moving.is_some() && active(&d) == Some("pc") && !d.far);
        assert_eq!(d.step(now), Step::Wait(Duration::from_secs(3)));
        let n = d.asked();
        assert!(!d.answered(n, Ok(plays_on("kitchen")), now) && d.moving.is_none() && active(&d) == Some("kitchen") && d.far);
        assert_eq!(d.step(now + OLD), Step::Nothing);
        // And back.
        let (n, far) = d.choose("pc").unwrap();
        assert!(!far);
        d.moved(n, far, Ok(()), now);
        let n = d.asked();
        assert!(!d.answered(n, Ok(plays_on("pc")), now) && !d.far);
    }
    #[test]
    fn a_move_that_never_arrives_is_not_waited_for_for_ever() {
        let now = Instant::now();
        let mut d = opened("pc", now);
        let (n, far) = d.choose("kitchen").unwrap();
        d.moved(n, far, Ok(()), now);
        let mut asked = 0;
        while d.moving.is_some() {
            assert_eq!(d.step(now + OLD), Step::Ask);
            let n = d.asked();
            asked += 1;
            assert_eq!(d.answered(n, Ok(plays_on("pc")), now), asked == LOOKS.len(), "said once, at the end");
        }
        assert_eq!((asked, active(&d), d.step(now + OLD)), (LOOKS.len(), Some("pc"), Step::Nothing));
        // Closed meanwhile, nobody asks.
        let (n, far) = d.choose("kitchen").unwrap();
        d.moved(n, far, Ok(()), now);
        d.toggle();
        assert_eq!(d.step(now + OLD), Step::Nothing);
        d.toggle();
        assert!(d.moving.is_none() && d.step(now) == Step::Ask);
        // Closed before Spotify has said no: it is still here.
        let mut d = opened("pc", now);
        let (n, far) = d.choose("kitchen").unwrap();
        d.toggle();
        d.moved(n, far, Err(NEVER), now);
        assert!(far && !d.far);
        // Closed before Spotify has said yes: it is over there all the same.
        let mut d = opened("pc", now);
        let (n, far) = d.choose("kitchen").unwrap();
        d.toggle();
        d.moved(n, far, Ok(()), now);
        assert!(far && d.far && d.moving.is_none());
    }
    #[test]
    fn a_move_that_fails() {
        use Trouble::*;
        let now = Instant::now();
        for (t, again) in [(Forbidden, false), (Busy(9), false), (Quota(9), false), (NotFound, true), (Offline, true), (Theirs, true), (Unclear, true)] {
            let mut d = opened("pc", now);
            let (n, far) = d.choose("kitchen").unwrap();
            d.moved(n, far, Err(t), now);
            assert_eq!((d.moving.is_none(), d.step(now) == Step::Ask, active(&d).is_none()), (true, again, again), "{t:?}");
        }
        // It worked, but then nobody could be asked.
        let mut d = opened("pc", now);
        let (n, far) = d.choose("kitchen").unwrap();
        d.moved(n, far, Ok(()), now);
        let n = d.asked();
        assert!(!d.answered(n, Err(Offline), now) && d.moving.is_none() && matches!(d.list, Some(List::Failed(Offline))));
        // What the pill says about it has to fit there, without a name in it.
        let met = [Offline, Theirs, Forbidden, NotFound, Busy(90), Quota(86400), Unclear].map(not_moved);
        assert!(met.iter().all(|t| t.chars().count() < 60 && t.ends_with('.')) && met[2] != short(Forbidden) && met[3] != short(NotFound));
        assert!(met[4].contains("1m 30s"));
    }
    fn on_the_computer() -> State {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.track = Some(Track { app: "Spotify.exe".into(), artist: "Band".into(), duration: 200.0, can_next: true, can_seek: true, sources: 1, source: Some(0), ..song(true) });
        st.made_up_devices(List::Here(Rc::new(plays_on("kitchen"))), None);
        st
    }
    #[test]
    fn the_way_back_stays_when_the_app_falls_silent_after_a_move() {
        let now = Instant::now();
        let browser = |playing| Some(Track { app: "MSEdge".into(), title: "Film".into(), sources: 2, source: Some(1), ..song(playing) });
        let title = |t: &Option<Track>| t.as_ref().map(|t| t.title.clone());
        // Without a move, or long after it, whoever goes is gone.
        let mut st = on_the_computer();
        assert!(st.or_what_is_gone(None, now).is_none() && st.gone.is_none());
        st.spotify.moved = Some(now);
        assert!(st.or_what_is_gone(None, now + SOON).is_none());
        // As long as the app shows the song from there, nothing stands in for it.
        let own = st.track.clone();
        assert!(st.or_what_is_gone(own.clone(), now) == own && st.gone.is_none() && st.plays_afar());
        let last = st.or_what_is_gone(None, now);
        assert!(title(&last) == title(&own) && st.gone.is_some());
        let t = last.as_ref().unwrap();
        assert!(!t.playing && !t.can_next && !t.can_seek && t.sources == 1);
        st.track = last;
        assert!(st.devices().is_some() && st.plays_afar(), "the list is still there");
        // Another player that only waits does not take its place, but it can be chosen.
        let last = st.or_what_is_gone(browser(false), now + SOON * 9);
        assert!(title(&last) == title(&own) && last.as_ref().unwrap().sources == 3 && title(&st.gone.as_ref().unwrap().real).as_deref() == Some("Film"));
        assert!(st.gone.as_ref().unwrap().until == now + STAY, "it does not begin anew");
        // One that plays does, and so does Spotify once it is back.
        for t in [browser(true), own] {
            st.gone = Some(Gone { until: now, real: None });
            assert!(st.or_what_is_gone(t.clone(), now) == t && st.gone.is_none());
        }
        st.gone = Some(Gone { until: now, real: None });
        st.spotify.stage = Stage::Out(None);
        assert!(st.or_what_is_gone(None, now).is_none() && st.gone.is_none(), "nobody is signed in");
    }
    #[test]
    fn devices_are_shown_by_the_same_rules_as_the_queue() {
        let mut st = on_the_computer();
        assert!(st.devices().is_some() && st.up_next().is_none());
        st.track.as_mut().unwrap().app = "MSEdge".into();
        assert!(st.devices().is_none() && !st.plays_afar());
        st.track.as_mut().unwrap().app = "Spotify.exe".into();
        // The player opens without them.
        st.spotify.seen(true);
        assert!(st.devices().is_none() && st.plays_afar());
        st.made_up_spotify(None, None);
        assert!(st.devices().is_none() && !st.plays_afar(), "another account knows nothing of them");
    }
    /// The Client ID was typed and Connect pressed at once: the account has to be open first.
    #[test]
    fn a_wish_to_connect_waits_for_the_account() {
        let opening = || Spotify { stage: Stage::Opening, ..Default::default() };
        let mut s = opening();
        assert!(!s.connect() && s.shown() == Stage::Waiting);
        assert!(s.opened(Some(false)) && s.shown() == Stage::Waiting && !s.wish);
        // Its file has let somebody in already, or there is no account.
        for (signed_in, then) in [(Some(true), Stage::In), (None, Stage::None)] {
            let mut s = opening();
            s.connect();
            assert_eq!((s.opened(signed_in), s.shown(), s.wish), (false, then, false));
        }
        // Without a wish nothing opens by itself.
        assert_eq!((opening().opened(Some(false)), opening().shown()), (false, Stage::Opening));
        // Otherwise it begins at once, but never twice.
        let mut s = Spotify { stage: Stage::Out(Some(Trouble::TooLate)), ..Default::default() };
        assert_eq!((s.connect(), s.connect(), s.shown()), (true, false, Stage::Waiting));
        for stage in [Stage::None, Stage::In, Stage::Leaving, Stage::Stuck] {
            let mut s = Spotify { stage, ..Default::default() };
            assert_eq!((s.connect(), s.shown()), (false, stage));
        }
    }
    #[test]
    fn an_account_may_not_be_let_in() {
        let mut s = Spotify::default();
        for (r, barred) in [(Ok(true), false), (Err(Trouble::Forbidden), true), (Err(Trouble::Offline), true), (Ok(false), false), (Err(Trouble::Nothing), false)] {
            s.heard(&r);
            assert_eq!(s.barred, barred, "{r:?}");
        }
    }
    #[test]
    fn an_end_is_told_once_whichever_answer_comes_first() {
        use Trouble::*;
        let ended = Stage::Out(Some(Ended));
        for (stage, heard, told, after) in [
            (Stage::In, vec![Ended, SignedOut], vec![true, false], ended),
            (Stage::In, vec![SignedOut, Ended, Ended], vec![false, true, false], ended),
            (Stage::In, vec![SignedOut], vec![false], Stage::Out(None)),
            // Somebody is connecting again already, or has tried to.
            (Stage::Waiting, vec![Ended], vec![false], Stage::Waiting),
            (Stage::Out(Some(Declined)), vec![Ended], vec![false], Stage::Out(Some(Declined))),
        ] {
            let mut s = Spotify { stage, ..Default::default() };
            assert_eq!((heard.into_iter().map(|t| s.lost(t)).collect::<Vec<_>>(), s.stage), (told, after));
        }
    }
    #[test]
    fn the_player_opens_with_the_words() {
        let mut s = Spotify::default();
        s.seen(true);
        s.up.toggle();
        s.seen(true);
        assert!(s.up.open);
        s.seen(false);
        // While it goes it looks as it did.
        assert!(s.up.open);
        s.seen(true);
        assert!(!s.up.open);
    }
    /// Nobody at Spotify hears of any of this: opening reads a file, and disconnecting deletes it.
    #[test]
    fn one_account_makes_way_for_another() {
        let dir = std::env::temp_dir().join(format!("smooth-accounts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (file, open) = (dir.join("spotify.bin"), Mutex::new(None));
        let client = |n: char| ClientId::parse(&n.to_string().repeat(32));
        let write = || std::fs::write(&file, "x").unwrap();
        write();
        assert!(exchange(&open, None, &file, false, || true).is_some_and(|r| r.1) && file.exists(), "the settings could not be read");
        let (a, gone) = exchange(&open, client('a'), &file, true, || true).unwrap();
        assert!(a.is_some() && gone && file.exists(), "nobody can say that it is of another one");
        // Somebody has typed on in the meantime.
        assert!(exchange(&open, client('b'), &file, true, || false).is_none());
        assert!(file.exists() && open.lock().unwrap().as_ref().is_some_and(|o| Arc::ptr_eq(o, a.as_ref().unwrap())));
        let (b, gone) = exchange(&open, client('b'), &file, true, || true).unwrap();
        assert!(b.is_some_and(|b| !Arc::ptr_eq(&b, &a.unwrap())) && gone && !file.exists());
        write();
        let (none, gone) = exchange(&open, None, &file, true, || true).unwrap();
        assert!(none.is_none() && gone && !file.exists() && open.lock().unwrap().is_none());
        // Emptied before the first one was open, or while Smooth was not running: its file goes all the same.
        write();
        assert!(exchange(&open, None, &file, true, || true).is_some_and(|r| r.1) && !file.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn a_late_sign_in_does_not_begin() {
        let turn = Turn::new();
        let old = turn.next();
        assert_eq!(unless_late(&turn, old, || Err(Trouble::Declined)), Err(Trouble::Declined));
        let new = turn.next();
        assert_eq!(unless_late(&turn, old, || unreachable!()), Err(Trouble::Cancelled));
        assert_eq!(unless_late(&turn, new, || Ok(())), Ok(()));
    }
    #[test]
    fn every_trouble_has_its_own_words() {
        use Trouble::*;
        let all = [SignedOut, Ended, Declined, Cancelled, TooLate, NoBrowser, Local, BadClient, Offline, Theirs, Forbidden, NotFound, Busy(90), Nothing, OtherSong, Unclear];
        let texts: std::collections::HashSet<String> = all.map(advice).into();
        assert!(texts.len() == all.len() && texts.iter().all(|t| t.len() > 20 && t.ends_with('.') && !t.contains("{}")));
        // What a press of the heart can meet has to fit in the pill.
        let met = [Offline, Theirs, Forbidden, NotFound, Busy(90), Quota(86400), Nothing, OtherSong, Unclear];
        assert!(met.map(short).iter().all(|t| t.chars().count() < 60 && t.ends_with('.')));
        assert!(advice(Busy(90)).contains("1m 30s") && advice(Quota(u64::MAX)).contains("30d"));
    }
}
