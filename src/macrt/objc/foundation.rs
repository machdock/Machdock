//! Foundation subset: NSObject, NSString, NSNumber, collections, NSLog, process/bundle
//! info, notifications, exceptions.

use super::*;
use crate::macrt::shims::fmt::{VaList, format};
use std::sync::atomic::{AtomicUsize, Ordering};

pub struct StrBuf {
    pub s: String,
    c: Option<CString>,
}

impl StrBuf {
    pub fn new(s: String) -> Self {
        StrBuf { s, c: None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Num {
    I(i64),
    U(u64),
    D(f64),
    B(bool),
}

impl Num {
    pub(super) fn f(self) -> f64 {
        match self {
            Num::I(v) => v as f64,
            Num::U(v) => v as f64,
            Num::D(v) => v,
            Num::B(b) => b as i64 as f64,
        }
    }
    pub(super) fn i(self) -> i64 {
        match self {
            Num::I(v) => v,
            Num::U(v) => v as i64,
            Num::D(v) => v as i64,
            Num::B(b) => b as i64,
        }
    }
    fn text(self) -> String {
        match self {
            Num::I(v) => v.to_string(),
            Num::U(v) => v.to_string(),
            Num::D(v) => {
                if v.is_finite() && v == v.trunc() && v.abs() < 1e15 {
                    format!("{}", v as i64)
                } else {
                    format!("{v}")
                }
            }
            Num::B(b) => (b as i32).to_string(),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct NSRange {
    pub loc: u64,
    pub len: u64,
}

const NOT_FOUND: u64 = i64::MAX as u64;

static CONST_STR_CLS: AtomicUsize = AtomicUsize::new(0);
static PROCESS_INFO: AtomicUsize = AtomicUsize::new(0);
static MAIN_BUNDLE: AtomicUsize = AtomicUsize::new(0);
static CENTER: AtomicUsize = AtomicUsize::new(0);

struct Observer {
    obj: Id,
    sel: Sel,
    name: Option<String>,
    object: Id,
}
static OBSERVERS: Mutex<Vec<Observer>> = Mutex::new(Vec::new());

/// Data symbols that hold NSString constants.
pub const STRING_CONSTS: &[&str] = &[
    "NSApplicationDidFinishLaunchingNotification",
    "NSApplicationWillFinishLaunchingNotification",
    "NSApplicationWillTerminateNotification",
    "NSApplicationDidBecomeActiveNotification",
    "NSWindowWillCloseNotification",
    "NSWindowDidResizeNotification",
    "NSWindowDidBecomeKeyNotification",
    "NSWindowDidResignKeyNotification",
    "NSControlTextDidChangeNotification",
    "NSControlTextDidEndEditingNotification",
    "NSFontAttributeName",
    "NSForegroundColorAttributeName",
    "NSBackgroundColorAttributeName",
    "NSDefaultRunLoopMode",
    "NSRunLoopCommonModes",
    "NSModalPanelRunLoopMode",
    "NSGenericException",
    "NSRangeException",
    "NSInvalidArgumentException",
    "NSInternalInconsistencyException",
];

pub fn init_constants() {
    CONST_STR_CLS.store(host_class("__NSCFConstantString"), Ordering::SeqCst);
    PROCESS_INFO.store(0, Ordering::SeqCst);
    MAIN_BUNDLE.store(0, Ordering::SeqCst);
    CENTER.store(0, Ordering::SeqCst);
    OBSERVERS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    for &n in STRING_CONSTS {
        let s = immortal_string(n);
        let cell = Box::leak(Box::new(s)) as *mut usize as usize;
        rt(|r| r.string_consts.insert(n, cell));
    }
}

// ---------------------------------------------------------------- string helpers

fn str_class() -> usize {
    host_class("NSString")
}

/// New NSString (+1).
pub fn new_string(s: &str) -> Id {
    new_string_of(str_class(), s)
}

fn new_string_of(cls: usize, s: &str) -> Id {
    let o = create_instance(cls, 0);
    rt(|r| r.payload.insert(o, Payload::Str(StrBuf::new(s.to_string()))));
    o
}

/// Autoreleased NSString (+0).
pub fn str_ar(s: &str) -> Id {
    ar(new_string(s))
}

pub fn immortal_bool(v: bool) -> Id {
    let o = create_instance(host_class("NSNumber"), 0);
    rt(|r| {
        r.payload.insert(o, Payload::Num(Num::B(v)));
        r.rc.remove(&o)
    });
    o
}

pub fn immortal_string(s: &str) -> Id {
    let o = new_string(s);
    rt(|r| r.rc.remove(&o));
    o
}

fn is_const_str(o: Id) -> bool {
    o != 0 && class_of(o) == CONST_STR_CLS.load(Ordering::Relaxed)
}

/// Decode a compiler-emitted CFConstantString {isa, flags, chars, length}.
fn read_const(o: Id) -> String {
    // SAFETY: `o` is a constant string record in the guest image (32 bytes).
    unsafe {
        let flags = *((o + 8) as *const u32);
        let p = *((o + 16) as *const usize);
        let n = (*((o + 24) as *const usize)).min(1 << 28);
        if p == 0 {
            return String::new();
        }
        if flags & 0x10 != 0 {
            String::from_utf16_lossy(std::slice::from_raw_parts(p as *const u16, n))
        } else {
            String::from_utf8_lossy(std::slice::from_raw_parts(p as *const u8, n)).into_owned()
        }
    }
}

/// Is `o` one of our string objects?
pub fn is_str(o: Id) -> bool {
    is_const_str(o)
        || rt(|r| matches!(r.payload.get(&o), Some(Payload::Str(_))))
        || is_kind(o, "NSString") && guest_implements(o, sel!("characterAtIndex:"))
}

/// Text of an NSString (empty for nil / non-strings).
pub fn nsstr(o: Id) -> String {
    if o == 0 {
        return String::new();
    }
    if is_const_str(o) {
        return read_const(o);
    }
    if let Some(s) = rt(|r| match r.payload.get(&o) {
        Some(Payload::Str(b)) => Some(b.s.clone()),
        _ => None,
    }) {
        return s;
    }
    if is_kind(o, "NSString") {
        // Guest subclass (bridged Swift string): read it through the primitive methods.
        if !guest_implements(o, sel!("characterAtIndex:")) {
            return String::new();
        }
        let n = send0(o, sel!("length"));
        if n > 0 && n < 1 << 28 && guest_implements(o, sel!("getCharacters:range:")) {
            let mut u = vec![0u16; n];
            send3(o, sel!("getCharacters:range:"), u.as_mut_ptr() as usize, 0, n);
            return String::from_utf16_lossy(&u);
        }
        let u: Vec<u16> = (0..n).map(|i| send1(o, sel!("characterAtIndex:"), i) as u16).collect();
        return String::from_utf16_lossy(&u);
    }
    // Something else passed where a string was expected: use its description.
    describe(o)
}

fn utf8_ptr(o: Id) -> usize {
    if is_const_str(o) {
        // SAFETY: constant string record (see read_const).
        let (flags, p) = unsafe { (*((o + 8) as *const u32), *((o + 16) as *const usize)) };
        if flags & 0x10 == 0 {
            return p;
        }
        let s = read_const(o);
        return rt(|r| {
            let b = r.payload.entry(o).or_insert_with(|| Payload::Str(StrBuf::new(s)));
            match b {
                Payload::Str(b) => b.c.get_or_insert_with(|| CString::new(b.s.replace('\0', "")).unwrap_or_default()).as_ptr() as usize,
                _ => 0,
            }
        });
    }
    if !rt(|r| r.payload.contains_key(&o)) && is_str(o) {
        return utf8_ptr(str_ar(&nsstr(o)));
    }
    rt(|r| match r.payload.get_mut(&o) {
        Some(Payload::Str(b)) => b.c.get_or_insert_with(|| CString::new(b.s.replace('\0', "")).unwrap_or_default()).as_ptr() as usize,
        _ => 0,
    })
}

/// -_fastCStringContents: the bytes of plain ASCII strings that never change. Without it Swift
/// asks for every single character.
pub(super) extern "sysv64" fn s_fast_c(o: Id, _s: Sel, _nul: u64) -> usize {
    if is_const_str(o) || is_mutable_str(o) {
        return 0;
    }
    rt(|r| match r.payload.get_mut(&o) {
        Some(Payload::Str(b)) if b.s.is_ascii() && !b.s.contains('\0') => b.c.get_or_insert_with(|| CString::new(b.s.as_str()).unwrap_or_default()).as_ptr() as usize,
        _ => 0,
    })
}
/// Unit `i` (or, for `None`, the length) of an ASCII string of ours without copying it.
fn ascii_unit(o: Id, i: Option<u64>) -> Option<u64> {
    rt(|r| match r.payload.get(&o) {
        Some(Payload::Str(b)) if b.s.is_ascii() => match i {
            None => Some(b.s.len() as u64),
            Some(i) => b.s.as_bytes().get(i as usize).map(|c| *c as u64),
        },
        _ => None,
    })
}

pub(super) fn set_str(o: Id, s: String) {
    rt(|r| r.payload.insert(o, Payload::Str(StrBuf::new(s))));
}

/// `[o description]` as Rust text ("(null)" for nil).
pub fn describe(o: Id) -> String {
    if o == 0 {
        return "(null)".into();
    }
    if is_str(o) {
        return nsstr(o);
    }
    let d = send0(o, sel!("description"));
    if d == 0 || d == o {
        return String::new();
    }
    nsstr(d)
}

/// Format an NSString format with a SysV va_list (supports %@).
pub fn format_ns(fmt: Id, va: &mut VaList) -> String {
    let f = nsstr(fmt);
    let c = CString::new(f.replace('\0', "")).unwrap_or_default();
    let mut out = Vec::new();
    // SAFETY: `c` is a valid C string; the caller's va_list matches the format (guest contract).
    unsafe { format(c.as_ptr() as *const u8, va, &mut out) };
    String::from_utf8_lossy(&out).into_owned()
}

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

pub fn hash_str(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub fn exception_text(e: Id) -> String {
    if e == 0 {
        return "nil".into();
    }
    if let Some((n, r)) = rt(|r| match r.payload.get(&e) {
        Some(Payload::Exception { name, reason }) => Some((name.clone(), reason.clone())),
        _ => None,
    }) {
        return format!("{n}: {r}");
    }
    describe(e)
}

// ---------------------------------------------------------------- collections helpers

pub fn new_array(items: &[Id]) -> Id {
    new_array_of(host_class("NSArray"), items)
}

fn new_array_of(cls: usize, items: &[Id]) -> Id {
    let o = create_instance(cls, 0);
    for &i in items {
        retain(i);
    }
    rt(|r| r.payload.insert(o, Payload::Array(items.to_vec())));
    o
}

pub fn array_items(o: Id) -> Vec<Id> {
    if o != 0 && !rt(|r| r.payload.contains_key(&o)) && guest_implements(o, sel!("objectAtIndex:")) {
        let n = send0(o, sel!("count"));
        return (0..n).map(|i| send1(o, sel!("objectAtIndex:"), i)).collect();
    }
    rt(|r| match r.payload.get(&o) {
        Some(Payload::Array(v)) => v.clone(),
        Some(Payload::Dict(v)) => v.iter().map(|e| e.0).collect(),
        _ => Vec::new(),
    })
}

pub fn dict_entries(o: Id) -> Vec<(Id, Id)> {
    if o != 0 && !rt(|r| r.payload.contains_key(&o)) && guest_implements(o, sel!("objectForKey:")) {
        let e = send0(o, sel!("keyEnumerator"));
        let mut v = Vec::new();
        loop {
            let k = send0(e, sel!("nextObject"));
            if k == 0 {
                return v;
            }
            v.push((k, send1(o, sel!("objectForKey:"), k)));
        }
    }
    rt(|r| match r.payload.get(&o) {
        Some(Payload::Dict(v)) => v.clone(),
        _ => Vec::new(),
    })
}

pub(super) fn num_of(o: Id) -> Option<Num> {
    rt(|r| match r.payload.get(&o) {
        Some(Payload::Num(n)) => Some(*n),
        _ => None,
    })
}

/// isEqual: with fast paths for strings and numbers.
pub fn objects_equal(a: Id, b: Id) -> bool {
    if a == b {
        return true;
    }
    if a == 0 || b == 0 {
        return false;
    }
    if is_str(a) && is_str(b) {
        return nsstr(a) == nsstr(b);
    }
    if let (Some(x), Some(y)) = (num_of(a), num_of(b)) {
        return x.f() == y.f();
    }
    send_bool1(a, sel!("isEqual:"), b)
}

pub fn new_dict(entries: &[(Id, Id)]) -> Id {
    new_dict_of(host_class("NSDictionary"), entries)
}

fn new_dict_of(cls: usize, entries: &[(Id, Id)]) -> Id {
    let o = create_instance(cls, 0);
    rt(|r| r.payload.insert(o, Payload::Dict(Vec::new())));
    for &(k, v) in entries {
        dict_set(o, k, v);
    }
    o
}

pub(super) fn dict_set(d: Id, k: Id, v: Id) {
    if k == 0 || v == 0 {
        fatal("NSDictionary: Schlüssel oder Wert ist nil (NSInvalidArgumentException)");
    }
    let pos = dict_pos(d, k);
    retain(v);
    let kc = match pos {
        Some(_) => 0,
        // our own strings that never change need no copy
        None if rt(|r| matches!(r.payload.get(&k), Some(Payload::Str(_)))) && !is_mutable_str(k) => retain(k),
        None => send0(k, sel!("copy")),
    };
    let old = rt(|r| match r.payload.get_mut(&d) {
        Some(Payload::Dict(e)) => match pos {
            Some(i) if i < e.len() => Some(std::mem::replace(&mut e[i].1, v)),
            _ => {
                e.push((kc, v));
                None
            }
        },
        _ => None,
    });
    if let Some(o) = old {
        release(o);
    }
}

/// Place of the key `k` in one of our own dictionaries.
fn dict_pos(d: Id, k: Id) -> Option<usize> {
    let text = if is_const_str(k) { Some(read_const(k)) } else { None };
    let quick = rt(|r| {
        let Some(Payload::Dict(e)) = r.payload.get(&d) else { return Ok(None) };
        if let Some(i) = e.iter().position(|e| e.0 == k) {
            return Ok(Some(i));
        }
        let t = match (&text, r.payload.get(&k)) {
            (Some(t), _) => t.as_str(),
            (_, Some(Payload::Str(b))) => b.s.as_str(),
            _ => return Err(e.iter().enumerate().map(|(i, e)| (i, e.0)).collect()),
        };
        let mut rest: Vec<(usize, Id)> = Vec::new();
        for (i, e) in e.iter().enumerate() {
            match r.payload.get(&e.0) {
                Some(Payload::Str(b)) if b.s == t => return Ok(Some(i)),
                Some(Payload::Str(_)) => {}
                _ => rest.push((i, e.0)),
            }
        }
        if rest.is_empty() { Ok(None) } else { Err(rest) }
    });
    match quick {
        Ok(p) => p,
        Err(rest) => rest.into_iter().find(|e| objects_equal(e.1, k)).map(|e| e.0),
    }
}

pub(super) fn dict_get(d: Id, k: Id) -> Id {
    if rt(|r| matches!(r.payload.get(&d), Some(Payload::Dict(_)))) {
        let i = dict_pos(d, k);
        return rt(|r| match (r.payload.get(&d), i) {
            (Some(Payload::Dict(e)), Some(i)) => e.get(i).map_or(0, |e| e.1),
            _ => 0,
        });
    }
    dict_entries(d).into_iter().find(|e| objects_equal(e.0, k)).map(|e| e.1).unwrap_or(0)
}

fn quote_if_needed(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.') {
        s.to_string()
    } else {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

fn descr_item(o: Id, indent: usize) -> String {
    if is_str(o) {
        return quote_if_needed(&nsstr(o));
    }
    let is_coll = rt(|r| matches!(r.payload.get(&o), Some(Payload::Array(_)) | Some(Payload::Dict(_))));
    if is_coll { descr_coll(o, indent) } else { describe(o) }
}

fn descr_coll(o: Id, indent: usize) -> String {
    let pad = "    ".repeat(indent + 1);
    let end = "    ".repeat(indent);
    let is_dict = rt(|r| matches!(r.payload.get(&o), Some(Payload::Dict(_))));
    if is_dict {
        let e = dict_entries(o);
        if e.is_empty() {
            return "{\n}".into();
        }
        let mut s = String::from("{\n");
        for (k, v) in e {
            s += &format!("{pad}{} = {};\n", descr_item(k, indent + 1), descr_item(v, indent + 1));
        }
        s + &end + "}"
    } else {
        let items = array_items(o);
        if items.is_empty() {
            return "(\n)".into();
        }
        let parts: Vec<String> = items.iter().map(|&i| format!("{pad}{}", descr_item(i, indent + 1))).collect();
        format!("(\n{}\n{end})", parts.join(",\n"))
    }
}

// ---------------------------------------------------------------- NSObject

extern "sysv64" fn cls_alloc(cls: usize, _s: Sel) -> Id {
    create_instance(cls, 0)
}
extern "sysv64" fn cls_alloc_zone(cls: usize, _s: Sel, _z: usize) -> Id {
    create_instance(cls, 0)
}
extern "sysv64" fn cls_new(cls: usize, _s: Sel) -> Id {
    let o = send0(cls, sel!("alloc"));
    send0(o, sel!("init"))
}
extern "sysv64" fn cls_self(cls: usize, _s: Sel) -> usize {
    cls
}
extern "sysv64" fn cls_superclass(cls: usize, _s: Sel) -> usize {
    rt(|r| r.classes.get(&cls).map(|c| c.sup)).unwrap_or(0)
}
pub(super) extern "sysv64" fn noop(_o: Id, _s: Sel) {}
extern "sysv64" fn cls_description(cls: usize, _s: Sel) -> Id {
    str_ar(&class_name(cls))
}
extern "sysv64" fn cls_is_subclass(cls: usize, _s: Sel, of: usize) -> i8 {
    rt(|r| r.is_subclass(cls, of)) as i8
}
extern "sysv64" fn cls_instances_respond(cls: usize, _s: Sel, s: Sel) -> i8 {
    rt(|r| r.lookup(cls, s).is_some()) as i8
}
extern "sysv64" fn cls_conforms(cls: usize, _s: Sel, p: usize) -> i8 {
    conforms(cls, p) as i8
}
extern "sysv64" fn cls_instance_method_for(cls: usize, _s: Sel, s: Sel) -> usize {
    rt(|r| r.lookup(cls, s)).unwrap_or(0)
}

extern "sysv64" fn obj_init(o: Id, _s: Sel) -> Id {
    o
}
extern "sysv64" fn obj_dealloc(o: Id, _s: Sel) {
    object_dispose(o)
}
extern "sysv64" fn obj_retain(o: Id, _s: Sel) -> Id {
    retain(o)
}
extern "sysv64" fn obj_release(o: Id, _s: Sel) {
    release(o)
}
extern "sysv64" fn obj_autorelease(o: Id, _s: Sel) -> Id {
    autorelease(o)
}
extern "sysv64" fn obj_retain_count(o: Id, _s: Sel) -> usize {
    retain_count(o)
}
extern "sysv64" fn obj_class(o: Id, _s: Sel) -> usize {
    class_of(o)
}
extern "sysv64" fn obj_superclass(o: Id, _s: Sel) -> usize {
    let c = class_of(o);
    rt(|r| r.classes.get(&c).map(|c| c.sup)).unwrap_or(0)
}
extern "sysv64" fn obj_self(o: Id, _s: Sel) -> Id {
    o
}
extern "sysv64" fn obj_is_kind(o: Id, _s: Sel, cls: usize) -> i8 {
    let c = class_of(o);
    rt(|r| r.is_subclass(c, cls)) as i8
}
extern "sysv64" fn obj_is_member(o: Id, _s: Sel, cls: usize) -> i8 {
    (class_of(o) == cls) as i8
}
extern "sysv64" fn obj_responds(o: Id, _s: Sel, s: Sel) -> i8 {
    responds(o, s) as i8
}
extern "sysv64" fn obj_conforms(o: Id, _s: Sel, p: usize) -> i8 {
    conforms(class_of(o), p) as i8
}
extern "sysv64" fn obj_method_for(o: Id, _s: Sel, s: Sel) -> usize {
    let c = class_of(o);
    rt(|r| r.lookup(c, s)).unwrap_or(0)
}
extern "sysv64" fn obj_perform0(o: Id, _s: Sel, s: Sel) -> Id {
    send0(o, s)
}
extern "sysv64" fn obj_perform1(o: Id, _s: Sel, s: Sel, a: Id) -> Id {
    send1(o, s, a)
}
extern "sysv64" fn obj_perform2(o: Id, _s: Sel, s: Sel, a: Id, b: Id) -> Id {
    send2(o, s, a, b)
}
extern "sysv64" fn obj_perform_delay(o: Id, _s: Sel, s: Sel, a: Id, delay: f64) {
    super::appkit::schedule_perform(o, s, a, delay);
}
extern "sysv64" fn obj_description(o: Id, _s: Sel) -> Id {
    str_ar(&format!("<{}: 0x{o:x}>", class_name(class_of(o))))
}
extern "sysv64" fn obj_is_equal(o: Id, _s: Sel, other: Id) -> i8 {
    (o == other) as i8
}
extern "sysv64" fn obj_hash(o: Id, _s: Sel) -> u64 {
    o as u64
}
extern "sysv64" fn obj_copy(o: Id, _s: Sel) -> Id {
    send1(o, sel!("copyWithZone:"), 0)
}
extern "sysv64" fn obj_mutable_copy(o: Id, _s: Sel) -> Id {
    send1(o, sel!("mutableCopyWithZone:"), 0)
}
extern "sysv64" fn obj_zero(_o: Id, _s: Sel) -> usize {
    0
}
extern "sysv64" fn obj_no(_o: Id, _s: Sel) -> i8 {
    0
}
pub(super) extern "sysv64" fn obj_yes(_o: Id, _s: Sel) -> i8 {
    1
}
extern "sysv64" fn obj_dnr(o: Id, _s: Sel, s: Sel) {
    fatal(&format!("-[{} {}]: unbekannte Methode (doesNotRecognizeSelector)", class_name(class_of(o)), sel_name(s)))
}

// ---------------------------------------------------------------- NSString

extern "sysv64" fn s_cls_string(cls: usize, _s: Sel) -> Id {
    ar(new_string_of(cls, ""))
}
extern "sysv64" fn s_cls_with_string(cls: usize, _s: Sel, o: Id) -> Id {
    ar(new_string_of(cls, &nsstr(o)))
}
extern "sysv64" fn s_cls_with_utf8(cls: usize, _s: Sel, p: *const u8) -> Id {
    if p.is_null() {
        return 0;
    }
    // SAFETY: C string from the guest.
    let t = unsafe { String::from_utf8_lossy(shims::cstr(p)).into_owned() };
    ar(new_string_of(cls, &t))
}
extern "sysv64" fn s_cls_with_cstring(cls: usize, _s: Sel, p: *const u8, enc: u64) -> Id {
    if p.is_null() {
        return 0;
    }
    ar(new_string_of(cls, &decode_c(p, enc)))
}
fn decode_c(p: *const u8, enc: u64) -> String {
    // SAFETY: C string from the guest.
    let b = unsafe { shims::cstr(p) };
    decode_bytes(b, enc)
}
fn decode_bytes(b: &[u8], enc: u64) -> String {
    match enc {
        5 | 12 => b.iter().map(|&c| c as char).collect(),
        10 | 0x94000100 => {
            let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            String::from_utf16_lossy(&u)
        }
        _ => String::from_utf8_lossy(b).into_owned(),
    }
}
extern "sysv64" fn s_init(o: Id, _s: Sel) -> Id {
    set_str(o, String::new());
    o
}
extern "sysv64" fn s_init_with_string(o: Id, _s: Sel, other: Id) -> Id {
    set_str(o, nsstr(other));
    o
}
extern "sysv64" fn s_init_with_utf8(o: Id, _s: Sel, p: *const u8) -> Id {
    if p.is_null() {
        release(o);
        return 0;
    }
    set_str(o, decode_c(p, 4));
    o
}
extern "sysv64" fn s_init_with_cstring(o: Id, _s: Sel, p: *const u8, enc: u64) -> Id {
    if p.is_null() {
        release(o);
        return 0;
    }
    set_str(o, decode_c(p, enc));
    o
}
extern "sysv64" fn s_init_with_bytes(o: Id, _s: Sel, p: *const u8, n: u64, enc: u64) -> Id {
    let b = if p.is_null() { &[][..] } else {
        // SAFETY: guest buffer of n bytes.
        unsafe { std::slice::from_raw_parts(p, (n as usize).min(1 << 30)) }
    };
    set_str(o, decode_bytes(b, enc));
    o
}
extern "sysv64" fn s_init_with_chars(o: Id, _s: Sel, p: *const u16, n: u64) -> Id {
    let b = if p.is_null() { &[][..] } else {
        // SAFETY: guest buffer of n UTF-16 units.
        unsafe { std::slice::from_raw_parts(p, (n as usize).min(1 << 28)) }
    };
    set_str(o, String::from_utf16_lossy(b));
    o
}
extern "sysv64" fn s_init_with_format_args(o: Id, _s: Sel, fmt: Id, va: *mut VaList) -> Id {
    if va.is_null() {
        return o;
    }
    // SAFETY: SysV va_list argument (pointer to the tag).
    let t = format_ns(fmt, unsafe { &mut *va });
    set_str(o, t);
    o
}
extern "sysv64" fn s_length(o: Id, _s: Sel) -> u64 {
    ascii_unit(o, None).unwrap_or_else(|| nsstr(o).encode_utf16().count() as u64)
}
extern "sysv64" fn s_char_at(o: Id, _s: Sel, i: u64) -> u16 {
    if let Some(c) = ascii_unit(o, Some(i)) {
        return c as u16;
    }
    let u = utf16(&nsstr(o));
    match u.get(i as usize) {
        Some(&c) => c,
        None => fatal(&format!("-[NSString characterAtIndex:]: Index {i} außerhalb des Bereichs (Länge {})", u.len())),
    }
}
extern "sysv64" fn s_utf8(o: Id, _s: Sel) -> usize {
    utf8_ptr(o)
}
extern "sysv64" fn s_cstring_enc(o: Id, _s: Sel, _enc: u64) -> usize {
    utf8_ptr(o)
}
extern "sysv64" fn s_get_cstring(o: Id, _s: Sel, buf: *mut u8, max: u64, _enc: u64) -> i8 {
    let t = nsstr(o);
    if buf.is_null() || (t.len() as u64) >= max {
        return 0;
    }
    // SAFETY: guest buffer with room for max bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(t.as_ptr(), buf, t.len());
        *buf.add(t.len()) = 0;
    }
    1
}
extern "sysv64" fn s_len_bytes(o: Id, _s: Sel, _enc: u64) -> u64 {
    nsstr(o).len() as u64
}
extern "sysv64" fn s_description(o: Id, _s: Sel) -> Id {
    o
}
extern "sysv64" fn s_is_equal_str(o: Id, _s: Sel, other: Id) -> i8 {
    (other != 0 && is_str(other) && nsstr(o) == nsstr(other)) as i8
}
extern "sysv64" fn s_hash(o: Id, _s: Sel) -> u64 {
    hash_str(&nsstr(o))
}
fn ordering(c: std::cmp::Ordering) -> i64 {
    match c {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}
extern "sysv64" fn s_compare(o: Id, _s: Sel, other: Id) -> i64 {
    ordering(nsstr(o).cmp(&nsstr(other)))
}
extern "sysv64" fn s_case_compare(o: Id, _s: Sel, other: Id) -> i64 {
    ordering(nsstr(o).to_lowercase().cmp(&nsstr(other).to_lowercase()))
}
extern "sysv64" fn s_appending(o: Id, _s: Sel, other: Id) -> Id {
    str_ar(&(nsstr(o) + &nsstr(other)))
}
fn leading_number(t: &str) -> &str {
    let t = t.trim_start();
    let b = t.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let mut dot = false;
    let mut exp = false;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_digit() {
            i += 1;
        } else if c == b'.' && !dot && !exp {
            dot = true;
            i += 1;
        } else if (c == b'e' || c == b'E') && !exp && i > 0 {
            exp = true;
            i += 1;
            if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
                i += 1;
            }
        } else {
            break;
        }
    }
    &t[..i]
}
fn str_f64(o: Id) -> f64 {
    let t = nsstr(o);
    let n = leading_number(&t);
    n.parse::<f64>().or_else(|_| n.trim_end_matches(['e', 'E', '+', '-']).parse::<f64>()).unwrap_or(0.0)
}
fn str_i64(o: Id) -> i64 {
    let t = nsstr(o);
    let t = t.trim_start();
    let b = t.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    t[..i].parse::<i64>().unwrap_or_else(|_| if i > 1 { if t.starts_with('-') { i64::MIN } else { i64::MAX } } else { 0 })
}
extern "sysv64" fn s_int_value(o: Id, _s: Sel) -> i32 {
    str_i64(o).clamp(i32::MIN as i64, i32::MAX as i64) as i32
}
extern "sysv64" fn s_integer_value(o: Id, _s: Sel) -> i64 {
    str_i64(o)
}
extern "sysv64" fn s_double_value(o: Id, _s: Sel) -> f64 {
    str_f64(o)
}
extern "sysv64" fn s_float_value(o: Id, _s: Sel) -> f32 {
    str_f64(o) as f32
}
extern "sysv64" fn s_bool_value(o: Id, _s: Sel) -> i8 {
    let t = nsstr(o);
    let t = t.trim_start();
    let c = t.chars().next().unwrap_or('0');
    (matches!(c, 'Y' | 'y' | 'T' | 't') || (c.is_ascii_digit() && c != '0') || str_i64(o) != 0) as i8
}
fn is_mutable_str(o: Id) -> bool {
    is_kind(o, "NSMutableString")
}
extern "sysv64" fn s_copy(o: Id, _s: Sel, _z: usize) -> Id {
    if is_mutable_str(o) { new_string(&nsstr(o)) } else { retain(o) }
}
extern "sysv64" fn s_mutable_copy(o: Id, _s: Sel, _z: usize) -> Id {
    new_string_of(host_class("NSMutableString"), &nsstr(o))
}
extern "sysv64" fn s_has_prefix(o: Id, _s: Sel, p: Id) -> i8 {
    nsstr(o).starts_with(&nsstr(p)) as i8
}
extern "sysv64" fn s_has_suffix(o: Id, _s: Sel, p: Id) -> i8 {
    nsstr(o).ends_with(&nsstr(p)) as i8
}
extern "sysv64" fn s_contains(o: Id, _s: Sel, p: Id) -> i8 {
    let n = nsstr(p);
    (!n.is_empty() && nsstr(o).contains(&n)) as i8
}
extern "sysv64" fn s_range_of(o: Id, _s: Sel, p: Id) -> NSRange {
    let h = utf16(&nsstr(o));
    let n = utf16(&nsstr(p));
    if n.is_empty() || n.len() > h.len() {
        return NSRange { loc: NOT_FOUND, len: 0 };
    }
    match h.windows(n.len()).position(|w| w == n.as_slice()) {
        Some(i) => NSRange { loc: i as u64, len: n.len() as u64 },
        None => NSRange { loc: NOT_FOUND, len: 0 },
    }
}
extern "sysv64" fn s_upper(o: Id, _s: Sel) -> Id {
    str_ar(&nsstr(o).to_uppercase())
}
extern "sysv64" fn s_lower(o: Id, _s: Sel) -> Id {
    str_ar(&nsstr(o).to_lowercase())
}
extern "sysv64" fn s_capitalized(o: Id, _s: Sel) -> Id {
    let t = nsstr(o);
    let mut out = String::new();
    let mut start = true;
    for c in t.chars() {
        if c.is_alphanumeric() {
            if start {
                out.extend(c.to_uppercase());
            } else {
                out.extend(c.to_lowercase());
            }
            start = false;
        } else {
            out.push(c);
            start = true;
        }
    }
    str_ar(&out)
}
fn sub16(o: Id, from: usize, to: usize, what: &str) -> Id {
    let u = utf16(&nsstr(o));
    if from > to || to > u.len() {
        fatal(&format!("-[NSString {what}]: Bereich {from}..{to} außerhalb der Länge {} (NSRangeException)", u.len()));
    }
    str_ar(&String::from_utf16_lossy(&u[from..to]))
}
extern "sysv64" fn s_substring_from(o: Id, _s: Sel, i: u64) -> Id {
    let n = utf16(&nsstr(o)).len();
    sub16(o, i as usize, n, "substringFromIndex:")
}
extern "sysv64" fn s_substring_to(o: Id, _s: Sel, i: u64) -> Id {
    sub16(o, 0, i as usize, "substringToIndex:")
}
extern "sysv64" fn s_substring_range(o: Id, _s: Sel, loc: u64, len: u64) -> Id {
    sub16(o, loc as usize, loc.saturating_add(len) as usize, "substringWithRange:")
}
extern "sysv64" fn s_components(o: Id, _s: Sel, sep: Id) -> Id {
    let t = nsstr(o);
    let s = nsstr(sep);
    let parts: Vec<Id> = if s.is_empty() { vec![str_ar(&t)] } else { t.split(s.as_str()).map(str_ar).collect() };
    ar(new_array(&parts))
}
extern "sysv64" fn s_replace(o: Id, _s: Sel, a: Id, b: Id) -> Id {
    let t = nsstr(o);
    let a = nsstr(a);
    if a.is_empty() {
        return str_ar(&t);
    }
    str_ar(&t.replace(&a, &nsstr(b)))
}
extern "sysv64" fn s_trim_ws(o: Id, _s: Sel, _set: Id) -> Id {
    str_ar(nsstr(o).trim())
}
extern "sysv64" fn s_last_path(o: Id, _s: Sel) -> Id {
    let t = nsstr(o);
    let t = t.trim_end_matches('/');
    str_ar(t.rsplit(['/', '\\']).next().unwrap_or(""))
}
extern "sysv64" fn s_path_ext(o: Id, _s: Sel) -> Id {
    let t = nsstr(o);
    let last = t.rsplit(['/', '\\']).next().unwrap_or("");
    str_ar(last.rsplit_once('.').map(|x| x.1).unwrap_or(""))
}
extern "sysv64" fn s_append_path(o: Id, _s: Sel, c: Id) -> Id {
    let t = nsstr(o);
    let c = nsstr(c);
    if t.is_empty() {
        return str_ar(&c);
    }
    str_ar(&format!("{}/{}", t.trim_end_matches('/'), c.trim_start_matches('/')))
}
extern "sysv64" fn s_delete_last_path(o: Id, _s: Sel) -> Id {
    let t = nsstr(o);
    let t = t.trim_end_matches('/');
    str_ar(t.rfind(['/', '\\']).map(|i| if i == 0 { "/" } else { &t[..i] }).unwrap_or(""))
}
extern "sysv64" fn s_append_string(o: Id, _s: Sel, other: Id) {
    let t = nsstr(o) + &nsstr(other);
    set_str(o, t);
}
extern "sysv64" fn s_set_string(o: Id, _s: Sel, other: Id) {
    set_str(o, nsstr(other));
}
extern "sysv64" fn s_insert(o: Id, _s: Sel, other: Id, at: u64) {
    let mut u = utf16(&nsstr(o));
    let at = (at as usize).min(u.len());
    let ins = utf16(&nsstr(other));
    u.splice(at..at, ins);
    set_str(o, String::from_utf16_lossy(&u));
}
extern "sysv64" fn s_delete_range(o: Id, _s: Sel, loc: u64, len: u64) {
    let mut u = utf16(&nsstr(o));
    let a = (loc as usize).min(u.len());
    let b = (loc.saturating_add(len) as usize).min(u.len());
    u.drain(a..b);
    set_str(o, String::from_utf16_lossy(&u));
}
extern "sysv64" fn s_cls_with_capacity(cls: usize, _s: Sel, _n: u64) -> Id {
    ar(new_string_of(cls, ""))
}
extern "sysv64" fn s_init_with_capacity(o: Id, _s: Sel, _n: u64) -> Id {
    set_str(o, String::new());
    o
}

// ---------------------------------------------------------------- NSNumber

pub(super) fn new_num(cls: usize, n: Num) -> Id {
    let o = create_instance(cls, 0);
    rt(|r| r.payload.insert(o, Payload::Num(n)));
    o
}
pub fn num_ar(n: Num) -> Id {
    if let Num::B(b) = n {
        return super::cf::boolean(b);
    }
    ar(new_num(host_class("NSNumber"), n))
}
extern "sysv64" fn n_with_i32(cls: usize, _s: Sel, v: i32) -> Id {
    ar(new_num(cls, Num::I(v as i64)))
}
extern "sysv64" fn n_with_u32(cls: usize, _s: Sel, v: u32) -> Id {
    ar(new_num(cls, Num::I(v as i64)))
}
extern "sysv64" fn n_with_i8(cls: usize, _s: Sel, v: i8) -> Id {
    ar(new_num(cls, Num::I(v as i64)))
}
extern "sysv64" fn n_with_u8(cls: usize, _s: Sel, v: u8) -> Id {
    ar(new_num(cls, Num::I(v as i64)))
}
extern "sysv64" fn n_with_i16(cls: usize, _s: Sel, v: i16) -> Id {
    ar(new_num(cls, Num::I(v as i64)))
}
extern "sysv64" fn n_with_i64(cls: usize, _s: Sel, v: i64) -> Id {
    ar(new_num(cls, Num::I(v)))
}
extern "sysv64" fn n_with_u64(cls: usize, _s: Sel, v: u64) -> Id {
    ar(new_num(cls, Num::U(v)))
}
extern "sysv64" fn n_with_f64(cls: usize, _s: Sel, v: f64) -> Id {
    ar(new_num(cls, Num::D(v)))
}
extern "sysv64" fn n_with_f32(cls: usize, _s: Sel, v: f32) -> Id {
    ar(new_num(cls, Num::D(v as f64)))
}
extern "sysv64" fn n_with_bool(cls: usize, _s: Sel, v: u64) -> Id {
    if cls == host_class("NSNumber") {
        return super::cf::boolean(v & 0xFF != 0);
    }
    ar(new_num(cls, Num::B(v & 0xFF != 0)))
}
pub(super) fn set_num(o: Id, n: Num) -> Id {
    rt(|r| r.payload.insert(o, Payload::Num(n)));
    o
}
extern "sysv64" fn n_init_u32(o: Id, _s: Sel, v: u32) -> Id {
    set_num(o, Num::I(v as i64))
}
extern "sysv64" fn n_init_i8(o: Id, _s: Sel, v: i8) -> Id {
    set_num(o, Num::I(v as i64))
}
extern "sysv64" fn n_init_u8(o: Id, _s: Sel, v: u8) -> Id {
    set_num(o, Num::I(v as i64))
}
extern "sysv64" fn n_init_i16(o: Id, _s: Sel, v: i16) -> Id {
    set_num(o, Num::I(v as i64))
}
extern "sysv64" fn n_init_u16(o: Id, _s: Sel, v: u16) -> Id {
    set_num(o, Num::I(v as i64))
}
extern "sysv64" fn n_init_u64(o: Id, _s: Sel, v: u64) -> Id {
    set_num(o, Num::U(v))
}
extern "sysv64" fn n_init_f32(o: Id, _s: Sel, v: f32) -> Id {
    set_num(o, Num::D(v as f64))
}
extern "sysv64" fn n_init_i32(o: Id, _s: Sel, v: i32) -> Id {
    set_num(o, Num::I(v as i64))
}
extern "sysv64" fn n_init_i64(o: Id, _s: Sel, v: i64) -> Id {
    set_num(o, Num::I(v))
}
extern "sysv64" fn n_init_f64(o: Id, _s: Sel, v: f64) -> Id {
    set_num(o, Num::D(v))
}
extern "sysv64" fn n_init_bool(o: Id, _s: Sel, v: u64) -> Id {
    set_num(o, Num::B(v & 0xFF != 0))
}
fn num(o: Id) -> Num {
    num_of(o).unwrap_or(Num::I(0))
}
extern "sysv64" fn n_i32(o: Id, _s: Sel) -> i32 {
    num(o).i() as i32
}
extern "sysv64" fn n_i64(o: Id, _s: Sel) -> i64 {
    num(o).i()
}
extern "sysv64" fn n_i8(o: Id, _s: Sel) -> i8 {
    num(o).i() as i8
}
extern "sysv64" fn n_bool(o: Id, _s: Sel) -> i8 {
    (num(o).f() != 0.0) as i8
}
extern "sysv64" fn n_f64(o: Id, _s: Sel) -> f64 {
    num(o).f()
}
extern "sysv64" fn n_f32(o: Id, _s: Sel) -> f32 {
    num(o).f() as f32
}
extern "sysv64" fn n_description(o: Id, _s: Sel) -> Id {
    str_ar(&num(o).text())
}
extern "sysv64" fn n_is_equal(o: Id, _s: Sel, other: Id) -> i8 {
    num_of(other).is_some_and(|n| n.f() == num(o).f()) as i8
}
extern "sysv64" fn n_hash(o: Id, _s: Sel) -> u64 {
    num(o).f().to_bits()
}
extern "sysv64" fn n_compare(o: Id, _s: Sel, other: Id) -> i64 {
    let (a, b) = (num(o).f(), num(other).f());
    ordering(a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal))
}
pub(super) extern "sysv64" fn retain_self(o: Id, _s: Sel, _z: usize) -> Id {
    retain(o)
}

// ---------------------------------------------------------------- NSArray

fn is_mutable_coll(o: Id) -> bool {
    is_kind(o, "NSMutableArray") || is_kind(o, "NSMutableDictionary")
}
extern "sysv64" fn a_cls_array(cls: usize, _s: Sel) -> Id {
    ar(new_array_of(cls, &[]))
}
extern "sysv64" fn a_cls_with_object(cls: usize, _s: Sel, o: Id) -> Id {
    ar(new_array_of(cls, &[o]))
}
fn objs_from(p: *const Id, n: u64) -> Vec<Id> {
    if p.is_null() || n == 0 {
        return Vec::new();
    }
    // SAFETY: guest array of n object pointers.
    unsafe { std::slice::from_raw_parts(p, (n as usize).min(1 << 24)) }.to_vec()
}
fn check_no_nil(v: &[Id], what: &str) {
    if let Some(i) = v.iter().position(|&o| o == 0) {
        fatal(&format!("{what}: Objekt an Position {i} ist nil (NSInvalidArgumentException)"));
    }
}
extern "sysv64" fn a_cls_with_objects_count(cls: usize, _s: Sel, p: *const Id, n: u64) -> Id {
    let v = objs_from(p, n);
    check_no_nil(&v, "+[NSArray arrayWithObjects:count:]");
    ar(new_array_of(cls, &v))
}
extern "sysv64" fn a_cls_with_array(cls: usize, _s: Sel, a: Id) -> Id {
    ar(new_array_of(cls, &array_items(a)))
}
pub(super) fn set_array(o: Id, v: Vec<Id>) -> Id {
    for &i in &v {
        retain(i);
    }
    let old = rt(|r| r.payload.insert(o, Payload::Array(v)));
    if let Some(p) = old {
        for c in p.owned() {
            release(c);
        }
    }
    o
}
extern "sysv64" fn a_init(o: Id, _s: Sel) -> Id {
    set_array(o, Vec::new())
}
extern "sysv64" fn a_init_count(o: Id, _s: Sel, p: *const Id, n: u64) -> Id {
    let v = objs_from(p, n);
    check_no_nil(&v, "-[NSArray initWithObjects:count:]");
    set_array(o, v)
}
extern "sysv64" fn a_init_with_array(o: Id, _s: Sel, a: Id) -> Id {
    set_array(o, array_items(a))
}
pub(super) extern "sysv64" fn a_count(o: Id, _s: Sel) -> u64 {
    rt(|r| match r.payload.get(&o) {
        Some(Payload::Array(v)) => v.len(),
        Some(Payload::Dict(v)) => v.len(),
        _ => 0,
    }) as u64
}
extern "sysv64" fn a_at(o: Id, _s: Sel, i: u64) -> Id {
    let v = array_items(o);
    match v.get(i as usize) {
        Some(&x) => x,
        None => fatal(&format!(
            "-[NSArray objectAtIndex:]: Index {i} außerhalb des Bereichs [0 .. {}] (NSRangeException)",
            v.len().saturating_sub(1)
        )),
    }
}
extern "sysv64" fn a_first(o: Id, _s: Sel) -> Id {
    array_items(o).first().copied().unwrap_or(0)
}
extern "sysv64" fn a_last(o: Id, _s: Sel) -> Id {
    array_items(o).last().copied().unwrap_or(0)
}
extern "sysv64" fn a_contains(o: Id, _s: Sel, x: Id) -> i8 {
    array_items(o).iter().any(|&e| objects_equal(e, x)) as i8
}
extern "sysv64" fn a_index_of(o: Id, _s: Sel, x: Id) -> u64 {
    array_items(o).iter().position(|&e| objects_equal(e, x)).map(|i| i as u64).unwrap_or(NOT_FOUND)
}
pub(super) extern "sysv64" fn coll_description(o: Id, _s: Sel) -> Id {
    str_ar(&descr_coll(o, 0))
}
extern "sysv64" fn a_joined(o: Id, _s: Sel, sep: Id) -> Id {
    let s = nsstr(sep);
    let parts: Vec<String> = array_items(o).iter().map(|&e| describe(e)).collect();
    str_ar(&parts.join(&s))
}
pub(super) extern "sysv64" fn coll_enumerate(o: Id, _s: Sel, st: *mut u64, buf: *mut Id, len: u64) -> u64 {
    if st.is_null() || buf.is_null() {
        return 0;
    }
    let items = array_items(o);
    // SAFETY: NSFastEnumerationState (8 words) and an id buffer of `len` slots provided by the caller.
    unsafe {
        let start = *st as usize;
        if start >= items.len() {
            return 0;
        }
        let n = (len as usize).min(items.len() - start);
        std::ptr::copy_nonoverlapping(items[start..].as_ptr(), buf, n);
        *st = (start + n) as u64;
        *st.add(1) = buf as u64;
        *st.add(2) = st.add(3) as u64;
        n as u64
    }
}
extern "sysv64" fn a_copy(o: Id, _s: Sel, _z: usize) -> Id {
    if is_mutable_coll(o) {
        let is_dict = rt(|r| matches!(r.payload.get(&o), Some(Payload::Dict(_))));
        if is_dict { new_dict(&dict_entries(o)) } else { new_array(&array_items(o)) }
    } else {
        retain(o)
    }
}
extern "sysv64" fn a_mutable_copy(o: Id, _s: Sel, _z: usize) -> Id {
    new_array_of(host_class("NSMutableArray"), &array_items(o))
}
extern "sysv64" fn a_is_equal_array(o: Id, _s: Sel, other: Id) -> i8 {
    let (a, b) = (array_items(o), array_items(other));
    (a.len() == b.len() && a.iter().zip(&b).all(|(&x, &y)| objects_equal(x, y))) as i8
}
extern "sysv64" fn a_adding(o: Id, _s: Sel, x: Id) -> Id {
    let mut v = array_items(o);
    v.push(x);
    ar(new_array(&v))
}
extern "sysv64" fn a_make_perform(o: Id, _s: Sel, s: Sel) {
    for e in array_items(o) {
        send0(e, s);
    }
}
extern "sysv64" fn a_sorted_sel(o: Id, _s: Sel, s: Sel) -> Id {
    let mut v = array_items(o);
    sort_by_sel(&mut v, s);
    ar(new_array(&v))
}
fn sort_by_sel(v: &mut [Id], s: Sel) {
    // insertion sort: comparisons call guest code, keep it simple and stable
    for i in 1..v.len() {
        let mut j = i;
        while j > 0 && (send1(v[j - 1], s, v[j]) as i64) > 0 {
            v.swap(j - 1, j);
            j -= 1;
        }
    }
}
fn mutate_array(o: Id, f: impl FnOnce(&mut Vec<Id>) -> Result<Vec<Id>, String>) {
    let res = rt(|r| match r.payload.get_mut(&o) {
        Some(Payload::Array(v)) => f(v),
        _ => Err("kein NSMutableArray".into()),
    });
    match res {
        Ok(removed) => {
            for x in removed {
                release(x);
            }
        }
        Err(e) => fatal(&format!("NSMutableArray: {e}")),
    }
}
extern "sysv64" fn m_add(o: Id, _s: Sel, x: Id) {
    if x == 0 {
        fatal("-[NSMutableArray addObject:]: Objekt ist nil (NSInvalidArgumentException)");
    }
    retain(x);
    mutate_array(o, |v| {
        v.push(x);
        Ok(vec![])
    });
}
extern "sysv64" fn m_insert(o: Id, _s: Sel, x: Id, at: u64) {
    if x == 0 {
        fatal("-[NSMutableArray insertObject:atIndex:]: Objekt ist nil (NSInvalidArgumentException)");
    }
    retain(x);
    mutate_array(o, |v| {
        if at as usize > v.len() {
            return Err(format!("Index {at} außerhalb des Bereichs (NSRangeException)"));
        }
        v.insert(at as usize, x);
        Ok(vec![])
    });
}
extern "sysv64" fn m_remove_at(o: Id, _s: Sel, at: u64) {
    mutate_array(o, |v| {
        if at as usize >= v.len() {
            return Err(format!("removeObjectAtIndex: Index {at} außerhalb des Bereichs (NSRangeException)"));
        }
        Ok(vec![v.remove(at as usize)])
    });
}
extern "sysv64" fn m_remove_last(o: Id, _s: Sel) {
    mutate_array(o, |v| Ok(v.pop().into_iter().collect()));
}
extern "sysv64" fn m_remove_all(o: Id, _s: Sel) {
    let removed = rt(|r| match r.payload.get_mut(&o) {
        Some(Payload::Array(v)) => std::mem::take(v),
        Some(Payload::Dict(v)) => std::mem::take(v).into_iter().flat_map(|(k, x)| [k, x]).collect(),
        _ => Vec::new(),
    });
    for x in removed {
        release(x);
    }
}
extern "sysv64" fn m_remove_object(o: Id, _s: Sel, x: Id) {
    let items = array_items(o);
    let keep: Vec<bool> = items.iter().map(|&e| !objects_equal(e, x)).collect();
    mutate_array(o, |v| {
        let mut removed = Vec::new();
        let mut i = 0;
        v.retain(|&e| {
            let k = keep.get(i).copied().unwrap_or(true);
            i += 1;
            if !k {
                removed.push(e);
            }
            k
        });
        Ok(removed)
    });
}
extern "sysv64" fn m_replace(o: Id, _s: Sel, at: u64, x: Id) {
    if x == 0 {
        fatal("-[NSMutableArray replaceObjectAtIndex:withObject:]: Objekt ist nil");
    }
    retain(x);
    mutate_array(o, |v| match v.get_mut(at as usize) {
        Some(slot) => Ok(vec![std::mem::replace(slot, x)]),
        None => Err(format!("Index {at} außerhalb des Bereichs (NSRangeException)")),
    });
}
extern "sysv64" fn m_set_at_subscript(o: Id, _s: Sel, x: Id, at: u64) {
    if at as usize == array_items(o).len() {
        m_add(o, sel!("addObject:"), x)
    } else {
        m_replace(o, sel!("replaceObjectAtIndex:withObject:"), at, x)
    }
}
extern "sysv64" fn m_add_from(o: Id, _s: Sel, a: Id) {
    for x in array_items(a) {
        m_add(o, sel!("addObject:"), x);
    }
}
extern "sysv64" fn m_exchange(o: Id, _s: Sel, a: u64, b: u64) {
    mutate_array(o, |v| {
        if a as usize >= v.len() || b as usize >= v.len() {
            return Err("exchangeObjectAtIndex: Index außerhalb des Bereichs".into());
        }
        v.swap(a as usize, b as usize);
        Ok(vec![])
    });
}
extern "sysv64" fn m_sort_sel(o: Id, _s: Sel, s: Sel) {
    let mut v = array_items(o);
    sort_by_sel(&mut v, s);
    rt(|r| {
        if let Some(Payload::Array(x)) = r.payload.get_mut(&o) {
            *x = v;
        }
    });
}
extern "sysv64" fn m_cls_capacity(cls: usize, _s: Sel, _n: u64) -> Id {
    ar(new_array_of(cls, &[]))
}
extern "sysv64" fn m_init_capacity(o: Id, _s: Sel, _n: u64) -> Id {
    set_array(o, Vec::new())
}

// ---------------------------------------------------------------- NSDictionary

extern "sysv64" fn d_cls_dict(cls: usize, _s: Sel) -> Id {
    ar(new_dict_of(cls, &[]))
}
extern "sysv64" fn d_cls_with_obj_key(cls: usize, _s: Sel, v: Id, k: Id) -> Id {
    ar(new_dict_of(cls, &[(k, v)]))
}
extern "sysv64" fn d_cls_with_objs_keys(cls: usize, _s: Sel, vs: *const Id, ks: *const Id, n: u64) -> Id {
    let v = objs_from(vs, n);
    let k = objs_from(ks, n);
    let e: Vec<(Id, Id)> = k.into_iter().zip(v).collect();
    ar(new_dict_of(cls, &e))
}
extern "sysv64" fn d_cls_with_dict(cls: usize, _s: Sel, d: Id) -> Id {
    ar(new_dict_of(cls, &dict_entries(d)))
}
extern "sysv64" fn d_init(o: Id, _s: Sel) -> Id {
    rt(|r| r.payload.insert(o, Payload::Dict(Vec::new())));
    o
}
extern "sysv64" fn d_init_objs_keys(o: Id, s: Sel, vs: *const Id, ks: *const Id, n: u64) -> Id {
    d_init(o, s);
    for (k, v) in objs_from(ks, n).into_iter().zip(objs_from(vs, n)) {
        dict_set(o, k, v);
    }
    o
}
extern "sysv64" fn d_get(o: Id, _s: Sel, k: Id) -> Id {
    dict_get(o, k)
}
extern "sysv64" fn d_all_keys(o: Id, _s: Sel) -> Id {
    let k: Vec<Id> = dict_entries(o).iter().map(|e| e.0).collect();
    ar(new_array(&k))
}
extern "sysv64" fn d_all_values(o: Id, _s: Sel) -> Id {
    let v: Vec<Id> = dict_entries(o).iter().map(|e| e.1).collect();
    ar(new_array(&v))
}
extern "sysv64" fn d_mutable_copy(o: Id, _s: Sel, _z: usize) -> Id {
    new_dict_of(host_class("NSMutableDictionary"), &dict_entries(o))
}
extern "sysv64" fn d_set(o: Id, _s: Sel, v: Id, k: Id) {
    dict_set(o, k, v)
}
extern "sysv64" fn d_set_value(o: Id, s: Sel, v: Id, k: Id) {
    if v == 0 {
        d_remove(o, s, k)
    } else {
        dict_set(o, k, v)
    }
}
pub(super) extern "sysv64" fn d_remove(o: Id, _s: Sel, k: Id) {
    let entries = dict_entries(o);
    let Some(pos) = entries.iter().position(|e| objects_equal(e.0, k)) else { return };
    let removed = rt(|r| match r.payload.get_mut(&o) {
        Some(Payload::Dict(e)) if pos < e.len() => Some(e.remove(pos)),
        _ => None,
    });
    if let Some((k, v)) = removed {
        release(k);
        release(v);
    }
}
extern "sysv64" fn d_add_entries(o: Id, _s: Sel, d: Id) {
    for (k, v) in dict_entries(d) {
        dict_set(o, k, v);
    }
}

// ---------------------------------------------------------------- NSAutoreleasePool

extern "sysv64" fn pool_init(o: Id, _s: Sel) -> Id {
    let t = pool_push();
    rt(|r| r.payload.insert(o, Payload::Num(Num::U(t as u64))));
    o
}
extern "sysv64" fn pool_drain(o: Id, _s: Sel) {
    let t = rt(|r| match r.payload.get(&o) {
        Some(Payload::Num(Num::U(t))) => *t as usize,
        _ => 0,
    });
    if t != 0 {
        pool_pop(t);
    }
    object_dispose(o);
}
extern "sysv64" fn pool_add(_cls: usize, _s: Sel, o: Id) {
    autorelease(o);
}

// ---------------------------------------------------------------- NSProcessInfo / NSBundle

fn singleton(slot: &AtomicUsize, cls: &str) -> Id {
    let o = slot.load(Ordering::SeqCst);
    if o != 0 {
        return o;
    }
    let o = create_instance(host_class(cls), 0);
    rt(|r| r.rc.remove(&o));
    slot.store(o, Ordering::SeqCst);
    o
}
extern "sysv64" fn pi_process_info(_c: usize, _s: Sel) -> Id {
    singleton(&PROCESS_INFO, "NSProcessInfo")
}
pub fn guest_args() -> Vec<String> {
    let (argc, argv) = shims::with(|s| (s.argc, s.argv)).unwrap_or((0, 0));
    let mut v = Vec::new();
    for i in 0..argc.max(0) as usize {
        // SAFETY: argv array built by the runtime (argc entries).
        let p = unsafe { *((argv + i * 8) as *const usize) };
        v.push(unsafe { shims::cstring_lossy(p as *const u8) });
    }
    v
}
extern "sysv64" fn pi_arguments(_o: Id, _s: Sel) -> Id {
    let items: Vec<Id> = guest_args().iter().map(|a| str_ar(&a.replace('\\', "/"))).collect();
    ar(new_array(&items))
}
pub fn process_name() -> String {
    shims::with(|s| s.progname.to_string_lossy().into_owned()).unwrap_or_default()
}
extern "sysv64" fn pi_process_name(_o: Id, _s: Sel) -> Id {
    str_ar(&process_name())
}
extern "sysv64" fn pi_pid(_o: Id, _s: Sel) -> i32 {
    std::process::id() as i32
}
extern "sysv64" fn pi_environment(_o: Id, _s: Sel) -> Id {
    let env: Vec<String> = shims::with(|s| s.env.iter().map(|c| c.to_string_lossy().into_owned()).collect()).unwrap_or_default();
    let e: Vec<(Id, Id)> = env.iter().filter_map(|kv| kv.split_once('=')).map(|(k, v)| (str_ar(k), str_ar(v))).collect();
    ar(new_dict(&e))
}
extern "sysv64" fn pi_host_name(_o: Id, _s: Sel) -> Id {
    str_ar(&std::env::var("COMPUTERNAME").unwrap_or_else(|_| "localhost".into()))
}
extern "sysv64" fn pi_os_version(_o: Id, _s: Sel) -> Id {
    str_ar(&format!("Version {} (Machdock unter Windows)", super::found2::os_version_text()))
}
extern "sysv64" fn pi_cpu_count(_o: Id, _s: Sel) -> u64 {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as u64
}

/// .app bundle directory containing the executable (or the executable's folder).
pub fn bundle_path() -> String {
    let exe = shims::with(|s| s.exec_path.to_string_lossy().into_owned()).unwrap_or_default().replace('\\', "/");
    let p = std::path::Path::new(&exe);
    let macos = p.parent();
    let contents = macos.and_then(|m| m.parent());
    if let (Some(m), Some(c)) = (macos, contents)
        && m.file_name().is_some_and(|n| n == "MacOS")
        && c.file_name().is_some_and(|n| n == "Contents")
        && let Some(b) = c.parent()
    {
        return b.to_string_lossy().into_owned();
    }
    macos.map(|m| m.to_string_lossy().into_owned()).unwrap_or_default()
}
pub(super) fn info_plist() -> Option<plist::Dictionary> {
    let b = bundle_path();
    let p = std::path::Path::new(&b).join("Contents").join("Info.plist");
    plist::Value::from_file(p).ok()?.into_dictionary()
}
/// Boolean entry of Info.plist (also written as text).
pub fn info_flag(key: &str) -> bool {
    match info_plist().and_then(|i| i.get(key).cloned()) {
        Some(plist::Value::Boolean(b)) => b,
        Some(plist::Value::String(s)) => matches!(s.to_ascii_lowercase().as_str(), "1" | "yes" | "true"),
        Some(plist::Value::Integer(i)) => i.as_signed() != Some(0),
        _ => false,
    }
}
pub fn info_string(key: &str) -> Option<String> {
    info_plist()?.get(key)?.as_string().map(String::from)
}
pub(super) fn plist_to_obj(v: &plist::Value) -> Id {
    match v {
        plist::Value::String(s) => str_ar(s),
        plist::Value::Boolean(b) => num_ar(Num::B(*b)),
        plist::Value::Integer(i) => num_ar(i.as_signed().map(Num::I).unwrap_or(Num::U(i.as_unsigned().unwrap_or(0)))),
        plist::Value::Real(f) => num_ar(Num::D(*f)),
        plist::Value::Array(a) => {
            let items: Vec<Id> = a.iter().map(plist_to_obj).collect();
            ar(new_array(&items))
        }
        plist::Value::Dictionary(d) => {
            let e: Vec<(Id, Id)> = d.iter().map(|(k, v)| (str_ar(k), plist_to_obj(v))).collect();
            ar(new_dict(&e))
        }
        _ => 0,
    }
}
extern "sysv64" fn b_main(_c: usize, _s: Sel) -> Id {
    singleton(&MAIN_BUNDLE, "NSBundle")
}
/// Place of a bundle other than the app itself (an app folder or a Windows program).
pub struct BundleAt(pub String);
fn other(o: Id) -> Option<String> {
    super::found2::any(o, |b: &mut BundleAt| b.0.clone())
}
pub fn path_of_bundle(o: Id) -> String {
    other(o).unwrap_or_else(bundle_path)
}
/// Folder with the resources of an app, a framework or a plain resource bundle.
pub fn resource_root(b: &std::path::Path) -> std::path::PathBuf {
    ["Contents/Resources", "Versions/Current/Resources", "Versions/A/Resources", "Resources"].iter().map(|d| b.join(d)).find(|p| p.is_dir()).unwrap_or_else(|| b.to_path_buf())
}
/// Resource folder of a bundle object (0: the app).
pub fn resources_of(o: Id) -> std::path::PathBuf {
    resource_root(&super::found2::to_win(&if o == 0 { bundle_path() } else { path_of_bundle(o) }))
}
pub(super) fn plist_of(o: Id) -> Option<plist::Dictionary> {
    match other(o) {
        Some(p) => {
            let b = super::found2::to_win(&p);
            let root = resource_root(&b);
            [b.join("Contents/Info.plist"), root.join("Info.plist"), b.join("Info.plist")].iter().find_map(|f| plist::Value::from_file(f).ok())?.into_dictionary()
        }
        None => info_plist(),
    }
}
extern "sysv64" fn b_path(o: Id, _s: Sel) -> Id {
    str_ar(&path_of_bundle(o))
}
extern "sysv64" fn b_resource_path(o: Id, _s: Sel) -> Id {
    str_ar(&super::found2::to_guest(&resources_of(o)))
}
extern "sysv64" fn b_exec_path(o: Id, _s: Sel) -> Id {
    if let Some(p) = other(o) {
        return match plist_of(o).and_then(|d| d.get("CFBundleExecutable")?.as_string().map(String::from)) {
            Some(e) if super::found2::to_win(&p).join("Contents/MacOS").is_dir() => str_ar(&format!("{p}/Contents/MacOS/{e}")),
            Some(e) => str_ar(&format!("{p}/{e}")),
            None => str_ar(&p),
        };
    }
    str_ar(&shims::with(|s| s.exec_path.to_string_lossy().into_owned()).unwrap_or_default().replace('\\', "/"))
}
extern "sysv64" fn b_identifier(o: Id, _s: Sel) -> Id {
    plist_of(o).and_then(|d| Some(str_ar(d.get("CFBundleIdentifier")?.as_string()?))).unwrap_or(0)
}
extern "sysv64" fn b_info(o: Id, _s: Sel) -> Id {
    match plist_of(o) {
        Some(d) => plist_to_obj(&plist::Value::Dictionary(d)),
        None => ar(new_dict(&[])),
    }
}
extern "sysv64" fn b_info_key(o: Id, _s: Sel, k: Id) -> Id {
    let key = nsstr(k);
    plist_of(o).and_then(|d| d.get(&key).map(plist_to_obj)).unwrap_or(0)
}
// ---------------------------------------------------------------- notifications

pub fn new_notification(name: Id, object: Id, user_info: Id) -> Id {
    let o = create_instance(host_class("NSNotification"), 0);
    retain(name);
    retain(user_info);
    rt(|r| r.payload.insert(o, Payload::Notification { name, object, user_info }));
    o
}
extern "sysv64" fn nt_cls_with_name(_c: usize, _s: Sel, name: Id, obj: Id) -> Id {
    ar(new_notification(name, obj, 0))
}
extern "sysv64" fn nt_cls_with_name_info(_c: usize, _s: Sel, name: Id, obj: Id, info: Id) -> Id {
    ar(new_notification(name, obj, info))
}
extern "sysv64" fn nt_init(o: Id, _s: Sel, name: Id, object: Id, user_info: Id) -> Id {
    retain(name);
    retain(user_info);
    rt(|r| r.payload.insert(o, Payload::Notification { name, object, user_info }));
    o
}
fn nt_field(o: Id, i: usize) -> Id {
    rt(|r| match r.payload.get(&o) {
        Some(Payload::Notification { name, object, user_info }) => [*name, *object, *user_info][i],
        _ => 0,
    })
}
extern "sysv64" fn nt_name(o: Id, _s: Sel) -> Id {
    nt_field(o, 0)
}
extern "sysv64" fn nt_object(o: Id, _s: Sel) -> Id {
    nt_field(o, 1)
}
extern "sysv64" fn nt_user_info(o: Id, _s: Sel) -> Id {
    nt_field(o, 2)
}
extern "sysv64" fn nc_default(_c: usize, _s: Sel) -> Id {
    singleton(&CENTER, "NSNotificationCenter")
}
extern "sysv64" fn nc_add(_o: Id, _s: Sel, obs: Id, sel: Sel, name: Id, object: Id) {
    let name = if name == 0 { None } else { Some(nsstr(name)) };
    OBSERVERS.lock().unwrap_or_else(|e| e.into_inner()).push(Observer { obj: obs, sel, name, object });
}
extern "sysv64" fn nc_remove(_o: Id, _s: Sel, obs: Id) {
    OBSERVERS.lock().unwrap_or_else(|e| e.into_inner()).retain(|o| o.obj != obs);
}
extern "sysv64" fn nc_remove_name(_o: Id, _s: Sel, obs: Id, name: Id, _object: Id) {
    let n = if name == 0 { None } else { Some(nsstr(name)) };
    OBSERVERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|o| !(o.obj == obs && (n.is_none() || o.name == n)));
}
/// Deliver a notification to registered observers.
pub fn post(note: Id) {
    let name = nsstr(nt_field(note, 0));
    let object = nt_field(note, 1);
    let targets: Vec<(Id, Sel)> = OBSERVERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .filter(|o| o.name.as_deref().is_none_or(|n| n == name) && (o.object == 0 || o.object == object))
        .map(|o| (o.obj, o.sel))
        .collect();
    for (obj, sel) in targets {
        send1(obj, sel, note);
    }
}
extern "sysv64" fn nc_post(_o: Id, _s: Sel, note: Id) {
    post(note)
}
extern "sysv64" fn nc_post_name(_o: Id, _s: Sel, name: Id, obj: Id) {
    let n = new_notification(name, obj, 0);
    post(n);
    release(n);
}
extern "sysv64" fn nc_post_name_info(_o: Id, _s: Sel, name: Id, obj: Id, info: Id) {
    let n = new_notification(name, obj, info);
    post(n);
    release(n);
}

// ---------------------------------------------------------------- NSException, NSThread, NSDate

extern "sysv64" fn ex_cls_with(_c: usize, _s: Sel, name: Id, reason: Id, _info: Id) -> Id {
    let o = create_instance(host_class("NSException"), 0);
    let p = Payload::Exception { name: nsstr(name), reason: nsstr(reason) };
    rt(|r| r.payload.insert(o, p));
    ar(o)
}
extern "sysv64" fn ex_init(o: Id, _s: Sel, name: Id, reason: Id, _info: Id) -> Id {
    let p = Payload::Exception { name: nsstr(name), reason: nsstr(reason) };
    rt(|r| r.payload.insert(o, p));
    o
}
pub(super) extern "sysv64" fn ex_raise(o: Id, _s: Sel) {
    fatal(&format!("Das Programm hat eine Objective-C-Ausnahme ausgelöst: {}", exception_text(o)))
}
extern "sysv64" fn ex_name(o: Id, _s: Sel) -> Id {
    exception_text(o).split_once(": ").map(|p| str_ar(p.0)).unwrap_or(0)
}
extern "sysv64" fn ex_reason(o: Id, _s: Sel) -> Id {
    exception_text(o).split_once(": ").map(|p| str_ar(p.1)).unwrap_or(0)
}
pub(super) fn now_unix() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}
extern "sysv64" fn date_now(cls: usize, _s: Sel) -> Id {
    ar(new_num(cls, Num::D(now_unix())))
}
extern "sysv64" fn date_init(o: Id, _s: Sel) -> Id {
    set_num(o, Num::D(now_unix()))
}
extern "sysv64" fn date_since_1970(o: Id, _s: Sel) -> f64 {
    num(o).f()
}
extern "sysv64" fn date_since_now(o: Id, _s: Sel) -> f64 {
    num(o).f() - now_unix()
}
extern "sysv64" fn date_since_date(o: Id, _s: Sel, other: Id) -> f64 {
    num(o).f() - num(other).f()
}
extern "sysv64" fn date_ref_now(_c: usize, _s: Sel) -> f64 {
    now_unix() - 978_307_200.0
}

extern "sysv64" fn null_cls(_c: usize, _s: Sel) -> Id {
    // SAFETY: `kCFNull` is a leaked cell holding the NSNull singleton.
    cf::data_symbol("kCFNull").map_or(0, |p| unsafe { *(p as *const usize) })
}

// ---------------------------------------------------------------- class table

macro_rules! f {
    ($f:path as *const ()) => {
        crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize)
    };
    ($e:expr) => {
        $e as usize
    };
}

pub fn defs() -> Vec<ClassDef> {
    vec![
        ClassDef::new("NSObject", None)
            .c("alloc", f!(cls_alloc as *const ()))
            .c("allocWithZone:", f!(cls_alloc_zone as *const ()))
            .c("new", f!(cls_new as *const ()))
            .c("class", f!(cls_self as *const ()))
            .c("self", f!(cls_self as *const ()))
            .c("superclass", f!(cls_superclass as *const ()))
            .c("initialize", f!(noop as *const ()))
            .c("load", f!(noop as *const ()))
            .c("description", f!(cls_description as *const ()))
            .c("isSubclassOfClass:", f!(cls_is_subclass as *const ()))
            .c("instancesRespondToSelector:", f!(cls_instances_respond as *const ()))
            .c("conformsToProtocol:", f!(cls_conforms as *const ()))
            .c("instanceMethodForSelector:", f!(cls_instance_method_for as *const ()))
            .c("copyWithZone:", f!(retain_self as *const ()))
            .i("init", f!(obj_init as *const ()))
            .i("dealloc", f!(obj_dealloc as *const ()))
            .i("finalize", f!(noop as *const ()))
            .i("retain", f!(obj_retain as *const ()))
            .i("release", f!(obj_release as *const ()))
            .i("autorelease", f!(obj_autorelease as *const ()))
            .i("retainCount", f!(obj_retain_count as *const ()))
            .i("class", f!(obj_class as *const ()))
            .i("superclass", f!(obj_superclass as *const ()))
            .i("self", f!(obj_self as *const ()))
            .i("isKindOfClass:", f!(obj_is_kind as *const ()))
            .i("isMemberOfClass:", f!(obj_is_member as *const ()))
            .i("respondsToSelector:", f!(obj_responds as *const ()))
            .i("conformsToProtocol:", f!(obj_conforms as *const ()))
            .i("methodForSelector:", f!(obj_method_for as *const ()))
            .i("performSelector:", f!(obj_perform0 as *const ()))
            .i("performSelector:withObject:", f!(obj_perform1 as *const ()))
            .i("performSelector:withObject:withObject:", f!(obj_perform2 as *const ()))
            .i("performSelector:withObject:afterDelay:", f!(obj_perform_delay as *const ()))
            .i("description", f!(obj_description as *const ()))
            .i("debugDescription", f!(obj_description as *const ()))
            .i("isEqual:", f!(obj_is_equal as *const ()))
            .i("hash", f!(obj_hash as *const ()))
            .i("copy", f!(obj_copy as *const ()))
            .i("mutableCopy", f!(obj_mutable_copy as *const ()))
            .i("zone", f!(obj_zero as *const ()))
            .i("isProxy", f!(obj_no as *const ()))
            .i("doesNotRecognizeSelector:", f!(obj_dnr as *const ())),
        ClassDef::new("Protocol", Some("NSObject")),
        ClassDef::new("NSString", Some("NSObject"))
            .c("string", f!(s_cls_string as *const ()))
            .c("stringWithString:", f!(s_cls_with_string as *const ()))
            .c("stringWithUTF8String:", f!(s_cls_with_utf8 as *const ()))
            .c("stringWithCString:encoding:", f!(s_cls_with_cstring as *const ()))
            .c("stringWithFormat:", f!(asm::t_str_with_format as *const ()))
            .c("localizedStringWithFormat:", f!(asm::t_str_with_format as *const ()))
            .i("init", f!(s_init as *const ()))
            .i("initWithString:", f!(s_init_with_string as *const ()))
            .i("initWithUTF8String:", f!(s_init_with_utf8 as *const ()))
            .i("initWithCString:encoding:", f!(s_init_with_cstring as *const ()))
            .i("initWithBytes:length:encoding:", f!(s_init_with_bytes as *const ()))
            .i("initWithCharacters:length:", f!(s_init_with_chars as *const ()))
            .i("initWithFormat:", f!(asm::t_init_with_format as *const ()))
            .i("initWithFormat:arguments:", f!(s_init_with_format_args as *const ()))
            .i("length", f!(s_length as *const ()))
            .i("characterAtIndex:", f!(s_char_at as *const ()))
            .i("UTF8String", f!(s_utf8 as *const ()))
            .i("cStringUsingEncoding:", f!(s_cstring_enc as *const ()))
            .i("getCString:maxLength:encoding:", f!(s_get_cstring as *const ()))
            .i("lengthOfBytesUsingEncoding:", f!(s_len_bytes as *const ()))
            .i("description", f!(s_description as *const ()))
            .i("isEqualToString:", f!(s_is_equal_str as *const ()))
            .i("isEqual:", f!(s_is_equal_str as *const ()))
            .i("hash", f!(s_hash as *const ()))
            .i("compare:", f!(s_compare as *const ()))
            .i("caseInsensitiveCompare:", f!(s_case_compare as *const ()))
            .i("localizedCompare:", f!(s_compare as *const ()))
            .i("stringByAppendingString:", f!(s_appending as *const ()))
            .i("stringByAppendingFormat:", f!(asm::t_str_appending_format as *const ()))
            .i("intValue", f!(s_int_value as *const ()))
            .i("integerValue", f!(s_integer_value as *const ()))
            .i("longLongValue", f!(s_integer_value as *const ()))
            .i("doubleValue", f!(s_double_value as *const ()))
            .i("floatValue", f!(s_float_value as *const ()))
            .i("boolValue", f!(s_bool_value as *const ()))
            .i("copyWithZone:", f!(s_copy as *const ()))
            .i("mutableCopyWithZone:", f!(s_mutable_copy as *const ()))
            .i("hasPrefix:", f!(s_has_prefix as *const ()))
            .i("hasSuffix:", f!(s_has_suffix as *const ()))
            .i("containsString:", f!(s_contains as *const ()))
            .i("rangeOfString:", f!(s_range_of as *const ()))
            .i("uppercaseString", f!(s_upper as *const ()))
            .i("lowercaseString", f!(s_lower as *const ()))
            .i("capitalizedString", f!(s_capitalized as *const ()))
            .i("substringFromIndex:", f!(s_substring_from as *const ()))
            .i("substringToIndex:", f!(s_substring_to as *const ()))
            .i("substringWithRange:", f!(s_substring_range as *const ()))
            .i("componentsSeparatedByString:", f!(s_components as *const ()))
            .i("stringByReplacingOccurrencesOfString:withString:", f!(s_replace as *const ()))
            .i("stringByTrimmingCharactersInSet:", f!(s_trim_ws as *const ()))
            .i("lastPathComponent", f!(s_last_path as *const ()))
            .i("pathExtension", f!(s_path_ext as *const ()))
            .i("stringByAppendingPathComponent:", f!(s_append_path as *const ()))
            .i("stringByDeletingLastPathComponent", f!(s_delete_last_path as *const ())),
        ClassDef::new("NSMutableString", Some("NSString"))
            .c("stringWithCapacity:", f!(s_cls_with_capacity as *const ()))
            .i("initWithCapacity:", f!(s_init_with_capacity as *const ()))
            .i("appendString:", f!(s_append_string as *const ()))
            .i("appendFormat:", f!(asm::t_append_format as *const ()))
            .i("setString:", f!(s_set_string as *const ()))
            .i("insertString:atIndex:", f!(s_insert as *const ()))
            .i("deleteCharactersInRange:", f!(s_delete_range as *const ())),
        ClassDef::new("NSConstantArray", Some("NSArray")),
        ClassDef::new("NSConstantDictionary", Some("NSDictionary")),
        ClassDef::new("NSConstantIntegerNumber", Some("NSNumber")),
        ClassDef::new("NSConstantDoubleNumber", Some("NSNumber")),
        ClassDef::new("NSConstantFloatNumber", Some("NSNumber")),
        ClassDef::new("__NSCFConstantString", Some("NSString"))
            .i("retain", f!(obj_self as *const ()))
            .i("release", f!(noop as *const ()))
            .i("autorelease", f!(obj_self as *const ()))
            .i("dealloc", f!(noop as *const ())),
        ClassDef::new("NSNull", Some("NSObject")).c("null", f!(null_cls as *const ())),
        ClassDef::new("NSBlock", Some("NSObject")),
        ClassDef::new("__NSStackBlock__", Some("NSBlock")),
        ClassDef::new("__NSGlobalBlock__", Some("NSBlock")),
        ClassDef::new("__NSMallocBlock__", Some("NSBlock")),
        ClassDef::new("NSCharacterSet", Some("NSObject"))
            .c("whitespaceCharacterSet", f!(cls_self as *const ()))
            .c("whitespaceAndNewlineCharacterSet", f!(cls_self as *const ())),
        ClassDef::new("NSNumber", Some("NSObject"))
            .c("numberWithInt:", f!(n_with_i32 as *const ()))
            .c("numberWithUnsignedInt:", f!(n_with_u32 as *const ()))
            .c("numberWithChar:", f!(n_with_i8 as *const ()))
            .c("numberWithUnsignedChar:", f!(n_with_u8 as *const ()))
            .c("numberWithShort:", f!(n_with_i16 as *const ()))
            .c("numberWithLong:", f!(n_with_i64 as *const ()))
            .c("numberWithLongLong:", f!(n_with_i64 as *const ()))
            .c("numberWithInteger:", f!(n_with_i64 as *const ()))
            .c("numberWithUnsignedLong:", f!(n_with_u64 as *const ()))
            .c("numberWithUnsignedLongLong:", f!(n_with_u64 as *const ()))
            .c("numberWithUnsignedInteger:", f!(n_with_u64 as *const ()))
            .c("numberWithDouble:", f!(n_with_f64 as *const ()))
            .c("numberWithFloat:", f!(n_with_f32 as *const ()))
            .c("numberWithBool:", f!(n_with_bool as *const ()))
            .i("initWithInt:", f!(n_init_i32 as *const ()))
            .i("initWithUnsignedInt:", f!(n_init_u32 as *const ()))
            .i("initWithChar:", f!(n_init_i8 as *const ()))
            .i("initWithUnsignedChar:", f!(n_init_u8 as *const ()))
            .i("initWithShort:", f!(n_init_i16 as *const ()))
            .i("initWithUnsignedShort:", f!(n_init_u16 as *const ()))
            .i("initWithUnsignedLong:", f!(n_init_u64 as *const ()))
            .i("initWithFloat:", f!(n_init_f32 as *const ()))
            .i("initWithLong:", f!(n_init_i64 as *const ()))
            .i("initWithUnsignedLongLong:", f!(n_init_u64 as *const ()))
            .i("initWithUnsignedInteger:", f!(n_init_u64 as *const ()))
            .i("shortValue", f!(n_i32 as *const ()))
            .i("unsignedShortValue", f!(n_i32 as *const ()))
            .i("unsignedCharValue", f!(n_i32 as *const ()))
            .i("unsignedLongValue", f!(n_i64 as *const ()))
            .i("initWithInteger:", f!(n_init_i64 as *const ()))
            .i("initWithLongLong:", f!(n_init_i64 as *const ()))
            .i("initWithDouble:", f!(n_init_f64 as *const ()))
            .i("initWithBool:", f!(n_init_bool as *const ()))
            .i("intValue", f!(n_i32 as *const ()))
            .i("unsignedIntValue", f!(n_i32 as *const ()))
            .i("integerValue", f!(n_i64 as *const ()))
            .i("unsignedIntegerValue", f!(n_i64 as *const ()))
            .i("longValue", f!(n_i64 as *const ()))
            .i("longLongValue", f!(n_i64 as *const ()))
            .i("unsignedLongLongValue", f!(n_i64 as *const ()))
            .i("charValue", f!(n_i8 as *const ()))
            .i("boolValue", f!(n_bool as *const ()))
            .i("doubleValue", f!(n_f64 as *const ()))
            .i("floatValue", f!(n_f32 as *const ()))
            .i("description", f!(n_description as *const ()))
            .i("stringValue", f!(n_description as *const ()))
            .i("isEqual:", f!(n_is_equal as *const ()))
            .i("isEqualToNumber:", f!(n_is_equal as *const ()))
            .i("hash", f!(n_hash as *const ()))
            .i("compare:", f!(n_compare as *const ()))
            .i("copyWithZone:", f!(retain_self as *const ())),
        ClassDef::new("NSArray", Some("NSObject"))
            .c("array", f!(a_cls_array as *const ()))
            .c("arrayWithObject:", f!(a_cls_with_object as *const ()))
            .c("arrayWithObjects:", f!(asm::t_array_with_objects as *const ()))
            .c("arrayWithObjects:count:", f!(a_cls_with_objects_count as *const ()))
            .c("arrayWithArray:", f!(a_cls_with_array as *const ()))
            .i("init", f!(a_init as *const ()))
            .i("initWithObjects:count:", f!(a_init_count as *const ()))
            .i("initWithObjects:", f!(asm::t_init_array_objects as *const ()))
            .i("initWithArray:", f!(a_init_with_array as *const ()))
            .i("count", f!(a_count as *const ()))
            .i("objectAtIndex:", f!(a_at as *const ()))
            .i("objectAtIndexedSubscript:", f!(a_at as *const ()))
            .i("firstObject", f!(a_first as *const ()))
            .i("lastObject", f!(a_last as *const ()))
            .i("containsObject:", f!(a_contains as *const ()))
            .i("indexOfObject:", f!(a_index_of as *const ()))
            .i("description", f!(coll_description as *const ()))
            .i("componentsJoinedByString:", f!(a_joined as *const ()))
            .i("countByEnumeratingWithState:objects:count:", f!(coll_enumerate as *const ()))
            .i("copyWithZone:", f!(a_copy as *const ()))
            .i("mutableCopyWithZone:", f!(a_mutable_copy as *const ()))
            .i("isEqualToArray:", f!(a_is_equal_array as *const ()))
            .i("isEqual:", f!(a_is_equal_array as *const ()))
            .i("arrayByAddingObject:", f!(a_adding as *const ()))
            .i("makeObjectsPerformSelector:", f!(a_make_perform as *const ()))
            .i("sortedArrayUsingSelector:", f!(a_sorted_sel as *const ())),
        ClassDef::new("NSMutableArray", Some("NSArray"))
            .c("arrayWithCapacity:", f!(m_cls_capacity as *const ()))
            .i("initWithCapacity:", f!(m_init_capacity as *const ()))
            .i("addObject:", f!(m_add as *const ()))
            .i("insertObject:atIndex:", f!(m_insert as *const ()))
            .i("removeObjectAtIndex:", f!(m_remove_at as *const ()))
            .i("removeLastObject", f!(m_remove_last as *const ()))
            .i("removeAllObjects", f!(m_remove_all as *const ()))
            .i("removeObject:", f!(m_remove_object as *const ()))
            .i("replaceObjectAtIndex:withObject:", f!(m_replace as *const ()))
            .i("setObject:atIndexedSubscript:", f!(m_set_at_subscript as *const ()))
            .i("addObjectsFromArray:", f!(m_add_from as *const ()))
            .i("exchangeObjectAtIndex:withObjectAtIndex:", f!(m_exchange as *const ()))
            .i("sortUsingSelector:", f!(m_sort_sel as *const ())),
        ClassDef::new("NSDictionary", Some("NSObject"))
            .c("dictionary", f!(d_cls_dict as *const ()))
            .c("dictionaryWithObject:forKey:", f!(d_cls_with_obj_key as *const ()))
            .c("dictionaryWithObjects:forKeys:count:", f!(d_cls_with_objs_keys as *const ()))
            .c("dictionaryWithObjectsAndKeys:", f!(asm::t_dict_with_objects_keys as *const ()))
            .c("dictionaryWithDictionary:", f!(d_cls_with_dict as *const ()))
            .i("init", f!(d_init as *const ()))
            .i("initWithObjects:forKeys:count:", f!(d_init_objs_keys as *const ()))
            .i("count", f!(a_count as *const ()))
            .i("objectForKey:", f!(d_get as *const ()))
            .i("objectForKeyedSubscript:", f!(d_get as *const ()))
            .i("valueForKey:", f!(d_get as *const ()))
            .i("allKeys", f!(d_all_keys as *const ()))
            .i("allValues", f!(d_all_values as *const ()))
            .i("description", f!(coll_description as *const ()))
            .i("countByEnumeratingWithState:objects:count:", f!(coll_enumerate as *const ()))
            .i("copyWithZone:", f!(a_copy as *const ()))
            .i("mutableCopyWithZone:", f!(d_mutable_copy as *const ())),
        ClassDef::new("NSMutableDictionary", Some("NSDictionary"))
            .c("dictionaryWithCapacity:", f!(m_cls_capacity_dict as *const ()))
            .i("initWithCapacity:", f!(m_init_capacity_dict as *const ()))
            .i("setObject:forKey:", f!(d_set as *const ()))
            .i("setObject:forKeyedSubscript:", f!(d_set_value as *const ()))
            .i("setValue:forKey:", f!(d_set_value as *const ()))
            .i("removeObjectForKey:", f!(d_remove as *const ()))
            .i("removeAllObjects", f!(m_remove_all as *const ()))
            .i("addEntriesFromDictionary:", f!(d_add_entries as *const ())),
        ClassDef::new("NSAutoreleasePool", Some("NSObject"))
            .c("addObject:", f!(pool_add as *const ()))
            .i("init", f!(pool_init as *const ()))
            .i("drain", f!(pool_drain as *const ()))
            .i("release", f!(pool_drain as *const ())),
        ClassDef::new("NSProcessInfo", Some("NSObject"))
            .c("processInfo", f!(pi_process_info as *const ()))
            .i("arguments", f!(pi_arguments as *const ()))
            .i("processName", f!(pi_process_name as *const ()))
            .i("processIdentifier", f!(pi_pid as *const ()))
            .i("environment", f!(pi_environment as *const ()))
            .i("hostName", f!(pi_host_name as *const ()))
            .i("operatingSystemVersionString", f!(pi_os_version as *const ()))
            .i("processorCount", f!(pi_cpu_count as *const ()))
            .i("activeProcessorCount", f!(pi_cpu_count as *const ())),
        ClassDef::new("NSBundle", Some("NSObject"))
            .c("mainBundle", f!(b_main as *const ()))
            .i("bundlePath", f!(b_path as *const ()))
            .i("resourcePath", f!(b_resource_path as *const ()))
            .i("executablePath", f!(b_exec_path as *const ()))
            .i("bundleIdentifier", f!(b_identifier as *const ()))
            .i("infoDictionary", f!(b_info as *const ()))
            .i("objectForInfoDictionaryKey:", f!(b_info_key as *const ())),
        ClassDef::new("NSNotification", Some("NSObject"))
            .c("notificationWithName:object:", f!(nt_cls_with_name as *const ()))
            .c("notificationWithName:object:userInfo:", f!(nt_cls_with_name_info as *const ()))
            .i("initWithName:object:userInfo:", f!(nt_init as *const ()))
            .i("name", f!(nt_name as *const ()))
            .i("object", f!(nt_object as *const ()))
            .i("userInfo", f!(nt_user_info as *const ())),
        ClassDef::new("NSNotificationCenter", Some("NSObject"))
            .c("defaultCenter", f!(nc_default as *const ()))
            .i("addObserver:selector:name:object:", f!(nc_add as *const ()))
            .i("removeObserver:", f!(nc_remove as *const ()))
            .i("removeObserver:name:object:", f!(nc_remove_name as *const ()))
            .i("postNotification:", f!(nc_post as *const ()))
            .i("postNotificationName:object:", f!(nc_post_name as *const ()))
            .i("postNotificationName:object:userInfo:", f!(nc_post_name_info as *const ())),
        ClassDef::new("NSException", Some("NSObject"))
            .c("exceptionWithName:reason:userInfo:", f!(ex_cls_with as *const ()))
            .c("raise:format:", f!(asm::t_exc_raise as *const ()))
            .i("initWithName:reason:userInfo:", f!(ex_init as *const ()))
            .i("raise", f!(asm::t_ex_raise as *const ()))
            .i("name", f!(ex_name as *const ()))
            .i("reason", f!(ex_reason as *const ()))
            .i("description", f!(ex_reason as *const ())),
        ClassDef::new("NSThread", Some("NSObject")).c("isMainThread", f!(obj_yes as *const ())).i("isMainThread", f!(obj_yes as *const ())),
        ClassDef::new("NSDate", Some("NSObject"))
            .c("date", f!(date_now as *const ()))
            .c("timeIntervalSinceReferenceDate", f!(date_ref_now as *const ()))
            .i("init", f!(date_init as *const ()))
            .i("timeIntervalSince1970", f!(date_since_1970 as *const ()))
            .i("timeIntervalSinceNow", f!(date_since_now as *const ()))
            .i("timeIntervalSinceDate:", f!(date_since_date as *const ()))
            .i("copyWithZone:", f!(retain_self as *const ())),
    ]
}

extern "sysv64" fn m_cls_capacity_dict(cls: usize, _s: Sel, _n: u64) -> Id {
    ar(new_dict_of(cls, &[]))
}
extern "sysv64" fn m_init_capacity_dict(o: Id, s: Sel, _n: u64) -> Id {
    d_init(o, s)
}

// ---------------------------------------------------------------- variadic + C functions

pub const VK_NSLOG: u32 = 0;
pub const VK_STR_WITH_FORMAT: u32 = 1;
pub const VK_INIT_WITH_FORMAT: u32 = 2;
pub const VK_STR_APPENDING_FORMAT: u32 = 3;
pub const VK_APPEND_FORMAT: u32 = 4;
pub const VK_ARRAY_WITH_OBJECTS: u32 = 5;
pub const VK_INIT_ARRAY_OBJECTS: u32 = 6;
pub const VK_DICT_WITH_OBJECTS_KEYS: u32 = 7;
pub const VK_EXC_RAISE: u32 = 8;
pub const VK_PREDICATE: u32 = 9;
pub const VK_INIT_PAIRS: u32 = 10;
pub const VK_SET_OBJECTS: u32 = 11;

pub(super) fn nil_terminated(first: Id, va: &mut VaList) -> Vec<Id> {
    let mut v = Vec::new();
    let mut cur = first;
    while cur != 0 && v.len() < 1 << 20 {
        v.push(cur);
        // SAFETY: guest passes a nil-terminated list of object pointers.
        cur = unsafe { va.gp() } as usize;
    }
    v
}

/// SAFETY: `fixed` holds the spilled register arguments; `va` the variadic rest.
pub unsafe fn va_call(kind: u32, fixed: &[u64], va: &mut VaList) -> u64 {
    let a = |i: usize| fixed[i] as usize;
    (match kind {
        VK_NSLOG => {
            let msg = format_ns(a(0), va);
            nslog(&msg);
            0
        }
        VK_STR_WITH_FORMAT => {
            let t = format_ns(a(2), va);
            ar(new_string_of(a(0), &t))
        }
        VK_INIT_WITH_FORMAT => {
            let t = format_ns(a(2), va);
            set_str(a(0), t);
            a(0)
        }
        VK_STR_APPENDING_FORMAT => {
            let t = format_ns(a(2), va);
            str_ar(&(nsstr(a(0)) + &t))
        }
        VK_APPEND_FORMAT => {
            let t = format_ns(a(2), va);
            let s = nsstr(a(0)) + &t;
            set_str(a(0), s);
            0
        }
        VK_ARRAY_WITH_OBJECTS => {
            let v = nil_terminated(a(2), va);
            ar(new_array_of(a(0), &v))
        }
        VK_INIT_ARRAY_OBJECTS => {
            let v = nil_terminated(a(2), va);
            set_array(a(0), v)
        }
        VK_DICT_WITH_OBJECTS_KEYS => {
            let v = nil_terminated_pairs(a(2), va);
            ar(new_dict_of(a(0), &v))
        }
        VK_INIT_PAIRS => super::base4::init_pairs(a(0), a(2), va),
        VK_SET_OBJECTS => super::base4::set_objects(a(0), a(2), va),
        VK_PREDICATE => super::sysfw::predicate_va(a(0), a(2), va),
        VK_EXC_RAISE => {
            let reason = format_ns(a(3), va);
            if THROWER.load(Ordering::Relaxed) != 0 {
                return ex_cls_with(host_class("NSException"), 0, a(2), str_ar(&reason), 0) as u64;
            }
            fatal(&format!("Das Programm hat eine Objective-C-Ausnahme ausgelöst: {}: {reason}", nsstr(a(2))))
        }
        _ => 0,
    }) as u64
}

pub(super) fn nil_terminated_pairs(first: Id, va: &mut VaList) -> Vec<(Id, Id)> {
    let mut v = Vec::new();
    let mut obj = first;
    while obj != 0 && v.len() < 1 << 20 {
        // SAFETY: object, key, object, key, ..., nil
        let key = unsafe { va.gp() } as usize;
        v.push((key, obj));
        obj = unsafe { va.gp() } as usize;
    }
    v
}

/// NSLog: "date time.ms prog[pid:tid] message" on stderr.
pub fn nslog(msg: &str) {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    // SAFETY: plain out-parameter call.
    let t = unsafe {
        let mut st = std::mem::zeroed();
        GetLocalTime(&mut st);
        st
    };
    // SAFETY: trivial Win32 call.
    let tid = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    let mut line = format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} {}[{}:{}] {}",
        t.wYear,
        t.wMonth,
        t.wDay,
        t.wHour,
        t.wMinute,
        t.wSecond,
        t.wMilliseconds,
        process_name(),
        std::process::id(),
        tid,
        msg
    );
    if !line.ends_with('\n') {
        line.push('\n');
    }
    if shims::with(|s| {
        let o = shims::STDOUTP.get();
        s.flush_file(o);
        let _ = s.fd_write(2, line.as_bytes());
    })
    .is_none()
    {
        eprint!("{line}");
    }
}

extern "sysv64" fn c_nslogv(fmt: Id, va: *mut VaList) {
    if va.is_null() {
        return;
    }
    // SAFETY: SysV va_list argument.
    let msg = format_ns(fmt, unsafe { &mut *va });
    nslog(&msg);
}
extern "sysv64" fn c_string_from_class(cls: usize) -> Id {
    if cls == 0 {
        return 0;
    }
    str_ar(&class_name(cls))
}
extern "sysv64" fn c_string_from_selector(s: Sel) -> Id {
    if s == 0 {
        return 0;
    }
    str_ar(&sel_name(s))
}
extern "sysv64" fn c_selector_from_string(o: Id) -> Sel {
    if o == 0 {
        return 0;
    }
    sel_intern(nsstr(o).as_bytes())
}
extern "sysv64" fn c_class_from_string(o: Id) -> usize {
    host_class(&nsstr(o))
}
extern "sysv64" fn c_string_from_protocol(p: usize) -> Id {
    str_ar(&protocol_name(p))
}
extern "sysv64" fn c_home() -> Id {
    str_ar(&std::env::var("USERPROFILE").unwrap_or_default().replace('\\', "/"))
}
extern "sysv64" fn c_tmp() -> Id {
    str_ar(&format!("{}/", std::env::temp_dir().to_string_lossy().replace('\\', "/").trim_end_matches('/')))
}
extern "sysv64" fn c_user() -> Id {
    str_ar(&std::env::var("USERNAME").unwrap_or_default())
}
fn g(v: f64) -> String {
    Num::D(v).text()
}
extern "sysv64" fn c_string_from_rect(r: Rect) -> Id {
    str_ar(&format!("{{{{{}, {}}}, {{{}, {}}}}}", g(r.x), g(r.y), g(r.w), g(r.h)))
}
extern "sysv64" fn c_string_from_point(p: Point) -> Id {
    str_ar(&format!("{{{}, {}}}", g(p.x), g(p.y)))
}
extern "sysv64" fn c_string_from_size(s: Size) -> Id {
    str_ar(&format!("{{{}, {}}}", g(s.w), g(s.h)))
}

pub fn function_symbol(name: &str) -> Option<usize> {
    Some(match name {
        "NSLog" => f!(asm::t_nslog as *const ()),
        "NSLogv" => f!(c_nslogv as *const ()),
        "NSStringFromClass" => f!(c_string_from_class as *const ()),
        "NSStringFromSelector" => f!(c_string_from_selector as *const ()),
        "NSSelectorFromString" => f!(c_selector_from_string as *const ()),
        "NSClassFromString" => f!(c_class_from_string as *const ()),
        "NSStringFromProtocol" => f!(c_string_from_protocol as *const ()),
        "NSHomeDirectory" => f!(c_home as *const ()),
        "NSTemporaryDirectory" => f!(c_tmp as *const ()),
        "NSUserName" | "NSFullUserName" => f!(c_user as *const ()),
        "NSStringFromRect" | "NSStringFromCGRect" => f!(c_string_from_rect as *const ()),
        "NSStringFromPoint" | "NSStringFromCGPoint" => f!(c_string_from_point as *const ()),
        "NSStringFromSize" | "NSStringFromCGSize" => f!(c_string_from_size as *const ()),
        _ => return None,
    })
}
