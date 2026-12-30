//! The buttons programs put below the preview of their window (`ITaskbarList3::ThumbBarAddButtons`).
//!
//! They come to the list of tasks (see `tray.rs`) as a block of memory both sides can see. How that looks is not documented,
//! and any program may send one, so nothing in it is believed: it is copied once and read from the copy.
use crate::image::{self, Pixels};
use crate::shared::Block;
use crate::util::{hwnd, text};
use std::collections::HashMap;
use std::sync::Arc;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::ILC_MASK;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// All buttons of a window (`ThumbBarAddButtons`), and what is new about them (`ThumbBarUpdateButtons`).
pub const ADD: u32 = WM_USER + 76;
pub const UPDATE: u32 = WM_USER + 77;
/// Pictures for the buttons that name one by its place (`ThumbBarSetImageList`), before the buttons or after them.
pub const PICTURES: u32 = WM_USER + 78;
/// Windows takes no more for one window.
pub const MOST: usize = 7;
/// How many there are, and then each one: mask, id, place in the list of pictures, icon, tip, flags.
const HEAD: usize = 4;
const TIP: usize = 260;
const EACH: usize = 16 + TIP * 2 + 4;
/// Nothing is drawn larger than that here, neither on a button nor in the notification area or as a badge. A side of it, in pixels.
const KEPT: u32 = 256;
/// Some programs hand over the large picture they have. More than that is not even looked at.
const LARGEST: i32 = 1024;
/// A list of pictures is kept as it came, as a button may name another one of it later. Sixteen of 64 pixels take a quarter of a megabyte.
const LIST: usize = 2 << 20;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Button {
    /// Its program knows it by this.
    pub id: u32,
    pub tip: String,
    pub image: Option<Arc<Pixels>>,
    /// Which one of the list of its window that is, unless it has one of its own.
    pub place: Option<i32>,
    pub enabled: bool,
    pub hidden: bool,
    /// Without a surface of its own, even under the pointer.
    pub bare: bool,
    /// The preview closes with a click.
    pub closes: bool,
    /// Only there to be looked at.
    pub still: bool,
}
impl Button {
    pub fn works(&self) -> bool {
        self.enabled && !self.hidden && !self.still
    }
    /// Whether that is another picture than before.
    fn show(&mut self, new: Option<Pixels>) -> bool {
        let other = self.image.as_deref() != new.as_ref();
        if other {
            self.image = new.map(Arc::new);
        }
        other
    }
}

/// The buttons of one window.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    window: isize,
    /// Whose window it was. Windows gives the number of one that is gone to another.
    pid: u32,
    buttons: Vec<Button>,
    pictures: Option<Arc<List>>,
}
/// By window.
pub type Rows = HashMap<isize, Row>;

impl Row {
    pub fn new(window: isize, pid: u32, buttons: Vec<Button>) -> Self {
        Row { window, pid, buttons, pictures: None }
    }
    /// Those that are to be seen, from the left. Programs keep the others for later.
    pub fn shown(&self) -> impl Iterator<Item = &Button> {
        self.buttons.iter().filter(|b| !b.hidden)
    }
    /// Is it still the window that the buttons were for?
    fn there(&self) -> bool {
        self.pid != 0 && crate::wins::pid(hwnd(self.window)) == self.pid
    }
    /// Tell the program that a button was clicked. Not for one that takes no clicks by now.
    pub fn press(&self, id: u32) -> bool {
        let (m, w, l) = click(id);
        if !self.buttons.iter().any(|b| b.id == id && b.works()) || !self.there() {
            return false;
        }
        unsafe {
            // Some come forward then. The click was not theirs, so Windows would not let them.
            let _ = AllowSetForegroundWindow(self.pid);
            PostMessageW(Some(hwnd(self.window)), m, w, l).is_ok()
        }
    }
}
/// What a program hears of a click. There is only room for the lower half of the id.
pub fn click(id: u32) -> (u32, WPARAM, LPARAM) {
    (WM_COMMAND, WPARAM((THBN_CLICKED << 16 | id & 0xFFFF) as usize), LPARAM(0))
}

/// Take in what the list of tasks was sent: `ADD`, `UPDATE` or `PICTURES`, the window and the block. Only while the message is handled,
/// since the icons are gone right after. Says whether anything changed.
pub fn hear(all: &mut Rows, m: u32, window: isize, block: isize) -> bool {
    let pid = crate::wins::pid(hwnd(window));
    if m == PICTURES {
        let list = open_list(block).and_then(List::new).filter(|_| pid != 0);
        return list.is_some_and(|l| illustrate(all, window, pid, l));
    }
    let Some(told) = open(block).as_deref().and_then(parse).filter(|_| pid != 0) else { return false };
    apply(all, m, window, pid, &told, picture)
}
/// Forget windows that are gone. Says whether there were any.
pub fn tidy(all: &mut Rows) -> bool {
    let n = all.len();
    all.retain(|_, r| r.there());
    n != all.len()
}

/// One button as it was sent. Only what the mask names means anything.
#[derive(Clone, Debug, PartialEq)]
struct Told {
    id: u32,
    place: Option<i32>,
    icon: Option<isize>,
    tip: Option<String>,
    flags: Option<i32>,
}

/// The copy of a block, as much of it as the buttons need.
fn open(block: isize) -> Option<Vec<u8>> {
    let b = Block::open(block)?;
    b.read(needs(&b.read(HEAD)?)?)
}
fn number(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}
/// How long a block has to be that begins like this. `None` if there are no buttons in it, or more than there can be.
fn needs(b: &[u8]) -> Option<usize> {
    let n = number(b, 0)? as usize;
    (1..=MOST).contains(&n).then_some(HEAD + n * EACH)
}
fn parse(b: &[u8]) -> Option<Vec<Told>> {
    let all = b.get(HEAD..needs(b)?)?.as_chunks::<EACH>().0;
    let one = |b: &[u8; EACH]| {
        let mask = number(b, 0)? as i32;
        let has = |f: THUMBBUTTONMASK| mask & f.0 != 0;
        let tip: Vec<u16> = b.get(16..16 + TIP * 2)?.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        Some(Told {
            id: number(b, 4)?,
            place: has(THB_BITMAP).then_some(number(b, 8)? as i32),
            // Handles of windows and icons have 32 bits everywhere.
            icon: has(THB_ICON).then_some(number(b, 12)? as i32 as isize),
            // It has one line.
            tip: has(THB_TOOLTIP).then(|| text(&tip).split_whitespace().collect::<Vec<_>>().join(" ")),
            flags: has(THB_FLAGS).then_some(number(b, 16 + TIP * 2)? as i32),
        })
    };
    all.iter().map(one).collect()
}

/// The copy of a block with a list of pictures: how long it is, and then what `ImageList_Write` makes of it.
fn open_list(block: isize) -> Option<Vec<u8>> {
    let b = Block::open(block)?;
    let n = number(&b.read(HEAD)?, 0)? as usize;
    let mut all = b.read(HEAD + Some(n).filter(|n| *n <= LIST)?)?;
    all.drain(..HEAD);
    Some(all)
}
/// Pictures of one size on one sheet, and perhaps a second sheet that says what is seen of them. The old library of controls puts four in a
/// row, the one of today one below the other.
#[derive(Debug, PartialEq, Eq)]
struct List {
    bytes: Vec<u8>,
    count: usize,
    w: usize,
    h: usize,
    colours: Sheet,
    mask: Option<Sheet>,
}
/// A bitmap as it is in a file, by where its parts are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sheet {
    w: usize,
    h: usize,
    bits: usize,
    palette: usize,
    /// The lowest row comes first.
    rows: usize,
    stride: usize,
    end: usize,
}
impl Sheet {
    fn new(b: &[u8], at: usize) -> Option<Sheet> {
        const HEADERS: usize = 14 + 40;
        let head = b.get(at..)?.first_chunk::<HEADERS>()?;
        let side = |at| number(head, at).map(|n| n as usize).filter(|n| (1..=0x7FFF).contains(n));
        let (w, h, bits) = (side(18)?, side(22)?, number(head, 26)? >> 16);
        // One plane, and nothing compressed.
        let plain = head.starts_with(b"BM") && number(head, 14)? == 40 && head[26..28] == [1, 0] && number(head, 30)? == 0;
        if !plain || !matches!(bits, 1 | 4 | 8 | 24 | 32) {
            return None;
        }
        let bits = bits as usize;
        let colours = if bits <= 8 { 4 << bits } else { 0 };
        let start = number(head, 10)? as usize;
        let (rows, stride) = (at + start, (w * bits).div_ceil(32) * 4);
        let end = rows + stride * h;
        (start >= HEADERS + colours && end <= b.len()).then_some(Sheet { w, h, bits, palette: at + HEADERS, rows, stride, end })
    }
    /// The colour of a point, counted from the top. Without one of its own a point has no alpha.
    fn point(&self, b: &[u8], x: usize, y: usize) -> Option<[u8; 4]> {
        let row = b.get(self.rows + (self.h - 1).checked_sub(y)? * self.stride..)?.get(..self.stride)?;
        let at = x * self.bits / 8;
        Some(match self.bits {
            32 => *row.get(at..)?.first_chunk()?,
            24 => {
                let [b, g, r] = *row.get(at..)?.first_chunk()?;
                [b, g, r, 0]
            }
            bits => {
                let n = *row.get(at)? as usize >> (8 - bits - x * bits % 8) & ((1 << bits) - 1);
                let [b, g, r, _] = *b.get(self.palette + n * 4..)?.first_chunk()?;
                [b, g, r, 0]
            }
        })
    }
}
impl List {
    fn new(bytes: Vec<u8>) -> Option<List> {
        // Name and version, how many, for how many there is room, by how many it grows, width, height, background, flags, four that lie over others.
        const HEAD: usize = 28;
        let b = bytes.get(..HEAD)?;
        let half = |at: usize| u16::from_le_bytes([b[at], b[at + 1]]) as usize;
        let (count, w, h, flags) = (half(4), half(10), half(12), half(18));
        let side = 1..=KEPT as usize;
        if !b.starts_with(b"IL") || !side.contains(&w) || !side.contains(&h) {
            return None;
        }
        let colours = Sheet::new(&bytes, HEAD)?;
        let masked = flags & ILC_MASK.0 as usize != 0;
        let mask = if masked { Some(Sheet::new(&bytes, colours.end).filter(|m| (m.w, m.h) == (colours.w, colours.h))?) } else { None };
        (colours.w >= w).then_some(List { bytes, count, w, h, colours, mask })
    }
    fn picture(&self, place: i32) -> Option<Pixels> {
        let n = usize::try_from(place).ok().filter(|n| *n < self.count)?;
        let across = self.colours.w / self.w;
        let (left, top) = (n % across * self.w, n / across * self.h);
        let all = |s: &Sheet| (0..self.w * self.h).map(|i| s.point(&self.bytes, left + i % self.w, top + i / self.w)).collect::<Option<Vec<_>>>();
        let mut points = all(&self.colours)?;
        if points.iter().all(|p| p[3] == 0) {
            // As with old icons, the mask says what is transparent. Without one, nothing is.
            let mask = self.mask.as_ref().map(all).unwrap_or_else(|| Some(vec![[0; 4]; points.len()]))?;
            points.iter_mut().zip(mask).for_each(|(p, m)| if m[0] == 0 { p[3] = 255 } else { *p = [0; 4] });
        }
        // Windows has multiplied them already. What is brighter than that allows was not meant so.
        let bgra = points.into_iter().flat_map(|[b, g, r, a]| [b.min(a), g.min(a), r.min(a), a]).collect();
        Some(Pixels { w: self.w as u32, h: self.h as u32, bgra })
    }
}
/// Another list for a window. It can come before there are buttons.
fn illustrate(all: &mut Rows, window: isize, pid: u32, list: List) -> bool {
    let row = all.entry(window).or_insert_with(|| Row::new(window, pid, vec![]));
    if row.pid != pid {
        *row = Row::new(window, pid, vec![]);
    }
    let mut changed = false;
    for b in &mut row.buttons {
        if let Some(n) = b.place {
            changed |= b.show(list.picture(n));
        }
    }
    row.pictures = Some(Arc::new(list));
    changed
}

fn apply(all: &mut Rows, m: u32, window: isize, pid: u32, told: &[Told], image: impl Fn(isize) -> Option<Pixels>) -> bool {
    let known = all.get(&window).filter(|r| r.pid == pid);
    let mut buttons = known.map_or(vec![], |r| r.buttons.clone());
    let pictures = known.and_then(|r| r.pictures.clone());
    // Of a window whose first message went to somebody else, a change can say enough.
    let fresh = match m {
        ADD => true,
        UPDATE => buttons.is_empty(),
        _ => return false,
    };
    if fresh {
        buttons.clear();
        for t in told {
            // Without any of it there is no button: the block was shorter than it said, and what follows is empty.
            let drawn = t.icon.is_some() || t.place.is_some();
            let says = drawn || m == ADD && (t.tip.is_some() || t.flags.is_some());
            if says && !buttons.iter().any(|b: &Button| b.id == t.id) {
                buttons.push(Button { id: t.id, enabled: true, ..Default::default() });
            }
        }
    }
    let mut done = vec![];
    for t in told {
        // A click could not tell two with the same id apart, so the first one counts.
        let Some(b) = buttons.iter_mut().find(|b| b.id == t.id && !done.contains(&t.id)) else { continue };
        done.push(t.id);
        if t.icon.is_some() || t.place.is_some() {
            // An icon of its own comes first. No picture is better than the one from before: that may show the opposite.
            let own = t.icon.and_then(&image);
            b.place = t.place.filter(|_| own.is_none());
            b.show(own.or_else(|| pictures.as_ref()?.picture(b.place?)));
        }
        if let Some(s) = &t.tip {
            b.tip.clone_from(s);
        }
        if let Some(f) = t.flags {
            let has = |x: THUMBBUTTONFLAGS| f & x.0 != 0;
            (b.enabled, b.hidden, b.bare, b.closes, b.still) = (!has(THBF_DISABLED), has(THBF_HIDDEN), has(THBF_NOBACKGROUND), has(THBF_DISMISSONCLICK), has(THBF_NONINTERACTIVE));
        }
    }
    if buttons.is_empty() && pictures.is_none() {
        return all.remove(&window).is_some();
    }
    let row = Row { pictures, ..Row::new(window, pid, buttons) };
    if all.get(&window) == Some(&row) {
        return false;
    }
    all.insert(window, row);
    true
}

/// The icon belongs to its program, which takes it away again as soon as it has its answer. A large one is made smaller,
/// and one that is huge left out.
pub(crate) fn picture(icon: isize) -> Option<Pixels> {
    let icon = HICON(icon as _);
    let p = (!icon.is_invalid() && fits(icon)).then(|| image::from_hicon(icon)).flatten()?;
    let side = p.w.max(p.h);
    Some(if side > KEPT { p.shrink(p.w * KEPT / side, p.h * KEPT / side) } else { p })
}
fn fits(icon: HICON) -> bool {
    unsafe {
        let mut i = ICONINFO::default();
        if GetIconInfo(icon, &mut i).is_err() {
            return false;
        }
        let small = |b: HBITMAP| {
            let mut m = BITMAP::default();
            GetObjectW(b.into(), size_of::<BITMAP>() as i32, Some(&mut m as *mut _ as _)) != 0 && (1..=LARGEST).contains(&m.bmWidth) && (1..=LARGEST * 2).contains(&m.bmHeight)
        };
        // One without colours keeps both of its halves in the mask, one above the other.
        let ok = small(i.hbmMask) && (i.hbmColor.is_invalid() || small(i.hbmColor));
        let _ = DeleteObject(i.hbmColor.into());
        let _ = DeleteObject(i.hbmMask.into());
        ok
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::shared::tests::{enter, invited, Desktop, Other, WRONG};
    use crate::util::id;
    use std::cell::RefCell;
    use std::sync::mpsc::{channel, Sender};
    use std::time::{Duration, Instant};
    use windows::core::*;
    use windows::Win32::System::Com::*;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::*;

    const ICON: i32 = THB_ICON.0;
    const TEXT: i32 = THB_TOOLTIP.0;
    const FLAGS: i32 = THB_FLAGS.0;
    const PLACE: i32 = THB_BITMAP.0;

    /// A block as Windows makes it: mask, id, icon, tip and flags of each button.
    fn wire(all: &[(i32, u32, i32, &str, i32)]) -> Vec<u8> {
        let mut b = (all.len() as u32).to_le_bytes().to_vec();
        for (mask, id, icon, tip, flags) in all {
            let mut tip: Vec<u16> = tip.encode_utf16().collect();
            tip.resize(TIP, 0);
            // Whatever is no icon can be a place.
            for v in [*mask, *id as i32, *icon, *icon] {
                b.extend(v.to_le_bytes());
            }
            b.extend(tip.iter().flat_map(|c| c.to_le_bytes()));
            b.extend(flags.to_le_bytes());
        }
        b
    }
    /// The block of a single button without a picture.
    pub fn block(id: u32, tip: &str) -> Vec<u8> {
        wire(&[(TEXT, id, 0, tip, 0)])
    }
    /// The block of a list with one picture, and that of a button that shows it.
    pub fn illustrated(id: u32) -> [Vec<u8>; 2] {
        let b = album(1, (1, 1), false, &[sheet((1, 1), 1, 1, 32, |_| u32::MAX)]);
        [[&(b.len() as u32).to_le_bytes(), &b[..]].concat(), wire(&[(PLACE, id, 0, "", 0)])]
    }
    /// The picture is as wide as the number of its icon; those below zero are broken.
    fn drawn(i: isize) -> Option<Pixels> {
        (i > 0).then(|| Pixels { w: i as u32, h: 1, bgra: vec![255; i as usize * 4] })
    }
    fn go(all: &mut Rows, m: u32, pid: u32, b: &[(i32, u32, i32, &str, i32)]) -> bool {
        apply(all, m, 5, pid, &parse(&wire(b)).unwrap(), drawn)
    }
    fn wide(b: &Button) -> u32 {
        b.image.as_ref().map_or(0, |p| p.w)
    }

    #[test]
    fn each_field_counts_only_if_the_mask_names_it() {
        let b = wire(&[(ICON | TEXT | FLAGS, 40001, 7, "Mute", 2), (0, 40002, 7, "no", 1), (ICON, 3, -2, "no", 1)]);
        assert_eq!(b.len(), HEAD + 3 * EACH);
        let is = parse(&b).unwrap();
        assert_eq!(is[0], Told { id: 40001, place: None, icon: Some(7), tip: Some("Mute".into()), flags: Some(2) });
        assert_eq!(is[1], Told { id: 40002, place: None, icon: None, tip: None, flags: None });
        assert_eq!(is[2], Told { id: 3, place: None, icon: Some(-2), tip: None, flags: None });
    }
    #[test]
    fn a_block_that_is_too_short_or_promises_too_much_is_refused() {
        let one = (FLAGS, 1, 0, "", 0);
        assert_eq!(parse(&wire(&[one; MOST])).map(|v| v.len()), Some(MOST));
        assert_eq!(parse(&wire(&[one; MOST + 1])), None);
        assert_eq!(parse(&wire(&[])), None);
        assert_eq!(parse(&[0xFF; 4096]), None);
        let b = wire(&[one, one]);
        for n in 0..b.len() {
            assert_eq!(parse(&b[..n]), None, "{n}");
        }
        assert!(parse(&[b, vec![9; 50]].concat()).is_some_and(|v| v.len() == 2), "a block can be longer than what is in it");
    }
    #[test]
    fn a_tip_without_an_end_stops_with_its_field() {
        let long = "x".repeat(TIP);
        assert_eq!(parse(&wire(&[(TEXT, 1, 0, &long, -1)])).unwrap()[0].tip.as_deref(), Some(long.as_str()));
        assert_eq!(parse(&wire(&[(TEXT, 1, 0, " two\r\n\tlines ", 0)])).unwrap()[0].tip.as_deref(), Some("two lines"));
        // Half of a character.
        let mut b = wire(&[(TEXT, 1, 0, "a", 0)]);
        b[HEAD + 18..HEAD + 20].copy_from_slice(&0xD800u16.to_le_bytes());
        assert_eq!(parse(&b).unwrap()[0].tip.as_deref(), Some("a\u{FFFD}"));
    }
    #[test]
    fn flags_say_how_a_button_is() {
        let mut all = Rows::new();
        let of = |f: THUMBBUTTONFLAGS| f.0;
        let flags = [0, of(THBF_DISABLED), of(THBF_HIDDEN), of(THBF_NOBACKGROUND), of(THBF_DISMISSONCLICK), of(THBF_NONINTERACTIVE), !31];
        let sent: Vec<_> = flags.iter().enumerate().map(|(i, f)| (FLAGS, i as u32, 0, "", *f)).collect();
        assert!(go(&mut all, ADD, 1, &sent));
        let is: Vec<_> = all[&5].buttons.iter().map(|b| (b.enabled, b.hidden, b.bare, b.closes, b.still, b.works())).collect();
        let usual = (true, false, false, false, false, true);
        assert_eq!(is[0], usual);
        assert_eq!(is[1], (false, false, false, false, false, false));
        assert_eq!(is[2], (true, true, false, false, false, false));
        assert_eq!(is[3], (true, false, true, false, false, true));
        assert_eq!(is[4], (true, false, false, true, false, true));
        assert_eq!(is[5], (true, false, false, false, true, false));
        assert_eq!(is[6], usual, "nobody knows what the others mean");
        assert_eq!(all[&5].shown().map(|b| b.id).collect::<Vec<_>>(), [0, 1, 3, 4, 5, 6]);
    }
    #[test]
    fn a_change_leaves_alone_what_it_does_not_name() {
        let mut all = Rows::new();
        assert!(go(&mut all, ADD, 1, &[(ICON | TEXT | FLAGS, 1, 10, "Mute", 0), (ICON | TEXT | FLAGS, 2, 20, "Leave", 1)]));
        assert!(!go(&mut all, ADD, 1, &[(ICON | TEXT | FLAGS, 1, 10, "Mute", 0), (ICON | TEXT | FLAGS, 2, 20, "Leave", 1)]), "the same again");
        assert!(go(&mut all, UPDATE, 1, &[(TEXT, 1, 99, "Unmute", 1)]));
        let look = |all: &Rows| all[&5].buttons.iter().map(|b| (b.id, wide(b), b.tip.clone(), b.enabled)).collect::<Vec<_>>();
        assert_eq!(look(&all), [(1, 10, "Unmute".into(), true), (2, 20, "Leave".into(), false)]);
        assert!(go(&mut all, UPDATE, 1, &[(ICON, 1, 11, "no", 1), (FLAGS, 2, 99, "no", 0)]));
        assert_eq!(look(&all), [(1, 11, "Unmute".into(), true), (2, 20, "Leave".into(), true)]);
        assert!(!go(&mut all, UPDATE, 1, &[(0, 1, 12, "no", 1), (ICON | TEXT | FLAGS, 3, 30, "new", 0)]), "none can be added later");
        // Nobody knows what a broken icon was to show, but it is not what the old one did.
        assert!(go(&mut all, UPDATE, 1, &[(ICON, 1, -1, "", 0)]));
        assert_eq!(look(&all)[0], (1, 0, "Unmute".into(), true));
        assert!(!apply(&mut all, ADD - 1, 5, 1, &[], drawn));
    }
    #[test]
    fn what_is_missing_or_twice_makes_no_button() {
        let mut all = Rows::new();
        assert!(go(&mut all, ADD, 1, &[(TEXT, 1, 0, "first", 0), (TEXT, 1, 0, "second", 0), (0, 0, 0, "", 0), (0, 0, 0, "", 0)]));
        assert_eq!(all[&5].buttons.iter().map(|b| (b.id, b.tip.as_str())).collect::<Vec<_>>(), [(1, "first")]);
        assert!(go(&mut all, ADD, 1, &[(0, 1, 0, "", 0)]) && all.is_empty());
    }
    #[test]
    fn a_window_we_know_nothing_of_can_begin_with_a_change() {
        let mut all = Rows::new();
        assert!(!go(&mut all, UPDATE, 1, &[(FLAGS, 1, 0, "", 0), (TEXT, 2, 0, "x", 0)]), "nothing to show");
        assert!(go(&mut all, UPDATE, 1, &[(ICON | FLAGS, 1, 10, "", 0), (FLAGS, 2, 0, "", 8)]));
        assert_eq!(all[&5].buttons.len(), 1);
        // The number of the window went to another program.
        assert!(go(&mut all, UPDATE, 2, &[(ICON, 7, 10, "", 0)]));
        assert_eq!((all[&5].pid, all[&5].buttons.iter().map(|b| b.id).collect::<Vec<_>>()), (2, vec![7]));
    }

    /// A bitmap as in a file, with room for so many pictures. `value` is what each point of one has, by its place.
    fn sheet(cell: (usize, usize), across: usize, down: usize, bits: usize, value: impl Fn(usize) -> u32) -> Vec<u8> {
        let (w, h) = (cell.0 * across, cell.1 * down);
        let colours: Vec<u32> = if bits <= 8 { (0..1 << bits).map(|n| n * 0x01_01_01).collect() } else { vec![] };
        let mut b = b"BM".to_vec();
        for v in [0, 0, 54 + colours.len() as u32 * 4, 40, w as u32, h as u32, 1 | (bits as u32) << 16, 0, 0, 0, 0, 0, 0].into_iter().chain(colours) {
            b.extend(v.to_le_bytes());
        }
        for y in (0..h).rev() {
            let mut row = vec![0u8; (w * bits).div_ceil(32) * 4];
            for x in 0..w {
                let v = value(y / cell.1 * across + x / cell.0);
                match bits {
                    16.. => row[x * bits / 8..][..bits / 8].copy_from_slice(&v.to_le_bytes()[..bits / 8]),
                    _ => row[x * bits / 8] |= (v as u8) << (8 - bits - x * bits % 8),
                }
            }
            b.extend(row);
        }
        b
    }
    /// A list as Windows sends it, without its length.
    fn album(count: u16, cell: (usize, usize), masked: bool, sheets: &[Vec<u8>]) -> Vec<u8> {
        let mut b = b"IL".to_vec();
        for v in [0x620, count, count, 4, cell.0 as u16, cell.1 as u16, 0xFFFF, 0xFFFF, 0x20 | masked as u16, 0xFFFF, 0xFFFF, 0xFFFF, 0xFFFF] {
            b.extend(v.to_le_bytes());
        }
        [b, sheets.concat()].concat()
    }
    /// So many pictures below each other, each in the grey of its place, counted from `first`.
    fn greys(first: u32, count: u16) -> List {
        List::new(album(count, (4, 3), false, &[sheet((4, 3), 1, count as usize, 32, |n| 0xFF00_0000 + (first + n as u32) * 0x01_01_01)])).unwrap()
    }
    /// The first point of a picture, if all of them are the same.
    fn plain(p: Option<Pixels>) -> Option<[u8; 4]> {
        let p = p?;
        let all = p.bgra.as_chunks::<4>().0;
        assert_eq!(all.len(), (p.w * p.h) as usize);
        all.iter().all(|q| *q == all[0]).then_some(all[0])
    }
    #[test]
    fn a_list_is_read_whichever_way_its_pictures_lie() {
        let see = |across, down| {
            let l = List::new(album(6, (5, 3), false, &[sheet((5, 3), across, down, 32, |n| 0xFF00_0000 + n as u32 * 0x01_02_03)])).unwrap();
            assert_eq!(l.picture(0).map(|p| (p.w, p.h)), Some((5, 3)));
            (0..6).map(|n| plain(l.picture(n))).collect::<Vec<_>>()
        };
        let all: Vec<_> = (0..6).map(|n| Some([n * 3, n * 2, n, 255])).collect();
        assert_eq!((see(1, 6), see(4, 2), see(4, 4)), (all.clone(), all.clone(), all));
        let l = greys(1, 3);
        assert_eq!([-1, 3, 4, i32::MIN, i32::MAX].map(|n| l.picture(n)), [const { None }; 5]);
        // The lowest row comes first, and what is left of a sheet to the right belongs to no picture.
        let mut b = album(1, (1, 2), false, &[sheet((1, 1), 1, 2, 32, |n| 0xFF00_0001 + n as u32)]);
        assert_eq!(List::new(b.clone()).unwrap().picture(0).unwrap().bgra, [1, 0, 0, 255, 2, 0, 0, 255]);
        b[4] = 2;
        assert_eq!(List::new(b).unwrap().picture(1), None, "it says two and has one");
    }
    #[test]
    fn a_picture_without_alpha_is_as_its_mask_says() {
        let of = |bits, masked: bool, colour: u32| {
            let mask = sheet((9, 2), 1, 2, 1, |n| n as u32);
            let l = List::new(album(2, (9, 2), masked, &[sheet((9, 2), 1, 2, bits, |_| colour), mask])).unwrap();
            [plain(l.picture(0)), plain(l.picture(1))]
        };
        for (bits, colour, seen) in [(32, 0x0A_14_1E, [30, 20, 10, 255]), (24, 0x0A_14_1E, [30, 20, 10, 255]), (8, 200, [200, 200, 200, 255]), (4, 9, [9, 9, 9, 255]), (1, 1, [1, 1, 1, 255])] {
            assert_eq!(of(bits, true, colour), [Some(seen), Some([0; 4])], "{bits}");
            assert_eq!(of(bits, false, colour), [Some(seen); 2], "{bits}");
        }
        // One with alpha needs no mask, and has no more colour than alpha.
        assert_eq!(of(32, true, 0x80_FF_14_80), [Some([128, 20, 128, 128]); 2]);
    }
    #[test]
    fn a_list_that_is_cut_off_or_lies_is_refused() {
        for bits in [32, 24, 8, 4, 1] {
            let b = album(5, (3, 5), true, &[sheet((3, 5), 4, 2, bits, |n| n as u32), sheet((3, 5), 4, 2, 1, |_| 0)]);
            for n in 0..b.len() {
                assert_eq!(List::new(b[..n].to_vec()), None, "{bits} {n}");
            }
            assert!(List::new([b.clone(), vec![7; 99]].concat()).is_some(), "something may follow");
            // Whatever the numbers in it say, nothing is read that is not there.
            let heads = (0..28 + 54).chain(b.len() - 200..b.len());
            for (at, v) in heads.flat_map(|at| [0, 1, 0x7F, 0x80, 0xFF].map(|v| (at, v))) {
                let mut b = b.clone();
                b[at] = v;
                if let Some(l) = List::new(b) {
                    let all: Vec<_> = [0, 4, 5, 255, 0xFFFF].into_iter().filter_map(|n| l.picture(n)).collect();
                    assert!(all.iter().all(|p| p.w <= KEPT && p.h <= KEPT && p.bgra.len() == (p.w * p.h * 4) as usize), "{at} {v}");
                }
            }
        }
        let one = |cell| List::new(album(1, cell, false, &[sheet(cell, 1, 1, 32, |_| 1)])).is_some();
        assert_eq!([(256, 256), (257, 1), (1, 257)].map(one), [true, false, false]);
        assert!(List::new(album(1, (1, 1), false, &[sheet((1, 1), 1, 1, 16, |_| 0)])).is_none(), "nobody makes those any more");
        assert!(List::new(album(1, (4, 4), true, &[sheet((4, 4), 1, 1, 32, |_| 0), sheet((4, 2), 1, 1, 1, |_| 0)])).is_none(), "a mask for something else");
    }
    #[test]
    fn a_button_can_name_a_picture_of_a_list() {
        let grey = |all: &Rows| all[&5].buttons.iter().map(|b| b.image.as_ref().map_or(0, |p| if p.w == 4 { p.bgra[0] as u32 } else { p.w * 100 })).collect::<Vec<_>>();
        let two = [(PLACE | TEXT, 1, 0, "Go on", 0), (PLACE, 2, 2, "", 0)];
        // The list first, as Spotify does it.
        let mut all = Rows::new();
        assert!(!illustrate(&mut all, 5, 1, greys(10, 3)), "nothing to show yet");
        assert_eq!(all[&5].shown().count(), 0);
        assert!(go(&mut all, ADD, 1, &two));
        assert_eq!(grey(&all), [10, 12]);
        assert!(!go(&mut all, ADD, 1, &two), "the same again");
        // Another picture of the same list, and then another list.
        assert!(go(&mut all, UPDATE, 1, &[(PLACE, 1, 1, "", 0)]));
        assert_eq!((grey(&all), all[&5].buttons[0].tip.as_str()), (vec![11, 12], "Go on"));
        assert!(!illustrate(&mut all, 5, 1, greys(10, 3)), "it shows the same");
        assert!(illustrate(&mut all, 5, 1, greys(20, 2)));
        assert_eq!(grey(&all), [21, 0], "there is no third one now");
        // An icon of its own comes first, unless it is broken, and no list changes it.
        assert!(go(&mut all, UPDATE, 1, &[(PLACE | ICON, 1, 1, "", 0)]));
        assert!(!illustrate(&mut all, 5, 1, greys(30, 2)));
        assert_eq!(grey(&all), [100, 0]);
        assert!(go(&mut all, UPDATE, 1, &[(PLACE, 1, 0, "", 0)]));
        assert!(!go(&mut all, UPDATE, 1, &[(FLAGS, 1, 9, "", 0)]), "a place that the mask does not name");
        assert_eq!(grey(&all), [30, 0]);
        // Without buttons the list stays for those that may come. It does not for another program.
        assert!(go(&mut all, ADD, 1, &[(0, 0, 0, "", 0)]) && all[&5].buttons.is_empty());
        assert!(go(&mut all, UPDATE, 1, &two[..1]));
        assert_eq!(grey(&all), [30]);
        assert!(go(&mut all, ADD, 2, &two));
        assert_eq!(grey(&all), [0, 0]);
        // The buttons first.
        assert!(illustrate(&mut all, 5, 2, greys(40, 3)));
        assert_eq!(grey(&all), [40, 42]);
        assert!(!illustrate(&mut all, 5, 3, greys(50, 3)) && all[&5].buttons.is_empty(), "the window is somebody else's");
    }
    #[test]
    fn a_list_is_taken_from_its_block_as_long_as_it_says() {
        let other = Other::new();
        let b = album(3, (16, 16), false, &[sheet((16, 16), 1, 3, 32, |n| 0xFF00_0001 + n as u32)]);
        let lent = |says: usize, b: &[u8]| other.lend(&[&(says as u32).to_le_bytes(), b].concat());
        assert_eq!(open_list(lent(b.len(), &b).number()).as_ref(), Some(&b));
        assert_eq!(open_list(lent(9, &b).number()).as_deref(), Some(&b[..9]));
        for says in [1 << 20, LIST, LIST + 1, u32::MAX as usize] {
            assert_eq!(open_list(lent(says, &b).number()), None, "{says}");
        }
        assert_eq!(open_list(lent(LIST + 1, &vec![0; LIST + 1]).number()), None, "more than anybody needs");
        let (h, mut all) = (window(), Rows::new());
        for n in WRONG {
            assert_eq!(open_list(n), None, "{n:x}");
            assert!(!hear(&mut all, PICTURES, id(h), n) && all.is_empty());
        }
        let buttons = other.lend(&wire(&[(PLACE, 1, 2, "", 0)]));
        assert!(!hear(&mut all, PICTURES, id(h), lent(b.len(), &b).number()));
        assert!(!hear(&mut all, PICTURES, id(h), lent(9, &b).number()), "a broken one changes nothing");
        assert!(hear(&mut all, ADD, id(h), buttons.number()));
        assert_eq!(plain(all[&id(h)].buttons[0].image.as_deref().cloned()), Some([3, 0, 0, 255]));
        unsafe { DestroyWindow(h).unwrap() };
        assert!(!hear(&mut all, PICTURES, id(h), lent(b.len(), &b).number()));
        assert!(tidy(&mut all) && all.is_empty());
    }

    /// What `open` makes of a block with this in it.
    fn shared(b: &[u8]) -> Option<Vec<u8>> {
        open(Other::new().lend(b).number())
    }
    #[test]
    fn a_block_is_copied_as_far_as_it_is_needed() {
        let b = wire(&[(ICON | TEXT | FLAGS, 1, 7, "Mute", 0); MOST]);
        assert_eq!(shared(&b).as_ref(), Some(&b));
        assert_eq!(shared(&[b.clone(), vec![1; 9000]].concat()), Some(b.clone()));
        assert_eq!(shared(&[0; 40]), None, "no buttons");
        assert_eq!(shared(&[0xFF; 40]), None, "too many");
        // It says seven and has one. What else is in its page is zero, and that is no button.
        let mut all = Rows::new();
        let cut = shared(&b[..HEAD + EACH]).unwrap();
        assert!(apply(&mut all, ADD, 5, 1, &parse(&cut).unwrap(), drawn));
        assert_eq!(all[&5].buttons.len(), 1);
        for n in WRONG {
            assert_eq!(open(n), None, "{n:x}");
        }
    }
    /// A square icon in one colour.
    pub fn icon(side: i32) -> HICON {
        let n = side as usize * side as usize;
        // Rows of the mask are filled up to 16 bits.
        let mask = vec![0u8; (side as usize).div_ceil(16) * 2 * side as usize];
        unsafe { CreateIcon(None, side, side, 1, 32, mask.as_ptr(), [10u8, 20, 30, 255].repeat(n).as_ptr()).unwrap() }
    }
    #[test]
    fn icons_that_are_gone_or_huge_are_left_out() {
        let small = icon(16);
        let p = picture(small.0 as isize).unwrap();
        assert_eq!((p.w, p.h, &p.bgra[..4]), (16, 16, &[10, 20, 30, 255][..]));
        unsafe { DestroyIcon(small).unwrap() };
        assert_eq!(picture(small.0 as isize), None);
        for (side, kept) in [(256, Some(256)), (257, Some(256)), (512, Some(256)), (LARGEST, Some(256)), (LARGEST + 1, None)] {
            let i = icon(side);
            let p = picture(i.0 as isize);
            assert_eq!(p.as_ref().map(|p| (p.w, p.h)), kept.map(|k| (k, k)), "{side}");
            assert!(p.is_none_or(|p| p.bgra.len() == 256 * 256 * 4 && p.bgra.ends_with(&[10, 20, 30, 255])));
            unsafe { DestroyIcon(i).unwrap() };
        }
        for none in [0, 1, -1, 0x7FFF_FFFF] {
            assert_eq!(picture(none), None);
        }
    }

    /// A window that only takes messages.
    fn window() -> HWND {
        unsafe { CreateWindowExW(Default::default(), w!("Static"), None, Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None).unwrap() }
    }
    /// The next click that was sent to it.
    fn clicked(h: HWND) -> Option<(usize, isize)> {
        let mut m = MSG::default();
        unsafe { PeekMessageW(&mut m, Some(h), WM_COMMAND, WM_COMMAND, PM_REMOVE) }.as_bool().then_some((m.wParam.0, m.lParam.0))
    }
    #[test]
    fn a_click_goes_to_the_window_with_the_button_and_to_no_other() {
        let (m, w, l) = click(0x5_9C41);
        assert_eq!((m, w.0, l.0), (0x111, 0x1800_9C41, 0));
        let (h, other) = (window(), window());
        let button = |id, enabled| Button { id, enabled, ..Default::default() };
        let row = Row::new(id(h), std::process::id(), vec![button(1, true), button(2, false)]);
        assert!(row.press(1));
        assert_eq!((clicked(h), clicked(h), clicked(other)), (Some((0x1800_0001, 0)), None, None));
        assert!(!row.press(2) && !row.press(3), "one that is off, and one that is not there");
        let stranger = Row { pid: 4, ..row.clone() };
        assert!(!stranger.press(1), "the number of the window belongs to somebody else now");
        assert_eq!(clicked(h), None);
        let mut all = Rows::from([(id(h), row.clone()), (id(other), Row { window: id(other), ..row.clone() })]);
        assert!(!tidy(&mut all));
        unsafe { DestroyWindow(h).unwrap() };
        assert!(!row.press(1));
        assert!(tidy(&mut all) && all.len() == 1 && all.contains_key(&id(other)));
        assert!(!hear(&mut all, ADD, id(h), 0));
        unsafe { DestroyWindow(other).unwrap() };
    }

    /// How many things of GDI and of windows this process has.
    fn owned() -> [u32; 2] {
        [GR_GDIOBJECTS, GR_USEROBJECTS].map(|f| unsafe { GetGuiResources(GetCurrentProcess(), f) })
    }
    #[test]
    fn nothing_is_left_of_rows_that_are_gone() {
        const ROUNDS: u32 = 300;
        let other = Other::new();
        let (small, huge) = (icon(16), icon(LARGEST + 1));
        let n = |i: HICON| i.0 as i32;
        let all_of = |i: HICON| other.lend(&wire(&std::array::from_fn::<_, MOST, _>(|b| (ICON | TEXT, b as u32, n(i), "x", 0))));
        let (good, bad) = (all_of(small), all_of(huge));
        let mut all = Rows::new();
        let before = owned();
        for _ in 0..ROUNDS {
            let h = window();
            assert!(hear(&mut all, ADD, id(h), good.number()));
            let picture = Arc::downgrade(all[&id(h)].buttons[0].image.as_ref().unwrap());
            assert!(hear(&mut all, UPDATE, id(h), bad.number()), "their pictures are gone");
            assert!(picture.upgrade().is_none());
            assert!(hear(&mut all, UPDATE, id(h), good.number()));
            unsafe { DestroyWindow(h).unwrap() };
            assert!(tidy(&mut all) && all.is_empty());
        }
        // Other tests run at the same time and have a few of their own.
        for (before, after) in before.into_iter().zip(owned()) {
            assert!(before > 0 && after < before + ROUNDS / 2, "{before} {after}");
        }
        for i in [small, huge] {
            unsafe { DestroyIcon(i).unwrap() };
        }
    }

    const WAIT: Duration = Duration::from_secs(10);

    thread_local!(static HEARD: RefCell<Option<(Rows, Sender<Rows>)>> = const { RefCell::new(None) });
    unsafe extern "system" fn list(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if let ADD | UPDATE | PICTURES = m {
            // A panic may not leave a window procedure, so whoever waits for it looks at what was heard.
            HEARD.with_borrow_mut(|x| {
                if let Some((rows, tell)) = x {
                    hear(rows, m, w.0 as isize, l.0);
                    let _ = tell.send(rows.clone());
                }
            });
            return LRESULT(0);
        }
        unsafe { DefWindowProcW(h, m, w, l) }
    }
    /// The taskbar of that desktop, until it is told to quit.
    fn taskbar(desktop: isize, tell: Sender<Rows>, ready: Sender<u32>) {
        unsafe {
            enter(desktop);
            let me: HINSTANCE = GetModuleHandleW(None).unwrap().into();
            for class in [w!("Shell_TrayWnd"), w!("SmoothTestList")] {
                RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(list), hInstance: me, lpszClassName: class, ..Default::default() });
            }
            let bar = CreateWindowExW(Default::default(), w!("Shell_TrayWnd"), None, WS_POPUP, 0, 0, 0, 0, None, None, Some(me), None).unwrap();
            let tasks = CreateWindowExW(Default::default(), w!("SmoothTestList"), None, Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(me), None).unwrap();
            SetPropW(bar, w!("TaskbandHWND"), Some(HANDLE(tasks.0))).unwrap();
            HEARD.set(Some((Rows::new(), tell)));
            ready.send(GetCurrentThreadId()).unwrap();
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                DispatchMessageW(&m);
            }
            let _ = DestroyWindow(tasks);
            let _ = DestroyWindow(bar);
        }
    }
    #[test]
    #[ignore = "makes a desktop that nobody sees, and a second process on it"]
    fn windows_sends_what_we_read() {
        let desktop = Desktop::new();
        let there = desktop.handle();
        let ((tell, heard), (ready, thread)) = (channel(), channel());
        let host = std::thread::spawn(move || taskbar(there, tell, ready));
        let thread = thread.recv().unwrap();
        let mut program = desktop.run("thumbs::tests::a_program_with_buttons");
        let (added, changed) = (heard.recv_timeout(WAIT), heard.recv_timeout(WAIT));
        let pressed = changed.as_ref().is_ok_and(|all| all.values().all(|r| r.press(40001) && !r.press(40002)));
        let ended = program.wait().unwrap();
        unsafe {
            let _ = PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0));
            host.join().unwrap();
        }
        let look = |all: Rows| {
            assert_eq!(all.len(), 1);
            all.into_values().next().unwrap().buttons.iter().map(|b| (b.id, b.tip.clone(), b.closes, b.hidden, wide(b))).collect::<Vec<_>>()
        };
        assert_eq!(look(added.unwrap()), [(40001, "Mute".into(), true, false, 16), (40002, "".into(), false, true, 0)]);
        assert_eq!(look(changed.unwrap()), [(40001, "Unmute".into(), true, false, 16), (40002, "".into(), false, true, 0)]);
        assert!(pressed && ended.success(), "the click arrived");
    }
    #[test]
    #[ignore = "makes a desktop that nobody sees, and a second process on it"]
    fn windows_sends_the_list_we_read() {
        let desktop = Desktop::new();
        let there = desktop.handle();
        let ((tell, heard), (ready, thread)) = (channel(), channel());
        let host = std::thread::spawn(move || taskbar(there, tell, ready));
        let thread = thread.recv().unwrap();
        let ended = desktop.run("thumbs::tests::a_program_with_a_list_of_pictures").wait().unwrap();
        unsafe {
            let _ = PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0));
            host.join().unwrap();
        }
        assert!(ended.success());
        let look = |all: Rows| all.into_values().next().unwrap().buttons.iter().map(|b| (b.id, plain(b.image.as_deref().cloned()))).collect::<Vec<_>>();
        let all: Vec<_> = heard.try_iter().collect();
        let wide: Vec<_> = all.iter().map(|a| a.values().next().unwrap().pictures.as_ref().unwrap().colours.w).collect();
        let all: Vec<_> = all.into_iter().map(look).collect();
        // The list, the buttons, another place, another list, which is from the other library.
        let c = |n: u8| Some([n, 20, 30, 255]);
        assert_eq!(wide, [80, 80, 80, 20], "four pictures in a row, and then one");
        assert_eq!(all, [vec![], vec![(1, c(10)), (2, c(15))], vec![(1, c(13)), (2, c(15))], vec![(1, c(43)), (2, c(45))]]);
    }
    type Create = unsafe extern "system" fn(i32, i32, u32, i32, i32) -> isize;
    type Replace = unsafe extern "system" fn(isize, i32, HICON) -> i32;
    /// Two functions of the library of controls: of the old one, which a program gets that asks for no other, or of the one of today.
    fn controls(today: bool) -> (Create, Replace) {
        use windows::Win32::System::LibraryLoader::*;
        #[repr(C)]
        struct Wish {
            size: u32,
            flags: u32,
            source: PCWSTR,
            kind: [u16; 2],
            folder: PCWSTR,
            resource: PCWSTR,
            name: PCWSTR,
            module: isize,
        }
        link!("kernel32.dll" "system" fn CreateActCtxW(wish: *const Wish) -> isize);
        link!("kernel32.dll" "system" fn ActivateActCtx(context: isize, cookie: *mut usize) -> BOOL);
        type FarProc = unsafe extern "system" fn() -> isize;
        unsafe {
            if today {
                // The manifest in the shell asks for it. By its number, and with a folder.
                let (source, folder) = (w!(r"C:\Windows\System32\shell32.dll"), w!(r"C:\Windows\System32"));
                let wish = Wish { size: size_of::<Wish>() as u32, flags: 4 | 8, source, kind: [0; 2], folder, resource: PCWSTR(124 as _), name: PCWSTR::null(), module: 0 };
                assert!(ActivateActCtx(CreateActCtxW(&wish), &mut 0).as_bool());
            }
            let m = LoadLibraryW(w!("comctl32.dll")).unwrap();
            let find = |name| GetProcAddress(m, name).unwrap();
            (std::mem::transmute::<FarProc, Create>(find(s!("ImageList_Create"))), std::mem::transmute::<FarProc, Replace>(find(s!("ImageList_ReplaceIcon"))))
        }
    }
    #[test]
    #[ignore = "the second process of the test above"]
    fn a_program_with_a_list_of_pictures() {
        use windows::Win32::UI::Controls::{ImageList_Destroy, HIMAGELIST, ILC_COLOR32};
        let Some(desktop) = invited() else { return };
        enter(desktop);
        let solid = |c: u8| unsafe { CreateIcon(None, 20, 20, 1, 32, [0; 80].as_ptr(), [c, 20, 30, 255].repeat(400).as_ptr()).unwrap() };
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).unwrap();
            let h = CreateWindowExW(Default::default(), w!("Static"), w!("Test"), WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, None, None, None, None).unwrap();
            let bar: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER).unwrap();
            bar.HrInit().unwrap();
            let [old, new] = [(false, 10), (true, 40)].map(|(today, first)| {
                let (create, replace) = controls(today);
                let list = create(20, 20, ILC_COLOR32.0, 6, 0);
                for n in 0..6 {
                    let i = solid(first + n);
                    assert_eq!(replace(list, -1, i), n as i32);
                    DestroyIcon(i).unwrap();
                }
                HIMAGELIST(list)
            });
            let one = |id, place| THUMBBUTTON { dwMask: THB_BITMAP, iId: id, iBitmap: place, ..Default::default() };
            bar.ThumbBarSetImageList(h, old).unwrap();
            // It is not needed any more then, as Windows has sent all of it.
            assert!(ImageList_Destroy(Some(old)).as_bool());
            bar.ThumbBarAddButtons(h, &[one(1, 0), one(2, 5)]).unwrap();
            bar.ThumbBarUpdateButtons(h, &[one(1, 3)]).unwrap();
            bar.ThumbBarSetImageList(h, new).unwrap();
        }
    }
    #[test]
    #[ignore = "the second process of the test above"]
    fn a_program_with_buttons() {
        let Some(desktop) = invited() else { return };
        enter(desktop);
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).unwrap();
            let h = CreateWindowExW(Default::default(), w!("Static"), w!("Test"), WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, None, None, None, None).unwrap();
            let bar: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER).unwrap();
            bar.HrInit().unwrap();
            let picture = icon(16);
            let tip = |s: &str| {
                let mut b = [0u16; TIP];
                b.iter_mut().zip(s.encode_utf16()).for_each(|(b, c)| *b = c);
                b
            };
            let one = THUMBBUTTON { dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS, iId: 40001, hIcon: picture, szTip: tip("Mute"), dwFlags: THBF_DISMISSONCLICK, ..Default::default() };
            let spare = THUMBBUTTON { dwMask: THB_FLAGS, iId: 40002, dwFlags: THBF_HIDDEN, ..Default::default() };
            bar.ThumbBarAddButtons(h, &[one, spare]).unwrap();
            bar.ThumbBarUpdateButtons(h, &[THUMBBUTTON { dwMask: THB_TOOLTIP, iId: 40001, szTip: tip("Unmute"), ..Default::default() }]).unwrap();
            DestroyIcon(picture).unwrap();
            let start = Instant::now();
            let got = loop {
                match clicked(h) {
                    None if start.elapsed() < WAIT => std::thread::sleep(Duration::from_millis(5)),
                    got => break got,
                }
            };
            assert_eq!(got, Some((0x1800_9C41, 0)));
        }
    }
}
