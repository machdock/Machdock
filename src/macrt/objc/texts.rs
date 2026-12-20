//! Text encodings (through the code pages of Windows), decimal numbers of Foundation and a few CF functions around text.

use super::foundation::{self, nsstr, num_ar, str_ar, Num};
use super::found2::{self, any, set_any};
use super::*;
use windows_sys::Win32::Globalization::{MultiByteToWideChar, WideCharToMultiByte};

/// NSStringEncoding, CFStringEncoding, code page, IANA name, shown name.
const ENCODINGS: &[(u64, u32, u32, &str, &str)] = &[
    (4, 0x0800_0100, 65001, "utf-8", "Unicode (UTF-8)"),
    (10, 0x0100, 1200, "utf-16", "Unicode (UTF-16)"),
    (0x9000_0100, 0x1000_0100, 1201, "utf-16be", "Unicode (UTF-16 Big-Endian)"),
    (0x9400_0100, 0x1400_0100, 1200, "utf-16le", "Unicode (UTF-16 Little-Endian)"),
    (0x8C00_0100, 0x0C00_0100, 12000, "utf-32", "Unicode (UTF-32)"),
    (0x9800_0100, 0x1800_0100, 12001, "utf-32be", "Unicode (UTF-32 Big-Endian)"),
    (0x9C00_0100, 0x1C00_0100, 12000, "utf-32le", "Unicode (UTF-32 Little-Endian)"),
    (1, 0x0600, 20127, "us-ascii", "Westlich (ASCII)"),
    (5, 0x0201, 28591, "iso-8859-1", "Westlich (ISO Latin 1)"),
    (9, 0x0202, 28592, "iso-8859-2", "Mitteleuropäisch (ISO Latin 2)"),
    (0x8000_0203, 0x0203, 28593, "iso-8859-3", "Westlich (ISO Latin 3)"),
    (0x8000_0204, 0x0204, 28594, "iso-8859-4", "Mitteleuropäisch (ISO Latin 4)"),
    (0x8000_0205, 0x0205, 28595, "iso-8859-5", "Kyrillisch (ISO 8859-5)"),
    (0x8000_0206, 0x0206, 28596, "iso-8859-6", "Arabisch (ISO 8859-6)"),
    (0x8000_0207, 0x0207, 28597, "iso-8859-7", "Griechisch (ISO 8859-7)"),
    (0x8000_0208, 0x0208, 28598, "iso-8859-8", "Hebräisch (ISO 8859-8)"),
    (0x8000_0209, 0x0209, 28599, "iso-8859-9", "Türkisch (ISO Latin 5)"),
    (0x8000_020D, 0x020D, 28603, "iso-8859-13", "Baltisch (ISO Latin 7)"),
    (0x8000_020F, 0x020F, 28605, "iso-8859-15", "Westlich (ISO Latin 9)"),
    (12, 0x0500, 1252, "windows-1252", "Westlich (Windows Latin 1)"),
    (15, 0x0501, 1250, "windows-1250", "Mitteleuropäisch (Windows Latin 2)"),
    (11, 0x0502, 1251, "windows-1251", "Kyrillisch (Windows)"),
    (13, 0x0503, 1253, "windows-1253", "Griechisch (Windows)"),
    (14, 0x0504, 1254, "windows-1254", "Türkisch (Windows Latin 5)"),
    (0x8000_0505, 0x0505, 1255, "windows-1255", "Hebräisch (Windows)"),
    (0x8000_0506, 0x0506, 1256, "windows-1256", "Arabisch (Windows)"),
    (0x8000_0507, 0x0507, 1257, "windows-1257", "Baltisch (Windows)"),
    (0x8000_0508, 0x0508, 1258, "windows-1258", "Vietnamesisch (Windows)"),
    (30, 0x0000, 10000, "macintosh", "Westlich (Mac OS Roman)"),
    (0x8000_0007, 0x0007, 10007, "x-mac-cyrillic", "Kyrillisch (Mac OS)"),
    (0x8000_001D, 0x001D, 10029, "x-mac-centraleurroman", "Mitteleuropäisch (Mac OS)"),
    (3, 0x0920, 20932, "euc-jp", "Japanisch (EUC)"),
    (8, 0x0420, 932, "shift_jis", "Japanisch (Windows, DOS)"),
    (0x8000_0A01, 0x0A01, 932, "shift_jis", "Japanisch (Shift JIS)"),
    (21, 0x0820, 50220, "iso-2022-jp", "Japanisch (ISO 2022-JP)"),
    (0x8000_0632, 0x0632, 54936, "gb18030", "Chinesisch (GB 18030)"),
    (0x8000_0421, 0x0421, 936, "gbk", "Chinesisch vereinfacht (Windows, DOS)"),
    (0x8000_0930, 0x0930, 51936, "gb2312", "Chinesisch vereinfacht (GB 2312)"),
    (0x8000_0A03, 0x0A03, 950, "big5", "Chinesisch traditionell (Big 5)"),
    (0x8000_0423, 0x0423, 950, "big5", "Chinesisch traditionell (Windows, DOS)"),
    (0x8000_0940, 0x0940, 51949, "euc-kr", "Koreanisch (EUC)"),
    (0x8000_0422, 0x0422, 949, "ks_c_5601-1987", "Koreanisch (Windows, DOS)"),
    (0x8000_041D, 0x041D, 874, "windows-874", "Thailändisch (Windows, DOS)"),
    (0x8000_0A02, 0x0A02, 20866, "koi8-r", "Kyrillisch (KOI8-R)"),
    (0x8000_0400, 0x0400, 437, "cp437", "Lateinisch-US (DOS)"),
    (0x8000_0410, 0x0410, 850, "cp850", "Westlich (DOS Latin 1)"),
];
fn page(enc: u64) -> Option<u32> {
    ENCODINGS.iter().find(|e| e.0 == enc).map(|e| e.2).filter(|p| !matches!(p, 65001 | 1200 | 1201 | 12000 | 12001))
}
/// Text in one of the 8-bit or East Asian encodings; None for the others.
pub fn decode(b: &[u8], enc: u64) -> Option<Option<String>> {
    if matches!(enc, 0x8C00_0100 | 0x9800_0100 | 0x9C00_0100) {
        let big = enc == 0x9800_0100 || b.starts_with(&[0, 0, 0xFE, 0xFF]);
        return Some(b.as_chunks::<4>().0.iter().map(|c| char::from_u32(if big { u32::from_be_bytes(*c) } else { u32::from_le_bytes(*c) })).filter(|c| *c != Some('\u{FEFF}')).collect());
    }
    let p = page(enc)?;
    if b.is_empty() {
        return Some(Some(String::new()));
    }
    let strict = if p == 50220 || p == 54936 { 0 } else { 8 };
    // SAFETY: lengths match the buffers.
    unsafe {
        let n = MultiByteToWideChar(p, strict, b.as_ptr(), b.len() as i32, std::ptr::null_mut(), 0);
        if n <= 0 {
            return Some(None);
        }
        let mut w = vec![0u16; n as usize];
        MultiByteToWideChar(p, strict, b.as_ptr(), b.len() as i32, w.as_mut_ptr(), n);
        Some(String::from_utf16(&w).ok())
    }
}
pub fn encode(s: &str, enc: u64, lossy: bool) -> Option<Option<Vec<u8>>> {
    if matches!(enc, 0x8C00_0100 | 0x9800_0100 | 0x9C00_0100) {
        return Some(Some(s.chars().flat_map(|c| if enc == 0x9800_0100 { (c as u32).to_be_bytes() } else { (c as u32).to_le_bytes() }).collect()));
    }
    let p = page(enc)?;
    if s.is_empty() {
        return Some(Some(Vec::new()));
    }
    let w: Vec<u16> = s.encode_utf16().collect();
    let mut bad = 0i32;
    let plain = p == 50220 || p == 54936;
    let used = if plain { std::ptr::null_mut() } else { &raw mut bad };
    // SAFETY: lengths match the buffers; WC_NO_BEST_FIT_CHARS is not allowed for the two plain ones.
    unsafe {
        let f = if plain { 0 } else { 0x400 };
        let n = WideCharToMultiByte(p, f, w.as_ptr(), w.len() as i32, std::ptr::null_mut(), 0, std::ptr::null(), used);
        if n <= 0 || bad != 0 && !lossy {
            return Some(None);
        }
        let mut b = vec![0u8; n as usize];
        WideCharToMultiByte(p, f, w.as_ptr(), w.len() as i32, b.as_mut_ptr(), n, std::ptr::null(), used);
        Some(Some(b))
    }
}
extern "sysv64" fn s_available(_c: usize, _s: Sel) -> *const u64 {
    static ALL: std::sync::OnceLock<Vec<u64>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| ENCODINGS.iter().map(|e| e.0).chain([0]).collect()).as_ptr()
}
extern "sysv64" fn s_enc_name(_c: usize, _s: Sel, enc: u64) -> Id {
    str_ar(ENCODINGS.iter().find(|e| e.0 == enc).map_or("", |e| e.4))
}
extern "sysv64" fn s_can(o: Id, _s: Sel, enc: u64) -> i8 {
    let t = nsstr(o);
    match encode(&t, enc, false) {
        Some(r) => r.is_some() as i8,
        None => 1,
    }
}
extern "sysv64" fn s_utf8(_c: usize, _s: Sel) -> u64 {
    4
}
const NO_CF: u32 = u32::MAX;
extern "sysv64" fn cf_to_ns(e: u32) -> u64 {
    ENCODINGS.iter().find(|x| x.1 == e).map_or(0x8000_0000 | e as u64, |x| x.0)
}
extern "sysv64" fn cf_from_ns(e: u64) -> u32 {
    ENCODINGS.iter().find(|x| x.0 == e).map_or(if e & 0x8000_0000 != 0 { e as u32 & 0x7FFF_FFFF } else { NO_CF }, |x| x.1)
}
extern "sysv64" fn cf_to_iana(e: u32) -> Id {
    ENCODINGS.iter().find(|x| x.1 == e).map_or(0, |x| immortal(x.3))
}
extern "sysv64" fn cf_from_iana(n: Id) -> u32 {
    let n = nsstr(n).to_lowercase();
    let n = match n.as_str() {
        "utf8" => "utf-8",
        "latin1" | "iso8859-1" | "iso_8859-1" => "iso-8859-1",
        "ascii" => "us-ascii",
        "cp932" | "sjis" | "x-sjis" | "shift-jis" => "shift_jis",
        "cp1252" => "windows-1252",
        n => n,
    };
    ENCODINGS.iter().find(|x| x.3 == n).map_or(NO_CF, |x| x.1)
}
extern "sysv64" fn cf_name(e: u32) -> Id {
    ENCODINGS.iter().find(|x| x.1 == e).map_or(0, |x| immortal(x.4))
}
extern "sysv64" fn cf_has(e: u32) -> u8 {
    ENCODINGS.iter().any(|x| x.1 == e) as u8
}
extern "sysv64" fn cf_all() -> *const u32 {
    static ALL: std::sync::OnceLock<Vec<u32>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| ENCODINGS.iter().map(|e| e.1).chain([NO_CF]).collect()).as_ptr()
}
fn immortal(s: &str) -> Id {
    found2::shared(sysfw::leak(format!("text:{s}")), || foundation::new_string(s))
}
extern "sysv64" fn cf_path_max(s: Id) -> i64 {
    nsstr(s).len() as i64 * 3 + 1
}
extern "sysv64" fn cf_path(s: Id, out: *mut u8, max: i64) -> u8 {
    let t = nsstr(s);
    if out.is_null() || t.len() as i64 >= max {
        return 0;
    }
    // SAFETY: the guest's buffer holds `max` bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(t.as_ptr(), out, t.len());
        out.add(t.len()).write(0);
    }
    1
}
extern "sysv64" fn cf_describe(o: Id) -> Id {
    if o == 0 { 0 } else { retain(send0(o, sel!("description"))) }
}
extern "sysv64" fn cf_err_code(o: Id) -> i64 {
    send0(o, sel!("code")) as i64
}
extern "sysv64" fn cf_err_domain(o: Id) -> Id {
    send0(o, sel!("domain"))
}
extern "sysv64" fn cf_err_info(o: Id) -> Id {
    retain(send0(o, sel!("userInfo")))
}
extern "sysv64" fn range_text(r: Range) -> Id {
    str_ar(&format!("{{{}, {}}}", r.0, r.1))
}
extern "sysv64" fn range_from(s: Id) -> Range {
    let t = nsstr(s);
    let mut n = t.split(|c: char| !c.is_ascii_digit()).filter_map(|p| p.parse().ok());
    Range(n.next().unwrap_or(0), n.next().unwrap_or(0))
}
extern "sysv64" fn range_both(a: Range, b: Range) -> Range {
    let (lo, hi) = (a.0.max(b.0), (a.0 + a.1).min(b.0 + b.1));
    if hi > lo { Range(lo, hi - lo) } else { Range(0, 0) }
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Range(u64, u64);

// ---------------------------------------------------------------- NSDecimal

/// `exponent:8 length:4 negative:1 compact:1 reserved:18`, then eight 16-bit parts of the number.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Decimal {
    head: u32,
    parts: [u16; 8],
}
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Dec {
    m: u128,
    e: i32,
    neg: bool,
    nan: bool,
}
impl Dec {
    fn read(d: &Decimal) -> Dec {
        let len = (d.head >> 8 & 15) as usize;
        let neg = d.head >> 12 & 1 != 0;
        let m = (0..len.min(8)).rev().fold(0u128, |a, i| a << 16 | d.parts[i] as u128);
        Dec { m, e: d.head as u8 as i8 as i32, neg: neg && len > 0, nan: neg && len == 0 }
    }
    fn write(mut self) -> Decimal {
        if self.nan {
            return Decimal { head: 1 << 12, ..Default::default() };
        }
        while self.e > 127 && self.m != 0 && self.m < u128::MAX / 10 {
            self.m *= 10;
            self.e -= 1;
        }
        while self.e < -128 {
            self.m /= 10;
            self.e += 1;
        }
        self = self.compact();
        let mut d = Decimal::default();
        let mut len = 0;
        for i in 0..8 {
            d.parts[i] = (self.m >> (16 * i)) as u16;
            if d.parts[i] != 0 {
                len = i as u32 + 1;
            }
        }
        d.head = (self.e as i8 as u8) as u32 | len << 8 | ((self.neg && len > 0) as u32) << 12 | 1 << 13;
        d
    }
    fn compact(mut self) -> Dec {
        if self.m == 0 {
            return Dec { e: 0, neg: false, ..self };
        }
        while self.m.is_multiple_of(10) && self.e < 127 {
            self.m /= 10;
            self.e += 1;
        }
        self
    }
    fn align(mut self, mut o: Dec) -> (Dec, Dec) {
        while self.e != o.e {
            let (hi, lo) = if self.e > o.e { (&mut self, &mut o) } else { (&mut o, &mut self) };
            if hi.m <= u128::MAX / 20 {
                hi.m *= 10;
                hi.e -= 1;
            } else {
                lo.m = (lo.m + 5) / 10;
                lo.e += 1;
            }
        }
        (self, o)
    }
    fn add(self, o: Dec) -> Dec {
        let (a, b) = self.align(o);
        let nan = self.nan || o.nan;
        if a.neg == b.neg {
            return match a.m.checked_add(b.m) {
                Some(m) => Dec { m, nan, ..a },
                None => Dec { m: a.m / 10 + b.m / 10, e: a.e + 1, neg: a.neg, nan },
            };
        }
        if a.m >= b.m { Dec { m: a.m - b.m, nan, ..a } } else { Dec { m: b.m - a.m, nan, ..b } }
    }
    fn mul(self, o: Dec) -> Dec {
        let (mut a, mut b) = (self.compact(), o.compact());
        let neg = a.neg != b.neg;
        while a.m.checked_mul(b.m).is_none() {
            let x = if a.m > b.m { &mut a } else { &mut b };
            x.m = (x.m + 5) / 10;
            x.e += 1;
        }
        Dec { m: a.m * b.m, e: a.e + b.e, neg, nan: self.nan || o.nan }
    }
    fn div(self, o: Dec) -> Dec {
        if o.m == 0 || self.nan || o.nan {
            return Dec { nan: true, ..Default::default() };
        }
        let (a, b) = (self.compact(), o.compact());
        let (mut q, mut r, mut e) = (a.m / b.m, a.m % b.m, a.e - b.e);
        while r != 0 && q <= u128::MAX / 10 - 10 && r <= u128::MAX / 10 {
            r *= 10;
            q = q * 10 + r / b.m;
            r %= b.m;
            e -= 1;
        }
        Dec { m: q, e, neg: a.neg != b.neg, nan: false }
    }
    /// Rounds to `scale` digits after the point (mode: 0 plain, 1 down, 2 up, 3 bankers).
    fn round(mut self, scale: i32, mode: u64) -> Dec {
        if self.nan || -self.e <= scale {
            return self;
        }
        let drop = (-self.e - scale).min(38) as u32;
        let unit = 10u128.pow(drop);
        let (q, r) = (self.m / unit, self.m % unit);
        let half = unit / 2;
        let up = match mode {
            1 => self.neg && r > 0,
            2 => !self.neg && r > 0,
            3 => r > half || r == half && q % 2 == 1,
            _ => r >= half,
        };
        self.m = q + up as u128;
        self.e += drop as i32;
        self.compact()
    }
    fn order(self, o: Dec) -> i64 {
        let d = self.add(Dec { neg: !o.neg, ..o });
        if d.m == 0 { 0 } else if d.neg { -1 } else { 1 }
    }
    fn f(self) -> f64 {
        if self.nan { f64::NAN } else { self.text(".").parse().unwrap_or(0.0) }
    }
    fn text(self, point: &str) -> String {
        if self.nan {
            return "NaN".into();
        }
        let mut s = self.m.to_string();
        if self.e > 0 && self.m != 0 {
            s.push_str(&"0".repeat(self.e as usize));
        } else if self.e < 0 {
            let n = -self.e as usize;
            while s.len() <= n {
                s.insert(0, '0');
            }
            s.insert_str(s.len() - n, point);
        }
        if self.neg { format!("-{s}") } else { s }
    }
    fn parse(t: &str) -> Dec {
        let t = t.trim();
        let (neg, t) = (t.starts_with('-'), t.trim_start_matches(['-', '+']));
        let (t, exp) = t.split_once(['e', 'E']).map_or((t, 0), |(a, b)| (a, b.parse::<i32>().unwrap_or(0)));
        let (i, f) = t.split_once(['.', ',']).unwrap_or((t, ""));
        if i.is_empty() && f.is_empty() || !i.chars().chain(f.chars()).all(|c| c.is_ascii_digit()) {
            return Dec { nan: true, ..Default::default() };
        }
        let mut d = Dec { neg, e: exp, ..Default::default() };
        for c in i.bytes() {
            match d.m.checked_mul(10).and_then(|m| m.checked_add((c - b'0') as u128)) {
                Some(m) => d.m = m,
                None => d.e += 1,
            }
        }
        for c in f.bytes() {
            if let Some(m) = d.m.checked_mul(10).and_then(|m| m.checked_add((c - b'0') as u128)) {
                d.m = m;
                d.e -= 1;
            }
        }
        d
    }
}
fn rd(p: *const Decimal) -> Dec {
    // SAFETY: NSDecimal of the guest.
    if p.is_null() { Dec::default() } else { Dec::read(&unsafe { p.read_unaligned() }) }
}
fn wr(p: *mut Decimal, d: Dec) -> u64 {
    if !p.is_null() {
        // SAFETY: as above.
        unsafe { p.write_unaligned(d.write()) };
    }
    0
}
extern "sysv64" fn de_add(r: *mut Decimal, a: *const Decimal, b: *const Decimal, _m: u64) -> u64 {
    wr(r, rd(a).add(rd(b)))
}
extern "sysv64" fn de_sub(r: *mut Decimal, a: *const Decimal, b: *const Decimal, _m: u64) -> u64 {
    let b = rd(b);
    wr(r, rd(a).add(Dec { neg: !b.neg, ..b }))
}
extern "sysv64" fn de_mul(r: *mut Decimal, a: *const Decimal, b: *const Decimal, _m: u64) -> u64 {
    wr(r, rd(a).mul(rd(b)))
}
extern "sysv64" fn de_div(r: *mut Decimal, a: *const Decimal, b: *const Decimal, _m: u64) -> u64 {
    let b = rd(b);
    wr(r, rd(a).div(b));
    if b.m == 0 { 4 } else { 0 }
}
extern "sysv64" fn de_pow(r: *mut Decimal, a: *const Decimal, n: u64, _m: u64) -> u64 {
    let a = rd(a);
    wr(r, (0..n.min(10_000)).fold(Dec { m: 1, ..Default::default() }, |x, _| x.mul(a)))
}
extern "sysv64" fn de_shift(r: *mut Decimal, a: *const Decimal, p: i16, _m: u64) -> u64 {
    let mut a = rd(a);
    a.e += p as i32;
    wr(r, a)
}
extern "sysv64" fn de_round(r: *mut Decimal, a: *const Decimal, scale: i64, mode: u64) {
    wr(r, rd(a).round(scale.clamp(-200, 200) as i32, mode));
}
extern "sysv64" fn de_cmp(a: *const Decimal, b: *const Decimal) -> i64 {
    rd(a).order(rd(b))
}
extern "sysv64" fn de_compact(a: *mut Decimal) {
    wr(a, rd(a));
}
extern "sysv64" fn de_copy(r: *mut Decimal, a: *const Decimal) {
    wr(r, rd(a));
}
extern "sysv64" fn de_string(a: *const Decimal, locale: Id) -> Id {
    let point = if locale == 0 { ".".to_string() } else { nsstr(send0(locale, sel!("decimalSeparator"))) };
    str_ar(&rd(a).text(if point.is_empty() { "." } else { &point }))
}

// NSDecimalNumber: a number object that also carries the exact value.
struct Exact(Dec);
fn exact(o: Id) -> Dec {
    any(o, |x: &mut Exact| x.0).unwrap_or_else(|| match foundation::num_of(o) {
        Some(Num::I(i)) => Dec { m: i.unsigned_abs() as u128, neg: i < 0, ..Default::default() },
        Some(Num::U(i)) => Dec { m: i as u128, ..Default::default() },
        Some(n) => Dec::parse(&n.f().to_string()),
        None => Dec { nan: true, ..Default::default() },
    })
}
fn dn(d: Dec) -> Id {
    let o = ar(create_instance(host_class("NSDecimalNumber"), 0));
    set_any(o, Exact(d));
    o
}
extern "sysv64" fn dn_init(o: Id, _s: Sel, d: Decimal) -> Id {
    set_any(o, Exact(Dec::read(&d)));
    o
}
extern "sysv64" fn dn_init_str(o: Id, _s: Sel, t: Id) -> Id {
    let d = Dec::parse(&nsstr(t));
    set_any(o, Exact(d));
    o
}
extern "sysv64" fn dn_init_f(o: Id, _s: Sel, v: f64) -> Id {
    set_any(o, Exact(Dec::parse(&v.to_string())));
    o
}
extern "sysv64" fn dn_init_parts(o: Id, _s: Sel, m: u64, e: i16, neg: u64) -> Id {
    set_any(o, Exact(Dec { m: m as u128, e: e as i32, neg: neg & 0xFF != 0, nan: false }));
    o
}
extern "sysv64" fn dn_with_str(_c: usize, _s: Sel, t: Id) -> Id {
    dn(Dec::parse(&nsstr(t)))
}
extern "sysv64" fn dn_with(_c: usize, _s: Sel, d: Decimal) -> Id {
    dn(Dec::read(&d))
}
extern "sysv64" fn dn_with_parts(_c: usize, _s: Sel, m: u64, e: i16, neg: u64) -> Id {
    dn(Dec { m: m as u128, e: e as i32, neg: neg & 0xFF != 0, nan: false })
}
extern "sysv64" fn dn_zero(_c: usize, _s: Sel) -> Id {
    dn(Dec::default())
}
extern "sysv64" fn dn_one(_c: usize, _s: Sel) -> Id {
    dn(Dec { m: 1, ..Default::default() })
}
extern "sysv64" fn dn_nan(_c: usize, _s: Sel) -> Id {
    dn(Dec { nan: true, ..Default::default() })
}
extern "sysv64" fn dn_value(o: Id, _s: Sel) -> Decimal {
    exact(o).write()
}
extern "sysv64" fn dn_f(o: Id, _s: Sel) -> f64 {
    exact(o).f()
}
extern "sysv64" fn dn_f32(o: Id, _s: Sel) -> f32 {
    exact(o).f() as f32
}
extern "sysv64" fn dn_i(o: Id, _s: Sel) -> i64 {
    exact(o).round(0, 1).f() as i64
}
extern "sysv64" fn dn_text(o: Id, _s: Sel) -> Id {
    str_ar(&exact(o).text("."))
}
extern "sysv64" fn dn_text_l(o: Id, _s: Sel, _l: Id) -> Id {
    str_ar(&exact(o).text("."))
}
extern "sysv64" fn dn_add(o: Id, _s: Sel, x: Id) -> Id {
    dn(exact(o).add(exact(x)))
}
extern "sysv64" fn dn_sub(o: Id, _s: Sel, x: Id) -> Id {
    let b = exact(x);
    dn(exact(o).add(Dec { neg: !b.neg, ..b }))
}
extern "sysv64" fn dn_mul(o: Id, _s: Sel, x: Id) -> Id {
    dn(exact(o).mul(exact(x)))
}
extern "sysv64" fn dn_div(o: Id, _s: Sel, x: Id) -> Id {
    dn(exact(o).div(exact(x)))
}
extern "sysv64" fn dn_cmp(o: Id, _s: Sel, x: Id) -> i64 {
    exact(o).order(exact(x))
}
extern "sysv64" fn dn_eq(o: Id, _s: Sel, x: Id) -> i8 {
    (x != 0 && foundation::num_of(x).is_some() | any(x, |_: &mut Exact| ()).is_some() && exact(o).order(exact(x)) == 0) as i8
}
extern "sysv64" fn dn_hash(o: Id, _s: Sel) -> u64 {
    exact(o).f().to_bits()
}
extern "sysv64" fn dn_type(_o: Id, _s: Sel) -> *const u8 {
    c"d".as_ptr() as *const u8
}
extern "sysv64" fn dn_round(o: Id, _s: Sel, _handler: Id) -> Id {
    dn(exact(o).round(0, 0))
}
extern "sysv64" fn n_decimal(o: Id, _s: Sel) -> Decimal {
    exact(o).write()
}
extern "sysv64" fn n_u16(_c: usize, _s: Sel, v: u16) -> Id {
    num_ar(Num::I(v as i64))
}

pub fn symbol(name: &str) -> Option<usize> {
    macro_rules! t {
        ($($n:literal => $f:expr),* $(,)?) => { match name { $($n => Some(crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize)),)* _ => None } };
    }
    t! {
        "CFStringConvertEncodingToNSStringEncoding" => cf_to_ns, "CFStringConvertNSStringEncodingToEncoding" => cf_from_ns,
        "CFStringConvertEncodingToIANACharSetName" => cf_to_iana, "CFStringConvertIANACharSetNameToEncoding" => cf_from_iana,
        "CFStringGetNameOfEncoding" => cf_name, "CFStringIsEncodingAvailable" => cf_has, "CFStringGetListOfAvailableEncodings" => cf_all,
        "CFStringGetMaximumSizeOfFileSystemRepresentation" => cf_path_max, "CFStringGetFileSystemRepresentation" => cf_path,
        "CFCopyDescription" => cf_describe, "CFErrorGetCode" => cf_err_code, "CFErrorGetDomain" => cf_err_domain, "CFErrorCopyUserInfo" => cf_err_info,
        "NSStringFromRange" => range_text, "NSRangeFromString" => range_from, "NSIntersectionRange" => range_both,
        "NSDecimalAdd" => de_add, "NSDecimalSubtract" => de_sub, "NSDecimalMultiply" => de_mul, "NSDecimalDivide" => de_div, "NSDecimalPower" => de_pow,
        "NSDecimalMultiplyByPowerOf10" => de_shift, "NSDecimalRound" => de_round, "NSDecimalCompare" => de_cmp, "NSDecimalCompact" => de_compact,
        "NSDecimalCopy" => de_copy, "NSDecimalString" => de_string,
    }
}
pub fn extend(defs: &mut Vec<ClassDef>) {
    use super::appkit::more::add;
    macro_rules! l {
        ($($n:literal => $f:expr),* $(,)?) => { &[$(($n, crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize))),*] };
    }
    add(defs, "NSString", "NSObject", l! { "availableStringEncodings" => s_available, "localizedNameOfStringEncoding:" => s_enc_name, "defaultCStringEncoding" => s_utf8 },
        l! { "canBeConvertedToEncoding:" => s_can });
    add(defs, "NSNumber", "NSValue", l! { "numberWithUnsignedShort:" => n_u16 }, l! { "decimalValue" => n_decimal });
    add(defs, "NSDecimalNumber", "NSNumber", l! {
        "decimalNumberWithString:" => dn_with_str, "decimalNumberWithDecimal:" => dn_with, "decimalNumberWithMantissa:exponent:isNegative:" => dn_with_parts,
        "zero" => dn_zero, "one" => dn_one, "notANumber" => dn_nan,
    }, l! {
        "initWithDecimal:" => dn_init, "initWithString:" => dn_init_str, "initWithDouble:" => dn_init_f, "initWithMantissa:exponent:isNegative:" => dn_init_parts,
        "decimalValue" => dn_value, "doubleValue" => dn_f, "floatValue" => dn_f32, "integerValue" => dn_i, "longLongValue" => dn_i, "intValue" => dn_i, "boolValue" => dn_i,
        "unsignedIntegerValue" => dn_i, "unsignedLongLongValue" => dn_i,
        "stringValue" => dn_text, "description" => dn_text, "descriptionWithLocale:" => dn_text_l, "decimalNumberByAdding:" => dn_add, "decimalNumberBySubtracting:" => dn_sub,
        "decimalNumberByMultiplyingBy:" => dn_mul, "decimalNumberByDividingBy:" => dn_div, "compare:" => dn_cmp, "isEqual:" => dn_eq, "isEqualToNumber:" => dn_eq, "hash" => dn_hash,
        "objCType" => dn_type, "decimalNumberByRoundingAccordingToBehavior:" => dn_round,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimals_are_exact() {
        let (a, b) = (Dec::parse("0.1"), Dec::parse("0.2"));
        assert_eq!(a.add(b).compact().text("."), "0.3");
        assert_eq!(Dec::parse("-12.5").mul(Dec::parse("4")).compact().text("."), "-50");
        assert_eq!(Dec::parse("1").div(Dec::parse("8")).text("."), "0.125");
        assert_eq!(Dec::parse("2.345").round(2, 0).text("."), "2.35");
        let w = Dec::parse("-1234.5678").write();
        assert_eq!(Dec::read(&w).text("."), "-1234.5678");
        assert_eq!(a.order(b), -1);
    }
    #[test]
    fn code_pages_go_both_ways() {
        assert_eq!(encode("Grüße", 12, false).unwrap().unwrap(), b"Gr\xFC\xDFe");
        assert_eq!(decode(b"\x83e\x83X\x83g", 8).unwrap().unwrap(), "テスト");
        assert!(encode("テ", 12, false).unwrap().is_none());
    }
}
