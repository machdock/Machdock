//! <string.h>, <ctype.h>, <stdlib.h> conversions.
//!
//! All functions trust the guest to pass valid pointers, exactly like the real libc.

use super::{GuestCell, cstr, set_errno};
use std::ptr;

const ERANGE: i32 = 34;

// ---------------- memory ----------------

pub extern "sysv64" fn s_memcpy(d: *mut u8, s: *const u8, n: usize) -> *mut u8 {
    // SAFETY: guest contract; memmove semantics are a safe superset.
    unsafe { ptr::copy(s, d, n) };
    d
}
pub extern "sysv64" fn s_memmove(d: *mut u8, s: *const u8, n: usize) -> *mut u8 {
    // SAFETY: guest contract.
    unsafe { ptr::copy(s, d, n) };
    d
}
pub extern "sysv64" fn s_memset(d: *mut u8, c: i32, n: usize) -> *mut u8 {
    // SAFETY: guest contract.
    unsafe { ptr::write_bytes(d, c as u8, n) };
    d
}
pub extern "sysv64" fn s_bzero(d: *mut u8, n: usize) {
    // SAFETY: guest contract.
    unsafe { ptr::write_bytes(d, 0, n) };
}
pub extern "sysv64" fn s_memcmp(a: *const u8, b: *const u8, n: usize) -> i32 {
    for i in 0..n {
        // SAFETY: guest contract (n readable bytes each).
        let (x, y) = unsafe { (*a.add(i), *b.add(i)) };
        if x != y {
            return x as i32 - y as i32;
        }
    }
    0
}
pub extern "sysv64" fn s_memchr(s: *const u8, c: i32, n: usize) -> *const u8 {
    for i in 0..n {
        // SAFETY: guest contract.
        if unsafe { *s.add(i) } == c as u8 {
            return s.wrapping_add(i);
        }
    }
    ptr::null()
}
pub extern "sysv64" fn s_memrchr(s: *const u8, c: i32, n: usize) -> *const u8 {
    for i in (0..n).rev() {
        // SAFETY: guest contract.
        if unsafe { *s.add(i) } == c as u8 {
            return s.wrapping_add(i);
        }
    }
    ptr::null()
}
fn memset_pattern(d: *mut u8, pat: *const u8, plen: usize, n: usize) {
    for i in 0..n {
        // SAFETY: guest contract.
        unsafe { *d.add(i) = *pat.add(i % plen) };
    }
}
pub extern "sysv64" fn s_memset_pattern4(d: *mut u8, p: *const u8, n: usize) {
    memset_pattern(d, p, 4, n)
}
pub extern "sysv64" fn s_memset_pattern8(d: *mut u8, p: *const u8, n: usize) {
    memset_pattern(d, p, 8, n)
}
pub extern "sysv64" fn s_memset_pattern16(d: *mut u8, p: *const u8, n: usize) {
    memset_pattern(d, p, 16, n)
}

// fortified variants (_FORTIFY_SOURCE): extra destination size argument.
pub extern "sysv64" fn s_memcpy_chk(d: *mut u8, s: *const u8, n: usize, dl: usize) -> *mut u8 {
    if n > dl {
        super::misc::chk_fail();
    }
    s_memcpy(d, s, n)
}
pub extern "sysv64" fn s_memmove_chk(d: *mut u8, s: *const u8, n: usize, dl: usize) -> *mut u8 {
    if n > dl {
        super::misc::chk_fail();
    }
    s_memmove(d, s, n)
}
pub extern "sysv64" fn s_memset_chk(d: *mut u8, c: i32, n: usize, dl: usize) -> *mut u8 {
    if n > dl {
        super::misc::chk_fail();
    }
    s_memset(d, c, n)
}
pub extern "sysv64" fn s_strcpy_chk(d: *mut u8, s: *const u8, dl: usize) -> *mut u8 {
    // SAFETY: guest C string.
    if unsafe { cstr(s) }.len() >= dl {
        super::misc::chk_fail();
    }
    s_strcpy(d, s)
}
pub extern "sysv64" fn s_stpcpy_chk(d: *mut u8, s: *const u8, dl: usize) -> *mut u8 {
    // SAFETY: guest C string.
    if unsafe { cstr(s) }.len() >= dl {
        super::misc::chk_fail();
    }
    s_stpcpy(d, s)
}
pub extern "sysv64" fn s_strncpy_chk(d: *mut u8, s: *const u8, n: usize, dl: usize) -> *mut u8 {
    if n > dl {
        super::misc::chk_fail();
    }
    s_strncpy(d, s, n)
}
pub extern "sysv64" fn s_strcat_chk(d: *mut u8, s: *const u8, dl: usize) -> *mut u8 {
    // SAFETY: guest C strings.
    if unsafe { cstr(d).len() + cstr(s).len() } >= dl {
        super::misc::chk_fail();
    }
    s_strcat(d, s)
}
pub extern "sysv64" fn s_strncat_chk(d: *mut u8, s: *const u8, n: usize, dl: usize) -> *mut u8 {
    // SAFETY: guest C strings.
    let need = unsafe { cstr(d).len() + super::cstr_n(s, n).len() };
    if need >= dl {
        super::misc::chk_fail();
    }
    s_strncat(d, s, n)
}
pub extern "sysv64" fn s_strlcpy_chk(d: *mut u8, s: *const u8, n: usize, dl: usize) -> usize {
    if n > dl {
        super::misc::chk_fail();
    }
    s_strlcpy(d, s, n)
}
pub extern "sysv64" fn s_strlcat_chk(d: *mut u8, s: *const u8, n: usize, dl: usize) -> usize {
    if n > dl {
        super::misc::chk_fail();
    }
    s_strlcat(d, s, n)
}

// ---------------- strings ----------------

pub extern "sysv64" fn s_strlen(s: *const u8) -> usize {
    // SAFETY: guest C string.
    unsafe { cstr(s) }.len()
}
pub extern "sysv64" fn s_strnlen(s: *const u8, n: usize) -> usize {
    // SAFETY: bounded read.
    unsafe { super::cstr_n(s, n) }.len()
}
pub extern "sysv64" fn s_strcmp(a: *const u8, b: *const u8) -> i32 {
    s_strncmp(a, b, usize::MAX)
}
pub extern "sysv64" fn s_strncmp(a: *const u8, b: *const u8, n: usize) -> i32 {
    let mut i = 0;
    while i < n {
        // SAFETY: guest C strings; stops at the first NUL / difference.
        let (x, y) = unsafe { (*a.add(i), *b.add(i)) };
        if x != y || x == 0 {
            return x as i32 - y as i32;
        }
        i += 1;
    }
    0
}
pub extern "sysv64" fn s_strcasecmp(a: *const u8, b: *const u8) -> i32 {
    s_strncasecmp(a, b, usize::MAX)
}
pub extern "sysv64" fn s_strncasecmp(a: *const u8, b: *const u8, n: usize) -> i32 {
    let mut i = 0;
    while i < n {
        // SAFETY: guest C strings.
        let (x, y) = unsafe { ((*a.add(i)).to_ascii_lowercase(), (*b.add(i)).to_ascii_lowercase()) };
        if x != y || x == 0 {
            return x as i32 - y as i32;
        }
        i += 1;
    }
    0
}
pub extern "sysv64" fn s_strcpy(d: *mut u8, s: *const u8) -> *mut u8 {
    // SAFETY: guest contract.
    unsafe {
        let b = cstr(s);
        ptr::copy(b.as_ptr(), d, b.len());
        *d.add(b.len()) = 0;
    }
    d
}
pub extern "sysv64" fn s_stpcpy(d: *mut u8, s: *const u8) -> *mut u8 {
    // SAFETY: guest contract.
    unsafe {
        let n = cstr(s).len();
        s_strcpy(d, s);
        d.add(n)
    }
}
pub extern "sysv64" fn s_strncpy(d: *mut u8, s: *const u8, n: usize) -> *mut u8 {
    // SAFETY: guest contract.
    unsafe {
        let b = super::cstr_n(s, n);
        ptr::copy(b.as_ptr(), d, b.len());
        ptr::write_bytes(d.add(b.len()), 0, n - b.len());
    }
    d
}
pub extern "sysv64" fn s_strlcpy(d: *mut u8, s: *const u8, n: usize) -> usize {
    // SAFETY: guest contract.
    unsafe {
        let b = cstr(s);
        if n > 0 {
            let k = b.len().min(n - 1);
            ptr::copy(b.as_ptr(), d, k);
            *d.add(k) = 0;
        }
        b.len()
    }
}
pub extern "sysv64" fn s_strcat(d: *mut u8, s: *const u8) -> *mut u8 {
    // SAFETY: guest contract.
    unsafe {
        let l = cstr(d).len();
        s_strcpy(d.add(l), s);
    }
    d
}
pub extern "sysv64" fn s_strncat(d: *mut u8, s: *const u8, n: usize) -> *mut u8 {
    // SAFETY: guest contract.
    unsafe {
        let l = cstr(d).len();
        let b = super::cstr_n(s, n);
        ptr::copy(b.as_ptr(), d.add(l), b.len());
        *d.add(l + b.len()) = 0;
    }
    d
}
pub extern "sysv64" fn s_strlcat(d: *mut u8, s: *const u8, n: usize) -> usize {
    // SAFETY: guest contract.
    unsafe {
        let dl = super::cstr_n(d, n).len();
        let sl = cstr(s).len();
        if dl == n {
            return n + sl;
        }
        let k = sl.min(n - dl - 1);
        ptr::copy(s, d.add(dl), k);
        *d.add(dl + k) = 0;
        dl + sl
    }
}
pub extern "sysv64" fn s_strchr(s: *const u8, c: i32) -> *const u8 {
    let c = c as u8;
    let mut p = s;
    loop {
        // SAFETY: walk guest C string including its terminator.
        let ch = unsafe { *p };
        if ch == c {
            return p;
        }
        if ch == 0 {
            return ptr::null();
        }
        p = p.wrapping_add(1);
    }
}
pub extern "sysv64" fn s_strrchr(s: *const u8, c: i32) -> *const u8 {
    let c = c as u8;
    // SAFETY: guest C string.
    let b = unsafe { cstr(s) };
    if c == 0 {
        return s.wrapping_add(b.len());
    }
    match b.iter().rposition(|&x| x == c) {
        Some(i) => s.wrapping_add(i),
        None => ptr::null(),
    }
}
pub extern "sysv64" fn s_strstr(h: *const u8, n: *const u8) -> *const u8 {
    // SAFETY: guest C strings.
    let (hb, nb) = unsafe { (cstr(h), cstr(n)) };
    if nb.is_empty() {
        return h;
    }
    match hb.windows(nb.len()).position(|w| w == nb) {
        Some(i) => h.wrapping_add(i),
        None => ptr::null(),
    }
}
pub extern "sysv64" fn s_strcasestr(h: *const u8, n: *const u8) -> *const u8 {
    // SAFETY: guest C strings.
    let (hb, nb) = unsafe { (cstr(h), cstr(n)) };
    if nb.is_empty() {
        return h;
    }
    match hb.windows(nb.len()).position(|w| w.eq_ignore_ascii_case(nb)) {
        Some(i) => h.wrapping_add(i),
        None => ptr::null(),
    }
}
pub extern "sysv64" fn s_strspn(s: *const u8, set: *const u8) -> usize {
    // SAFETY: guest C strings.
    let (b, set) = unsafe { (cstr(s), cstr(set)) };
    b.iter().take_while(|c| set.contains(c)).count()
}
pub extern "sysv64" fn s_strcspn(s: *const u8, set: *const u8) -> usize {
    // SAFETY: guest C strings.
    let (b, set) = unsafe { (cstr(s), cstr(set)) };
    b.iter().take_while(|c| !set.contains(c)).count()
}
pub extern "sysv64" fn s_strpbrk(s: *const u8, set: *const u8) -> *const u8 {
    let n = s_strcspn(s, set);
    // SAFETY: n <= strlen(s).
    if unsafe { *s.add(n) } == 0 { ptr::null() } else { s.wrapping_add(n) }
}
pub extern "sysv64" fn s_strdup(s: *const u8) -> *mut u8 {
    s_strndup(s, usize::MAX)
}
pub extern "sysv64" fn s_strndup(s: *const u8, n: usize) -> *mut u8 {
    // SAFETY: guest C string; result from our malloc.
    unsafe {
        let b = super::cstr_n(s, n);
        let p = super::misc::s_malloc(b.len() + 1);
        if !p.is_null() {
            ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
            *p.add(b.len()) = 0;
        }
        p
    }
}
pub extern "sysv64" fn s_strtok_r(s: *mut u8, delim: *const u8, save: *mut *mut u8) -> *mut u8 {
    // SAFETY: guest contract: `save` valid, strings valid.
    unsafe {
        let mut p = if s.is_null() { *save } else { s };
        if p.is_null() {
            return ptr::null_mut();
        }
        p = p.add(s_strspn(p, delim));
        if *p == 0 {
            *save = ptr::null_mut();
            return ptr::null_mut();
        }
        let tok = p;
        p = p.add(s_strcspn(p, delim));
        if *p == 0 {
            *save = ptr::null_mut();
        } else {
            *p = 0;
            *save = p.add(1);
        }
        tok
    }
}
pub extern "sysv64" fn s_strtok(s: *mut u8, delim: *const u8) -> *mut u8 {
    let mut save = super::with(|st| st.strtok_save).unwrap_or(0) as *mut u8;
    let r = s_strtok_r(s, delim, &mut save);
    super::with(|st| st.strtok_save = save as usize);
    r
}
pub extern "sysv64" fn s_strsep(sp: *mut *mut u8, delim: *const u8) -> *mut u8 {
    // SAFETY: guest contract.
    unsafe {
        let s = *sp;
        if s.is_null() {
            return s;
        }
        let n = s_strcspn(s, delim);
        if *s.add(n) == 0 {
            *sp = ptr::null_mut();
        } else {
            *s.add(n) = 0;
            *sp = s.add(n + 1);
        }
        s
    }
}
pub extern "sysv64" fn s_strcoll(a: *const u8, b: *const u8) -> i32 {
    s_strcmp(a, b)
}
pub extern "sysv64" fn s_strxfrm(d: *mut u8, s: *const u8, n: usize) -> usize {
    s_strlcpy(d, s, n)
}

pub fn strerror_text(e: i32) -> &'static str {
    match e {
        0 => "Undefined error: 0",
        1 => "Operation not permitted",
        2 => "No such file or directory",
        3 => "No such process",
        4 => "Interrupted system call",
        5 => "Input/output error",
        9 => "Bad file descriptor",
        12 => "Cannot allocate memory",
        13 => "Permission denied",
        14 => "Bad address",
        16 => "Resource busy",
        17 => "File exists",
        20 => "Not a directory",
        21 => "Is a directory",
        22 => "Invalid argument",
        24 => "Too many open files",
        25 => "Inappropriate ioctl for device",
        28 => "No space left on device",
        29 => "Illegal seek",
        32 => "Broken pipe",
        33 => "Numerical argument out of domain",
        34 => "Result too large",
        66 => "Directory not empty",
        78 => "Function not implemented",
        _ => "Unknown error",
    }
}

pub extern "sysv64" fn s_strerror(e: i32) -> *const u8 {
    super::with(|st| {
        let t = strerror_text(e);
        let t = if t == "Unknown error" { format!("Unknown error: {e}") } else { t.to_string() };
        let n = t.len().min(255);
        st.str_buf[..n].copy_from_slice(&t.as_bytes()[..n]);
        st.str_buf[n] = 0;
        st.str_buf.as_ptr()
    })
    .unwrap_or(c"Unknown error".as_ptr() as *const u8)
}
pub extern "sysv64" fn s_strerror_r(e: i32, buf: *mut u8, n: usize) -> i32 {
    let t = strerror_text(e);
    let c = std::ffi::CString::new(t).unwrap_or_default();
    s_strlcpy(buf, c.as_ptr() as *const u8, n);
    if t.len() >= n { ERANGE } else { 0 }
}

// ---------------- ctype ----------------
// Darwin's <ctype.h> inlines lookups into `_DefaultRuneLocale.__runetype[c]` and
// calls `___maskrune` for non-ASCII, so we must provide that table as data.

pub const CT_A: u32 = 0x100;
pub const CT_C: u32 = 0x200;
pub const CT_D: u32 = 0x400;
pub const CT_G: u32 = 0x800;
pub const CT_L: u32 = 0x1000;
pub const CT_P: u32 = 0x2000;
pub const CT_S: u32 = 0x4000;
pub const CT_U: u32 = 0x8000;
pub const CT_X: u32 = 0x10000;
pub const CT_B: u32 = 0x20000;
pub const CT_R: u32 = 0x40000;
pub const CT_SW1: u32 = 0x4000_0000;

fn ctype_mask(c: u8) -> u32 {
    let mut m = 0;
    if c.is_ascii_alphabetic() {
        m |= CT_A;
    }
    if c.is_ascii_control() {
        m |= CT_C;
    }
    if c.is_ascii_digit() {
        m |= CT_D | (c - b'0') as u32;
    }
    if c.is_ascii_graphic() {
        m |= CT_G;
    }
    if c.is_ascii_lowercase() {
        m |= CT_L;
    }
    if c.is_ascii_punctuation() {
        m |= CT_P;
    }
    if matches!(c, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r') {
        m |= CT_S;
    }
    if c.is_ascii_uppercase() {
        m |= CT_U;
    }
    if c.is_ascii_hexdigit() {
        m |= CT_X;
        if !c.is_ascii_digit() {
            m |= (c.to_ascii_lowercase() - b'a' + 10) as u32;
        }
    }
    if c == b' ' || c == b'\t' {
        m |= CT_B;
    }
    if (0x20..0x7F).contains(&c) {
        m |= CT_R | CT_SW1;
    }
    m
}

#[repr(C, align(16))]
pub struct RuneLocale(pub [u8; 4096]);
pub static DEFAULT_RUNE_LOCALE: GuestCell<RuneLocale> = GuestCell::new_rune();

impl GuestCell<RuneLocale> {
    const fn new_rune() -> Self {
        GuestCell(std::cell::UnsafeCell::new(RuneLocale([0; 4096])))
    }
}

pub fn init_rune_locale() {
    // Layout of Darwin's _RuneLocale: magic[8], encoding[32], sgetrune*, sputrune*,
    // invalid_rune (i32), runetype[256] (u32), maplower[256] (i32), mapupper[256] (i32), ...
    // SAFETY: called on the host thread before the guest starts.
    let t = unsafe { &mut (*DEFAULT_RUNE_LOCALE.0.get()).0 };
    t.fill(0);
    t[..8].copy_from_slice(b"RuneMagA");
    t[8..13].copy_from_slice(b"NONE\0");
    t[56..60].copy_from_slice(&0xFFFDi32.to_le_bytes());
    for c in 0..256usize {
        let m = if c < 128 { ctype_mask(c as u8) } else { 0 };
        t[60 + c * 4..64 + c * 4].copy_from_slice(&m.to_le_bytes());
        let lo = (c as u8).to_ascii_lowercase() as i32;
        let up = (c as u8).to_ascii_uppercase() as i32;
        let (lo, up) = if c < 128 { (lo, up) } else { (c as i32, c as i32) };
        t[1084 + c * 4..1088 + c * 4].copy_from_slice(&lo.to_le_bytes());
        t[2108 + c * 4..2112 + c * 4].copy_from_slice(&up.to_le_bytes());
    }
}

fn mask_of(c: i32) -> u32 {
    if (0..128).contains(&c) { ctype_mask(c as u8) } else { 0 }
}

pub extern "sysv64" fn s_maskrune(c: i32, mask: u64) -> i32 {
    (mask_of(c) as u64 & mask) as i32
}
pub extern "sysv64" fn s_istype(c: i32, mask: u64) -> i32 {
    ((mask_of(c) as u64 & mask) != 0) as i32
}
pub extern "sysv64" fn s_toupper(c: i32) -> i32 {
    if (0..128).contains(&c) { (c as u8).to_ascii_uppercase() as i32 } else { c }
}
pub extern "sysv64" fn s_tolower(c: i32) -> i32 {
    if (0..128).contains(&c) { (c as u8).to_ascii_lowercase() as i32 } else { c }
}
macro_rules! ctype_fn {
    ($name:ident, $m:expr) => {
        pub extern "sysv64" fn $name(c: i32) -> i32 {
            ((mask_of(c) & $m) != 0) as i32
        }
    };
}
ctype_fn!(s_isalpha, CT_A);
ctype_fn!(s_isdigit, CT_D);
ctype_fn!(s_isalnum, CT_A | CT_D);
ctype_fn!(s_isspace, CT_S);
ctype_fn!(s_isupper, CT_U);
ctype_fn!(s_islower, CT_L);
ctype_fn!(s_ispunct, CT_P);
ctype_fn!(s_isxdigit, CT_X);
ctype_fn!(s_isprint, CT_R);
ctype_fn!(s_isgraph, CT_G);
ctype_fn!(s_iscntrl, CT_C);
ctype_fn!(s_isblank, CT_B);
pub extern "sysv64" fn s_isascii(c: i32) -> i32 {
    (0..128).contains(&c) as i32
}
pub extern "sysv64" fn s_mb_cur_max() -> i32 {
    1
}

// ---------------- number parsing ----------------

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r') {
        i += 1;
    }
    i
}

/// Returns (magnitude, negative, overflowed, end index). end==0 means no conversion.
fn parse_int(b: &[u8], base: i32) -> (u64, bool, bool, usize) {
    let mut i = skip_ws(b, 0);
    let mut neg = false;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        neg = b[i] == b'-';
        i += 1;
    }
    let mut base = base as u32;
    if (base == 0 || base == 16) && i + 1 < b.len() && b[i] == b'0' && (b[i + 1] | 0x20) == b'x' {
        let has_digit = i + 2 < b.len() && b[i + 2].is_ascii_hexdigit();
        if has_digit {
            i += 2;
            base = 16;
        }
    }
    if base == 0 {
        base = if i < b.len() && b[i] == b'0' { 8 } else { 10 };
    }
    if !(2..=36).contains(&base) {
        set_errno(22);
        return (0, false, false, 0);
    }
    let start = i;
    let mut v: u64 = 0;
    let mut ovf = false;
    while i < b.len() {
        let d = match b[i] {
            c @ b'0'..=b'9' => (c - b'0') as u32,
            c @ b'a'..=b'z' => (c - b'a' + 10) as u32,
            c @ b'A'..=b'Z' => (c - b'A' + 10) as u32,
            _ => break,
        };
        if d >= base {
            break;
        }
        match v.checked_mul(base as u64).and_then(|x| x.checked_add(d as u64)) {
            Some(x) => v = x,
            None => ovf = true,
        }
        i += 1;
    }
    if i == start {
        // "0x" without digits: the "0" was consumed as a number.
        return (0, false, false, 0);
    }
    (v, neg, ovf, i)
}

/// SAFETY: guest C string / end pointer.
unsafe fn set_end(s: *const u8, end: *mut *const u8, n: usize) {
    if !end.is_null() {
        *end = s.add(n);
    }
}

pub extern "sysv64" fn s_strtol(s: *const u8, end: *mut *const u8, base: i32) -> i64 {
    // SAFETY: guest contract.
    unsafe {
        let (v, neg, ovf, n) = parse_int(cstr(s), base);
        set_end(s, end, n);
        if ovf || (!neg && v > i64::MAX as u64) || (neg && v > i64::MAX as u64 + 1) {
            set_errno(ERANGE);
            return if neg { i64::MIN } else { i64::MAX };
        }
        if neg { (v as i64).wrapping_neg() } else { v as i64 }
    }
}
pub extern "sysv64" fn s_strtoul(s: *const u8, end: *mut *const u8, base: i32) -> u64 {
    // SAFETY: guest contract.
    unsafe {
        let (v, neg, ovf, n) = parse_int(cstr(s), base);
        set_end(s, end, n);
        if ovf {
            set_errno(ERANGE);
            return u64::MAX;
        }
        if neg { v.wrapping_neg() } else { v }
    }
}
pub extern "sysv64" fn s_strtoimax(s: *const u8, end: *mut *const u8, base: i32) -> i64 {
    s_strtol(s, end, base)
}
pub extern "sysv64" fn s_atoi(s: *const u8) -> i32 {
    s_strtol(s, ptr::null_mut(), 10) as i32
}
pub extern "sysv64" fn s_atol(s: *const u8) -> i64 {
    s_strtol(s, ptr::null_mut(), 10)
}

fn parse_float(b: &[u8]) -> (f64, usize) {
    let i0 = skip_ws(b, 0);
    let mut i = i0;
    let mut neg = false;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        neg = b[i] == b'-';
        i += 1;
    }
    let rest = &b[i..];
    let lower: Vec<u8> = rest.iter().take(8).map(|c| c.to_ascii_lowercase()).collect();
    let sign = |v: f64| if neg { -v } else { v };
    if lower.starts_with(b"infinity") {
        return (sign(f64::INFINITY), i + 8);
    }
    if lower.starts_with(b"inf") {
        return (sign(f64::INFINITY), i + 3);
    }
    if lower.starts_with(b"nan") {
        return (sign(f64::NAN), i + 3);
    }
    if rest.len() > 2 && rest[0] == b'0' && (rest[1] | 0x20) == b'x' {
        // hex float
        let mut j = 2;
        let mut mant: f64 = 0.0;
        let mut any = false;
        let mut scale = 0i32;
        let mut frac = false;
        while j < rest.len() {
            let c = rest[j];
            if c == b'.' && !frac {
                frac = true;
            } else if let Some(d) = (c as char).to_digit(16) {
                mant = mant * 16.0 + d as f64;
                any = true;
                if frac {
                    scale -= 4;
                }
            } else {
                break;
            }
            j += 1;
        }
        if !any {
            return (sign(0.0), i + 1);
        }
        if j < rest.len() && (rest[j] | 0x20) == b'p' {
            let (e, _, _, n) = parse_int(&rest[j + 1..], 10);
            if n > 0 {
                let eneg = rest[j + 1] == b'-';
                scale += if eneg { -(e.min(100000) as i32) } else { e.min(100000) as i32 };
                j += 1 + n;
            }
        }
        return (sign(mant * 2f64.powi(scale)), i + j);
    }
    let mut j = 0;
    let mut digits = 0;
    while j < rest.len() && rest[j].is_ascii_digit() {
        j += 1;
        digits += 1;
    }
    if j < rest.len() && rest[j] == b'.' {
        j += 1;
        while j < rest.len() && rest[j].is_ascii_digit() {
            j += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return (0.0, 0);
    }
    if j < rest.len() && (rest[j] | 0x20) == b'e' {
        let mut k = j + 1;
        if k < rest.len() && (rest[k] == b'+' || rest[k] == b'-') {
            k += 1;
        }
        if k < rest.len() && rest[k].is_ascii_digit() {
            while k < rest.len() && rest[k].is_ascii_digit() {
                k += 1;
            }
            j = k;
        }
    }
    let text = std::str::from_utf8(&rest[..j]).unwrap_or("0");
    let v: f64 = text.parse().unwrap_or(0.0);
    (sign(v), i + j)
}

pub extern "sysv64" fn s_strtod(s: *const u8, end: *mut *const u8) -> f64 {
    // SAFETY: guest contract.
    unsafe {
        let (v, n) = parse_float(cstr(s));
        set_end(s, end, n);
        if v.is_infinite() && n > 0 {
            let t = cstr(s);
            if !t.iter().any(|c| c.eq_ignore_ascii_case(&b'i')) {
                set_errno(ERANGE);
            }
        }
        v
    }
}
pub extern "sysv64" fn s_strtof(s: *const u8, end: *mut *const u8) -> f32 {
    s_strtod(s, end) as f32
}
pub extern "sysv64" fn s_atof(s: *const u8) -> f64 {
    s_strtod(s, ptr::null_mut())
}
