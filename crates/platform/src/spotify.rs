//! The user's own Spotify account, if they connect one: signing in with the browser, keeping the tokens, asking.
//! Everything but `Account::signed_in` and `Account::cancel` may take seconds and belongs on a thread of its own.
use crate::util::{data_dir, now, thread};
use crate::web;
use smooth_core::spotify::*;
use smooth_core::store::{scraps, write_atomic};
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::*;

/// How long the browser may take to come back.
const LIMIT: Duration = Duration::from_secs(5 * 60);
/// How long one request to our port may take to arrive, and how long it may be. Browsers send the cookies of everything
/// else on this computer along.
const PATIENCE: Duration = Duration::from_secs(3);
const LONGEST: usize = 32 << 10;
/// Requests that are listened to at once, and how long one of them may stay silent. Browsers open connections in
/// advance, and whoever has something to say begins at once.
const DOORS: usize = 8;
const SILENCE: Duration = Duration::from_millis(500);
/// More than a full queue takes, with every market each song is sold in.
const LARGEST: usize = 4 << 20;

type Web = dyn Fn(&web::Request) -> crate::Result<web::Answer> + Send + Sync;
/// The code from the browser, or why there is none.
type Said = Result<Secret, Trouble>;

/// Where the tokens are kept, encrypted.
pub fn file() -> PathBuf {
    data_dir().join("spotify.bin")
}
/// Held by whoever looks at the file and then changes it, so that no other `Account` here comes in between.
static DISK: Mutex<()> = Mutex::new(());

/// Delete the tokens, also those of an app that is no longer set up.
pub fn delete(file: &Path) -> Result<(), Trouble> {
    let _disk = DISK.lock().unwrap();
    erase(file)
}
/// Delete the tokens if they are those of another app. What cannot be read stays: it may be this one's.
pub fn delete_others(file: &Path, client: &ClientId) -> Result<(), Trouble> {
    let _disk = DISK.lock().unwrap();
    if read(file).and_then(|b| unseal(&b)).is_some_and(|b| Tokens::of_another(&b, client)) {
        erase(file)
    } else {
        Ok(())
    }
}
fn erase(file: &Path) -> Result<(), Trouble> {
    let gone = |p: &Path| patiently(|| std::fs::remove_file(p).or_else(|e| if e.kind() == ErrorKind::NotFound { Ok(()) } else { Err(e) }));
    // Somebody may have it open. Then it stays, but with nothing in it.
    let empty = |p: &Path| gone(p) || std::fs::write(p, b"").is_ok();
    // Whoever was cut off while writing has left the tokens under another name. All of them are tried, whatever comes of the first.
    let left = std::iter::once(file.to_path_buf()).chain(scraps(file)).filter(|p| !empty(p)).count();
    if left == 0 {
        Ok(())
    } else {
        Err(Trouble::Local)
    }
}
/// What is in the file, or nothing if there is none. `None` if nobody can read it at the moment.
fn read(file: &Path) -> Option<Vec<u8>> {
    let mut got = None;
    patiently(|| {
        got = Some(std::fs::read(file).or_else(|e| if e.kind() == ErrorKind::NotFound { Ok(vec![]) } else { Err(e) })?);
        Ok(())
    });
    got
}
/// Virus scanners hold on to a new file for a moment.
fn patiently(mut f: impl FnMut() -> std::io::Result<()>) -> bool {
    [0, 50, 150, 400].iter().any(|wait| {
        std::thread::sleep(Duration::from_millis(*wait));
        f().is_ok()
    })
}

#[derive(Clone)]
struct Kept {
    tokens: Tokens,
    /// The access token that is in the file. Not the same if the last renewal could not be written.
    filed: Secret,
}
impl Kept {
    fn new(tokens: Tokens) -> Kept {
        Kept { filed: tokens.access().clone(), tokens }
    }
}
/// What has become of the file since it was last read or written here.
enum Found {
    Same,
    /// Another copy of the program has renewed the tokens, or signed in.
    Newer(Tokens),
    /// Somebody has disconnected, or signed in with another app.
    Gone,
    /// Nobody can read it at the moment.
    Busy,
}

/// There is one for each file. Before another one is opened, for another Client ID, the old one is disconnected.
/// Another copy of the program may use the same file: what is in there counts, whoever wrote it.
pub struct Account {
    client: ClientId,
    file: PathBuf,
    /// Says whether there is something in `kept` without waiting for whoever has it.
    signed: AtomicBool,
    /// Whoever holds this may take `DISK` or `signing` as well, never the other way round.
    kept: Mutex<Option<Kept>>,
    /// Held while new tokens are fetched. A refresh token may be good only once.
    renewing: Mutex<()>,
    rests: Mutex<Rests>,
    start: Instant,
    /// The sign-in that runs, with its number. The interface waits for this one, so nobody works while holding it.
    signing: Mutex<(u64, Option<Sender<Said>>)>,
    web: Box<Web>,
}
impl Account {
    /// Reads the file, but asks nobody. One that cannot be read, or belongs to another app, is none.
    pub fn open(client: ClientId, file: PathBuf) -> Account {
        Account::with(client, file, Box::new(|r| web::ask(r, LARGEST)))
    }
    fn with(client: ClientId, file: PathBuf, web: Box<Web>) -> Account {
        let a = Account {
            client,
            file,
            signed: AtomicBool::new(false),
            kept: Mutex::new(None),
            renewing: Mutex::new(()),
            rests: Default::default(),
            start: Instant::now(),
            signing: Default::default(),
            web,
        };
        *a.kept.lock().unwrap() = read(&a.file).and_then(|b| a.load(&b)).map(Kept::new);
        a.signed.store(a.kept.lock().unwrap().is_some(), SeqCst);
        a
    }
    pub fn signed_in(&self) -> bool {
        self.signed.load(SeqCst)
    }

    /// Opens Spotify's page with `open` and waits for the browser to come back, for five minutes at most. Another
    /// sign-in that still waits is cancelled.
    pub fn sign_in(&self, words: &Words, open: impl FnOnce(&str) -> bool) -> Result<(), Trouble> {
        self.sign_in_within(LIMIT, words, open)
    }
    fn sign_in_within(&self, limit: Duration, words: &Words, open: impl FnOnce(&str) -> bool) -> Result<(), Trouble> {
        let (tell, hear) = channel();
        let turn = {
            let mut s = self.signing.lock().unwrap();
            if let Some(other) = s.1.replace(tell.clone()) {
                let _ = other.send(Err(Trouble::Cancelled));
            }
            s.0 += 1;
            s.0
        };
        let r = self.first_tokens(limit, words, open, tell, hear);
        // Held until the end, so that nobody disconnects in between and is connected afterwards.
        let mut kept = self.kept.lock().unwrap();
        {
            let mut s = self.signing.lock().unwrap();
            if s.0 != turn || s.1.take().is_none() {
                return Err(Trouble::Cancelled);
            }
        }
        let t = r?;
        let _disk = DISK.lock().unwrap();
        if !self.write(&t) {
            return Err(Trouble::Local);
        }
        *kept = Some(Kept::new(t));
        self.signed.store(true, SeqCst);
        Ok(())
    }
    fn first_tokens(&self, limit: Duration, words: &Words, open: impl FnOnce(&str) -> bool, tell: Sender<Said>, hear: Receiver<Said>) -> Result<Tokens, Trouble> {
        // Better to hear it now than after typing a password.
        self.rested(Place::Tokens)?;
        let (verifier, state) = (random()?, random()?);
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| Trouble::Local)?;
        let port = listener.local_addr().map_err(|_| Trouble::Local)?.port();
        let page = sign_in_page(&self.client, port, &state, &challenge(&verifier)?);
        let code = listen(listener, state, words, tell, hear, limit, || open(&page))?;
        let answer = self.send(&Ask::exchange(&self.client, &code, &verifier, port), None)?;
        Tokens::read(&answer, &self.client, None, now()).ok_or(Trouble::Unclear)
    }
    /// End the sign-in that runs, if one does. Once its tokens are being written it is too late for that.
    pub fn cancel(&self) {
        if let Some(s) = self.signing.lock().unwrap().1.take() {
            let _ = s.send(Err(Trouble::Cancelled));
        }
    }
    /// Forget the account. Spotify still lists the app among those that were let in; only the user can change that, there.
    pub fn disconnect(&self) -> Result<(), Trouble> {
        self.cancel();
        let mut kept = self.kept.lock().unwrap();
        *kept = None;
        self.signed.store(false, SeqCst);
        delete(&self.file)
    }

    /// What Spotify plays, on whichever device. An episode of a podcast is a song without an `id`.
    pub fn playing(&self) -> Result<Option<Song>, Trouble> {
        playing(&self.ask(&Ask::playing())?)
    }
    /// The song Windows says is playing, as Spotify knows it, and whether it is liked. Two requests.
    pub fn liked(&self, title: &str, artist: &str) -> Result<(Song, bool), Trouble> {
        let (song, id) = self.same(title, artist)?;
        Ok((song, liked(&self.ask(&Ask::liked(&id))?).ok_or(Trouble::Unclear)?))
    }
    /// Like it, or take that back. It is compared again, because another one may have begun. Two requests.
    pub fn like(&self, title: &str, artist: &str, on: bool) -> Result<Song, Trouble> {
        let (song, id) = self.same(title, artist)?;
        self.ask(&Ask::like(&id, on)).map(|_| song)
    }
    fn same(&self, title: &str, artist: &str) -> Result<(Song, SongId), Trouble> {
        let song = self.playing()?.ok_or(Trouble::Nothing)?;
        if !same_song(title, artist, &song) {
            return Err(Trouble::OtherSong);
        }
        let id = song.id.clone().ok_or(Trouble::Nothing)?;
        Ok((song, id))
    }
    pub fn queue(&self) -> Result<Queue, Trouble> {
        queue(&self.ask(&Ask::queue())?).ok_or(Trouble::Unclear)
    }
    pub fn devices(&self) -> Result<Vec<Device>, Trouble> {
        devices(&self.ask(&Ask::devices())?).ok_or(Trouble::Unclear)
    }
    /// Go on playing there, or stay paused. Takes the `id` of a device that was just listed; they do not last. Spotify says yes before it
    /// has happened: only `devices` tells whether it did.
    pub fn move_to(&self, device: &str) -> Result<(), Trouble> {
        self.ask(&Ask::move_to(device)).map(|_| ())
    }

    fn ask(&self, a: &Ask) -> Result<String, Trouble> {
        self.rested(a.place)?;
        let token = self.token(None)?;
        match self.send(a, Some(&token)) {
            // It was not good any more, whatever the clock says. Nothing has been done yet, so once more.
            Err(Trouble::Ended) => {
                let token = self.token(Some(&token))?;
                self.send(a, Some(&token)).inspect_err(|t| {
                    if *t == Trouble::Ended {
                        self.forget(&token);
                    }
                })
            }
            r => r,
        }
    }
    /// An access token that is good now. `bad` is one that was just turned down.
    fn token(&self, bad: Option<&Secret>) -> Result<Secret, Trouble> {
        let good = |t: &Tokens| !t.due(now()) && !bad.is_some_and(|b| b.is(t.access().show()));
        let kept = || self.kept.lock().unwrap().clone().ok_or(Trouble::SignedOut);
        let t = kept()?.tokens;
        if good(&t) {
            return Ok(t.access().clone());
        }
        let _turn = self.renewing.lock().unwrap();
        for _ in 0..3 {
            // Whoever had the turn before has probably done the work already.
            let old = kept()?;
            if good(&old.tokens) {
                return Ok(old.tokens.access().clone());
            }
            let still = |k: &Option<Kept>| k.as_ref().is_some_and(|k| k.tokens.access().is(old.tokens.access().show()));
            // Or another copy of the program has.
            let found = self.look(&old.filed);
            if !matches!(found, Found::Same | Found::Busy) {
                let mut kept = self.kept.lock().unwrap();
                if still(&kept) {
                    self.follow(&mut kept, found)?;
                }
                continue;
            }
            match self.send(&Ask::renew(&self.client, old.tokens.refresh()), None) {
                Ok(answer) => {
                    let new = Tokens::read(&answer, &self.client, Some(old.tokens.refresh()), now()).ok_or(Trouble::Unclear)?;
                    let mut kept = self.kept.lock().unwrap();
                    // Disconnected in the meantime, or connected anew: then these are not wanted.
                    if !still(&kept) {
                        continue;
                    }
                    let _disk = DISK.lock().unwrap();
                    let found = self.look(&old.filed);
                    if !matches!(found, Found::Same | Found::Busy) {
                        self.follow(&mut kept, found)?;
                        continue;
                    }
                    // If it cannot be written, it is at least good until the program ends.
                    let filed = if matches!(found, Found::Same) && self.write(&new) { new.access().clone() } else { old.filed };
                    let access = new.access().clone();
                    *kept = Some(Kept { tokens: new, filed });
                    return Ok(access);
                }
                // Another copy may have been faster, and not have written it down yet.
                Err(Trouble::Ended) => {
                    let found = [0, 100, 200, 300, 400].iter().find_map(|wait| {
                        std::thread::sleep(Duration::from_millis(*wait));
                        Some(self.look(&old.filed)).filter(|f| !matches!(f, Found::Same | Found::Busy))
                    });
                    let Some(found) = found else {
                        self.forget(old.tokens.access());
                        return Err(Trouble::Ended);
                    };
                    let mut kept = self.kept.lock().unwrap();
                    if still(&kept) {
                        self.follow(&mut kept, found)?;
                    }
                }
                Err(t) => return Err(t),
            }
        }
        Err(Trouble::Unclear)
    }
    /// Take over what somebody else has done to the file.
    fn follow(&self, kept: &mut Option<Kept>, found: Found) -> Result<(), Trouble> {
        match found {
            Found::Newer(t) => *kept = Some(Kept::new(t)),
            Found::Gone => {
                *kept = None;
                self.signed.store(false, SeqCst);
                return Err(Trouble::SignedOut);
            }
            Found::Same | Found::Busy => {}
        }
        Ok(())
    }
    /// Tokens Spotify does not take any more go, unless there are others by now, here or in the file.
    fn forget(&self, access: &Secret) {
        let mut kept = self.kept.lock().unwrap();
        if let Some(k) = kept.take_if(|k| k.tokens.access().is(access.show())) {
            self.signed.store(false, SeqCst);
            let _disk = DISK.lock().unwrap();
            match self.look(&k.filed) {
                Found::Same => drop(erase(&self.file)),
                Found::Newer(t) => {
                    *kept = Some(Kept::new(t));
                    self.signed.store(true, SeqCst);
                }
                Found::Gone | Found::Busy => {}
            }
        }
    }

    fn rested(&self, place: Place) -> Result<(), Trouble> {
        self.rests.lock().unwrap().check(place, self.start.elapsed().as_secs()).map_or(Ok(()), Err)
    }
    /// One request. Nothing is tried again here: somebody pressed a button and can do so once more.
    fn send(&self, a: &Ask, token: Option<&Secret>) -> Result<String, Trouble> {
        self.rested(a.place)?;
        if token.is_some() != a.takes_token() {
            return Err(Trouble::Unclear);
        }
        let bearer = token.map(|t| format!("Bearer {}", t.show()));
        let mut headers = vec![("Accept", "application/json")];
        if !a.body.is_empty() {
            headers.push(("Content-Type", a.content_type()));
        }
        headers.extend(bearer.as_deref().map(|b| ("Authorization", b)));
        let r = (self.web)(&web::Request { method: a.method, url: &a.url, headers: &headers, body: &a.body }).map_err(|_| Trouble::Offline)?;
        if (200..300).contains(&r.code) {
            return Ok(r.body);
        }
        let t = trouble(a.place, r.code, &r.body, r.wait.as_deref());
        // A second more, because the seconds are cut off.
        self.rests.lock().unwrap().note(a.place, t, self.start.elapsed().as_secs() + 1);
        Err(t)
    }

    fn look(&self, filed: &Secret) -> Found {
        match read(&self.file).map(|b| self.load(&b)) {
            Some(Some(t)) if filed.is(t.access().show()) => Found::Same,
            Some(Some(t)) => Found::Newer(t),
            Some(None) => Found::Gone,
            None => Found::Busy,
        }
    }
    fn load(&self, b: &[u8]) -> Option<Tokens> {
        Tokens::load(&unseal(b)?, &self.client)
    }
    fn write(&self, t: &Tokens) -> bool {
        seal(&t.save()).is_some_and(|b| patiently(|| write_atomic(&self.file, &b)))
    }
}

/// What the threads at our port share.
struct Door {
    /// Gone once nobody is waited for.
    listener: Mutex<Option<Arc<TcpListener>>>,
    /// Good for one answer.
    state: Mutex<Option<Secret>>,
    words: Words,
    tell: Sender<Said>,
}
/// Closes the port, whatever has ended the wait.
struct Close {
    door: Arc<Door>,
    at: SocketAddr,
}
impl Drop for Close {
    fn drop(&mut self) {
        self.door.state.lock().unwrap_or_else(PoisonError::into_inner).take();
        let port = self.door.listener.lock().unwrap_or_else(PoisonError::into_inner).take().map(|l| Arc::downgrade(&l));
        // Nothing but a visitor wakes up a thread that waits for one.
        for _ in 0..50 {
            if port.as_ref().is_none_or(|p| p.strong_count() == 0) {
                break;
            }
            let _ = TcpStream::connect_timeout(&self.at, Duration::from_millis(200));
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
/// Waits at our port until the browser has come back, somebody cancels, or the time is up. The port is closed afterwards.
fn listen(listener: TcpListener, state: Secret, words: &Words, tell: Sender<Said>, hear: Receiver<Said>, limit: Duration, open: impl FnOnce() -> bool) -> Said {
    let at = listener.local_addr().map_err(|_| Trouble::Local)?;
    let door = Arc::new(Door { listener: Mutex::new(Some(Arc::new(listener))), state: Mutex::new(Some(state)), words: words.clone(), tell });
    let _close = Close { door: door.clone(), at };
    for _ in 0..DOORS {
        let door = door.clone();
        thread("spotify", move || attend(&door));
    }
    if open() {
        hear.recv_timeout(limit).unwrap_or(Err(Trouble::TooLate))
    } else {
        Err(Trouble::NoBrowser)
    }
}
fn attend(door: &Door) {
    loop {
        let Some(l) = door.listener.lock().unwrap().clone() else { return };
        let visitor = l.accept();
        // Not held any longer: a slow visitor must not keep the port open.
        drop(l);
        match visitor {
            Ok((c, _)) => serve(door, c),
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}
fn serve(door: &Door, mut c: TcpStream) {
    // Whoever is too slow or has too much to say gets no answer at all.
    let Some(r) = request(&mut c) else { return };
    let h = {
        let mut state = door.state.lock().unwrap();
        let h = state.as_ref().map_or(Heard::Nothing, |s| heard(&r, s));
        if !matches!(h, Heard::Nothing | Heard::Stranger) {
            *state = None;
        }
        h
    };
    let _ = c.set_write_timeout(Some(PATIENCE));
    let _ = c.write_all(reply(&h, &door.words).as_bytes()).and_then(|_| c.shutdown(Shutdown::Write));
    let _ = door.tell.send(match h {
        Heard::Code(code) => Ok(code),
        Heard::Declined => Err(Trouble::Declined),
        Heard::Failed => Err(Trouble::Theirs),
        Heard::Nothing | Heard::Stranger => return,
    });
}
/// The head of a request, all of it, or the browser would be told that the connection broke.
fn request(c: &mut TcpStream) -> Option<Vec<u8>> {
    let start = Instant::now();
    let mut got = vec![];
    let mut b = [0u8; 4096];
    loop {
        let left = PATIENCE.checked_sub(start.elapsed()).filter(|l| !l.is_zero())?;
        c.set_read_timeout(Some(if got.is_empty() { left.min(SILENCE) } else { left })).ok()?;
        let n = c.read(&mut b).ok().filter(|n| *n > 0)?;
        // The end may have come in two pieces.
        let from = got.len().saturating_sub(3);
        got.extend_from_slice(&b[..n]);
        if got.len() > LONGEST {
            return None;
        }
        if got[from..].windows(4).any(|w| w == b"\r\n\r\n") {
            return Some(got);
        }
    }
}

/// 256 bits nobody can guess, as text.
fn random() -> Result<Secret, Trouble> {
    let mut b = [0u8; 32];
    unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok().map_err(|_| Trouble::Local)?;
    Ok(Secret::new(base64url(&b)))
}
/// The SHA-256 of a verifier.
fn challenge(verifier: &Secret) -> Result<[u8; 32], Trouble> {
    let mut sum = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, verifier.show().as_bytes(), &mut sum) }.ok().map_err(|_| Trouble::Local)?;
    Ok(sum)
}

/// Encrypt for the user who is signed in to Windows. Nobody is asked anything.
fn seal(b: &[u8]) -> Option<Vec<u8>> {
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe { CryptProtectData(&blob(b)?, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()? };
    Some(taken(out))
}
fn unseal(b: &[u8]) -> Option<Vec<u8>> {
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe { CryptUnprotectData(&blob(b)?, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()? };
    Some(taken(out))
}
/// Windows only reads from it.
fn blob(b: &[u8]) -> Option<CRYPT_INTEGER_BLOB> {
    Some(CRYPT_INTEGER_BLOB { cbData: b.len().try_into().ok()?, pbData: b.as_ptr() as _ })
}
/// Copies what Windows has allocated, and leaves nothing of it behind.
fn taken(b: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    if b.pbData.is_null() {
        return vec![];
    }
    // SAFETY: both calls above hand over a block of this length that is ours to free.
    unsafe {
        let block = std::slice::from_raw_parts_mut(b.pbData, b.cbData as usize);
        let v = block.to_vec();
        block.fill(0);
        LocalFree(Some(HLOCAL(b.pbData as _)));
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    const ID: &str = "0123456789abcdef0123456789abcdef";
    const SONG: &str = r#"{"item":{"name":"One","uri":"spotify:track:7a3LWj5xSFhFRYmztS8wgK","artists":[{"name":"A"}]}}"#;
    fn words() -> Words {
        Words { done: "Go back".into(), failed: "Not connected".into() }
    }
    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("smooth-spotify-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }
    fn answer(code: u32, body: &str) -> crate::Result<web::Answer> {
        Ok(web::Answer { code, wait: None, body: body.into() })
    }
    fn tokens(n: usize) -> String {
        format!(r#"{{"access_token":"access{n}","token_type":"Bearer","expires_in":3600,"refresh_token":"refresh{n}"}}"#)
    }
    /// An account whose Spotify is `f`: it gets the method, the address, the token and the body.
    fn account(dir: &Path, f: impl Fn(&str, &str, &str, &str) -> crate::Result<web::Answer> + Send + Sync + 'static) -> Account {
        let web = move |r: &web::Request| {
            let token = r.headers.iter().find(|h| h.0 == "Authorization").map_or("", |h| h.1.strip_prefix("Bearer ").unwrap());
            assert!(token.is_empty() || r.url.starts_with("https://api.spotify.com/v1/"));
            f(r.method, r.url, token, r.body)
        };
        Account::with(ClientId::parse(ID).unwrap(), dir.join("spotify.bin"), Box::new(web))
    }
    /// One that has signed in already, with tokens that are good (`secs`) or not.
    fn signed_in(dir: &Path, secs: i64, f: impl Fn(&str, &str, &str, &str) -> crate::Result<web::Answer> + Send + Sync + 'static) -> Account {
        let t = Tokens::read(&tokens(0).replace("3600", &secs.to_string()), &ClientId::parse(ID).unwrap(), None, now()).unwrap();
        write_atomic(&dir.join("spotify.bin"), &seal(&t.save()).unwrap()).unwrap();
        let a = account(dir, f);
        assert!(a.signed_in());
        a
    }
    /// For tests in which `DISK` is held for long, or that count on not having to wait for it.
    fn alone() -> std::sync::MutexGuard<'static, ()> {
        static ALONE: Mutex<()> = Mutex::new(());
        ALONE.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// The refresh token in the file.
    fn kept_by(a: &Account) -> String {
        a.load(&std::fs::read(&a.file).unwrap()).unwrap().refresh().show().into()
    }
    /// Keeps others from deleting a file, and from writing to it unless `share` is 3.
    fn hold(p: &Path, share: u32) -> std::fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().read(true).share_mode(share).open(p).unwrap()
    }
    fn state_of(page: &str) -> (u16, String) {
        let port = page.split("127.0.0.1%3A").nth(1).unwrap().split('%').next().unwrap().parse().unwrap();
        (port, page.split("&state=").nth(1).unwrap().split('&').next().unwrap().into())
    }
    /// What a browser gets to see. Empty if it is hung up on.
    fn visit(port: u16, request: &str) -> String {
        let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let _ = c.write_all(request.as_bytes());
        let mut all = vec![];
        let _ = c.read_to_end(&mut all);
        String::from_utf8(all).unwrap()
    }
    fn get(port: u16, target: &str) -> String {
        visit(port, &format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"))
    }
    fn closed(port: u16) -> bool {
        TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), Duration::from_millis(500)).is_err()
    }

    /// The example in appendix B of RFC 7636.
    #[test]
    fn the_challenge() {
        assert_eq!(base64url(&challenge(&Secret::new("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk")).unwrap()), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }
    #[test]
    fn random_text_is_long_and_never_the_same() {
        let all: std::collections::HashSet<String> = (0..100).map(|_| random().unwrap().show().to_string()).collect();
        assert!(all.len() == 100 && all.iter().all(|s| s.len() == 43 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')));
    }
    #[test]
    fn sealed_and_opened() {
        let text = b"made-up token, made-up token";
        let mut s = seal(text).unwrap();
        assert!(!s.windows(7).any(|w| w == &text[..7]));
        assert_eq!(unseal(&s).as_deref(), Some(&text[..]));
        let middle = s.len() / 2;
        s[middle] ^= 1;
        assert_eq!((unseal(&s), unseal(b""), unseal(b"made-up")), (None, None, None));
    }

    /// Everything that may turn up at the port while a sign-in runs, and then the browser.
    #[test]
    fn signing_in() {
        let dir = folder("in");
        let asked = Arc::new(Mutex::new(vec![]));
        let heard = asked.clone();
        let a = account(&dir, move |m, url, token, body| {
            heard.lock().unwrap().push(format!("{m} {url} {token} {body}"));
            answer(200, &tokens(1))
        });
        let used = AtomicUsize::new(0);
        let mut browser = None;
        let r = a.sign_in(&words(), |page| {
            assert!(page.starts_with("https://accounts.spotify.com/authorize?"));
            let (port, state) = state_of(page);
            used.store(port as usize, SeqCst);
            // Only this computer, and only by this address, is let in.
            for other in ["127.0.0.2", "::1"] {
                let at: std::net::IpAddr = other.parse().unwrap();
                assert!(TcpStream::connect_timeout(&(at, port).into(), Duration::from_millis(300)).is_err(), "{other}");
            }
            browser = Some(std::thread::spawn(move || {
                // These stay silent, or never finish, and do not keep anybody waiting.
                let silent = TcpStream::connect(("127.0.0.1", port)).unwrap();
                let mut slow = TcpStream::connect(("127.0.0.1", port)).unwrap();
                slow.write_all(format!("GET /callback?code=slow&state={state} HTTP/1.1\r\n").as_bytes()).unwrap();
                let start = Instant::now();
                assert!(get(port, &format!("/favicon.ico?code=x&state={state}")).starts_with("HTTP/1.1 404 "));
                assert!(get(port, "/callback?code=x&state=wrong").starts_with("HTTP/1.1 400 "));
                assert!(get(port, "/callback?error=access_denied").starts_with("HTTP/1.1 400 "));
                assert!(visit(port, &format!("POST /callback?code=x&state={state} HTTP/1.1\r\nContent-Length: 0\r\n\r\n")).starts_with("HTTP/1.1 404 "));
                assert_eq!(visit(port, &format!("GET /callback?code=x&state={state} HTTP/1.1\r\nCookie: {}\r\n\r\n", "x".repeat(LONGEST))), "");
                assert_eq!(visit(port, &"x".repeat(LONGEST + 1)), "");
                assert!(start.elapsed() < PATIENCE, "{:?}", start.elapsed());
                let r = get(port, &format!("/callback?code=THECODE&state={state}"));
                assert!(r.starts_with("HTTP/1.1 200 OK\r\n") && r.contains("Go back") && !r.contains("THECODE") && !r.contains(&state), "{r}");
                // The state is used up.
                if let Ok(mut c) = TcpStream::connect(("127.0.0.1", port)) {
                    let _ = c.write_all(format!("GET /callback?code=again&state={state} HTTP/1.1\r\n\r\n").as_bytes());
                    let mut s = String::new();
                    let _ = c.read_to_string(&mut s);
                    assert!(!s.contains("Go back"), "{s}");
                }
                drop((silent, slow));
            }));
            true
        });
        browser.unwrap().join().unwrap();
        assert_eq!(r, Ok(()));
        assert!(a.signed_in() && closed(used.load(SeqCst) as u16));
        let asked = asked.lock().unwrap().clone();
        assert_eq!(asked.len(), 1);
        assert!(asked[0].starts_with("POST https://accounts.spotify.com/api/token  grant_type=authorization_code&code=THECODE&redirect_uri=http%3A%2F%2F127.0.0.1%3A"), "{}", asked[0]);
        // What is on the disk says nothing, and is enough for the next start.
        let kept = std::fs::read(&a.file).unwrap();
        assert!(!["access1", "refresh1", ID].iter().any(|s| kept.windows(s.len()).any(|w| w == s.as_bytes())));
        assert!(account(&dir, |_, _, _, _| unreachable!()).signed_in());
        assert!(!Account::with(ClientId::parse(&ID.replace('0', "1")).unwrap(), a.file.clone(), Box::new(|_| unreachable!())).signed_in());
        assert_eq!(a.disconnect(), Ok(()));
        assert!(!a.signed_in() && !a.file.exists() && scraps(&a.file).is_empty());
        assert_eq!((a.queue(), a.disconnect()), (Err(Trouble::SignedOut), Ok(())));
        std::fs::remove_dir_all(dir).unwrap();
    }
    /// A slow visitor is hung up on.
    #[test]
    fn patience_ends() {
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let mut c = TcpStream::connect(l.local_addr().unwrap()).unwrap();
        let mut s = l.accept().unwrap().0;
        // A byte now and then does not buy more time.
        let t = std::thread::spawn(move || {
            while c.write_all(b"x").is_ok() {
                std::thread::sleep(Duration::from_millis(200));
            }
        });
        let start = Instant::now();
        assert!(request(&mut s).is_none());
        assert!((PATIENCE - Duration::from_millis(100)..PATIENCE * 2).contains(&start.elapsed()));
        drop(s);
        t.join().unwrap();
    }
    #[test]
    fn sign_ins_that_come_to_nothing() {
        let dir = folder("nothing");
        let a = Arc::new(account(&dir, |_, _, _, _| answer(400, r#"{"error":"invalid_client"}"#)));
        let port = AtomicUsize::new(0);
        let short = Duration::from_millis(300);
        let run = |limit, then: &dyn Fn(u16, String) -> bool| {
            let r = a.sign_in_within(limit, &words(), |page| {
                let (p, state) = state_of(page);
                port.store(p as usize, SeqCst);
                then(p, state)
            });
            assert!(closed(port.load(SeqCst) as u16) && !a.signed_in());
            r
        };
        let start = Instant::now();
        assert_eq!(run(short, &|_, _| true), Err(Trouble::TooLate));
        assert!(start.elapsed() < Duration::from_secs(3));
        assert_eq!(run(LIMIT, &|_, _| false), Err(Trouble::NoBrowser));
        assert_eq!(run(LIMIT, &|p, s| get(p, &format!("/callback?error=access_denied&state={s}")).contains("Not connected")), Err(Trouble::Declined));
        assert_eq!(run(LIMIT, &|p, s| get(p, &format!("/callback?error=server_error&state={s}")).contains("Not connected")), Err(Trouble::Theirs));
        assert_eq!(run(LIMIT, &|p, s| get(p, &format!("/callback?code=x&state={s}")).contains("Go back")), Err(Trouble::BadClient));
        // A stranger who refuses in the user's name is not believed.
        assert_eq!(run(short, &|p, _| get(p, "/callback?error=access_denied&state=x").contains("400")), Err(Trouble::TooLate));
        let other = a.clone();
        assert_eq!(
            run(LIMIT, &|_, _| {
                let other = other.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(100));
                    other.cancel();
                });
                true
            }),
            Err(Trouble::Cancelled)
        );
        // Somebody closed the browser and tries again: the first one gives up at once.
        let first = a.clone();
        let (tx, rx) = channel();
        let t = std::thread::spawn(move || first.sign_in(&words(), |_| tx.send(()).is_ok()));
        rx.recv().unwrap();
        assert_eq!(run(short, &|_, _| true), Err(Trouble::TooLate));
        assert_eq!(t.join().unwrap(), Err(Trouble::Cancelled));
        assert!(!dir.exists(), "nothing was written");
    }
    #[test]
    fn cancelled_while_the_tokens_are_on_their_way() {
        let dir = folder("late");
        let me: Arc<Mutex<Option<Arc<Account>>>> = Default::default();
        let who = me.clone();
        let a = Arc::new(account(&dir, move |_, _, _, _| {
            who.lock().unwrap().as_ref().unwrap().disconnect().unwrap();
            answer(200, &tokens(1))
        }));
        *me.lock().unwrap() = Some(a.clone());
        let r = a.sign_in(&words(), |page| {
            let (p, s) = state_of(page);
            get(p, &format!("/callback?code=x&state={s}")).contains("Go back")
        });
        assert_eq!((r, a.signed_in(), a.file.exists()), (Err(Trouble::Cancelled), false, false));
        me.lock().unwrap().take();
    }

    #[test]
    fn tokens_are_renewed_once_for_all() {
        let dir = folder("once");
        let renewed = Arc::new(AtomicUsize::new(0));
        let n = renewed.clone();
        let a = signed_in(&dir, 0, move |_, url, token, body| {
            if url.ends_with("/api/token") {
                assert!(body.contains("refresh_token=refresh0&"), "used twice: {body}");
                std::thread::sleep(Duration::from_millis(50));
                return answer(200, &tokens(n.fetch_add(1, SeqCst) + 1));
            }
            assert_eq!(token, "access1");
            answer(200, r#"{"devices":[]}"#)
        });
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| assert_eq!(a.devices(), Ok(vec![])));
            }
        });
        assert_eq!(renewed.load(SeqCst), 1);
        // The new pair is what the next start finds.
        assert_eq!(kept_by(&a), "refresh1");
        std::fs::remove_dir_all(dir).unwrap();
    }
    /// The clock says the token is good, Spotify says it is not.
    #[test]
    fn a_token_that_is_turned_down() {
        let dir = folder("down");
        let a = signed_in(&dir, 3600, |_, url, token, _| match (url.ends_with("/api/token"), token) {
            (true, _) => answer(200, r#"{"access_token":"fresh","token_type":"Bearer","expires_in":3600}"#),
            (_, "fresh") => answer(200, r#"{"queue":[]}"#),
            _ => answer(401, ""),
        });
        assert_eq!(a.queue(), Ok(Queue::default()));
        // No new one came with it, so the old one stays.
        assert_eq!(kept_by(&a), "refresh0");
        // And if the new one does not help either, that is the end of it.
        let asked = Arc::new(AtomicUsize::new(0));
        let n = asked.clone();
        let a = signed_in(&dir, 3600, move |_, url, _, _| {
            n.fetch_add(1, SeqCst);
            if url.ends_with("/api/token") {
                answer(200, &tokens(5))
            } else {
                answer(401, "")
            }
        });
        assert_eq!((a.queue(), asked.load(SeqCst), a.signed_in(), a.file.exists()), (Err(Trouble::Ended), 3, false, false));
        assert_eq!(a.queue(), Err(Trouble::SignedOut));
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn revoked_or_only_unlucky() {
        let dir = folder("revoked");
        let a = signed_in(&dir, 0, |_, _, _, _| answer(400, r#"{"error":"invalid_grant","error_description":"Refresh token revoked"}"#));
        assert_eq!((a.queue(), a.signed_in(), a.file.exists()), (Err(Trouble::Ended), false, false));
        // Without a network, or with trouble at Spotify, the sign-in stays.
        let a = signed_in(&dir, 0, |_, _, _, _| answer(503, ""));
        assert_eq!((a.queue(), a.signed_in(), a.file.exists()), (Err(Trouble::Theirs), true, true));
        let a = signed_in(&dir, 0, |_, _, _, _| Err(windows::Win32::Foundation::E_FAIL.into()));
        assert_eq!((a.queue(), a.signed_in(), a.file.exists()), (Err(Trouble::Offline), true, true));
        std::fs::remove_dir_all(dir).unwrap();
    }
    /// Two copies of the program share a file. The slower one takes over what the other got.
    #[test]
    fn another_copy_was_faster() {
        let dir = folder("two");
        let web = |_: &str, url: &str, token: &str, body: &str| match (url.ends_with("/api/token"), token) {
            (true, _) if body.contains("refresh0") => unreachable!("it is used up, as the file shows"),
            (_, "access7") => answer(200, r#"{"queue":[]}"#),
            _ => unreachable!(),
        };
        let a = signed_in(&dir, 0, web);
        let t = Tokens::read(&tokens(7), &a.client, None, now()).unwrap();
        assert!(a.write(&t));
        assert_eq!((a.queue(), a.signed_in()), (Ok(Queue::default()), true));
        std::fs::remove_dir_all(dir).unwrap();
    }
    /// Both have sent the same token before either has an answer, and the one that wins is slow to write it down.
    #[test]
    fn two_copies_renew_at_once() {
        let _alone = alone();
        let dir = folder("both");
        let (gate, first) = (std::sync::Barrier::new(2), AtomicBool::new(true));
        let web = Arc::new(move |url: &str, body: &str| {
            if !url.ends_with("/api/token") {
                return answer(200, r#"{"queue":[]}"#);
            }
            assert!(body.contains("refresh0"));
            gate.wait();
            if !first.swap(false, SeqCst) {
                return answer(400, r#"{"error":"invalid_grant"}"#);
            }
            std::thread::sleep(Duration::from_millis(150));
            answer(200, &tokens(1))
        });
        let (x, y) = (web.clone(), web);
        let a = signed_in(&dir, 0, move |_, url, _, body| x(url, body));
        let b = account(&dir, move |_, url, _, body| y(url, body));
        std::thread::scope(|s| {
            for one in [&a, &b] {
                s.spawn(|| assert_eq!((one.queue(), one.signed_in()), (Ok(Queue::default()), true)));
            }
        });
        assert_eq!(kept_by(&a), "refresh1");
        std::fs::remove_dir_all(dir).unwrap();
    }
    /// Whoever still has the old tokens neither brings back an account nor replaces the one that came after it.
    #[test]
    fn an_old_account_changes_nothing() {
        let dir = folder("old");
        let file = dir.join("spotify.bin");
        let other = ClientId::parse(&ID.replace('0', "1")).unwrap();
        let theirs = Tokens::read(&tokens(9), &other, None, now()).unwrap();
        for anew in [false, true] {
            let change = {
                let (file, theirs) = (file.clone(), theirs.clone());
                move || if anew { write_atomic(&file, &seal(&theirs.save()).unwrap()).unwrap() } else { delete(&file).unwrap() }
            };
            // Before it renews its tokens, and while it does.
            for before in [true, false] {
                let during = change.clone();
                let a = signed_in(&dir, 0, move |_, url, _, _| {
                    assert!(!before && url.ends_with("/api/token"));
                    during();
                    answer(200, &tokens(1))
                });
                if before {
                    change();
                }
                assert_eq!((a.queue(), a.signed_in(), file.exists()), (Err(Trouble::SignedOut), false, anew));
                if anew {
                    assert!(Account::with(other.clone(), file.clone(), Box::new(|_| unreachable!())).signed_in());
                }
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
    /// What could not be written is still good, and is not taken for older than what is in the file.
    #[test]
    fn a_file_that_cannot_be_written() {
        let _alone = alone();
        let dir = folder("held");
        let n = AtomicUsize::new(0);
        let a = signed_in(&dir, 0, move |_, url, _, body| {
            if !url.ends_with("/api/token") {
                return answer(200, r#"{"queue":[]}"#);
            }
            let turn = n.fetch_add(1, SeqCst);
            assert!(body.contains(&format!("refresh{turn}&")), "{body}");
            answer(200, &tokens(turn + 1).replace("3600", "0"))
        });
        let held = hold(&a.file, 1);
        assert_eq!((a.queue(), kept_by(&a).as_str()), (Ok(Queue::default()), "refresh0"));
        drop(held);
        assert_eq!((a.queue(), kept_by(&a).as_str()), (Ok(Queue::default()), "refresh2"));
        std::fs::remove_dir_all(dir).unwrap();
    }
    /// The program was ended, or the power was gone, between writing the tokens and giving them their name.
    #[test]
    fn what_was_cut_short_goes_too() {
        let dir = folder("scraps");
        let a = signed_in(&dir, 3600, |_, _, _, _| unreachable!());
        let left = ["spotify.bin.1234.0.tmp", "spotify.bin.98.17.tmp"].map(|f| dir.join(f));
        let others = dir.join("todos.json.98.18.tmp");
        left.iter().chain([&others]).for_each(|f| assert!(std::fs::copy(&a.file, f).is_ok()));
        assert_eq!(a.disconnect(), Ok(()));
        assert!(!a.file.exists() && !left.iter().any(|f| f.exists()) && others.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
    /// At the start of Windows everybody wants to look at everything.
    #[test]
    fn a_file_that_somebody_holds_for_a_moment() {
        let _alone = alone();
        let dir = folder("moment");
        let a = signed_in(&dir, 3600, |_, _, _, _| unreachable!());
        let held = hold(&a.file, 0);
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(100));
                drop(held);
            });
            assert!(account(&dir, |_, _, _, _| unreachable!()).signed_in());
        });
        // One that is not there is not waited for.
        std::fs::remove_dir_all(&dir).unwrap();
        let start = Instant::now();
        assert!(!account(&dir, |_, _, _, _| unreachable!()).signed_in() && start.elapsed() < Duration::from_millis(50));
    }
    #[test]
    fn only_the_tokens_of_another_app_go() {
        let _alone = alone();
        let dir = folder("others");
        let a = signed_in(&dir, 3600, |_, _, _, _| unreachable!());
        let other = ClientId::parse(&"f".repeat(32)).unwrap();
        assert_eq!((delete_others(&a.file, &a.client), a.file.exists()), (Ok(()), true));
        // Nobody can say whose they are.
        let held = hold(&a.file, 0);
        assert_eq!(delete_others(&a.file, &other), Ok(()));
        drop(held);
        assert!(a.file.exists());
        assert_eq!((delete_others(&a.file, &other), a.file.exists()), (Ok(()), false));
        assert_eq!(delete_others(&a.file, &other), Ok(()));
        std::fs::write(&a.file, "no tokens").unwrap();
        assert_eq!((delete_others(&a.file, &other), a.file.exists()), (Ok(()), true));
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn a_file_that_cannot_be_deleted() {
        let _alone = alone();
        let dir = folder("stuck");
        let a = signed_in(&dir, 3600, |_, _, _, _| unreachable!());
        let held = hold(&a.file, 3);
        assert_eq!((a.disconnect(), account(&dir, |_, _, _, _| unreachable!()).signed_in()), (Ok(()), false));
        drop(held);
        // If nothing helps, it is said.
        let a = signed_in(&dir, 3600, |_, _, _, _| unreachable!());
        let held = hold(&a.file, 1);
        assert_eq!((a.disconnect(), a.signed_in()), (Err(Trouble::Local), false));
        drop(held);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn cancelling_never_waits() {
        let _alone = alone();
        let dir = folder("cancel");
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        write_atomic(&dir.join("spotify.bin"), b"x").unwrap();
        let a = account(&dir, move |_, _, _, _| {
            tx.lock().unwrap().send(()).unwrap();
            answer(200, &tokens(1))
        });
        // Writing takes until all the patience is used up.
        let held = hold(&a.file, 1);
        std::thread::scope(|s| {
            let t = s.spawn(|| {
                a.sign_in(&words(), |page| {
                    let (p, state) = state_of(page);
                    get(p, &format!("/callback?code=x&state={state}")).contains("Go back")
                })
            });
            rx.recv().unwrap();
            std::thread::sleep(Duration::from_millis(100));
            let start = Instant::now();
            a.cancel();
            assert!(start.elapsed() < Duration::from_millis(100), "{:?}", start.elapsed());
            assert!(!t.is_finished(), "it was still writing");
            assert_eq!(t.join().unwrap(), Err(Trouble::Local));
        });
        drop(held);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn a_silent_crowd() {
        let dir = folder("crowd");
        let a = account(&dir, |_, _, _, _| answer(200, &tokens(1)));
        let mut crowd = vec![];
        let start = Instant::now();
        let r = a.sign_in(&words(), |page| {
            let (port, state) = state_of(page);
            crowd.extend((0..20).map(|_| TcpStream::connect(("127.0.0.1", port)).unwrap()));
            get(port, &format!("/callback?code=x&state={state}")).contains("Go back")
        });
        assert_eq!(r, Ok(()));
        assert!(start.elapsed() < PATIENCE, "{:?}", start.elapsed());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn the_port_closes_even_after_a_panic() {
        let dir = folder("panic");
        let a = account(&dir, |_, _, _, _| unreachable!());
        let port = AtomicUsize::new(0);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            a.sign_in(&words(), |page| {
                port.store(state_of(page).0 as usize, SeqCst);
                panic!("made up")
            })
        }));
        assert!(r.is_err() && closed(port.load(SeqCst) as u16));
        // And the next one can begin.
        assert_eq!(a.sign_in(&words(), |_| false), Err(Trouble::NoBrowser));
    }
    #[test]
    fn disconnected_while_renewing() {
        let dir = folder("while");
        let me: Arc<Mutex<Option<Arc<Account>>>> = Default::default();
        let who = me.clone();
        let a = Arc::new(signed_in(&dir, 0, move |_, url, _, _| {
            assert!(url.ends_with("/api/token"));
            who.lock().unwrap().as_ref().unwrap().disconnect().unwrap();
            answer(200, &tokens(1))
        }));
        *me.lock().unwrap() = Some(a.clone());
        assert_eq!((a.queue(), a.signed_in(), a.file.exists()), (Err(Trouble::SignedOut), false, false));
        me.lock().unwrap().take();
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn a_damaged_file_is_none() {
        let dir = folder("damaged");
        for b in [&b""[..], b"rubbish", &seal(b"{}").unwrap(), &seal(b"\xff\xfe").unwrap()] {
            write_atomic(&dir.join("spotify.bin"), b).unwrap();
            let a = account(&dir, |_, _, _, _| unreachable!());
            assert_eq!((a.signed_in(), a.playing()), (false, Err(Trouble::SignedOut)));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn a_used_up_quota_is_left_alone() {
        let dir = folder("quota");
        let asked = Arc::new(AtomicUsize::new(0));
        let n = asked.clone();
        let a = signed_in(&dir, 3600, move |_, url, _, _| {
            n.fetch_add(1, SeqCst);
            if url.ends_with("/queue") {
                return Ok(web::Answer { code: 429, wait: Some("7200".into()), body: r#"{"error":{"status":429,"reason":"QUOTA_EXCEEDED"}}"#.into() });
            }
            answer(200, r#"{"devices":[]}"#)
        });
        assert_eq!(a.queue(), Err(Trouble::Quota(7200)));
        assert!(matches!(a.queue(), Err(Trouble::Quota(7199..=7201))) && asked.load(SeqCst) == 1, "not asked again");
        assert_eq!((a.devices(), asked.load(SeqCst)), (Ok(vec![]), 2));
        std::fs::remove_dir_all(dir).unwrap();
    }
    /// Only what was asked for is sent, and nothing is tried again by itself.
    #[test]
    fn moving_to_a_device() {
        let dir = folder("move");
        let asked = Arc::new(Mutex::new(vec![]));
        let log = asked.clone();
        let a = signed_in(&dir, 3600, move |m, url, _, body| {
            log.lock().unwrap().push(format!("{m} {} {body}", url.strip_prefix("https://api.spotify.com/v1/me/").unwrap()));
            match body {
                "" => answer(200, r#"{"devices":[{"id":"kitchen","name":"Kitchen","type":"Speaker"}]}"#),
                b if b.contains("kitchen") => answer(204, ""),
                b if b.contains("slow") => answer(202, ""),
                b if b.contains("barred") => answer(403, r#"{"error":{"status":403,"reason":"PREMIUM_REQUIRED"}}"#),
                b if b.contains("gone") => answer(404, r#"{"error":{"status":404,"message":"Device not found"}}"#),
                _ => Ok(web::Answer { code: 429, wait: Some("7".into()), body: String::new() }),
            }
        });
        assert_eq!(a.devices().unwrap()[0].name, "Kitchen");
        let went = ["kitchen", "slow", "barred", "gone", "much", "kitchen"].map(|d| a.move_to(d));
        assert_eq!(went[..5], [Ok(()), Ok(()), Err(Trouble::Forbidden), Err(Trouble::NotFound), Err(Trouble::Busy(7))]);
        // Nobody is asked during a pause.
        assert!(matches!(went[5], Err(Trouble::Busy(6..=8))));
        let put = |d: &str| format!(r#"PUT player {{"device_ids":["{d}"]}}"#);
        assert_eq!(*asked.lock().unwrap(), ["GET player/devices ".to_string(), put("kitchen"), put("slow"), put("barred"), put("gone"), put("much")]);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn likes_only_what_windows_means() {
        let dir = folder("like");
        let asked = Arc::new(Mutex::new(vec![]));
        let log = asked.clone();
        let a = signed_in(&dir, 3600, move |m, url, _, _| {
            log.lock().unwrap().push(format!("{m} {}", url.strip_prefix("https://api.spotify.com/v1/me/").unwrap()));
            match url {
                u if u.contains("/currently-playing?") => answer(200, SONG),
                u if u.contains("/contains") => answer(200, "[true]"),
                _ => answer(200, ""),
            }
        });
        let took = || std::mem::take(&mut *asked.lock().unwrap());
        assert_eq!(a.like("Two", "A", true).unwrap_err(), Trouble::OtherSong);
        assert_eq!(a.like("One", "B", false).unwrap_err(), Trouble::OtherSong);
        assert_eq!(took(), ["GET player/currently-playing?additional_types=track,episode"; 2]);
        assert!(a.liked("One", "A").unwrap().1);
        a.like("One", "A", true).unwrap();
        a.like("One", "A", false).unwrap();
        const URI: &str = "uris=spotify%3Atrack%3A7a3LWj5xSFhFRYmztS8wgK";
        let now = "GET player/currently-playing?additional_types=track,episode";
        assert_eq!(took(), [now, &format!("GET library/contains?{URI}"), now, &format!("PUT library?{URI}"), now, &format!("DELETE library?{URI}")]);
        // Nothing plays.
        let a = signed_in(&dir, 3600, |_, _, _, _| answer(204, ""));
        assert_eq!((a.playing(), a.like("", "", true).unwrap_err()), (Ok(None), Trouble::Nothing));
        // A podcast, which cannot be liked, and an answer from who knows where.
        let a = signed_in(&dir, 3600, |_, _, _, _| answer(200, r#"{"item":{"name":"Ep","uri":"spotify:episode:7a3LWj5xSFhFRYmztS8wgK","show":{"name":"Pod"}}}"#));
        assert_eq!((a.playing().unwrap().unwrap().title.as_str(), a.like("Ep", "Pod", true).unwrap_err()), ("Ep", Trouble::Nothing));
        let a = signed_in(&dir, 3600, |_, _, _, _| answer(200, "<html>"));
        assert_eq!((a.playing(), a.liked("One", "A").unwrap_err()), (Err(Trouble::Unclear), Trouble::Unclear));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
