//! Writing a ZIP archive. The `tar` that comes with Windows can do it too, but it crashes on a name in Japanese.
use crate::date::Date;
use std::io::{Error, Read, Result, Seek, SeekFrom, Write};

pub struct Zip<W: Write + Seek> {
    out: W,
    at: u64,
    files: Vec<Entry>,
}
struct Entry {
    name: String,
    /// Date and time as DOS had them.
    time: u32,
    folder: bool,
    /// With room for a size beyond 4 GB.
    large: bool,
    crc: u32,
    packed: u64,
    size: u64,
    at: u64,
}

/// Names are UTF-8.
const UTF8: u16 = 1 << 11;
const FULL: u32 = u32::MAX;
/// How much is packed at once.
const CHUNK: usize = 1 << 20;
/// How much of that shows whether packing is worth it.
const SAMPLE: usize = 1 << 15;

impl<W: Write + Seek> Zip<W> {
    /// `out` is empty.
    pub fn new(out: W) -> Zip<W> {
        Zip { out, at: 0, files: vec![] }
    }
    /// `time` is local, in seconds. Folders in a name are separated by `/`.
    pub fn folder(&mut self, name: &str, time: i64) -> Result<()> {
        let name = format!("{name}/");
        fits(&name)?;
        let e = Entry { name, time: dos(time), folder: true, large: false, crc: 0, packed: 0, size: 0, at: self.at };
        self.write(&e.head())?;
        self.files.push(e);
        Ok(())
    }
    /// `size` is what to expect; it may turn out different.
    pub fn file(&mut self, name: &str, time: i64, size: u64, from: &mut impl Read) -> Result<()> {
        fits(name)?;
        let mut e = Entry { name: name.into(), time: dos(time), folder: false, large: size > 0xf000_0000, crc: 0, packed: 0, size: 0, at: self.at };
        self.write(&e.head())?;
        let start = self.at;
        let (mut bits, mut crc, mut chunk) = (Bits::default(), FULL, Vec::with_capacity(CHUNK));
        loop {
            chunk.clear();
            from.by_ref().take(CHUNK as u64).read_to_end(&mut chunk)?;
            if chunk.is_empty() {
                break;
            }
            e.size += chunk.len() as u64;
            crc = chunk.iter().fold(crc, |c, b| CRC[((c ^ *b as u32) & 255) as usize] ^ (c >> 8));
            bits.block(&chunk);
            self.write(&bits.out)?;
            bits.out.clear();
        }
        bits.end();
        self.write(&bits.out)?;
        (e.crc, e.packed) = (!crc, self.at - start);
        if !e.large && e.size.max(e.packed) >= FULL as u64 {
            // It grew while it was read. What Windows says for a file that is too large.
            return Err(Error::from_raw_os_error(223));
        }
        // Now that they are known, the sizes go where there was room for them.
        self.out.seek(SeekFrom::Start(e.at))?;
        self.out.write_all(&e.head())?;
        self.out.seek(SeekFrom::Start(self.at))?;
        self.files.push(e);
        Ok(())
    }
    /// The list of everything, without which it is not an archive.
    pub fn end(mut self) -> Result<W> {
        let (start, n) = (self.at, self.files.len());
        for e in std::mem::take(&mut self.files) {
            self.write(&e.listed())?;
        }
        let (size, end) = (self.at - start, self.at);
        let mut b = Buf::default();
        if n >= 0xffff || end >= FULL as u64 {
            b.u32(0x0606_4b50).u64(44).u16(45).u16(45).u32(0).u32(0).u64(n as u64).u64(n as u64).u64(size).u64(start);
            b.u32(0x0706_4b50).u32(0).u64(end).u32(1);
        }
        let n = n.min(0xffff) as u16;
        b.u32(0x0605_4b50).u16(0).u16(0).u16(n).u16(n).u32(low(size)).u32(low(start)).u16(0);
        self.write(&b.0)?;
        self.out.flush()?;
        Ok(self.out)
    }
    fn write(&mut self, b: &[u8]) -> Result<()> {
        self.at += b.len() as u64;
        self.out.write_all(b)
    }
}

impl Entry {
    /// In front of the file itself.
    fn head(&self) -> Vec<u8> {
        let mut b = Buf::default();
        b.u32(0x0403_4b50);
        self.facts(&mut b, self.large);
        b.u16(if self.large { 20 } else { 0 }).text(&self.name);
        if self.large {
            b.u16(1).u16(16).u64(self.size).u64(self.packed);
        }
        b.0
    }
    /// In the list at the end.
    fn listed(&self) -> Vec<u8> {
        let large = self.large || self.at >= FULL as u64;
        let mut b = Buf::default();
        b.u32(0x0201_4b50).u16(if large { 45 } else { 20 });
        self.facts(&mut b, large);
        b.u16(if large { 28 } else { 0 }).u16(0).u16(0).u16(0).u32(if self.folder { 16 } else { 0 });
        b.u32(if large { FULL } else { self.at as u32 }).text(&self.name);
        if large {
            b.u16(1).u16(24).u64(self.size).u64(self.packed).u64(self.at);
        }
        b.0
    }
    fn facts(&self, b: &mut Buf, large: bool) {
        let size = |v: u64| if large { FULL } else { v as u32 };
        b.u16(if large { 45 } else { 20 }).u16(UTF8).u16(if self.folder { 0 } else { 8 }).u32(self.time);
        b.u32(self.crc).u32(size(self.packed)).u32(size(self.size)).u16(self.name.len() as u16);
    }
}

/// There are two bytes for how long a name is.
fn fits(name: &str) -> Result<()> {
    // What Windows says for a name that is too long.
    if name.len() > 0xffff {
        Err(Error::from_raw_os_error(206))
    } else {
        Ok(())
    }
}
fn low(v: u64) -> u32 {
    v.min(FULL as u64) as u32
}
fn dos(t: i64) -> u32 {
    let (d, s) = (Date::of(t), t.rem_euclid(86400) as u32);
    let day = (d.y.clamp(1980, 2107) as u32 - 1980) << 9 | (d.m as u32) << 5 | d.d as u32;
    day << 16 | (s / 3600) << 11 | (s / 60 % 60) << 5 | (s % 60 / 2)
}
#[derive(Default)]
struct Buf(Vec<u8>);
impl Buf {
    fn text(&mut self, s: &str) -> &mut Self {
        self.0.extend(s.as_bytes());
        self
    }
    fn u16(&mut self, v: u16) -> &mut Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    fn u64(&mut self, v: u64) -> &mut Self {
        self.0.extend(v.to_le_bytes());
        self
    }
}
const CRC: [u32; 256] = {
    let (mut t, mut i) = ([0; 256], 0);
    while i < 256 {
        let (mut c, mut k) = (i as u32, 0);
        while k < 8 {
            c = if c & 1 == 1 { c >> 1 ^ 0xedb8_8320 } else { c >> 1 };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
};

// Packing: Deflate (RFC 1951) with the codes that are fixed in it.

/// What was read before and can be pointed back to.
const WINDOW: usize = 1 << 15;
const LONGEST: usize = 258;
/// How many earlier places are tried for a longer match.
const TRIES: usize = 48;
const LENGTHS: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const DISTANCES: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];

#[derive(Clone, Copy)]
enum Token {
    Byte(u8),
    /// The same as so many bytes, that far back.
    Again(u16, u16),
}

fn tokens(data: &[u8]) -> Vec<Token> {
    // The last place each three bytes were seen at, and the one before that. 0 is nowhere, so all are one higher.
    let (mut last, mut before) = (vec![0u32; WINDOW], vec![0u32; WINDOW]);
    let mut out = Vec::with_capacity(data.len() / 2);
    let mut i = 0;
    while i < data.len() {
        let (mut len, mut back) = (0, 0);
        let most = LONGEST.min(data.len() - i);
        if most >= 3 {
            let mut p = last[hash(&data[i..])] as usize;
            for _ in 0..TRIES {
                if p == 0 || i + 1 - p > WINDOW {
                    break;
                }
                let same = data[p - 1..].iter().zip(&data[i..i + most]).take_while(|(a, b)| a == b).count();
                if same > len {
                    (len, back) = (same, i + 1 - p);
                    if len == most {
                        break;
                    }
                }
                let next = before[(p - 1) % WINDOW] as usize;
                if next >= p {
                    break;
                }
                p = next;
            }
        }
        let step = if len >= 3 {
            out.push(Token::Again(len as u16, back as u16));
            len
        } else {
            out.push(Token::Byte(data[i]));
            1
        };
        for k in i..(i + step).min(data.len().saturating_sub(2)) {
            let h = hash(&data[k..]);
            before[k % WINDOW] = last[h];
            last[h] = k as u32 + 1;
        }
        i += step;
    }
    out
}
fn hash(d: &[u8]) -> usize {
    let v = u32::from_le_bytes([d[0], d[1], d[2], 0]);
    (v.wrapping_mul(0x9e37_79b1) >> 17) as usize
}
/// The code for a letter or a length, and how many bits it has.
fn code(v: u16) -> (u16, u32) {
    match v {
        0..=143 => (0x30 + v, 8),
        144..=255 => (0x190 + v - 144, 9),
        256..=279 => (v - 256, 7),
        _ => (0xc0 + v - 280, 8),
    }
}
/// Which step of a scale a value is on, how far above it, and how many bits say that.
fn step(scale: &[u16], v: u16) -> (u16, u64, u32) {
    let i = scale.partition_point(|s| *s <= v) - 1;
    let room = scale.get(i + 1).map_or(if scale.len() == 30 { 8192 } else { 1 }, |n| n - scale[i]);
    // The last length has a code of its own, although the one before it could say it too.
    let bits = if scale.len() == 29 && i == 27 { 5 } else { room.ilog2() };
    (i as u16, (v - scale[i]) as u64, bits)
}

#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    held: u64,
    n: u32,
}
impl Bits {
    fn put(&mut self, v: u64, n: u32) {
        self.held |= v << self.n;
        self.n += n;
        while self.n >= 8 {
            self.out.push(self.held as u8);
            self.held >>= 8;
            self.n -= 8;
        }
    }
    /// Codes go in from their other end.
    fn code(&mut self, (c, n): (u16, u32)) {
        self.put((c.reverse_bits() >> (16 - n)) as u64, n);
    }
    fn fill(&mut self) {
        self.put(0, (8 - self.n) % 8);
    }
    fn block(&mut self, data: &[u8]) {
        // Films and photos are packed already, and trying it on all of them would only take time.
        let head = &data[..data.len().min(SAMPLE)];
        if cost(&tokens(head)) < head.len() as u64 * 8 {
            let t = tokens(data);
            if cost(&t) < data.len() as u64 * 8 {
                return self.packed(&t);
            }
        }
        for part in data.chunks(0xffff) {
            self.put(0, 3);
            self.fill();
            self.put(part.len() as u64, 16);
            self.put(!part.len() as u64 & 0xffff, 16);
            self.out.extend(part);
        }
    }
    fn packed(&mut self, t: &[Token]) {
        self.put(0b010, 3);
        for t in t {
            match *t {
                Token::Byte(b) => self.code(code(b as u16)),
                Token::Again(len, back) => {
                    let (i, more, n) = step(&LENGTHS, len);
                    self.code(code(257 + i));
                    self.put(more, n);
                    let (i, more, n) = step(&DISTANCES, back);
                    self.code((i, 5));
                    self.put(more, n);
                }
            }
        }
        self.code(code(256));
    }
    /// An empty block that says it is the last.
    fn end(&mut self) {
        self.put(0b011, 3);
        self.code(code(256));
        self.fill();
    }
}
fn cost(t: &[Token]) -> u64 {
    let one = |t: &Token| match *t {
        Token::Byte(b) => code(b as u16).1,
        Token::Again(len, back) => {
            let (i, _, n) = step(&LENGTHS, len);
            code(257 + i).1 + n + 5 + step(&DISTANCES, back).2
        }
    };
    t.iter().map(|t| one(t) as u64).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// Unpacks what `Bits` packs.
    fn unpack(b: &[u8]) -> Vec<u8> {
        let (mut at, mut out) = (0, vec![]);
        fn bits(b: &[u8], at: &mut usize, n: u32) -> usize {
            (0..n).fold(0, |v, i| {
                let bit = b[*at / 8] >> (*at % 8) & 1;
                *at += 1;
                v | (bit as usize) << i
            })
        }
        let symbol = |at: &mut usize| {
            let mut c = 0;
            for n in 1..=9 {
                c = c << 1 | bits(b, at, 1) as u16;
                if let Some(v) = (0..288).find(|v| code(*v) == (c, n)) {
                    return v;
                }
            }
            panic!("no such code")
        };
        loop {
            let (last, kind) = (bits(b, &mut at, 1), bits(b, &mut at, 2));
            if kind == 0 {
                at = at.next_multiple_of(8);
                let n = bits(b, &mut at, 16);
                assert_eq!(bits(b, &mut at, 16), n ^ 0xffff);
                out.extend(&b[at / 8..at / 8 + n]);
                at += n * 8;
            } else {
                assert_eq!(kind, 1);
                loop {
                    match symbol(&mut at) {
                        256 => break,
                        v if v < 256 => out.push(v as u8),
                        v => {
                            let i = v as usize - 257;
                            let extra = if !(8..28).contains(&i) { 0 } else { i as u32 / 4 - 1 };
                            let len = LENGTHS[i] as usize + bits(b, &mut at, extra);
                            let d = (0..5).fold(0, |d, _| d << 1 | bits(b, &mut at, 1));
                            let back = DISTANCES[d] as usize + bits(b, &mut at, (d as u32 / 2).saturating_sub(1));
                            for _ in 0..len {
                                out.push(out[out.len() - back]);
                            }
                        }
                    }
                }
            }
            if last == 1 {
                return out;
            }
        }
    }
    fn noise(n: usize) -> Vec<u8> {
        let mut x = 1u32;
        std::iter::repeat_with(|| {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            (x >> 24) as u8
        })
        .take(n)
        .collect()
    }
    fn packed(data: &[u8]) -> Vec<u8> {
        let mut b = Bits::default();
        data.chunks(CHUNK).for_each(|c| b.block(c));
        b.end();
        b.out
    }

    #[test]
    fn what_is_packed_comes_back() {
        let text = "The harbour office opens at eight. Bring the blue folder. ".repeat(900);
        let far = [noise(WINDOW + 40), noise(WINDOW + 40), vec![7; 700]].concat();
        let few: Vec<u8> = noise(90_000).iter().map(|b| b % 7).collect();
        for data in [b"".as_slice(), b"a", b"ab", b"abc", &[0; 600], text.as_bytes(), &noise(70_000), &far, &few, &vec![9; CHUNK + 5]] {
            let p = packed(data);
            assert!(unpack(&p) == data, "{} bytes", data.len());
            assert!(p.len() <= data.len() + 5 * (data.len() / 0xffff + 1) + 3, "{} from {}", p.len(), data.len());
        }
        assert!(packed(text.as_bytes()).len() < text.len() / 50);
    }
    #[test]
    fn every_length_and_distance_has_its_code() {
        for len in 3..=258 {
            let (i, more, n) = step(&LENGTHS, len);
            assert!(LENGTHS[i as usize] + more as u16 == len && more < 1 << n);
        }
        assert_eq!(step(&LENGTHS, 258), (28, 0, 0));
        for back in 1..=32768 {
            let (i, more, n) = step(&DISTANCES, back);
            assert!(DISTANCES[i as usize] + more as u16 == back && more < 1 << n && n == (i as u32 / 2).saturating_sub(1));
        }
    }
    #[test]
    fn a_name_that_does_not_fit_is_refused() {
        let mut z = Zip::new(Cursor::new(vec![]));
        assert!(z.file(&"x".repeat(0xffff), 0, 0, &mut b"".as_slice()).is_ok());
        assert!(z.file(&"x".repeat(0x10000), 0, 0, &mut b"".as_slice()).is_err());
        assert!(z.folder(&"x".repeat(0xffff), 0).is_err());
    }
    #[test]
    fn an_archive_lists_what_is_in_it() {
        let mut z = Zip::new(Cursor::new(vec![]));
        let t = Date::new(2026, 5, 14).at(16 * 60) + 9;
        z.folder("日本", t).unwrap();
        z.file("日本/zażółć.txt", t, 3, &mut b"abc".as_slice()).unwrap();
        let b = z.end().unwrap().into_inner();
        let u32_at = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        let end = b.len() - 22;
        assert_eq!((u32_at(0), u32_at(end)), (0x0403_4b50, 0x0605_4b50));
        assert_eq!(b[end + 10], 2);
        let list = u32_at(end + 16) as usize;
        assert_eq!(u32_at(list), 0x0201_4b50);
        let name = "日本/zażółć.txt".as_bytes();
        assert!(b[list..end].windows(name.len()).any(|w| w == name));
        // The well-known check sum of "abc", in front of the file.
        assert_eq!(u32_at(30 + "日本/".len() + 14), 0x3524_41c2);
        assert_eq!(dos(t), (46 << 9 | 5 << 5 | 14) << 16 | 16 << 11 | 4);
    }
}
