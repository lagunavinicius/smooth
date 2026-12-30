//! Notification-area icons. Programs send them to whatever window is called `Shell_TrayWnd`;
//! this one stands in front of Explorer's, keeps a copy, and passes every message on.
use crate::image::Pixels;
use crate::shared::{Block, Lent};
use crate::thumbs;
use crate::util::{hwnd, id, text};
use crate::Post;
use smooth_core::config::tray_key;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{WM_MOUSEHOVER, WM_MOUSELEAVE};
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Icon {
    pub hwnd: isize,
    pub uid: u32,
    guid: u128,
    /// Window handles, list positions and tooltips can all change during a session.
    pub pin_key: String,
    pub tip: String,
    pub image: Option<std::sync::Arc<Pixels>>,
    pub hidden: bool,
    callback: u32,
    version: u32,
}

impl Icon {
    pub fn available(&self) -> bool {
        !self.hidden && !self.of_windows() && self.image.is_some()
    }

    /// Volume, network, battery and notifications, which Windows itself puts there.
    pub fn of_windows(&self) -> bool {
        (0x7820_AE73..=0x7820_AE76).contains(&(self.guid as u32))
    }

    fn matches(&self, guid: u128, hwnd: isize, uid: u32) -> bool {
        if guid != 0 {
            self.guid == guid
        } else {
            self.guid == 0 && self.hwnd == hwnd && self.uid == uid
        }
    }
}

fn pin_key(r: &Request, by_guid: bool) -> String {
    if by_guid {
        return format!("guid:{:032x}", r.guid);
    }
    let h = hwnd(r.hwnd);
    if let Some(path) = crate::util::process_path(crate::wins::pid(h)) {
        return tray_key(&format!("app:{}", crate::util::file_stem(&path).to_lowercase()), r.uid);
    }
    // A higher-integrity process may not allow a query for its executable.
    let mut name = [0u16; 256];
    let len = unsafe { GetClassNameW(h, &mut name) };
    tray_key(&format!("class:{}", String::from_utf16_lossy(&name[..len as usize])), r.uid)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Icons(Vec<Icon>),
    /// The small pictures programs put on their taskbar buttons, most often a number.
    Badges(Badges),
    /// How far they are with something, by window.
    Progress(HashMap<isize, Progress>),
    /// The buttons they put below the preview of a window. All there are, every time.
    Buttons(thumbs::Rows),
    /// An old-style balloon: icon owner, title, text.
    Balloon {
        hwnd: isize,
        title: String,
        body: String,
        /// Unknown when it was there before us.
        icon: Option<Icon>,
    },
}

/// By window.
pub type Badges = HashMap<isize, Arc<Pixels>>;

/// How far a program is, such as with copying files, as it tells its taskbar button.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Progress {
    pub percent: u8,
    pub pace: Pace,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pace {
    Going,
    Paused,
    Failed,
}

/// One request to add, change or remove an icon, as it travels between processes.
#[derive(Clone, Debug, PartialEq)]
struct Request {
    what: u32,
    hwnd: isize,
    uid: u32,
    flags: u32,
    callback: u32,
    hicon: isize,
    tip: String,
    state: u32,
    mask: u32,
    info: String,
    version: u32,
    title: String,
    guid: u128,
}
impl Request {
    /// The GUID, if it says that it names its icon by one.
    fn named(&self) -> u128 {
        if self.flags & NIF_GUID.0 != 0 {
            self.guid
        } else {
            0
        }
    }
}
fn parse(b: &[u8]) -> Option<Request> {
    let u = |at: usize| b.get(at..at + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()));
    let s = |at: usize, n: usize| b.get(at..at + n * 2).map(|x| text(&x.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>())).unwrap_or_default();
    if u(0)? != 0x3475_3423 {
        return None;
    }
    const N: usize = 8;
    Some(Request {
        what: u(4)?,
        // Handles travel as 32 bits and are sign-extended.
        hwnd: u(N + 4)? as i32 as isize,
        uid: u(N + 8)?,
        flags: u(N + 12)?,
        callback: u(N + 16)?,
        hicon: u(N + 20)? as i32 as isize,
        tip: s(N + 24, 128),
        state: u(N + 280).unwrap_or(0),
        mask: u(N + 284).unwrap_or(0),
        info: s(N + 288, 256),
        version: u(N + 800).unwrap_or(0),
        title: s(N + 804, 64),
        guid: b.get(N + 936..N + 952).map_or(0, |x| u128::from_le_bytes(x.try_into().unwrap())),
    })
}

/// An icon and its place on screen.
struct Located {
    hwnd: isize,
    uid: u32,
    guid: u128,
    place: RECT,
}
impl Located {
    fn new(i: &Icon, place: RECT) -> Self {
        Self { hwnd: i.hwnd, uid: i.uid, guid: i.guid, place }
    }
}
/// The one under the pointer, and the one clicked last: its menu stays after the pointer has gone.
static HOVERED: Mutex<Option<Located>> = Mutex::new(None);
static CLICKED: Mutex<Option<Located>> = Mutex::new(None);

/// A program asks where its icon is (`Shell_NotifyIconGetRect`), often to put a menu there. It asks
/// twice, for the corner and for the size. Explorer would name a place on its hidden taskbar.
/// Questions about icons that nobody touches still go to Explorer.
fn whereabouts(b: &[u8], icon: &Located) -> Option<isize> {
    let u = |at: usize| b.get(at..at + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()));
    if u(0)? != 0x3475_3423 {
        return None;
    }
    let guid = u128::from_le_bytes(b.get(24..40)?.try_into().unwrap());
    let same = if guid != 0 { guid == icon.guid } else { (u(16)? as i32 as isize, u(20)?) == (icon.hwnd, icon.uid) };
    let (x, y) = match u(4)? {
        1 => (icon.place.left, icon.place.top),
        2 => (icon.place.right - icon.place.left, icon.place.bottom - icon.place.top),
        _ => return None,
    };
    same.then_some(((y as i16 as i32) << 16 | x as u16 as i32) as isize)
}

const ADD: u32 = 0;
const MODIFY: u32 = 1;
const DELETE: u32 = 2;
const SETVERSION: u32 = 4;

/// Apply a request. Returns whether the list changed, or `None` if there was no such icon.
fn apply(list: &mut Vec<Icon>, r: &Request, image: impl Fn(isize) -> Option<Pixels>, removed: impl FnOnce(Icon)) -> Option<bool> {
    let guid = r.named();
    // A program may have an icon named by GUID and one by number, with the same number in both. Only when a change fits none
    // of them is it for the one whose GUID was left out this time.
    let same = |i: &Icon| guid == 0 && r.what != ADD && (i.hwnd, i.uid) == (r.hwnd, r.uid);
    let at = list.iter().position(|i| i.matches(guid, r.hwnd, r.uid)).or_else(|| list.iter().position(same));
    match r.what {
        DELETE => at.map(|i| {
            removed(list.remove(i));
            true
        }),
        SETVERSION => at.map(|i| {
            // Clicks are sent from a copy of the list, which has to learn it too.
            std::mem::replace(&mut list[i].version, r.version) != r.version
        }),
        ADD | MODIFY => {
            if r.what == MODIFY && at.is_none() {
                return None;
            }
            let i = at.unwrap_or_else(|| {
                list.push(Icon { hwnd: r.hwnd, uid: r.uid, guid, pin_key: pin_key(r, guid != 0), ..Default::default() });
                list.len() - 1
            });
            let before = list[i].clone();
            let o = &mut list[i];
            // A program that names its icon by GUID may leave its window out of later requests.
            // Keep the one we know, or the icon is taken for dead and removed.
            if r.hwnd != 0 {
                (o.hwnd, o.uid) = (r.hwnd, r.uid);
            }
            if r.flags & NIF_MESSAGE.0 != 0 {
                o.callback = r.callback;
            }
            if r.flags & NIF_TIP.0 != 0 {
                o.tip = r.tip.clone();
            }
            if r.flags & NIF_ICON.0 != 0 {
                // No picture is one half of blinking. The icon keeps its place until the other half comes.
                if let (0, Some(p)) = (r.hicon, &mut o.image) {
                    std::sync::Arc::make_mut(p).bgra.fill(0);
                } else if let Some(p) = image(r.hicon) {
                    if o.image.as_deref() != Some(&p) {
                        o.image = Some(p.into());
                    }
                }
            }
            if r.flags & NIF_STATE.0 != 0 && r.mask & NIS_HIDDEN.0 != 0 {
                o.hidden = r.state & NIS_HIDDEN.0 != 0;
            }
            Some(before != list[i] || at.is_none())
        }
        _ => Some(false),
    }
}

/// A program that was running before us sent its icon to Explorer, and may from then on only change it. Such a change can say
/// all there is to know, and then the icon is taken over.
fn adopt(list: &mut Vec<Icon>, r: &Request, image: impl Fn(isize) -> Option<Pixels>) -> bool {
    let all = NIF_MESSAGE.0 | NIF_ICON.0;
    r.hwnd != 0 && r.flags & all == all && apply(list, &Request { what: ADD, ..r.clone() }, image, drop) == Some(true)
}

/// On TaskbarCreated some programs (e.g. Proton VPN) delete their icon before adding it
/// again. The delete can come to us and the add go to Explorer's new window.
#[derive(Default)]
struct Restart {
    bar: isize,
    wait: u8,
    removed: Vec<Removed>,
}
struct Removed {
    guid: u128,
    hwnd: isize,
    uid: u32,
    pid: u32,
}
impl Restart {
    fn remember(&mut self, i: &Icon, owner: impl Fn(isize) -> u32) {
        // A delete can precede the first tick of a restart. Ignore ordinary deletes
        // while the taskbar from the last tick is still alive.
        if !i.available() || (self.wait == 0 && owner(self.bar) != 0) {
            return;
        }
        let pid = owner(i.hwnd);
        if pid != 0 && pid != std::process::id() {
            self.removed.push(Removed { guid: i.guid, hwnd: i.hwnd, uid: i.uid, pid });
        }
    }

    /// Once the new taskbar has settled, ask only owners whose icons never came back.
    fn tick(&mut self, bar: isize, in_front: bool, icons: &[Icon], pid: impl Fn(isize) -> u32) -> Vec<isize> {
        if bar != self.bar {
            self.bar = bar;
            self.wait = 2;
            return vec![];
        }
        if self.wait == 0 {
            self.removed.clear();
            return vec![];
        }
        self.wait -= 1;
        if self.wait > 0 {
            return vec![];
        }
        let mut ask = vec![];
        for r in self.removed.drain(..) {
            if bar == 0 || !in_front || icons.iter().any(|i| i.matches(r.guid, r.hwnd, r.uid)) {
                continue;
            }
            if !ask.contains(&r.hwnd) && pid(r.hwnd) == r.pid {
                ask.push(r.hwnd);
            }
        }
        ask
    }
}

/// While Explorer's window is in front, icons go there and never reach us. Afterwards the programs without an
/// icon here are asked again. Those that have one are left alone: they would take it away and add it again.
fn without_icon(windows: impl IntoIterator<Item = isize>, icons: &[Icon], pid: impl Fn(isize) -> u32) -> Vec<isize> {
    let known: Vec<u32> = icons.iter().map(|i| pid(i.hwnd)).chain([std::process::id()]).collect();
    windows.into_iter().filter(|w| !known.contains(&pid(*w))).collect()
}

/// How often each window was asked for its icon. Most programs never had one, so there has to be an end to it. What is new
/// since is asked like any other.
#[derive(Default)]
struct Asked(HashMap<isize, u8>);
const TRIES: u8 = 8;
impl Asked {
    /// May this one be asked once more?
    fn again(&mut self, w: isize) -> bool {
        let n = self.0.entry(w).or_default();
        let more = *n < TRIES;
        *n += more as u8;
        more
    }
    /// `windows` are all there are; the others are forgotten.
    fn missing(&mut self, windows: Vec<isize>, icons: &[Icon], pid: impl Fn(isize) -> u32) -> Vec<isize> {
        let there: HashSet<isize> = windows.iter().copied().collect();
        self.0.retain(|w, _| there.contains(w));
        without_icon(windows, icons, pid).into_iter().filter(|w| self.again(*w)).collect()
    }
}

/// Keep the badge of a window, or take it away. Says whether anything changed.
fn put_badge(all: &mut Badges, window: isize, image: Option<Pixels>) -> bool {
    match image {
        Some(p) if all.get(&window).is_some_and(|old| **old == p) => false,
        Some(p) => {
            all.insert(window, p.into());
            true
        }
        None => all.remove(&window).is_some(),
    }
}

/// Keep what a window says about its progress. Says whether anything changed that can be seen.
fn put_progress(all: &mut HashMap<isize, Progress>, window: isize, m: u32, l: isize) -> bool {
    let was = all.get(&window).copied();
    let now = match (m, TBPFLAG(l as i32)) {
        // A number alone starts it, too.
        (DONE, _) => Some(Progress { percent: (l.clamp(0, WHOLE) * 100 / WHOLE) as u8, pace: was.map_or(Pace::Going, |p| p.pace) }),
        (_, TBPF_NORMAL) => Some(Progress { percent: was.map_or(0, |p| p.percent), pace: Pace::Going }),
        (_, TBPF_PAUSED) => Some(Progress { percent: was.map_or(100, |p| p.percent), pace: Pace::Paused }),
        (_, TBPF_ERROR) => Some(Progress { percent: was.map_or(100, |p| p.percent), pace: Pace::Failed }),
        // Finished, or at work without knowing for how long.
        _ => None,
    };
    match now {
        Some(p) => all.insert(window, p),
        None => all.remove(&window),
    };
    was != now
}

struct Host {
    icons: Vec<Icon>,
    badges: Badges,
    progress: HashMap<isize, Progress>,
    buttons: thumbs::Rows,
    post: Post<Event>,
    restart: Restart,
    asked: Asked,
    /// How many of `CALLS` are over.
    calls: usize,
}
thread_local!(static HOST: RefCell<Option<Host>> = const { RefCell::new(None) });
static WINDOW: AtomicIsize = AtomicIsize::new(0);

fn explorer() -> Option<HWND> {
    crate::taskbar::explorer_bars().into_iter().next()
}
/// Explorer sends this to whichever window is called `Shell_TrayWnd` while it starts its taskbar.
/// Forwarded with `SendMessage`, Explorer runs the startup inside our synchronous send and
/// aborts; posted, Explorer handles it in its own loop, as it expects.
const START_TASKBAR: u32 = 0x574;
fn forward(m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(h) = explorer() else { return LRESULT(0) };
    if m == START_TASKBAR {
        let _ = unsafe { PostMessageW(Some(h), m, w, l) };
        return LRESULT(0);
    }
    pass(h, m, w, l)
}
fn pass(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let mut out = 0usize;
    unsafe {
        SendMessageTimeoutW(h, m, w, l, SMTO_ABORTIFHUNG | SMTO_NOTIMEOUTIFNOTHUNG, 1500, Some(&mut out));
    }
    LRESULT(out as isize)
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AppBarDataV2 {
    size: u32,
    hwnd: u32,
    callback: u32,
    edge: u32,
    rect: RECT,
    param: i64,
}

impl AppBarDataV2 {
    /// Only if it says itself that it is one.
    fn from(b: &[u8]) -> Option<Self> {
        let whole = b.len() == size_of::<Self>();
        whole.then(|| unsafe { std::ptr::read_unaligned(b.as_ptr() as *const Self) }).filter(|d| d.size as usize == size_of::<Self>())
    }
    fn bytes(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self as *const _ as *const u8, size_of::<Self>()) }
    }
}
#[repr(C)]
#[derive(Clone, Copy)]
struct AppBarMsg {
    data: AppBarDataV2,
    message: u32,
    _pad0: u32,
    shared: i64,
    source_pid: u32,
    _pad1: u32,
}

/// Explorer's taskbar is set to hide itself while ours is there, but it never comes back at the edge. Told that it waits
/// there, Windows Terminal leaves a gap for it when maximised. Bars of other programs that hide are a different matter.
unsafe fn answer_appbar(w: WPARAM, c: &COPYDATASTRUCT) -> LRESULT {
    let Some(bar) = explorer() else { return LRESULT(0) };
    let answer = unsafe { forward_appbar(bar, w, c) };
    let about_hiding = unsafe { appbar(c) }.is_some_and(|msg| matches!(msg.message, ABM_GETAUTOHIDEBAR | ABM_GETAUTOHIDEBAREX));
    if about_hiding && answer.0 != 0 && crate::taskbar::hidden() && names(answer, &crate::taskbar::explorer_bars()) {
        return LRESULT(0);
    }
    answer
}
/// Is a window among these? Only the lower half of a handle counts, and an answer may bring no more along.
fn names(answer: LRESULT, bars: &[HWND]) -> bool {
    bars.iter().any(|b| id(*b) as u32 == answer.0 as u32)
}
unsafe fn appbar(c: &COPYDATASTRUCT) -> Option<AppBarMsg> {
    (!c.lpData.is_null() && c.cbData as usize == size_of::<AppBarMsg>()).then(|| unsafe { std::ptr::read_unaligned(c.lpData as *const AppBarMsg) })
}

/// `SHAppBarMessage` shares its `APPBARDATA` with the process of the first taskbar, which is ours. So it is shared again with
/// Explorer, and Explorer's answer goes back to who asked (`ABM_QUERYPOS`, `ABM_SETPOS` and `ABM_GETTASKBARPOS`).
unsafe fn forward_appbar(bar: HWND, w: WPARAM, c: &COPYDATASTRUCT) -> LRESULT {
    let raw = || pass(bar, WM_COPYDATA, w, LPARAM(c as *const _ as isize));
    let Some(msg) = (unsafe { appbar(c) }).filter(|m| m.shared != 0) else { return raw() };
    // Windows always names the process of the taskbar it asks. Nobody but us can be meant here, and with another name Explorer
    // could follow a wrong number.
    if msg.source_pid != std::process::id() {
        return LRESULT(0);
    }
    let Some(block) = Block::open(msg.shared as isize) else { return raw() };
    let Some(mut data) = block.read(size_of::<AppBarDataV2>()).and_then(|b| AppBarDataV2::from(&b)) else { return raw() };
    let Some(answer) = ask_explorer(bar, w, msg, &mut data) else { return raw() };
    block.write(data.bytes());
    answer
}
/// Ask with data that is shared with Explorer, and take over what Explorer makes of it. `None` if it cannot be shared.
fn ask_explorer(bar: HWND, w: WPARAM, msg: AppBarMsg, data: &mut AppBarDataV2) -> Option<LRESULT> {
    let pid = crate::wins::pid(bar);
    let lent = Lent::new(data.bytes(), pid)?;
    let mut msg = AppBarMsg { shared: lent.number() as i64, source_pid: pid, ..msg };
    let c = COPYDATASTRUCT { dwData: 0, cbData: size_of::<AppBarMsg>() as u32, lpData: &mut msg as *mut _ as *mut c_void };
    let answer = pass(bar, WM_COPYDATA, w, LPARAM(&c as *const _ as isize));
    if let Some(d) = lent.read(size_of::<AppBarDataV2>()).and_then(|b| AppBarDataV2::from(&b)) {
        *data = d;
    }
    Some(answer)
}
/// `SHAppBarMessage(ABM_SETPOS)` for a bar of ours. That would come by our own taskbar with an address in our memory, and
/// there is no telling it from one that another program made up. Says whether Explorer was asked.
pub(crate) fn set_appbar(d: &APPBARDATA) -> bool {
    explorer().is_some_and(|bar| set_appbar_at(bar, d))
}
fn set_appbar_at(bar: HWND, d: &APPBARDATA) -> bool {
    let mut data = AppBarDataV2 { size: size_of::<AppBarDataV2>() as u32, hwnd: id(d.hWnd) as u32, callback: d.uCallbackMessage, edge: d.uEdge, rect: d.rc, param: d.lParam.0 as i64 };
    let msg = AppBarMsg { data, message: ABM_SETPOS, _pad0: 0, shared: 0, source_pid: 0, _pad1: 0 };
    ask_explorer(bar, WPARAM(d.hWnd.0 as usize), msg, &mut data).is_some()
}

/// Programs look on the first taskbar for the window that keeps the list of tasks. Without it `ITaskbarList` refuses to
/// work at all, which some programs do not survive.
const TASKS: PCWSTR = w!("TaskbandHWND");
/// Where the one of Explorer is noted on its taskbar while ours takes its place.
const REAL: PCWSTR = w!("Smooth.Tasks");
/// The class of ours, and the window itself.
const OURS: &str = "SmoothTasks";
static LIST: AtomicIsize = AtomicIsize::new(0);
/// `ITaskbarList3::SetOverlayIcon`: a window and its icon. Like the icons themselves, not documented.
const OVERLAY: u32 = WM_USER + 79;
/// How far it is, out of `WHOLE`, and how it is going (`SetProgressValue`, `SetProgressState`).
const DONE: u32 = WM_USER + 64;
const PACE: u32 = WM_USER + 65;
const WHOLE: isize = 65534;

/// A list of tasks that is there and not ours, nor that of a copy before.
unsafe fn foreign(h: HANDLE) -> Option<HWND> {
    let h = HWND(h.0);
    (unsafe { IsWindow(Some(h)) }.as_bool() && crate::wins::class(h) != OURS).then_some(h)
}
unsafe fn noted(bar: HWND) -> Option<HWND> {
    unsafe { foreign(GetPropW(bar, REAL)) }
}
thread_local!(static KNOWN: Cell<isize> = const { Cell::new(0) });
/// Explorer's own list of tasks. It has a new one whenever it starts again.
fn real_tasks() -> Option<HWND> {
    let known = hwnd(KNOWN.get());
    unsafe {
        if IsWindow(Some(known)).as_bool() {
            return Some(known);
        }
        let bar = explorer()?;
        let real = noted(bar).or_else(|| foreign(GetPropW(bar, TASKS)))?;
        KNOWN.set(id(real));
        Some(real)
    }
}
/// Explorer can lift its taskbar to where no other program may follow, and then it is the first one that programs find.
/// So it names our list of tasks as well. What it had is noted beside it, for whoever has to put it back.
unsafe fn stand_in(ours: isize) {
    unsafe {
        let Some(bar) = explorer().filter(|_| ours != 0) else { return };
        let now = GetPropW(bar, TASKS);
        if now.0 as isize == ours {
            return;
        }
        if let Some(real) = foreign(now) {
            let _ = SetPropW(bar, REAL, Some(HANDLE(real.0)));
        }
        if noted(bar).is_some() {
            let _ = SetPropW(bar, TASKS, Some(HANDLE(ours as _)));
        }
    }
}
/// Give Explorer its own list of tasks back. Safe to call at any time, from any process.
pub fn return_tasks() {
    unsafe {
        let Some(bar) = explorer() else { return };
        if let Some(real) = noted(bar).filter(|_| foreign(GetPropW(bar, TASKS)).is_none()) {
            let _ = SetPropW(bar, TASKS, Some(HANDLE(real.0)));
        }
        let _ = RemovePropW(bar, REAL);
    }
}

/// Stands in for Explorer's list of tasks: looks at the badges and buttons and passes everything on, so Explorer has them too.
unsafe extern "system" fn tasks_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m < WM_USER {
        return unsafe { DefWindowProcW(h, m, w, l) };
    }
    // Windows does not look at the upper half. Whoever puts something there would have the same window many times.
    let window = w.0 as i32 as isize;
    if let DONE | PACE = m {
        let news = HOST.with_borrow_mut(|host| {
            let host = host.as_mut()?;
            put_progress(&mut host.progress, window, m, l.0).then(|| (host.post.clone(), host.progress.clone()))
        });
        if let Some((post, all)) = news {
            post(Event::Progress(all));
        }
    }
    if m == OVERLAY {
        // The icon belongs to the program and may be gone once it has its answer.
        let image = if badges_wanted() { thumbs::picture(l.0) } else { None };
        badges(|all| put_badge(all, window, image));
    }
    if let thumbs::ADD | thumbs::UPDATE | thumbs::PICTURES = m {
        // The same goes for these icons, and for the block they are named in.
        buttons(|all| thumbs::hear(all, m, window, l.0));
    }
    real_tasks().map_or(LRESULT(0), |real| pass(real, m, w, l))
}
/// Change them, and tell if anything did.
fn badges(change: impl FnOnce(&mut Badges) -> bool) {
    let news = HOST.with_borrow_mut(|host| {
        let host = host.as_mut()?;
        change(&mut host.badges).then(|| (host.post.clone(), host.badges.clone()))
    });
    if let Some((post, all)) = news {
        post(Event::Badges(all));
    }
}
fn buttons(change: impl FnOnce(&mut thumbs::Rows) -> bool) {
    let news = HOST.with_borrow_mut(|host| {
        let host = host.as_mut()?;
        change(&mut host.buttons).then(|| (host.post.clone(), host.buttons.clone()))
    });
    if let Some((post, all)) = news {
        post(Event::Buttons(all));
    }
}
/// Nobody says that a window is gone, so what was told about it is looked through now and then.
fn forget_closed() {
    badges(|all| {
        let n = all.len();
        all.retain(|w, _| crate::wins::exists(*w));
        n != all.len()
    });
    buttons(thumbs::tidy);
    HOST.with_borrow_mut(|host| host.iter_mut().for_each(|host| host.progress.retain(|w, _| crate::wins::exists(*w))));
}
/// "Show badges on taskbar apps" in the settings of Windows.
pub(crate) fn badges_wanted() -> bool {
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;
    crate::util::reg_u32(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "TaskbarBadges") != Some(0)
}

const RAISE: usize = 1;
const CALL: usize = 2;
/// Not every program hears the first call, above all while Windows is still starting. Seconds between the ones after it.
const CALLS: [u32; 3] = [3, 12, 40];
/// Somebody looks at the icons, and one may be missing.
const LOOK: usize = 3;

/// Windows of other programs that may have an icon. Many keep it in a window that only takes messages, which no broadcast
/// reaches. Explorer has none that we would miss.
fn owners() -> Vec<isize> {
    let mut all = crate::wins::all();
    let mut last = None;
    while let Ok(h) = unsafe { FindWindowExW(Some(HWND_MESSAGE), last, None, None) } {
        all.push(h);
        last = Some(h);
        // The order can change while we walk through it.
        if all.len() > 20_000 {
            break;
        }
    }
    let shell = explorer().map(crate::wins::pid);
    all.into_iter().filter(|h| Some(crate::wins::pid(*h)) != shell).map(id).collect()
}
/// Ask programs to add their icon again. Posted, so one that hangs cannot hold us up.
fn call(owners: Vec<isize>) {
    let created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    for w in owners {
        let _ = unsafe { PostMessageW(Some(hwnd(w)), created, WPARAM(0), LPARAM(0)) };
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_COPYDATA => {
                let c = &*(l.0 as *const COPYDATASTRUCT);
                if c.dwData == 3 && !c.lpData.is_null() {
                    let bytes = std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize);
                    let look = |i: &Mutex<Option<Located>>| i.lock().unwrap().as_ref().and_then(|i| whereabouts(bytes, i));
                    if let Some(at) = look(&HOVERED).or_else(|| look(&CLICKED)) {
                        return LRESULT(at);
                    }
                }
                let through = if c.dwData == 0 { answer_appbar(w, c) } else { forward(m, w, l) };
                if c.dwData != 1 || c.lpData.is_null() {
                    return through;
                }
                let bytes = std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize);
                let Some(r) = parse(bytes) else { return through };
                let mut ok = through;
                let mut events = vec![];
                let mut ask = vec![];
                HOST.with_borrow_mut(|host| {
                    let Some(host) = host else { return };
                    match apply(&mut host.icons, &r, thumbs::picture, |i| host.restart.remember(&i, window_pid)) {
                        Some(changed) => {
                            ok = LRESULT(1);
                            if changed {
                                events.push((host.post.clone(), Event::Icons(host.icons.clone())));
                            }
                        }
                        // Explorer knows this icon, so it is a real one that we missed. Its program hears that there is none, and
                        // may add it in the proper way, with all we cannot learn from a change.
                        None if r.what == MODIFY && through.0 != 0 => {
                            ok = LRESULT(0);
                            if adopt(&mut host.icons, &r, thumbs::picture) {
                                events.push((host.post.clone(), Event::Icons(host.icons.clone())));
                            }
                            if host.asked.again(r.hwnd) {
                                ask.push(r.hwnd);
                            }
                        }
                        None => {}
                    }
                    if r.what <= MODIFY && r.flags & NIF_INFO.0 != 0 && !r.info.is_empty() {
                        let icon = host.icons.iter().find(|i| i.matches(r.named(), r.hwnd, r.uid)).cloned();
                        // Without a window, it is the one that came with the icon.
                        let hwnd = if r.hwnd != 0 { r.hwnd } else { icon.as_ref().map_or(0, |i| i.hwnd) };
                        events.push((host.post.clone(), Event::Balloon { hwnd, title: r.title.clone(), body: r.info.clone(), icon }));
                    }
                });
                for (p, e) in events {
                    p(e);
                }
                call(ask);
                ok
            }
            WM_TIMER if w.0 == CALL => {
                let windows = owners();
                let ask = HOST.with_borrow_mut(|host| {
                    let host = host.as_mut()?;
                    host.calls += 1;
                    let _ = match CALLS.get(host.calls) {
                        Some(s) => SetTimer(Some(h), CALL, s * 1000, None) != 0,
                        None => KillTimer(Some(h), CALL).is_ok(),
                    };
                    Some(host.asked.missing(windows, &host.icons, window_pid))
                });
                call(ask.unwrap_or_default());
                LRESULT(0)
            }
            WM_TIMER if w.0 == LOOK => {
                let windows = owners();
                call(HOST.with_borrow_mut(|host| host.as_mut().map(|host| host.asked.missing(windows, &host.icons, window_pid))).unwrap_or_default());
                LRESULT(0)
            }
            WM_TIMER => {
                let bar = explorer().map_or(0, id);
                // A new Explorer has a new list.
                stand_in(LIST.load(Relaxed));
                forget_closed();
                // Explorer raises its own window now and then; whoever is in front gets the icons.
                let mut first = FindWindowW(w!("Shell_TrayWnd"), None).ok();
                let mut back = false;
                if first.is_some_and(|f| f != h) {
                    let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                    first = FindWindowW(w!("Shell_TrayWnd"), None).ok();
                    back = first == Some(h);
                }
                let mut ask = vec![];
                let dead = HOST.with_borrow_mut(|host| {
                    let host = host.as_mut()?;
                    let n = host.icons.len();
                    host.icons.retain(|i| IsWindow(Some(hwnd(i.hwnd))).as_bool());
                    if bar != host.restart.bar {
                        host.asked = Asked::default();
                    }
                    ask = host.restart.tick(bar, first == Some(h), &host.icons, window_pid);
                    if back {
                        let more = host.asked.missing(owners(), &host.icons, window_pid);
                        ask.extend(more.into_iter().filter(|w| !ask.contains(w)).collect::<Vec<_>>());
                    }
                    (n != host.icons.len()).then(|| (host.post.clone(), host.icons.clone()))
                });
                if let Some((p, i)) = dead {
                    p(Event::Icons(i));
                }
                call(ask);
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(h);
                LRESULT(0)
            }
            WM_DESTROY => {
                return_tasks();
                let _ = RemovePropW(h, TASKS);
                PostQuitMessage(0);
                LRESULT(0)
            }
            // Everything else that programs ask of the taskbar goes to the real one.
            _ if m >= WM_USER => forward(m, w, l),
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}

/// What programs with fewer rights than ours may send. Nothing keeps those with more from talking to us.
/// Icons come from everybody. If we run as administrator, Explorer is below as well, with what it tells its own taskbar.
/// Otherwise nobody has a reason: all of that is handed on to Explorer, which would not take it from such a program itself.
/// The same goes for the list of tasks, whose messages change buttons and pictures of other windows.
fn allowed(elevated: bool) -> impl Iterator<Item = u32> {
    [WM_COPYDATA].into_iter().chain((WM_USER..WM_USER + 1024).filter(move |_| elevated))
}
/// The thread that collects the icons. The program ends with it.
pub const NAME: &str = "tray";
/// Start collecting icons. Programs are asked to send theirs again.
pub fn start(post: Post<Event>) {
    if WINDOW.load(Relaxed) != 0 {
        return;
    }
    crate::util::thread(NAME, move || unsafe {
        let Ok(hi) = GetModuleHandleW(None) else { return };
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: w!("Shell_TrayWnd"), ..Default::default() };
        RegisterClassW(&wc);
        HOST.set(Some(Host { icons: vec![], badges: Badges::new(), progress: HashMap::new(), buttons: thumbs::Rows::new(), post, restart: Restart::default(), asked: Asked::default(), calls: 0 }));
        let Ok(h) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("Shell_TrayWnd"), None, WS_POPUP, 0, 0, 0, 0, None, None, Some(hi.into()), None) else { return };
        // Programs look for the notification area inside.
        let _ = CreateWindowExW(Default::default(), w!("Static"), None, WS_CHILD, 0, 0, 0, 0, Some(h), None, Some(hi.into()), None);
        let elevated = crate::wins::elevated(std::process::id());
        let open = |h| {
            allowed(elevated).for_each(|m| {
                let _ = ChangeWindowMessageFilterEx(h, m, MSGFLT_ALLOW, None);
            })
        };
        open(h);
        let class = HSTRING::from(OURS);
        let wc = WNDCLASSW { lpfnWndProc: Some(tasks_proc), hInstance: hi.into(), lpszClassName: PCWSTR(class.as_ptr()), ..Default::default() };
        RegisterClassW(&wc);
        let tasks = CreateWindowExW(Default::default(), &class, None, Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(hi.into()), None).ok();
        if let Some(t) = tasks {
            open(t);
            LIST.store(id(t), Relaxed);
            stand_in(id(t));
        }
        if let Some(t) = tasks.or_else(real_tasks) {
            let _ = SetPropW(h, TASKS, Some(HANDLE(t.0)));
        }
        let bar = explorer().map_or(0, id);
        HOST.with_borrow_mut(|host| {
            if let Some(host) = host {
                host.restart.bar = bar;
            }
        });
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        WINDOW.store(id(h), Relaxed);
        SetTimer(Some(h), RAISE, 2000, None);
        let _ = SendNotifyMessageW(HWND_BROADCAST, RegisterWindowMessageW(w!("TaskbarCreated")), WPARAM(0), LPARAM(0));
        // And for their badges and buttons. Some set them again when they hear of a new button, others wait until theirs changes.
        let _ = SendNotifyMessageW(HWND_BROADCAST, RegisterWindowMessageW(w!("TaskbarButtonCreated")), WPARAM(0), LPARAM(0));
        SetTimer(Some(h), CALL, CALLS[0] * 1000, None);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
        if let Some(t) = tasks {
            LIST.store(0, Relaxed);
            let _ = DestroyWindow(t);
        }
        let _ = UnregisterClassW(&class, Some(hi.into()));
        WINDOW.store(0, Relaxed);
        let _ = UnregisterClassW(w!("Shell_TrayWnd"), Some(hi.into()));
    });
}
/// Ask the programs without an icon once more, as long as they were not asked too often already.
pub fn ask_again() {
    let h = WINDOW.load(Relaxed);
    if h != 0 {
        let _ = unsafe { PostMessageW(Some(hwnd(h)), WM_TIMER, WPARAM(LOOK), LPARAM(0)) };
    }
}
pub fn stop() {
    let h = WINDOW.load(Relaxed);
    if h != 0 {
        unsafe {
            let _ = PostMessageW(Some(hwnd(h)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        for _ in 0..100 {
            if WINDOW.load(Relaxed) == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Click {
    Left,
    /// The second click; the first was already sent.
    Double,
    Right,
    Middle,
}

/// How the icon's owner is told what happened to it, which depends on the version it asked for.
fn wording(i: &Icon, msg: u32, x: i32, y: i32) -> (WPARAM, LPARAM) {
    if i.version >= 4 {
        (WPARAM(((y as u16 as usize) << 16) | x as u16 as usize), LPARAM(((i.uid << 16) | msg) as isize))
    } else {
        (WPARAM(i.uid as usize), LPARAM(msg as isize))
    }
}
fn tell(i: &Icon, msg: u32, x: i32, y: i32) {
    let (w, l) = wording(i, msg, x, y);
    let _ = unsafe { SendNotifyMessageW(hwnd(i.hwnd), i.callback, w, l) };
}
fn reachable(i: &Icon) -> bool {
    i.callback != 0 && crate::wins::exists(i.hwnd)
}
/// Tell the icon's owner that its message was clicked. False if there is nobody to tell.
pub fn balloon_clicked(i: &Icon) -> bool {
    let there = reachable(i);
    if there {
        let (x, y) = crate::util::cursor();
        let _ = unsafe { AllowSetForegroundWindow(owner_pid(i)) };
        tell(i, NIN_BALLOONUSERCLICK, x, y);
    }
    there
}

/// The icon under the pointer. Some programs show more than a tooltip then, and look only at that moment how things are.
#[derive(Default)]
pub struct Hover {
    /// With the place of the pointer, and whether it has rested there.
    over: Option<(Icon, (i32, i32), bool)>,
}
impl Hover {
    pub fn to(&mut self, i: &Icon, x: i32, y: i32, place: RECT) {
        // The picture, the text and the place in the list may change meanwhile.
        let same = |o: &Icon| (o.hwnd, o.uid, o.guid, o.callback, o.version) == (i.hwnd, i.uid, i.guid, i.callback, i.version);
        if !self.over.as_ref().is_some_and(|o| same(&o.0)) {
            self.end();
            if !reachable(i) {
                return;
            }
            self.over = Some((i.clone(), (i32::MIN, 0), false));
        }
        let Some((_, at, _)) = &mut self.over else { return };
        // Known before the owner hears of the pointer, since it may ask at once.
        *HOVERED.lock().unwrap() = Some(Located::new(i, place));
        if std::mem::replace(at, (x, y)) != (x, y) {
            tell(i, WM_MOUSEMOVE, x, y);
        }
    }
    /// The pointer has rested there for as long as it takes to show a tooltip.
    pub fn rest(&mut self) {
        if let Some((i, (x, y), rested @ false)) = &mut self.over {
            *rested = true;
            tell(i, WM_MOUSEHOVER, *x, *y);
            if i.version >= 4 {
                tell(i, NIN_POPUPOPEN, *x, *y);
            }
        }
    }
    pub fn end(&mut self) {
        let Some((i, (x, y), rested)) = self.over.take() else { return };
        *HOVERED.lock().unwrap() = None;
        tell(&i, WM_MOUSELEAVE, x, y);
        if rested && i.version >= 4 {
            tell(&i, NIN_POPUPCLOSE, x, y);
        }
    }
}

/// Tell the icon's owner it was clicked at a point on screen. `place`: where the icon itself is.
pub fn click(i: &Icon, c: Click, x: i32, y: i32, place: RECT) {
    unsafe {
        if !reachable(i) {
            return;
        }
        *CLICKED.lock().unwrap() = Some(Located::new(i, place));
        let _ = AllowSetForegroundWindow(owner_pid(i));
        let send = |msg| tell(i, msg, x, y);
        send(WM_MOUSEMOVE);
        match c {
            Click::Left => {
                send(WM_LBUTTONDOWN);
                send(WM_LBUTTONUP);
                if i.version >= 3 {
                    send(NIN_SELECT);
                }
            }
            Click::Double => {
                send(WM_LBUTTONDBLCLK);
                send(WM_LBUTTONUP);
            }
            Click::Right => {
                send(WM_RBUTTONDOWN);
                send(WM_RBUTTONUP);
                if i.version >= 3 {
                    send(WM_CONTEXTMENU);
                }
            }
            Click::Middle => {
                send(WM_MBUTTONDOWN);
                send(WM_MBUTTONUP);
            }
        }
    }
}
pub fn window_pid(w: isize) -> u32 {
    crate::wins::pid(hwnd(w))
}
pub fn owner_pid(i: &Icon) -> u32 {
    window_pid(i.hwnd)
}
pub fn double_click_time() -> std::time::Duration {
    std::time::Duration::from_millis(unsafe { GetDoubleClickTime() } as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::tests::{enter, invited, Desktop, Other, WRONG};
    use crate::thumbs::tests::{block, icon, illustrated};
    use std::time::{Duration, Instant};
    fn wire(what: u32, uid: u32, flags: u32, tip: &str) -> Vec<u8> {
        let mut b = vec![0u8; 8 + 956];
        let mut put = |at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put(0, 0x3475_3423);
        put(4, what);
        put(8 + 4, 0xFFFF_FF00);
        put(8 + 8, uid);
        put(8 + 12, flags);
        put(8 + 16, 1234);
        for (i, u) in tip.encode_utf16().enumerate() {
            b[8 + 24 + i * 2..][..2].copy_from_slice(&u.to_le_bytes());
        }
        b
    }
    #[test]
    fn life_of_an_icon() {
        let mut l = vec![];
        let go = |l: &mut Vec<Icon>, b: Vec<u8>| apply(l, &parse(&b).unwrap(), |_| None, drop);
        assert_eq!(go(&mut l, wire(MODIFY, 7, 5, "x")), None, "changing an unknown icon fails");
        assert_eq!(go(&mut l, wire(ADD, 7, 5, "Zażółć")), Some(true));
        assert_eq!((l[0].tip.as_str(), l[0].hwnd, l[0].callback), ("Zażółć", -256, 1234));
        assert_eq!(go(&mut l, wire(MODIFY, 7, 4, "Zażółć")), Some(false), "same tip, nothing to redraw");
        let mut version = wire(SETVERSION, 7, 0, "");
        version[8 + 800] = 4;
        assert_eq!(go(&mut l, version.clone()), Some(true), "clicks are sent differently now");
        assert_eq!((l[0].version, go(&mut l, version)), (4, Some(false)));
        assert_eq!(go(&mut l, wire(DELETE, 7, 0, "")), Some(true));
        assert!(l.is_empty());
    }
    /// Its program was there before us, and only ever changes it.
    #[test]
    fn a_change_that_says_everything_brings_the_icon() {
        let mut l = vec![];
        let go = |l: &mut Vec<Icon>, flags| adopt(l, &parse(&wire(MODIFY, 7, flags, "x")).unwrap(), |_| None);
        assert!(!go(&mut l, NIF_TIP.0 | NIF_MESSAGE.0), "no picture");
        assert!(!go(&mut l, NIF_TIP.0 | NIF_ICON.0), "nobody to tell about clicks");
        assert!(l.is_empty());
        assert!(go(&mut l, 7));
        assert_eq!((l[0].uid, l[0].callback, l[0].tip.as_str()), (7, 1234, "x"));
        assert_eq!(apply(&mut l, &parse(&wire(ADD, 7, 7, "x")).unwrap(), |_| None, drop), Some(false), "added properly later, it stays one icon");
    }
    #[test]
    fn a_click_is_told_in_the_way_that_was_asked_for() {
        let icon = |version| Icon { uid: 7, version, ..Default::default() };
        assert_eq!(wording(&icon(3), NIN_BALLOONUSERCLICK, 5, 6), (WPARAM(7), LPARAM(0x405)));
        assert_eq!(wording(&icon(4), NIN_BALLOONUSERCLICK, 5, -1), (WPARAM(0xFFFF_0005), LPARAM(0x7_0405)));
    }
    /// As Proton VPN does it: the window comes with the icon and is left out afterwards.
    #[test]
    fn an_icon_named_by_guid_keeps_its_window() {
        let named = |what: u32, window: u32, state: u32| {
            let mut b = wire(what, 0, NIF_GUID.0 | NIF_STATE.0, "");
            let mut put = |at: usize, v: u32| b[8 + at..][..4].copy_from_slice(&v.to_le_bytes());
            put(4, window);
            put(280, state);
            put(284, NIS_HIDDEN.0);
            put(936, 0x5048_7227);
            b
        };
        let mut l = vec![];
        let go = |l: &mut Vec<Icon>, b: Vec<u8>| apply(l, &parse(&b).unwrap(), |_| None, drop);
        assert_eq!(go(&mut l, named(ADD, 67296, NIS_HIDDEN.0)), Some(true));
        let key = l[0].pin_key.clone();
        assert_eq!(go(&mut l, named(MODIFY, 0, 0)), Some(true), "it comes out of hiding");
        assert_eq!((l.len(), l[0].hwnd, l[0].hidden), (1, 67296, false));
        go(&mut l, named(DELETE, 67296, 0));
        go(&mut l, named(ADD, 72951, 0));
        assert_eq!(l[0].pin_key, key);
    }
    #[test]
    fn an_icon_by_number_leaves_the_one_by_guid_alone() {
        let mut l = vec![];
        let go = |l: &mut Vec<Icon>, what: u32, guid: u128, tip: &str| {
            let flags = NIF_TIP.0 | if guid != 0 { NIF_GUID.0 } else { 0 };
            apply(l, &Request { guid, ..parse(&wire(what, 7, flags, tip)).unwrap() }, |_| None, drop)
        };
        go(&mut l, ADD, 5, "Named");
        go(&mut l, MODIFY, 0, "Renamed");
        assert_eq!((l.len(), l[0].tip.as_str()), (1, "Renamed"), "it left out the GUID");
        go(&mut l, ADD, 0, "Numbered");
        assert_eq!(l.len(), 2);
        go(&mut l, DELETE, 0, "");
        assert_eq!((l.len(), l[0].tip.as_str()), (1, "Renamed"));
    }
    #[test]
    fn ask_once_for_an_icon_that_went_to_explorer() {
        let mut restart = Restart { bar: 10, ..Default::default() };
        let owner = |h| if h == 42 { 7 } else { 0 };
        let icon = Icon { hwnd: 42, guid: 123, image: Some(Pixels { w: 1, h: 1, bgra: vec![0; 4] }.into()), ..Default::default() };
        let mut list = vec![icon.clone()];
        let mut delete = parse(&wire(DELETE, 0, NIF_GUID.0, "")).unwrap();
        delete.hwnd = 0;
        delete.guid = 123;
        // The old bar is gone, but we haven't had a timer tick yet.
        assert_eq!(apply(&mut list, &delete, |_| None, |i| restart.remember(&i, owner)), Some(true));
        assert!(list.is_empty());
        assert_eq!(restart.removed.len(), 1);
        assert!(restart.tick(0, true, &list, owner).is_empty());
        assert!(restart.tick(0, true, &list, owner).is_empty());
        assert!(restart.tick(11, false, &list, owner).is_empty());
        restart.remember(&Icon { guid: 456, ..icon }, owner);
        assert!(restart.tick(12, false, &list, owner).is_empty());
        assert!(restart.tick(12, true, &list, owner).is_empty());
        assert_eq!(restart.tick(12, true, &list, owner), [42], "one message even for two icons");
        assert!(restart.tick(12, true, &list, owner).is_empty());
    }
    #[test]
    fn ask_again_only_who_has_no_icon() {
        // Two windows each of a program whose icon came and one whose icon did not, and one of our own.
        let owner = |h| match h {
            1 | 2 => 7,
            3 | 4 => 8,
            _ => std::process::id(),
        };
        let icon = Icon { hwnd: 2, ..Default::default() };
        assert_eq!(without_icon(1..=5, &[icon], owner), [3, 4]);
        assert_eq!(without_icon(1..=5, &[], owner), [1, 2, 3, 4]);
    }
    #[test]
    fn nobody_is_asked_for_an_icon_forever() {
        let mut asked = Asked::default();
        let owner = |h| h as u32 + 1_000_000;
        for _ in 0..TRIES {
            assert_eq!(asked.missing(vec![1, 2], &[], owner), [1, 2]);
        }
        assert!(asked.missing(vec![1, 2], &[], owner).is_empty());
        assert_eq!(asked.missing(vec![2, 3], &[], owner), [3], "a program that has just started");
        assert_eq!(asked.missing(vec![1, 2], &[], owner), [1], "another window by the same name");
    }
    #[test]
    fn skip_normal_deletes_returned_icons_and_reused_windows() {
        let mut restart = Restart { bar: 10, ..Default::default() };
        let icon = Icon { hwnd: 42, guid: 123, image: Some(Pixels { w: 1, h: 1, bgra: vec![0; 4] }.into()), ..Default::default() };
        restart.remember(&icon, |_| 7);
        assert!(restart.removed.is_empty(), "old taskbar still alive");
        let owner = |h| if h == 10 { 0 } else { 7 };
        restart.remember(&icon, owner);
        restart.remember(&Icon { hwnd: 43, guid: 0, ..icon.clone() }, owner);
        assert_eq!(restart.removed.len(), 2);
        let list = [Icon { hwnd: 44, ..icon }];
        for _ in 0..3 {
            assert!(restart.tick(11, true, &list, |h| if h == 43 { 8 } else { 7 }).is_empty());
        }
        assert!(restart.removed.is_empty());
    }
    #[test]
    fn a_program_learns_where_its_icon_was_clicked() {
        let ask = |what: u32, window: u32, uid: u32, guid: u128| {
            let mut b: Vec<u8> = [0x3475_3423, what, 40, 0, window, uid].iter().flat_map(|v: &u32| v.to_le_bytes()).collect();
            b.extend(guid.to_le_bytes());
            b
        };
        // On a screen to the left of the main one.
        let mut i = Located { hwnd: -256, uid: 7, guid: 0, place: RECT { left: -300, top: 1030, right: -268, bottom: 1062 } };
        let pair = |v: Option<isize>| v.map(|v| (v as i16, (v >> 16) as i16));
        assert_eq!(pair(whereabouts(&ask(1, 0xFFFF_FF00, 7, 0), &i)), Some((-300, 1030)));
        assert_eq!(pair(whereabouts(&ask(2, 0xFFFF_FF00, 7, 0), &i)), Some((32, 32)), "the size and not the other corner");
        assert_eq!(whereabouts(&ask(1, 0xFFFF_FF00, 8, 0), &i), None, "another icon");
        assert_eq!(whereabouts(&ask(1, 0, 0, 5), &i), None);
        i.guid = 5;
        assert_eq!(pair(whereabouts(&ask(1, 0, 0, 5), &i)), Some((-300, 1030)));
        assert_eq!(whereabouts(&ask(1, 0, 0, 5)[..30], &i), None);
        assert_eq!(whereabouts(&[], &i), None);
    }
    #[test]
    fn a_blinking_icon_keeps_its_place() {
        let mut l = vec![];
        let mut go = |what, hicon| {
            let r = Request { hicon, ..parse(&wire(what, 7, NIF_ICON.0, "")).unwrap() };
            apply(&mut l, &r, |i| (i != 0).then(|| Pixels { w: 1, h: 1, bgra: vec![255; 4] }), drop);
            (l[0].available(), l[0].image.as_ref().map(|p| p.bgra[0]))
        };
        assert_eq!(go(ADD, 0), (false, None));
        assert_eq!(go(MODIFY, 1), (true, Some(255)));
        assert_eq!(go(MODIFY, 0), (true, Some(0)));
        assert_eq!(go(MODIFY, 1), (true, Some(255)));
    }
    #[test]
    fn an_icon_hears_of_the_pointer() {
        const CALLBACK: u32 = WM_APP + 8;
        thread_local!(static GOT: RefCell<Vec<(usize, isize)>> = const { RefCell::new(vec![]) });
        unsafe extern "system" fn hear(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            if m == CALLBACK {
                GOT.with_borrow_mut(|v| v.push((w.0, l.0 & 0xFFFF)));
            }
            unsafe { DefWindowProcW(h, m, w, l) }
        }
        let h = unsafe {
            let wc = WNDCLASSW { lpfnWndProc: Some(hear), lpszClassName: w!("SmoothTrayTest"), ..Default::default() };
            RegisterClassW(&wc);
            CreateWindowExW(Default::default(), wc.lpszClassName, None, Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None).unwrap()
        };
        let mut i = Icon { hwnd: id(h), callback: CALLBACK, uid: 3, version: 4, ..Default::default() };
        let mut hover = Hover::default();
        let place = RECT { left: -40, ..Default::default() };
        hover.to(&i, -30, 20, place);
        assert_eq!(HOVERED.lock().unwrap().as_ref().map(|l| l.place), Some(place));
        i.tip = "new".into();
        hover.to(&i, -30, 20, place);
        hover.rest();
        hover.rest();
        hover.end();
        hover.end();
        assert!(HOVERED.lock().unwrap().is_none());
        i.version = 0;
        hover.to(&i, 5, 6, place);
        hover.rest();
        hover.end();
        let _ = unsafe { DestroyWindow(h) };
        let got = GOT.take();
        assert_eq!(got[0], (0x0014_FFE2, WM_MOUSEMOVE as isize));
        let said: Vec<u32> = got.iter().map(|g| g.1 as u32).collect();
        assert_eq!(said, [WM_MOUSEMOVE, WM_MOUSEHOVER, NIN_POPUPOPEN, WM_MOUSELEAVE, NIN_POPUPCLOSE, WM_MOUSEMOVE, WM_MOUSEHOVER, WM_MOUSELEAVE]);
        assert_eq!(got[5].0, 3);
    }
    #[test]
    fn only_as_administrator_we_listen_to_more_than_icons_from_below() {
        assert_eq!(allowed(false).collect::<Vec<_>>(), [WM_COPYDATA]);
        assert_eq!(allowed(true).count(), 1025);
    }
    #[test]
    fn badges_come_change_and_go() {
        let mut all = Badges::new();
        let number = |n: u8| Some(Pixels { w: 1, h: 1, bgra: vec![n; 4] });
        assert!(!put_badge(&mut all, 7, None), "there was none");
        assert!(put_badge(&mut all, 7, number(1)));
        assert!(!put_badge(&mut all, 7, number(1)), "the same one again, nothing to draw");
        assert!(put_badge(&mut all, 7, number(2)) && all[&7].bgra[0] == 2);
        assert!(put_badge(&mut all, 7, None) && all.is_empty());
    }
    /// A `Host` for this thread, and what it tells the shell.
    fn host() -> std::sync::mpsc::Receiver<Event> {
        let (tell, told) = std::sync::mpsc::channel();
        let post: Post<Event> = Arc::new(move |e| drop(tell.send(e)));
        HOST.set(Some(Host { icons: vec![], badges: Badges::new(), progress: HashMap::new(), buttons: thumbs::Rows::new(), post, restart: Restart::default(), asked: Asked::default(), calls: 0 }));
        told
    }
    #[test]
    #[ignore = "makes a desktop that nobody sees"]
    fn a_huge_icon_is_left_out() {
        let desktop = Desktop::new();
        let there = desktop.handle();
        // Explorer has no taskbar there, so nobody else hears of it.
        let test = move || unsafe {
            enter(there);
            let told = host();
            let (small, huge) = (icon(32), icon(1025));
            let send = |uid, i: HICON| {
                let mut b = wire(ADD, uid, NIF_ICON.0, "");
                b[8 + 20..][..4].copy_from_slice(&(i.0 as u32).to_le_bytes());
                let c = COPYDATASTRUCT { dwData: 1, cbData: b.len() as u32, lpData: b.as_ptr() as _ };
                proc(hwnd(0), WM_COPYDATA, WPARAM(0), LPARAM(&c as *const _ as isize)).0
            };
            assert_eq!((send(1, small), send(2, huge)), (1, 1));
            let Some(Event::Icons(all)) = told.try_iter().last() else { panic!("no icons") };
            assert_eq!(all.iter().map(|i| (i.uid, i.image.as_ref().map(|p| p.w))).collect::<Vec<_>>(), [(1, Some(32)), (2, None)]);
            tasks_proc(hwnd(0), OVERLAY, WPARAM(7), LPARAM(huge.0 as isize));
            assert_eq!(told.try_iter().count(), 0, "no badge");
            tasks_proc(hwnd(0), OVERLAY, WPARAM(7), LPARAM(small.0 as isize));
            assert_eq!(told.try_iter().count(), badges_wanted() as usize);
            DestroyIcon(small).unwrap();
            DestroyIcon(huge).unwrap();
        };
        std::thread::spawn(test).join().unwrap();
    }
    /// The rows in what the shell was told since the last time: how many messages, and of the last one each window with its tips.
    fn told(rx: &std::sync::mpsc::Receiver<Event>) -> (usize, Vec<(isize, Vec<String>)>) {
        let all: Vec<_> = rx.try_iter().map(|e| if let Event::Buttons(rows) = e { rows } else { panic!("{e:?}") }).collect();
        let last = all.last().map(|rows| rows.iter().map(|(w, r)| (*w, r.shown().map(|b| b.tip.clone()).collect())).collect());
        (all.len(), last.unwrap_or_default())
    }
    #[test]
    fn buttons_are_told_when_they_change_and_always_passed_on() {
        thread_local!(static PASSED: RefCell<Vec<(u32, usize, isize)>> = const { RefCell::new(vec![]) });
        unsafe extern "system" fn list(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            if m < WM_USER {
                return unsafe { DefWindowProcW(h, m, w, l) };
            }
            PASSED.with_borrow_mut(|v| v.push((m, w.0, l.0)));
            LRESULT(7)
        }
        let rx = host();
        let other = Other::new();
        unsafe {
            // Explorer's list, so that nothing goes to the real one, and two windows with buttons.
            let real = bar(w!("SmoothTestReal"), list, Some(HWND_MESSAGE));
            KNOWN.set(id(real));
            let window = || bar(w!("SmoothTestReal"), list, Some(HWND_MESSAGE));
            let (one, two) = (window(), window());
            let send = |m, h: HWND, number| {
                assert_eq!(tasks_proc(real, m, WPARAM(h.0 as usize), LPARAM(number)).0, 7, "the answer is the one of Explorer");
                assert_eq!(PASSED.take(), [(m, h.0 as usize, number)], "as it came");
                told(&rx)
            };
            let (mute, unmute) = (other.lend(&block(1, "Mute")), other.lend(&block(1, "Unmute")));
            assert_eq!(send(thumbs::ADD, one, mute.number()), (1, vec![(id(one), vec!["Mute".into()])]));
            assert_eq!(send(thumbs::ADD, one, mute.number()), (0, vec![]), "the same again");
            assert_eq!(send(thumbs::UPDATE, one, unmute.number()), (1, vec![(id(one), vec!["Unmute".into()])]));
            assert_eq!(send(thumbs::ADD, two, mute.number()).1.len(), 2);
            for n in WRONG {
                assert_eq!(send(thumbs::ADD, one, n).0, 0, "{n:x}");
            }
            let [list, button] = illustrated(1).map(|b| other.lend(&b));
            assert_eq!(send(thumbs::PICTURES, one, list.number()).0, 0, "no button shows one of them");
            assert_eq!(send(thumbs::UPDATE, one, button.number()).0, 1);
            assert!(HOST.with_borrow(|host| host.as_ref().unwrap().buttons[&id(one)].shown().all(|b| b.image.is_some())));
            assert_eq!(send(thumbs::ADD - 1, one, mute.number()).0, 0);
            forget_closed();
            assert_eq!(told(&rx).0, 0, "both are still there");
            DestroyWindow(one).unwrap();
            forget_closed();
            assert_eq!(told(&rx), (1, vec![(id(two), vec!["Mute".into()])]));
            assert_eq!(send(thumbs::ADD, one, mute.number()).0, 0, "a window that is gone");
            DestroyWindow(two).unwrap();
            forget_closed();
            forget_closed();
            assert_eq!(told(&rx), (1, vec![]), "once is enough");
            DestroyWindow(real).unwrap();
        }
    }
    #[test]
    fn a_window_has_one_number() {
        host();
        let other = Other::new();
        let lent = other.lend(&block(1, "x"));
        unsafe {
            let h = CreateWindowExW(Default::default(), w!("Static"), None, Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None).unwrap();
            // In place of Explorer's list, so that nothing goes to the real one.
            KNOWN.set(id(h));
            for more in [0, 1 << 32, 1 << 40, -1 << 32] {
                for (m, l) in [(DONE, 1), (thumbs::ADD, lent.number())] {
                    tasks_proc(h, m, WPARAM((id(h) | more) as usize), LPARAM(l));
                }
            }
            let (progress, rows) = HOST.with_borrow(|host| host.as_ref().map(|h| (h.progress.clone(), h.buttons.clone()))).unwrap();
            assert_eq!((progress.into_keys().collect::<Vec<_>>(), rows.into_keys().collect::<Vec<_>>()), (vec![id(h)], vec![id(h)]));
            DestroyWindow(h).unwrap();
        }
    }
    #[test]
    fn progress_grows_pauses_and_ends() {
        let mut all = HashMap::new();
        let mut go = |m, l| (put_progress(&mut all, 7, m, l), all.get(&7).map(|p| (p.percent, p.pace)));
        assert_eq!(go(PACE, TBPF_INDETERMINATE.0 as isize), (false, None), "no number to show");
        assert_eq!(go(DONE, WHOLE / 2), (true, Some((50, Pace::Going))));
        assert_eq!(go(DONE, WHOLE / 2 + 1), (false, Some((50, Pace::Going))), "less than one per cent more");
        assert_eq!(go(PACE, TBPF_PAUSED.0 as isize), (true, Some((50, Pace::Paused))));
        assert_eq!(go(DONE, WHOLE * 9), (true, Some((100, Pace::Paused))));
        assert_eq!(go(PACE, 0), (true, None));
    }
    #[test]
    fn rubbish_is_refused() {
        assert_eq!(parse(&[]), None);
        assert_eq!(parse(&[1; 40]), None);
        assert!(parse(&wire(ADD, 1, 0, "a")[..40]).is_some_and(|r| r.tip.is_empty()));
    }
    #[test]
    fn only_the_hidden_taskbar_is_no_bar_that_waits() {
        let bars = [hwnd(0x1_04D2), hwnd(-0x7FFF_FF00)];
        assert!(names(LRESULT(0x1_04D2), &bars));
        assert!(names(LRESULT(0x8000_0100), &bars), "without the sign");
        assert!(!names(LRESULT(0x1_04D3), &bars), "the bar of another program");
        assert!(!names(LRESULT(0x1_04D2), &[]));
    }
    #[test]
    fn appbar_wire_layout_matches_windows() {
        assert_eq!(size_of::<AppBarDataV2>(), 40);
        assert_eq!(size_of::<AppBarMsg>(), 64);
        assert_eq!(std::mem::offset_of!(AppBarDataV2, rect), 16);
        assert_eq!(std::mem::offset_of!(AppBarMsg, message), 40);
        assert_eq!(std::mem::offset_of!(AppBarMsg, shared), 48);
        assert_eq!(std::mem::offset_of!(AppBarMsg, source_pid), 56);
        let data = strip(7);
        assert_eq!(AppBarDataV2::from(data.bytes()).unwrap().bytes(), data.bytes());
        assert!(AppBarDataV2::from(&data.bytes()[..39]).is_none() && AppBarDataV2::from(&[0; 40]).is_none());
        assert!(AppBarDataV2::from(AppBarDataV2 { size: 48, ..data }.bytes()).is_none());
    }

    /// A question about a strip along the edge, as `SHAppBarMessage` asks it.
    fn strip(hwnd: u32) -> AppBarDataV2 {
        AppBarDataV2 { size: 40, hwnd, callback: 0, edge: ABE_BOTTOM, rect: RECT { left: 1, top: 2, right: 3, bottom: 4 }, param: 0 }
    }
    fn question(shared: isize, source_pid: u32) -> AppBarMsg {
        AppBarMsg { data: strip(7), message: ABM_SETPOS, _pad0: 0, shared: shared as i64, source_pid, _pad1: 0 }
    }
    /// The message goes to `to` with this in it.
    fn sent<R>(msg: &AppBarMsg, to: impl FnOnce(&COPYDATASTRUCT) -> R) -> R {
        to(&COPYDATASTRUCT { dwData: 0, cbData: size_of::<AppBarMsg>() as u32, lpData: msg as *const _ as *mut c_void })
    }
    fn bytes(msg: &AppBarMsg) -> &[u8] {
        unsafe { std::slice::from_raw_parts(msg as *const _ as *const u8, size_of::<AppBarMsg>()) }
    }
    /// What the taskbar of Explorer in a test has heard: the message, and the block with it if there was one to be read.
    static HEARD: Mutex<Vec<(AppBarMsg, Option<AppBarDataV2>)>> = Mutex::new(vec![]);
    /// It answers 5 without a block, 7 with one, which it changes, and 9 if it cannot be read.
    unsafe extern "system" fn explorers(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if m != WM_COPYDATA {
            return unsafe { DefWindowProcW(h, m, w, l) };
        }
        let Some(msg) = (unsafe { appbar(&*(l.0 as *const COPYDATASTRUCT)) }) else { return LRESULT(1) };
        let block = Block::open(msg.shared as isize);
        let data = block.as_ref().and_then(|b| AppBarDataV2::from(&b.read(40)?));
        if let Ok(mut all) = HEARD.lock() {
            all.push((msg, data));
        }
        match (block, data) {
            _ if msg.shared == 0 => LRESULT(5),
            (Some(b), Some(mut d)) => {
                d.rect.left += 1000;
                b.write(d.bytes());
                LRESULT(7)
            }
            _ => LRESULT(9),
        }
    }
    unsafe fn bar(class: PCWSTR, proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT, parent: Option<HWND>) -> HWND {
        unsafe {
            let me: HINSTANCE = GetModuleHandleW(None).unwrap().into();
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: me, lpszClassName: class, ..Default::default() });
            let h = CreateWindowExW(Default::default(), class, None, WS_POPUP, 0, 0, 0, 0, parent, None, Some(me), None).unwrap();
            // Another test may have been first with the class.
            SetWindowLongPtrW(h, GWLP_WNDPROC, proc as *const () as isize);
            h
        }
    }
    const EXPLORER: PCWSTR = w!("SmoothTestExplorer");

    #[test]
    fn a_question_about_app_bars_with_a_wrong_block_ends_nobody() {
        let me = std::process::id();
        unsafe {
            let real = bar(EXPLORER, explorers, Some(HWND_MESSAGE));
            let ask = |msg: &AppBarMsg| {
                HEARD.lock().unwrap().clear();
                let answer = sent(msg, |c| forward_appbar(real, WPARAM(7), c)).0;
                (answer, HEARD.lock().unwrap().iter().map(|m| bytes(&m.0) == bytes(msg)).collect::<Vec<_>>())
            };
            assert_eq!(ask(&question(0, me)), (5, vec![true]), "most of them come without a block");
            for n in WRONG {
                assert_eq!(ask(&question(n, me)), (9, vec![true]), "{n:x} goes on as it came");
                for pid in [0, 4, me + 4, u32::MAX] {
                    assert_eq!(ask(&question(n, pid)), (0, vec![]), "{n:x} of {pid}");
                }
            }
            let mine = strip(7);
            assert_eq!(ask(&question(&mine as *const _ as isize, me)).0, 9, "nobody else knows whose address that is");
            assert_eq!(mine.rect.left, 1);
            let other = Other::new();
            for short in [&[1u8][..], &[0xFF; 39], &strip(7).bytes()[4..]] {
                let block = other.lend(short);
                assert_eq!(ask(&question(block.number(), me)), (9, vec![true]));
                assert_eq!(block.read(short.len()).as_deref(), Some(short), "it is as it was");
            }
            // Half of the message is none.
            let half = COPYDATASTRUCT { dwData: 0, cbData: 32, lpData: bytes(&question(0xC001, 4)).as_ptr() as _ };
            assert_eq!(forward_appbar(real, WPARAM(7), &half).0, 1);
            let none = COPYDATASTRUCT { dwData: 0, cbData: 64, lpData: std::ptr::null_mut() };
            assert!(appbar(&none).is_none());
            DestroyWindow(real).unwrap();
        }
    }

    /// Our taskbar in the test below. Explorer's is one of the other process.
    unsafe extern "system" fn ours(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            match FindWindowW(EXPLORER, None) {
                Ok(real) if m == WM_COPYDATA => forward_appbar(real, w, &*(l.0 as *const COPYDATASTRUCT)),
                _ => DefWindowProcW(h, m, w, l),
            }
        }
    }
    unsafe fn listen(ready: std::sync::mpsc::Sender<(isize, u32)>, h: HWND) {
        unsafe {
            ready.send((id(h), windows::Win32::System::Threading::GetCurrentThreadId())).unwrap();
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                DispatchMessageW(&m);
            }
            let _ = DestroyWindow(h);
        }
    }
    const WAIT: Duration = Duration::from_secs(10);
    /// Take messages until there is an answer.
    unsafe fn until<T>(mut answer: impl FnMut() -> Option<T>) -> T {
        let start = Instant::now();
        loop {
            let mut m = MSG::default();
            while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe { DispatchMessageW(&m) };
            }
            if let Some(a) = answer() {
                return a;
            }
            assert!(start.elapsed() < WAIT);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    #[test]
    #[ignore = "makes a desktop that nobody sees, and two more processes on it"]
    fn buttons_reach_the_shell_and_explorer() {
        let desktop = Desktop::new();
        // A thread with a window cannot change its desktop.
        let play = || unsafe {
            enter(desktop.handle());
            let rx = host();
            let mut explorer = desktop.run("tray::tests::an_explorer_that_hears_of_buttons");
            KNOWN.set(id(until(|| FindWindowW(EXPLORER, None).ok())));
            let first = bar(w!("Shell_TrayWnd"), ours, None);
            let list = bar(w!("SmoothTestTasks"), tasks_proc, Some(HWND_MESSAGE));
            SetPropW(first, TASKS, Some(HANDLE(list.0))).unwrap();
            let mut program = desktop.run("thumbs::tests::a_program_with_buttons");
            let mut tips = vec![];
            let ended = until(|| {
                for e in rx.try_iter() {
                    let Event::Buttons(rows) = e else { panic!("{e:?}") };
                    let row = rows.values().next().unwrap();
                    tips.push(row.shown().map(|b| (b.tip.clone(), b.image.as_ref().map(|p| p.w))).collect::<Vec<_>>());
                    // Its program waits for one click, and ends.
                    if tips.len() == 2 {
                        assert!(row.press(40001));
                    }
                }
                program.try_wait().unwrap()
            });
            assert_eq!(tips, [[("Mute".into(), Some(16))], [("Unmute".into(), Some(16))]]);
            assert!(ended.success() && until(|| explorer.try_wait().unwrap()).success());
            forget_closed();
            assert_eq!(told(&rx), (1, vec![]));
            DestroyWindow(list).unwrap();
            DestroyWindow(first).unwrap();
        };
        std::thread::scope(|s| s.spawn(play).join()).unwrap();
    }
    #[test]
    #[ignore = "a process of the test above"]
    fn an_explorer_that_hears_of_buttons() {
        let Some(desktop) = invited() else { return };
        enter(desktop);
        thread_local!(static ROWS: RefCell<(thumbs::Rows, u32)> = RefCell::default());
        unsafe extern "system" fn list(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            if let thumbs::ADD | thumbs::UPDATE = m {
                // The block was made for Smooth, and has to be good for whoever gets it next.
                ROWS.with_borrow_mut(|(all, n)| *n += thumbs::hear(all, m, w.0 as isize, l.0) as u32);
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(h, m, w, l) }
        }
        unsafe {
            let h = bar(EXPLORER, list, None);
            until(|| ROWS.with_borrow(|r| r.1 == 2).then_some(()));
            let all = ROWS.take().0;
            let row = all.values().next().unwrap();
            assert_eq!(row.shown().map(|b| (b.tip.as_str(), b.image.as_ref().map(|p| p.w))).collect::<Vec<_>>(), [("Unmute", Some(16))]);
            DestroyWindow(h).unwrap();
        }
    }
    /// The bar that is ours, by its number.
    const OWN: u32 = 0x4321;
    fn own() -> APPBARDATA {
        let d = strip(OWN);
        APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd(OWN as isize), uEdge: d.edge, rc: d.rect, ..Default::default() }
    }

    #[test]
    #[ignore = "makes a desktop that nobody sees, and a second process on it"]
    fn app_bars_of_everybody_reach_explorer() {
        let desktop = Desktop::new();
        let there = desktop.handle();
        let (ready, thread) = std::sync::mpsc::channel();
        let host = std::thread::spawn(move || unsafe {
            enter(there);
            listen(ready, bar(w!("Shell_TrayWnd"), ours, None));
        });
        let (_, thread) = thread.recv().unwrap();
        let mut program = desktop.run("tray::tests::a_program_with_an_app_bar");
        // All the while the other one sends what it likes.
        let asked = std::thread::spawn(move || {
            enter(there);
            let mut asked = 0;
            let ended = loop {
                if let Ok(real) = unsafe { FindWindowW(EXPLORER, None) } {
                    asked += set_appbar_at(real, &own()) as u32;
                    // By our own taskbar the answer does not come back, and that is all.
                    let mut d = own();
                    let answer = unsafe { SHAppBarMessage(ABM_GETTASKBARPOS, &mut d) };
                    assert!((answer == 9 || answer == 0) && d.rc.left == 1, "{answer}");
                }
                if let Some(ended) = program.try_wait().unwrap() {
                    break ended;
                }
            };
            (asked, ended)
        });
        let (asked, ended) = asked.join().unwrap();
        let _ = unsafe { PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
        host.join().unwrap();
        assert!(asked > 0 && ended.success(), "{asked} {ended}");
    }
    #[test]
    #[ignore = "the second process of the test above"]
    fn a_program_with_an_app_bar() {
        let Some(desktop) = invited() else { return };
        enter(desktop);
        let (ready, real) = std::sync::mpsc::channel();
        std::thread::spawn(move || unsafe {
            enter(desktop);
            listen(ready, bar(EXPLORER, explorers, None));
        });
        real.recv().unwrap();
        let (me, first) = (std::process::id(), unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.unwrap());
        let smooth = crate::wins::pid(first);
        assert!(smooth != me && smooth != 0);
        let honest = || {
            for m in [ABM_NEW, ABM_REMOVE, ABM_QUERYPOS, ABM_SETPOS, ABM_GETSTATE, ABM_GETTASKBARPOS, ABM_GETAUTOHIDEBAR, ABM_SETSTATE, ABM_GETAUTOHIDEBAREX] {
                let mut d = APPBARDATA { hWnd: hwnd(7), ..own() };
                let answer = unsafe { SHAppBarMessage(m, &mut d) };
                let shared = matches!(m, ABM_QUERYPOS | ABM_SETPOS | ABM_GETTASKBARPOS);
                assert_eq!((answer, d.rc.left), if shared { (7, 1001) } else { (5, 1) }, "message {m}");
            }
        };
        honest();
        let ask = |msg: &AppBarMsg| sent(msg, |c| unsafe { SendMessageW(first, WM_COPYDATA, Some(WPARAM(7)), Some(LPARAM(c as *const _ as isize))) }.0);
        for _ in 0..50 {
            for n in WRONG {
                assert_eq!(ask(&question(n, smooth)), 9, "{n:x}");
                for pid in [me, 0, 4, u32::MAX] {
                    assert_eq!(ask(&question(n, pid)), 0, "{n:x} of {pid}");
                }
            }
            let short = Lent::new(&[40], smooth).unwrap();
            assert_eq!(ask(&question(short.number(), me)), 0);
            // So far it looks right, and what is missing is empty.
            assert_eq!(ask(&question(short.number(), smooth)), 7);
            assert_eq!(ask(&question(Lent::new(&[41; 30], smooth).unwrap().number(), smooth)), 9);
        }
        honest();
        // Those of Smooth itself look the same as an honest one.
        let start = std::time::Instant::now();
        let of = |hwnd: u32| HEARD.lock().unwrap().iter().find(|m| m.0.message == ABM_SETPOS && m.0.data.hwnd == hwnd && m.1.is_some()).copied();
        while of(OWN).is_none() && start.elapsed().as_secs() < 10 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let ((msg, data), (theirs, _)) = (of(OWN).unwrap(), of(7).unwrap());
        assert_eq!(data.unwrap().bytes(), strip(OWN).bytes());
        assert_eq!((msg.data.bytes(), msg.source_pid), (strip(OWN).bytes(), me));
        assert_eq!((theirs.data.bytes(), theirs.source_pid), (strip(7).bytes(), me));
    }
}
