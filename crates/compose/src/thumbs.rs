//! Live pictures of other windows, drawn by the window manager on top of everything else in ours.
use smooth_shapes::{rect, Rect};
use std::ffi::c_void;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::WindowsAndMessaging::IsIconic;
use windows_numerics::Matrix3x2;

type Shared = unsafe extern "system" fn(HWND, HWND, u32, *const DWM_THUMBNAIL_PROPERTIES, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;

/// Not in the documentation, but what the system's own window switcher is made of. Without it
/// the pictures still work, only their corners are square.
fn shared() -> Option<Shared> {
    unsafe {
        let f = GetProcAddress(GetModuleHandleW(w!("dwmapi.dll")).ok()?, PCSTR(147 as _))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, Shared>(f))
    }
}

struct Tree {
    dev: IDCompositionDesktopDevice,
    host: IDCompositionVisual2,
    _target: IDCompositionTarget,
}

impl Tree {
    fn new(win: HWND) -> Option<Tree> {
        unsafe {
            (|| -> Result<Tree> {
                let dev: IDCompositionDesktopDevice = DCompositionCreateDevice2(None)?;
                let _target = dev.CreateTargetForHwnd(win, true)?;
                let host = dev.CreateVisual()?;
                _target.SetRoot(&host)?;
                Ok(Tree { dev, host, _target })
            })()
            .ok()
        }
    }
    fn valid(&self) -> bool {
        unsafe {
            match self.dev.cast::<IDCompositionDevice>() {
                Ok(d) => d.CheckDeviceState().is_ok_and(|ok| ok.as_bool()),
                Err(_) => true,
            }
        }
    }
}

pub struct Thumbs {
    win: HWND,
    tree: Option<Tree>,
    shown: Vec<Pic>,
    /// The last list applied on the current tree, including windows DWM refused to register.
    wanted: Vec<(isize, Rect)>,
    /// Those of which Windows has no picture. They are not asked for again before the next `clear`.
    refused: Vec<isize>,
    /// Fading out, or out of sight already.
    leaving: Vec<Pic>,
}

struct Pic {
    source: isize,
    /// The place it was given, and the part of it that it fills.
    at: Rect,
    fills: Rect,
    id: isize,
    /// Only with rounded corners.
    page: Option<IDCompositionVisual2>,
    /// When it began to fade in, and how long that takes.
    since: Instant,
    fade: Duration,
}

#[derive(Debug, PartialEq)]
enum Recovery {
    /// Committed cleanly, or nothing needed DirectComposition.
    Done,
    /// Device failed on first try: drop it, build a fresh one, and try rounded thumbnails again.
    Rebuild,
    /// Still failing after a rebuild: drop it and fall back to plain DWM thumbnails.
    Plain,
}

fn after_commit(ok: bool, rebuilt: bool) -> Recovery {
    if ok {
        Recovery::Done
    } else if !rebuilt {
        Recovery::Rebuild
    } else {
        Recovery::Plain
    }
}

/// Of a window that was never open Windows makes up a picture: its icon on a grey ground, 250 by 100 pixels, whatever the size
/// of the window. That was at 125 %, so only the shape counts, up to the size it would have at 300 %.
fn made_up(minimized: bool, w: i32, h: i32) -> bool {
    minimized && w * 2 == h * 5 && w <= 600
}

/// Ask for a picture, unless there was none before.
fn ask<T>(refused: &mut Vec<isize>, source: isize, add: impl FnOnce() -> Option<T>) -> Option<T> {
    if refused.contains(&source) {
        return None;
    }
    let pic = add();
    if pic.is_none() {
        refused.push(source);
    }
    pic
}

/// How much of a picture can be seen that began to fade in `gone` ago.
fn seen(gone: Duration, fade: Duration) -> f32 {
    if gone >= fade {
        1.0
    } else {
        gone.as_secs_f32() / fade.as_secs_f32()
    }
}

fn settled(tree_valid: bool, wanted: &[(isize, Rect)], list: &[(isize, Rect)]) -> bool {
    tree_valid && wanted == list
}

impl Thumbs {
    pub fn new(win: isize) -> Thumbs {
        Thumbs { win: HWND(win as _), tree: None, shown: vec![], wanted: vec![], refused: vec![], leaving: vec![] }
    }
    /// Whether the composition device, if created, is still valid.
    pub fn healthy(&self) -> bool {
        self.tree.as_ref().is_none_or(Tree::valid)
    }
    fn tree(&mut self) -> Option<&Tree> {
        if !self.healthy() {
            self.tree = None;
        }
        if self.tree.is_none() {
            self.tree = Tree::new(self.win);
        }
        self.tree.as_ref()
    }
    /// Whether this exact list has already been applied on a healthy device.
    pub fn shows(&self, list: &[(isize, Rect)]) -> bool {
        settled(self.healthy(), &self.wanted, list)
    }
    /// Drop the composition device so the next preview builds a fresh one after a display or DWM reset.
    pub fn recover(&mut self) {
        self.clear();
        self.tree = None;
    }
    /// Show exactly these windows at these places, in pixels of our window. Each is fitted inside its place. Those that were
    /// not on show fade in.
    pub fn show(&mut self, list: &[(isize, Rect)], radius: f32, fade: Duration) {
        if !self.healthy() {
            self.recover();
        }
        if self.wanted == list {
            return;
        }
        self.apply(list, radius, true, fade);
        let mut rebuilt = false;
        loop {
            let ok = self.tree.as_ref().is_none_or(|t| unsafe { t.dev.Commit() }.is_ok());
            match after_commit(ok, rebuilt) {
                Recovery::Done => break,
                Recovery::Rebuild => {
                    rebuilt = true;
                    self.recover();
                    self.apply(list, radius, true, fade);
                }
                Recovery::Plain => {
                    self.recover();
                    self.apply(list, radius, false, fade);
                    break;
                }
            }
        }
        self.wanted.clear();
        self.wanted.extend_from_slice(list);
    }
    fn apply(&mut self, list: &[(isize, Rect)], radius: f32, rounded: bool, fade: Duration) {
        let mut old = std::mem::take(&mut self.shown);
        let mut refused = std::mem::take(&mut self.refused);
        for (source, at) in list {
            // Starting over makes it blink, so one that has only moved is moved. Rounding to whole
            // pixels may have changed its size by one.
            let same = |p: &Pic| p.source == *source && (p.at.w - at.w).abs() < 1.5 && (p.at.h - at.h).abs() < 1.5;
            let pic = match old.iter().position(same) {
                Some(i) => Some(old.remove(i).moved(*at)),
                None => ask(&mut refused, *source, || self.add(*source, *at, radius, rounded, fade)),
            };
            self.shown.extend(pic);
        }
        self.refused = refused;
        for p in old.into_iter().chain(std::mem::take(&mut self.leaving)) {
            self.drop_pic(p);
        }
    }
    /// Another app is looked at, whose windows are not there yet: let what is on show fade out. The next `show` or `clear`
    /// takes it away, so nobody has to wait for the end.
    pub fn leave(&mut self, time: Duration) {
        if time.is_zero() || !self.healthy() {
            return self.clear();
        }
        self.wanted.clear();
        for p in std::mem::take(&mut self.shown) {
            match (&self.tree, &p.page) {
                (Some(t), Some(v)) if fade(t, v, seen(p.since.elapsed(), p.fade), 0.0, time).is_ok() => self.leaving.push(p),
                _ => self.drop_pic(p),
            }
        }
        if self.tree.as_ref().is_some_and(|t| unsafe { t.dev.Commit() }.is_err()) {
            self.recover();
        }
    }
    /// The windows on the list for which there is no picture.
    pub fn refused(&self) -> &[isize] {
        &self.refused
    }
    /// Whether any of these windows is on show, or would be if there were a picture of it.
    pub fn any(&self, list: &[(isize, Rect)]) -> bool {
        self.shown.iter().map(|p| p.source).chain(self.refused.iter().copied()).any(|w| list.iter().any(|l| l.0 == w))
    }
    pub fn clear(&mut self) {
        self.wanted.clear();
        self.refused.clear();
        if self.shown.is_empty() && self.leaving.is_empty() {
            if !self.healthy() {
                self.tree = None;
            }
            return;
        }
        for p in std::mem::take(&mut self.shown).into_iter().chain(std::mem::take(&mut self.leaving)) {
            self.drop_pic(p);
        }
        if let Some(t) = &self.tree {
            if !t.valid() || unsafe { t.dev.Commit() }.is_err() {
                self.tree = None;
            }
        }
    }
    fn drop_pic(&self, p: Pic) {
        unsafe {
            let _ = DwmUnregisterThumbnail(p.id);
            if let (Some(v), Some(t)) = (p.page, &self.tree) {
                let _ = t.host.RemoveVisual(&v);
            }
        }
    }
    fn add(&mut self, src: isize, at: Rect, radius: f32, rounded: bool, time: Duration) -> Option<Pic> {
        let win = self.win;
        let source = HWND(src as _);
        unsafe {
            let plain = DwmRegisterThumbnail(win, source).ok()?;
            let size = DwmQueryThumbnailSourceSize(plain).unwrap_or_default();
            if size.cx <= 0 || size.cy <= 0 || made_up(IsIconic(source).as_bool(), size.cx, size.cy) {
                let _ = DwmUnregisterThumbnail(plain);
                return None;
            }
            let (w, h) = (size.cx as f32, size.cy as f32);
            let k = (at.w / w).min(at.h / h).min(1.0);
            let q = at.center((w * k).round().max(1.0), (h * k).round().max(1.0));
            let q = rect(q.x.round(), q.y.round(), q.w, q.h);
            let whole = RECT { left: 0, top: 0, right: size.cx, bottom: size.cy };
            if rounded {
                if let (Some(f), Some(t)) = (shared(), self.tree()) {
                    const ENABLE_3D: u32 = 0x400_0000;
                    // Windows makes it small. Shrunk by the compositor, text loses whole rows of pixels.
                    let p = DWM_THUMBNAIL_PROPERTIES {
                        dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | ENABLE_3D,
                        rcDestination: RECT { left: 0, top: 0, right: q.w as i32, bottom: q.h as i32 },
                        rcSource: whole,
                        opacity: 255,
                        fVisible: true.into(),
                        ..Default::default()
                    };
                    let (mut v, mut id) = (std::ptr::null_mut(), 0isize);
                    if f(win, source, 2, &p, t.dev.as_raw(), &mut v, &mut id).is_ok() && !v.is_null() {
                        let v = IUnknown::from_raw(v);
                        if let Ok(page) = place(t, &v, q, radius) {
                            let _ = DwmUnregisterThumbnail(plain);
                            let time = if fade(t, &page, 0.0, 1.0, time).is_ok() { time } else { Duration::ZERO };
                            return Some(Pic { source: src, at, fills: q, id, page: Some(page), since: Instant::now(), fade: time });
                        }
                        let _ = DwmUnregisterThumbnail(id);
                    }
                }
            }
            let p = Pic { source: src, at, fills: q, id: plain, page: None, since: Instant::now(), fade: Duration::ZERO };
            p.put();
            Some(p)
        }
    }
}

impl Pic {
    fn moved(mut self, at: Rect) -> Pic {
        let q = at.center(self.fills.w, self.fills.h);
        // Between two pixels it would be blurred.
        self.fills = rect(q.x.round(), q.y.round(), q.w, q.h);
        self.at = at;
        self.put();
        self
    }
    fn put(&self) {
        let q = self.fills;
        unsafe {
            let _ = match &self.page {
                Some(v) => v.SetTransform2(&Matrix3x2::translation(q.x, q.y)),
                None => {
                    let to = RECT { left: q.x as i32, top: q.y as i32, right: q.right() as i32, bottom: q.bottom() as i32 };
                    let p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION, rcDestination: to, fVisible: true.into(), ..Default::default() };
                    DwmUpdateThumbnailProperties(self.id, &p)
                }
            };
        }
    }
}

/// The compositor does this on its own, and is at rest again when it is there.
fn fade(t: &Tree, page: &IDCompositionVisual2, from: f32, to: f32, time: Duration) -> Result<()> {
    if time.is_zero() {
        return Ok(());
    }
    unsafe {
        let a = t.dev.CreateAnimation()?;
        a.AddCubic(0.0, from, (to - from) / time.as_secs_f32(), 0.0, 0.0)?;
        a.End(time.as_secs_f64(), to)?;
        page.cast::<IDCompositionVisual3>()?.SetOpacity(&a)
    }
}

fn place(t: &Tree, v: &IUnknown, at: Rect, radius: f32) -> Result<IDCompositionVisual2> {
    unsafe {
        let v: IDCompositionVisual2 = v.cast()?;
        let clip = t.dev.CreateRectangleClip()?;
        clip.SetLeft2(0.0)?;
        clip.SetTop2(0.0)?;
        clip.SetRight2(at.w)?;
        clip.SetBottom2(at.h)?;
        clip.SetTopLeftRadiusX2(radius)?;
        clip.SetTopLeftRadiusY2(radius)?;
        clip.SetTopRightRadiusX2(radius)?;
        clip.SetTopRightRadiusY2(radius)?;
        clip.SetBottomLeftRadiusX2(radius)?;
        clip.SetBottomLeftRadiusY2(radius)?;
        clip.SetBottomRightRadiusX2(radius)?;
        clip.SetBottomRightRadiusY2(radius)?;
        let page = t.dev.CreateVisual()?;
        page.SetTransform2(&Matrix3x2::translation(at.x, at.y))?;
        page.SetClip(&clip)?;
        // In this tree Windows cuts in steps of whole pixels unless it is told not to.
        page.SetBorderMode(DCOMPOSITION_BORDER_MODE_SOFT)?;
        page.AddVisual(&v, false, None)?;
        t.host.AddVisual(&page, false, None)?;
        Ok(page)
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commit_failure_rebuilds_once_then_falls_back_to_plain() {
        assert_eq!(after_commit(true, false), Recovery::Done);
        assert_eq!(after_commit(true, true), Recovery::Done);
        assert_eq!(after_commit(false, false), Recovery::Rebuild);
        assert_eq!(after_commit(false, true), Recovery::Plain);
    }

    #[test]
    fn a_window_without_a_picture_is_asked_once() {
        let (mut refused, mut asked) = (vec![], 0);
        for _ in 0..50 {
            // Its preview is dragged along, so the list changes with every step.
            assert_eq!(
                ask(&mut refused, 7, || {
                    asked += 1;
                    None::<()>
                }),
                None
            );
        }
        assert_eq!((asked, &refused[..]), (1, &[7][..]));
        assert_eq!(ask(&mut refused, 8, || Some(1)), Some(1));
        assert_eq!(refused, [7]);

        // No such window. The next time something is shown it may be another one.
        let mut t = Thumbs::new(0);
        t.show(&[(7, rect(0.0, 0.0, 100.0, 60.0))], 9.0, Duration::ZERO);
        assert_eq!(t.refused(), [7]);
        assert!(t.any(&[(7, rect(0.0, 0.0, 50.0, 30.0))]), "in another place it is still the same one");
        t.clear();
        assert_eq!(t.refused(), [0; 0]);
    }

    #[test]
    fn a_picture_that_windows_made_up_is_none() {
        assert!(made_up(true, 250, 100) && made_up(true, 200, 80) && made_up(true, 500, 200));
        assert!(!made_up(false, 250, 100), "a window that is open looks like that");
        assert!(!made_up(true, 1920, 1080) && !made_up(true, 784, 492) && !made_up(true, 2500, 1000));
    }

    #[test]
    fn a_picture_that_turns_around_does_not_jump() {
        let ms = Duration::from_millis;
        assert_eq!((seen(ms(0), ms(150)), seen(ms(75), ms(150)), seen(ms(150), ms(150))), (0.0, 0.5, 1.0));
        assert_eq!((seen(ms(9000), ms(150)), seen(ms(0), ms(0))), (1.0, 1.0));
    }

    #[test]
    fn settled_list_requires_a_healthy_device_and_matching_targets() {
        let a = [(1, rect(0.0, 0.0, 100.0, 60.0))];
        let b = [(2, rect(0.0, 0.0, 100.0, 60.0))];
        assert!(settled(true, &a, &a));
        assert!(!settled(false, &a, &a), "a lost device must rebuild even for the same list");
        assert!(!settled(true, &a, &b));
        assert!(!settled(true, &[], &a));
    }
}
