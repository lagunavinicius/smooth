//! Files and text dragged onto the bar from other programs.
use crate::win::{push, Ev};
use smooth_core::drops::{offered, Offer};
use smooth_core::Rect;
use smooth_platform::clipboard;
use smooth_platform::util::hwnd;
use std::cell::{Cell, RefCell};
use std::sync::atomic::Ordering::Relaxed;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::*;

#[implement(IDropTarget)]
struct Target {
    win: isize,
    /// Whether there is anything we can keep in what is being dragged.
    good: Cell<bool>,
    /// Draws the dragged picture under the pointer, as Explorer does.
    helper: Option<IDropTargetHelper>,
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

impl Target {
    fn effect(&self, at: &POINTL) -> DROPEFFECT {
        let closed = CLOSED.with_borrow(|c| c.iter().any(|(w, r)| *w == self.win && r.contains(at.x as f32, at.y as f32)));
        if self.good.get() && !closed {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        }
    }
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            let ok = !crate::take::OURS.load(Relaxed) && d.as_ref().is_some_and(|d| [CF_HDROP, CF_UNICODETEXT].iter().any(|f| d.QueryGetData(&format(*f)).is_ok()));
            self.good.set(ok);
            *out = self.effect(pt);
            if let (Some(h), Some(d)) = (&self.helper, d.as_ref()) {
                let _ = h.DragEnter(hwnd(self.win), d, &POINT { x: pt.x, y: pt.y }, self.effect(pt));
            }
        }
        if self.good.get() {
            OVER.set(d.cloned());
            push(Ev::Drag(self.win, Some((pt.x, pt.y))));
        }
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            *out = self.effect(pt);
            if let Some(h) = &self.helper {
                let _ = h.DragOver(&POINT { x: pt.x, y: pt.y }, self.effect(pt));
            }
        }
        if self.good.get() {
            push(Ev::Drag(self.win, Some((pt.x, pt.y))));
        }
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        OVER.set(None);
        if let Some(h) = &self.helper {
            unsafe {
                let _ = h.DragLeave();
            }
        }
        if self.good.get() {
            push(Ev::Drag(self.win, None));
        }
        Ok(())
    }
    fn Drop(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        OVER.set(None);
        unsafe { *out = self.effect(pt) };
        if let Some(d) = d.as_ref().filter(|_| self.good.get()) {
            if let Some(h) = &self.helper {
                unsafe {
                    let _ = h.Drop(d, &POINT { x: pt.x, y: pt.y }, self.effect(pt));
                }
            }
            let f = files(d);
            let t = if f.is_empty() { text(d) } else { None };
            push(Ev::Drop(self.win, (pt.x, pt.y), f, t));
        }
        Ok(())
    }
}

thread_local! {
    /// What is over one of our windows.
    static OVER: RefCell<Option<IDataObject>> = const { RefCell::new(None) };
    /// The part of each window that takes nothing, on the desktop.
    static CLOSED: RefCell<Vec<(isize, Rect)>> = const { RefCell::new(vec![]) };
}
/// Files are not for the music, so whoever drags them there sees that it does not take them.
pub fn not_here(win: isize, place: Option<Rect>) {
    CLOSED.with_borrow_mut(|c| {
        c.retain(|x| x.0 != win);
        c.extend(place.map(|p| (win, p)));
    });
}
/// What can be done with it, or `None` when it has left again. The other program has to answer, so nobody asks
/// before it matters. Only the names; nothing is opened while it is still on its way.
pub fn offers() -> Option<Vec<Offer>> {
    // It may leave while we wait for the answer.
    let d = OVER.with_borrow(Clone::clone)?;
    Some(offered(&files(&d)))
}

/// Let things be dropped on a window.
pub fn accept(win: isize) {
    unsafe {
        let helper = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok();
        let t: IDropTarget = Target { win, good: Cell::new(false), helper }.into();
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
        let (d, t): (IDataObject, IDropTarget) = (Source(asked.clone()).into(), Target { win: 0, good: Cell::new(false), helper: None }.into());
        let (at, keys, mut e) = (POINTL::default(), MODIFIERKEYS_FLAGS(0), DROPEFFECT_NONE);
        unsafe {
            t.DragEnter(&d, keys, at, &mut e).unwrap();
            t.DragOver(keys, at, &mut e).unwrap();
            assert_eq!((asked.get(), e), (0, DROPEFFECT_COPY));
            assert!(offers().is_some());
            assert_eq!(asked.get(), 1);
            t.DragLeave().unwrap();
        }
        // Over the island of the music it is not taken, and beside it is.
        not_here(0, Some(smooth_core::rect(100.0, 0.0, 200.0, 40.0)));
        for (x, y, takes) in [(200, 20, DROPEFFECT_NONE), (300, 20, DROPEFFECT_COPY), (200, 40, DROPEFFECT_COPY)] {
            unsafe { t.DragEnter(&d, keys, POINTL { x, y }, &mut e).unwrap() };
            assert_eq!(e, takes);
        }
        not_here(0, None);
        unsafe {
            t.DragOver(keys, POINTL { x: 200, y: 20 }, &mut e).unwrap();
            assert_eq!(e, DROPEFFECT_COPY);
            t.DragLeave().unwrap();
        }
        // It is gone, and nothing of it is kept.
        assert!(offers().is_none());
        assert_eq!(asked.get(), 1);
        drop((d, t));
        assert_eq!(Rc::strong_count(&asked), 1);
    }
}
