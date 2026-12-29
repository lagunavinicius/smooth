//! The part of the wallpaper panel that belongs to Wallpaper Engine. It asks, watches and decodes only while
//! that panel is open. Each opening has a number, and what comes back under an older one is thrown away.
use crate::app::App;
use crate::jobs::{Link, Msg};
use crate::state::*;
use crate::views::topic;
use smooth_compose::Bitmap;
use smooth_core::config::Island;
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::shelf::Shelf;
use smooth_core::wallpaper_engine::stay;
use smooth_platform::image::{self, Pixels};
use smooth_platform::util::thread;
use smooth_platform::wallpaper_engine::{self as we, Control, Done, Wallpaper, Watch};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

/// How many previews are kept: more than are ever painted at once, or those would push each other out for good.
pub const KEPT: usize = 60;
/// The longer side of one, in pixels.
const SIDE: u32 = 256;

/// The number of the opening that counts.
static TURN: AtomicU64 = AtomicU64::new(0);

/// What somebody can ask for in this part of the panel.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// The pictures of Wallpaper Engine, or those of Windows.
    Side(bool),
    Show(PathBuf),
    Control(Control),
    Start,
    /// Its own window.
    Open,
}

/// What the threads tell.
pub enum News {
    State(we::State),
    Watch(Option<Watch>),
    /// Another wallpaper is shown.
    Changed,
    List(Vec<Wallpaper>),
    Did(Done),
    Picture(PathBuf, Option<Pixels>),
}

enum Job {
    Look,
    List,
    Show(PathBuf),
    Control(Control),
    Start,
    Open,
}

#[derive(Clone)]
pub enum Picture {
    Coming,
    /// There is none, or it cannot be read.
    None,
    Here(Rc<Bitmap>),
}

/// What the panel shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Windows,
    Wallpapers,
    /// Wallpaper Engine is not running.
    Closed,
    /// It takes no orders from us.
    Elevated,
}

pub struct Engine {
    /// `None` until the panel was opened for the first time.
    pub state: Option<we::State>,
    /// `None` while they are being looked up.
    pub all: Option<Vec<Wallpaper>>,
    pub starting: bool,
    /// What was chosen last: `true` for Wallpaper Engine.
    chosen: Option<bool>,
    turn: u64,
    /// All of these end when the panel closes.
    open: Option<Open>,
    watch: Option<Watch>,
    pictures: RefCell<Shelf<Picture>>,
}
struct Open {
    jobs: Sender<Job>,
    pictures: Sender<PathBuf>,
}
impl Default for Engine {
    fn default() -> Engine {
        Engine { state: None, all: None, starting: false, chosen: None, turn: 0, open: None, watch: None, pictures: RefCell::new(Shelf::new(KEPT)) }
    }
}

impl Engine {
    pub fn installed(&self) -> bool {
        self.state.as_ref().is_some_and(|s| *s != we::State::Missing)
    }
    /// Until somebody chooses, the one whose pictures are on the desktop.
    pub fn side(&self) -> Side {
        match (&self.state, self.chosen) {
            (None | Some(we::State::Missing), _) | (_, Some(false)) => Side::Windows,
            (Some(we::State::Running), _) => Side::Wallpapers,
            (Some(we::State::Closed), Some(true)) => Side::Closed,
            (Some(we::State::Elevated), Some(true)) => Side::Elevated,
            _ => Side::Windows,
        }
    }
    pub fn choose(&mut self, ours: bool) {
        self.chosen = Some(ours);
    }
    /// Whether there is anything to look through.
    pub fn some(&self) -> bool {
        self.side() == Side::Wallpapers && self.all.as_ref().is_some_and(|a| !a.is_empty())
    }
    /// Whether it lies over the wallpaper of Windows.
    pub fn covers(&self) -> bool {
        self.state == Some(we::State::Running) && self.all.iter().flatten().any(|w| w.active)
    }
    /// The preview, or what is known about it; one that is not here is asked for.
    pub fn picture(&self, w: &Wallpaper) -> Picture {
        let Some(path) = &w.preview else { return Picture::None };
        let key = path.to_string_lossy().into_owned();
        let mut all = self.pictures.borrow_mut();
        if let Some(p) = all.get(&key) {
            return p.clone();
        }
        if let Some(o) = &self.open {
            let _ = o.pictures.send(path.clone());
        }
        all.put(key, Picture::Coming);
        Picture::Coming
    }
    pub fn put(&self, path: &Path, p: Option<Pixels>) {
        self.pictures.borrow_mut().put(path.to_string_lossy().into_owned(), p.map_or(Picture::None, |p| Picture::Here(Bitmap::new(p.w, p.h, p.bgra))));
    }
    /// Give everything back. What it was doing and what was chosen is remembered, so that the next opening
    /// looks right from the start.
    fn close(&mut self) {
        let (state, chosen) = (self.state.take(), self.chosen);
        *self = Engine { state, chosen, ..Engine::default() };
    }
    /// Something about it is different now. Returns whether that can be seen.
    fn hear(&mut self, turn: u64, news: News) -> bool {
        if self.open.is_none() || turn != self.turn {
            return false;
        }
        match news {
            News::State(s) => {
                if s != we::State::Running {
                    if self.side() == Side::Wallpapers && self.all.is_some() {
                        // Somebody is looking at them, so that is where it has to be told.
                        self.chosen = Some(true);
                    }
                    (self.all, self.watch) = (None, None);
                }
                self.state = Some(s);
            }
            News::Watch(w) => {
                self.watch = w;
                return false;
            }
            News::Changed => {
                self.ask(Job::List);
                return false;
            }
            News::List(new) => self.all = Some(stay(self.all.as_deref().unwrap_or_default(), new)),
            News::Did(_) => self.starting = false,
            News::Picture(path, p) => {
                // Out of sight for so long that it had to make room.
                if !self.pictures.borrow().has(&path.to_string_lossy()) {
                    return false;
                }
                self.put(&path, p);
            }
        }
        true
    }
    /// What to say about an order, if the panel does not show it.
    fn complaint(&self, turn: u64, done: Done) -> Option<(&'static str, &'static str)> {
        let shown = |s| self.open.is_some() && turn == self.turn && self.state == Some(s);
        match done {
            Done::Sent => None,
            Done::NotRunning => (!shown(we::State::Closed)).then(|| (tr("Wallpaper Engine is not running"), "")),
            Done::Elevated => (!shown(we::State::Elevated)).then(|| (tr("Wallpaper Engine runs as administrator"), tr("Windows does not let others control it"))),
            Done::Missing | Done::Failed => Some((tr("That did not work"), "Wallpaper Engine")),
        }
    }
    fn ask(&self, job: Job) {
        if let Some(o) = &self.open {
            let _ = o.jobs.send(job);
        }
    }
}

impl App {
    pub fn open_engine(&mut self) {
        self.close_engine();
        self.st.drafts.insert(Field::Wallpapers, TextBox::default());
        let turn = TURN.fetch_add(1, SeqCst) + 1;
        let ((jobs, asked), (pictures, wanted)) = (channel(), channel());
        let (one, two) = (self.link.clone(), self.link.clone());
        thread("wallpaper-engine", move || work(one, turn, asked));
        thread("previews", move || decode(two, turn, wanted));
        (self.st.engine.turn, self.st.engine.open) = (turn, Some(Open { jobs, pictures }));
        self.st.engine.ask(Job::Look);
    }
    /// Nobody looks at it any more.
    pub fn close_engine(&mut self) {
        if self.st.engine.open.is_some() {
            TURN.fetch_add(1, SeqCst);
            self.st.engine.close();
            self.st.drafts.remove(&Field::Wallpapers);
        }
    }
    /// After every painting: is that panel still there?
    pub fn mind_engine(&mut self) {
        if self.panel() != Some(&What::Widget(Island::Wallpaper)) {
            self.close_engine();
        }
    }
    pub fn engine_news(&mut self, turn: u64, news: News) {
        let done = if let News::Did(d) = &news { Some(*d) } else { None };
        if self.st.engine.hear(turn, news) {
            self.dirty |= topic::WALL;
            // The field is gone with the list.
            if self.st.field == Some(Field::Wallpapers) && !self.st.engine.some() {
                self.set_field(None);
            }
        }
        if let Some((title, body)) = done.and_then(|d| self.st.engine.complaint(turn, d)) {
            self.say(title, body);
        }
    }
    pub fn engine_act(&mut self, a: Ask) {
        let e = &mut self.st.engine;
        match a {
            Ask::Side(ours) => {
                e.choose(ours);
                if ours && e.all.is_none() {
                    // It may have been started since.
                    e.ask(Job::Look);
                }
                self.set_field(None);
                self.st.drafts.insert(Field::Wallpapers, TextBox::default());
            }
            Ask::Show(p) => e.ask(Job::Show(p)),
            Ask::Control(c) => e.ask(Job::Control(c)),
            Ask::Start => {
                if !std::mem::replace(&mut e.starting, true) {
                    e.ask(Job::Start);
                }
            }
            Ask::Open => {
                e.ask(Job::Open);
                self.expect();
                self.close(false);
            }
        }
        self.dirty |= topic::WALL;
    }
}

/// Everything that has to be done one after the other. Orders are carried out even if the panel has closed since,
/// questions are not.
fn work(link: Link, turn: u64, asked: Receiver<Job>) {
    let current = || TURN.load(SeqCst) == turn;
    let tell = |n| link.send(Msg::Engine(turn, n));
    let look = || {
        let s = we::state();
        let running = s == we::State::Running;
        tell(News::State(s));
        if running && current() {
            // Watched before it is read, so that nothing gets lost in between.
            let link = Mutex::new(link.clone());
            tell(News::Watch(we::watch(Arc::new(move |()| link.lock().unwrap().send(Msg::Engine(turn, News::Changed))))));
            tell(News::List(we::list()));
        }
    };
    while let Ok(job) = asked.recv() {
        let done = match job {
            Job::Look | Job::List if !current() => continue,
            Job::Look => {
                look();
                continue;
            }
            Job::List => {
                tell(News::List(we::list()));
                continue;
            }
            // Which screen has which number cannot be told, so Wallpaper Engine decides.
            Job::Show(p) => we::set(&p, None),
            Job::Control(c) => we::control(c),
            Job::Open => we::open(),
            Job::Start => {
                let done = we::start_up(current);
                if done == Done::Sent && current() {
                    look();
                }
                done
            }
        };
        if done != Done::Sent && current() {
            tell(News::State(we::state()));
        }
        tell(News::Did(done));
    }
}

/// Decodes previews, those asked for last first: they are the ones being looked at.
fn decode(link: Link, turn: u64, wanted: Receiver<PathBuf>) {
    let mut all: Vec<PathBuf> = vec![];
    loop {
        let first = if all.is_empty() { wanted.recv().ok() } else { None };
        let mut new: Vec<_> = first.into_iter().chain(wanted.try_iter()).collect();
        new.reverse();
        all.append(&mut new);
        let Some(path) = all.pop().filter(|_| TURN.load(SeqCst) == turn) else { return };
        let p = image::first(&path.to_string_lossy(), SIDE).ok();
        link.send(Msg::Engine(turn, News::Picture(path, p)));
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn one(title: &str, active: bool) -> Wallpaper {
        let dir = PathBuf::from(r"C:\ws").join(title);
        Wallpaper { project: dir.join("project.json"), title: title.into(), preview: Some(dir.join("preview.gif")), active, screens: vec![], recent: None }
    }
    /// An open panel whose threads are the test.
    pub fn open(state: we::State, all: Option<Vec<Wallpaper>>) -> (Engine, impl Fn() -> Vec<PathBuf>) {
        let ((jobs, asked), (pictures, wanted)) = (channel(), channel());
        let e = Engine { state: Some(state), all, turn: 7, open: Some(Open { jobs, pictures }), ..Default::default() };
        (e, move || {
            let _ = &asked;
            wanted.try_iter().collect()
        })
    }
    fn pixel() -> Option<Pixels> {
        Some(Pixels { w: 1, h: 1, bgra: vec![255; 4] })
    }

    #[test]
    fn answers_from_an_earlier_opening_are_thrown_away() {
        let (mut e, _asked) = open(we::State::Running, None);
        assert!(!e.hear(6, News::List(vec![one("Pier", false)])) && e.all.is_none());
        assert!(e.hear(7, News::List(vec![one("Pier", false)])) && e.some());
        e.close();
        assert!(e.all.is_none() && e.open.is_none());
        assert!(!e.hear(7, News::List(vec![one("Pier", false)])) && e.all.is_none(), "nobody looks any more");
        assert_eq!(e.side(), Side::Wallpapers, "the next opening begins where this one was");
    }
    #[test]
    fn the_first_side_is_the_one_on_the_desktop() {
        let mut e = Engine::default();
        let mut side = |state, chosen| {
            (e.state, e.chosen) = (state, chosen);
            e.side()
        };
        use we::State::*;
        for chosen in [None, Some(true), Some(false)] {
            assert_eq!([side(None, chosen), side(Some(Missing), chosen)], [Side::Windows; 2], "{chosen:?}");
        }
        assert_eq!([Running, Closed, Elevated].map(|s| side(Some(s), None)), [Side::Wallpapers, Side::Windows, Side::Windows]);
        assert_eq!([Running, Closed, Elevated].map(|s| side(Some(s), Some(true))), [Side::Wallpapers, Side::Closed, Side::Elevated]);
        assert_eq!([Running, Closed, Elevated].map(|s| side(Some(s), Some(false))), [Side::Windows; 3]);
    }
    #[test]
    fn a_preview_is_asked_for_once_and_an_unreadable_one_too() {
        let (mut e, asked) = open(we::State::Running, None);
        let (w, path) = (one("Pier", false), PathBuf::from(r"C:\ws\Pier\preview.gif"));
        assert!(matches!(e.picture(&w), Picture::Coming) && matches!(e.picture(&w), Picture::Coming));
        assert_eq!(asked(), std::slice::from_ref(&path));
        assert!(e.hear(7, News::Picture(path, None)));
        assert!(matches!(e.picture(&w), Picture::None) && asked().is_empty());
        assert!(matches!(e.picture(&Wallpaper { preview: None, ..w }), Picture::None) && asked().is_empty());
    }
    #[test]
    fn previews_make_room_for_each_other() {
        let (mut e, asked) = open(we::State::Running, None);
        let all: Vec<_> = (0..KEPT + 1).map(|i| one(&i.to_string(), false)).collect();
        for w in &all {
            e.picture(w);
        }
        assert_eq!(asked().len(), KEPT + 1);
        let path = |w: &Wallpaper| w.preview.clone().unwrap();
        assert!(!e.hear(7, News::Picture(path(&all[0]), pixel())), "it had to go before it came");
        assert!(e.hear(7, News::Picture(path(&all[1]), pixel())) && matches!(e.picture(&all[1]), Picture::Here(_)));
    }
    #[test]
    fn a_failed_order_is_told_where_the_panel_does_not_show_it() {
        let (mut e, _asked) = open(we::State::Closed, None);
        assert_eq!(e.complaint(7, Done::Sent), None);
        assert_eq!(e.complaint(7, Done::NotRunning), None, "the panel says it");
        assert!(e.complaint(7, Done::Elevated).is_some() && e.complaint(7, Done::Failed).is_some());
        e.close();
        assert!(e.complaint(7, Done::NotRunning).is_some());
    }
    #[test]
    fn without_wallpaper_engine_running_there_is_no_list() {
        let (mut e, _asked) = open(we::State::Running, Some(vec![one("Pier", true)]));
        assert!(e.covers());
        assert!(e.hear(7, News::State(we::State::Closed)));
        assert!(e.all.is_none() && !e.covers() && !e.some());
        assert_eq!(e.side(), Side::Closed, "whoever was looking at them is told so");
        // Closed since the last opening, and nobody has seen any of them yet.
        let (mut e, _asked) = open(we::State::Running, None);
        assert!(e.hear(7, News::State(we::State::Closed)));
        assert_eq!(e.side(), Side::Windows);
    }
    #[test]
    fn decoding_ends_with_the_panel() {
        let (link, told) = Link::new(0);
        let run = |turn, paths: [&str; 2]| {
            let (tx, rx) = channel();
            for p in paths {
                tx.send(PathBuf::from(p)).unwrap();
            }
            // Returns because nobody can ask any more, or because it is too late.
            drop(tx);
            decode(link.clone(), turn, rx);
            told.try_iter().filter_map(|m| if let Msg::Engine(t, News::Picture(p, None)) = m { Some((t, p.to_string_lossy().into_owned())) } else { None }).collect::<Vec<_>>()
        };
        let turn = TURN.fetch_add(1, SeqCst) + 1;
        assert_eq!(run(turn, ["no such a", "no such b"]), [(turn, "no such a".into()), (turn, "no such b".into())]);
        TURN.fetch_add(1, SeqCst);
        assert!(run(turn, ["no such a", "no such b"]).is_empty());
    }
}
