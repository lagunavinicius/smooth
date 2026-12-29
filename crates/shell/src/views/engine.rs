//! What the panel of the wallpaper shows of Wallpaper Engine. Where that is not installed, nothing of this is there.
use crate::engine::{Ask, Picture, Side, KEPT};
use crate::state::*;
use crate::surface::TILE;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::wallpaper_engine::{find, long};
use smooth_core::{rect, Rect};
use smooth_platform::wallpaper_engine::{Control, Wallpaper};

/// How tall the panel is with it, whichever pictures it shows, so that changing between them moves nothing.
pub const HEIGHT: f32 = 580.0;
const COLS: usize = 3;
const PICTURE: f32 = 84.0;
const ROW: f32 = PICTURE + 32.0;
/// Up to three strips of the list are painted at a time.
const _: () = assert!(KEPT as f32 > (3.0 * TILE / ROW + 2.0) * COLS as f32);

fn shown(st: &State) -> Vec<&Wallpaper> {
    find(st.engine.all.as_deref().unwrap_or_default(), st.draft(Field::Wallpapers))
}

/// Draws the choice between the two, and all the rest where that is not up to the pictures of Windows.
/// `false`: those are still to come.
pub fn draw(ui: &mut Ui, a: &mut Rect) -> bool {
    let (st, c) = (ui.st, ui.c);
    let e = &st.engine;
    if !e.installed() {
        return false;
    }
    let side = e.side();
    a.cut_top(4.0);
    let one = |name: &str, ours: bool| (name.to_string(), (side != Side::Windows) == ours, Act::Engine(Ask::Side(ours)));
    ui.segments(a.cut_top(34.0), &[one("Windows", false), one("Wallpaper Engine", true)]);
    a.cut_top(6.0);
    if side == Side::Windows {
        if e.covers() {
            ui.center(tr("Wallpaper Engine covers these pictures"), a.cut_top(20.0), 11.5, 400, c.faint);
        }
        return false;
    }
    a.cut_top(4.0);
    if side == Side::Elevated {
        ui.empty(*a, g::SHIELD, tr("Wallpaper Engine runs as administrator"), tr("Windows does not let others control it"));
        return true;
    }
    let foot = a.cut_bottom(34.0);
    a.cut_bottom(10.0);
    if side == Side::Closed {
        ui.empty(*a, g::PICTURE, tr("Wallpaper Engine is not running"), tr("Its wallpapers are here once it runs"));
        if e.starting {
            ui.center(tr("Starting…"), foot, 13.0, 600, c.dim);
        } else {
            ui.button(foot, None, tr("Start Wallpaper Engine"), Kind::Primary, Act::Engine(Ask::Start));
        }
        return true;
    }
    if e.all.is_none() {
        ui.center(tr("Refreshing…"), *a, 13.0, 400, c.faint);
    } else if !e.some() {
        ui.empty(*a, g::PICTURE, tr("No wallpapers yet"), tr("Choose some in Wallpaper Engine"));
    } else {
        let mut top = a.cut_top(36.0);
        a.cut_top(10.0);
        let mut keys = top.cut_right(3.0 * 36.0 + 2.0 * 6.0);
        top.cut_right(8.0);
        ui.field(top, Field::Wallpapers, tr("Find a wallpaper"), Some(g::SEARCH), 13.0);
        // It does not say whether it is paused, so both are there, and neither looks switched on.
        for (glyph, name, what) in [(g::PAUSE, tr("Pause"), Control::Pause), (g::PLAY, tr("Play"), Control::Play), (g::NEXT, tr("Next in the playlist"), Control::Next(None))] {
            let s = ui.button(keys.cut_left(36.0), Some(glyph), "", Kind::Normal, Act::Engine(Ask::Control(what)));
            (s.label, s.tip) = (name.into(), Some(name.into()));
            keys.cut_left(6.0);
        }
        match shown(st).len() {
            0 => ui.empty(*a, g::SEARCH, tr("Nothing found"), st.draft(Field::Wallpapers)),
            n => ui.out.body = Some((*a, n.div_ceil(COLS) as f32 * ROW)),
        }
    }
    ui.button(foot, None, tr("Open Wallpaper Engine"), Kind::Normal, Act::Engine(Ask::Open));
    true
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    for row in shown(st).chunks(COLS) {
        for (w, r) in row.iter().zip(a.cut_top(ROW).columns(COLS, 8.0)) {
            let r = rect(r.x, r.y, r.w, r.h - 6.0);
            let pic = rect(r.x, r.y, r.w, PICTURE);
            // Out of sight there is no need to load anything.
            if ui.p.sees(r) {
                match st.engine.picture(w) {
                    Picture::Here(b) => ui.p.image(&b, pic, 12.0, 1.0),
                    p => {
                        ui.p.fill(pic, 12.0, c.card);
                        if matches!(p, Picture::None) {
                            ui.p.icon(g::PICTURE, pic, 22.0, c.faint);
                        }
                    }
                }
                if w.active {
                    ui.p.stroke(pic, 12.0, 2.0, c.accent);
                    let mark = rect(pic.right() - 26.0, pic.y + 6.0, 20.0, 20.0);
                    ui.p.fill(mark, 10.0, c.accent);
                    ui.p.icon(g::CHECK, mark, 11.0, c.on_accent);
                }
                ui.text(&w.title, rect(r.x + 4.0, pic.bottom() + 4.0, r.w - 8.0, 18.0), 12.0, if w.active { 600 } else { 400 }, if w.active { c.text } else { c.dim });
            }
            let s = ui.spot(r, &w.title, 12.0, Act::Engine(Ask::Show(w.project.clone())));
            s.role = Role::Radio(w.active);
            s.tip = long(&w.title).then(|| w.title.clone());
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::engine::tests::{one, open};
    use crate::views;
    use smooth_core::config::Island;
    use smooth_platform::wallpaper_engine::State as Is;
    use windows::Win32::System::WinRT::*;

    const PANEL: What = What::Widget(Island::Wallpaper);
    const CTX: Ctx = Ctx { w: 1920.0, h: 1080.0, monitor: 1, apps: 1 };

    pub fn state() -> State {
        State::new(Default::default(), smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None })
    }
    /// A panel and as much of its list as can be seen.
    pub fn painted(gfx: &std::rc::Rc<smooth_compose::Gfx>, st: &State, what: &What) -> (Out, Out) {
        let (w, h) = views::size(st, &gfx.shared, CTX, what);
        let (mut chrome, mut list) = (Out::default(), Out::default());
        gfx.offscreen(w as u32, h as u32, 1.0, |p| {
            let mut ui = Ui::new(p, st, CTX);
            views::draw(&mut ui, what);
            chrome = ui.out;
            if let Some((r, total)) = chrome.body {
                p.clip(r);
                p.inner(rect(r.x, r.y, r.w, total), |p| {
                    let mut ui = Ui::new(p, st, CTX);
                    views::body(&mut ui, what);
                    list = ui.out;
                });
                p.unclip();
            }
        })
        .unwrap();
        (chrome, list)
    }
    /// Something to paint with, and what must live as long.
    pub fn painter() -> (windows::System::DispatcherQueueController, std::rc::Rc<smooth_compose::Gfx>) {
        // The compositor wants one on its thread.
        let queue = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        let queue = unsafe { CreateDispatcherQueueController(queue) }.unwrap();
        (queue, smooth_compose::Gfx::new().unwrap())
    }
    pub fn names(o: &Out) -> Vec<&str> {
        o.spots.iter().map(|s| s.label.as_str()).collect()
    }

    #[test]
    fn the_panel_says_what_is_there() {
        let (_queue, gfx) = painter();
        let mut st = state();
        // Without it nothing is different, known or not.
        for s in [None, Some(Is::Missing)] {
            st.engine.state = s;
            assert_eq!(views::size(&st, &gfx.shared, CTX, &PANEL), (440.0, 460.0));
            assert_eq!(names(&painted(&gfx, &st, &PANEL).0), ["Personalisation"]);
        }
        let mut all: Vec<_> = (0..200).map(|i| one(&format!("Harbour {i}"), i == 1)).collect();
        all[2].title = "Harbour at Dusk with Rain on the Water".into();
        let (e, asked) = open(Is::Running, Some(all));
        st.engine = e;
        let (chrome, list) = painted(&gfx, &st, &PANEL);
        assert_eq!(names(&chrome), ["Windows", "Wallpaper Engine", "Find a wallpaper", "Pause", "Play", "Next in the playlist", "Open Wallpaper Engine"]);
        assert!(chrome.spots[3..6].iter().all(|s| s.role == Role::Button), "nobody knows whether it is paused");
        assert_eq!(list.spots.len(), 200, "all of them can be reached with the keyboard");
        assert_eq!(list.spots.iter().filter(|s| s.role == Role::Radio(true)).map(|s| s.label.as_str()).collect::<Vec<_>>(), ["Harbour 1"]);
        assert_eq!(list.spots.iter().filter_map(|s| s.tip.as_deref()).collect::<Vec<_>>(), ["Harbour at Dusk with Rain on the Water"]);
        let n = asked().len();
        assert!((6..=12).contains(&n), "only what can be seen is decoded, not {n}");
        // Its search.
        st.drafts.insert(Field::Wallpapers, smooth_core::edit::TextBox::new("dusk"));
        assert_eq!(names(&painted(&gfx, &st, &PANEL).1), ["Harbour at Dusk with Rain on the Water"]);
        st.drafts.insert(Field::Wallpapers, smooth_core::edit::TextBox::new("nowhere"));
        assert!(painted(&gfx, &st, &PANEL).0.body.is_none());
        // Not running it can be started, and only that.
        st.engine = open(Is::Closed, None).0;
        assert_eq!(names(&painted(&gfx, &st, &PANEL).0), ["Windows", "Wallpaper Engine", "Personalisation"]);
        st.engine.choose(true);
        assert_eq!(names(&painted(&gfx, &st, &PANEL).0), ["Windows", "Wallpaper Engine", "Start Wallpaper Engine"]);
        st.engine.starting = true;
        assert_eq!(names(&painted(&gfx, &st, &PANEL).0), ["Windows", "Wallpaper Engine"]);
        st.engine.state = Some(Is::Elevated);
        assert_eq!(names(&painted(&gfx, &st, &PANEL).0), ["Windows", "Wallpaper Engine"]);
    }
}
