//! Objective-C runtime (objc4 ABI v2, x86_64) plus Foundation/AppKit subsets.
//!
//! Object model: every object is a heap block whose first word is its class pointer
//! (`isa`, no tagged/non-pointer isa). Classes are ABI-compatible `class_t` records:
//! host classes (NSObject, NSString, NSWindow, ...) are built in leaked memory at
//! runtime start, guest classes live in the loaded image and are realized from
//! `__objc_classlist`. Method tables, retain counts, weak references and the host
//! objects' native state ("payload") live in Rust maps behind one mutex. The lock is
//! never held while guest code runs.

pub mod appkit;
mod asm;
mod car;
pub mod cf;
mod base4;
mod kvc;
mod kvo;
mod reflect;
mod metal;
mod split;
mod units;
mod uti;
mod texts;
mod gaps;
mod docs;
mod opqueue;
mod glyph;
mod simplex;
mod imageio;
mod views4;
mod nibarc;
mod sysc;
mod chain;
mod sysfw;
pub use sysc::scan;
pub mod dispatch;
pub mod found2;
pub mod foundation;
mod win;

use super::macho::MachO;
use super::shims::{self, GuestCell};
use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

pub type Id = usize;
pub type Sel = usize;

// ---------------------------------------------------------------- selectors

struct SelTable {
    by_name: HashMap<Vec<u8>, usize>,
    ptrs: HashSet<usize>,
}
/// Interned selector strings are leaked and stay valid for the whole process, so SEL
/// values are stable across guest runs (and can be cached in statics).
static SELS: Mutex<Option<SelTable>> = Mutex::new(None);

fn sels() -> MutexGuard<'static, Option<SelTable>> {
    SELS.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn sel_intern(name: &[u8]) -> Sel {
    let name = match name.iter().position(|&b| b == 0) {
        Some(i) => &name[..i],
        None => name,
    };
    let mut g = sels();
    let t = g.get_or_insert_with(|| SelTable { by_name: HashMap::new(), ptrs: HashSet::new() });
    if let Some(&p) = t.by_name.get(name) {
        return p;
    }
    let c = CString::new(name).unwrap_or_default();
    let p = Box::leak(c.into_boxed_c_str()).as_ptr() as usize;
    t.by_name.insert(name.to_vec(), p);
    t.ptrs.insert(p);
    p
}

fn is_interned(p: usize) -> bool {
    sels().as_ref().is_some_and(|t| t.ptrs.contains(&p))
}

/// Name of a selector (SELs are C strings).
pub fn sel_name(s: Sel) -> String {
    if s == 0 {
        return "(null)".into();
    }
    // SAFETY: SELs are interned NUL-terminated strings (or guest selector strings).
    unsafe { String::from_utf8_lossy(shims::cstr_n(s as *const u8, 4096)).into_owned() }
}

/// `sel!("name:")` – interned selector, cached per call site.
#[macro_export]
macro_rules! sel {
    ($s:literal) => {{
        static C: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        *C.get_or_init(|| $crate::macrt::objc::sel_intern($s.as_bytes()))
    }};
}
pub use crate::sel;

// ---------------------------------------------------------------- classes

/// Host class definition (methods are `extern "sysv64"` functions).
pub struct ClassDef {
    pub name: &'static str,
    pub sup: Option<&'static str>,
    pub imethods: Vec<(&'static str, usize)>,
    pub cmethods: Vec<(&'static str, usize)>,
}

impl ClassDef {
    pub fn new(name: &'static str, sup: Option<&'static str>) -> Self {
        ClassDef { name, sup, imethods: Vec::new(), cmethods: Vec::new() }
    }
    pub fn i(mut self, sel: &'static str, imp: usize) -> Self {
        self.imethods.push((sel, imp));
        self
    }
    pub fn c(mut self, sel: &'static str, imp: usize) -> Self {
        self.cmethods.push((sel, imp));
        self
    }
}

fn all_defs() -> Vec<ClassDef> {
    let mut v = foundation::defs();
    found2::extend(&mut v);
    v.extend(dispatch::defs());
    v.extend(appkit::defs());
    appkit::more::extend(&mut v);
    sysfw::extend(&mut v);
    kvc::extend(&mut v);
    base4::extend(&mut v);
    views4::extend(&mut v);
    units::extend(&mut v);
    uti::extend(&mut v);
    texts::extend(&mut v);
    gaps::extend(&mut v);
    docs::extend(&mut v);
    chain::extend(&mut v);
    metal::extend(&mut v);
    imageio::extend(&mut v);
    split::extend(&mut v);
    appkit::autolayout::extend(&mut v);
    kvo::extend(&mut v);
    opqueue::extend(&mut v);
    // superclasses first
    let mut out: Vec<ClassDef> = Vec::with_capacity(v.len());
    let mut done: HashSet<&'static str> = HashSet::new();
    while !v.is_empty() {
        let names: HashSet<&'static str> = v.iter().map(|d| d.name).collect();
        let (ready, rest): (Vec<_>, Vec<_>) = v.into_iter().partition(|d| d.sup.is_none_or(|s| done.contains(s) || !names.contains(s)));
        assert!(!ready.is_empty(), "Klassen im Kreis");
        done.extend(ready.iter().map(|d| d.name));
        out.extend(ready);
        v = rest;
    }
    out
}

/// Names of all host classes (for `inspect`, no runtime needed).
pub fn host_class_names() -> &'static HashSet<&'static str> {
    static N: std::sync::OnceLock<HashSet<&'static str>> = std::sync::OnceLock::new();
    N.get_or_init(|| all_defs().iter().map(|d| d.name).collect())
}

/// Every selector some host class implements.
pub fn host_selectors() -> HashSet<&'static str> {
    all_defs().iter().flat_map(|d| d.imethods.iter().chain(&d.cmethods).map(|m| m.0)).collect()
}

pub struct ClassInfo {
    pub name: String,
    pub name_ptr: usize,
    pub meta: bool,
    /// For a metaclass: the class it describes.
    pub nonmeta: usize,
    pub sup: usize,
    pub methods: HashMap<Sel, usize>,
    pub instance_size: usize,
    pub host: bool,
    /// Placeholder for a framework class Machdock does not implement.
    pub missing: bool,
    pub cxx: bool,
    pub initialized: bool,
    pub protocols: Vec<String>,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub w: f64,
    pub h: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// Native state attached to host objects.
pub enum Payload {
    Str(foundation::StrBuf),
    Num(foundation::Num),
    /// Retained elements.
    Array(Vec<Id>),
    /// Retained keys and values, insertion ordered.
    Dict(Vec<(Id, Id)>),
    Notification { name: Id, object: Id, user_info: Id },
    Exception { name: String, reason: String },
    View(Box<appkit::ViewData>),
    Window(Box<appkit::WindowData>),
    Menu(Box<appkit::MenuData>),
    MenuItem(Box<appkit::ItemData>),
    Font(appkit::FontSpec),
    Color([f64; 4]),
    Alert(Box<appkit::AlertData>),
    WinController { window: Id },
    Timer(Box<appkit::TimerData>),
    Path(Box<appkit::PathData>),
    Event(appkit::EventData),
    Defaults,
    /// State owned by one class implementation.
    Any(Box<dyn std::any::Any + Send>),
}

impl Payload {
    /// Objects owned by this payload (released when the owner is disposed).
    fn owned(&self) -> Vec<Id> {
        match self {
            Payload::Array(v) => v.clone(),
            Payload::Dict(v) => v.iter().flat_map(|&(k, o)| [k, o]).collect(),
            Payload::Notification { name, user_info, .. } => vec![*name, *user_info],
            Payload::View(v) => v.subviews.iter().copied().chain([v.image, v.menu]).chain(v.segments.iter().map(|s| s.image)).collect(),
            Payload::Window(w) => vec![w.content, w.toolbar_view],
            Payload::Menu(m) => m.items.clone(),
            Payload::MenuItem(i) => vec![i.submenu, i.represented],
            Payload::Alert(a) => a.buttons_objs.clone(),
            Payload::WinController { window } => vec![*window],
            Payload::Timer(t) => vec![t.target, t.arg],
            _ => Vec::new(),
        }
    }
}

/// Hash for addresses: they need no protection against chosen keys, only speed.
#[derive(Default, Clone, Copy)]
pub struct AddrHash(u64);
impl std::hash::Hasher for AddrHash {
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 32)
    }
    fn write(&mut self, b: &[u8]) {
        for x in b {
            self.write_u64(*x as u64);
        }
    }
    fn write_u64(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
    fn write_usize(&mut self, v: usize) {
        self.write_u64(v as u64);
    }
}
pub type AddrMap<K, V> = HashMap<K, V, std::hash::BuildHasherDefault<AddrHash>>;

/// Changes whenever methods or classes change; the threads' own method caches check it.
static EPOCH: AtomicUsize = AtomicUsize::new(1);
const NEAR: usize = 2048;
type Near = (usize, Box<[(usize, usize, usize)]>);
thread_local! {
    /// Method cache of this thread: (class, selector, implementation), found without a lock.
    static NEARBY: std::cell::RefCell<Near> = std::cell::RefCell::new((0, vec![(0, 0, 0); NEAR].into()));
}
fn near_slot(cls: usize, sel: Sel) -> usize {
    ((cls >> 4) ^ (sel >> 3) ^ (sel >> 14)) & (NEAR - 1)
}
fn near_get(cls: usize, sel: Sel) -> Option<usize> {
    NEARBY
        .try_with(|n| {
            let n = n.borrow();
            let e = n.1[near_slot(cls, sel)];
            (e.0 == cls && e.1 == sel && cls != 0 && n.0 == EPOCH.load(Ordering::Acquire)).then_some(e.2)
        })
        .ok()
        .flatten()
}
fn near_put(epoch: usize, cls: usize, sel: Sel, imp: usize) {
    let _ = NEARBY.try_with(|n| {
        let mut n = n.borrow_mut();
        if n.0 != epoch {
            n.1.fill((0, 0, 0));
            n.0 = epoch;
        }
        n.1[near_slot(cls, sel)] = (cls, sel, imp);
    });
}

pub struct Rt {
    pub classes: AddrMap<usize, ClassInfo>,
    pub by_name: HashMap<String, usize>,
    cache: AddrMap<(usize, Sel), usize>,
    /// Retain counts of live heap objects. Objects not in this map are immortal
    /// (classes, constant strings) or already deallocating.
    pub rc: AddrMap<Id, usize>,
    pub payload: AddrMap<Id, Payload>,
    weak: AddrMap<Id, Vec<usize>>,
    assoc: AddrMap<(Id, usize), Id>,
    pub singletons: HashMap<&'static str, Id>,
    loads: Vec<(usize, usize)>,
    /// Address ranges of the loaded guest images.
    images: Vec<(usize, usize)>,
    protocols: HashMap<String, usize>,
    /// Data symbols for NSString constants (`NSWindowWillCloseNotification`, ...).
    pub string_consts: HashMap<&'static str, usize>,
    pub guest_classes: Vec<usize>,
}

static RT: Mutex<Option<Rt>> = Mutex::new(None);

fn new_rt() -> Rt {
    Rt {
        classes: AddrMap::default(),
        by_name: HashMap::new(),
        cache: AddrMap::default(),
        rc: AddrMap::default(),
        payload: AddrMap::default(),
        weak: AddrMap::default(),
        assoc: AddrMap::default(),
        singletons: HashMap::new(),
        loads: Vec::new(),
        images: Vec::new(),
        protocols: HashMap::new(),
        string_consts: HashMap::new(),
        guest_classes: Vec::new(),
    }
}

/// Debug builds report a lock taken twice on one thread instead of hanging.
#[cfg(debug_assertions)]
pub struct Held(usize);
#[cfg(debug_assertions)]
thread_local!(static HELD: std::cell::RefCell<[Option<&'static std::panic::Location<'static>>; 2]> = const { std::cell::RefCell::new([None; 2]) });
#[cfg(debug_assertions)]
#[track_caller]
pub fn held(i: usize) -> Held {
    let at = std::panic::Location::caller();
    HELD.with(|l| {
        if let Some(o) = l.borrow()[i] {
            eprintln!("[lock] {i}: {at} innerhalb von {o}\n{}", std::backtrace::Backtrace::force_capture());
            std::process::exit(3);
        }
        l.borrow_mut()[i] = Some(at);
    });
    Held(i)
}
#[cfg(debug_assertions)]
impl Drop for Held {
    fn drop(&mut self) {
        HELD.with(|l| l.borrow_mut()[self.0] = None);
    }
}

/// Run `f` with the runtime state. Never call guest code inside `f`.
#[cfg_attr(debug_assertions, track_caller)]
/// The lock is held for a few dozen instructions at most: waiting actively for a moment is
/// far cheaper than putting the thread to sleep.
fn rt_lock() -> std::sync::MutexGuard<'static, Option<Rt>> {
    for i in 0..400 {
        if let Ok(g) = RT.try_lock() {
            return g;
        }
        for _ in 0..(1 << (i / 60)) {
            std::hint::spin_loop();
        }
    }
    RT.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn rt<R>(f: impl FnOnce(&mut Rt) -> R) -> R {
    #[cfg(debug_assertions)]
    let _h = held(0);
    let mut g = rt_lock();
    f(g.get_or_insert_with(new_rt))
}

/// `__objc_empty_cache` / `_objc_empty_vtable` (only their addresses matter).
pub static EMPTY_CACHE: GuestCell<[usize; 4]> = GuestCell::new([0; 4]);
pub static EMPTY_VTABLE: GuestCell<[usize; 4]> = GuestCell::new([0; 4]);
static ZERO_RECT: GuestCell<[f64; 4]> = GuestCell::new([0.0; 4]);

const RO_META: u32 = 1;
const RO_ROOT: u32 = 2;
const RO_HAS_CXX_STRUCTORS: u32 = 4;

/// Allocates an ABI-compatible class + metaclass pair. Returns (class, metaclass).
fn alloc_class_pair(name: &str, sup: usize, sup_meta: usize, root_meta: usize, size: u32) -> (usize, usize) {
    // [class: 5 words][meta: 5 words][ro: 9 words][meta ro: 9 words]
    // arm64 Swift code keeps only 36 bits of a class pointer: there the classes lie below 64 GB
    let low = if super::arm::mode() { super::arm::lowheap::alloc(28 * 8, true) as *mut [usize; 28] } else { std::ptr::null_mut() };
    // SAFETY: 28 zeroed words that are never freed.
    let mem: &'static mut [usize; 28] = if low.is_null() { Box::leak(Box::new([0usize; 28])) } else { unsafe { &mut *low } };
    let base = mem.as_ptr() as usize;
    let cls = base;
    let meta = base + 5 * 8;
    let ro = base + 10 * 8;
    let mro = base + 19 * 8;
    let cname = Box::leak(CString::new(name).unwrap_or_default().into_boxed_c_str()).as_ptr() as usize;
    let root = sup == 0;
    mem[0] = meta;
    mem[1] = sup;
    mem[2] = EMPTY_CACHE.addr();
    mem[4] = ro;
    mem[5] = if root { meta } else { root_meta };
    mem[6] = if root { cls } else { sup_meta };
    mem[7] = EMPTY_CACHE.addr();
    mem[9] = mro;
    // class_ro_t: flags/instanceStart, instanceSize/reserved, ivarLayout, name, ...
    mem[10] = (if root { RO_ROOT } else { 0 }) as usize | (8usize << 32);
    mem[11] = size as usize;
    mem[13] = cname;
    mem[19] = (RO_META | if root { RO_ROOT } else { 0 }) as usize | (40usize << 32);
    mem[20] = 40;
    mem[22] = cname;
    (cls, meta)
}

impl Rt {
    fn add_class(&mut self, name: &str, sup: usize, missing: bool, imethods: &[(Sel, usize)], cmethods: &[(Sel, usize)]) -> usize {
        let (sup_meta, root_meta, size) = if sup == 0 {
            (0, 0, 8)
        } else {
            let sm = self.isa_of_class(sup);
            let mut r = sm;
            while let Some(ci) = self.classes.get(&r) {
                if ci.sup == 0 || !self.classes.get(&ci.sup).is_some_and(|c| c.meta) {
                    break;
                }
                r = ci.sup;
            }
            (sm, r, self.classes.get(&sup).map(|c| c.instance_size).unwrap_or(8))
        };
        // Swift reads code, domain and info of an NSError from its fields
        let size = if name == "NSError" { 40 } else { size };
        let (cls, meta) = alloc_class_pair(name, sup, sup_meta, root_meta, size as u32);
        // SAFETY: freshly allocated class record; word 3 of ro (offset 24) holds the name.
        let name_ptr = unsafe { *((cls + 10 * 8 + 24) as *const usize) };
        let mk = |is_meta: bool, s: usize, m: &[(Sel, usize)]| ClassInfo {
            name: name.to_string(),
            name_ptr,
            meta: is_meta,
            nonmeta: cls,
            sup: s,
            methods: m.iter().copied().collect(),
            instance_size: if is_meta { 40 } else { size },
            host: true,
            missing,
            cxx: false,
            initialized: false,
            protocols: Vec::new(),
        };
        self.classes.insert(cls, mk(false, sup, imethods));
        self.classes.insert(meta, mk(true, if sup == 0 { cls } else { sup_meta }, cmethods));
        self.by_name.insert(name.to_string(), cls);
        cls
    }

    /// Metaclass of a class object (its isa).
    pub fn isa_of_class(&self, cls: usize) -> usize {
        if cls == 0 {
            return 0;
        }
        // SAFETY: `cls` is a registered class record (host or realized guest class).
        unsafe { *(cls as *const usize) }
    }

    fn find_method(&self, cls: usize, sel: Sel) -> Option<usize> {
        let mut c = cls;
        let mut guard = 0;
        while c != 0 && guard < 256 {
            let ci = self.classes.get(&c)?;
            if let Some(&imp) = ci.methods.get(&sel) {
                return Some(imp);
            }
            c = ci.sup;
            guard += 1;
        }
        None
    }

    pub fn lookup(&mut self, cls: usize, sel: Sel) -> Option<usize> {
        if let Some(&i) = self.cache.get(&(cls, sel)) {
            return Some(i);
        }
        let imp = self.find_method(cls, sel)?;
        self.cache.insert((cls, sel), imp);
        Some(imp)
    }

    pub fn class_named(&self, name: &str) -> usize {
        if let Some(c) = self.by_name.get(name) {
            return *c;
        }
        // `Module.Class` of a Swift program
        let Some((m, n)) = name.split_once('.').filter(|(_, n)| !n.contains('.')) else { return 0 };
        self.by_name.get(&format!("_TtC{}{m}{}{n}", m.len(), n.len())).copied().unwrap_or(0)
    }

    pub fn is_subclass(&self, mut c: usize, of: usize) -> bool {
        let mut guard = 0;
        while c != 0 && guard < 256 {
            if c == of {
                return true;
            }
            c = self.classes.get(&c).map(|ci| ci.sup).unwrap_or(0);
            guard += 1;
        }
        false
    }

    /// Implementations outside the guest image are Machdock's own.
    pub fn is_host_imp(&self, imp: usize) -> bool {
        !self.images.iter().any(|i| imp >= i.0 && imp < i.0 + i.1)
    }

    fn flush_cache(&mut self) {
        self.cache.clear();
        EPOCH.fetch_add(1, Ordering::Release);
    }
}

/// Class of an object (its isa). Returns 0 for nil.
pub fn class_of(o: Id) -> usize {
    if o == 0 {
        return 0;
    }
    // SAFETY: guest contract: `o` is a valid object whose first word is its class.
    unsafe { *(o as *const usize) }
}

pub fn class_name(cls: usize) -> String {
    rt(|r| r.classes.get(&cls).map(|c| c.name.clone())).unwrap_or_else(|| format!("0x{cls:x}"))
}

pub fn is_class_object(o: Id) -> bool {
    let c = class_of(o);
    rt(|r| r.classes.get(&c).is_some_and(|ci| ci.meta))
}

pub fn host_class(name: &str) -> usize {
    rt(|r| r.class_named(name))
}

/// Is `o` an instance of (a subclass of) the host class `name`?
pub fn is_kind(o: Id, name: &str) -> bool {
    if o == 0 {
        return false;
    }
    let c = class_of(o);
    rt(|r| {
        let target = r.class_named(name);
        target != 0 && r.is_subclass(c, target)
    })
}

// ---------------------------------------------------------------- runtime lifecycle

/// Create the host classes and constants. Called on the host thread before the image
/// is loaded (imports bind to these objects).
pub fn init_runtime() {
    let defs = all_defs();
    rt(|r| {
        *r = new_rt();
        for d in &defs {
            let sup = d.sup.map(|s| r.class_named(s)).unwrap_or(0);
            let im: Vec<(Sel, usize)> = d.imethods.iter().map(|(s, i)| (sel_intern(s.as_bytes()), *i)).collect();
            let cm: Vec<(Sel, usize)> = d.cmethods.iter().map(|(s, i)| (sel_intern(s.as_bytes()), *i)).collect();
            r.add_class(d.name, sup, false, &im, &cm);
        }
    });
    foundation::init_constants();
    appkit::reset();
    gaps::reset();
}

/// Drop all runtime state (host thread, after the guest exited).
pub fn teardown() {
    EPOCH.fetch_add(1, Ordering::Release);
    let mut g = RT.lock().unwrap_or_else(|e| e.into_inner());
    // Payload drops may touch Win32 handles of a thread that is gone; forget them.
    if let Some(r) = g.take() {
        std::mem::forget(r.payload);
    }
    appkit::reset();
    gaps::reset();
}

/// Data/function symbols provided by this module (`None` = not ours).
pub fn resolve_symbol(raw: &str) -> Option<usize> {
    let name = raw.strip_prefix('_').unwrap_or(raw);
    if let Some(c) = name.strip_prefix("OBJC_CLASS_$_") {
        return Some(class_or_placeholder(c));
    }
    if let Some(c) = name.strip_prefix("OBJC_METACLASS_$_") {
        let cls = class_or_placeholder(c);
        return Some(rt(|r| r.isa_of_class(cls)));
    }
    match name {
        "_objc_empty_cache" => return Some(EMPTY_CACHE.addr()),
        "_objc_empty_vtable" => return Some(EMPTY_VTABLE.addr()),
        "__CFConstantStringClassReference" => return Some(host_class("__NSCFConstantString")),
        "NSApp" => return Some(appkit::NSAPP.addr()),
        "NSZeroRect" | "NSZeroPoint" | "NSZeroSize" | "CGRectZero" | "CGPointZero" | "CGSizeZero" => {
            return Some(ZERO_RECT.addr());
        }
        _ => {}
    }
    if let Some(a) = rt(|r| r.string_consts.get(name).copied()) {
        return Some(a);
    }
    function_symbol(name).or_else(|| dispatch::symbol(name)).or_else(|| cf::data_symbol(name)).or_else(|| uti::data_symbol(name)).or_else(|| sysc::data_symbol(name))
}

/// Whether `inspect` should count an import as implemented.
pub fn knows_symbol(raw: &str) -> bool {
    let name = raw.strip_prefix('_').unwrap_or(raw);
    if let Some(c) = name.strip_prefix("OBJC_CLASS_$_").or_else(|| name.strip_prefix("OBJC_METACLASS_$_")) {
        return host_class_names().contains(c);
    }
    matches!(
        name,
        "_objc_empty_cache"
            | "_objc_empty_vtable"
            | "__CFConstantStringClassReference"
            | "NSApp"
            | "NSZeroRect"
            | "NSZeroPoint"
            | "NSZeroSize"
            | "CGRectZero"
            | "CGPointZero"
            | "CGSizeZero"
            | "_NSConcreteStackBlock"
            | "_NSConcreteGlobalBlock"
            | "kCFNull"
    ) || foundation::STRING_CONSTS.contains(&name)
        || function_symbol(name).is_some()
        || name.starts_with("dispatch_")
        || name.starts_with("_dispatch_")
        || cf::is_string_const(name)
        || sysc::knows(name)
}

/// Human-readable name for `missing_symbols`.
pub fn display_symbol(raw: &str) -> Option<String> {
    let name = raw.strip_prefix('_').unwrap_or(raw);
    name.strip_prefix("OBJC_CLASS_$_")
        .or_else(|| name.strip_prefix("OBJC_METACLASS_$_"))
        .map(|c| format!("{c} (Klasse)"))
}

fn class_or_placeholder(name: &str) -> usize {
    rt(|r| {
        let c = r.class_named(name);
        if c != 0 {
            return c;
        }
        let root = r.class_named("NSObject");
        r.add_class(name, root, true, &[], &[])
    })
}

fn function_symbol(name: &str) -> Option<usize> {
    use asm::*;
    let a: usize = match name {
        "objc_msgSend" => objc_msgSend as *const () as usize,
        "objc_msgSend_stret" => objc_msgSend_stret as *const () as usize,
        "objc_msgSend_fpret" => objc_msgSend_fpret as *const () as usize,
        "objc_msgSend_fp2ret" => objc_msgSend_fp2ret as *const () as usize,
        "objc_msgSendSuper" => objc_msgSendSuper as *const () as usize,
        "objc_msgSendSuper2" => objc_msgSendSuper2 as *const () as usize,
        "objc_msgSendSuper_stret" => objc_msgSendSuper_stret as *const () as usize,
        "objc_msgSendSuper2_stret" => objc_msgSendSuper2_stret as *const () as usize,
        "objc_alloc" => crate::macrt::arm::sig::note(file!(), stringify!(o_alloc), o_alloc as *const () as usize),
        "objc_allocWithZone" => crate::macrt::arm::sig::note(file!(), stringify!(o_alloc), o_alloc as *const () as usize),
        "objc_alloc_init" => crate::macrt::arm::sig::note(file!(), stringify!(o_alloc_init), o_alloc_init as *const () as usize),
        "objc_opt_new" => crate::macrt::arm::sig::note(file!(), stringify!(o_opt_new), o_opt_new as *const () as usize),
        "objc_opt_class" => crate::macrt::arm::sig::note(file!(), stringify!(o_opt_class), o_opt_class as *const () as usize),
        "objc_opt_self" => crate::macrt::arm::sig::note(file!(), stringify!(o_opt_self), o_opt_self as *const () as usize),
        "objc_opt_isKindOfClass" => crate::macrt::arm::sig::note(file!(), stringify!(o_opt_is_kind), o_opt_is_kind as *const () as usize),
        "objc_opt_respondsToSelector" => crate::macrt::arm::sig::note(file!(), stringify!(o_opt_responds), o_opt_responds as *const () as usize),
        "objc_retain" | "CFRetain" => crate::macrt::arm::sig::note(file!(), stringify!(o_retain), o_retain as *const () as usize),
        "objc_release" | "CFRelease" => crate::macrt::arm::sig::note(file!(), stringify!(o_release), o_release as *const () as usize),
        "objc_autorelease" | "CFAutorelease" => crate::macrt::arm::sig::note(file!(), stringify!(o_autorelease), o_autorelease as *const () as usize),
        "objc_retainAutorelease" => crate::macrt::arm::sig::note(file!(), stringify!(o_retain_autorelease), o_retain_autorelease as *const () as usize),
        "objc_retainAutoreleasedReturnValue" | "objc_claimAutoreleasedReturnValue" => crate::macrt::arm::sig::note(file!(), stringify!(o_retain), o_retain as *const () as usize),
        "objc_unsafeClaimAutoreleasedReturnValue" => crate::macrt::arm::sig::note(file!(), stringify!(o_opt_self), o_opt_self as *const () as usize),
        "objc_autoreleaseReturnValue" => crate::macrt::arm::sig::note(file!(), stringify!(o_autorelease), o_autorelease as *const () as usize),
        "objc_retainAutoreleaseReturnValue" => crate::macrt::arm::sig::note(file!(), stringify!(o_retain_autorelease), o_retain_autorelease as *const () as usize),
        "objc_storeStrong" => crate::macrt::arm::sig::note(file!(), stringify!(o_store_strong), o_store_strong as *const () as usize),
        "objc_loadWeakRetained" => crate::macrt::arm::sig::note(file!(), stringify!(o_load_weak_retained), o_load_weak_retained as *const () as usize),
        "objc_loadWeak" => crate::macrt::arm::sig::note(file!(), stringify!(o_load_weak), o_load_weak as *const () as usize),
        "objc_storeWeak" => crate::macrt::arm::sig::note(file!(), stringify!(o_store_weak), o_store_weak as *const () as usize),
        "objc_initWeak" => crate::macrt::arm::sig::note(file!(), stringify!(o_store_weak), o_store_weak as *const () as usize),
        "objc_destroyWeak" => crate::macrt::arm::sig::note(file!(), stringify!(o_destroy_weak), o_destroy_weak as *const () as usize),
        "objc_copyWeak" => crate::macrt::arm::sig::note(file!(), stringify!(o_copy_weak), o_copy_weak as *const () as usize),
        "objc_moveWeak" => crate::macrt::arm::sig::note(file!(), stringify!(o_move_weak), o_move_weak as *const () as usize),
        "objc_autoreleasePoolPush" => crate::macrt::arm::sig::note(file!(), stringify!(o_pool_push), o_pool_push as *const () as usize),
        "objc_autoreleasePoolPop" => crate::macrt::arm::sig::note(file!(), stringify!(o_pool_pop), o_pool_pop as *const () as usize),
        "objc_getClass" | "objc_lookUpClass" | "objc_getRequiredClass" => crate::macrt::arm::sig::note(file!(), stringify!(o_get_class), o_get_class as *const () as usize),
        "objc_getMetaClass" => crate::macrt::arm::sig::note(file!(), stringify!(o_get_meta_class), o_get_meta_class as *const () as usize),
        "sel_registerName" | "sel_getUid" => crate::macrt::arm::sig::note(file!(), stringify!(o_sel_register), o_sel_register as *const () as usize),
        "sel_getName" => crate::macrt::arm::sig::note(file!(), stringify!(o_opt_self), o_opt_self as *const () as usize),
        "sel_isEqual" => crate::macrt::arm::sig::note(file!(), stringify!(o_sel_is_equal), o_sel_is_equal as *const () as usize),
        "class_getName" => crate::macrt::arm::sig::note(file!(), stringify!(o_class_get_name), o_class_get_name as *const () as usize),
        "class_getSuperclass" => crate::macrt::arm::sig::note(file!(), stringify!(o_class_get_super), o_class_get_super as *const () as usize),
        "class_getInstanceSize" => crate::macrt::arm::sig::note(file!(), stringify!(o_class_instance_size), o_class_instance_size as *const () as usize),
        "class_isMetaClass" => crate::macrt::arm::sig::note(file!(), stringify!(o_class_is_meta), o_class_is_meta as *const () as usize),
        "class_respondsToSelector" => crate::macrt::arm::sig::note(file!(), stringify!(o_class_responds), o_class_responds as *const () as usize),
        "class_addMethod" => crate::macrt::arm::sig::note(file!(), stringify!(o_class_add_method), o_class_add_method as *const () as usize),
        "class_replaceMethod" => crate::macrt::arm::sig::note(file!(), stringify!(o_class_replace_method), o_class_replace_method as *const () as usize),
        "class_getMethodImplementation" => crate::macrt::arm::sig::note(file!(), stringify!(o_class_get_imp), o_class_get_imp as *const () as usize),
        "class_createInstance" => crate::macrt::arm::sig::note(file!(), stringify!(o_class_create_instance), o_class_create_instance as *const () as usize),
        "class_conformsToProtocol" => crate::macrt::arm::sig::note(file!(), stringify!(o_class_conforms), o_class_conforms as *const () as usize),
        "object_getClass" => crate::macrt::arm::sig::note(file!(), stringify!(o_object_get_class), o_object_get_class as *const () as usize),
        "object_setClass" => crate::macrt::arm::sig::note(file!(), stringify!(o_object_set_class), o_object_set_class as *const () as usize),
        "object_getClassName" => crate::macrt::arm::sig::note(file!(), stringify!(o_object_get_class_name), o_object_get_class_name as *const () as usize),
        "object_dispose" => crate::macrt::arm::sig::note(file!(), stringify!(o_object_dispose), o_object_dispose as *const () as usize),
        "objc_setProperty_atomic" | "objc_setProperty_nonatomic" => crate::macrt::arm::sig::note(file!(), stringify!(o_set_property_strong), o_set_property_strong as *const () as usize),
        "objc_setProperty_atomic_copy" | "objc_setProperty_nonatomic_copy" => crate::macrt::arm::sig::note(file!(), stringify!(o_set_property_copy), o_set_property_copy as *const () as usize),
        "objc_setProperty" => crate::macrt::arm::sig::note(file!(), stringify!(o_set_property), o_set_property as *const () as usize),
        "objc_getProperty" => crate::macrt::arm::sig::note(file!(), stringify!(o_get_property), o_get_property as *const () as usize),
        "objc_copyStruct" | "objc_copyCppObjectAtomic" => crate::macrt::arm::sig::note(file!(), stringify!(o_copy_struct), o_copy_struct as *const () as usize),
        "objc_enumerationMutation" => crate::macrt::arm::sig::note(file!(), stringify!(o_enumeration_mutation), o_enumeration_mutation as *const () as usize),
        "objc_exception_throw" | "objc_exception_rethrow" | "objc_terminate" => crate::macrt::arm::sig::note(file!(), stringify!(o_exception_throw), o_exception_throw as *const () as usize),
        // the name the bundled libc++ was built with
        "_winmac_uncaught" => crate::macrt::arm::sig::note(file!(), stringify!(o_uncaught), o_uncaught as *const () as usize),
        "objc_sync_enter" | "objc_sync_exit" => crate::macrt::arm::sig::note(file!(), stringify!(o_sync), o_sync as *const () as usize),
        "objc_setAssociatedObject" => crate::macrt::arm::sig::note(file!(), stringify!(o_set_assoc), o_set_assoc as *const () as usize),
        "objc_getAssociatedObject" => crate::macrt::arm::sig::note(file!(), stringify!(o_get_assoc), o_get_assoc as *const () as usize),
        "objc_removeAssociatedObjects" => crate::macrt::arm::sig::note(file!(), stringify!(o_remove_assoc), o_remove_assoc as *const () as usize),
        _ => {
            return foundation::function_symbol(name)
                .or_else(|| appkit::function_symbol(name))
                .or_else(|| cf::function_symbol(name))
                .or_else(|| found2::function_symbol(name))
                .or_else(|| sysc::function_symbol(name))
                .or_else(|| imageio::symbol(name))
                .or_else(|| texts::symbol(name))
                .or_else(|| gaps::symbol(name))
                .or_else(|| docs::symbol(name))
                .or_else(|| reflect::symbol(name))
                .or_else(|| metal::symbol(name));
        },
    };
    Some(a)
}

// ---------------------------------------------------------------- image registration

/// Bounds-checked access to the loaded guest image.
struct Img {
    base: usize,
    end: usize,
}

impl Img {
    fn has(&self, a: usize, n: usize) -> bool {
        a >= self.base && a.checked_add(n).is_some_and(|e| e <= self.end)
    }
    fn q(&self, a: usize) -> Option<usize> {
        // SAFETY: range checked against the mapped image.
        self.has(a, 8).then(|| unsafe { (a as *const u64).read_unaligned() } as usize)
    }
    fn d(&self, a: usize) -> Option<u32> {
        // SAFETY: range checked.
        self.has(a, 4).then(|| unsafe { (a as *const u32).read_unaligned() })
    }
    fn i32(&self, a: usize) -> Option<i32> {
        self.d(a).map(|v| v as i32)
    }
    fn wq(&self, a: usize, v: usize) -> bool {
        if !self.has(a, 8) {
            return false;
        }
        // SAFETY: range checked; the image is still writable while it is registered.
        unsafe { (a as *mut u64).write_unaligned(v as u64) };
        true
    }
    fn wd(&self, a: usize, v: u32) -> bool {
        if !self.has(a, 4) {
            return false;
        }
        // SAFETY: as `wq`.
        unsafe { (a as *mut u32).write_unaligned(v) };
        true
    }
    fn cstr(&self, a: usize) -> Option<&[u8]> {
        if !self.has(a, 1) {
            return None;
        }
        let max = (self.end - a).min(4096);
        // SAFETY: at most `max` bytes inside the image are read.
        let s = unsafe { std::slice::from_raw_parts(a as *const u8, max) };
        let n = s.iter().position(|&b| b == 0)?;
        Some(&s[..n])
    }
}

/// Reads a selector name pointer that may already have been uniqued.
fn sel_at(img: &Img, p: usize) -> Option<Sel> {
    if is_interned(p) {
        return Some(p);
    }
    img.cstr(p).map(sel_intern)
}

/// Type strings of guest methods by their code address (categories are not in the class records).
static IMP_TYPES: Mutex<Option<HashMap<usize, usize>>> = Mutex::new(None);
pub fn types_of_imp(imp: usize) -> Option<String> {
    let p = IMP_TYPES.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(&imp).copied()?;
    // SAFETY: a type string inside a loaded image.
    Some(unsafe { shims::cstring_lossy(p as *const u8) })
}
fn read_methods(img: &Img, ml: usize, out: &mut HashMap<Sel, usize>, overwrite: bool) -> Option<()> {
    if ml == 0 {
        return Some(());
    }
    let flags = img.d(ml)?;
    let count = img.d(ml + 4)? as usize;
    let entsize = (flags & 0xFFFC) as usize;
    let relative = flags & 0x8000_0000 != 0;
    let direct = flags & 0x4000_0000 != 0;
    if count > 100_000 || entsize < if relative { 12 } else { 24 } {
        return None;
    }
    for i in 0..count {
        let e = ml + 8 + i * entsize;
        let (sel, imp) = if relative {
            let name_ref = (e as i64 + img.i32(e)? as i64) as usize;
            let imp = ((e + 8) as i64 + img.i32(e + 8)? as i64) as usize;
            let name_ptr = if direct { name_ref } else { img.q(name_ref)? };
            (sel_at(img, name_ptr)?, imp)
        } else {
            (sel_at(img, img.q(e)?)?, img.q(e + 16)?)
        };
        if !img.has(imp, 1) {
            continue;
        }
        let types = if relative { ((e + 4) as i64 + img.i32(e + 4).unwrap_or(0) as i64) as usize } else { img.q(e + 8).unwrap_or(0) };
        if types != 0 && img.has(types, 1) {
            IMP_TYPES.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(imp, types);
        }
        if overwrite {
            out.insert(sel, imp);
        } else {
            out.entry(sel).or_insert(imp);
        }
    }
    Some(())
}

fn read_protocol_names(img: &Img, list: usize, out: &mut Vec<String>, depth: u32) {
    if list == 0 || depth > 16 {
        return;
    }
    let Some(n) = img.q(list) else { return };
    for i in 0..n.min(1000) {
        let Some(p) = img.q(list + 8 + i * 8) else { return };
        let Some(name) = img.q(p + 8).and_then(|a| img.cstr(a)) else { continue };
        let name = String::from_utf8_lossy(name).into_owned();
        if !out.contains(&name) {
            out.push(name);
        }
        if let Some(sub) = img.q(p + 16) {
            read_protocol_names(img, sub, out, depth + 1);
        }
    }
}

/// macOS ships the Swift runtime since 10.14.4; only there is the new "is Swift" bit in use.
/// Swift code for Apple's chips knows nothing else.
fn swift_in_system() -> bool {
    if super::arm::mode() {
        return true;
    }
    let v = found2::os_version();
    (v.0, v.1, v.2) >= (10, 14, 4)
}

fn realize(r: &mut Rt, img: &Img, cls: usize, depth: u32) -> Result<(), String> {
    if r.classes.contains_key(&cls) {
        return Ok(());
    }
    if depth > 64 {
        return Err("Klassenhierarchie zu tief oder zyklisch".into());
    }
    let bad = || format!("ungültige Klassenbeschreibung bei 0x{cls:x}");
    let meta = img.q(cls).ok_or_else(bad)?;
    let sup = img.q(cls + 8).ok_or_else(bad)?;
    let ro = img.q(cls + 32).ok_or_else(bad)? & 0x0000_7FFF_FFFF_FFF8;
    let flags = img.d(ro).ok_or_else(bad)?;
    // Swift classes built for older systems carry the old "is Swift" bit (1); systems with the
    // Swift runtime turn it into the final one (2), which newer Swift libraries look for.
    let bits = img.q(cls + 32).ok_or_else(bad)?;
    if swift_in_system() && bits & 1 != 0 && img.d(cls + 40).is_some_and(|f| f & 1 == 0) {
        img.wq(cls + 32, bits & !1 | 2);
    }
    let istart = img.d(ro + 4).ok_or_else(bad)? as usize;
    let isize = img.d(ro + 8).ok_or_else(bad)? as usize;
    let name_ptr = img.q(ro + 24).ok_or_else(bad)?;
    // Prespecialised Swift generics carry no name.
    let name = if name_ptr == 0 { format!("SwiftGeneric_{cls:x}") } else { String::from_utf8_lossy(img.cstr(name_ptr).ok_or_else(bad)?).into_owned() };
    if sup != 0 && !r.classes.contains_key(&sup) {
        if img.has(sup, 40) {
            realize(r, img, sup, depth + 1)?;
        } else {
            return Err(format!("Oberklasse von {name} ist unbekannt"));
        }
    }
    let mro = img.q(meta + 32).ok_or_else(bad)? & 0x0000_7FFF_FFFF_FFF8;
    let msup = img.q(meta + 8).ok_or_else(bad)?;

    // Ivar sliding: the superclass may be larger than the compiler assumed.
    let super_size = if sup == 0 { 0 } else { r.classes.get(&sup).map(|c| c.instance_size).unwrap_or(8) };
    let mut instance_size = isize;
    if super_size > istart && sup != 0 {
        let diff = (super_size - istart).div_ceil(8) * 8;
        if let Some(il) = img.q(ro + 48).filter(|&a| a != 0) {
            let entsize = img.d(il).unwrap_or(32) as usize & 0xFFFC;
            let count = img.d(il + 4).unwrap_or(0) as usize;
            for i in 0..count.min(10_000) {
                let e = il + 8 + i * entsize.max(32);
                if let Some(op) = img.q(e).filter(|&a| a != 0)
                    && let Some(v) = img.d(op)
                {
                    img.wd(op, v + diff as u32);
                }
            }
        }
        instance_size = isize + diff;
    }
    let mut im = HashMap::new();
    read_methods(img, img.q(ro + 32).unwrap_or(0), &mut im, false).ok_or_else(bad)?;
    let mut cm = HashMap::new();
    read_methods(img, img.q(mro + 32).unwrap_or(0), &mut cm, false).ok_or_else(bad)?;
    let mut protos = Vec::new();
    read_protocol_names(img, img.q(ro + 40).unwrap_or(0), &mut protos, 0);
    let cxx = flags & RO_HAS_CXX_STRUCTORS != 0;
    r.classes.insert(
        cls,
        ClassInfo {
            name: name.clone(),
            name_ptr,
            meta: false,
            nonmeta: cls,
            sup,
            methods: im,
            instance_size,
            host: false,
            missing: false,
            cxx,
            initialized: false,
            protocols: protos,
        },
    );
    r.classes.insert(
        meta,
        ClassInfo {
            name: name.clone(),
            name_ptr,
            meta: true,
            nonmeta: cls,
            sup: msup,
            methods: cm,
            instance_size: 40,
            host: false,
            missing: false,
            cxx: false,
            initialized: false,
            protocols: Vec::new(),
        },
    );
    r.by_name.entry(name).or_insert(cls);
    r.guest_classes.push(cls);
    Ok(())
}

/// Register the Objective-C metadata of a freshly loaded image (host thread, image
/// still writable, fixups applied). `slide` = load address - unslid address.
pub fn register_image(m: &MachO, base: usize, size: usize, slide: u64) -> anyhow::Result<()> {
    let img = Img { base, end: base + size };
    let sections = |name: &str| -> Vec<(usize, usize)> {
        m.sections
            .iter()
            .filter(|s| s.sectname == name && (s.segname.starts_with("__DATA") || s.segname == "__OBJC2"))
            .map(|s| ((s.addr.wrapping_add(slide)) as usize, s.size as usize))
            .filter(|&(a, n)| img.has(a, n))
            .collect()
    };
    let words = |name: &str| -> Vec<(usize, usize)> {
        let mut v = Vec::new();
        for (a, n) in sections(name) {
            for i in 0..n / 8 {
                if let Some(p) = img.q(a + i * 8) {
                    v.push((a + i * 8, p));
                }
            }
        }
        v
    };
    // 1. selector uniquing
    for (slot, p) in words("__objc_selrefs") {
        if let Some(s) = sel_at(&img, p) {
            img.wq(slot, s);
        }
    }
    let protocol_cls = host_class("Protocol");
    rt(|r| -> anyhow::Result<()> {
        r.images.push((base, size));
        // constants written as literals: @{…}, @[…], @1
        for (a, n) in sections("__objc_intobj") {
            for o in (a..a + n).step_by(24) {
                if let Some(v) = img.q(o + 16) {
                    r.payload.insert(o, Payload::Num(foundation::Num::I(v as i64)));
                }
            }
        }
        for (a, n) in sections("__objc_doubleobj") {
            for o in (a..a + n).step_by(16) {
                if let Some(v) = img.q(o + 8) {
                    r.payload.insert(o, Payload::Num(foundation::Num::D(f64::from_bits(v as u64))));
                }
            }
        }
        for (a, n) in sections("__objc_arrayobj") {
            for o in (a..a + n).step_by(24) {
                if let (Some(k), Some(p)) = (img.q(o + 8), img.q(o + 16)) {
                    r.payload.insert(o, Payload::Array((0..k).filter_map(|i| img.q(p + 8 * i)).collect()));
                }
            }
        }
        for (a, n) in sections("__objc_dictobj") {
            for o in (a..a + n).step_by(40) {
                if let (Some(k), Some(p), Some(q)) = (img.q(o + 16), img.q(o + 24), img.q(o + 32)) {
                    r.payload.insert(o, Payload::Dict((0..k).filter_map(|i| Some((img.q(p + 8 * i)?, img.q(q + 8 * i)?))).collect()));
                }
            }
        }
        // 2. protocols: give them an isa and unique references by name
        let mut canon: HashMap<Vec<u8>, usize> = HashMap::new();
        for (_, p) in words("__objc_protolist") {
            if let Some(n) = img.q(p + 8).and_then(|a| img.cstr(a)) {
                img.wq(p, protocol_cls);
                canon.entry(n.to_vec()).or_insert(p);
                r.protocols.entry(String::from_utf8_lossy(n).into_owned()).or_insert(p);
            }
        }
        for (slot, p) in words("__objc_protorefs") {
            if let Some(n) = img.q(p + 8).and_then(|a| img.cstr(a))
                && let Some(&c) = canon.get(n)
            {
                img.wq(slot, c);
            }
        }
        // 3. classes
        let mut list = words("__objc_classlist");
        list.extend(words("__objc_nlclslist"));
        for &(_, c) in &list {
            if let Err(e) = realize(r, &img, c, 0) {
                anyhow::bail!("Objective-C-Klassen des Programms konnten nicht geladen werden: {e}");
            }
        }
        // 4. categories
        let mut cat_loads = Vec::new();
        let mut cats = words("__objc_catlist");
        cats.extend(words("__objc_catlist2"));
        let mut seen = HashSet::new();
        for (_, cat) in cats {
            if !seen.insert(cat) {
                continue;
            }
            let Some(cls) = img.q(cat + 8) else { continue };
            if !r.classes.contains_key(&cls) {
                if img.has(cls, 40) {
                    let _ = realize(r, &img, cls, 0);
                }
                if !r.classes.contains_key(&cls) {
                    continue;
                }
            }
            let meta = r.isa_of_class(cls);
            let mut im = HashMap::new();
            read_methods(&img, img.q(cat + 16).unwrap_or(0), &mut im, true);
            let mut cm = HashMap::new();
            read_methods(&img, img.q(cat + 24).unwrap_or(0), &mut cm, true);
            if let Some(&l) = cm.get(&sel!("load")) {
                cat_loads.push((cls, l));
            }
            let mut protos = Vec::new();
            read_protocol_names(&img, img.q(cat + 32).unwrap_or(0), &mut protos, 0);
            if let Some(ci) = r.classes.get_mut(&cls) {
                ci.methods.extend(im);
                for p in protos {
                    if !ci.protocols.contains(&p) {
                        ci.protocols.push(p);
                    }
                }
            }
            if let Some(ci) = r.classes.get_mut(&meta) {
                ci.methods.extend(cm);
            }
        }
        r.flush_cache();
        // 5. +load queue: superclasses first, then categories
        let mut done = HashSet::new();
        let mut loads = Vec::new();
        fn schedule(r: &Rt, c: usize, done: &mut HashSet<usize>, out: &mut Vec<(usize, usize)>, depth: u32) {
            if c == 0 || depth > 64 || !done.insert(c) {
                return;
            }
            let Some(ci) = r.classes.get(&c) else { return };
            if ci.host {
                return;
            }
            schedule(r, ci.sup, done, out, depth + 1);
            let meta = r.isa_of_class(c);
            if let Some(&l) = r.classes.get(&meta).and_then(|m| m.methods.get(&sel!("load"))) {
                out.push((c, l));
            }
        }
        for &(_, c) in &list {
            schedule(r, c, &mut done, &mut loads, 0);
        }
        loads.extend(cat_loads);
        r.loads.extend(loads);
        Ok(())
    })
}

/// Run +load methods (guest thread, before C/C++ initializers).
pub fn run_load_methods() {
    let loads = rt(|r| std::mem::take(&mut r.loads));
    for (cls, imp) in loads {
        // SAFETY: imp is a method implementation inside the guest image.
        let f: extern "sysv64" fn(usize, Sel) = unsafe { std::mem::transmute(imp) };
        f(cls, sel!("load"));
    }
}

// ---------------------------------------------------------------- dispatch

#[repr(C)]
pub struct ImpRecv {
    pub imp: usize,
    pub recv: usize,
}

/// Fatal runtime error: report (dialog in GUI mode) and end the program.
pub fn fatal(msg: &str) -> ! {
    shims::misc::report_fatal(&format!("Machdock-Runtime: {msg}"));
    shims::stdio::try_flush_all();
    shims::misc::guest_exit(134)
}

/// Send +initialize to the class of `recv` (and its superclasses) if needed.
fn ensure_initialized(cls: usize) {
    let todo: Vec<usize> = rt(|r| {
        let Some(ci) = r.classes.get(&cls) else { return Vec::new() };
        let mut c = if ci.meta { ci.nonmeta } else { cls };
        let mut v = Vec::new();
        let mut guard = 0;
        while c != 0 && guard < 256 {
            match r.classes.get_mut(&c) {
                Some(ci) if !ci.initialized => {
                    ci.initialized = true;
                    v.push(c);
                    c = ci.sup;
                }
                _ => break,
            }
            guard += 1;
        }
        v.reverse();
        v
    });
    for c in todo {
        complete_swift_class(c);
        send0(c, sel!("initialize"));
    }
}
/// Swift classes whose layout depends on other libraries bring a function that works it out.
fn complete_swift_class(c: usize) {
    const HAS_SWIFT_INITIALIZER: u32 = 1 << 6;
    if rt(|r| r.classes.get(&c).is_none_or(|i| i.host)) {
        return;
    }
    // SAFETY: registered class record of the guest; its class_ro_t ends with the function when the flag is set.
    unsafe {
        let data = *((c + 32) as *const usize);
        let ro = data & !7;
        if ro == 0 || data & 2 == 0 || *(ro as *const u32) & HAS_SWIFT_INITIALIZER == 0 {
            return;
        }
        let f = *((ro + 72) as *const usize);
        if f != 0 {
            let f: extern "sysv64" fn(usize, usize) -> usize = std::mem::transmute(f);
            f(c, 0);
        }
    }
}

/// Method lookup used by `objc_msgSend`; never returns a null imp.
pub fn resolve_send(recv: Id, sel: Sel, start: usize) -> ImpRecv {
    static TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *TRACE.get_or_init(|| std::env::var_os("MACHDOCK_MACRT_TRACE").is_some_and(|v| v == "2")) {
        eprintln!("[msg] {} {}", class_name(start), sel_name(sel));
    }
    if let Some(imp) = near_get(start, sel) {
        return ImpRecv { imp, recv };
    }
    let epoch = EPOCH.load(Ordering::Acquire);
    if !rt(|r| r.classes.contains_key(&start)) && start == rt(|r| r.isa_of_class(recv)) {
        cf::realize_static(recv, 0);
    }
    if rt(|r| !r.classes.get(&start).is_some_and(|c| c.initialized || c.meta && r.classes.get(&c.nonmeta).is_some_and(|n| n.initialized))) {
        ensure_initialized(start);
    }
    if let Some(imp) = rt(|r| if r.classes.contains_key(&start) { r.lookup(start, sel) } else { None }) {
        near_put(epoch, start, sel, imp);
        return ImpRecv { imp, recv };
    }
    if !rt(|r| r.classes.contains_key(&start)) {
        fatal(&format!(
            "Nachricht „{}“ an ein ungültiges Objekt (0x{recv:x}) – das Programm verwendet einen ungültigen Zeiger.",
            sel_name(sel)
        ));
    }
    // Dynamic method resolution (+resolveInstanceMethod: / +resolveClassMethod:).
    let (is_meta, nonmeta) = rt(|r| r.classes.get(&start).map(|c| (c.meta, c.nonmeta)).unwrap_or((false, 0)));
    let resolver = if is_meta { sel!("resolveClassMethod:") } else { sel!("resolveInstanceMethod:") };
    let guest_resolver = rt(|r| {
        let meta = r.isa_of_class(nonmeta);
        r.find_method(meta, resolver).filter(|imp| !r.is_host_imp(*imp))
    });
    if guest_resolver.is_some() && send_bool1(nonmeta, resolver, sel)
        && let Some(imp) = rt(|r| r.lookup(start, sel))
    {
        return ImpRecv { imp, recv };
    }
    // Fast forwarding (-forwardingTargetForSelector:).
    let fwd = sel!("forwardingTargetForSelector:");
    let has_fwd = rt(|r| r.find_method(start, fwd).filter(|imp| !r.is_host_imp(*imp)).is_some());
    if has_fwd {
        let t = send1(recv, fwd, sel);
        if t != 0 && t != recv {
            let c = class_of(t);
            return resolve_send(t, sel, c);
        }
    }
    // Settings of system classes that Machdock does not know (mostly looks) are skipped.
    let name = sel_name(sel);
    let setter = name.starts_with("set") && name.ends_with(':') && name[3..].starts_with(|c: char| c.is_ascii_uppercase());
    let of_system = rt(|r| {
        let mut c = start;
        while let Some(ci) = r.classes.get(&c) {
            if ci.host {
                return !ci.missing && ci.name != "NSObject";
            }
            c = ci.sup;
        }
        false
    });
    // Windowed programs go on without the missing part: a menu item that does nothing is better
    // than no program. `MACHDOCK_MACRT_STRICT=1` stops instead (to find the gaps).
    let strict = is_strict();
    let placeholder = rt(|r| {
        let mut c = start;
        while let Some(ci) = r.classes.get(&c) {
            if ci.missing {
                return true;
            }
            c = ci.sup;
        }
        false
    });
    if of_system && setter || !strict {
        static SEEN: Mutex<Vec<(usize, Sel)>> = Mutex::new(Vec::new());
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        if !seen.contains(&(start, sel)) {
            seen.push((start, sel));
            skip_note(format!("{} {name}", class_name(start)));
        }
        drop(seen);
        let imp = match &name {
            n if placeholder && is_meta => sysfw::factory(n),
            n if placeholder && n.starts_with("init") => Some(crate::macrt::arm::sig::note(file!(), stringify!(ignored_init), ignored_init as *const () as usize)),
            _ => None,
        };
        return ImpRecv { imp: imp.unwrap_or(crate::macrt::arm::sig::note(file!(), stringify!(ignored), ignored as *const () as usize)), recv };
    }
    unrecognized(start, sel)
}
/// What was left out so far (for the message when the program ends badly).
static SKIPPED: Mutex<Vec<String>> = Mutex::new(Vec::new());
fn skip_note(what: String) {
    eprintln!("[macrt] übergangen: {what}");
    SKIPPED.lock().unwrap_or_else(|e| e.into_inner()).push(what);
}
/// Set before the start when the program links AppKit.
pub static WINDOWED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn is_strict() -> bool {
    static STRICT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *STRICT.get_or_init(|| std::env::var_os("MACHDOCK_MACRT_STRICT").is_some()) || appkit::NSAPP.get() == 0 && !WINDOWED.load(std::sync::atomic::Ordering::Relaxed)
}
/// True if the missing C function may be skipped. Swift and C++ code relies on its results.
pub fn skip_function(name: &str) -> bool {
    if is_strict() || ["$s", "_$s", "_Z", "__Z", "swift_", "objc_"].iter().any(|p| name.starts_with(p)) {
        return false;
    }
    let note = format!("{name}()");
    if !skipped().contains(&note) {
        skip_note(note);
    }
    true
}
pub fn skipped() -> Vec<String> {
    SKIPPED.lock().unwrap_or_else(|e| e.into_inner()).clone()
}
extern "sysv64" fn ignored_init(o: Id, _s: Sel) -> Id {
    o
}
extern "sysv64" fn ignored(_o: Id, _s: Sel) -> usize {
    0
}

fn unrecognized(cls: usize, sel: Sel) -> ! {
    let (name, meta, missing, host_anc) = rt(|r| {
        let ci = r.classes.get(&cls);
        let name = ci.map(|c| c.name.clone()).unwrap_or_default();
        let meta = ci.is_some_and(|c| c.meta);
        let mut c = ci.map(|c| c.nonmeta).unwrap_or(0);
        let mut missing = None;
        let mut host = None;
        let mut guard = 0;
        while c != 0 && guard < 256 {
            let Some(ci) = r.classes.get(&c) else { break };
            if ci.missing && missing.is_none() {
                missing = Some(ci.name.clone());
            }
            if ci.host && !ci.missing && host.is_none() {
                host = Some(ci.name.clone());
            }
            c = ci.sup;
            guard += 1;
        }
        (name, meta, missing, host)
    });
    let sign = if meta { '+' } else { '-' };
    let call = format!("{sign}[{name} {}]", sel_name(sel));
    let msg = if let Some(m) = missing {
        format!("{call}: Die Klasse {m} ist in Machdock noch nicht nachgebaut.")
    } else {
        match host_anc {
            Some(h) if h == name => format!("{call}: von Machdock noch nicht nachgebaut"),
            Some(h) if h != "NSObject" => format!("{call}: von Machdock noch nicht nachgebaut (geerbt von {h})"),
            _ => format!(
                "{call}: unbekannte Methode (unrecognized selector) – von Machdock noch nicht nachgebaut oder ein Fehler im Programm"
            ),
        }
    };
    fatal(&msg)
}

extern "sysv64" fn lookup_normal(recv: Id, sel: Sel) -> ImpRecv {
    resolve_send(recv, sel, class_of(recv))
}

/// arm64: which kind of message send the function at `addr` is.
pub fn arm_send_kind(addr: usize) -> Option<u8> {
    use asm::{objc_msgSend, objc_msgSendSuper, objc_msgSendSuper2};
    if addr == objc_msgSend as *const () as usize {
        Some(0)
    } else if addr == objc_msgSendSuper as *const () as usize {
        Some(1)
    } else if addr == objc_msgSendSuper2 as *const () as usize {
        Some(2)
    } else {
        None
    }
}

/// arm64: the method for a message and the object it goes to.
pub fn arm_lookup(kind: u8, a: usize, sel: usize) -> (usize, usize) {
    let r = match kind {
        0 => lookup_normal(a, sel),
        1 => lookup_super(a as *const usize, sel),
        _ => lookup_super2(a as *const usize, sel),
    };
    (r.imp, r.recv)
}

pub use asm::arm_variadic;

/// arm64: the entry point that makes the exception for `+raise:format:`.
pub fn asm_exc_make() -> usize {
    asm::t_exc_make as *const () as usize
}

/// arm64: `+[NSException raise:format:]` (1) and `-[NSException raise]` (2) throw in place of their
/// call; returns which one `addr` is and the program's function that throws.
pub fn arm_raise(addr: usize) -> Option<(u8, usize)> {
    let kind = if addr == asm::t_exc_raise as *const () as usize {
        1
    } else if addr == asm::t_ex_raise as *const () as usize {
        2
    } else {
        return None;
    };
    let thrower = THROWER.load(Ordering::Relaxed);
    (thrower != 0).then_some((kind, thrower))
}

/// arm64: a method with variable arguments, which are all on the stack there.
///
/// # Safety
/// `fixed` and `va` must be the arguments of a call of that method.
pub unsafe fn arm_va_call(kind: u32, fixed: &[u64], va: &mut shims::fmt::VaList) -> u64 {
    foundation::va_call(kind, fixed, va)
}

/// `struct objc_super { id receiver; Class cls; }`
extern "sysv64" fn lookup_super(sup: *const usize, sel: Sel) -> ImpRecv {
    // SAFETY: compiler-generated objc_super on the caller's stack.
    let (recv, cls) = unsafe { (*sup, *sup.add(1)) };
    resolve_send(recv, sel, cls)
}

extern "sysv64" fn lookup_super2(sup: *const usize, sel: Sel) -> ImpRecv {
    // SAFETY: as above; `cls` is the class whose method is running.
    let (recv, cls) = unsafe { (*sup, *sup.add(1)) };
    let start = rt(|r| r.classes.get(&cls).map(|c| c.sup).unwrap_or(0));
    if start == 0 {
        fatal(&format!("[super {}] ohne Oberklasse ({})", sel_name(sel), class_name(cls)));
    }
    resolve_send(recv, sel, start)
}

/// Does the object respond to `sel` (no forwarding)?
pub fn responds(o: Id, sel: Sel) -> bool {
    if o == 0 {
        return false;
    }
    let c = class_of(o);
    rt(|r| r.lookup(c, sel).is_some())
}

/// Does the class of `o` (or a superclass below NSObject & co.) implement `sel` in guest code?
pub fn guest_implements(o: Id, sel: Sel) -> bool {
    if o == 0 {
        return false;
    }
    let c = class_of(o);
    rt(|r| r.lookup(c, sel).is_some_and(|imp| !r.is_host_imp(imp)))
}

fn imp_for(o: Id, sel: Sel) -> ImpRecv {
    resolve_send(o, sel, class_of(o))
}

macro_rules! sender {
    ($name:ident, ($($a:ident: $t:ty),*), $ret:ty) => {
        /// Send a message from Rust (nil receiver returns zero).
        pub fn $name(o: Id, sel: Sel $(, $a: $t)*) -> $ret {
            if o == 0 {
                return Default::default();
            }
            let ir = imp_for(o, sel);
            // SAFETY: the imp implements `sel`; the signature follows the selector's convention.
            let f: extern "sysv64" fn(Id, Sel $(, $t)*) -> $ret = unsafe { std::mem::transmute(ir.imp) };
            f(ir.recv, sel $(, $a)*)
        }
    };
}
sender!(send0, (), usize);
sender!(send1, (a: usize), usize);
sender!(send2, (a: usize, b: usize), usize);
sender!(send3, (a: usize, b: usize, c: usize), usize);
sender!(send_f64_0, (), f64);
sender!(send_i64_0, (), i64);
sender!(send_bool0_raw, (), i8);
sender!(send_bool1_raw, (a: usize), i8);
sender!(send_bool2_raw, (a: usize, b: usize), i8);
sender!(send_rect0, (), Rect);
sender!(send_size0, (), Size);
sender!(send_rect1, (r: Rect), ());
sender!(send_v0, (), ());
sender!(send_v1, (a: usize), ());
sender!(send_id_rect, (r: Rect), usize);
sender!(send_v_rect, (r: Rect), ());

pub fn send_bool0(o: Id, sel: Sel) -> bool {
    send_bool0_raw(o, sel) != 0
}
pub fn send_bool1(o: Id, sel: Sel, a: usize) -> bool {
    send_bool1_raw(o, sel, a) != 0
}

// ---------------------------------------------------------------- memory management

/// Allocate an instance of `cls` (+1).
pub fn create_instance(cls: usize, extra: usize) -> Id {
    // the size of a Swift class may only be known once its libraries were asked
    if rt(|r| r.classes.get(&cls).is_some_and(|c| !c.host && !c.initialized)) {
        complete_swift_class(cls);
    }
    let Some((size, cxx)) = rt(|r| r.classes.get(&cls).filter(|c| !c.meta).map(|c| (c.instance_size, c.cxx))) else {
        fatal(&format!("alloc: 0x{cls:x} ist keine Klasse"));
    };
    let p = shims::misc::s_calloc(1, size.max(8) + extra) as usize;
    if p == 0 {
        fatal("Nicht genug Speicher für ein neues Objekt");
    }
    // SAFETY: fresh allocation of at least 8 bytes.
    unsafe { *(p as *mut usize) = cls };
    rt(|r| r.rc.insert(p, 1));
    if cxx && responds(p, sel!(".cxx_construct")) {
        send0(p, sel!(".cxx_construct"));
    }
    p
}

/// Objects of our own classes made together: one lock for all of them.
pub struct Batch(Vec<(Id, Payload)>);
impl Batch {
    pub fn new() -> Self {
        Batch(Vec::new())
    }
    /// A new object (+1) of a host class without C++ parts. It is complete after `finish`.
    pub fn add(&mut self, cls: usize, p: Payload) -> Id {
        let o = shims::misc::s_calloc(1, 64) as usize;
        if o == 0 {
            fatal("Nicht genug Speicher für ein neues Objekt");
        }
        // SAFETY: fresh allocation.
        unsafe { *(o as *mut usize) = cls };
        self.0.push((o, p));
        if self.0.len() >= 1024 {
            self.finish();
        }
        o
    }
    pub fn finish(&mut self) {
        rt(|r| {
            for (o, p) in self.0.drain(..) {
                r.rc.insert(o, 1);
                r.payload.insert(o, p);
            }
        });
    }
}

/// Own retain/release of the class of `o`, if it is implemented in guest code (Swift
/// objects count in their own header) or the object is a block.
enum Rr {
    Counted,
    Guest(usize),
    Block,
}
fn rr_kind(o: Id, sel: Sel) -> Rr {
    rt(|r| {
        if r.rc.contains_key(&o) || !o.is_multiple_of(8) || o < 0x1_0000 {
            return Rr::Counted;
        }
        let c = class_of(o);
        match r.classes.get(&c) {
            None => Rr::Counted,
            Some(ci) if ci.host && ci.name.ends_with("Block__") => Rr::Block,
            Some(ci) if ci.meta => Rr::Counted,
            Some(_) => match r.lookup(c, sel) {
                Some(i) if !r.is_host_imp(i) => Rr::Guest(i),
                _ => Rr::Counted,
            },
        }
    })
}

pub fn retain(o: Id) -> Id {
    if o == 0 {
        return 0;
    }
    if rt(|r| r.rc.get_mut(&o).map(|c| *c += 1)).is_some() {
        return o;
    }
    match rr_kind(o, sel!("retain")) {
        Rr::Counted => root_retain(o),
        Rr::Block => return shims::darwin::s_block_copy(o),
        Rr::Guest(imp) => {
            // SAFETY: -retain implementation of the object's class.
            let f: extern "sysv64" fn(Id, Sel) -> Id = unsafe { std::mem::transmute(imp) };
            return f(o, sel!("retain"));
        }
    }
    o
}

pub fn release(o: Id) {
    if o == 0 {
        return;
    }
    if rt(|r| r.rc.get_mut(&o).filter(|c| **c > 1).map(|c| *c -= 1)).is_some() {
        return;
    }
    match rr_kind(o, sel!("release")) {
        Rr::Counted => root_release(o),
        Rr::Block => shims::darwin::s_block_release(o),
        Rr::Guest(imp) => {
            // SAFETY: -release implementation of the object's class.
            let f: extern "sysv64" fn(Id, Sel) = unsafe { std::mem::transmute(imp) };
            f(o, sel!("release"));
        }
    }
}

pub fn root_retain(o: Id) {
    rt(|r| {
        if let Some(c) = r.rc.get_mut(&o) {
            *c += 1;
        }
    });
}

pub fn root_release(o: Id) {
    let dealloc = rt(|r| match r.rc.get_mut(&o) {
        Some(c) if *c > 1 => {
            *c -= 1;
            false
        }
        Some(_) => {
            r.rc.remove(&o);
            true
        }
        None => false,
    });
    if dealloc {
        send0(o, sel!("dealloc"));
    }
}

pub fn retain_count(o: Id) -> usize {
    rt(|r| r.rc.get(&o).copied()).unwrap_or(usize::MAX)
}

thread_local! {
    /// Autorelease pool of this thread: objects, pool marks.
    static POOL: std::cell::RefCell<(Vec<Id>, Vec<usize>)> = const { std::cell::RefCell::new((Vec::new(), Vec::new())) };
}

pub fn autorelease(o: Id) -> Id {
    if o != 0 {
        POOL.with(|p| p.borrow_mut().0.push(o));
    }
    o
}

/// +1 → +0 (autoreleased) convenience for host methods returning new objects.
pub fn ar(o: Id) -> Id {
    autorelease(o)
}

pub fn pool_push() -> usize {
    POOL.with(|p| {
        let mut p = p.borrow_mut();
        let m = p.0.len();
        p.1.push(m);
        p.1.len()
    })
}

pub fn pool_pop(token: usize) {
    enum Step {
        Release(Id),
        Again,
        Done,
    }
    let token = token.max(1);
    loop {
        let step = POOL.with(|p| {
            let mut p = p.borrow_mut();
            if p.1.len() < token {
                return Step::Done;
            }
            let m = *p.1.last().unwrap_or(&0);
            if p.0.len() > m {
                Step::Release(p.0.pop().unwrap_or(0))
            } else {
                p.1.pop();
                if p.1.len() < token { Step::Done } else { Step::Again }
            }
        });
        match step {
            Step::Release(o) => release(o),
            Step::Again => {}
            Step::Done => break,
        }
    }
}

/// Final teardown of an object (NSObject -dealloc).
pub fn object_dispose(o: Id) {
    if o == 0 {
        return;
    }
    destruct_instance(o);
    shims::misc::s_free(o as *mut u8);
}

/// Everything `object_dispose` does except freeing the memory.
pub fn destruct_instance(o: Id) {
    let destructors: Vec<usize> = rt(|r| {
        let mut v = Vec::new();
        let mut c = class_of(o);
        let mut guard = 0;
        while c != 0 && guard < 256 {
            let Some(ci) = r.classes.get(&c) else { break };
            if ci.cxx
                && let Some(&imp) = ci.methods.get(&sel!(".cxx_destruct"))
            {
                v.push(imp);
            }
            c = ci.sup;
            guard += 1;
        }
        v
    });
    for imp in destructors {
        // SAFETY: compiler-generated .cxx_destruct of a guest class.
        let f: extern "sysv64" fn(Id, Sel) = unsafe { std::mem::transmute(imp) };
        f(o, sel!(".cxx_destruct"));
    }
    let (locs, payload, assoc) = rt(|r| {
        r.rc.remove(&o);
        let assoc: Vec<Id> = {
            let keys: Vec<(Id, usize)> = r.assoc.keys().filter(|k| k.0 == o).copied().collect();
            keys.iter().filter_map(|k| r.assoc.remove(k)).collect()
        };
        (r.weak.remove(&o).unwrap_or_default(), r.payload.remove(&o), assoc)
    });
    for l in locs {
        // SAFETY: registered __weak variable locations.
        unsafe {
            if *(l as *const usize) == o {
                *(l as *mut usize) = 0;
            }
        }
    }
    if let Some(p) = payload {
        for c in p.owned() {
            release(c);
        }
        appkit::dispose_payload(o, p);
        appkit::autolayout::forget(o);
        chain::forget(o);
        appkit::extra::textkit::forget(o);
        appkit::more::forget_preferred(o);
        docs::forget(o);
    }
    for a in assoc {
        release(a);
    }
}

fn weak_assign(loc: *mut usize, new: Id) -> Id {
    if loc.is_null() {
        return new;
    }
    // SAFETY: `loc` is a __weak variable (guest contract).
    let old = unsafe { *loc };
    let live = rt(|r| {
        if old != 0
            && let Some(v) = r.weak.get_mut(&old)
        {
            v.retain(|&l| l != loc as usize);
        }
        if new == 0 {
            return true;
        }
        // Immortal objects (not reference counted) are stored but never cleared.
        if r.rc.contains_key(&new) {
            r.weak.entry(new).or_default().push(loc as usize);
        }
        true
    });
    let v = if live { new } else { 0 };
    // SAFETY: as above.
    unsafe { *loc = v };
    v
}

// ---------------------------------------------------------------- exported C functions

extern "sysv64" fn o_alloc(cls: usize) -> Id {
    send0(cls, sel!("alloc"))
}
extern "sysv64" fn o_alloc_init(cls: usize) -> Id {
    let o = send0(cls, sel!("alloc"));
    send0(o, sel!("init"))
}
extern "sysv64" fn o_opt_new(cls: usize) -> Id {
    send0(cls, sel!("new"))
}
extern "sysv64" fn o_opt_class(o: Id) -> usize {
    send0(o, sel!("class"))
}
extern "sysv64" fn o_opt_self(o: Id) -> Id {
    o
}
extern "sysv64" fn o_opt_is_kind(o: Id, cls: usize) -> i8 {
    if o == 0 {
        return 0;
    }
    send_bool1_raw(o, sel!("isKindOfClass:"), cls)
}
extern "sysv64" fn o_opt_responds(o: Id, s: Sel) -> i8 {
    if o == 0 {
        return 0;
    }
    send_bool1_raw(o, sel!("respondsToSelector:"), s)
}
extern "sysv64" fn o_retain(o: Id) -> Id {
    retain(o)
}
extern "sysv64" fn o_release(o: Id) {
    release(o)
}
extern "sysv64" fn o_autorelease(o: Id) -> Id {
    autorelease(o)
}
extern "sysv64" fn o_retain_autorelease(o: Id) -> Id {
    autorelease(retain(o))
}
extern "sysv64" fn o_store_strong(loc: *mut Id, v: Id) {
    if loc.is_null() {
        return;
    }
    // SAFETY: `loc` is a strong variable slot (ARC contract).
    let old = unsafe { *loc };
    if old == v {
        return;
    }
    retain(v);
    // SAFETY: as above.
    unsafe { *loc = v };
    release(old);
}
extern "sysv64" fn o_load_weak_retained(loc: *const Id) -> Id {
    if loc.is_null() {
        return 0;
    }
    // SAFETY: __weak slot.
    retain(unsafe { *loc })
}
extern "sysv64" fn o_load_weak(loc: *const Id) -> Id {
    autorelease(o_load_weak_retained(loc))
}
extern "sysv64" fn o_store_weak(loc: *mut Id, v: Id) -> Id {
    weak_assign(loc, v)
}
extern "sysv64" fn o_destroy_weak(loc: *mut Id) {
    weak_assign(loc, 0);
}
extern "sysv64" fn o_copy_weak(dst: *mut Id, src: *const Id) {
    if dst.is_null() || src.is_null() {
        return;
    }
    // SAFETY: __weak slots; dst is uninitialised storage per the ARC contract.
    unsafe { *dst = 0 };
    weak_assign(dst, unsafe { *src });
}
extern "sysv64" fn o_move_weak(dst: *mut Id, src: *mut Id) {
    o_copy_weak(dst, src);
    weak_assign(src, 0);
}
extern "sysv64" fn o_pool_push() -> usize {
    pool_push()
}
extern "sysv64" fn o_pool_pop(t: usize) {
    pool_pop(t)
}
extern "sysv64" fn o_get_class(name: *const u8) -> usize {
    // SAFETY: C string from the guest.
    let n = unsafe { shims::cstring_lossy(name) };
    match host_class(&n) {
        0 => cf::class_from_hook(name),
        c => c,
    }
}
extern "sysv64" fn o_get_meta_class(name: *const u8) -> usize {
    let c = o_get_class(name);
    rt(|r| r.isa_of_class(c))
}
extern "sysv64" fn o_sel_register(name: *const u8) -> Sel {
    if name.is_null() {
        return 0;
    }
    // SAFETY: C string from the guest.
    sel_intern(unsafe { shims::cstr(name) })
}
extern "sysv64" fn o_sel_is_equal(a: Sel, b: Sel) -> i8 {
    (a == b) as i8
}
extern "sysv64" fn o_class_get_name(cls: usize) -> usize {
    rt(|r| r.classes.get(&cls).map(|c| c.name_ptr)).unwrap_or(0)
}
extern "sysv64" fn o_class_get_super(cls: usize) -> usize {
    rt(|r| r.classes.get(&cls).map(|c| c.sup)).unwrap_or(0)
}
extern "sysv64" fn o_class_instance_size(cls: usize) -> usize {
    rt(|r| r.classes.get(&cls).map(|c| c.instance_size)).unwrap_or(0)
}
extern "sysv64" fn o_class_is_meta(cls: usize) -> i8 {
    rt(|r| r.classes.get(&cls).is_some_and(|c| c.meta)) as i8
}
extern "sysv64" fn o_class_responds(cls: usize, s: Sel) -> i8 {
    rt(|r| r.classes.contains_key(&cls) && r.lookup(cls, s).is_some()) as i8
}
extern "sysv64" fn o_class_add_method(cls: usize, s: Sel, imp: usize, _types: usize) -> i8 {
    rt(|r| {
        let Some(ci) = r.classes.get_mut(&cls) else { return 0 };
        if ci.methods.contains_key(&s) {
            return 0;
        }
        ci.methods.insert(s, imp);
        r.flush_cache();
        1
    })
}
extern "sysv64" fn o_class_replace_method(cls: usize, s: Sel, imp: usize, _types: usize) -> usize {
    rt(|r| {
        let Some(ci) = r.classes.get_mut(&cls) else { return 0 };
        let old = ci.methods.insert(s, imp).unwrap_or(0);
        r.flush_cache();
        old
    })
}
extern "sysv64" fn o_class_get_imp(cls: usize, s: Sel) -> usize {
    rt(|r| r.lookup(cls, s)).unwrap_or(asm::objc_msgSend as *const () as usize)
}
extern "sysv64" fn o_class_create_instance(cls: usize, extra: usize) -> Id {
    if cls == 0 {
        return 0;
    }
    create_instance(cls, extra)
}
extern "sysv64" fn o_class_conforms(cls: usize, proto: usize) -> i8 {
    conforms(cls, proto) as i8
}
pub fn protocol_name(p: usize) -> String {
    if p == 0 {
        return String::new();
    }
    // SAFETY: protocol_t pointer; name at offset 8.
    unsafe { shims::cstring_lossy(*((p + 8) as *const usize) as *const u8) }
}
pub fn conforms(cls: usize, proto: usize) -> bool {
    let name = protocol_name(proto);
    class_conforms_name(cls, &name)
}
/// Protocols adopted by the classes Machdock provides.
fn host_conforms(cls: &str, proto: &str) -> bool {
    const VALUES: &[&str] = &[
        "NSString", "NSNumber", "NSValue", "NSData", "NSDate", "NSURL", "NSArray", "NSDictionary", "NSSet", "NSError", "NSNull", "NSUUID",
        "NSLocale", "NSTimeZone", "NSCharacterSet", "NSIndexSet", "NSAttributedString", "NSRegularExpression", "NSCalendar", "NSDateComponents",
        "NSURLRequest", "NSURLComponents", "NSURLQueryItem", "NSIndexPath", "NSOrderedSet", "NSPredicate", "NSSortDescriptor", "NSColor", "NSFont", "NSImage",
        "NSParagraphStyle", "NSFormatter", "NSException", "NSUnit", "NSMeasurement", "NSDateInterval", "NSPersonNameComponents", "NSBezierPath",
        "NSURLSessionConfiguration", "NSGradient", "NSFontDescriptor", "NSColorSpace", "NSURLResponse", "NSHTTPURLResponse", "NSUserActivity", "NSShadow", "NSTextTab", "NSHTTPCookie", "NSUserNotification", "NSToolbarItem", "NSLayoutAnchor", "NSDecimalNumber", "NSOperationQueue",
    ];
    match proto {
        "NSObject" => cls == "NSObject",
        "NSCopying" | "NSCoding" | "NSSecureCoding" => VALUES.contains(&cls),
        "NSMutableCopying" => ["NSString", "NSData", "NSArray", "NSDictionary", "NSSet", "NSCharacterSet", "NSIndexSet", "NSAttributedString"].contains(&cls),
        "NSFastEnumeration" => ["NSArray", "NSDictionary", "NSSet", "NSEnumerator"].contains(&cls),
        "NSUserInterfaceItemIdentification" | "NSAppearanceCustomization" | "NSAnimatablePropertyContainer" => ["NSView", "NSWindow", "NSMenuItem"].contains(&cls),
        "NSValidatedUserInterfaceItem" => ["NSMenuItem", "NSToolbarItem", "NSControl"].contains(&cls),
        "NSPasteboardWriting" | "NSPasteboardReading" => ["NSString", "NSURL", "NSImage", "NSColor", "NSAttributedString", "NSPasteboardItem"].contains(&cls),
        _ => false,
    }
}
pub fn class_conforms_name(cls: usize, name: &str) -> bool {
    rt(|r| {
        let mut c = cls;
        let mut guard = 0;
        while c != 0 && guard < 256 {
            let Some(ci) = r.classes.get(&c) else { return false };
            if ci.protocols.iter().any(|p| p == name) || ci.host && host_conforms(&ci.name, name) {
                return true;
            }
            c = ci.sup;
            guard += 1;
        }
        false
    })
}
extern "sysv64" fn o_object_get_class(o: Id) -> usize {
    if o != 0 && o < 0x1000 && std::env::var_os("MACHDOCK_MACRT_TRACE").is_some() {
        eprintln!("[macrt] object_getClass({o:#x})");
        super::rt::stack_trace(&raw const o as usize);
    }
    class_of(o)
}
extern "sysv64" fn o_object_set_class(o: Id, cls: usize) -> usize {
    if o == 0 {
        return 0;
    }
    let old = class_of(o);
    // SAFETY: object isa slot.
    unsafe { *(o as *mut usize) = cls };
    old
}
extern "sysv64" fn o_object_get_class_name(o: Id) -> usize {
    o_class_get_name(class_of(o))
}
extern "sysv64" fn o_object_dispose(o: Id) -> Id {
    object_dispose(o);
    0
}

fn ivar_slot(o: Id, off: isize) -> *mut Id {
    (o as isize + off) as *mut Id
}

fn set_ivar(o: Id, off: isize, v: Id, copy: bool) {
    if o == 0 {
        return;
    }
    let nv = if copy { send0(v, sel!("copy")) } else { retain(v) };
    let p = ivar_slot(o, off);
    // SAFETY: compiler-provided ivar offset inside the object.
    let old = unsafe { *p };
    unsafe { *p = nv };
    release(old);
}
extern "sysv64" fn o_set_property_strong(o: Id, _s: Sel, v: Id, off: isize) {
    set_ivar(o, off, v, false)
}
extern "sysv64" fn o_set_property_copy(o: Id, _s: Sel, v: Id, off: isize) {
    set_ivar(o, off, v, true)
}
extern "sysv64" fn o_set_property(o: Id, _s: Sel, off: isize, v: Id, _atomic: u64, copy: u64) {
    set_ivar(o, off, v, copy & 0xFF != 0)
}
extern "sysv64" fn o_get_property(o: Id, _s: Sel, off: isize, atomic: u64) -> Id {
    if o == 0 {
        return 0;
    }
    // SAFETY: ivar inside the object.
    let v = unsafe { *ivar_slot(o, off) };
    if atomic & 0xFF != 0 { autorelease(retain(v)) } else { v }
}
extern "sysv64" fn o_copy_struct(dst: *mut u8, src: *const u8, size: isize, _atomic: u64, _strong: u64) {
    if dst.is_null() || src.is_null() || size <= 0 {
        return;
    }
    // SAFETY: compiler-generated struct property copy.
    unsafe { std::ptr::copy(src, dst, size as usize) }
}
extern "sysv64" fn o_enumeration_mutation(o: Id) {
    fatal(&format!("Eine Sammlung ({}) wurde während einer for-in-Schleife verändert.", class_name(class_of(o))))
}
/// `objc_exception_throw` of the loaded C++ library (0: none).
pub static THROWER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
pub fn set_thrower(f: usize) {
    THROWER.store(f, std::sync::atomic::Ordering::SeqCst);
}
/// Called by the terminate handler of that library.
extern "sysv64" fn o_uncaught(e: Id, cxx_type: *const u8, what: *const u8) {
    if e != 0 {
        o_exception_throw(e);
    }
    // SAFETY: C strings or null.
    let s = |p: *const u8| if p.is_null() { String::new() } else { unsafe { shims::cstring_lossy(p) } };
    fatal(&format!("Das Programm hat eine C++-Ausnahme ausgelöst, die es nicht abfängt: {} {}", s(cxx_type), s(what)).trim_end())
}
extern "sysv64" fn o_exception_throw(e: Id) {
    let text = foundation::exception_text(e);
    fatal(&format!("Das Programm hat eine Objective-C-Ausnahme ausgelöst: {text}"))
}
extern "sysv64" fn o_sync(_o: Id) -> i32 {
    0
}
extern "sysv64" fn o_set_assoc(o: Id, key: usize, v: Id, policy: usize) {
    if o == 0 {
        return;
    }
    let nv = match policy & 0xFF {
        0 => v,
        3 => send0(v, sel!("copy")),
        _ => retain(v),
    };
    let old = rt(|r| if nv == 0 { r.assoc.remove(&(o, key)) } else { r.assoc.insert((o, key), nv) });
    if policy & 0xFF != 0
        && let Some(old) = old
    {
        release(old);
    }
}
extern "sysv64" fn o_get_assoc(o: Id, key: usize) -> Id {
    rt(|r| r.assoc.get(&(o, key)).copied()).unwrap_or(0)
}
extern "sysv64" fn o_remove_assoc(o: Id) {
    let vals: Vec<Id> = rt(|r| {
        let keys: Vec<(Id, usize)> = r.assoc.keys().filter(|k| k.0 == o).copied().collect();
        keys.iter().filter_map(|k| r.assoc.remove(k)).collect()
    });
    for v in vals {
        release(v);
    }
}
