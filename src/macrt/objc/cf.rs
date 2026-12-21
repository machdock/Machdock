//! CoreFoundation strings (toll-free bridged NSString) and the Objective-C runtime
//! functions the Swift runtime needs.

use super::*;
use foundation::{immortal_string, new_string, nsstr};
use std::sync::atomic::{AtomicUsize, Ordering};

const ENC_UTF16: u32 = 0x100;
const ENC_UTF16BE: u32 = 0x1000_0100;
const ENC_UTF16LE: u32 = 0x1400_0100;
const ENC_UTF8: u32 = 0x0800_0100;
const ENC_ASCII: u32 = 0x600;

fn u16s(o: Id) -> Vec<u16> {
    nsstr(o).encode_utf16().collect()
}
fn sub(o: Id, loc: i64, len: i64) -> Vec<u16> {
    let u = u16s(o);
    let a = (loc.max(0) as usize).min(u.len());
    let b = a.saturating_add(len.max(0) as usize).min(u.len());
    u[a..b].to_vec()
}

extern "sysv64" fn cf_str_len(o: Id) -> i64 {
    u16s(o).len() as i64
}
extern "sysv64" fn cf_str_char(o: Id, i: i64) -> u16 {
    u16s(o).get(i as usize).copied().unwrap_or(0)
}
extern "sysv64" fn cf_str_chars(o: Id, loc: i64, len: i64, out: *mut u16) {
    let v = sub(o, loc, len);
    // SAFETY: guest buffer of `len` UTF-16 units.
    unsafe { std::ptr::copy_nonoverlapping(v.as_ptr(), out, v.len()) }
}
extern "sysv64" fn cf_null() -> usize {
    0
}
extern "sysv64" fn cf_str_copy(_a: usize, o: Id) -> Id {
    if foundation::is_str(o) { new_string(&nsstr(o)) } else { retain(o) }
}
extern "sysv64" fn cf_str_sub(_a: usize, o: Id, loc: i64, len: i64) -> Id {
    new_string(&String::from_utf16_lossy(&sub(o, loc, len)))
}
extern "sysv64" fn cf_str_with_bytes(_a: usize, p: *const u8, n: i64, enc: u32, _ext: u8) -> Id {
    let b = if n <= 0 || p.is_null() {
        &[][..]
    } else {
        // SAFETY: guest buffer of n bytes.
        unsafe { std::slice::from_raw_parts(p, n as usize) }
    };
    let units = |be: bool| -> Vec<u16> {
        b.as_chunks::<2>().0.iter().map(|c| if be { u16::from_be_bytes(*c) } else { u16::from_le_bytes(*c) }).collect()
    };
    let s = match enc {
        ENC_UTF16 | ENC_UTF16LE => String::from_utf16_lossy(&units(false)),
        ENC_UTF16BE => String::from_utf16_lossy(&units(true)),
        ENC_UTF8 | ENC_ASCII => match std::str::from_utf8(b) {
            Ok(s) => s.to_string(),
            Err(_) => return 0,
        },
        _ => b.iter().map(|&c| c as char).collect(),
    };
    new_string(&s)
}
extern "sysv64" fn cf_str_with_chars(_a: usize, p: *const u16, n: i64) -> Id {
    if n <= 0 || p.is_null() {
        return new_string("");
    }
    // SAFETY: guest buffer of n UTF-16 units.
    new_string(&String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n as usize) }))
}
/// Returns the number of UTF-16 units converted.
extern "sysv64" fn cf_str_bytes(
    o: Id,
    loc: i64,
    len: i64,
    enc: u32,
    loss: u8,
    _ext: u8,
    buf: *mut u8,
    max: i64,
    used: *mut i64,
) -> i64 {
    let v = sub(o, loc, len);
    let mut out: Vec<u8> = Vec::new();
    let mut done = 0i64;
    let max = if buf.is_null() { usize::MAX } else { max.max(0) as usize };
    for r in char::decode_utf16(v.iter().copied()) {
        let c = r.unwrap_or('\u{FFFD}');
        let mut piece = Vec::new();
        match enc {
            ENC_UTF8 => piece.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes()),
            ENC_UTF16 | ENC_UTF16LE => c.encode_utf16(&mut [0; 2]).iter().for_each(|u| piece.extend(u.to_le_bytes())),
            ENC_UTF16BE => c.encode_utf16(&mut [0; 2]).iter().for_each(|u| piece.extend(u.to_be_bytes())),
            _ if (c as u32) < if enc == ENC_ASCII { 128 } else { 256 } => piece.push(c as u8),
            _ if loss != 0 => piece.push(loss),
            _ => break,
        }
        if out.len() + piece.len() > max {
            break;
        }
        out.extend(piece);
        done += c.len_utf16() as i64;
    }
    // SAFETY: guest buffer of at least `max` bytes, optional out-pointer.
    unsafe {
        if !buf.is_null() {
            std::ptr::copy_nonoverlapping(out.as_ptr(), buf, out.len());
        }
        if !used.is_null() {
            *used = out.len() as i64;
        }
    }
    done
}
fn cmp(a: &str, b: &str, opts: u64) -> i64 {
    let (a, b) = if opts & 1 != 0 { (a.to_lowercase(), b.to_lowercase()) } else { (a.to_string(), b.to_string()) };
    a.encode_utf16().cmp(b.encode_utf16()) as i64
}
extern "sysv64" fn cf_str_cmp(a: Id, b: Id, opts: u64) -> i64 {
    cmp(&nsstr(a), &nsstr(b), opts)
}
extern "sysv64" fn cf_str_cmp_range(a: Id, b: Id, loc: i64, len: i64, opts: u64, _locale: usize) -> i64 {
    cmp(&String::from_utf16_lossy(&sub(a, loc, len)), &nsstr(b), opts)
}
extern "sysv64" fn cf_hash_cstr(p: *const u8, n: i64) -> u64 {
    // SAFETY: guest buffer of n ASCII bytes.
    let s = unsafe { std::slice::from_raw_parts(if n <= 0 { std::ptr::NonNull::dangling().as_ptr() } else { p }, n.max(0) as usize) };
    foundation::hash_str(&String::from_utf8_lossy(s))
}
extern "sysv64" fn cf_hash_str(o: Id) -> u64 {
    foundation::hash_str(&nsstr(o))
}
extern "sysv64" fn cf_str_type() -> u64 {
    7
}
extern "sysv64" fn cf_type(o: Id) -> u64 {
    match () {
        _ if foundation::is_str(o) => 7,
        _ if is_kind(o, "NSNumber") => 22,
        _ if is_kind(o, "NSArray") => 19,
        _ if is_kind(o, "NSDictionary") => 18,
        _ if is_kind(o, "NSSet") => 17,
        _ if is_kind(o, "NSData") => 20,
        _ if is_kind(o, "NSURL") => 29,
        _ if is_kind(o, "NSDate") => 42,
        _ if is_kind(o, "NSUUID") => 43,
        _ => 1,
    }
}
extern "sysv64" fn cf_time() -> f64 {
    let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    d.as_secs_f64() - 978_307_200.0
}
extern "sysv64" fn cf_equal(a: Id, b: Id) -> u8 {
    foundation::objects_equal(a, b) as u8
}
extern "sysv64" fn cf_hash(a: Id) -> u64 {
    send0(a, sel!("hash")) as u64
}

// ---------------------------------------------------------------- objc4 functions

/// Bounds for class records created at run time by the Swift runtime (heap memory).
const ANYWHERE: Img = Img { base: 0x1_0000, end: 0x7FFF_FFFE_0000 };

/// (Re-)reads the class record at `cls` after the Swift runtime has completed it.
/// Classes a compiler laid out completely (prespecialised generics) are in no class list:
/// they are announced with their first message.
pub fn realize_static(cls: usize, depth: u32) -> bool {
    if cls == 0 || depth > 32 || !crate::macrt::images::contains(cls) {
        return false;
    }
    // SAFETY: inside a loaded image; class_t is {isa, superclass, …}.
    let (isa, sup) = unsafe { (*(cls as *const usize), *((cls + 8) as *const usize)) };
    if !crate::macrt::images::contains(isa) {
        return false;
    }
    if sup != 0 && !rt(|r| r.classes.contains_key(&sup)) && !realize_static(sup, depth + 1) {
        return false;
    }
    realize_dynamic(cls) != 0
}
fn realize_dynamic(cls: usize) -> usize {
    if cls == 0 {
        return 0;
    }
    let r = rt(|r| {
        let meta = r.isa_of_class(cls);
        let old = (r.classes.remove(&cls), r.classes.remove(&meta));
        let res = realize(r, &ANYWHERE, cls, 0);
        if res.is_ok() {
            // Keep methods that categories or class_addMethod attached before.
            for (c, o) in [(cls, old.0), (meta, old.1)] {
                if let (Some(n), Some(o)) = (r.classes.get_mut(&c), o) {
                    n.initialized = o.initialized;
                    for (s, i) in o.methods {
                        n.methods.entry(s).or_insert(i);
                    }
                }
            }
        }
        r.flush_cache();
        res
    });
    if let Err(e) = r {
        fatal(&format!("Eine Swift-Klasse konnte nicht angemeldet werden: {e}"));
    }
    cls
}
extern "sysv64" fn o_realize_swift(cls: usize, _previously: usize) -> usize {
    realize_dynamic(cls)
}
extern "sysv64" fn o_read_class_pair(cls: usize, _info: usize) -> usize {
    realize_dynamic(cls)
}
extern "sysv64" fn o_class_set_super(cls: usize, sup: usize) -> usize {
    rt(|r| {
        let (m, sm) = (r.isa_of_class(cls), r.isa_of_class(sup));
        let old = r.classes.get(&cls).map_or(0, |c| c.sup);
        for (c, s) in [(cls, sup), (m, sm)] {
            if let Some(ci) = r.classes.get_mut(&c) {
                ci.sup = s;
                // SAFETY: class_t.superclass of a registered, writable class record.
                unsafe { *((c + 8) as *mut usize) = s };
            }
        }
        r.flush_cache();
        old
    })
}
extern "sysv64" fn o_class_image_name(_cls: usize) -> usize {
    0
}
extern "sysv64" fn o_zero() -> usize {
    0
}
extern "sysv64" fn o_construct(cls: usize, mem: usize) -> Id {
    if cls == 0 || mem == 0 {
        return 0;
    }
    // SAFETY: caller-provided zeroed instance memory.
    unsafe { *(mem as *mut usize) = cls };
    if responds(mem, sel!(".cxx_construct")) {
        send0(mem, sel!(".cxx_construct"));
    }
    mem
}
extern "sysv64" fn o_destruct(o: Id) -> Id {
    if o != 0 {
        destruct_instance(o);
    }
    o
}
extern "sysv64" fn o_get_protocol(name: *const u8) -> usize {
    // SAFETY: C string from the guest.
    let n = unsafe { shims::cstring_lossy(name) };
    rt(|r| r.protocols.get(&n).copied()).unwrap_or(0)
}
extern "sysv64" fn o_protocol_name(p: usize) -> usize {
    if p == 0 {
        return 0;
    }
    // SAFETY: protocol_t pointer; name at offset 8.
    unsafe { *((p + 8) as *const usize) }
}
extern "sysv64" fn o_protocol_conforms(p: usize, q: usize) -> i8 {
    if p == 0 || q == 0 {
        return 0;
    }
    let want = protocol_name(q);
    let mut names = vec![protocol_name(p)];
    // SAFETY: protocol_t: list of adopted protocols at offset 16.
    read_protocol_names(&ANYWHERE, unsafe { *((p + 16) as *const usize) }, &mut names, 0);
    names.contains(&want) as i8
}
extern "sysv64" fn o_protocol_equal(p: usize, q: usize) -> i8 {
    (p == q || protocol_name(p) == protocol_name(q)) as i8
}

/// Installed `objc_setHook_getClass` hook (0 = none).
static HOOK: AtomicUsize = AtomicUsize::new(0);
extern "sysv64" fn no_hook(_name: *const u8, _out: *mut usize) -> i8 {
    0
}
extern "sysv64" fn o_set_hook(new: usize, old: *mut usize) {
    let prev = HOOK.swap(new, Ordering::SeqCst);
    if !old.is_null() {
        // SAFETY: guest out-pointer.
        unsafe { *old = if prev == 0 { crate::macrt::arm::sig::note(file!(), stringify!(no_hook), no_hook as *const () as usize) } else { prev } };
    }
}
extern "sysv64" fn o_set_image_hook(_new: usize, old: *mut usize) {
    if !old.is_null() {
        // SAFETY: guest out-pointer.
        unsafe { *old = crate::macrt::arm::sig::note(file!(), stringify!(no_hook), no_hook as *const () as usize) };
    }
}
/// Asks the Swift runtime for a class that is not registered (mangled names).
pub fn class_from_hook(name: *const u8) -> usize {
    let h = HOOK.load(Ordering::SeqCst);
    if h == 0 || name.is_null() {
        return 0;
    }
    let mut out = 0usize;
    // SAFETY: objc_hook_getClass signature.
    let f: extern "sysv64" fn(*const u8, *mut usize) -> i8 = unsafe { std::mem::transmute(h) };
    if f(name, &mut out) != 0 { out } else { 0 }
}

extern "sysv64" fn o_root_retain(o: Id) -> Id {
    root_retain(o);
    o
}
extern "sysv64" fn o_root_release(o: Id) {
    root_release(o);
}

// ---------------------------------------------------------------- methods and protocols

extern "sysv64" fn o_class_add_protocol(cls: usize, p: usize) -> i8 {
    let n = super::protocol_name(p);
    super::rt(|r| {
        let Some(ci) = r.classes.get_mut(&cls) else { return 0 };
        if ci.protocols.contains(&n) {
            return 0;
        }
        ci.protocols.push(n);
        1
    })
}
/// What a guest `Method` points to: the class that implements it and the selector.
struct MethodRef {
    cls: usize,
    sel: usize,
}
static METHODS: std::sync::Mutex<std::collections::BTreeMap<(usize, usize), usize>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());
pub extern "sysv64" fn o_get_method(cls: usize, sel: usize) -> usize {
    let owner = super::rt(|r| {
        let mut c = cls;
        while c != 0 {
            let ci = r.classes.get(&c)?;
            if ci.methods.contains_key(&sel) {
                return Some(c);
            }
            c = ci.sup;
        }
        None
    });
    let Some(c) = owner else { return 0 };
    let mut m = METHODS.lock().unwrap_or_else(|e| e.into_inner());
    *m.entry((c, sel)).or_insert_with(|| Box::into_raw(Box::new(MethodRef { cls: c, sel })) as usize)
}
extern "sysv64" fn o_get_class_method(cls: usize, sel: usize) -> usize {
    if cls == 0 {
        return 0;
    }
    o_get_method(super::o_object_get_class(cls), sel)
}
fn method(m: usize) -> Option<&'static MethodRef> {
    let known = METHODS.lock().unwrap_or_else(|e| e.into_inner()).values().any(|&p| p == m);
    // SAFETY: leaked MethodRef handed out by o_get_method.
    known.then(|| unsafe { &*(m as *const MethodRef) })
}
extern "sysv64" fn o_method_imp(m: usize) -> usize {
    method(m).and_then(|m| super::rt(|r| r.classes.get(&m.cls)?.methods.get(&m.sel).copied())).unwrap_or(0)
}
extern "sysv64" fn o_method_set_imp(m: usize, imp: usize) -> usize {
    method(m).map_or(0, |m| super::o_class_replace_method(m.cls, m.sel, imp, 0))
}
extern "sysv64" fn o_method_exchange(a: usize, b: usize) {
    let (x, y) = (o_method_imp(a), o_method_imp(b));
    if x != 0 && y != 0 {
        o_method_set_imp(a, y);
        o_method_set_imp(b, x);
    }
}
pub extern "sysv64" fn o_method_name(m: usize) -> usize {
    method(m).map_or(0, |m| m.sel)
}
extern "sysv64" fn o_method_types(_m: usize) -> usize {
    c"".as_ptr() as usize
}
extern "sysv64" fn ns_page_size() -> u64 {
    4096
}
extern "sysv64" fn ns_round_down(n: u64) -> u64 {
    n & !4095
}
extern "sysv64" fn ns_round_up(n: u64) -> u64 {
    (n + 4095) & !4095
}

pub fn function_symbol(name: &str) -> Option<usize> {
    macro_rules! t {
        ($($($n:literal)|+ => $f:expr),* $(,)?) => {
            match name { $($($n)|+ => Some(crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize)),)* _ => None }
        };
    }
    t! {
        "CFStringGetLength" => cf_str_len,
        "CFArrayGetCount" => cf_arr_count,
        "CFArrayGetValueAtIndex" => cf_arr_at,
        "CFStringGetCharacterAtIndex" => cf_str_char,
        "CFStringGetCharacters" => cf_str_chars,
        "CFStringGetCStringPtr" | "CFStringGetCharactersPtr" => cf_null,
        "CFStringCreateCopy" => cf_str_copy,
        "CFStringCreateWithSubstring" => cf_str_sub,
        "CFStringCreateWithBytes" => cf_str_with_bytes,
        "CFStringCreateWithCharacters" => cf_str_with_chars,
        "CFStringGetBytes" => cf_str_bytes,
        "CFStringCompare" => cf_str_cmp,
        "CFStringCompareWithOptionsAndLocale" => cf_str_cmp_range,
        "CFStringHashCString" => cf_hash_cstr,
        "CFStringHashNSString" => cf_hash_str,
        "CFStringGetTypeID" => cf_str_type,
        "CFGetTypeID" => cf_type,
        "CFAbsoluteTimeGetCurrent" => cf_time,
        "CFEqual" => cf_equal,
        "CFHash" => cf_hash,
        "_objc_realizeClassFromSwift" => o_realize_swift,
        "objc_readClassPair" => o_read_class_pair,
        "class_setSuperclass" => o_class_set_super,
        "class_getImageName" => o_class_image_name,
        "class_addProtocol" => o_class_add_protocol,
        "class_getInstanceMethod" => o_get_method,
        "class_getClassMethod" => o_get_class_method,
        "method_getImplementation" => o_method_imp,
        "method_setImplementation" => o_method_set_imp,
        "method_exchangeImplementations" => o_method_exchange,
        "method_getName" => o_method_name,
        "method_getTypeEncoding" => o_method_types,
        "NSPageSize" => ns_page_size,
        "NSRoundDownToMultipleOfPageSize" => ns_round_down,
        "NSRoundUpToMultipleOfPageSize" => ns_round_up,
        "objc_constructInstance" => o_construct,
        "objc_destructInstance" => o_destruct,
        "objc_getProtocol" => o_get_protocol,
        "protocol_getName" => o_protocol_name,
        "protocol_conformsToProtocol" => o_protocol_conforms,
        "protocol_isEqual" => o_protocol_equal,
        "objc_setHook_getClass" => o_set_hook,
        "objc_setHook_getImageName" => o_set_image_hook,
        "_objc_rootRetain" => o_root_retain,
        "_objc_rootRelease" => o_root_release,
        "_objc_rootAutorelease" => super::o_autorelease,
    }
}

// ---------------------------------------------------------------- data symbols

static ISA_MASK: u64 = 0x0000_7FFF_FFFF_FFF8;

/// String constants of frameworks Machdock does not know: their own name is as good a value as any.
pub fn named_const(raw: &str) -> Option<usize> {
    const ENDS: &[&str] = &["Notification", "NotificationName", "Key", "Domain", "Identifier", "AttributeName", "Attribute"];
    const VERBS: &[&str] = &["Get", "Copy", "Create", "Set", "Make", "Register", "Remove", "Post", "Add", "Is", "Has", "Delete", "Find", "With", "For", "Lookup"];
    let name = raw.strip_prefix('_')?;
    if name.len() < 8 || !name.bytes().all(|b| b.is_ascii_alphanumeric()) || !ENDS.iter().any(|e| name.ends_with(e)) || VERBS.iter().any(|v| name.contains(v)) {
        return None;
    }
    let b = name.as_bytes();
    if !(b[0].is_ascii_uppercase() && b[1].is_ascii_uppercase() || b[0] == b'k' && b[1].is_ascii_uppercase()) {
        return None;
    }
    let key: &'static str = Box::leak(name.to_string().into_boxed_str());
    Some(cell(key, || immortal_string(name)))
}

/// Constant data symbols that are not plain strings.
pub fn data_symbol(name: &str) -> Option<usize> {
    match name {
        "objc_debug_isa_class_mask" => Some(&raw const ISA_MASK as usize),
        "_NSConcreteStackBlock" => Some(host_class("__NSStackBlock__")),
        "_NSConcreteGlobalBlock" => Some(host_class("__NSGlobalBlock__")),
        "_NSConcreteMallocBlock" => Some(host_class("__NSMallocBlock__")),
        "kCFNull" => Some(cell("kCFNull", || {
            let o = create_instance(host_class("NSNull"), 0);
            rt(|r| r.rc.remove(&o));
            o
        })),
        "kCGColorBlack" => Some(cell("kCGColorBlack", || retain(appkit::new_color_ar([0.0, 0.0, 0.0, 1.0])))),
        "kCGColorWhite" => Some(cell("kCGColorWhite", || retain(appkit::new_color_ar([1.0; 4])))),
        "kCGColorClear" => Some(cell("kCGColorClear", || retain(appkit::new_color_ar([0.0; 4])))),
        "kCFBooleanTrue" => Some(cell("kCFBooleanTrue", || foundation::immortal_bool(true))),
        "kCFBooleanFalse" => Some(cell("kCFBooleanFalse", || foundation::immortal_bool(false))),
        "kCFAllocatorDefault" | "kCFAllocatorSystemDefault" => Some(cell("kCFAllocatorDefault", || 0)),
        _ if appkit::quartz::data_symbol(name).is_some() => appkit::quartz::data_symbol(name),
        _ if is_string_const(name) => {
            let key: &'static str = Box::leak(name.to_string().into_boxed_str());
            Some(cell(key, || immortal_string(value_of(name))))
        }
        _ => None,
    }
}
/// The one object for true and the one for false, as on a Mac (Swift compares them by identity).
pub fn boolean(v: bool) -> Id {
    let c = if v { cell("kCFBooleanTrue", || foundation::immortal_bool(true)) } else { cell("kCFBooleanFalse", || foundation::immortal_bool(false)) };
    // SAFETY: a leaked cell holding the object.
    unsafe { *(c as *const usize) }
}
fn cell(name: &'static str, make: impl FnOnce() -> usize) -> usize {
    if let Some(a) = rt(|r| r.string_consts.get(name).copied()) {
        return a;
    }
    let a = Box::leak(Box::new(make())) as *mut usize as usize;
    rt(|r| r.string_consts.insert(name, a));
    a
}
/// Constants whose value programs also write out (Swift's Foundation does).
fn value_of(name: &str) -> &str {
    match name {
        "NSKeyValueChangeKindKey" => "kind",
        "NSKeyValueChangeNewKey" => "new",
        "NSKeyValueChangeOldKey" => "old",
        "NSKeyValueChangeIndexesKey" => "indexes",
        "NSKeyValueChangeNotificationIsPriorKey" => "notificationIsPrior",
        _ => name,
    }
}
/// Framework string constants follow naming rules; their value is their own name.
pub fn is_string_const(n: &str) -> bool {
    if n.starts_with("kCFBundle") {
        return false; // these have values of their own
    }
    if ["kLSSharedFileList", "kAX", "kCGWindow", "NSAccessibility", "kUTType"].iter().any(|p| n.starts_with(p)) || matches!(n, "kCFRunLoopCommonModes" | "NSImageCompressionFactor") {
        return !n.starts_with("NSAccessibilityFrame") && !n.starts_with("NSAccessibilityPost") && !n.starts_with("NSAccessibilityUn");
    }
    let prefixed = n.starts_with("NS") || n.starts_with("kCF") || n.starts_with("CA") || n.starts_with("kCA");
    prefixed
        && (["Key", "Notification", "Domain", "Exception", "AttributeName", "Mode", "Scheme", "Attribute", "KeyPath"]
            .iter()
            .any(|s| n.ends_with(s))
            || ["Identifier", "NSPasteboardType", "NSImageName", "NSURLFileResourceType", "NSURLUbiquitousItemDownloadingStatus"]
                .iter()
                .any(|s| n.contains(s))
            || n.starts_with("NSLocale") && !n.contains("Class")
            || n.starts_with("NSFileType")
            || n.starts_with("NSFile") && ["Size", "Date", "Permissions", "ID", "Name", "Number", "Count", "Type"].iter().any(|s| n.ends_with(s)))
}

extern "sysv64" fn cf_arr_count(a: Id) -> i64 {
    foundation::array_items(a).len() as i64
}
extern "sysv64" fn cf_arr_at(a: Id, i: i64) -> Id {
    foundation::array_items(a).get(i.max(0) as usize).copied().unwrap_or(0)
}
