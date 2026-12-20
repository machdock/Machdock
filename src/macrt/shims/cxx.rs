//! The few libc++ functions the Swift runtime imports, and ICU forwarded to the
//! `icu.dll` that ships with Windows.

use super::cstr;
use super::misc::{s_free, s_malloc};
use std::ffi::{CString, c_void};
use std::sync::OnceLock;

// ---------------------------------------------------------------- std::string
// Layout: long {cap|1, size, ptr}; short {size<<1 (1 byte), 23 bytes}.

/// SAFETY: `s` is a live libc++ `std::string`.
unsafe fn sget<'a>(s: usize) -> &'a [u8] {
    let b0 = *(s as *const u8);
    if b0 & 1 == 0 {
        std::slice::from_raw_parts((s + 1) as *const u8, (b0 >> 1) as usize)
    } else {
        std::slice::from_raw_parts(*((s + 16) as *const usize) as *const u8, *((s + 8) as *const usize))
    }
}
/// Writes `v` into uninitialised string storage. SAFETY: 24 writable bytes at `s`.
unsafe fn sput(s: usize, v: &[u8], min_cap: usize) {
    if v.len() <= 22 && min_cap <= 22 {
        let tmp = v.to_vec();
        std::ptr::write_bytes(s as *mut u8, 0, 24);
        *(s as *mut u8) = (tmp.len() as u8) << 1;
        std::ptr::copy_nonoverlapping(tmp.as_ptr(), (s + 1) as *mut u8, tmp.len());
    } else {
        let cap = (v.len().max(min_cap) + 1).next_multiple_of(16);
        let p = s_malloc(cap);
        std::ptr::copy_nonoverlapping(v.as_ptr(), p, v.len());
        *p.add(v.len()) = 0;
        *(s as *mut usize) = cap | 1;
        *((s + 8) as *mut usize) = v.len();
        *((s + 16) as *mut usize) = p as usize;
    }
}
/// Replaces the content. SAFETY: live string; `v` must not alias its buffer.
unsafe fn sset(s: usize, v: &[u8], min_cap: usize) {
    if *(s as *const u8) & 1 == 0 {
        return sput(s, v, if v.len() > 22 { min_cap.max(v.len() * 2) } else { min_cap });
    }
    let p = *((s + 16) as *const usize);
    let cap = (*(s as *const usize) & !1) - 1;
    if v.len() <= cap && min_cap <= cap {
        std::ptr::copy_nonoverlapping(v.as_ptr(), p as *mut u8, v.len());
        *((p + v.len()) as *mut u8) = 0;
        *((s + 8) as *mut usize) = v.len();
    } else {
        sput(s, v, min_cap.max(v.len() * 2));
        s_free(p as *mut u8);
    }
}
/// SAFETY: `p` is readable for `n` bytes (may be null when `n` is 0).
unsafe fn bytes(p: *const u8, n: usize) -> Vec<u8> {
    if n == 0 { Vec::new() } else { std::slice::from_raw_parts(p, n).to_vec() }
}

pub extern "sysv64" fn s_str_append_n(s: usize, p: *const u8, n: usize) -> usize {
    // SAFETY: libc++ contract.
    unsafe {
        let mut v = sget(s).to_vec();
        v.extend(bytes(p, n));
        sset(s, &v, 0);
    }
    s
}
pub extern "sysv64" fn s_str_append(s: usize, p: *const u8) -> usize {
    // SAFETY: C string.
    let n = unsafe { cstr(p) }.len();
    s_str_append_n(s, p, n)
}
pub extern "sysv64" fn s_str_append_fill(s: usize, n: usize, c: u8) -> usize {
    let v = vec![c; n];
    s_str_append_n(s, v.as_ptr(), n)
}
pub extern "sysv64" fn s_str_assign_n(s: usize, p: *const u8, n: usize) -> usize {
    // SAFETY: libc++ contract; copied first because it may alias the buffer.
    unsafe {
        let v = bytes(p, n);
        sset(s, &v, 0);
    }
    s
}
pub extern "sysv64" fn s_str_assign(s: usize, p: *const u8) -> usize {
    // SAFETY: C string.
    let n = unsafe { cstr(p) }.len();
    s_str_assign_n(s, p, n)
}
pub extern "sysv64" fn s_str_insert(s: usize, pos: usize, p: *const u8) -> usize {
    // SAFETY: libc++ contract.
    unsafe {
        let mut v = sget(s).to_vec();
        let at = pos.min(v.len());
        v.splice(at..at, cstr(p).iter().copied());
        sset(s, &v, 0);
    }
    s
}
pub extern "sysv64" fn s_str_insert_n(s: usize, pos: usize, p: *const u8, n: usize) -> usize {
    // SAFETY: libc++ contract.
    unsafe {
        let mut v = sget(s).to_vec();
        let at = pos.min(v.len());
        v.splice(at..at, std::slice::from_raw_parts(p, n).iter().copied());
        sset(s, &v, 0);
    }
    s
}
pub extern "sysv64" fn s_to_string_i(ret: usize, n: i32) -> usize {
    // SAFETY: uninitialised result string.
    unsafe { sput(ret, n.to_string().as_bytes(), 0) };
    ret
}
pub extern "sysv64" fn s_to_string_u(ret: usize, n: u32) -> usize {
    s_to_string_ul(ret, n as u64)
}
pub extern "sysv64" fn s_to_string_ul(ret: usize, n: u64) -> usize {
    // SAFETY: uninitialised result string.
    unsafe { sput(ret, n.to_string().as_bytes(), 0) };
    ret
}
pub extern "sysv64" fn s_new_aligned(n: usize, align: usize) -> *mut u8 {
    super::misc::s_aligned_alloc(align.max(16), n.max(1))
}
pub extern "sysv64" fn s_str_resize(s: usize, n: usize, c: u8) {
    // SAFETY: libc++ contract.
    unsafe {
        let mut v = sget(s).to_vec();
        v.resize(n, c);
        sset(s, &v, 0);
    }
}
pub extern "sysv64" fn s_str_reserve(s: usize, n: usize) {
    // SAFETY: libc++ contract.
    unsafe {
        let v = sget(s).to_vec();
        sset(s, &v, n);
    }
}
pub extern "sysv64" fn s_str_push(s: usize, c: u8) {
    s_str_append_n(s, &c, 1);
}
pub extern "sysv64" fn s_str_copy_ctor(s: usize, o: usize) {
    // SAFETY: uninitialised target, live source.
    unsafe { sput(s, sget(o), 0) }
}
pub extern "sysv64" fn s_str_dtor(s: usize) {
    // SAFETY: live string.
    unsafe {
        if *(s as *const u8) & 1 != 0 {
            s_free(*((s + 16) as *const usize) as *mut u8);
        }
    }
}
/// `operator+(const char*, const string&)`, result via hidden pointer.
pub extern "sysv64" fn s_str_plus(ret: usize, a: *const u8, b: usize) -> usize {
    // SAFETY: libc++ contract.
    unsafe {
        let mut v = cstr(a).to_vec();
        v.extend_from_slice(sget(b));
        sput(ret, &v, 0);
    }
    ret
}
pub extern "sysv64" fn s_next_prime(n: usize) -> usize {
    let is_prime = |n: usize| n >= 2 && (2..).take_while(|d| d * d <= n).all(|d| !n.is_multiple_of(d));
    if n == 0 { 0 } else { (n..).find(|&k| is_prime(k)).unwrap_or(n) }
}
pub extern "sysv64" fn s_hw_concurrency() -> u32 {
    std::thread::available_parallelism().map_or(1, |n| n.get() as u32)
}
pub extern "sysv64" fn s_demangle(_n: *const u8, _b: usize, _l: usize, status: *mut i32) -> usize {
    if !status.is_null() {
        // SAFETY: guest out-pointer.
        unsafe { *status = -2 };
    }
    0
}
pub extern "sysv64" fn s_length_error() -> ! {
    crate::macrt::objc::fatal("C++-Ausnahme: std::length_error")
}

// ---------------------------------------------------------------- ICU

pub fn icu(name: &str) -> usize {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    static DLL: OnceLock<usize> = OnceLock::new();
    let h = *DLL.get_or_init(|| {
        let w: Vec<u16> = "icu.dll\0".encode_utf16().collect();
        // SAFETY: loads a Windows system library from System32 only.
        unsafe { LoadLibraryExW(w.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) as usize }
    });
    let c = CString::new(name).unwrap_or_default();
    // SAFETY: valid module handle.
    let p = if h == 0 { None } else { unsafe { GetProcAddress(h as *mut c_void, c.as_ptr() as *const u8) } };
    match p {
        Some(f) => crate::macrt::arm::sig::note(file!(), stringify!(f), f as *const () as usize),
        None => crate::macrt::objc::fatal(&format!("Windows stellt die ICU-Funktion {name} nicht bereit.")),
    }
}

macro_rules! icu_fn {
    ($name:ident, $sym:literal, ($($a:ident: $t:ty),*), $ret:ty) => {
        pub extern "sysv64" fn $name($($a: $t),*) -> $ret {
            static F: OnceLock<usize> = OnceLock::new();
            let f = *F.get_or_init(|| icu($sym));
            // SAFETY: ICU C API with the documented signature (Windows x64 convention).
            unsafe { std::mem::transmute::<usize, extern "system" fn($($t),*) -> $ret>(f)($($a),*) }
        }
    };
}
icu_fn!(i_char_age, "u_charAge", (c: i32, v: usize), ());
icu_fn!(i_char_name, "u_charName", (c: i32, ch: i32, b: usize, n: i32, e: usize), i32);
icu_fn!(i_int_prop, "u_getIntPropertyValue", (c: i32, w: i32), i32);
icu_fn!(i_numeric, "u_getNumericValue", (c: i32), f64);
icu_fn!(i_bin_prop, "u_hasBinaryProperty", (c: i32, w: i32), i8);
icu_fn!(i_to_lower, "u_strToLower", (d: usize, dn: i32, s: usize, sn: i32, l: usize, e: usize), i32);
icu_fn!(i_to_upper, "u_strToUpper", (d: usize, dn: i32, s: usize, sn: i32, l: usize, e: usize), i32);
icu_fn!(i_to_title, "u_strToTitle", (d: usize, dn: i32, s: usize, sn: i32, it: usize, l: usize, e: usize), i32);
icu_fn!(i_ubrk_open, "ubrk_open", (t: i32, l: usize, s: usize, n: i32, e: usize), usize);
icu_fn!(i_ubrk_close, "ubrk_close", (b: usize), ());
icu_fn!(i_ubrk_following, "ubrk_following", (b: usize, o: i32), i32);
icu_fn!(i_ubrk_preceding, "ubrk_preceding", (b: usize, o: i32), i32);
icu_fn!(i_ubrk_set_text, "ubrk_setText", (b: usize, t: usize, n: i32, e: usize), ());
icu_fn!(i_ubrk_set_utext, "ubrk_setUText", (b: usize, t: usize, e: usize), ());
icu_fn!(i_nfc, "unorm2_getNFCInstance", (e: usize), usize);
icu_fn!(i_boundary, "unorm2_hasBoundaryBefore", (n: usize, c: i32), i8);
icu_fn!(i_normalize, "unorm2_normalize", (n: usize, s: usize, sn: i32, d: usize, dn: i32, e: usize), i32);
icu_fn!(i_span_quick, "unorm2_spanQuickCheckYes", (n: usize, s: usize, sn: i32, e: usize), i32);
icu_fn!(i_utext_uchars, "utext_openUChars", (t: usize, s: usize, n: i64, e: usize), usize);
icu_fn!(i_utext_utf8, "utext_openUTF8", (t: usize, s: usize, n: i64, e: usize), usize);

pub fn lookup(name: &str) -> Option<usize> {
    if let Some(m) = name.strip_prefix("_ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE") {
        let a = match m {
            "6appendEPKcm" => crate::macrt::arm::sig::note(file!(), stringify!(s_str_append_n), s_str_append_n as *const () as usize),
            "6appendEPKc" => crate::macrt::arm::sig::note(file!(), stringify!(s_str_append), s_str_append as *const () as usize),
            "6appendEmc" => crate::macrt::arm::sig::note(file!(), stringify!(s_str_append_fill), s_str_append_fill as *const () as usize),
            "6assignEPKc" => crate::macrt::arm::sig::note(file!(), stringify!(s_str_assign), s_str_assign as *const () as usize),
            "6assignEPKcm" => crate::macrt::arm::sig::note(file!(), stringify!(s_str_assign_n), s_str_assign_n as *const () as usize),
            "6insertEmPKc" => crate::macrt::arm::sig::note(file!(), stringify!(s_str_insert), s_str_insert as *const () as usize),
            "6insertEmPKcm" => crate::macrt::arm::sig::note(file!(), stringify!(s_str_insert_n), s_str_insert_n as *const () as usize),
            "6resizeEmc" => crate::macrt::arm::sig::note(file!(), stringify!(s_str_resize), s_str_resize as *const () as usize),
            "7reserveEm" => crate::macrt::arm::sig::note(file!(), stringify!(s_str_reserve), s_str_reserve as *const () as usize),
            "9push_backEc" => crate::macrt::arm::sig::note(file!(), stringify!(s_str_push), s_str_push as *const () as usize),
            "C1ERKS5_" => crate::macrt::arm::sig::note(file!(), stringify!(s_str_copy_ctor), s_str_copy_ctor as *const () as usize),
            "D1Ev" => crate::macrt::arm::sig::note(file!(), stringify!(s_str_dtor), s_str_dtor as *const () as usize),
            _ => return None,
        };
        return Some(a);
    }
    macro_rules! t {
        ($($($n:literal)|+ => $f:expr),* $(,)?) => {
            match name { $($($n)|+ => Some(crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize)),)* _ => None }
        };
    }
    t! {
        "_ZNSt3__1plIcNS_11char_traitsIcEENS_9allocatorIcEEEENS_12basic_stringIT_T0_T1_EEPKS6_RKS9_" => s_str_plus,
        "_ZNSt3__112__next_primeEm" => s_next_prime,
        "_ZNSt3__16thread20hardware_concurrencyEv" => s_hw_concurrency,
        "_ZNKSt3__120__vector_base_commonILb1EE20__throw_length_errorEv"
            | "_ZNKSt3__121__basic_string_commonILb1EE20__throw_length_errorEv" => s_length_error,
        "_Znwm" | "_Znam" => s_malloc,
        "_ZdlPv" | "_ZdaPv" | "_ZdlPvSt11align_val_t" => s_free,
        "_ZnwmSt11align_val_t" => s_new_aligned,
        "_ZNSt3__19to_stringEi" => s_to_string_i,
        "_ZNSt3__19to_stringEj" => s_to_string_u,
        "_ZNSt3__19to_stringEm" => s_to_string_ul,
        "__cxa_demangle" => s_demangle,
        "u_charAge" => i_char_age,
        "u_charName" => i_char_name,
        "u_getIntPropertyValue" => i_int_prop,
        "u_getNumericValue" => i_numeric,
        "u_hasBinaryProperty" => i_bin_prop,
        "u_strToLower" => i_to_lower,
        "u_strToUpper" => i_to_upper,
        "u_strToTitle" => i_to_title,
        "ubrk_open" => i_ubrk_open,
        "ubrk_close" => i_ubrk_close,
        "ubrk_following" => i_ubrk_following,
        "ubrk_preceding" => i_ubrk_preceding,
        "ubrk_setText" => i_ubrk_set_text,
        "ubrk_setUText" => i_ubrk_set_utext,
        "unorm2_getNFCInstance" => i_nfc,
        "unorm2_hasBoundaryBefore" => i_boundary,
        "unorm2_normalize" => i_normalize,
        "unorm2_spanQuickCheckYes" => i_span_quick,
        "utext_openUChars" => i_utext_uchars,
        "utext_openUTF8" => i_utext_utf8,
    }
}
