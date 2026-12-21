//! Plain C functions and data symbols of many system frameworks: logging, power sources,
//! displays, keyboard layouts, Core Foundation odds and ends. Devices Windows does not show
//! this way (IOKit, accessibility of other programs) answer "not there".

use super::foundation::{Num, array_items, dict_entries, immortal_string, new_array, new_dict, nsstr, num_ar, num_of, str_ar};
use super::kvc::defaults;
use super::sysfw::{Two, call0, copy_block, data_ar, int, keep_awake, later, one, out, set_slot, singleton, zero};
use super::*;
use crate::macrt::shims::fmt::VaList;

fn dict(e: &[(&str, Id)]) -> Id {
    let v: Vec<(Id, Id)> = e.iter().map(|(k, v)| (str_ar(k), *v)).collect();
    ar(new_dict(&v))
}

// ---------------------------------------------------------------- logging

fn tracing() -> bool {
    static T: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *T.get_or_init(|| std::env::var_os("MACHDOCK_MACRT_TRACE").is_some())
}
extern "sysv64" fn log_impl(_dso: usize, _log: usize, ty: u32, fmt: *const u8, _buf: usize, _n: u32) {
    if tracing() {
        // SAFETY: C string from the guest.
        eprintln!("[os_log {ty}] {}", unsafe { shims::cstring_lossy(fmt) });
    }
}
extern "sysv64" fn log_enabled() -> u8 {
    tracing() as u8
}
extern "sysv64" fn log_create(_s: usize, _c: usize) -> Id {
    retain(singleton(host_class("OS_os_log"), 0))
}

// ---------------------------------------------------------------- power

extern "sysv64" fn ps_info() -> Id {
    new_dict(&[])
}
extern "sysv64" fn ps_list(_i: Id) -> Id {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    // SAFETY: fills the structure.
    let p = unsafe {
        let mut p: SYSTEM_POWER_STATUS = std::mem::zeroed();
        (GetSystemPowerStatus(&mut p) != 0).then_some(p)
    };
    let Some(p) = p.filter(|p| p.BatteryFlag & 128 == 0 && p.BatteryLifePercent <= 100) else { return new_array(&[]) };
    let yes = |b: bool| num_ar(Num::B(b));
    let ac = p.ACLineStatus == 1;
    new_array(&[dict(&[
        ("Type", str_ar("InternalBattery")),
        ("Name", str_ar("InternalBattery-0")),
        ("Transport Type", str_ar("Internal")),
        ("Power Source State", str_ar(if ac { "AC Power" } else { "Battery Power" })),
        ("Current Capacity", int(p.BatteryLifePercent as i64)),
        ("Max Capacity", int(100)),
        ("Is Present", yes(true)),
        ("Is Charging", yes(p.BatteryFlag & 8 != 0)),
        ("Is Charged", yes(ac && p.BatteryLifePercent == 100)),
        ("Time to Empty", int(if p.BatteryLifeTime == u32::MAX { -1 } else { p.BatteryLifeTime as i64 / 60 })),
        ("Time to Full Charge", int(-1)),
    ])])
}
extern "sysv64" fn second(_a: usize, b: usize) -> usize {
    b
}
extern "sysv64" fn ps_remaining() -> f64 {
    -2.0 // unlimited
}
extern "sysv64" fn pm_assert(_ty: Id, _level: u32, _name: Id, id: *mut u32) -> i32 {
    keep_awake(1);
    out(id, 1);
    0
}
extern "sysv64" fn pm_release(_id: u32) -> i32 {
    keep_awake(-1);
    0
}

// ---------------------------------------------------------------- devices (none)

extern "sysv64" fn io_matching(name: *const u8) -> Id {
    // SAFETY: C string from the guest.
    new_dict(&[(str_ar("IOProviderClass"), str_ar(&unsafe { shims::cstring_lossy(name) }))])
}
extern "sysv64" fn io_services(_p: u32, _m: Id, it: *mut u32) -> u32 {
    out(it, 0);
    0
}
extern "sysv64" fn io_unsupported() -> u32 {
    0xE000_02C7
}

// ---------------------------------------------------------------- displays

/// Frames of the screens in Quartz coordinates (from the top left corner of the main screen).
fn screens() -> Vec<Rect> {
    let v: Vec<Rect> = array_items(send0(host_class("NSScreen"), sel!("screens"))).into_iter().map(|s| send_rect0(s, sel!("frame"))).collect();
    let h = v.first().map_or(0.0, |r| r.h);
    v.into_iter().map(|r| Rect { y: h - r.y - r.h, ..r }).collect()
}
extern "sysv64" fn cg_list(max: u32, ids: *mut u32, n: *mut u32) -> i32 {
    let l = screens().len() as u32;
    let l = if ids.is_null() { l } else { l.min(max) };
    if !ids.is_null() {
        for i in 0..l {
            // SAFETY: the guest's array has `max` entries.
            unsafe { ids.add(i as usize).write(i + 1) };
        }
    }
    out(n, l);
    0
}
extern "sysv64" fn cg_bounds(id: u32) -> Rect {
    screens().get(id.max(1) as usize - 1).copied().unwrap_or_default()
}
extern "sysv64" fn cg_is_main(id: u32) -> u32 {
    (id == 1) as u32
}
extern "sysv64" fn cg_wide(id: u32) -> u64 {
    cg_bounds(id).w as u64
}
extern "sysv64" fn cg_high(id: u32) -> u64 {
    cg_bounds(id).h as u64
}
extern "sysv64" fn cg_mm(id: u32) -> Size {
    let r = cg_bounds(id);
    Size { w: r.w * 25.4 / 96.0, h: r.h * 25.4 / 96.0 }
}
extern "sysv64" fn same_id(id: u32) -> u32 {
    id
}
extern "sysv64" fn cg_warp(p: Point) -> i32 {
    if !appkit::test_mode() {
        // SAFETY: plain call.
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::SetCursorPos(p.x as i32, p.y as i32) };
    }
    0
}
extern "sysv64" fn cg_idle(_state: i32, _ty: u32) -> f64 {
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    // SAFETY: fills the structure.
    unsafe {
        let mut l = LASTINPUTINFO { cbSize: 8, dwTime: 0 };
        GetLastInputInfo(&mut l);
        GetTickCount().wrapping_sub(l.dwTime) as f64 / 1000.0
    }
}

// ---------------------------------------------------------------- keyboard layout

extern "sysv64" fn ti_source() -> Id {
    retain(singleton(host_class("TISInputSource"), 0))
}
extern "sysv64" fn ti_sources() -> Id {
    new_array(&[singleton(host_class("TISInputSource"), 0)])
}
extern "sysv64" fn ti_prop(s: Id, key: Id) -> Id {
    let k = nsstr(key);
    let v = match k.as_str() {
        "kTISPropertyUnicodeKeyLayoutData" => data_ar(vec![0; 16]),
        "kTISPropertyInputSourceID" => str_ar("com.apple.keylayout.German"),
        "kTISPropertyLocalizedName" => str_ar("Deutsch"),
        "kTISPropertyInputSourceCategory" => str_ar("kTISCategoryKeyboardInputSource"),
        "kTISPropertyInputSourceType" => str_ar("kTISTypeKeyboardLayout"),
        _ if k.contains("Is") => num_ar(Num::B(true)),
        _ => return 0,
    };
    // Lives as long as the source ("get" rule).
    set_slot(s, sel_intern(k.as_bytes()), v);
    v
}
/// Character of a Mac key code in the user's Windows keyboard layout.
extern "sysv64" fn uc_key(_layout: usize, code: u16, _action: u16, mods: u32, _kb: u32, _opt: u32, dead: *mut u32, max: u64, n: *mut u64, text: *mut u16) -> i32 {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::ToUnicode;
    out(n, 0);
    out(dead, 0);
    let Some(&(vk, _)) = appkit::more::KEYS.iter().find(|k| k.1 == code) else { return 0 };
    let mut st = [0u8; 256];
    if mods & 2 != 0 {
        st[0x10] = 0x80; // shift
    }
    if mods & 8 != 0 {
        (st[0x11], st[0x12]) = (0x80, 0x80); // option = AltGr
    }
    st[0x14] = (mods & 4 != 0) as u8; // caps lock
    let mut b = [0u16; 8];
    // SAFETY: buffers live during the call; flag 4 keeps the keyboard state untouched.
    let r = unsafe { ToUnicode(vk as u32, 0, st.as_ptr(), b.as_mut_ptr(), 8, 4) };
    let r = (r.unsigned_abs() as u64).min(max).min(8);
    if !text.is_null() {
        // SAFETY: the guest's buffer has `max` characters.
        unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), text, r as usize) };
    }
    out(n, r);
    0
}
extern "sysv64" fn kb_type() -> u8 {
    44
}

// ---------------------------------------------------------------- Core Foundation odds and ends

extern "sysv64" fn cfd_ptr(d: Id) -> usize {
    send0(d, sel!("bytes"))
}
extern "sysv64" fn cfd_len(d: Id) -> usize {
    send0(d, sel!("length"))
}
/// SAFETY: `p` holds `n` elements.
unsafe fn items<T: Copy>(p: *const T, n: i64) -> Vec<T> {
    if n <= 0 || p.is_null() { Vec::new() } else { std::slice::from_raw_parts(p, n as usize).to_vec() }
}
extern "sysv64" fn cfd_create(_a: usize, p: *const u8, n: i64) -> Id {
    // SAFETY: the guest names `n` readable bytes.
    retain(data_ar(unsafe { items(p, n) }))
}
extern "sysv64" fn cfa_create(_a: usize, p: *const Id, n: i64, _cb: usize) -> Id {
    // SAFETY: the guest names `n` objects.
    new_array(&unsafe { items(p, n) })
}
fn create_mutable(c: &str) -> Id {
    send0(send0(host_class(c), sel!("alloc")), sel!("init"))
}
extern "sysv64" fn cfa_mutable() -> Id {
    create_mutable("NSMutableArray")
}
extern "sysv64" fn cfa_append(a: Id, v: Id) {
    send1(a, sel!("addObject:"), v);
}
extern "sysv64" fn cfm_create(_a: usize, k: *const Id, v: *const Id, n: i64, _c: usize, _d: usize) -> Id {
    // SAFETY: the guest names `n` keys and values.
    let (k, v) = unsafe { (items(k, n), items(v, n)) };
    let e: Vec<(Id, Id)> = k.into_iter().zip(v).collect();
    new_dict(&e)
}
extern "sysv64" fn cfm_mutable() -> Id {
    create_mutable("NSMutableDictionary")
}
extern "sysv64" fn cfm_get(d: Id, k: Id) -> Id {
    send1(d, sel!("objectForKey:"), k)
}
extern "sysv64" fn cfm_set(d: Id, k: Id, v: Id) {
    send2(d, sel!("setObject:forKey:"), v, k);
}
extern "sysv64" fn cfm_count(d: Id) -> i64 {
    dict_entries(d).len() as i64
}
extern "sysv64" fn cfn_get(n: Id, ty: i64, p: *mut u8) -> u8 {
    let Some(v) = num_of(n) else { return 0 };
    // SAFETY: the guest's variable has the type it names.
    unsafe {
        match ty {
            1 | 7 => p.cast::<i8>().write_unaligned(v.i() as i8),
            2 | 8 => p.cast::<i16>().write_unaligned(v.i() as i16),
            3 | 9 => p.cast::<i32>().write_unaligned(v.i() as i32),
            5 | 12 => p.cast::<f32>().write_unaligned(v.f() as f32),
            6 | 13 | 16 => p.cast::<f64>().write_unaligned(v.f()),
            _ => p.cast::<i64>().write_unaligned(v.i()),
        }
    }
    1
}
extern "sysv64" fn cfb_value(b: Id) -> u8 {
    num_of(b).is_some_and(|n| n.f() != 0.0) as u8
}
extern "sysv64" fn cfb_type() -> u64 {
    21
}
extern "sysv64" fn cfu_create(_a: usize) -> Id {
    retain(send0(host_class("NSUUID"), sel!("UUID")))
}
extern "sysv64" fn cfu_bytes(u: Id) -> u128 {
    super::found2::any(u, |b: &mut [u8; 16]| *b).map_or(0, u128::from_le_bytes)
}
extern "sysv64" fn cfu_string(_a: usize, u: Id) -> Id {
    retain(send0(u, sel!("UUIDString")))
}
extern "sysv64" fn rl_block(_rl: Id, _mode: Id, b: usize) {
    let b = copy_block(b);
    later(move || call0(b));
}
/// Stands for sources, observers, event sources …: something to retain and release.
extern "sysv64" fn token() -> Id {
    create_instance(host_class("CFRunLoopSource"), 0)
}
extern "sysv64" fn pref_get(k: Id, _app: Id) -> Id {
    retain(send1(defaults(0, 0), sel!("objectForKey:"), k))
}
extern "sysv64" fn pref_set(k: Id, v: Id, _app: Id) {
    let d = defaults(0, 0);
    if v == 0 { send1(d, sel!("removeObjectForKey:"), k) } else { send2(d, sel!("setObject:forKey:"), v, k) };
}
extern "sysv64" fn empty_owned() -> Id {
    new_array(&[])
}
extern "sysv64" fn in_rect(p: Point, r: Rect) -> i8 {
    (p.x >= r.x && p.x < r.x + r.w && p.y >= r.y && p.y < r.y + r.h) as i8
}
#[repr(C)]
pub struct Matrix(pub [f64; 16]);
const IDENTITY: [f64; 16] = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];
extern "sysv64" fn t3_move(x: f64, y: f64, z: f64) -> Matrix {
    let mut m = IDENTITY;
    (m[12], m[13], m[14]) = (x, y, z);
    Matrix(m)
}
extern "sysv64" fn t3_scale(x: f64, y: f64, z: f64) -> Matrix {
    let mut m = IDENTITY;
    (m[0], m[5], m[10]) = (x, y, z);
    Matrix(m)
}

// ---------------------------------------------------------------- results of things that are not there

extern "sysv64" fn sec_missing() -> i32 {
    -25300 // errSecItemNotFound
}
extern "sysv64" fn sec_copy(_q: Id, out: *mut Id) -> i32 {
    if !out.is_null() {
        // SAFETY: the caller's result variable; some programs use it whatever we return.
        unsafe { *out = 0 };
    }
    sec_missing()
}
extern "sysv64" fn sec_unavailable() -> i32 {
    -25291 // errSecNotAvailable
}
extern "sysv64" fn sec_random(_r: usize, n: usize, p: *mut u8) -> i32 {
    // SAFETY: the guest's buffer has `n` bytes.
    let b = unsafe { std::slice::from_raw_parts_mut(p, n) };
    if getrandom::fill(b).is_ok() { 0 } else { -1 }
}
extern "sysv64" fn net_flags(_r: Id, f: *mut u32) -> u8 {
    out(f, 2); // reachable
    1
}
extern "sysv64" fn ax_fail() -> i32 {
    -25211 // kAXErrorAPIDisabled
}
extern "sysv64" fn os_err() -> i32 {
    -600 // procNotFound
}

// ---------------------------------------------------------------- Objective-C runtime additions

extern "sysv64" fn o_allocate_pair(sup: usize, name: *const u8, _extra: usize) -> usize {
    // SAFETY: C string from the guest.
    let n = unsafe { shims::cstring_lossy(name) };
    rt(|r| if r.class_named(&n) != 0 { 0 } else { r.add_class(&n, sup, false, &[], &[]) })
}
extern "sysv64" fn o_get_ivar(o: Id, iv: *const *const i32) -> usize {
    if o == 0 || iv.is_null() {
        return 0;
    }
    // SAFETY: ivar_t starts with the pointer to the variable's offset.
    unsafe { *((o + **iv as usize) as *const usize) }
}
extern "sysv64" fn o_set_ivar(o: Id, iv: *const *const i32, v: usize) {
    if o != 0 && !iv.is_null() {
        // SAFETY: as above.
        unsafe { *((o + **iv as usize) as *mut usize) = v }
    }
}
extern "sysv64" fn o_indexed(o: Id) -> usize {
    let c = class_of(o);
    o + rt(|r| r.classes.get(&c).map_or(8, |c| c.instance_size))
}
extern "sysv64" fn no_description() -> Two {
    Two(0, 0)
}

// ---------------------------------------------------------------- sscanf

/// SAFETY: `s` and `fmt` are C strings; `va` holds one pointer per stored conversion.
pub unsafe fn scan(s: *const u8, fmt: *const u8, va: &mut VaList) -> i64 {
    let (s, f) = (shims::cstr(s), shims::cstr(fmt));
    let (mut i, mut j, mut n) = (0usize, 0usize, 0i64);
    let space = |c: u8| c.is_ascii_whitespace();
    let skip_space = |i: &mut usize| {
        while *i < s.len() && space(s[*i]) {
            *i += 1;
        }
    };
    while j < f.len() {
        let c = f[j];
        j += 1;
        if space(c) {
            skip_space(&mut i);
            continue;
        }
        if c != b'%' {
            if s.get(i) != Some(&c) {
                return if i >= s.len() && n == 0 { -1 } else { n };
            }
            i += 1;
            continue;
        }
        let skip = f.get(j) == Some(&b'*');
        j += skip as usize;
        let mut width = 0usize;
        while f.get(j).is_some_and(|c| c.is_ascii_digit()) {
            width = width * 10 + (f[j] - b'0') as usize;
            j += 1;
        }
        let mut size = 4;
        while let Some(m) = f.get(j).filter(|c| b"hlqjztL".contains(c)) {
            size = if *m == b'h' { size / 2 } else { 8 };
            j += 1;
        }
        let Some(&k) = f.get(j) else { return n };
        j += 1;
        if !b"cn[".contains(&k) {
            skip_space(&mut i);
        }
        if k == b'n' {
            (va.gp() as usize as *mut i32).write_unaligned(i as i32);
            continue;
        }
        if i >= s.len() {
            return if n == 0 { -1 } else { n };
        }
        let max = match (width, k) {
            (0, b'c') => 1,
            (0, _) => usize::MAX,
            (w, _) => w,
        };
        let rest = &s[i..s.len().min(i.saturating_add(max))];
        match k {
            b'd' | b'i' | b'u' | b'x' | b'X' | b'o' | b'p' => {
                let sign = matches!(rest.first(), Some(b'-' | b'+')) as usize;
                let hex = rest.len() > sign + 2 && rest[sign] == b'0' && rest[sign + 1] | 32 == b'x' && b"ixXp".contains(&k);
                let radix = if hex || b"xXp".contains(&k) { 16 } else if k == b'o' { 8 } else { 10 };
                let st = sign + 2 * hex as usize;
                let e = st + rest[st..].iter().take_while(|c| (**c as char).is_digit(radix)).count();
                if e == st {
                    return n;
                }
                let v = u64::from_str_radix(&String::from_utf8_lossy(&rest[st..e]), radix).unwrap_or(u64::MAX);
                let v = if rest[0] == b'-' { v.wrapping_neg() } else { v };
                i += e;
                if !skip {
                    let p = va.gp() as usize as *mut u8;
                    std::ptr::copy_nonoverlapping(v.to_le_bytes().as_ptr(), p, if k == b'p' { 8 } else { size });
                    n += 1;
                }
            }
            b'f' | b'g' | b'e' | b'a' | b'E' | b'G' => {
                let t = rest.iter().take_while(|c| b"+-.0123456789eE".contains(c)).count();
                let Some((e, v)) = (1..=t).rev().find_map(|e| Some((e, std::str::from_utf8(&rest[..e]).ok()?.parse::<f64>().ok()?))) else { return n };
                i += e;
                if !skip {
                    let p = va.gp() as usize;
                    if size == 8 { (p as *mut f64).write_unaligned(v) } else { (p as *mut f32).write_unaligned(v as f32) }
                    n += 1;
                }
            }
            b's' | b'c' | b'[' => {
                let e = if k == b'c' {
                    rest.len()
                } else if k == b's' {
                    rest.iter().take_while(|c| !space(**c)).count()
                } else {
                    let not = f.get(j) == Some(&b'^');
                    j += not as usize;
                    let st = j;
                    j += (f.get(j) == Some(&b']')) as usize;
                    while f.get(j).is_some_and(|c| *c != b']') {
                        j += 1;
                    }
                    let set = &f[st..j.min(f.len())];
                    j += 1;
                    let range = |a: usize, c: u8| set.get(a + 1) == Some(&b'-') && set.get(a + 2).is_some_and(|z| set[a] <= c && c <= *z);
                    let has = |c: u8| (0..set.len()).any(|a| set[a] == c || range(a, c));
                    rest.iter().take_while(|c| has(**c) != not).count()
                };
                if e == 0 {
                    return n;
                }
                if !skip {
                    let p = va.gp() as usize as *mut u8;
                    std::ptr::copy_nonoverlapping(rest.as_ptr(), p, e);
                    if k != b'c' {
                        *p.add(e) = 0;
                    }
                    n += 1;
                }
                i += e;
            }
            b'%' if rest[0] == b'%' => i += 1,
            _ => return n,
        }
    }
    n
}

// ---------------------------------------------------------------- tables

pub fn function_symbol(name: &str) -> Option<usize> {
    macro_rules! t {
        ($($($n:literal)|+ => $f:expr),* $(,)?) => {
            match name { $($($n)|+ => Some(crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize)),)* _ => None }
        };
    }
    t! {
        "_os_log_impl" | "_os_log_error_impl" | "_os_log_debug_impl" | "_os_log_fault_impl" => log_impl,
        "os_log_type_enabled" => log_enabled, "os_log_create" => log_create,
        "os_signpost_enabled" | "_os_signpost_emit_with_name_impl" | "os_signpost_id_generate" | "_os_signpost_emit_unreliably_with_name_impl" => zero,

        "IOPSCopyPowerSourcesInfo" => ps_info, "IOPSCopyPowerSourcesList" => ps_list, "IOPSGetPowerSourceDescription" => second,
        "IOPSGetTimeRemainingEstimate" => ps_remaining,
        "IOPMAssertionCreateWithName" => pm_assert, "IOPMAssertionRelease" => pm_release, "IOPMAssertionDeclareUserActivity" => zero,
        "IOPMCopyCPUPowerStatus" | "IOPMGetThermalWarningLevel" | "IORegistryEntryCreateCFProperties" | "IORegistryEntryGetParentEntry"
            | "IORegistryEntryGetName" | "IORegistryEntryGetChildIterator" | "IOServiceOpen" | "IOConnectCallStructMethod" | "IOConnectCallMethod"
            | "IOFBCopyI2CInterfaceForBus" | "IOFBGetI2CInterfaceCount" | "IORegistryEntryGetRegistryEntryID" | "IOServiceAddMatchingNotification"
            | "IOServiceAddInterestNotification" => io_unsupported,
        "IOServiceMatching" | "IOServiceNameMatching" => io_matching, "IOServiceGetMatchingServices" | "IORegistryCreateIterator" => io_services,
        "IOServiceGetMatchingService" | "IOIteratorNext" | "IOObjectRelease" | "IOObjectRetain" | "IORegistryEntryCreateCFProperty" | "IOServiceClose"
            | "IORegistryEntrySearchCFProperty" | "IONotificationPortSetDispatchQueue" | "IONotificationPortDestroy" | "IORegistryEntryFromPath" => zero,
        "IOPSNotificationCreateRunLoopSource" | "IOPSCreateLimitedPowerNotification" | "IONotificationPortCreate" | "IONotificationPortGetRunLoopSource"
            | "CGEventSourceCreate" | "CFRunLoopObserverCreateWithHandler" | "CFRunLoopObserverCreate" | "SCNetworkReachabilityCreateWithAddress"
            | "SCNetworkReachabilityCreateWithName" | "AXUIElementCreateSystemWide" | "AXUIElementCreateApplication" => token,

        "CGMainDisplayID" => one, "CGGetActiveDisplayList" | "CGGetOnlineDisplayList" => cg_list, "CGDisplayBounds" => cg_bounds,
        "CGDisplayIsMain" => cg_is_main, "CGDisplayPixelsWide" => cg_wide, "CGDisplayPixelsHigh" => cg_high, "CGDisplayScreenSize" => cg_mm,
        "CGDisplayUnitNumber" | "CGDisplaySerialNumber" | "CGDisplayModelNumber" | "CGDisplayVendorNumber" => same_id,
        "CGDisplayIsBuiltin" | "CGDisplayIsInHWMirrorSet" | "CGDisplayIsInMirrorSet" | "CGDisplayMirrorsDisplay" | "CGDisplayIsAsleep"
            | "CGDisplayRegisterReconfigurationCallback" | "CGDisplayRemoveReconfigurationCallback" | "CGDisplayRestoreColorSyncSettings"
            | "CGAssociateMouseAndMouseCursorPosition" | "CGDisplayHideCursor" | "CGDisplayShowCursor" | "CGShieldingWindowLevel" | "CGWindowLevelForKey"
            | "CGEventSourceSetLocalEventsFilterDuringSuppressionState" | "CGEventSourceKeyState" | "CGEventSourceButtonState" | "CGEventSourceFlagsState"
            | "CGSessionCopyCurrentDictionary" | "CGWindowListCreateImage" | "CGWindowListCreateDescriptionFromArray" | "CGSMainConnectionID"
            | "_CGSDefaultConnection" | "CGSCopySpacesForWindows" | "CGSCopyManagedDisplaySpaces" => zero,
        "CGDisplayIsActive" | "CGDisplayIsOnline" | "CGPreflightScreenCaptureAccess" | "CGRequestScreenCaptureAccess" => one,
        "CGWarpMouseCursorPosition" => cg_warp, "CGEventSourceSecondsSinceLastEventType" => cg_idle,

        "TISCopyCurrentASCIICapableKeyboardLayoutInputSource" | "TISCopyCurrentKeyboardLayoutInputSource" | "TISCopyCurrentKeyboardInputSource"
            | "TISCopyCurrentASCIICapableKeyboardInputSource" => ti_source,
        "TISCreateInputSourceList" => ti_sources, "TISGetInputSourceProperty" => ti_prop, "UCKeyTranslate" => uc_key, "LMGetKbdType" => kb_type,
        "TISSelectInputSource" | "PushSymbolicHotKeyMode" | "PopSymbolicHotKeyMode" | "AddEventTypesToHandler" | "RemoveEventTypesFromHandler" => zero,
        "GetProcessForPID" | "GetNextProcess" | "GetProcessInformation" | "SetFrontProcess" | "GetFrontProcess" | "SetFrontProcessWithOptions"
            | "AudioObjectGetPropertyData" | "AudioObjectGetPropertyDataSize" | "AudioObjectSetPropertyData" | "AudioObjectIsPropertySettable"
            | "AudioObjectAddPropertyListener" | "AudioObjectAddPropertyListenerBlock" | "AudioObjectRemovePropertyListener"
            | "AudioHardwareCreateAggregateDevice" | "AudioHardwareDestroyAggregateDevice" => os_err,
        "AudioObjectHasProperty" => zero,

        "CFDataGetBytePtr" | "CFDataGetMutableBytePtr" => cfd_ptr, "CFDataGetLength" => cfd_len, "CFDataCreate" => cfd_create,
        "CFArrayCreate" => cfa_create, "CFArrayCreateMutable" => cfa_mutable, "CFArrayAppendValue" => cfa_append,
        "CFDictionaryCreate" => cfm_create, "CFDictionaryCreateMutable" => cfm_mutable, "CFDictionaryGetValue" => cfm_get,
        "CFDictionarySetValue" | "CFDictionaryAddValue" => cfm_set, "CFDictionaryGetCount" => cfm_count,
        "CFNumberGetValue" => cfn_get, "CFBooleanGetValue" => cfb_value, "CFBooleanGetTypeID" => cfb_type,
        "CFUUIDCreate" => cfu_create, "CFUUIDCreateString" => cfu_string, "CFUUIDGetUUIDBytes" => cfu_bytes, "NSSetUncaughtExceptionHandler" | "NSGetUncaughtExceptionHandler" => zero, "CFRunLoopPerformBlock" => rl_block,
        "CFRunLoopAddObserver" | "CFRunLoopRemoveObserver" | "CFRunLoopObserverInvalidate" => zero,
        "CFPreferencesCopyAppValue" => pref_get, "CFPreferencesSetAppValue" => pref_set, "CFPreferencesAppSynchronize" => one,
        "SMCopyAllJobDictionaries" => empty_owned, "SMLoginItemSetEnabled" => zero,
        "NSMouseInRect" | "NSPointInRect" => in_rect,
        "NSDisableScreenUpdates" | "NSEnableScreenUpdates" | "NSSetFocusRingStyle" | "NSAccessibilityPostNotification"
            | "NSAccessibilityPostNotificationWithUserInfo" => zero,
        "CATransform3DMakeTranslation" => t3_move, "CATransform3DMakeScale" => t3_scale,

        "SecItemCopyMatching" => sec_copy, "SecItemUpdate" | "SecItemDelete" => sec_missing, "SecItemAdd" => sec_unavailable,
        "SecCopyErrorMessageString" => zero, "SecRandomCopyBytes" => sec_random, "SCNetworkReachabilityGetFlags" => net_flags,
        "SCNetworkReachabilitySetCallback" | "SCNetworkReachabilityScheduleWithRunLoop" | "SCNetworkReachabilityUnscheduleFromRunLoop"
            | "SCNetworkReachabilitySetDispatchQueue" => one,
        "AXUIElementCopyAttributeValue" | "AXUIElementCopyAttributeNames" | "AXUIElementSetAttributeValue" | "AXUIElementPerformAction"
            | "AXUIElementIsAttributeSettable" | "AXUIElementGetPid" | "AXUIElementCopyMultipleAttributeValues" | "AXUIElementCopyElementAtPosition"
            | "AXObserverCreate" | "AXObserverAddNotification" | "AXObserverRemoveNotification" | "AXUIElementSetMessagingTimeout"
            | "_AXUIElementGetWindow" => ax_fail,
        "AXValueGetValue" | "AXValueGetType" | "AXValueCreate" | "AXValueGetTypeID" | "AXUIElementGetTypeID" | "AXObserverGetRunLoopSource" => zero,

        "objc_allocateClassPair" => o_allocate_pair, "objc_registerClassPair" | "objc_disposeClassPair" => zero, "object_getIvar" => o_get_ivar,
        "object_setIvar" => o_set_ivar, "object_getIndexedIvars" => o_indexed, "class_addProperty" => one,
        "class_getIvarLayout" | "property_copyAttributeList" | "objc_copyClassNamesForImage" => zero,
        "protocol_getMethodDescription" => no_description, "_objc_autoreleasePoolPush" => o_pool_push, "_objc_autoreleasePoolPop" => o_pool_pop,
        "sscanf" => shims::asm::t_sscanf,
    }
}

static ZEROS: [u64; 64] = [0; 64];
/// Font weights, then the Core Foundation epoch and version (macOS 10.14.4).
static NUMBERS: [f64; 13] = [-0.8, -0.6, -0.4, 0.0, 0.23, 0.3, 0.4, 0.56, 0.62, 978_307_200.0, 1575.23, -1.0, 1575.23];
const WEIGHTS: [&str; 9] = ["UltraLight", "Thin", "Light", "Regular", "Medium", "Semibold", "Bold", "Heavy", "Black"];
static IDENTITY3D: [f64; 16] = IDENTITY;

/// Value of a string constant, for names that follow a framework's rule.
fn text_constant(name: &str) -> Option<String> {
    let inner = |s: &str| name.strip_suffix(s)?.strip_prefix("NS").filter(|n| !n.is_empty());
    if let Some(n) = inner("BindingOption") {
        return Some(format!("NS{n}"));
    }
    if let Some(n) = inner("Binding") {
        return Some(format!("{}{}", n[..1].to_lowercase(), &n[1..]));
    }
    if let Some(f) = name.strip_prefix("kCAMediaTimingFunction") {
        return Some(format!("{}{}", f[..1].to_lowercase(), &f[1..]));
    }
    if let Some(n) = name.strip_prefix("kCFBundle").and_then(|n| n.strip_suffix("Key")) {
        return Some(format!("CFBundle{n}"));
    }
    if let Some(n) = name.strip_prefix("kCGImageProperty").filter(|n| ["PixelWidth", "PixelHeight", "Depth", "DPIWidth", "DPIHeight", "ColorModel", "Orientation"].contains(n)) {
        return Some(n.to_string());
    }
    let k = name.strip_prefix('k').is_some_and(|n| n.starts_with(|c: char| c.is_ascii_uppercase()));
    let ns = name.starts_with("NS")
        && (["NSAppearanceName", "NSToolbar", "NSTouchBar", "NSHTTPCookie", "NSFontTextStyle", "NSImageHint", "NSAccessibility", "NSDataDeallocator", "NSPasteboardName", "NSFontDescriptorSystemDesign", "NSMetadataQuery", "NSPrint", "NSTextContentType", "NSStringTransform"].iter().any(|p| name.starts_with(p))
            || ["ResumeData", "Marker", "Subrole", "ColorSpace", "PboardType", "DocumentOption", "DocumentType", "Name", "Arguments"].iter().any(|s| name.ends_with(s)));
    (k || ns).then(|| name.to_string())
}
fn fixed(name: &str) -> Option<usize> {
    let number = |i: usize| &raw const NUMBERS[i] as usize;
    if let Some(w) = name.strip_prefix("NSFontWeight") {
        return WEIGHTS.iter().position(|x| *x == w).map(number);
    }
    Some(match name {
        "kCFAbsoluteTimeIntervalSince1970" => number(9),
        "kCFCoreFoundationVersionNumber" => number(10),
        "NSViewNoIntrinsicMetric" | "NSViewNoInstrinsicMetric" | "NSSplitViewItemUnspecifiedDimension" => number(11),
        "NSFoundationVersionNumber" => number(12),
        "kCFTypeArrayCallBacks" | "kCFTypeDictionaryKeyCallBacks" | "kCFTypeDictionaryValueCallBacks" | "kCFTypeSetCallBacks"
        | "kCFCopyStringDictionaryKeyCallBacks" | "kIOMasterPortDefault" | "kIOMainPortDefault" | "NSEdgeInsetsZero" | "kSecRandomDefault" => {
            &raw const ZEROS as usize
        }
        "CATransform3DIdentity" => &raw const IDENTITY3D as usize,
        _ => return None,
    })
}
const OBJECTS: [&str; 8] =
    ["_os_log_default", "_os_log_disabled", "__NSArray0__struct", "__NSDictionary0__struct", "__NSArray0__", "__NSDictionary0__", "__kCFBooleanTrue", "__kCFBooleanFalse"];

/// Data symbols nobody else knows.
pub fn data_symbol(name: &str) -> Option<usize> {
    if let Some(a) = fixed(name) {
        return Some(a);
    }
    let empty = |list: bool| {
        let o = if list { new_array(&[]) } else { new_dict(&[]) };
        rt(|r| r.rc.remove(&o));
        o
    };
    // The address of the first ones is the object itself.
    let a = match name {
        "_os_log_default" | "_os_log_disabled" => singleton(host_class("OS_os_log"), 0),
        "__NSArray0__struct" => empty(true),
        "__NSDictionary0__struct" => empty(false),
        "__kCFBooleanTrue" => foundation::immortal_bool(true),
        "__kCFBooleanFalse" => foundation::immortal_bool(false),
        "__NSArray0__" => cell(empty(true)),
        "__NSDictionary0__" => cell(empty(false)),
        _ => cell(immortal_string(&text_constant(name)?)),
    };
    let key = sysfw::leak(name.to_string());
    rt(|r| r.string_consts.insert(key, a));
    Some(a)
}
fn cell(v: usize) -> usize {
    Box::leak(Box::new(v)) as *mut usize as usize
}
pub fn knows(name: &str) -> bool {
    fixed(name).is_some() || text_constant(name).is_some() || OBJECTS.contains(&name)
}
