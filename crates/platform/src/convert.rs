//! New files made from dropped ones: an archive, or pictures in another format or size.
//!
//! What is there already is never touched. A result is written under a name that looks unfinished and gets its own
//! only when it is complete, and only if nobody else has that name. Meanwhile there is a note about it, so that the
//! next start can clear up after a crash.
use crate::{image, util};
use smooth_core::drops::{self, Offer};
use smooth_core::zip::Zip;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{BufWriter, Error, ErrorKind, Read, Result};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::Arc;
use std::time::UNIX_EPOCH;
use windows::core::HSTRING;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::*;

/// What went wrong, and with which file.
#[derive(Debug)]
pub struct Failed {
    pub name: String,
    pub why: Why,
}
#[derive(Debug)]
pub enum Why {
    /// It was called off.
    Stopped,
    /// It is no larger than it would become.
    Small,
    /// It moves or has pages, and only the first would be left.
    Several,
    /// More than there should be in memory.
    Large,
    Error(Error),
}
impl<E: Into<Error>> From<E> for Why {
    fn from(e: E) -> Why {
        Why::Error(e.into())
    }
}

/// What the work has to know besides the files.
pub struct Job {
    /// Where a result goes that cannot stay next to the original.
    pub spare: PathBuf,
    /// Where the notes about unfinished files are.
    pub notes: PathBuf,
    pub stop: Arc<AtomicBool>,
}

/// Which file it is, whatever it is called: the disk, its number there, and when it was made.
type Id = (u32, u64, u64);
fn id(f: &File) -> Option<Id> {
    let mut i = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(f.as_raw_handle()), &mut i).ok()? };
    let two = |high: u32, low: u32| (high as u64) << 32 | low as u64;
    let number = two(i.nFileIndexHigh, i.nFileIndexLow);
    // Some network drives have no numbers.
    (number != 0).then(|| (i.dwVolumeSerialNumber, number, two(i.ftCreationTime.dwHighDateTime, i.ftCreationTime.dwLowDateTime)))
}

/// A file that is not finished. It goes when it is dropped before that.
struct Part {
    path: PathBuf,
    note: Option<PathBuf>,
    /// Held open, by which others see that it is being worked on.
    _held: Option<File>,
    done: bool,
}
impl Part {
    /// Next to the original, or in the spare folder if nothing can or should be written there.
    fn new(job: &Job, from: &Path, stem: &str, ending: &str) -> Result<(Part, File)> {
        let near = from.parent().filter(|d| !d.as_os_str().is_empty() && !drops::temporary(&long(d), &long(&std::env::temp_dir())));
        let mut last = Error::from(ErrorKind::NotFound);
        for dir in near.into_iter().chain([job.spare.as_path()]) {
            for n in 1..1000 {
                let path = dir.join(format!("{}{PART}", drops::numbered(stem, ending, n)));
                match OpenOptions::new().write(true).create_new(true).open(&path) {
                    Ok(f) => {
                        let note = id(&f).and_then(|i| note(&job.notes, &path, i));
                        return Ok((Part { _held: File::open(&path).ok(), path, note, done: false }, f));
                    }
                    Err(e) => last = e,
                }
                if last.kind() != ErrorKind::AlreadyExists {
                    break;
                }
            }
        }
        Err(last)
    }
    /// Give it the first name that is free. Moving fails if there is something of that name, even since a moment ago.
    fn finish(mut self, stem: &str, ending: &str) -> Result<String> {
        OpenOptions::new().write(true).open(&self.path)?.sync_all()?;
        let mut n = 1;
        loop {
            let to = self.path.with_file_name(drops::numbered(stem, ending, n));
            let moved = unsafe { MoveFileExW(&util::wide(&self.path), &util::wide(&to), MOVEFILE_WRITE_THROUGH) };
            match moved {
                Ok(()) => {
                    self.done = true;
                    return Ok(to.to_string_lossy().into_owned());
                }
                Err(_) if n < 10_000 && fs::symlink_metadata(&to).is_ok() => n += 1,
                Err(e) => return Err(e.into()),
            }
        }
    }
}
impl Drop for Part {
    fn drop(&mut self) {
        if self.done || fs::remove_file(&self.path).is_ok() {
            if let Some(n) = &self.note {
                let _ = fs::remove_file(n);
            }
        }
    }
}

const PART: &str = ".part";

/// Write down that this file is ours and not finished.
fn note(notes: &Path, part: &Path, (disk, number, made): Id) -> Option<PathBuf> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    fs::create_dir_all(notes).ok()?;
    let text = format!("{disk} {number} {made}\n{}", part.to_str()?);
    (0..1000).find_map(|_| {
        let to = notes.join(format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Relaxed)));
        let mut f = OpenOptions::new().write(true).create_new(true).open(&to).ok()?;
        std::io::Write::write_all(&mut f, text.as_bytes()).ok()?;
        Some(to)
    })
}
/// Remove what a crash has left unfinished.
pub fn clear_up(notes: &Path) {
    for n in fs::read_dir(notes).into_iter().flatten().flatten() {
        if fs::read_to_string(n.path()).is_ok_and(|t| settled(&t)) {
            let _ = fs::remove_file(n.path());
        }
    }
}
/// Remove the file a note is about, if it is still the same one. `false`: ask again next time.
fn settled(note: &str) -> bool {
    let Some((ours, path)) = note.split_once('\n') else { return true };
    let mut ours = ours.split(' ').map(|n| n.parse::<u64>().ok());
    let path = Path::new(path);
    if !path.is_absolute() || !path.to_string_lossy().ends_with(PART) {
        return true;
    }
    // Nobody else may have it open: then it is being worked on, by another copy of us for instance.
    let f = OpenOptions::new().access_mode(DELETE.0 | FILE_READ_ATTRIBUTES.0).share_mode(0).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0).open(path);
    match f {
        Ok(f) => {
            let same = id(&f).is_some_and(|(disk, number, made)| [disk.into(), number, made].iter().all(|v| ours.next() == Some(Some(*v))));
            let gone = FILE_DISPOSITION_INFO { DeleteFile: true };
            // By its handle, so it is the very file that was looked at.
            !same || unsafe { SetFileInformationByHandle(HANDLE(f.as_raw_handle()), FileDispositionInfo, &gone as *const _ as _, size_of_val(&gone) as u32).is_ok() }
        }
        // Its disk may only be unplugged.
        Err(e) => e.kind() == ErrorKind::NotFound && path.parent().is_some_and(Path::exists),
    }
}

/// Programs may name a folder by its short name, `RUNNER~1`.
fn long(p: &Path) -> String {
    let mut b = [0u16; 1024];
    let n = unsafe { GetLongPathNameW(&HSTRING::from(p.as_os_str()), Some(&mut b)) } as usize;
    if n == 0 || n >= b.len() {
        p.to_string_lossy().into_owned()
    } else {
        util::text(&b[..n])
    }
}

/// Can be called off while a file is read.
struct Watched<'a>(File, &'a AtomicBool);
impl Read for Watched<'_> {
    fn read(&mut self, b: &mut [u8]) -> Result<usize> {
        if self.1.load(Relaxed) {
            return Err(Error::other("stopped"));
        }
        self.0.read(b)
    }
}

/// A folder and those it is in.
struct Inside {
    id: Option<Id>,
    up: Option<Rc<Inside>>,
}

impl Job {
    fn going(&self) -> std::result::Result<(), Why> {
        if self.stop.load(Relaxed) {
            Err(Why::Stopped)
        } else {
            Ok(())
        }
    }
    fn failed(&self, name: &str, why: Why) -> Failed {
        Failed { name: drops::base(name).into(), why: self.going().err().unwrap_or(why) }
    }

    /// Write a picture again in another format or smaller. Returns where the new one is.
    pub fn picture(&self, path: &str, to: Offer) -> std::result::Result<String, Failed> {
        let work = || {
            self.going()?;
            let (p, colours) = image::upright(path, if to == Offer::Smaller { drops::SMALLER } else { 0 })?;
            let clear = || p.bgra.as_chunks::<4>().0.iter().any(|q| q[3] < 255);
            let png = drops::as_png(path, to) || to == Offer::Smaller && clear();
            let (stem, ending) = (drops::stem(path, false), if png { ".png" } else { ".jpg" });
            let (part, file) = Part::new(self, Path::new(path), &stem, ending)?;
            drop(file);
            image::encode_file(&image::wic()?, &part.path, &p, png, colours)?;
            self.going()?;
            Ok(part.finish(&stem, ending)?)
        };
        work().map_err(|e| self.failed(path, e))
    }

    /// Put files and folders into one archive. If one of them cannot be read there is none: nobody would notice what
    /// is missing in it.
    pub fn zip(&self, paths: &[String]) -> std::result::Result<String, Failed> {
        let first = paths.first().ok_or_else(|| self.failed("", Error::from(ErrorKind::NotFound).into()))?;
        // The list is made before the archive exists, which may be in one of these folders.
        let mut all = vec![];
        for (path, name) in paths.iter().zip(drops::entries(paths)) {
            self.list(PathBuf::from(path), name, &mut all).map_err(|(p, e)| self.failed(&p.to_string_lossy(), e))?;
        }
        let (stem, ending) = (drops::stem(first, all[0].2.is_dir()), ".zip");
        let result = format!("{stem}{ending}");
        let (part, file) = Part::new(self, Path::new(first), &stem, ending).map_err(|e| self.failed(&result, e.into()))?;
        let mut z = Zip::new(BufWriter::with_capacity(1 << 18, file));
        for (path, name, m) in all {
            let time = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| util::to_local(d.as_secs() as i64));
            let added = if m.is_dir() { z.folder(&name, time) } else { File::open(&path).and_then(|f| z.file(&name, time, m.len(), &mut Watched(f, &self.stop))) };
            added.map_err(Why::from).and_then(|_| self.going()).map_err(|e| self.failed(&name, e))?;
        }
        let done = z.end().map(drop).and_then(|_| part.finish(&stem, ending));
        done.map_err(|e| self.failed(&result, e.into()))
    }
    /// A file, or a folder with everything in it. Links are followed, but not back into a folder they are in; that one
    /// stays empty there.
    fn list(&self, path: PathBuf, name: String, all: &mut Vec<(PathBuf, String, Metadata)>) -> std::result::Result<(), (PathBuf, Why)> {
        let mut left = vec![(path, name, None::<Rc<Inside>>)];
        while let Some((path, name, up)) = left.pop() {
            let mut look = || {
                self.going()?;
                let m = fs::metadata(&path)?;
                if m.is_dir() {
                    let id = OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES.0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0).open(&path).ok().and_then(|f| id(&f));
                    if id.is_none() && fs::symlink_metadata(&path)?.is_symlink() {
                        // Nobody could tell where this ends. "The file cannot be accessed by the system."
                        return Err(Error::from_raw_os_error(1920).into());
                    }
                    let back = id.is_some() && std::iter::successors(up.as_deref(), |i| i.up.as_deref()).any(|i| i.id == id);
                    let here = Rc::new(Inside { id, up: up.clone() });
                    for e in fs::read_dir(&path)?.take_while(|_| !back) {
                        let e = e?;
                        left.push((e.path(), format!("{name}/{}", e.file_name().to_string_lossy()), Some(here.clone())));
                    }
                }
                Ok(m)
            };
            let m = look().map_err(|e| (path.clone(), e))?;
            all.push((path, name, m));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::Pixels;

    /// An own folder that is not in a temporary one, where nothing would be written.
    struct Dir(PathBuf);
    impl Dir {
        fn new(name: &str) -> Dir {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            let exe = std::env::current_exe().unwrap();
            let d = exe.parent().unwrap().join(format!("drop-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&d);
            fs::create_dir_all(d.join("spare")).unwrap();
            Dir(d)
        }
        fn put(&self, name: &str, b: &[u8]) -> String {
            let p = self.0.join(name);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, b).unwrap();
            p.to_string_lossy().into_owned()
        }
        fn job(&self) -> Job {
            Job { spare: self.0.join("spare"), notes: self.0.join("notes"), stop: Default::default() }
        }
        /// The names in one of its folders.
        fn names(&self, dir: &str) -> Vec<String> {
            let mut v: Vec<String> = fs::read_dir(self.0.join(dir)).into_iter().flatten().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
            v.sort();
            v
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn what_is_there_already_stays() {
        let d = Dir::new("stays");
        let a = d.put("a/list.txt", b"mine");
        d.put("a/list.zip", b"older");
        d.put("a/list.zip.part", b"somebody else's");
        let made = d.job().zip(std::slice::from_ref(&a)).unwrap();
        assert!(made.ends_with(r"a\list (2).zip"), "{made}");
        assert_eq!(d.names("a"), ["list (2).zip", "list.txt", "list.zip", "list.zip.part"]);
        for (name, was) in [("list.txt", "mine"), ("list.zip", "older"), ("list.zip.part", "somebody else's")] {
            assert_eq!(fs::read_to_string(d.0.join("a").join(name)).unwrap(), was);
        }
        // A folder that is called like the result is in the way too.
        fs::create_dir(d.0.join("a").join("list (3).zip")).unwrap();
        assert!(d.job().zip(&[a]).unwrap().ends_with("list (4).zip"));
    }
    #[test]
    fn a_failure_leaves_nothing_behind() {
        let d = Dir::new("failure");
        let (a, broken) = (d.put("a/list.txt", b"mine"), d.put("a/broken.png", b"no picture"));
        let e = d.job().zip(&[a, d.0.join("a").join("gone.txt").to_string_lossy().into_owned()]).unwrap_err();
        assert!(e.name == "gone.txt" && matches!(e.why, Why::Error(e) if e.kind() == ErrorKind::NotFound));
        assert_eq!(d.job().picture(&broken, Offer::Jpg).unwrap_err().name, "broken.png");
        assert_eq!(d.names("a"), ["broken.png", "list.txt"]);
        assert!(d.names("spare").is_empty() && d.names("notes").is_empty());
    }
    #[test]
    fn results_do_not_go_where_they_cannot_stay() {
        let d = Dir::new("spare");
        let a = d.put(r"AppData\Local\Temp\mail\list.txt", b"mine");
        assert_eq!(PathBuf::from(d.job().zip(&[a]).unwrap()), d.0.join("spare").join("list.zip"));
        assert_eq!(d.names(r"AppData\Local\Temp\mail"), ["list.txt"]);
    }
    #[test]
    fn pictures_come_out_as_they_look() {
        let d = Dir::new("pictures");
        // Red on the left and see-through on the right.
        let half: Vec<u8> = (0..64 * 32).flat_map(|i| if i % 64 < 32 { [0, 0, 255, 255] } else { [0; 4] }).collect();
        let png = d.put("photo.png", b"");
        image::save_png(Path::new(&png), &Pixels { w: 64, h: 32, bgra: half }).unwrap();
        let near = |p: &Pixels, x: u32, y: u32, want: [u8; 3]| {
            let q = &p.bgra[((y * p.w + x) * 4) as usize..][..3];
            assert!(q.iter().zip(want).all(|(a, b)| a.abs_diff(b) < 12), "{q:?} and not {want:?} at {x}, {y}");
        };
        let jpg = d.job().picture(&png, Offer::Jpg).unwrap();
        let p = image::load(&jpg, 0).unwrap();
        assert_eq!((p.w, p.h), (64, 32));
        near(&p, 10, 16, [0, 0, 255]);
        near(&p, 54, 16, [255; 3]);

        // The same, taken with the camera held upright.
        let mut b = fs::read(&jpg).unwrap();
        let exif = b"\xff\xe1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        b.splice(2..2, exif.iter().copied());
        let held = d.put("held.jpg", &b);
        let p = image::load(&d.job().picture(&held, Offer::Png).unwrap(), 0).unwrap();
        assert_eq!((p.w, p.h), (32, 64));
        near(&p, 16, 10, [0, 0, 255]);
        near(&p, 16, 54, [255; 3]);
        assert_eq!(d.names("."), ["held.jpg", "held.png", "notes", "photo.jpg", "photo.png", "spare"]);
        assert_eq!(fs::read(&held).unwrap(), b);
    }
    /// A picture of one colour, as a PNG whatever it is called.
    fn plain(d: &Dir, name: &str, w: u32, h: u32, alpha: u8) -> String {
        let p = d.put(name, b"");
        image::save_png(Path::new(&p), &Pixels { w, h, bgra: vec![alpha; (w * h * 4) as usize] }).unwrap();
        p
    }
    #[test]
    fn smaller_is_smaller_or_nothing() {
        let d = Dir::new("smaller");
        let made = d.job().picture(&plain(&d, "a.png", 2400, 1200, 255), Offer::Smaller).unwrap();
        assert!(made.ends_with("a (2).png"));
        let p = image::load(&made, 0).unwrap();
        assert_eq!((p.w, p.h), (1920, 960));
        // What can be seen through stays that way.
        assert!(d.job().picture(&plain(&d, "clear.webp", 2000, 10, 90), Offer::Smaller).unwrap().ends_with("clear.png"));
        assert!(d.job().picture(&plain(&d, "solid.webp", 2000, 10, 255), Offer::Smaller).unwrap().ends_with("solid.jpg"));
        let before = d.names(".");
        assert!(matches!(d.job().picture(&plain(&d, "a.png", 1920, 20, 255), Offer::Smaller).unwrap_err().why, Why::Small));
        assert_eq!(d.names("."), before);
    }
    #[test]
    fn a_picture_that_moves_is_not_cut_down_to_its_beginning() {
        let d = Dir::new("moves");
        let frame = b"\x2c\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0";
        let gif = |n: usize| [b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff".to_vec(), frame.repeat(n), b"\x3b".to_vec()].concat();
        let (still, moving) = (d.put("still.gif", &gif(1)), d.put("moving.gif", &gif(2)));
        assert!(d.job().picture(&still, Offer::Png).unwrap().ends_with("still.png"));
        assert!(matches!(d.job().picture(&moving, Offer::Png).unwrap_err().why, Why::Several));
        // Windows says that this one has a single picture.
        let png = plain(&d, "apng.png", 4, 4, 255);
        let mut b = fs::read(&png).unwrap();
        b.splice(33..33, *b"\0\0\0\x08acTL\0\0\0\x02\0\0\0\0\xf3\x8d\x93\x70");
        fs::write(&png, b).unwrap();
        assert!(matches!(d.job().picture(&png, Offer::Jpg).unwrap_err().why, Why::Several));
    }
    #[test]
    fn a_huge_picture_can_only_become_smaller() {
        let d = Dir::new("huge");
        // Black and white, 160 million pixels.
        let (w, h) = (16_000i32, 10_000i32);
        let mut b = vec![0u8; 62 + (w * h / 8) as usize];
        let len = b.len() as i32;
        for (at, v) in [(2, len), (10, 62), (14, 40), (18, w), (22, h), (26, 1 | 1 << 16), (34, len - 62), (58, 0xff_ffff)] {
            b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        b[..2].copy_from_slice(b"BM");
        let p = d.put("huge.bmp", &b);
        assert!(matches!(d.job().picture(&p, Offer::Png).unwrap_err().why, Why::Large));
        let p = image::load(&d.job().picture(&p, Offer::Smaller).unwrap(), 0).unwrap();
        assert_eq!((p.w, p.h), (1920, 1200));
    }
    #[test]
    fn a_job_can_be_called_off() {
        let d = Dir::new("stop");
        let film = d.put("a/film.bin", b"");
        File::options().write(true).open(&film).unwrap().set_len(3 << 30).unwrap();
        let job = d.job();
        let stop = job.stop.clone();
        let work = std::thread::spawn(move || job.zip(&[film]));
        while d.names("a").len() < 2 {
            assert!(!work.is_finished());
            std::thread::yield_now();
        }
        let since = std::time::Instant::now();
        stop.store(true, Relaxed);
        assert!(matches!(work.join().unwrap().unwrap_err().why, Why::Stopped));
        // The whole file takes minutes here.
        assert!(since.elapsed().as_secs() < 20);
        assert_eq!(d.names("a"), ["film.bin"]);
        assert!(d.names("notes").is_empty());
        let job = Job { stop, ..d.job() };
        assert!(matches!(job.picture(&plain(&d, "b.png", 4, 4, 255), Offer::Jpg).unwrap_err().why, Why::Stopped));
    }
    #[test]
    fn only_our_own_leftovers_are_cleared_up() {
        let d = Dir::new("crash");
        let job = d.job();
        // As after a crash: nobody holds the file any more, and nobody has removed it.
        let crash = |name: &str| {
            let (mut p, _) = Part::new(&job, &d.0.join("x"), name, ".zip").unwrap();
            p._held = None;
            let at = p.path.clone();
            std::mem::forget(p);
            at
        };
        let (left, other) = (crash("left"), crash("other"));
        // Somebody else has a file of that name now.
        fs::remove_file(&other).unwrap();
        fs::write(&other, "not ours").unwrap();
        d.put("never.zip.part", b"nobody wrote it down");
        // A note that has been tampered with leads to no other kind of file.
        let mine = d.put("mine.txt", b"mine");
        note(&job.notes, Path::new(&mine), id(&File::open(&mine).unwrap()).unwrap()).unwrap();
        let (busy, file) = Part::new(&job, &d.0.join("x"), "busy", ".zip").unwrap();
        drop(file);
        clear_up(&job.notes);
        assert!(!left.exists());
        assert_eq!(d.names("."), ["busy.zip.part", "mine.txt", "never.zip.part", "notes", "other.zip.part", "spare"]);
        assert_eq!(fs::read_to_string(&other).unwrap(), "not ours");
        // Only the one that is being worked on is still written down.
        assert_eq!(d.names("notes").len(), 1);
        drop(busy);
        assert!(d.names("notes").is_empty());
    }
    #[test]
    fn links_are_followed_but_not_in_circles() {
        let d = Dir::new("links");
        d.put("far/deep/x.txt", b"far away");
        let l = d.put("L/in/y.txt", b"near");
        let l = Path::new(&l).ancestors().nth(2).unwrap().to_owned();
        let link = |at: &str, to: PathBuf| assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(d.0.join(at)).arg(to).output().unwrap().status.success());
        link(r"L\in\back", l.clone());
        link(r"L\far", d.0.join("far"));
        let l = l.to_string_lossy().into_owned();
        let made = d.job().zip(std::slice::from_ref(&l)).unwrap();
        let b = fs::read(made).unwrap();
        let has = |name: &str| b.windows(name.len()).any(|w| w == name.as_bytes());
        assert!(has("L/far/deep/x.txt") && has("L/in/y.txt") && has("L/in/back/") && !has("L/in/back/in"));
        fs::remove_dir_all(d.0.join("far")).unwrap();
        assert_eq!(d.job().zip(&[l]).unwrap_err().name, "far");
    }
    #[test]
    fn long_paths_work_to_the_end() {
        let d = Dir::new("long");
        let dir = format!("{}/{}", "a".repeat(120), "b".repeat(120));
        let p = d.put(&format!("{dir}/list.txt"), b"mine");
        assert!(d.job().zip(&[p]).unwrap().ends_with("list.zip"));
        let short = plain(&d, "p.png", 4, 4, 255);
        let long = d.put(&format!("{dir}/p.png"), &fs::read(short).unwrap());
        assert!(d.job().picture(&long, Offer::Jpg).unwrap().ends_with("p.jpg"));
        assert_eq!(d.names(&dir), ["list.txt", "list.zip", "p.jpg", "p.png"]);
    }
}
