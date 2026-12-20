//! printf-family formatter operating on a SysV x86_64 `va_list`.

/// SysV AMD64 `va_list` element (`__va_list_tag`).
#[repr(C)]
pub struct VaList {
    pub gp_offset: u32,
    pub fp_offset: u32,
    pub overflow: *mut u8,
    pub reg_save: *mut u8,
}

impl VaList {
    /// SAFETY: the va_list must describe the caller's real argument area.
    pub unsafe fn gp(&mut self) -> u64 {
        if self.gp_offset < 48 {
            let v = (self.reg_save.add(self.gp_offset as usize) as *const u64).read_unaligned();
            self.gp_offset += 8;
            v
        } else {
            let v = (self.overflow as *const u64).read_unaligned();
            self.overflow = self.overflow.add(8);
            v
        }
    }
    /// SAFETY: as `gp`.
    pub unsafe fn fp(&mut self) -> f64 {
        if self.fp_offset < 176 {
            let v = (self.reg_save.add(self.fp_offset as usize) as *const f64).read_unaligned();
            self.fp_offset += 16;
            v
        } else {
            let v = (self.overflow as *const f64).read_unaligned();
            self.overflow = self.overflow.add(8);
            v
        }
    }
    /// x87 `long double`: always passed in memory, 16-byte aligned.
    /// SAFETY: as `gp`.
    pub unsafe fn ld(&mut self) -> f64 {
        let a = ((self.overflow as usize) + 15) & !15;
        let p = a as *const u8;
        let mant = (p as *const u64).read_unaligned();
        let se = (p.add(8) as *const u16).read_unaligned();
        self.overflow = (a + 16) as *mut u8;
        f80_to_f64(mant, se)
    }
}

pub fn f80_to_f64(mant: u64, se: u16) -> f64 {
    let neg = se & 0x8000 != 0;
    let exp = (se & 0x7FFF) as i32;
    let v = if exp == 0 && mant == 0 {
        0.0
    } else if exp == 0x7FFF {
        if mant << 1 == 0 { f64::INFINITY } else { f64::NAN }
    } else {
        let mut v = mant as f64;
        let mut e = exp - 16383 - 63;
        while e > 0 {
            let s = e.min(500);
            v *= 2f64.powi(s);
            e -= s;
        }
        while e < 0 {
            let s = (-e).min(500);
            v /= 2f64.powi(s);
            e += s;
        }
        v
    };
    if neg { -v } else { v }
}

#[derive(Default, Clone, Copy)]
struct Spec {
    left: bool,
    plus: bool,
    space: bool,
    alt: bool,
    zero: bool,
    width: usize,
    prec: Option<usize>,
}

fn pad(out: &mut Vec<u8>, c: u8, n: usize) {
    out.extend(std::iter::repeat_n(c, n));
}

/// Emit `sign` + `prefix` + `body` honouring width/left/zero flags.
fn emit(out: &mut Vec<u8>, sp: &Spec, sign: &[u8], prefix: &[u8], body: &[u8], zero_ok: bool) {
    let len = sign.len() + prefix.len() + body.len();
    let fill = sp.width.saturating_sub(len);
    if sp.left {
        out.extend_from_slice(sign);
        out.extend_from_slice(prefix);
        out.extend_from_slice(body);
        pad(out, b' ', fill);
    } else if sp.zero && zero_ok {
        out.extend_from_slice(sign);
        out.extend_from_slice(prefix);
        pad(out, b'0', fill);
        out.extend_from_slice(body);
    } else {
        pad(out, b' ', fill);
        out.extend_from_slice(sign);
        out.extend_from_slice(prefix);
        out.extend_from_slice(body);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Len {
    None,
    HH,
    H,
    L,
    LL,
    Big, // 'L' (long double)
}

/// Format `fmt` with arguments from `va` into `out`.
/// SAFETY: `fmt` must be a valid C string and `va` must match the conversions.
pub unsafe fn format(fmt: *const u8, va: &mut VaList, out: &mut Vec<u8>) {
    let f = super::cstr(fmt);
    let mut i = 0usize;
    while i < f.len() {
        let c = f[i];
        if c != b'%' {
            let start = i;
            while i < f.len() && f[i] != b'%' {
                i += 1;
            }
            out.extend_from_slice(&f[start..i]);
            continue;
        }
        let conv_start = i;
        i += 1;
        let mut sp = Spec::default();
        // flags
        while i < f.len() {
            match f[i] {
                b'-' => sp.left = true,
                b'+' => sp.plus = true,
                b' ' => sp.space = true,
                b'#' => sp.alt = true,
                b'0' => sp.zero = true,
                b'\'' => {} // thousands grouping: ignored in the C locale
                _ => break,
            }
            i += 1;
        }
        // width
        if i < f.len() && f[i] == b'*' {
            let w = va.gp() as i32;
            if w < 0 {
                sp.left = true;
            }
            sp.width = w.unsigned_abs() as usize;
            i += 1;
        } else {
            while i < f.len() && f[i].is_ascii_digit() {
                sp.width = sp.width.saturating_mul(10).saturating_add((f[i] - b'0') as usize);
                i += 1;
            }
        }
        // precision
        if i < f.len() && f[i] == b'.' {
            i += 1;
            if i < f.len() && f[i] == b'*' {
                let p = va.gp() as i32;
                sp.prec = if p < 0 { None } else { Some(p as usize) };
                i += 1;
            } else {
                let mut p = 0usize;
                while i < f.len() && f[i].is_ascii_digit() {
                    p = p.saturating_mul(10).saturating_add((f[i] - b'0') as usize);
                    i += 1;
                }
                sp.prec = Some(p);
            }
        }
        sp.width = sp.width.min(1 << 20);
        if let Some(p) = sp.prec {
            sp.prec = Some(p.min(1 << 20));
        }
        // length
        let mut len = Len::None;
        while i < f.len() {
            match f[i] {
                b'h' => len = if len == Len::H { Len::HH } else { Len::H },
                b'l' => len = if len == Len::L { Len::LL } else { Len::L },
                b'q' | b'j' | b'z' | b't' => len = Len::LL,
                b'L' => len = Len::Big,
                _ => break,
            }
            i += 1;
        }
        if i >= f.len() {
            out.extend_from_slice(&f[conv_start..]);
            break;
        }
        let conv = f[i];
        i += 1;
        match conv {
            b'%' => out.push(b'%'),
            b'd' | b'i' | b'D' => {
                let raw = va.gp();
                let v: i64 = match if conv == b'D' { Len::L } else { len } {
                    Len::HH => raw as i8 as i64,
                    Len::H => raw as i16 as i64,
                    Len::None => raw as i32 as i64,
                    _ => raw as i64,
                };
                let digits = int_digits(v.unsigned_abs(), 10, false, sp.prec);
                let sign: &[u8] = if v < 0 {
                    b"-"
                } else if sp.plus {
                    b"+"
                } else if sp.space {
                    b" "
                } else {
                    b""
                };
                emit(out, &sp, sign, b"", &digits, sp.prec.is_none());
            }
            b'u' | b'o' | b'x' | b'X' | b'U' | b'O' => {
                let raw = va.gp();
                let l = if conv == b'U' || conv == b'O' { Len::L } else { len };
                let v: u64 = match l {
                    Len::HH => raw as u8 as u64,
                    Len::H => raw as u16 as u64,
                    Len::None => raw as u32 as u64,
                    _ => raw,
                };
                let (base, upper) = match conv {
                    b'o' | b'O' => (8, false),
                    b'x' => (16, false),
                    b'X' => (16, true),
                    _ => (10, false),
                };
                let mut digits = int_digits(v, base, upper, sp.prec);
                let mut prefix: &[u8] = b"";
                if sp.alt {
                    if base == 8 && digits.first() != Some(&b'0') {
                        digits.insert(0, b'0');
                    } else if base == 16 && v != 0 {
                        prefix = if upper { b"0X" } else { b"0x" };
                    }
                }
                emit(out, &sp, b"", prefix, &digits, sp.prec.is_none());
            }
            b'p' => {
                let v = va.gp();
                let digits = int_digits(v, 16, false, sp.prec);
                emit(out, &sp, b"", b"0x", &digits, sp.prec.is_none());
            }
            b'@' => {
                // Objective-C object (NSString formats): its description.
                let o = va.gp() as usize;
                let body = if o == 0 { "(null)".to_string() } else { super::super::objc::foundation::describe(o) };
                emit(out, &sp, b"", b"", body.as_bytes(), false);
            }
            b'c' | b'C' => {
                let v = va.gp() as u32;
                let body = if conv == b'C' || len == Len::L {
                    char::from_u32(v).unwrap_or('\u{FFFD}').to_string().into_bytes()
                } else {
                    vec![v as u8]
                };
                emit(out, &sp, b"", b"", &body, false);
            }
            b's' | b'S' => {
                let p = va.gp() as usize as *const u8;
                let body: Vec<u8> = if p.is_null() {
                    let s = b"(null)";
                    s[..sp.prec.unwrap_or(6).min(6)].to_vec()
                } else if conv == b'S' || len == Len::L {
                    // wchar_t is 32-bit on macOS
                    let mut s = String::new();
                    let mut q = p as *const u32;
                    loop {
                        let ch = (q).read_unaligned();
                        if ch == 0 {
                            break;
                        }
                        let ch = char::from_u32(ch).unwrap_or('\u{FFFD}');
                        if let Some(pr) = sp.prec
                            && s.len() + ch.len_utf8() > pr
                        {
                            break;
                        }
                        s.push(ch);
                        q = q.add(1);
                    }
                    s.into_bytes()
                } else {
                    match sp.prec {
                        Some(pr) => super::cstr_n(p, pr).to_vec(),
                        None => super::cstr(p).to_vec(),
                    }
                };
                emit(out, &sp, b"", b"", &body, false);
            }
            b'f' | b'F' | b'e' | b'E' | b'g' | b'G' | b'a' | b'A' => {
                let v = if len == Len::Big { va.ld() } else { va.fp() };
                fmt_float(out, &sp, conv, v);
            }
            b'n' => {
                let p = va.gp() as usize;
                if p != 0 {
                    let n = out.len();
                    match len {
                        Len::HH => (p as *mut u8).write_unaligned(n as u8),
                        Len::H => (p as *mut u16).write_unaligned(n as u16),
                        Len::None => (p as *mut u32).write_unaligned(n as u32),
                        _ => (p as *mut u64).write_unaligned(n as u64),
                    }
                }
            }
            b'm' => out.extend_from_slice(super::string::strerror_text(super::ERRNO.get()).as_bytes()),
            _ => out.extend_from_slice(&f[conv_start..i]),
        }
    }
}

fn int_digits(mut v: u64, base: u64, upper: bool, prec: Option<usize>) -> Vec<u8> {
    let tbl: &[u8; 16] = if upper { b"0123456789ABCDEF" } else { b"0123456789abcdef" };
    let mut d = Vec::new();
    if v == 0 {
        if prec != Some(0) {
            d.push(b'0');
        }
    } else {
        while v > 0 {
            d.push(tbl[(v % base) as usize]);
            v /= base;
        }
        d.reverse();
    }
    if let Some(p) = prec
        && d.len() < p
    {
        let mut z = vec![b'0'; p - d.len()];
        z.extend_from_slice(&d);
        d = z;
    }
    d
}

/// `{:.*e}` → C style mantissa + "e±dd".
fn c_exp(v: f64, prec: usize, upper: bool) -> (String, i32) {
    let s = format!("{:.*e}", prec, v);
    let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
    let e: i32 = e.parse().unwrap_or(0);
    let mut r = m.to_string();
    r.push(if upper { 'E' } else { 'e' });
    r.push(if e < 0 { '-' } else { '+' });
    let a = e.unsigned_abs();
    if a < 10 {
        r.push('0');
    }
    r.push_str(&a.to_string());
    (r, e)
}

fn strip_zeros(s: &mut String) {
    // Only strip the fractional part of the mantissa (before any exponent).
    let (mant, exp) = match s.find(['e', 'E']) {
        Some(p) => (s[..p].to_string(), s[p..].to_string()),
        None => (s.clone(), String::new()),
    };
    let mut mant = mant;
    if mant.contains('.') {
        while mant.ends_with('0') {
            mant.pop();
        }
        if mant.ends_with('.') {
            mant.pop();
        }
    }
    *s = mant + &exp;
}

fn fmt_float(out: &mut Vec<u8>, sp: &Spec, conv: u8, v: f64) {
    let upper = conv.is_ascii_uppercase();
    let neg = v.is_sign_negative() && !v.is_nan();
    let sign: &[u8] = if neg {
        b"-"
    } else if sp.plus {
        b"+"
    } else if sp.space {
        b" "
    } else {
        b""
    };
    let a = v.abs();
    if !a.is_finite() {
        let body = match (a.is_nan(), upper) {
            (true, false) => "nan",
            (true, true) => "NAN",
            (false, false) => "inf",
            (false, true) => "INF",
        };
        emit(out, sp, sign, b"", body.as_bytes(), false);
        return;
    }
    let mut body = match conv {
        b'f' | b'F' => {
            let mut s = format!("{:.*}", sp.prec.unwrap_or(6), a);
            if sp.alt && !s.contains('.') {
                s.push('.');
            }
            s
        }
        b'e' | b'E' => {
            let p = sp.prec.unwrap_or(6);
            let (mut s, _) = c_exp(a, p, upper);
            if sp.alt && p == 0 {
                s.insert(1, '.');
            }
            s
        }
        b'g' | b'G' => {
            let p = match sp.prec {
                None => 6,
                Some(0) => 1,
                Some(p) => p,
            };
            let x = if a == 0.0 { 0 } else { c_exp(a, p - 1, upper).1 };
            let mut s = if (x as i64) < p as i64 && x >= -4 {
                format!("{:.*}", (p as i64 - 1 - x as i64).max(0) as usize, a)
            } else {
                c_exp(a, p - 1, upper).0
            };
            if !sp.alt {
                strip_zeros(&mut s);
            } else if !s.contains('.') {
                match s.find(['e', 'E']) {
                    Some(pos) => s.insert(pos, '.'),
                    None => s.push('.'),
                }
            }
            s
        }
        _ => hex_float(a, sp.prec, upper),
    };
    if conv == b'a' || conv == b'A' {
        let prefix: &[u8] = if upper { b"0X" } else { b"0x" };
        let rest = body.split_off(2);
        emit(out, sp, sign, prefix, rest.as_bytes(), true);
        return;
    }
    emit(out, sp, sign, b"", body.as_bytes(), true);
}

fn hex_float(a: f64, prec: Option<usize>, upper: bool) -> String {
    if a == 0.0 {
        let mut s = String::from("0x0");
        if let Some(p) = prec
            && p > 0
        {
            s.push('.');
            s.push_str(&"0".repeat(p));
        }
        s.push_str("p+0");
        return if upper { s.to_uppercase() } else { s };
    }
    let bits = a.to_bits();
    let mut exp = ((bits >> 52) & 0x7FF) as i64;
    let mut mant = bits & ((1u64 << 52) - 1);
    if exp == 0 {
        // subnormal: normalise
        while mant & (1u64 << 52) == 0 {
            mant <<= 1;
            exp -= 1;
        }
        mant &= (1u64 << 52) - 1;
        exp += 1;
    }
    let e = exp - 1023;
    let mut lead = 1u64;
    let mut digits = format!("{:013x}", mant);
    if let Some(p) = prec
        && p < 13
    {
        // round mantissa to p hex digits (round-half-even)
        let shift = (13 - p) * 4;
        let full = (1u64 << 52) | mant;
        let rem = full & ((1u64 << shift) - 1);
        let half = 1u64 << (shift - 1);
        let mut q = full >> shift;
        if rem > half || (rem == half && q & 1 == 1) {
            q += 1;
        }
        lead = q >> (p * 4);
        let m = q & ((1u64 << (p * 4)) - 1);
        digits = if p == 0 { String::new() } else { format!("{:0width$x}", m, width = p) };
    } else {
        if prec.is_none() {
            while digits.ends_with('0') {
                digits.pop();
            }
        } else if let Some(p) = prec {
            while digits.len() < p {
                digits.push('0');
            }
        }
    }
    let mut s = format!("0x{lead}");
    if !digits.is_empty() {
        s.push('.');
        s.push_str(&digits);
    }
    s.push_str(&format!("p{}{}", if e < 0 { '-' } else { '+' }, e.abs()));
    if upper { s.to_uppercase() } else { s }
}
