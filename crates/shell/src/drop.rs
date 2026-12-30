//! Things dragged onto the bar from other programs.
use crate::win::{push, Ev};
use smooth_core::drops::{offered, Offer};
use smooth_core::stash::is_picture;
use smooth_platform::util::{hwnd, text as name_of};
use smooth_platform::{apps, clipboard};
use std::cell::{Cell, RefCell};
use std::sync::atomic::Ordering::Relaxed;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::*;

/// What is being dragged, as far as it matters to us.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Load {
    Files,
    /// Pictures that are no files yet: browsers hand them over like that, and mail programs.
    Pictures,
    Text,
    /// Nothing that can be kept, but it may be on its way to a window.
    Other,
}

/// Which sign stands before the words.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Does {
    Copy,
    Link,
    Move,
    /// It cannot be let go there.
    Nothing,
}
/// What letting go would do, for the words next to the pointer.
#[derive(Clone, Debug, PartialEq)]
pub struct Hint {
    pub does: Does,
    pub text: String,
}
thread_local!(static HINT: RefCell<Option<Hint>> = const { RefCell::new(None) });
/// Shown from the next step of the pointer on.
pub fn hint(h: Option<Hint>) {
    HINT.set(h);
}

#[implement(IDropTarget)]
struct Target {
    win: isize,
    load: Cell<Load>,
    /// Draws the dragged picture under the pointer, as Explorer does.
    helper: Option<IDropTargetHelper>,
    /// What was said about what is over the window.
    said: RefCell<Option<Hint>>,
}

fn format(cf: CLIPBOARD_FORMAT) -> FORMATETC {
    FORMATETC { cfFormat: cf.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}
fn files(d: &IDataObject) -> Vec<String> {
    unsafe {
        let Ok(mut m) = d.GetData(&format(CF_HDROP)) else { return vec![] };
        let v = if m.tymed == TYMED_HGLOBAL.0 as u32 { clipboard::dropped(HDROP(m.u.hGlobal.0)) } else { vec![] };
        ReleaseStgMedium(&mut m);
        v
    }
}
fn text(d: &IDataObject) -> Option<String> {
    unsafe {
        let mut m = d.GetData(&format(CF_UNICODETEXT)).ok()?;
        let s = if m.tymed == TYMED_HGLOBAL.0 as u32 { clipboard::text_in(m.u.hGlobal) } else { None };
        ReleaseStgMedium(&mut m);
        s
    }
}
/// Everything waits while pictures are read, and nobody drags more than that on purpose.
const MOST: usize = 64 << 20;

fn named(name: PCWSTR) -> CLIPBOARD_FORMAT {
    CLIPBOARD_FORMAT(unsafe { RegisterClipboardFormatW(name) } as u16)
}
unsafe fn memory(g: HGLOBAL) -> Option<Vec<u8>> {
    unsafe {
        let n = GlobalSize(g);
        let p = GlobalLock(g) as *const u8;
        if p.is_null() {
            return None;
        }
        let v = (n <= MOST).then(|| std::slice::from_raw_parts(p, n).to_vec());
        let _ = GlobalUnlock(g);
        v
    }
}
unsafe fn stream(s: &IStream) -> Option<Vec<u8>> {
    unsafe {
        // Some leave it at its end.
        let _ = s.Seek(0, STREAM_SEEK_SET, None);
        let (mut all, mut part) = (vec![], vec![0u8; 1 << 16]);
        loop {
            let mut n = 0;
            s.Read(part.as_mut_ptr() as _, part.len() as u32, Some(&mut n)).ok().ok()?;
            if n == 0 {
                return Some(all);
            }
            all.extend_from_slice(&part[..n as usize]);
            if all.len() > MOST {
                return None;
            }
        }
    }
}
/// Which of the files that exist only in what is dragged are pictures, by their names, and how large each one says it is.
fn promised(d: &IDataObject) -> Vec<(i32, Option<usize>)> {
    let list = unsafe {
        let Ok(mut m) = d.GetData(&format(named(CFSTR_FILEDESCRIPTORW))) else { return vec![] };
        let list = if m.tymed == TYMED_HGLOBAL.0 as u32 { memory(m.u.hGlobal) } else { None };
        ReleaseStgMedium(&mut m);
        list.unwrap_or_default()
    };
    let Some((count, list)) = list.split_first_chunk::<4>() else { return vec![] };
    let all = list.as_chunks::<{ size_of::<FILEDESCRIPTORW>() }>().0.iter().take(u32::from_le_bytes(*count) as usize);
    all.enumerate()
        .filter_map(|(i, e)| {
            let e = unsafe { std::ptr::read_unaligned(e.as_ptr() as *const FILEDESCRIPTORW) };
            let name = e.cFileName;
            let size = (e.dwFlags & FD_FILESIZE.0 as u32 != 0 && e.nFileSizeHigh == 0).then_some(e.nFileSizeLow as usize);
            is_picture(&name_of(&name)).then_some((i as i32, size))
        })
        .collect()
}
fn pictures(d: &IDataObject) -> Vec<Vec<u8>> {
    let mut left = MOST;
    let one = |(i, size): (i32, Option<usize>)| unsafe {
        let want = FORMATETC { lindex: i, tymed: (TYMED_HGLOBAL.0 | TYMED_ISTREAM.0) as u32, ..format(named(CFSTR_FILECONTENTS)) };
        let mut m = d.GetData(&want).ok()?;
        let b = match m.tymed as i32 {
            t if t == TYMED_HGLOBAL.0 => memory(m.u.hGlobal),
            t if t == TYMED_ISTREAM.0 => m.u.pstm.as_ref().and_then(|s| stream(s)),
            _ => None,
        };
        ReleaseStgMedium(&mut m);
        let mut b = b?;
        // Memory comes in larger pieces than was asked for.
        b.truncate(size.unwrap_or(usize::MAX));
        left = left.checked_sub(b.len())?;
        Some(b).filter(|b| !b.is_empty())
    };
    promised(d).into_iter().filter_map(one).collect()
}
fn load(d: &IDataObject) -> Load {
    let has = |f| unsafe { d.QueryGetData(&format(f)) }.is_ok();
    if crate::take::OURS.load(Relaxed) {
        return Load::Other;
    }
    // Whoever offers files is not asked for them yet. Only beside pictures that are none it matters whether there are any.
    let (kept, new) = (has(CF_HDROP), has(named(CFSTR_FILEDESCRIPTORW)));
    let any = || {
        let f = files(d);
        NAMES.set(Some(f.clone()));
        !f.is_empty()
    };
    if kept && (!new || any()) {
        Load::Files
    } else if new && !promised(d).is_empty() {
        Load::Pictures
    } else if has(CF_UNICODETEXT) {
        Load::Text
    } else if has(CF_HDROP) {
        // Too many to be read.
        Load::Files
    } else {
        Load::Other
    }
}
/// Write the words next to the pointer. Programs that show none take no notice.
fn describe(d: &IDataObject, h: Option<&Hint>) {
    let mut say = DROPDESCRIPTION { r#type: DROPIMAGE_INVALID, ..Default::default() };
    if let Some(h) = h {
        say.r#type = match h.does {
            Does::Copy => DROPIMAGE_COPY,
            Does::Link => DROPIMAGE_LINK,
            Does::Move => DROPIMAGE_MOVE,
            Does::Nothing => DROPIMAGE_NONE,
        };
        let mut words = [0u16; 260];
        // A sign of its own there means whatever is filled in.
        let text = h.text.replace('%', "%%");
        words.iter_mut().take(259).zip(text.encode_utf16()).for_each(|(to, c)| *to = c);
        say.szMessage = words;
    }
    unsafe {
        let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, size_of::<DROPDESCRIPTION>()) else { return };
        let p = GlobalLock(g) as *mut DROPDESCRIPTION;
        if !p.is_null() {
            p.write_unaligned(say);
            let _ = GlobalUnlock(g);
        }
        let kind = format(CLIPBOARD_FORMAT(RegisterClipboardFormatW(CFSTR_DROPDESCRIPTION) as u16));
        let medium = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: g }, ..Default::default() };
        // It belongs to the object from here on, unless that refuses.
        if p.is_null() || d.SetData(&kind, &medium, true).is_err() {
            let _ = GlobalFree(Some(g));
        }
    }
}

impl Target {
    /// Only ever a copy, so nobody takes the files away where they come from.
    fn effect(&self) -> DROPEFFECT {
        let refused = self.said.borrow().as_ref().is_some_and(|h| h.does == Does::Nothing);
        if self.load.get() == Load::Other || refused {
            DROPEFFECT_NONE
        } else {
            DROPEFFECT_COPY
        }
    }
    fn say(&self, h: Option<Hint>) {
        if *self.said.borrow() == h {
            return;
        }
        // Nothing stays borrowed while the other program answers.
        let Some(d) = OVER.with_borrow(Clone::clone) else { return };
        describe(&d, h.as_ref());
        self.said.replace(h);
    }
    fn over(&self, pt: &POINTL) {
        push(Ev::Drag(self.win, self.load.get(), Some((pt.x, pt.y))));
    }
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        NAMES.set(None);
        self.load.set(d.as_ref().map_or(Load::Other, load));
        OVER.set(d.cloned());
        self.said.take();
        hint(None);
        unsafe {
            *out = self.effect();
            if let (Some(h), Some(d)) = (&self.helper, d.as_ref()) {
                let _ = h.DragEnter(hwnd(self.win), d, &POINT { x: pt.x, y: pt.y }, self.effect());
            }
        }
        self.over(pt);
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        self.say(HINT.with_borrow(|h| h.clone()));
        unsafe {
            *out = self.effect();
            if let Some(h) = &self.helper {
                let _ = h.DragOver(&POINT { x: pt.x, y: pt.y }, self.effect());
            }
        }
        self.over(pt);
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        // The next window has words of its own, or none.
        self.say(None);
        OVER.set(None);
        if let Some(h) = &self.helper {
            unsafe {
                let _ = h.DragLeave();
            }
        }
        push(Ev::Drag(self.win, self.load.get(), None));
        Ok(())
    }
    fn Drop(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        unsafe { *out = self.effect() };
        self.say(None);
        OVER.set(None);
        if let Some(d) = d.as_ref() {
            if let Some(h) = &self.helper {
                unsafe {
                    let _ = h.Drop(d, &POINT { x: pt.x, y: pt.y }, self.effect());
                }
            }
            let f = files(d);
            let p = if self.load.get() == Load::Pictures { pictures(d) } else { vec![] };
            // The address of a picture is all there is if it cannot be read.
            let t = if f.is_empty() { text(d) } else { None };
            push(Ev::Drop(self.win, self.load.get(), (pt.x, pt.y), f, p, t));
        }
        Ok(())
    }
}

thread_local! {
    /// What is over one of our windows.
    static OVER: RefCell<Option<IDataObject>> = const { RefCell::new(None) };
    /// Its files, once somebody wanted to know.
    static NAMES: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
}
/// The files that are over one of our windows, or `None` when they have left again. The other program has to answer, so
/// nobody asks before it matters, and only once. Only the names; nothing is opened while it is still on its way.
pub fn names() -> Option<Vec<String>> {
    // It may leave while we wait for the answer.
    let d = OVER.with_borrow(Clone::clone)?;
    let known = NAMES.with_borrow(Clone::clone);
    Some(known.unwrap_or_else(|| {
        let f = files(&d);
        NAMES.set(Some(f.clone()));
        f
    }))
}
/// What can be done with them.
pub fn offers() -> Option<Vec<Offer>> {
    Some(offered(&names()?))
}
/// Do all of them start something?
pub fn programs(files: &[String]) -> bool {
    !files.is_empty() && files.iter().all(|f| apps::starts_something(f))
}

/// Let things be dropped on a window.
/// `lead`: the window that hears of it, which can be another one of the same screen.
pub fn accept(win: isize, lead: isize) {
    unsafe {
        let helper = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok();
        let t: IDropTarget = Target { win: lead, load: Cell::new(Load::Other), helper, said: Default::default() }.into();
        let _ = RegisterDragDrop(hwnd(win), &t);
    }
}
pub fn refuse(win: isize) {
    unsafe {
        let _ = RevokeDragDrop(hwnd(win));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    /// Files in another program that counts how often it is asked for them.
    #[implement(IDataObject)]
    struct Source(Rc<Cell<u32>>);
    impl IDataObject_Impl for Source_Impl {
        fn GetData(&self, _: *const FORMATETC) -> Result<STGMEDIUM> {
            self.0.set(self.0.get() + 1);
            Err(DV_E_FORMATETC.into())
        }
        fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> Result<()> {
            Err(E_NOTIMPL.into())
        }
        fn QueryGetData(&self, f: *const FORMATETC) -> HRESULT {
            // As Explorer has them.
            if unsafe { (*f).cfFormat } == CF_HDROP.0 {
                S_OK
            } else {
                DV_E_FORMATETC
            }
        }
        fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, _: *mut FORMATETC) -> HRESULT {
            E_NOTIMPL
        }
        fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> Result<()> {
            Err(E_NOTIMPL.into())
        }
        fn EnumFormatEtc(&self, _: u32) -> Result<IEnumFORMATETC> {
            Err(E_NOTIMPL.into())
        }
        fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> Result<u32> {
            Err(E_NOTIMPL.into())
        }
        fn DUnadvise(&self, _: u32) -> Result<()> {
            Err(E_NOTIMPL.into())
        }
        fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
            Err(E_NOTIMPL.into())
        }
    }
    #[test]
    fn another_program_is_only_asked_when_it_matters() {
        let asked = Rc::new(Cell::new(0));
        let (d, t): (IDataObject, IDropTarget) = (Source(asked.clone()).into(), Target { win: 0, load: Cell::new(Load::Other), helper: None, said: Default::default() }.into());
        let (at, keys, mut e) = (POINTL::default(), MODIFIERKEYS_FLAGS(0), DROPEFFECT_NONE);
        unsafe {
            t.DragEnter(&d, keys, at, &mut e).unwrap();
            t.DragOver(keys, at, &mut e).unwrap();
            assert_eq!((asked.get(), e), (0, DROPEFFECT_COPY));
            assert!(offers().is_some());
            assert!(!programs(&names().unwrap()));
            assert_eq!(asked.get(), 1, "it does not have to answer twice");
            t.DragLeave().unwrap();
        }
        // It is gone, and nothing of it is kept.
        assert!(offers().is_none());
        assert_eq!(asked.get(), 1);
        drop((d, t));
        assert_eq!(Rc::strong_count(&asked), 1);
    }
    #[test]
    fn the_words_by_the_pointer_change_while_something_is_held() {
        let d: IDataObject = unsafe { SHCreateDataObject(None, None, None) }.unwrap();
        let t = Target { win: 0, load: Cell::new(Load::Files), helper: None, said: Default::default() };
        OVER.set(Some(d));
        let hint = |does, text: &str| Some(Hint { does, text: text.into() });
        for h in [hint(Does::Copy, "Open with Notepad"), hint(Does::Link, "Pin 100%"), hint(Does::Link, "Pin 100%"), None] {
            t.say(h.clone());
            assert_eq!(*t.said.borrow(), h);
        }
    }
    #[test]
    fn files_are_only_ever_copied_and_not_at_all_where_nothing_takes_them() {
        let d: IDataObject = unsafe { SHCreateDataObject(None, None, None) }.unwrap();
        let t: IDropTarget = Target { win: 0, load: Cell::new(Load::Files), helper: None, said: Default::default() }.into();
        let (at, keys) = (POINTL::default(), MODIFIERKEYS_FLAGS(0));
        let over = |does: Option<Does>| unsafe {
            // Whoever offers them would also let them be moved.
            let mut e = DROPEFFECT_COPY | DROPEFFECT_LINK | DROPEFFECT_MOVE;
            OVER.set(Some(d.clone()));
            hint(does.map(|does| Hint { does, text: "x".into() }));
            t.DragOver(keys, at, &mut e).unwrap();
            e
        };
        assert_eq!((over(Some(Does::Copy)), over(Some(Does::Nothing))), (DROPEFFECT_COPY, DROPEFFECT_NONE));
        assert_eq!((over(None), over(Some(Does::Move))), (DROPEFFECT_COPY, DROPEFFECT_COPY), "also for the recycle bin, which we fill ourselves");
        hint(None);
        OVER.set(None);
    }
    unsafe fn put(d: &IDataObject, f: FORMATETC, bytes: &[u8]) {
        unsafe {
            let g = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).unwrap();
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), GlobalLock(g) as *mut u8, bytes.len());
            let _ = GlobalUnlock(g);
            d.SetData(&f, &STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: g }, ..Default::default() }, true).unwrap();
        }
    }
    /// What a browser hands over: names, contents, and an address as text.
    fn dragged(names: &[&str], as_stream: bool) -> IDataObject {
        unsafe {
            let _ = OleInitialize(None);
            let d: IDataObject = SHCreateDataObject(None, None, None).unwrap();
            let mut list = (names.len() as u32).to_le_bytes().to_vec();
            for (i, name) in names.iter().enumerate() {
                let mut wide = [0u16; 260];
                wide.iter_mut().zip(name.encode_utf16()).for_each(|(to, c)| *to = c);
                let e = FILEDESCRIPTORW { dwFlags: FD_FILESIZE.0 as u32, nFileSizeLow: 5, cFileName: wide, ..Default::default() };
                list.extend_from_slice(std::slice::from_raw_parts(&e as *const _ as *const u8, size_of::<FILEDESCRIPTORW>()));
                let want = FORMATETC { lindex: i as i32, ..format(named(CFSTR_FILECONTENTS)) };
                if as_stream {
                    let s = SHCreateMemStream(Some(b"meows")).unwrap();
                    let m = STGMEDIUM { tymed: TYMED_ISTREAM.0 as u32, u: STGMEDIUM_0 { pstm: std::mem::ManuallyDrop::new(Some(s)) }, ..Default::default() };
                    d.SetData(&FORMATETC { tymed: TYMED_ISTREAM.0 as u32, ..want }, &m, true).unwrap();
                } else {
                    put(&d, want, b"meows");
                }
            }
            put(&d, format(named(CFSTR_FILEDESCRIPTORW)), &list);
            put(&d, format(CF_UNICODETEXT), &"https://example.com/cat\0".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>());
            d
        }
    }
    #[test]
    fn a_picture_from_a_page_is_more_than_its_address() {
        for as_stream in [false, true] {
            let d = dragged(&["cat.png"], as_stream);
            assert_eq!(load(&d), Load::Pictures);
            assert_eq!(pictures(&d), [b"meows"]);
        }
    }
    #[test]
    fn a_link_stays_a_link() {
        let d = dragged(&["Example.url"], false);
        assert_eq!((load(&d), text(&d).as_deref()), (Load::Text, Some("https://example.com/cat")));
        assert!(pictures(&d).is_empty());
    }
    #[test]
    fn only_the_pictures_of_a_mail_are_taken() {
        let d = dragged(&["plan.pdf", "beach.JPG", "notes.txt", "cat.webp"], false);
        assert_eq!(promised(&d), [(1, Some(5)), (3, Some(5))]);
        assert_eq!(pictures(&d).len(), 2);
    }
}
