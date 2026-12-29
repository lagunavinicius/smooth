//! Pictures in and out of memory: icons, files, bitmaps.
use crate::convert::Why;
use smooth_core::drops::moves;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Premultiplied BGRA.
#[derive(Clone, PartialEq)]
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}
impl std::fmt::Debug for Pixels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}x{}", self.w, self.h)
    }
}

impl Pixels {
    pub fn rgba(&self) -> Vec<u8> {
        self.bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect()
    }
    /// Shrink by averaging; used for colour extraction and blurring.
    pub fn shrink(&self, w: u32, h: u32) -> Pixels {
        let (w, h) = (w.clamp(1, self.w.max(1)), h.clamp(1, self.h.max(1)));
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            let (y0, y1) = (y * self.h / h, ((y + 1) * self.h / h).max(y * self.h / h + 1));
            for x in 0..w {
                let (x0, x1) = (x * self.w / w, ((x + 1) * self.w / w).max(x * self.w / w + 1));
                let mut s = [0u32; 4];
                for yy in y0..y1 {
                    for p in self.bgra[((yy * self.w + x0) * 4) as usize..((yy * self.w + x1) * 4) as usize].as_chunks::<4>().0 {
                        for i in 0..4 {
                            s[i] += p[i] as u32;
                        }
                    }
                }
                let n = (y1 - y0) * (x1 - x0);
                out.extend(s.map(|v| (v / n) as u8));
            }
        }
        Pixels { w, h, bgra: out }
    }
    /// Three box passes: close to a Gaussian and fast.
    pub fn blur(&mut self, radius: usize) {
        let (w, h) = (self.w as usize, self.h as usize);
        if w == 0 || h == 0 || radius == 0 {
            return;
        }
        let mut tmp = vec![0u8; self.bgra.len()];
        let pass = |src: &[u8], dst: &mut [u8], n: usize, lines: usize, step: usize, line: usize| {
            for l in 0..lines {
                let at = |i: isize| l * line + (i.clamp(0, n as isize - 1) as usize) * step;
                for c in 0..4 {
                    let r = radius as isize;
                    let mut sum: u32 = (-r..=r).map(|i| src[at(i) + c] as u32).sum();
                    for i in 0..n as isize {
                        dst[at(i) + c] = (sum / (2 * r as u32 + 1)) as u8;
                        sum = sum + src[at(i + r + 1) + c] as u32 - src[at(i - r) + c] as u32;
                    }
                }
            }
        };
        for _ in 0..3 {
            pass(&self.bgra, &mut tmp, w, h, 4, w * 4);
            pass(&tmp, &mut self.bgra, h, w, w * 4, 4);
        }
    }
}

pub(crate) fn wic() -> Result<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}
/// The most pixels one picture may have, which is half a gigabyte. A file of a few bytes can claim to be any size.
const MOST_PIXELS: u64 = 128 << 20;
pub(crate) fn fits(w: u32, h: u32) -> bool {
    w as u64 * h as u64 <= MOST_PIXELS
}
/// Room for so many pixels, or an error where the program would otherwise end.
fn room(w: u32, h: u32) -> Result<Vec<u8>> {
    let mut b = vec![];
    if !fits(w, h) || b.try_reserve_exact(w as usize * h as usize * 4).is_err() {
        return Err(E_OUTOFMEMORY.into());
    }
    b.resize(w as usize * h as usize * 4, 0);
    Ok(b)
}
fn copy_out(f: &IWICImagingFactory, src: &IWICBitmapSource, max: u32) -> Result<Pixels> {
    unsafe {
        let (mut w, mut h) = (0, 0);
        src.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 {
            return Err(E_FAIL.into());
        }
        let mut src = src.clone();
        if max > 0 && w.max(h) > max {
            let k = max as f64 / w.max(h) as f64;
            (w, h) = (((w as f64 * k) as u32).max(1), ((h as f64 * k) as u32).max(1));
            let s = f.CreateBitmapScaler()?;
            s.Initialize(&src, w, h, WICBitmapInterpolationModeFant)?;
            src = s.cast()?;
        }
        let mut bgra = room(w, h)?;
        let c = f.CreateFormatConverter()?;
        c.Initialize(&src, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        c.CopyPixels(std::ptr::null(), w * 4, &mut bgra)?;
        Ok(Pixels { w, h, bgra })
    }
}
/// Decode a picture file, scaled down so that its longer side is at most `max` (0: as it is).
pub fn load(path: &str, max: u32) -> Result<Pixels> {
    let f = wic()?;
    copy_out(&f, &largest(&open(&f, path)?)?.cast()?, max)
}
/// The first picture of a file from a stranger, scaled down like that. One that moves is not gone through. The size
/// it claims counts before the scaling: some kinds have to be decoded whole for that.
pub fn first(path: &str, max: u32) -> Result<Pixels> {
    unsafe {
        let f = wic()?;
        let fr = open(&f, path)?.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        fr.GetSize(&mut w, &mut h)?;
        if !fits(w, h) {
            return Err(E_OUTOFMEMORY.into());
        }
        copy_out(&f, &fr.cast()?, max)
    }
}
fn open(f: &IWICImagingFactory, path: &str) -> Result<IWICBitmapDecoder> {
    unsafe { f.CreateDecoderFromFilename(&crate::util::wide(path.as_ref()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand) }
}
/// Icon files hold several sizes; take the biggest.
fn largest(d: &IWICBitmapDecoder) -> Result<IWICBitmapFrameDecode> {
    unsafe {
        let mut best: Option<(u32, IWICBitmapFrameDecode)> = None;
        for i in 0..d.GetFrameCount()?.min(16) {
            let fr = d.GetFrame(i)?;
            let (mut w, mut h) = (0, 0);
            fr.GetSize(&mut w, &mut h)?;
            if best.as_ref().is_none_or(|b| w > b.0) {
                best = Some((w, fr));
            }
        }
        best.map(|b| b.1).ok_or(E_FAIL.into())
    }
}

/// A picture file the way it should look, and what its colours mean. The longer side becomes `max` (0: as it is).
pub(crate) fn upright(path: &str, max: u32) -> std::result::Result<(Pixels, Option<IWICColorContext>), Why> {
    unsafe {
        let f = wic()?;
        let d = open(&f, path)?;
        let kind = d.GetContainerFormat()?;
        let icon = kind == GUID_ContainerFormatIco;
        if !icon && (d.GetFrameCount()? > 1 || moves(&mut std::io::BufReader::new(std::fs::File::open(path)?))) {
            return Err(Why::Several);
        }
        let fr = if icon { largest(&d)? } else { d.GetFrame(0)? };
        let (mut w, mut h) = (0, 0);
        fr.GetSize(&mut w, &mut h)?;
        if max > 0 && w.max(h) <= max {
            return Err(Why::Small);
        }
        if max == 0 && !fits(w, h) {
            return Err(Why::Large);
        }
        // The decoder for HEIC turns the picture itself.
        let held = if kind == GUID_ContainerFormatHeif { 1 } else { orientation(&fr) };
        // Only what is left of it is turned.
        Ok((turn(copy_out(&f, &fr.cast()?, max)?, held)?, profile(&f, &fr)))
    }
}
/// How a camera says it was held (EXIF, 1–8).
fn orientation(fr: &IWICBitmapFrameDecode) -> u16 {
    unsafe {
        let mut v = Default::default();
        let read = fr.GetMetadataQueryReader().and_then(|q| q.GetMetadataByName(w!("System.Photo.Orientation"), &mut v));
        read.ok().and_then(|_| u16::try_from(&v).ok()).unwrap_or(1)
    }
}
/// Undo what `orientation` found.
fn turn(p: Pixels, orientation: u16) -> Result<Pixels> {
    let (w, h) = (p.w as usize, p.h as usize);
    // Where the first pixel of the new picture is in the old one, and the steps to the next column and row.
    let (from, x, y) = match orientation {
        2 => (w - 1, -1, w as isize),
        3 => (w * h - 1, -1, -(w as isize)),
        4 => (w * (h - 1), 1, -(w as isize)),
        5 => (0, w as isize, 1),
        6 => (w * (h - 1), -(w as isize), 1),
        7 => (w * h - 1, -(w as isize), -1),
        8 => (w - 1, w as isize, -1),
        _ => return Ok(p),
    };
    let (nw, nh) = if orientation > 4 { (h, w) } else { (w, h) };
    let old = p.bgra.as_chunks::<4>().0;
    let mut bgra = room(nw as u32, nh as u32)?;
    for (i, q) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (r, c) = ((i / nw) as isize, (i % nw) as isize);
        *q = old[(from as isize + r * y + c * x) as usize];
    }
    Ok(Pixels { w: nw as u32, h: nh as u32, bgra })
}
/// What the colours mean. Without it those of a phone look dull. Only one for RGB fits what is written.
fn profile(f: &IWICImagingFactory, fr: &IWICBitmapFrameDecode) -> Option<IWICColorContext> {
    unsafe {
        let mut n = 0;
        fr.GetColorContexts(&mut [], &mut n).ok()?;
        let mut all: Vec<_> = (0..n).map(|_| f.CreateColorContext().ok()).collect();
        fr.GetColorContexts(&mut all, &mut n).ok()?;
        all.into_iter().flatten().find(|c| {
            // Asked without room for the answer it says how long that is, and calls it an error.
            let mut len = 0;
            let _ = c.GetProfileBytes(&mut [], &mut len);
            let mut b = vec![0; len as usize];
            c.GetType().is_ok_and(|t| t == WICColorContextProfile) && c.GetProfileBytes(&mut b, &mut len).is_ok() && b.get(16..20) == Some(b"RGB ")
        })
    }
}
pub fn decode(bytes: &[u8], max: u32) -> Result<Pixels> {
    unsafe {
        let f = wic()?;
        let s = f.CreateStream()?;
        s.InitializeFromMemory(bytes)?;
        let d = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        copy_out(&f, &d.GetFrame(0)?.cast()?, max)
    }
}
pub fn save_png(path: &std::path::Path, p: &Pixels) -> Result<()> {
    Ok(std::fs::write(path, png(p)?)?)
}
/// As a PNG file has it.
pub fn png(p: &Pixels) -> Result<Vec<u8>> {
    unsafe {
        let s = SHCreateMemStream(None).ok_or(Error::from(E_OUTOFMEMORY))?;
        encode(&wic()?, &s, p, true, None)?;
        let mut n = 0;
        s.Seek(0, STREAM_SEEK_END, Some(&mut n))?;
        s.Seek(0, STREAM_SEEK_SET, None)?;
        let mut out = vec![0; n as usize];
        s.Read(out.as_mut_ptr() as _, n as u32, None).ok()?;
        Ok(out)
    }
}
/// As PNG or as JPG, over the file that is there.
pub(crate) fn encode_file(f: &IWICImagingFactory, path: &std::path::Path, p: &Pixels, png: bool, profile: Option<IWICColorContext>) -> Result<()> {
    unsafe {
        let s = f.CreateStream()?;
        s.InitializeFromFilename(&crate::util::wide(path), GENERIC_WRITE.0)?;
        encode(f, &s, p, png, profile)
    }
}
fn encode(f: &IWICImagingFactory, s: &IStream, p: &Pixels, png: bool, profile: Option<IWICColorContext>) -> Result<()> {
    unsafe {
        let e = f.CreateEncoder(if png { &GUID_ContainerFormatPng } else { &GUID_ContainerFormatJpeg }, std::ptr::null())?;
        e.Initialize(s, WICBitmapEncoderNoCache)?;
        let mut fr = None;
        e.CreateNewFrame(&mut fr, std::ptr::null_mut())?;
        let fr = fr.ok_or(Error::from(E_FAIL))?;
        fr.Initialize(None)?;
        fr.SetSize(p.w, p.h)?;
        if let Some(c) = profile {
            let _ = fr.SetColorContexts(&[Some(c)]);
        }
        let mut fmt = if png { GUID_WICPixelFormat32bppBGRA } else { GUID_WICPixelFormat24bppBGR };
        fr.SetPixelFormat(&mut fmt)?;
        if png {
            let bmp = f.CreateBitmapFromMemory(p.w, p.h, &GUID_WICPixelFormat32bppPBGRA, p.w * 4, &p.bgra)?;
            let c = f.CreateFormatConverter()?;
            c.Initialize(&bmp, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
            fr.WriteSource(&c, std::ptr::null())?;
        } else {
            // A JPG cannot be transparent: it lies on white paper.
            for row in p.bgra.chunks(p.w as usize * 4) {
                let row: Vec<u8> = row.as_chunks::<4>().0.iter().flat_map(|q| [0, 1, 2].map(|i| q[i].saturating_add(255 - q[3]))).collect();
                fr.WritePixels(1, row.len() as u32, &row)?;
            }
        }
        fr.Commit()?;
        e.Commit()
    }
}

/// Pixels of a GDI bitmap. Frees nothing.
pub fn from_hbitmap(b: HBITMAP) -> Option<Pixels> {
    unsafe {
        let mut m = BITMAP::default();
        if GetObjectW(b.into(), size_of::<BITMAP>() as i32, Some(&mut m as *mut _ as _)) == 0 || m.bmWidth <= 0 || m.bmHeight == 0 {
            return None;
        }
        let (w, h) = (m.bmWidth, m.bmHeight.abs());
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut bgra = vec![0u8; w as usize * h as usize * 4];
        let dc = GetDC(None);
        let n = GetDIBits(dc, b, 0, h as u32, Some(bgra.as_mut_ptr() as _), &mut bi, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        (n != 0).then_some(Pixels { w: w as u32, h: h as u32, bgra })
    }
}
fn premultiply(p: &mut Pixels) {
    for q in p.bgra.as_chunks_mut::<4>().0 {
        let a = q[3] as u32;
        for c in &mut q[..3] {
            *c = (*c as u32 * a / 255) as u8;
        }
    }
}
pub fn from_hicon(icon: HICON) -> Option<Pixels> {
    unsafe {
        let mut i = ICONINFO::default();
        GetIconInfo(icon, &mut i).ok()?;
        let color = (!i.hbmColor.is_invalid()).then(|| from_hbitmap(i.hbmColor)).flatten();
        let mask = from_hbitmap(i.hbmMask);
        let _ = DeleteObject(i.hbmColor.into());
        let _ = DeleteObject(i.hbmMask.into());
        let mut p = color?;
        if p.bgra.as_chunks::<4>().0.iter().all(|q| q[3] == 0) {
            // An old icon without alpha: the mask says what is transparent.
            let m = mask?;
            for (q, m) in p.bgra.as_chunks_mut::<4>().0.iter_mut().zip(m.bgra.as_chunks::<4>().0) {
                q[3] = if m[0] == 0 { 255 } else { 0 };
            }
        }
        premultiply(&mut p);
        Some(p)
    }
}
fn exchange(p: &Pixels) -> Pixels {
    let mut out = p.clone();
    for q in out.bgra.as_chunks_mut::<4>().0 {
        let (most, least) = (q[0].max(q[1]).max(q[2]) as i32, q[0].min(q[1]).min(q[2]) as i32);
        let a = (q[3] as i32).max(most);
        for c in &mut q[..3] {
            *c = (*c as i32 + a - most - least) as u8;
        }
    }
    out
}
/// An icon drawn in black for a light taskbar, with light and dark exchanged; `None` for any other. Colours stay.
pub fn for_dark(p: &Pixels) -> Option<Pixels> {
    let (mut all, mut dark, mut light, mut seen) = (0u32, 0, 0, 0);
    for q in p.bgra.as_chunks::<4>().0 {
        let (a, most, least) = (q[3] as u32, q[0].max(q[1]).max(q[2]) as u32, q[0].min(q[1]).min(q[2]) as u32);
        all += a;
        dark += if most * 3 < a { a } else { 0 };
        light += if least * 5 > a * 3 { a } else { 0 };
        seen += if most * 5 > a * 2 { a } else { 0 };
    }
    // White on black can be seen already, and so can colours on a black tile. A tile fills most of the square.
    let tile = all / 255 * 10 > p.w * p.h * 7 && seen * 20 > all;
    if dark * 2 < all || light * 10 > all || tile || all == 0 {
        return None;
    }
    Some(exchange(p))
}
/// An icon drawn in white for a dark taskbar, with light and dark exchanged; `None` for any other. Colours stay.
pub fn for_light(p: &Pixels) -> Option<Pixels> {
    let (mut all, mut dark, mut light, mut colored) = (0u32, 0, 0, 0);
    for q in p.bgra.as_chunks::<4>().0 {
        let (a, most, least) = (q[3] as u32, q[0].max(q[1]).max(q[2]) as u32, q[0].min(q[1]).min(q[2]) as u32);
        all += a;
        dark += if most * 3 < a { a } else { 0 };
        light += if least * 5 > a * 3 { a } else { 0 };
        colored += if (most - least) * 6 > a { a } else { 0 };
    }
    // Dark on white can be seen already, and so can colours on a white tile. A tile fills most of the square.
    let tile = all / 255 * 10 > p.w * p.h * 7 && (dark + colored) * 20 > all;
    if light * 2 < all || dark * 10 > all || colored * 5 > all * 2 || tile || all == 0 {
        return None;
    }
    Some(exchange(p))
}
/// Trim transparent margins, so icons from different sources end up the same size.
/// Take the corners off a picture that fills its square. One with a shape of its own stays as it is.
pub fn round_off(mut p: Pixels) -> Pixels {
    let (w, h) = (p.w as usize, p.h as usize);
    let full = |x: usize, y: usize| p.bgra.get((y * w + x) * 4 + 3).is_some_and(|a| *a > 250);
    if w == 0 || h == 0 || ![(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)].iter().all(|c| full(c.0, c.1)) {
        return p;
    }
    let r = w.min(h) as f32 * 0.22;
    for (i, q) in p.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        // How far it is inside the corner next to it.
        let deep = |at: usize, size: usize| r - (at as f32 + 0.5).min(size as f32 - at as f32 - 0.5);
        let (x, y) = (deep(i % w, w), deep(i / w, h));
        if x > 0.0 && y > 0.0 {
            let part = (r - x.hypot(y) + 0.5).clamp(0.0, 1.0);
            q.iter_mut().for_each(|v| *v = (*v as f32 * part).round() as u8);
        }
    }
    p
}
pub fn trim(p: Pixels) -> Pixels {
    let (w, h) = (p.w as usize, p.h as usize);
    let on = |x: usize, y: usize| p.bgra[(y * w + x) * 4 + 3] > 12;
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if on(x, y) {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
        }
    }
    if x1 <= x0 {
        return p;
    }
    // Keep it square and centred.
    let s = (x1 - x0).max(y1 - y0);
    if s * 100 >= w.max(h) * 92 {
        return p;
    }
    let (cx, cy) = (x0 + x1, y0 + y1);
    let mut out = vec![0u8; s * s * 4];
    for y in 0..s {
        for x in 0..s {
            let (sx, sy) = ((cx + 2 * x) as isize - s as isize, (cy + 2 * y) as isize - s as isize);
            let (sx, sy) = (sx / 2, sy / 2);
            if sx >= 0 && sy >= 0 && (sx as usize) < w && (sy as usize) < h {
                let i = (sy as usize * w + sx as usize) * 4;
                out[(y * s + x) * 4..][..4].copy_from_slice(&p.bgra[i..i + 4]);
            }
        }
    }
    Pixels { w: s as u32, h: s as u32, bgra: out }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_full_squares_lose_their_corners() {
        let alpha = |p: &Pixels, x: usize, y: usize| p.bgra[(y * 32 + x) * 4 + 3];
        let square = || Pixels { w: 32, h: 32, bgra: vec![255; 32 * 32 * 4] };
        let p = round_off(square());
        assert_eq!([(0, 0), (31, 0), (0, 31), (31, 31)].map(|(x, y)| alpha(&p, x, y)), [0; 4]);
        assert_eq!([(16, 0), (0, 16), (31, 16), (16, 31), (3, 3)].map(|(x, y)| alpha(&p, x, y)), [255; 5]);
        let mut shaped = square();
        shaped.bgra[3] = 0;
        assert_eq!(alpha(&round_off(shaped), 31, 0), 255);
    }
    #[test]
    fn trimming_keeps_the_drawing() {
        let mut p = Pixels { w: 32, h: 32, bgra: vec![0; 32 * 32 * 4] };
        for y in 12..20 {
            for x in 8..24 {
                p.bgra[(y * 32 + x) * 4 + 3] = 255;
            }
        }
        let t = trim(p);
        assert_eq!((t.w, t.h), (16, 16));
        assert_eq!(t.bgra.as_chunks::<4>().0.iter().filter(|q| q[3] == 255).count(), 8 * 16);
    }
    /// A picture of a few bytes that says it is this big, and has nothing in it.
    fn claims(w: u32, h: u32) -> Vec<u8> {
        let crc = |b: &[u8]| !b.iter().fold(!0u32, |c, x| (0..8).fold(c ^ *x as u32, |c, _| if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 }));
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let size = [w.to_be_bytes(), h.to_be_bytes()].concat();
        for (name, data) in [(b"IHDR", [&size[..], &[8, 6, 0, 0, 0]].concat()), (b"IDAT", vec![0x78, 0x9c, 3, 0, 0, 0, 0, 1]), (b"IEND", vec![])] {
            let body = [&name[..], &data[..]].concat();
            out.extend((data.len() as u32).to_be_bytes());
            out.extend(&body);
            out.extend(crc(&body).to_be_bytes());
        }
        out
    }
    #[test]
    fn a_small_file_cannot_ask_for_all_the_memory() {
        std::thread::spawn(|| {
            unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.unwrap();
            assert_eq!(decode(&claims(300, 200), 0).map(|p| (p.w, p.h, p.bgra.len())).unwrap(), (300, 200, 240_000));
            // The first was 1.6 GB, the second more than CopyPixels can be told.
            for (w, h) in [(20_000, 20_000), (34_000, 32_000)] {
                assert!(decode(&claims(w, h), 0).is_err(), "{w}x{h}");
            }
        })
        .join()
        .unwrap();
    }
    #[test]
    fn a_photo_is_turned_the_way_it_was_held() {
        let of = |w: u32, s: &[u8]| Pixels { w, h: s.len() as u32 / w, bgra: s.iter().flat_map(|v| [*v; 4]).collect() };
        // The same letter, stored in the eight ways a camera can be held.
        let upright = of(2, b"abcdef");
        for (o, w, s) in [(1, 2, b"abcdef"), (2, 2, b"badcfe"), (3, 2, b"fedcba"), (4, 2, b"efcdab"), (5, 3, b"acebdf"), (6, 3, b"bdface"), (7, 3, b"fdbeca"), (8, 3, b"ecafdb")] {
            assert!(turn(of(w, s), o).unwrap() == upright, "{o}");
        }
        assert!(turn(upright.clone(), 77).unwrap() == upright);
    }
    #[test]
    fn a_picture_without_room_for_it_is_an_error() {
        // Ending the program over it would end the whole interface.
        assert!(room(u32::MAX, u32::MAX).is_err() && room(20_000, 20_000).is_err());
        assert_eq!(room(2, 1).unwrap().len(), 8);
        // Three large screens next to each other are nothing unusual.
        assert!(fits(3 * 7680, 4320) && !fits(u32::MAX, u32::MAX));
    }
    #[test]
    fn of_a_preview_only_the_first_picture_counts() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let at = std::env::temp_dir().join(format!("smooth-first-{}", std::process::id()));
        let read = |bytes: &[u8], f: fn(&str, u32) -> Result<Pixels>, max| {
            std::fs::write(&at, bytes).unwrap();
            f(&at.to_string_lossy(), max).map(|p| (p.w, p.h, p.bgra[..4].to_vec()))
        };
        // Black and white; one black pixel, and then two white ones.
        let mut gif = b"GIF89a\x02\0\x01\0\x80\0\0\0\0\0\xff\xff\xff".to_vec();
        gif.extend(b",\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0");
        gif.extend(b",\0\0\0\0\x02\0\x01\0\0\x02\x02\x4c\x0a\0;");
        assert_eq!(read(&gif, first, 0).unwrap(), (1, 1, vec![0, 0, 0, 255]));
        assert_eq!(read(&gif, load, 0).unwrap(), (2, 1, vec![255; 4]), "the largest one");
        assert_eq!(read(&claims(300, 200), first, 30).map(|p| (p.0, p.1)).unwrap(), (30, 20));
        assert!(read(&claims(34_000, 32_000), first, 30).is_err(), "it would be small in the end, but not on the way");
        assert!(read(b"no picture", first, 30).is_err());
        let _ = std::fs::remove_file(&at);
    }
    #[test]
    fn colours_keep_their_meaning() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let f = wic().unwrap();
            let c = f.CreateColorContext().unwrap();
            c.InitializeFromFilename(w!(r"C:\Windows\System32\spool\drivers\color\sRGB Color Space Profile.icm")).unwrap();
            for png in [true, false] {
                let at = std::env::temp_dir().join(format!("smooth-{}-{png}", std::process::id()));
                encode_file(&f, &at, &Pixels { w: 2, h: 2, bgra: vec![255; 16] }, png, Some(c.clone())).unwrap();
                let found = profile(&f, &largest(&open(&f, &at.to_string_lossy()).unwrap()).unwrap());
                let _ = std::fs::remove_file(at);
                assert!(found.is_some());
            }
        }
    }
    #[test]
    fn black_icons_turn_light_and_others_stay() {
        let icon = |v: &[[u8; 4]]| Pixels { w: v.len() as u32, h: 1, bgra: v.concat() };
        let (black, red, white, clear) = ([0, 0, 0, 255], [0, 0, 255, 255], [255; 4], [0; 4]);
        let lit = for_dark(&icon(&[black, black, black, red, clear, clear, [0, 0, 0, 100], [20, 20, 20, 255]])).unwrap();
        assert_eq!(lit.bgra.as_chunks::<4>().0, [white, white, white, red, clear, clear, [100; 4], [235, 235, 235, 255]]);
        assert!(for_dark(&icon(&[black, black, white])).is_none(), "a white drawing on black");
        assert!(for_dark(&icon(&[red, [255, 120, 0, 255], black])).is_none());
        assert!(for_dark(&icon(&[black, black, black, red])).is_none(), "a coloured drawing on a black tile");
        assert!(for_dark(&icon(&[clear, clear])).is_none() && for_dark(&icon(&[])).is_none());
    }
    #[test]
    fn white_icons_turn_dark_and_others_stay() {
        let icon = |v: &[[u8; 4]]| Pixels { w: v.len() as u32, h: 1, bgra: v.concat() };
        let (black, red, white, clear) = ([0, 0, 0, 255], [0, 0, 255, 255], [255; 4], [0; 4]);
        let dim = for_light(&icon(&[white, white, white, red, clear, clear, [100; 4], [235, 235, 235, 255]])).unwrap();
        assert_eq!(dim.bgra.as_chunks::<4>().0, [black, black, black, red, clear, clear, [0, 0, 0, 100], [20, 20, 20, 255]]);
        assert!(for_light(&icon(&[white, white, black])).is_none(), "a black drawing on white");
        assert!(for_light(&icon(&[red, [255, 120, 0, 255], white])).is_none());
        assert!(for_light(&icon(&[white, white, white, red])).is_none(), "a coloured drawing on a white tile");
        assert!(for_light(&icon(&[clear, clear])).is_none() && for_light(&icon(&[])).is_none());
        // A filled white rounded-square tile with a coloured centre stays untouched.
        let mut tile = Pixels { w: 16, h: 16, bgra: vec![0; 16 * 16 * 4] };
        for y in 1..15 {
            for x in 1..15 {
                let c = if (6..10).contains(&x) && (6..10).contains(&y) { [244, 133, 66, 255] } else { [250, 250, 250, 255] };
                tile.bgra[(y * 16 + x) * 4..][..4].copy_from_slice(&c);
            }
        }
        assert!(for_light(&tile).is_none(), "a white app tile with a coloured logo");
    }
    #[test]
    fn blur_keeps_brightness() {
        let mut p = Pixels { w: 40, h: 20, bgra: vec![100; 40 * 20 * 4] };
        p.blur(6);
        assert!(p.bgra.iter().all(|v| *v == 100));
        assert_eq!(p.shrink(4, 4).bgra, vec![100; 64]);
    }
}
