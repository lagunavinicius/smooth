//! What Wallpaper Engine writes down: `config.json` says what is shown and what was, and each wallpaper is
//! a folder with a `project.json`. Those come from strangers in the Workshop, and nothing they name may lead
//! out of their folder.
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The number of Wallpaper Engine in Steam, which its Workshop is filed under.
pub const APP_ID: &str = "431960";
/// Its programs, the one for this computer first.
pub const EXES: [&str; 2] = ["wallpaper64.exe", "wallpaper32.exe"];
/// More than these is not read. Both are many times what has been seen.
pub const MAX_CONFIG: u64 = 8 << 20;
pub const MAX_PROJECT: u64 = 1 << 20;

const PICTURES: [&str; 6] = ["jpg", "jpeg", "png", "gif", "bmp", "webp"];
const PREVIEWS: [&str; 4] = ["preview.jpg", "preview.png", "preview.gif", "preview.webp"];
const TITLE: usize = 200;

/// Whether this is a program we are willing to start.
pub fn is_engine(exe: &Path) -> bool {
    exe.file_name().and_then(|n| n.to_str()).is_some_and(|n| EXES.iter().any(|e| n.eq_ignore_ascii_case(e)))
}

/// The part of `config.json` that matters here.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Config {
    /// Each screen, by the name Wallpaper Engine gives it, and the file it shows.
    pub selected: Vec<(String, PathBuf)>,
    /// What was shown, the latest first.
    pub recent: Vec<PathBuf>,
}

/// `None` for what is not whole, such as a file that is just being written. The settings are filed under the
/// name of the user of Windows; `install` is where paths without a drive start.
pub fn config(json: &str, user: &str, install: &Path) -> Option<Config> {
    let root: Value = serde_json::from_str(json.trim_start_matches('\u{feff}')).ok()?;
    let mut profiles = root.as_object()?.iter().filter(|(_, v)| v["general"].is_object()).peekable();
    let first = profiles.peek().map(|p| p.1);
    let Some(general) = profiles.find(|(k, _)| k.to_lowercase() == user.to_lowercase()).map(|p| p.1).or(first).map(|p| &p["general"]) else {
        return Some(Config::default());
    };
    let screens = |v: &Value| -> Vec<(String, PathBuf)> {
        let files = v["selectedwallpapers"].as_object().into_iter().flatten();
        files.filter_map(|(screen, v)| Some((screen.clone(), install.join(v["file"].as_str().filter(|f| !f.is_empty())?.replace('/', "\\"))))).collect()
    };
    let mut recent: Vec<PathBuf> = vec![];
    // The list grows at its end.
    for past in general["wallpaperconfigrecent"].as_array().into_iter().flatten().rev() {
        for (_, file) in screens(&past["config"]) {
            if !recent.iter().any(|r| key(r) == key(&file)) {
                recent.push(file);
            }
        }
    }
    Some(Config { selected: screens(&general["wallpaperconfig"]), recent })
}

/// The number `-monitor` takes for a screen. Some settings name screens in other ways, which have none.
pub fn screen_number(name: &str) -> Option<u32> {
    name.strip_prefix("Monitor")?.parse().ok()
}

/// A path as Windows compares it.
pub fn key(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

/// A path the way Wallpaper Engine writes it, from one the file system gave with its true capitals. It files the
/// settings of a wallpaper under this text, so another spelling would start them afresh.
pub fn argument(canonical: &str) -> String {
    let plain = match canonical.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => canonical.strip_prefix(r"\\?\").unwrap_or(canonical).to_string(),
    };
    plain.replace('\\', "/")
}

/// `name` in `dir`, if it cannot mean anything outside: no drive, no share, no start at a root and no way up.
pub fn inside(dir: &Path, name: &str) -> Option<PathBuf> {
    if name.contains(':') || name.starts_with(['/', '\\']) {
        return None;
    }
    let mut out = dir.to_path_buf();
    for part in name.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".") {
        // Windows drops dots and spaces at the end, so `.. ` goes up as well.
        if part.trim_end_matches(['.', ' ']).is_empty() {
            return None;
        }
        out.push(part);
    }
    (out != dir).then_some(out)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    pub title: Option<String>,
    pub preview: Option<PathBuf>,
}

/// A `project.json` in `dir`. `None` for what cannot be chosen as a wallpaper: assets, presets and the like.
pub fn project(json: &str, dir: &Path, exists: impl Fn(&Path) -> bool) -> Option<Project> {
    let v: Value = serde_json::from_str(json.trim_start_matches('\u{feff}')).ok()?;
    let file = v["file"].as_str().filter(|f| !f.is_empty())?;
    let kind = v["type"].as_str().unwrap_or_default().to_lowercase();
    if file.rsplit(['/', '\\']).next().is_some_and(|n| n.eq_ignore_ascii_case("assets.json")) || !matches!(kind.as_str(), "" | "scene" | "video" | "web" | "application" | "image") {
        return None;
    }
    let title: String = v["title"].as_str().unwrap_or_default().chars().filter(|c| !c.is_control()).take(TITLE).collect();
    let title = Some(title.trim().to_string()).filter(|t| !t.is_empty());
    let picture = |name: &str| inside(dir, name).filter(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| PICTURES.iter().any(|x| e.eq_ignore_ascii_case(x))) && exists(p));
    let preview = [v["preview"].as_str(), Some(file)].into_iter().flatten().chain(PREVIEWS).find_map(picture);
    Some(Project { title, preview })
}

/// A wallpaper to choose.
#[derive(Clone, Debug, PartialEq)]
pub struct Wallpaper {
    /// Its `project.json`, which is what `set` takes.
    pub project: PathBuf,
    pub title: String,
    pub preview: Option<PathBuf>,
    /// Shown on some screen.
    pub active: bool,
    /// The screens that show it, as far as they have numbers.
    pub screens: Vec<u32>,
    /// How long ago it was shown: 0 is the latest.
    pub recent: Option<usize>,
}

/// Mark what is shown and what was, and put that first; the rest goes by title. The config names the file
/// that is played, so wallpapers are told apart by their folders.
pub fn arrange(all: &mut [Wallpaper], config: &Config) {
    let folder = |p: &Path| p.parent().map(key).unwrap_or_default();
    for w in all.iter_mut() {
        let own = folder(&w.project);
        let shown = || config.selected.iter().filter(|(_, f)| folder(f) == own);
        w.active = shown().next().is_some();
        w.screens = shown().filter_map(|(s, _)| screen_number(s)).collect();
        w.screens.sort_unstable();
        w.recent = config.recent.iter().position(|f| folder(f) == own);
    }
    all.sort_by_cached_key(|w| (!w.active, w.recent.unwrap_or(usize::MAX), w.title.to_lowercase()));
}

/// News for a list somebody is looking at. What was there stays where it was, whatever is shown by now: nothing
/// jumps away from under the pointer. What is new goes to the end.
pub fn stay(old: &[Wallpaper], mut new: Vec<Wallpaper>) -> Vec<Wallpaper> {
    let places: std::collections::HashMap<String, usize> = old.iter().enumerate().map(|(i, w)| (key(&w.project), i)).collect();
    new.sort_by_cached_key(|w| places.get(&key(&w.project)).copied().unwrap_or(usize::MAX));
    new
}

/// Those with every word of `query` in their title, accents and capitals aside. All of them without one.
pub fn find<'a>(all: &'a [Wallpaper], query: &str) -> Vec<&'a Wallpaper> {
    let plain = |s: &str| s.chars().flat_map(|c| crate::search::fold(c).to_lowercase()).collect::<String>();
    let query = plain(query);
    let words: Vec<&str> = query.split_whitespace().collect();
    all.iter().filter(|w| words.is_empty() || Some(plain(&w.title)).is_some_and(|t| words.iter().all(|x| t.contains(x)))).collect()
}

/// Whether a title is likely cut off under its picture, so that it is worth telling in full. A guess, because
/// measuring hundreds of them takes too long. Signs of Chinese, Japanese and Korean are twice as wide as letters.
pub fn long(title: &str) -> bool {
    title.chars().map(|c| if c >= '\u{1100}' { 2 } else { 1 }).sum::<usize>() > 17
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = "\u{feff}{
        \"?installdirectory\": \"C:/WE\",
        \"Bo\": {\"general\": {\"wallpaperconfig\": {\"selectedwallpapers\": {\"Monitor0\": {\"file\": \"C:/ws/9/scene.pkg\"}}}}},
        \"Ada\": {\"general\": {
            \"wallpaperconfig\": {\"selectedwallpapers\": {\"Monitor1\": {\"file\": \"C:/ws/2/scene.pkg\"}, \"Monitor0\": {\"file\": \"projects/my/a.mp4\"}}},
            \"wallpaperconfigrecent\": [
                {\"config\": {\"selectedwallpapers\": {\"Monitor0\": {\"file\": \"C:/ws/1/scene.pkg\"}}}},
                {\"config\": {\"selectedwallpapers\": {\"Monitor0\": {\"file\": \"C:/ws/3/scene.pkg\"}}}},
                {\"config\": {\"selectedwallpapers\": {\"Monitor0\": {\"file\": \"c:/WS/1/scene.pkg\"}}}},
                {\"config\": {\"selectedwallpapers\": {\"Monitor0\": {\"file\": \"C:/ws/2/scene.pkg\"}}}}
            ]
        }}
    }";

    #[test]
    fn reads_the_settings_of_the_user() {
        let c = config(CONFIG, "ada", Path::new(r"C:\WE")).unwrap();
        assert_eq!(c.selected.len(), 2);
        assert!(c.selected.contains(&("Monitor0".into(), r"C:\WE\projects\my\a.mp4".into())));
        assert_eq!(c.recent, [r"C:\ws\2\scene.pkg", r"c:\WS\1\scene.pkg", r"C:\ws\3\scene.pkg"].map(PathBuf::from));
        // Another name than the one of Windows: the first there is.
        assert_eq!(config(CONFIG, "nobody", Path::new(r"C:\WE")).unwrap().selected.len(), 1);
    }

    #[test]
    fn a_half_written_config_says_nothing() {
        assert_eq!(config(&CONFIG[..CONFIG.len() / 2], "Ada", Path::new("C:\\")), None);
        assert_eq!(config("", "Ada", Path::new("C:\\")), None);
        assert_eq!(config("{}", "Ada", Path::new("C:\\")), Some(Config::default()));
    }

    #[test]
    fn a_project_cannot_name_files_outside_its_folder() {
        let dir = Path::new(r"C:\ws\1");
        for bad in [
            "../2/x.jpg",
            r"..\x.jpg",
            r"a\..\..\x.jpg",
            ".. /x.jpg",
            r"C:\x.jpg",
            "C:x.jpg",
            r"\x.jpg",
            "/x.jpg",
            r"\\host\share\x.jpg",
            "//host/x.jpg",
            r"\\?\C:\x.jpg",
            "a.jpg:b.jpg",
            "",
            ".",
            "...",
        ] {
            assert_eq!(inside(dir, bad), None, "{bad}");
            let json = serde_json::json!({ "file": "scene.json", "preview": bad }).to_string();
            assert_eq!(project(&json, dir, |_| true).unwrap().preview, Some(dir.join("preview.jpg")), "{bad}");
        }
        assert_eq!(inside(dir, "./a/b..c.jpg"), Some(dir.join("a").join("b..c.jpg")));
    }

    #[test]
    fn reads_a_project() {
        let dir = Path::new(r"C:\ws\1");
        let read = |json: &str, there: &str| project(json, dir, |p| p.ends_with(there));
        let p = read("\u{feff}{\"title\":\" Rainy\\nNight \",\"type\":\"Scene\",\"file\":\"scene.json\",\"preview\":\"p.gif\"}", "p.gif").unwrap();
        assert_eq!(p, Project { title: Some("RainyNight".into()), preview: Some(dir.join("p.gif")) });
        assert_eq!(read(r#"{"type":"video","file":"clip.mp4"}"#, "preview.png").unwrap(), Project { title: None, preview: Some(dir.join("preview.png")) });
        assert_eq!(read(r#"{"file":"art.webp"}"#, "art.webp").unwrap().preview, Some(dir.join("art.webp")));
        assert_eq!(read(r#"{"file":"index.html","preview":"run.exe"}"#, "run.exe").unwrap().preview, None);
        for other in [r#"{"file":"assets.json"}"#, r#"{"file":"a/Assets.json"}"#, r#"{"type":"preset","file":"p.json"}"#, r#"{"title":"x"}"#, "{"] {
            assert_eq!(read(other, ""), None, "{other}");
        }
    }

    #[test]
    fn shown_first_then_recent_then_by_title() {
        let w = |n: &str, title: &str| Wallpaper { project: format!(r"C:\ws\{n}\project.json").into(), title: title.into(), preview: None, active: false, screens: vec![], recent: None };
        let mut all = vec![w("4", "b"), w("3", "z"), w("1", "y"), w("5", "A"), w("2", "x")];
        arrange(&mut all, &config(CONFIG, "Ada", Path::new(r"C:\WE")).unwrap());
        assert_eq!(all.iter().map(|w| w.title.as_str()).collect::<Vec<_>>(), ["x", "y", "z", "A", "b"]);
        assert_eq!((all[0].active, &all[0].screens[..], all[0].recent), (true, &[1][..], Some(0)));
        assert_eq!((all[1].active, all[1].recent, all[3].recent), (false, Some(1), None));
    }

    #[test]
    fn only_its_own_programs_and_its_own_spelling() {
        assert!(is_engine(Path::new(r"C:\WE\Wallpaper64.EXE")));
        assert!(!is_engine(Path::new(r"C:\WE\wallpaper64.exe.bat")) && !is_engine(Path::new(r"C:\WE\launcher.exe")));
        assert_eq!(argument(r"\\?\C:\Steam\a b\project.json"), "C:/Steam/a b/project.json");
        assert_eq!(argument(r"\\?\UNC\nas\we\project.json"), "//nas/we/project.json");
        assert_eq!(screen_number("Monitor12"), Some(12));
        assert_eq!(screen_number(r"\\?\DISPLAY#X"), None);
    }

    fn some(title: &str) -> Wallpaper {
        Wallpaper { project: PathBuf::from(format!(r"C:\ws\{title}\project.json")), title: title.into(), preview: None, active: false, screens: vec![], recent: None }
    }
    #[test]
    fn nothing_jumps_in_a_list_that_is_looked_at() {
        let old = ["Harbour", "Pier", "Tide"].map(some);
        let mut now: Vec<_> = ["Tide", "New", "Pier"].map(some).into();
        now[0].active = true;
        let after = stay(&old, now);
        assert_eq!(after.iter().map(|w| w.title.as_str()).collect::<Vec<_>>(), ["Pier", "Tide", "New"]);
        assert!(after[1].active, "the news about it counts all the same");
    }
    #[test]
    fn a_title_is_found_by_its_words() {
        let all = ["Łódź at Night", "Night Rain", "静かな海"].map(some);
        let titles = |q: &str| find(&all, q).iter().map(|w| w.title.clone()).collect::<Vec<_>>();
        assert_eq!(titles(" "), ["Łódź at Night", "Night Rain", "静かな海"]);
        assert_eq!(titles("night LODZ"), ["Łódź at Night"]);
        assert_eq!(titles("海"), ["静かな海"]);
        assert!(titles("night sun").is_empty());
    }
    #[test]
    fn only_long_titles_are_told_again() {
        assert!(!long("Harbour at Dusk") && !long("静かな海の朝"));
        assert!(long("Harbour at Dusk with Rain") && long("静かな海の朝とやさしい雨"));
    }
}
