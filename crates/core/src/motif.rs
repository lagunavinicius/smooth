//! Styles for the night: a colour, corners, a typeface and a glass that belong together, put on in one go and taken off again.
//! What the user had before is remembered in the settings for as long as one is on.
use crate::color::{rgb, Color};
use crate::config::{Look, Motif, Theme};
use serde::{Deserialize, Serialize};

/// What a style brings with it.
#[derive(Debug, PartialEq)]
pub struct Wear {
    pub accent: &'static str,
    pub corners: f32,
    /// Empty is the one of Windows.
    pub font: &'static str,
    /// Dark glass, at the top and at the bottom.
    pub glass: (Color, Color),
    /// What the border of dark glass is drawn in, if not in white.
    pub rim: Option<Color>,
}
const SIGNAL: Wear = Wear { accent: "#F5C400", corners: 100.0, font: "", glass: (rgb(0x14161b), rgb(0x0a0b0e)), rim: None };
const RAIN: Wear = Wear { accent: "#E5383B", corners: 30.0, font: "Bahnschrift", glass: (rgb(0x150d0e), rgb(0x0b0607)), rim: None };
const DECO: Wear = Wear { accent: "#D9B36C", corners: 12.0, font: "Trebuchet MS", glass: (rgb(0x11151f), rgb(0x080a10)), rim: Some(rgb(0xd9b36c)) };

impl Motif {
    pub fn wear(self) -> Option<&'static Wear> {
        match self {
            Motif::Off => None,
            Motif::Signal => Some(&SIGNAL),
            Motif::Rain => Some(&RAIN),
            Motif::Deco => Some(&DECO),
        }
    }
}

/// How it looked before a style was chosen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Before {
    pub theme: Theme,
    pub accent: String,
    pub corners: f32,
    pub font: String,
}
impl Default for Before {
    fn default() -> Self {
        Before::of(&Look::default())
    }
}
impl Before {
    fn of(l: &Look) -> Before {
        Before { theme: l.theme, accent: l.accent.clone(), corners: l.corners, font: l.font.clone() }
    }
}

impl Look {
    /// Put a style on, another one in its place, or take it off. Whatever the user changes after that stays until the next choice,
    /// and the same style once more brings back what is its own.
    pub fn choose(&mut self, m: Motif) {
        self.motif = m;
        if let Some(w) = m.wear() {
            // From one style to the next there is nothing of the user's to remember.
            if self.before.is_none() {
                self.before = Some(Before::of(self));
            }
            self.put_on(w);
        }
        self.settle();
    }
    /// Make what a file says fit together. Somebody may have written nothing but the name of a style into it, or taken that out again,
    /// and a style this version does not have is none.
    pub(crate) fn settle(&mut self) {
        match (self.motif.wear(), self.before.take()) {
            (None, Some(b)) => (self.theme, self.accent, self.corners, self.font) = (b.theme, b.accent, b.corners, b.font),
            (Some(w), None) => {
                let (mut was, none) = (Before::of(self), Before::default());
                // What is the style's already says nothing about what was there before.
                if was.accent == w.accent {
                    (was.accent, was.theme) = (none.accent, none.theme);
                }
                if was.corners == w.corners {
                    was.corners = none.corners;
                }
                if was.font == w.font {
                    was.font = none.font;
                }
                self.put_on(w);
                self.before = Some(was);
            }
            (_, before) => self.before = before,
        }
    }
    fn put_on(&mut self, w: &Wear) {
        (self.theme, self.accent, self.corners, self.font) = (Theme::Dark, w.accent.into(), w.corners, w.font.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn mine() -> Look {
        Look { theme: Theme::Light, accent: "#336699".into(), corners: 60.0, font: "Georgia".into(), ..Look::default() }
    }
    fn worn(l: &Look, m: Motif) -> bool {
        let w = m.wear().unwrap();
        (l.motif, l.theme, l.accent.as_str(), l.corners, l.font.as_str()) == (m, Theme::Dark, w.accent, w.corners, w.font)
    }

    #[test]
    fn without_a_style_nothing_is_different() {
        let c = Config::default();
        assert_eq!((c.look.motif, &c.look.before), (Motif::Off, &None));
        assert!(!c.text().unwrap().contains("before"));
        let old = Config::parse("[look]\ntheme = \"light\"\naccent = \"#336699\"\ncorners = 60.0\nfont = \"Georgia\"");
        assert_eq!(old.look, mine());
    }
    #[test]
    fn what_was_there_before_comes_back() {
        let mut l = mine();
        l.choose(Motif::Signal);
        assert!(worn(&l, Motif::Signal));
        l.choose(Motif::Rain);
        assert!(worn(&l, Motif::Rain));
        // What is changed in between belongs to the style, and the same style again takes it back.
        (l.accent, l.corners) = ("#ffffff".into(), 90.0);
        l.choose(Motif::Rain);
        assert!(worn(&l, Motif::Rain));
        l.choose(Motif::Deco);
        assert!(worn(&l, Motif::Deco));
        l.choose(Motif::Off);
        assert_eq!(l, mine());
        l.choose(Motif::Off);
        assert_eq!(l, mine());
    }
    #[test]
    fn a_style_stays_over_a_restart() {
        for m in Motif::ALL {
            let mut c = Config { look: mine(), ..Config::default() };
            c.look.choose(*m);
            let mut again = Config::parse(&c.text().unwrap());
            assert_eq!(again.look, c.look, "{m:?}");
            again.look.choose(Motif::Off);
            assert_eq!(again.look, mine(), "{m:?}");
        }
    }
    #[test]
    fn a_file_that_says_half_of_it_still_fits_together() {
        // Only the name, written by hand.
        let own = "[look]\ntheme = \"light\"\naccent = \"#336699\"\ncorners = 60.0\nfont = \"Georgia\"\n";
        let mut l = Config::parse(&format!("{own}motif = \"rain\"")).look;
        assert!(worn(&l, Motif::Rain));
        l.choose(Motif::Off);
        assert_eq!(l, mine());
        // One that nobody knows, or something that is no name.
        for wrong in ["\"snow\"", "3", "true", "[]"] {
            assert_eq!(Config::parse(&format!("{own}motif = {wrong}")).look, mine(), "{wrong}");
            let was = "[look.before]\ntheme = \"light\"\naccent = \"#336699\"\ncorners = 60.0\nfont = \"Georgia\"";
            assert_eq!(Config::parse(&format!("[look]\naccent = \"#E5383B\"\nmotif = {wrong}\n{was}")).look, mine(), "{wrong}");
        }
        // What was before is broken: the good half of it counts, and nothing stays that is the style's.
        let worn = "[look]\ntheme = \"dark\"\naccent = \"#F5C400\"\ncorners = 100.0\nfont = \"\"\nmotif = \"signal\"\n";
        for (before, accent) in
            [("before = 7", ""), ("", ""), ("[look.before]\naccent = \"#336699\"\ncorners = \"round\"\ntheme = 4", "#336699"), ("[look.before]\naccent = \"blue\"\ncorners = 900.0", "")]
        {
            let mut l = Config::parse(&format!("{worn}{before}")).look;
            assert!(l.motif == Motif::Signal && l.accent == SIGNAL.accent, "{before}");
            l.choose(Motif::Off);
            assert_eq!(l, Look { accent: accent.into(), ..Look::default() }, "{before}");
        }
    }
    #[test]
    fn a_colour_of_the_style_is_not_taken_for_one_of_the_user() {
        let mut l = Config::parse("[look]\ntheme = \"dark\"\naccent = \"#F5C400\"\ncorners = 60.0\nfont = \"\"\nmotif = \"signal\"").look;
        l.choose(Motif::Off);
        assert_eq!(l, Look { corners: 60.0, ..Look::default() });
    }
    #[test]
    fn resetting_the_page_takes_the_style_off() {
        let mut c = Config { look: mine(), ..Config::default() };
        c.look.choose(Motif::Deco);
        let keys = ["theme", "accent", "corners", "font", "motif"].map(|k| format!("look.{k}"));
        assert_eq!(c.reset(&keys).look, Look::default());
    }
    #[test]
    fn every_style_has_a_colour_that_is_one() {
        for w in Motif::ALL.iter().filter_map(|m| m.wear()) {
            assert!(Color::parse(w.accent).is_some() && (0.0..=100.0).contains(&w.corners));
            let (top, low) = w.glass;
            assert!(top.luminance() < 0.01 && low.luminance() < top.luminance(), "the text on it is white");
            assert!(Color::parse(w.accent).unwrap().contrast(top) >= 4.5, "and some of it is in the accent");
        }
    }
}
