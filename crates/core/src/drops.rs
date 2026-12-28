//! What can be done with files dropped on the pill, and what the results are called.
use crate::stash::is_picture;
use std::io::{Read, Seek, SeekFrom};

/// The longer side of a picture that was made smaller.
pub const SMALLER: u32 = 1920;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Offer {
    /// Into the stash. This is also what happens beside all the others.
    #[default]
    Keep,
    Zip,
    Png,
    Jpg,
    Smaller,
}

/// What to offer for these files. Only their names are looked at, since they are still being dragged.
pub fn offered(paths: &[String]) -> Vec<Offer> {
    if paths.is_empty() {
        return vec![];
    }
    let mut v = vec![Offer::Keep, Offer::Zip];
    if paths.iter().all(|p| is_picture(p)) {
        let all = |of: &[&str]| paths.iter().all(|p| of.contains(&extension(p).as_str()));
        if !all(&["png"]) {
            v.push(Offer::Png);
        }
        if !all(&["jpg", "jpeg"]) {
            v.push(Offer::Jpg);
        }
        v.push(Offer::Smaller);
    }
    v
}

/// Whether a picture becomes a PNG; otherwise it becomes a JPG.
pub fn as_png(path: &str, o: Offer) -> bool {
    o == Offer::Png || o == Offer::Smaller && extension(path) == "png"
}

/// Whether a PNG or WebP moves. Windows only ever finds the first picture in it.
pub fn moves(f: &mut (impl Read + Seek)) -> bool {
    let mut look = || -> std::io::Result<bool> {
        let mut b = [0; 21];
        f.read_exact(&mut b)?;
        if b.starts_with(b"RIFF") {
            return Ok(&b[8..16] == b"WEBPVP8X" && b[20] & 2 != 0);
        }
        if !b.starts_with(b"\x89PNG") {
            return Ok(false);
        }
        f.seek(SeekFrom::Start(8))?;
        // The part that says so comes before the first picture.
        loop {
            let mut b = [0; 8];
            f.read_exact(&mut b)?;
            match &b[4..] {
                b"acTL" => return Ok(true),
                b"IDAT" => return Ok(false),
                _ => f.seek(SeekFrom::Current(i64::from(u32::from_be_bytes([b[0], b[1], b[2], b[3]])) + 4))?,
            };
        }
    };
    look().unwrap_or(false)
}

/// The last part of a path. A whole disk is called by its letter.
pub fn base(path: &str) -> &str {
    let p = path.trim_end_matches(['\\', '/']);
    p.rsplit(['\\', '/']).next().unwrap_or(p).trim_end_matches(':')
}
/// `photo.jpg` → `photo` and `.jpg`. A name that only starts with a dot has no ending.
fn split(name: &str) -> (&str, &str) {
    name.rfind('.').filter(|i| *i > 0).map_or((name, ""), |i| name.split_at(i))
}
fn extension(path: &str) -> String {
    split(base(path)).1.trim_start_matches('.').to_lowercase()
}

/// What the result is called, without its ending. Several things are called like the first of them, as in Explorer.
pub fn stem(path: &str, folder: bool) -> String {
    let name = base(path);
    // Room for a number and an ending in the 255 letters a name can have.
    if folder { name } else { split(name).0 }.chars().take(110).collect()
}
/// The first name to try is 1, and the next ones have their number in them.
pub fn numbered(stem: &str, ending: &str, n: u32) -> String {
    if n < 2 {
        format!("{stem}{ending}")
    } else {
        format!("{stem} ({n}){ending}")
    }
}

/// What the dropped things are called in the archive. Two of the same name from different folders are both there.
pub fn entries(paths: &[String]) -> Vec<String> {
    let mut used = std::collections::HashSet::new();
    paths
        .iter()
        .map(|p| {
            let (stem, ending) = split(base(p));
            (1..).map(|n| numbered(stem, ending, n)).find(|e| used.insert(e.to_lowercase())).unwrap_or_default()
        })
        .collect()
}

/// Folders that are emptied without asking, where a result would be lost: mail programs, browsers and archives put
/// there what is dragged out of them.
pub fn temporary(dir: &str, temp: &str) -> bool {
    let lower = |s: &str| format!("{}\\", s.replace('/', "\\").trim_end_matches('\\').to_lowercase());
    let (dir, temp) = (lower(dir), lower(temp));
    temp.len() > 1 && dir.starts_with(&temp) || [r"\appdata\local\temp\", r"\windows\temp\", r"\inetcache\", r"\tempstate\", r"\ac\temp\"].iter().any(|t| dir.contains(t))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn paths(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn pictures_get_more_offers_than_other_files() {
        use Offer::*;
        let of = |v: &[&str]| offered(&paths(v));
        assert_eq!(of(&[]), []);
        assert_eq!(of(&[r"C:\a\list.txt"]), [Keep, Zip]);
        assert_eq!(of(&[r"C:\a\photo.png", r"C:\a\list.txt"]), [Keep, Zip]);
        assert_eq!(of(&[r"C:\a\Holiday"]), [Keep, Zip]);
        assert_eq!(of(&[r"C:\a.png\list"]), [Keep, Zip]);
        assert_eq!(of(&[r"C:\a\photo.PNG"]), [Keep, Zip, Jpg, Smaller]);
        assert_eq!(of(&[r"C:\a\1.jpg", r"C:\a\2.JPEG"]), [Keep, Zip, Png, Smaller]);
        assert_eq!(of(&[r"C:\a\1.jpg", r"C:\a\2.png"]), [Keep, Zip, Png, Jpg, Smaller]);
        assert_eq!(of(&[r"C:\a\1.webp"]), [Keep, Zip, Png, Jpg, Smaller]);
    }
    #[test]
    fn letting_go_beside_the_offers_keeps() {
        assert_eq!(Offer::default(), Offer::Keep);
    }
    #[test]
    fn smaller_keeps_a_png_a_png() {
        assert!(as_png("a.png", Offer::Smaller) && as_png("a.PNG", Offer::Smaller) && as_png("a.bmp", Offer::Png));
        assert!(!as_png("a.bmp", Offer::Smaller) && !as_png("a.jpg", Offer::Smaller) && !as_png("a.png", Offer::Jpg));
    }
    #[test]
    fn what_moves_is_found() {
        let png = |parts: &[&[u8]]| {
            let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
            for p in parts {
                b.extend(5u32.to_be_bytes());
                b.extend(*p);
                b.extend([0; 9]);
            }
            moves(&mut std::io::Cursor::new(b))
        };
        assert!(png(&[b"IHDR", b"gAMA", b"acTL", b"IDAT"]));
        assert!(!png(&[b"IHDR", b"gAMA", b"IDAT", b"acTL"]) && !png(&[b"IHDR"]));
        let webp = |flags| [b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0".as_slice(), &[flags], &[0; 9]].concat();
        assert!(moves(&mut std::io::Cursor::new(webp(2))) && !moves(&mut std::io::Cursor::new(webp(16))));
        assert!(!moves(&mut std::io::Cursor::new(b"RIFF")));
    }
    #[test]
    fn results_are_called_like_what_they_come_from() {
        assert_eq!(stem(r"C:\a\photo.of.me.jpg", false), "photo.of.me");
        assert_eq!(stem(r"C:\a\my.project\", true), "my.project");
        assert_eq!(stem(r"C:\a\.gitignore", false), ".gitignore");
        assert_eq!(stem(r"D:\", true), "D");
        assert_eq!(stem(&format!(r"C:\a\{}.txt", "ż".repeat(250)), false).chars().count(), 110);
        assert_eq!(numbered("photo", ".jpg", 1), "photo.jpg");
        assert_eq!(numbered("photo", ".jpg", 2), "photo (2).jpg");
    }
    #[test]
    fn everything_has_a_name_of_its_own_in_the_archive() {
        let v = paths(&[r"C:\a\list.txt", r"C:\b\List.txt", r"C:\c\list (2).txt", r"C:\a\-x", r"C:\a\@at", r"C:\日本\日本語.txt"]);
        assert_eq!(entries(&v), ["list.txt", "List (2).txt", "list (2) (2).txt", "-x", "@at", "日本語.txt"]);
    }
    #[test]
    fn nothing_is_written_where_it_would_be_lost() {
        let temp = r"D:\Scratch\";
        assert!(temporary(r"d:\scratch", temp) && temporary(r"D:\Scratch\Rar$1", temp));
        assert!(!temporary(r"D:\Scratches", temp) && !temporary(r"C:\Users\a\Desktop", temp) && !temporary(r"C:\a", ""));
        assert!(temporary(r"C:\Users\a\AppData\Local\Temp\7zO1", ""));
        assert!(temporary(r"C:\Users\a\AppData\Local\Microsoft\Windows\INetCache\Content.Outlook\X1", ""));
    }
}
