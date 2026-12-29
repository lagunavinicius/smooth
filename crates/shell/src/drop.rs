//! Things dragged onto the bar from other programs.
use crate::win::{push, Ev};
use smooth_core::drops::{offered, Offer};
use smooth_platform::util::hwnd;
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
fn load(d: &IDataObject) -> Load {
    let has = |f| unsafe { d.QueryGetData(&format(f)) }.is_ok();
    if crate::take::OURS.load(Relaxed) {
        Load::Other
    } else if has(CF_HDROP) {
        Load::Files
    } else if has(CF_UNICODETEXT) {
        Load::Text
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
    fn effect(&self) -> DROPEFFECT {
        if self.load.get() == Load::Other {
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
        self.load.set(d.as_ref().map_or(Load::Other, load));
        OVER.set(d.cloned());
        NAMES.set(None);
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
            let t = if f.is_empty() { text(d) } else { None };
            push(Ev::Drop(self.win, self.load.get(), (pt.x, pt.y), f, t));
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
pub fn accept(win: isize) {
    unsafe {
        let helper = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok();
        let t: IDropTarget = Target { win, load: Cell::new(Load::Other), helper, said: Default::default() }.into();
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
        fn QueryGetData(&self, _: *const FORMATETC) -> HRESULT {
            S_OK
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
}
