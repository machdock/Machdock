//! Parts of other system frameworks that many apps touch: pasteboard, notifications, login
//! items, network requests, predicates, caches, colour spaces, appearance … What Windows has an
//! equivalent for is real, the rest answers like a Mac without that feature (no iCloud …).
//! The plain C functions are in `sysc.rs`, key-value coding and bindings in `kvc.rs`.

use super::foundation::{Num, array_items, describe, dict_entries, new_array, new_dict, nsstr, num_ar, num_of, objects_equal, str_ar};
use super::found2::{any, data_bytes, get, make_error, put, set_any};
use super::kvc::value_at;
use super::*;
use crate::macrt::shims::fmt::VaList;
use std::sync::atomic::Ordering;

// ---------------------------------------------------------------- helpers

pub fn on(b: u64) -> bool {
    b & 0xFF != 0
}
pub fn arr(v: &[Id]) -> Id {
    ar(new_array(v))
}
pub fn int(i: i64) -> Id {
    num_ar(Num::I(i))
}
pub fn out<T>(p: *mut T, v: T) {
    if !p.is_null() {
        // SAFETY: guest out-pointer.
        unsafe { p.write_unaligned(v) }
    }
}
pub fn make(cls: &str) -> Id {
    ar(create_instance(host_class(cls), 0))
}
pub fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}
pub fn copy_block(b: usize) -> usize {
    shims::darwin::s_block_copy(b)
}
/// Runs `f` on the main thread, soon.
pub fn later(f: impl FnOnce() + Send + 'static) {
    extern "sysv64" fn go(p: usize) {
        // SAFETY: box made below, run exactly once.
        let f = unsafe { Box::from_raw(p as *mut Box<dyn FnOnce() + Send>) };
        let t = pool_push();
        f();
        pool_pop(t);
    }
    let b: Box<Box<dyn FnOnce() + Send>> = Box::new(Box::new(f));
    dispatch::main_async(crate::macrt::arm::sig::note(file!(), stringify!(go), go as *const () as usize), Box::into_raw(b) as usize);
}
pub fn call0(b: usize) {
    if b != 0 {
        // SAFETY: block literal of the guest: invoke pointer at offset 16.
        let f: extern "sysv64" fn(usize) = unsafe { std::mem::transmute(*((b + 16) as *const usize)) };
        f(b);
    }
}
pub fn call1(b: usize, x: usize) -> usize {
    if b == 0 {
        return 0;
    }
    // SAFETY: as above, one argument.
    let f: extern "sysv64" fn(usize, usize) -> usize = unsafe { std::mem::transmute(*((b + 16) as *const usize)) };
    f(b, x)
}
pub fn call2(b: usize, x: usize, y: usize) -> usize {
    if b == 0 {
        return 0;
    }
    // SAFETY: as above, two arguments.
    let f: extern "sysv64" fn(usize, usize, usize) -> usize = unsafe { std::mem::transmute(*((b + 16) as *const usize)) };
    f(b, x, y)
}
fn call3(b: usize, x: usize, y: usize, z: usize) {
    if b != 0 {
        // SAFETY: as above, three arguments.
        let f: extern "sysv64" fn(usize, usize, usize, usize) = unsafe { std::mem::transmute(*((b + 16) as *const usize)) };
        f(b, x, y, z);
    }
}

pub extern "sysv64" fn zero() -> usize {
    0
}
pub extern "sysv64" fn one() -> usize {
    1
}
extern "sysv64" fn two() -> i64 {
    2
}
extern "sysv64" fn fzero() -> f64 {
    0.0
}
extern "sysv64" fn me(o: Id, _s: Sel) -> Id {
    o
}
extern "sysv64" fn copy_me(o: Id, _s: Sel, _z: usize) -> Id {
    retain(o)
}
extern "sysv64" fn no_items(_o: Id, _s: Sel) -> Id {
    arr(&[])
}
/// One object per class.
pub extern "sysv64" fn singleton(c: usize, _s: Sel) -> Id {
    let key = format!("sys:{}", class_name(c));
    if let Some(p) = rt(|r| r.singletons.get(key.as_str()).copied()) {
        return p;
    }
    let o = send0(send0(c, sel!("alloc")), sel!("init"));
    rt(|r| {
        r.rc.remove(&o);
        r.singletons.insert(leak(key), o)
    });
    o
}
/// `[[[self alloc] init] autorelease]` for factories whose arguments do not matter.
pub extern "sysv64" fn fresh(c: usize, _s: Sel) -> Id {
    ar(send0(send0(c, sel!("alloc")), sel!("init")))
}
/// Factory method of a system class without an own version: an empty object is closer to what
/// the program expects than nil.
pub fn factory(name: &str) -> Option<usize> {
    if ["shared", "default", "current", "standard", "main", "general", "ephemeral"].iter().any(|p| name.starts_with(p)) && !name.contains(':') {
        return Some(crate::macrt::arm::sig::note(file!(), stringify!(singleton), singleton as *const () as usize));
    }
    name.contains("With").then_some(crate::macrt::arm::sig::note(file!(), stringify!(fresh), fresh as *const () as usize))
}

extern "sysv64" fn bl_copy(o: Id, _s: Sel) -> Id {
    copy_block(o)
}

// ---------------------------------------------------------------- plain properties
// One pair of functions serves all properties of a kind: the key comes from the selector.

fn prop_key(s: Sel) -> Sel {
    static KEYS: Mutex<Option<HashMap<Sel, Sel>>> = Mutex::new(None);
    if let Some(k) = KEYS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&s).copied()) {
        return k;
    }
    let n = sel_name(s);
    let n = n.trim_end_matches(':');
    let cut = |p: &str| n.strip_prefix(p).filter(|r| r.starts_with(|c: char| c.is_ascii_uppercase()));
    let n = cut("set").or_else(|| cut("is")).unwrap_or(n).to_ascii_lowercase();
    let k = sel_intern(format!("prop:{n}").as_bytes());
    KEYS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert(s, k);
    k
}
fn slot(o: Id, k: Sel) -> Id {
    rt(|r| r.assoc.get(&(o, k)).copied()).unwrap_or(0)
}
pub fn set_slot(o: Id, k: Sel, v: Id) {
    retain(v);
    let old = rt(|r| if v == 0 { r.assoc.remove(&(o, k)) } else { r.assoc.insert((o, k), v) });
    release(old.unwrap_or(0));
}
pub fn prop(o: Id, name: &str) -> Id {
    slot(o, sel_intern(format!("prop:{}", name.to_ascii_lowercase()).as_bytes()))
}
pub fn set_prop(o: Id, name: &str, v: Id) {
    set_slot(o, sel_intern(format!("prop:{}", name.to_ascii_lowercase()).as_bytes()), v)
}
extern "sysv64" fn p_get(o: Id, s: Sel) -> Id {
    slot(o, prop_key(s))
}
extern "sysv64" fn p_set(o: Id, s: Sel, v: Id) {
    set_slot(o, prop_key(s), v)
}
extern "sysv64" fn i_get(o: Id, s: Sel) -> i64 {
    num_of(slot(o, prop_key(s))).map_or(0, |n| n.i())
}
extern "sysv64" fn i_set(o: Id, s: Sel, v: i64) {
    set_slot(o, prop_key(s), int(v))
}
extern "sysv64" fn b_get(o: Id, s: Sel) -> i8 {
    (i_get(o, s) != 0) as i8
}
extern "sysv64" fn b_set(o: Id, s: Sel, v: u64) {
    i_set(o, s, on(v) as i64)
}
extern "sysv64" fn f_get(o: Id, s: Sel) -> f64 {
    num_of(slot(o, prop_key(s))).map_or(0.0, |n| n.f())
}
extern "sysv64" fn f_set(o: Id, s: Sel, v: f64) {
    set_slot(o, prop_key(s), num_ar(Num::D(v)))
}
extern "sysv64" fn s_get(o: Id, s: Sel) -> Size {
    any(slot(o, prop_key(s)), |v: &mut Val| Size { w: v.f[0], h: v.f[1] }).unwrap_or_default()
}
extern "sysv64" fn s_set(o: Id, s: Sel, v: Size) {
    set_slot(o, prop_key(s), value([v.w, v.h, 0.0, 0.0], "{CGSize=dd}"))
}
/// Adds getters and setters; kinds: o object, i integer, b flag, f number, s size.
pub fn props(defs: &mut Vec<ClassDef>, cls: &'static str, sup: &'static str, kinds: &[(&str, char)]) {
    let mut v: Vec<(&'static str, usize)> = Vec::new();
    for (names, kind) in kinds {
        let (g, s) = match kind {
            'o' => (crate::macrt::arm::sig::note(file!(), stringify!(p_get), p_get as *const () as usize), crate::macrt::arm::sig::note(file!(), stringify!(p_set), p_set as *const () as usize)),
            'i' => (crate::macrt::arm::sig::note(file!(), stringify!(i_get), i_get as *const () as usize), crate::macrt::arm::sig::note(file!(), stringify!(i_set), i_set as *const () as usize)),
            'b' => (crate::macrt::arm::sig::note(file!(), stringify!(b_get), b_get as *const () as usize), crate::macrt::arm::sig::note(file!(), stringify!(b_set), b_set as *const () as usize)),
            'f' => (crate::macrt::arm::sig::note(file!(), stringify!(f_get), f_get as *const () as usize), crate::macrt::arm::sig::note(file!(), stringify!(f_set), f_set as *const () as usize)),
            _ => (crate::macrt::arm::sig::note(file!(), stringify!(s_get), s_get as *const () as usize), crate::macrt::arm::sig::note(file!(), stringify!(s_set), s_set as *const () as usize)),
        };
        for n in names.split(' ').filter(|n| !n.is_empty()) {
            let cap = format!("{}{}", n[..1].to_ascii_uppercase(), &n[1..]);
            v.push((leak(n.to_string()), g));
            if *kind == 'b' {
                v.push((leak(format!("is{cap}")), g));
            }
            v.push((leak(format!("set{cap}:")), s));
        }
    }
    appkit::more::add(defs, cls, sup, &[], &v);
}

/// Type letter of a getter made by `props`.
pub fn getter_type(imp: usize) -> Option<u8> {
    [(crate::macrt::arm::sig::note(file!(), stringify!(i_get), i_get as *const () as usize), b'q'), (crate::macrt::arm::sig::note(file!(), stringify!(b_get), b_get as *const () as usize), b'B'), (crate::macrt::arm::sig::note(file!(), stringify!(f_get), f_get as *const () as usize), b'd'), (crate::macrt::arm::sig::note(file!(), stringify!(s_get), s_get as *const () as usize), b'z')].into_iter().find(|g| g.0 == imp).map(|g| g.1)
}
pub fn rect_value(r: Rect) -> Id {
    v_rect(0, 0, r)
}
pub fn size_value(z: Size) -> Id {
    v_size(0, 0, z)
}

// ---------------------------------------------------------------- NSValue

struct Val {
    f: [f64; 4],
    raw: Vec<u8>,
    ty: String,
}
fn value(f: [f64; 4], ty: &str) -> Id {
    let n = if ty.starts_with("{CGRect") { 4 } else { 2 };
    val_with(host_class("NSValue"), f, f[..n].iter().flat_map(|x| x.to_ne_bytes()).collect(), ty)
}
fn val_with(c: usize, f: [f64; 4], raw: Vec<u8>, ty: &str) -> Id {
    let o = create_instance(c, 0);
    set_any(o, Val { f, raw, ty: ty.to_string() });
    ar(o)
}
extern "sysv64" fn v_rect(_c: usize, _s: Sel, r: Rect) -> Id {
    value([r.x, r.y, r.w, r.h], "{CGRect={CGPoint=dd}{CGSize=dd}}")
}
extern "sysv64" fn v_point(_c: usize, _s: Sel, p: Point) -> Id {
    value([p.x, p.y, 0.0, 0.0], "{CGPoint=dd}")
}
extern "sysv64" fn v_size(_c: usize, _s: Sel, p: Size) -> Id {
    value([p.w, p.h, 0.0, 0.0], "{CGSize=dd}")
}
extern "sysv64" fn v_range(c: usize, _s: Sel, a: u64, b: u64) -> Id {
    val_with(c, [0.0; 4], [a, b].iter().flat_map(|x| x.to_ne_bytes()).collect(), "{_NSRange=QQ}")
}
extern "sysv64" fn v_ptr(c: usize, _s: Sel, p: usize) -> Id {
    val_with(c, [0.0; 4], p.to_ne_bytes().to_vec(), "^v")
}
/// Size of the value an @encode string describes.
fn encoded_size(t: &str) -> usize {
    fn one(b: &[u8], i: &mut usize) -> (usize, usize) {
        let Some(&c) = b.get(*i) else { return (0, 1) };
        *i += 1;
        match c {
            b'c' | b'C' | b'B' => (1, 1),
            b's' | b'S' => (2, 2),
            b'i' | b'I' | b'f' => (4, 4),
            b'^' => {
                one(b, i);
                (8, 8)
            }
            b'r' | b'n' | b'N' | b'o' | b'O' | b'R' | b'V' => one(b, i),
            b'{' => {
                while b.get(*i).is_some_and(|c| *c != b'=' && *c != b'}') {
                    *i += 1;
                }
                *i += (b.get(*i) == Some(&b'=')) as usize;
                let (mut n, mut al) = (0usize, 1);
                while b.get(*i).is_some_and(|c| *c != b'}') {
                    let (s, a) = one(b, i);
                    n = n.next_multiple_of(a) + s;
                    al = al.max(a);
                }
                *i += 1;
                (n.next_multiple_of(al), al)
            }
            _ => (8, 8),
        }
    }
    one(t.as_bytes(), &mut 0).0.min(4096)
}
extern "sysv64" fn v_bytes(c: usize, _s: Sel, p: *const u8, ty: *const u8) -> Id {
    // SAFETY: C string and a value of that type, from the guest.
    let (t, raw) = unsafe {
        let t = shims::cstring_lossy(ty);
        let n = encoded_size(&t);
        (t, std::slice::from_raw_parts(p, n).to_vec())
    };
    let mut f = [0.0; 4];
    for (d, b) in f.iter_mut().zip(raw.as_chunks::<8>().0) {
        *d = f64::from_ne_bytes(*b);
    }
    val_with(c, f, raw, &t)
}
extern "sysv64" fn v_init_bytes(o: Id, _s: Sel, p: *const u8, ty: *const u8) -> Id {
    // SAFETY: as in `v_bytes`.
    let (t, raw) = unsafe {
        let t = shims::cstring_lossy(ty);
        let n = encoded_size(&t);
        (t, std::slice::from_raw_parts(p, n).to_vec())
    };
    let mut f = [0.0; 4];
    for (d, b) in f.iter_mut().zip(raw.as_chunks::<8>().0) {
        *d = f64::from_ne_bytes(*b);
    }
    set_any(o, Val { f, raw, ty: t });
    o
}
extern "sysv64" fn v_get_rect(o: Id, _s: Sel) -> Rect {
    any(o, |v: &mut Val| Rect { x: v.f[0], y: v.f[1], w: v.f[2], h: v.f[3] }).unwrap_or_default()
}
extern "sysv64" fn v_get_point(o: Id, _s: Sel) -> Point {
    any(o, |v: &mut Val| Point { x: v.f[0], y: v.f[1] }).unwrap_or_default()
}
fn val_raw(o: Id) -> Vec<u8> {
    any(o, |v: &mut Val| v.raw.clone()).unwrap_or_default()
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Two(pub u64, pub u64);
extern "sysv64" fn v_get_range(o: Id, _s: Sel) -> Two {
    let b = val_raw(o);
    let at = |i: usize| b.get(i..i + 8).map_or(0, |x| u64::from_ne_bytes(x.try_into().unwrap()));
    Two(at(0), at(8))
}
extern "sysv64" fn v_get_ptr(o: Id, s: Sel) -> u64 {
    v_get_range(o, s).0
}
extern "sysv64" fn v_get(o: Id, _s: Sel, p: *mut u8) {
    let b = val_raw(o);
    if !p.is_null() {
        // SAFETY: the guest's buffer has the size of the stored type.
        unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len()) }
    }
}
extern "sysv64" fn v_get_sized(o: Id, _s: Sel, p: *mut u8, n: usize) {
    let b = val_raw(o);
    // SAFETY: the guest's buffer holds `n` bytes.
    unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len().min(n)) }
}
extern "sysv64" fn v_type(o: Id, _s: Sel) -> usize {
    let t = match num_of(o) {
        Some(Num::I(_)) => "q".into(),
        Some(Num::U(_)) => "Q".into(),
        Some(Num::D(_)) => "d".into(),
        Some(Num::B(_)) => "c".into(),
        None => any(o, |v: &mut Val| v.ty.clone()).unwrap_or_default(),
    };
    sel_intern(t.as_bytes())
}
extern "sysv64" fn v_equal(a: Id, _s: Sel, b: Id) -> i8 {
    (a == b || b != 0 && is_kind(b, "NSValue") && num_of(b).is_none() && val_raw(a) == val_raw(b) && !val_raw(a).is_empty()) as i8
}
extern "sysv64" fn v_hash(a: Id, _s: Sel) -> u64 {
    val_raw(a).iter().fold(7u64, |h, b| h.wrapping_mul(31).wrapping_add(*b as u64))
}

// ---------------------------------------------------------------- NSValueTransformer

extern "sysv64" fn vt_named(c: usize, _s: Sel, n: Id) -> Id {
    let name = nsstr(n);
    let key = format!("vt:{name}");
    if let Some(t) = rt(|r| r.singletons.get(key.as_str()).copied()) {
        return t;
    }
    let k = rt(|r| r.class_named(&name));
    if k != 0 {
        return fresh(k, 0);
    }
    let t = create_instance(c, 0);
    put(t, "name", n);
    rt(|r| r.singletons.insert(leak(key), t));
    t
}
extern "sysv64" fn vt_register(_c: usize, _s: Sel, t: Id, n: Id) {
    retain(t);
    let key = leak(format!("vt:{}", nsstr(n)));
    rt(|r| r.singletons.insert(key, t));
}
extern "sysv64" fn vt_value(o: Id, _s: Sel, v: Id) -> Id {
    match nsstr(get(o, "name")).as_str() {
        "NSNegateBoolean" => num_ar(Num::B(num_of(v).is_none_or(|n| n.f() == 0.0))),
        "NSIsNil" => num_ar(Num::B(v == 0)),
        "NSIsNotNil" => num_ar(Num::B(v != 0)),
        _ => v,
    }
}

// ---------------------------------------------------------------- NSPredicate, NSSortDescriptor

enum Expr {
    Path(String),
    Const(Id),
    Me,
}
enum Pred {
    Cmp(Expr, String, Expr, bool),
    And(Vec<Pred>),
    Or(Vec<Pred>),
    Not(Box<Pred>),
    Block(usize),
    Is(bool),
}
#[derive(Clone)]
enum Tok {
    Word(String),
    Op(String),
    Val(Id),
    Key(String),
    End,
}
impl Tok {
    fn up(&self) -> String {
        match self {
            Tok::Word(w) => w.to_uppercase(),
            Tok::Op(o) => o.clone(),
            _ => String::new(),
        }
    }
}
struct Parser {
    t: Vec<Tok>,
    i: usize,
}
impl Parser {
    /// Splits a predicate format; arguments are fetched with `next`.
    fn new(fmt: &str, next: &mut dyn FnMut(u8) -> Id) -> Option<Self> {
        let b: Vec<char> = fmt.chars().collect();
        let (mut i, mut t) = (0, Vec::new());
        while i < b.len() {
            let c = b[i];
            if c.is_whitespace() {
                i += 1;
            } else if c == '"' || c == '\'' {
                let e = (i + 1..b.len()).find(|&j| b[j] == c)?;
                t.push(Tok::Val(retain(str_ar(&b[i + 1..e].iter().collect::<String>()))));
                i = e + 1;
            } else if c == '%' {
                let mut j = i + 1;
                while b.get(j).is_some_and(|c| "lqhz".contains(*c)) {
                    j += 1;
                }
                let k = *b.get(j)?;
                let v = next(k as u8);
                t.push(if k == 'K' { Tok::Key(nsstr(v)) } else { Tok::Val(retain(v)) });
                i = j + 1;
            } else if c.is_ascii_digit() || c == '-' && b.get(i + 1).is_some_and(|c| c.is_ascii_digit()) {
                let e = (i + 1..b.len()).find(|&j| !b[j].is_ascii_digit() && b[j] != '.').unwrap_or(b.len());
                let s: String = b[i..e].iter().collect();
                let n = s.parse().map(Num::I).ok().or(s.parse().map(Num::D).ok())?;
                t.push(Tok::Val(retain(num_ar(n))));
                i = e;
            } else if c.is_alphabetic() || "_@$".contains(c) {
                let e = (i + 1..b.len()).find(|&j| !b[j].is_alphanumeric() && !"_.@[]".contains(b[j])).unwrap_or(b.len());
                t.push(Tok::Word(b[i..e].iter().collect()));
                i = e;
            } else {
                let two: String = b[i..b.len().min(i + 2)].iter().collect();
                let n = if ["==", "!=", "<=", ">=", "=<", "=>", "<>", "&&", "||"].contains(&two.as_str()) { 2 } else { 1 };
                t.push(Tok::Op(b[i..i + n].iter().collect()));
                i += n;
            }
        }
        t.push(Tok::End);
        Some(Parser { t, i: 0 })
    }
    fn up(&self) -> String {
        self.t.get(self.i).map(Tok::up).unwrap_or_default()
    }
    fn expr(&mut self) -> Option<Expr> {
        let e = match self.t.get(self.i)?.clone() {
            Tok::Val(v) => Expr::Const(v),
            Tok::Key(k) => Expr::Path(k),
            Tok::Word(w) => match w.to_uppercase().as_str() {
                "SELF" => Expr::Me,
                "YES" | "TRUE" => Expr::Const(retain(num_ar(Num::B(true)))),
                "NO" | "FALSE" => Expr::Const(retain(num_ar(Num::B(false)))),
                "NIL" | "NULL" => Expr::Const(0),
                _ => Expr::Path(w.strip_prefix("SELF.").unwrap_or(&w).to_string()),
            },
            Tok::Op(o) if o == "{" => {
                let mut v = Vec::new();
                self.i += 1;
                while self.up() != "}" {
                    if self.up() == "," {
                        self.i += 1;
                    } else if let Expr::Const(c) = self.expr()? {
                        v.push(c);
                    }
                }
                Expr::Const(new_array(&v))
            }
            _ => return None,
        };
        self.i += 1;
        Some(e)
    }
    fn atom(&mut self) -> Option<Pred> {
        let w = self.up();
        match w.as_str() {
            "NOT" | "!" => {
                self.i += 1;
                return Some(Pred::Not(Box::new(self.atom()?)));
            }
            "(" => {
                self.i += 1;
                let p = self.or()?;
                self.i += (self.up() == ")") as usize;
                return Some(p);
            }
            "TRUEPREDICATE" | "FALSEPREDICATE" => {
                self.i += 1;
                return Some(Pred::Is(w.starts_with('T')));
            }
            "ANY" | "SOME" => self.i += 1,
            _ => {}
        }
        let a = self.expr()?;
        let mut op = self.up();
        self.i += 1;
        let mut ci = false;
        if let Some(p) = op.find('[') {
            ci = op[p..].contains('C');
            op.truncate(p);
        }
        Some(Pred::Cmp(a, op, self.expr()?, ci))
    }
    fn and(&mut self) -> Option<Pred> {
        let mut v = vec![self.atom()?];
        while matches!(self.up().as_str(), "AND" | "&&") {
            self.i += 1;
            v.push(self.atom()?);
        }
        if v.len() == 1 { v.pop() } else { Some(Pred::And(v)) }
    }
    fn or(&mut self) -> Option<Pred> {
        let mut v = vec![self.and()?];
        while matches!(self.up().as_str(), "OR" | "||") {
            self.i += 1;
            v.push(self.and()?);
        }
        if v.len() == 1 { v.pop() } else { Some(Pred::Or(v)) }
    }
}
fn like(s: &[char], p: &[char]) -> bool {
    match p.first() {
        None => s.is_empty(),
        Some('*') => (0..=s.len()).any(|i| like(&s[i..], &p[1..])),
        Some('?') => !s.is_empty() && like(&s[1..], &p[1..]),
        Some(c) => s.first() == Some(c) && like(&s[1..], &p[1..]),
    }
}
fn eval(p: &Pred, o: Id) -> bool {
    let val = |e: &Expr| match e {
        Expr::Path(k) => value_at(o, k),
        Expr::Const(v) => *v,
        Expr::Me => o,
    };
    let (a, op, b, ci) = match p {
        Pred::Is(b) => return *b,
        Pred::And(v) => return v.iter().all(|p| eval(p, o)),
        Pred::Or(v) => return v.iter().any(|p| eval(p, o)),
        Pred::Not(p) => return !eval(p, o),
        Pred::Block(b) => return call2(*b, o, 0) & 0xFF != 0,
        Pred::Cmp(a, op, b, ci) => (val(a), op.as_str(), val(b), *ci),
    };
    let low = |x: Id| if ci { nsstr(x).to_lowercase() } else { nsstr(x) };
    let same = || a == b || a != 0 && b != 0 && (objects_equal(a, b) || ci && low(a) == low(b));
    let order = || match (num_of(a), num_of(b)) {
        (Some(x), Some(y)) => x.f().partial_cmp(&y.f()),
        _ => Some(nsstr(a).cmp(&nsstr(b))),
    };
    match op {
        "=" | "==" => same(),
        "!=" | "<>" => !same(),
        "<" => order().is_some_and(|c| c.is_lt()),
        ">" => order().is_some_and(|c| c.is_gt()),
        "<=" | "=<" => order().is_some_and(|c| c.is_le()),
        ">=" | "=>" => order().is_some_and(|c| c.is_ge()),
        "CONTAINS" if !foundation::is_str(a) => array_items(a).iter().any(|x| objects_equal(*x, b)),
        "CONTAINS" => low(a).contains(&low(b)),
        "BEGINSWITH" => low(a).starts_with(&low(b)),
        "ENDSWITH" => low(a).ends_with(&low(b)),
        "IN" if foundation::is_str(b) => low(b).contains(&low(a)),
        "IN" => array_items(b).iter().any(|x| objects_equal(*x, a)),
        "LIKE" => like(&low(a).chars().collect::<Vec<_>>(), &low(b).chars().collect::<Vec<_>>()),
        "MATCHES" => {
            let pat = str_ar(&format!("^(?:{})$", nsstr(b)));
            let re = send3(host_class("NSRegularExpression"), sel!("regularExpressionWithPattern:options:error:"), pat, ci as usize, 0);
            if re == 0 {
                return false;
            }
            let s = sel!("numberOfMatchesInString:options:range:");
            let ir = resolve_send(re, s, class_of(re));
            // SAFETY: the method's documented signature.
            let f: extern "sysv64" fn(Id, Sel, Id, u64, u64, u64) -> u64 = unsafe { std::mem::transmute(ir.imp) };
            f(ir.recv, s, a, 0, 0, nsstr(a).encode_utf16().count() as u64) > 0
        }
        _ => false,
    }
}
type PredBox = std::sync::Arc<Pred>;
fn predicate(c: usize, p: Pred) -> Id {
    let o = create_instance(c, 0);
    set_any::<PredBox>(o, std::sync::Arc::new(p));
    ar(o)
}
fn predicate_format(c: usize, fmt: &str, next: &mut dyn FnMut(u8) -> Id) -> Id {
    let p = Parser::new(fmt, next).and_then(|mut p| p.or()).unwrap_or_else(|| {
        eprintln!("[macrt] NSPredicate nicht verstanden: {fmt}");
        Pred::Is(false)
    });
    predicate(c, p)
}
/// `+predicateWithFormat:`.
/// SAFETY: `va` holds one argument per format directive.
pub unsafe fn predicate_va(c: usize, fmt: Id, va: &mut VaList) -> Id {
    predicate_format(c, &nsstr(fmt), &mut |k| unsafe {
        match k {
            b'@' | b'K' => va.gp() as usize,
            b'f' | b'g' | b'e' => num_ar(Num::D(va.fp())),
            b'u' | b'x' => num_ar(Num::U(va.gp())),
            _ => int(va.gp() as i32 as i64),
        }
    })
}
extern "sysv64" fn pr_args(c: usize, _s: Sel, fmt: Id, args: Id) -> Id {
    let mut it = array_items(args).into_iter();
    predicate_format(c, &nsstr(fmt), &mut |_| it.next().unwrap_or(0))
}
extern "sysv64" fn pr_block(c: usize, _s: Sel, b: usize) -> Id {
    predicate(c, Pred::Block(copy_block(b)))
}
extern "sysv64" fn pr_value(c: usize, _s: Sel, v: u64) -> Id {
    predicate(c, Pred::Is(on(v)))
}
fn matches(p: Id, o: Id) -> bool {
    any(p, |b: &mut PredBox| b.clone()).is_none_or(|p| eval(&p, o))
}
extern "sysv64" fn pr_eval(p: Id, _s: Sel, o: Id) -> i8 {
    matches(p, o) as i8
}
extern "sysv64" fn a_filtered(o: Id, _s: Sel, p: Id) -> Id {
    let v: Vec<Id> = array_items(o).into_iter().filter(|x| matches(p, *x)).collect();
    if is_kind(o, "NSSet") { send1(host_class("NSSet"), sel!("setWithArray:"), arr(&v)) } else { arr(&v) }
}
extern "sysv64" fn sd_make(c: usize, s: Sel, key: Id, asc: u64) -> Id {
    ar(sd_init(send0(c, sel!("alloc")), s, key, asc, 0))
}
extern "sysv64" fn sd_make_sel(c: usize, s: Sel, key: Id, asc: u64, sel: Sel) -> Id {
    ar(sd_init(send0(c, sel!("alloc")), s, key, asc, sel))
}
extern "sysv64" fn sd_init(o: Id, _s: Sel, key: Id, asc: u64, sel: Sel) -> Id {
    set_prop(o, "key", key);
    set_prop(o, "ascending", int(on(asc) as i64));
    set_prop(o, "selector", if sel != 0 { int(sel as i64) } else { 0 });
    o
}
extern "sysv64" fn sd_init2(o: Id, s: Sel, key: Id, asc: u64) -> Id {
    sd_init(o, s, key, asc, 0)
}
extern "sysv64" fn a_sorted(o: Id, _s: Sel, ds: Id) -> Id {
    let ds: Vec<(String, bool, Sel)> = array_items(ds)
        .into_iter()
        .map(|d| (nsstr(prop(d, "key")), num_of(prop(d, "ascending")).is_none_or(|n| n.f() != 0.0), num_of(prop(d, "selector")).map_or(0, |n| n.i() as usize)))
        .collect();
    let mut v = array_items(o);
    v.sort_by(|&a, &b| {
        for (k, asc, sel) in &ds {
            let (x, y) = if k.is_empty() || k == "self" { (a, b) } else { (value_at(a, k), value_at(b, k)) };
            let c = match (x, y) {
                (0, 0) => 0,
                (0, _) => -1,
                (_, 0) => 1,
                _ => send1(x, if *sel != 0 { *sel } else { sel!("compare:") }, y) as i64,
            };
            if c != 0 {
                return if (c < 0) == *asc { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater };
            }
        }
        std::cmp::Ordering::Equal
    });
    arr(&v)
}

// ---------------------------------------------------------------- NSCache, NSMapTable

type Pairs = Vec<(Id, Id)>;
extern "sysv64" fn ca_get(o: Id, _s: Sel, k: Id) -> Id {
    any(o, |v: &mut Pairs| v.clone()).unwrap_or_default().into_iter().find(|e| e.0 == k || objects_equal(e.0, k)).map_or(0, |e| e.1)
}
extern "sysv64" fn ca_set(o: Id, s: Sel, v: Id, k: Id) {
    retain(v);
    retain(k);
    ca_remove(o, s, k);
    if any(o, |l: &mut Pairs| l.push((k, v))).is_none() {
        set_any::<Pairs>(o, vec![(k, v)]);
    }
}
extern "sysv64" fn ca_set_cost(o: Id, s: Sel, v: Id, k: Id, _c: u64) {
    ca_set(o, s, v, k)
}
extern "sysv64" fn ca_remove(o: Id, _s: Sel, k: Id) {
    let l = any(o, |v: &mut Pairs| v.clone()).unwrap_or_default();
    if let Some(i) = l.iter().position(|e| e.0 == k || objects_equal(e.0, k)) {
        any(o, |v: &mut Pairs| v.remove(i));
        release(l[i].0);
        release(l[i].1);
    }
}
extern "sysv64" fn ca_clear(o: Id, _s: Sel) {
    for (a, b) in any(o, |v: &mut Pairs| std::mem::take(v)).unwrap_or_default() {
        release(a);
        release(b);
    }
}
extern "sysv64" fn ca_count(o: Id, _s: Sel) -> u64 {
    any(o, |v: &mut Pairs| v.len()).unwrap_or(0) as u64
}
extern "sysv64" fn ca_keys(o: Id, _s: Sel) -> Id {
    let v: Vec<Id> = any(o, |v: &mut Pairs| v.iter().map(|e| e.0).collect()).unwrap_or_default();
    send0(arr(&v), sel!("objectEnumerator"))
}
extern "sysv64" fn ca_objects(o: Id, _s: Sel) -> Id {
    let v: Vec<Id> = any(o, |v: &mut Pairs| v.iter().map(|e| e.1).collect()).unwrap_or_default();
    send0(arr(&v), sel!("objectEnumerator"))
}

// ---------------------------------------------------------------- pasteboard

/// (type, bytes) of the last item set by the program; text also goes to the Windows clipboard.
type Items = Vec<(String, Vec<u8>)>;
fn pb_items(o: Id) -> Items {
    any(o, |v: &mut Items| v.clone()).unwrap_or_default()
}
const TEXT_TYPES: [&str; 3] = ["public.utf8-plain-text", "NSStringPboardType", "NSPasteboardTypeString"];
fn is_text(t: &str) -> bool {
    TEXT_TYPES.contains(&t)
}
fn is_general(o: Id) -> bool {
    get(o, "name") == 0 && is_kind(o, "NSPasteboard") && !appkit::test_mode()
}
static SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
extern "sysv64" fn pb_named(c: usize, _s: Sel, n: Id) -> Id {
    if matches!(nsstr(n).as_str(), "NSPasteboardNameGeneral" | "Apple CFPasteboard general" | "NSGeneralPboard") {
        return send0(c, sel!("generalPasteboard"));
    }
    let key = format!("pb:{}", nsstr(n));
    if let Some(p) = rt(|r| r.singletons.get(key.as_str()).copied()) {
        return p;
    }
    let o = create_instance(c, 0);
    put(o, "name", n);
    rt(|r| r.singletons.insert(leak(key), o));
    o
}
extern "sysv64" fn pb_count(o: Id, _s: Sel) -> i64 {
    if is_general(o) {
        // SAFETY: plain query.
        return unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() } as i64;
    }
    SEQ.load(Ordering::SeqCst) as i64
}
extern "sysv64" fn pb_clear(o: Id, s: Sel) -> i64 {
    set_any::<Items>(o, Vec::new());
    SEQ.fetch_add(1, Ordering::SeqCst);
    pb_count(o, s)
}
extern "sysv64" fn pb_declare(o: Id, s: Sel, _t: Id, _owner: Id) -> i64 {
    pb_clear(o, s)
}
fn pb_put(o: Id, ty: &str, b: Vec<u8>) {
    let mut l = pb_items(o);
    l.retain(|e| e.0 != ty);
    if is_text(ty) && is_general(o) {
        clipboard_set(&String::from_utf8_lossy(&b));
    }
    l.push((ty.to_string(), b));
    set_any::<Items>(o, l);
    SEQ.fetch_add(1, Ordering::SeqCst);
}
extern "sysv64" fn pb_set_string(o: Id, _s: Sel, v: Id, t: Id) -> i8 {
    pb_put(o, &nsstr(t), nsstr(v).into_bytes());
    1
}
extern "sysv64" fn pb_set_data(o: Id, _s: Sel, v: Id, t: Id) -> i8 {
    pb_put(o, &nsstr(t), data_bytes(v));
    1
}
fn pb_bytes(o: Id, t: &str) -> Option<Vec<u8>> {
    if is_text(t) {
        if is_general(o) {
            return clipboard_get().map(String::into_bytes);
        }
        return pb_items(o).into_iter().find(|e| is_text(&e.0)).map(|e| e.1);
    }
    pb_items(o).into_iter().find(|e| e.0 == t).map(|e| e.1)
}
extern "sysv64" fn pb_string(o: Id, _s: Sel, t: Id) -> Id {
    pb_bytes(o, &nsstr(t)).map_or(0, |b| str_ar(&String::from_utf8_lossy(&b)))
}
extern "sysv64" fn pb_data(o: Id, _s: Sel, t: Id) -> Id {
    pb_bytes(o, &nsstr(t)).map_or(0, data_ar)
}
pub fn data_ar(b: Vec<u8>) -> Id {
    let o = create_instance(host_class("NSData"), 0);
    set_any(o, b);
    ar(o)
}
fn pb_type_list(o: Id) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    let has_text = if is_general(o) { clipboard_get().is_some() } else { pb_items(o).iter().any(|e| is_text(&e.0)) };
    if has_text {
        v.extend(TEXT_TYPES[..2].iter().map(|s| s.to_string()));
    }
    if !is_general(o) {
        v.extend(pb_items(o).into_iter().map(|e| e.0).filter(|t| !is_text(t)));
    }
    v
}
extern "sysv64" fn pb_types(o: Id, _s: Sel) -> Id {
    let v: Vec<Id> = pb_type_list(o).iter().map(|t| str_ar(t)).collect();
    arr(&v)
}
extern "sysv64" fn pb_available(o: Id, _s: Sel, want: Id) -> Id {
    let have = pb_type_list(o);
    let has = |w: &String| have.contains(w) || is_text(w) && have.iter().any(|h| is_text(h));
    array_items(want).into_iter().find(|w| has(&nsstr(*w))).unwrap_or(0)
}
extern "sysv64" fn pb_write(o: Id, _s: Sel, objs: Id) -> i8 {
    for x in array_items(objs) {
        if foundation::is_str(x) {
            pb_put(o, TEXT_TYPES[0], nsstr(x).into_bytes());
        } else if is_kind(x, "NSURL") {
            pb_put(o, TEXT_TYPES[0], nsstr(send0(x, sel!("absoluteString"))).into_bytes());
        } else {
            for (t, b) in pb_items(x) {
                pb_put(o, &t, b);
            }
        }
    }
    1
}
extern "sysv64" fn pb_read(o: Id, _s: Sel, classes: Id, _opt: Id) -> Id {
    match pb_bytes(o, TEXT_TYPES[0]) {
        Some(t) if array_items(classes).contains(&host_class("NSString")) => arr(&[str_ar(&String::from_utf8_lossy(&t))]),
        _ => arr(&[]),
    }
}
extern "sysv64" fn pb_item_list(o: Id, _s: Sel) -> Id {
    let mut l = pb_items(o);
    if is_general(o) {
        l.retain(|e| !is_text(&e.0));
        l.extend(clipboard_get().map(|t| (TEXT_TYPES[0].to_string(), t.into_bytes())));
    }
    if l.is_empty() {
        return arr(&[]);
    }
    let i = make("NSPasteboardItem");
    set_any::<Items>(i, l);
    arr(&[i])
}
fn clipboard_open() -> bool {
    (0..10).any(|_| {
        // SAFETY: plain call; another program may hold the clipboard for a moment.
        let ok = unsafe { windows_sys::Win32::System::DataExchange::OpenClipboard(std::ptr::null_mut()) } != 0;
        if !ok {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        ok
    })
}
fn clipboard_get() -> Option<String> {
    use windows_sys::Win32::System::{DataExchange::*, Memory::*};
    if !clipboard_open() {
        return None;
    }
    // SAFETY: the handle belongs to the clipboard and is only read while it is open.
    unsafe {
        let h = GetClipboardData(13);
        let mut t = None;
        if !h.is_null() {
            let p = GlobalLock(h) as *const u16;
            if !p.is_null() {
                let max = GlobalSize(h) / 2;
                let n = (0..max).take_while(|&i| *p.add(i) != 0).count();
                t = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)).replace("\r\n", "\n"));
                GlobalUnlock(h);
            }
        }
        CloseClipboard();
        t
    }
}
/// Puts text on the general pasteboard the way programs do (tests keep their own).
pub fn copy_text(t: &str) {
    let p = send0(host_class("NSPasteboard"), sel!("generalPasteboard"));
    send0(p, sel!("clearContents"));
    send2(p, sel!("setString:forType:"), str_ar(t), str_ar("public.utf8-plain-text"));
}
fn clipboard_set(t: &str) {
    use windows_sys::Win32::System::{DataExchange::*, Memory::*};
    let w: Vec<u16> = t.replace("\r\n", "\n").replace('\n', "\r\n").encode_utf16().chain([0]).collect();
    if !clipboard_open() {
        return;
    }
    // SAFETY: the memory is filled before it goes to the clipboard, which then owns it.
    unsafe {
        EmptyClipboard();
        let h = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
        if !h.is_null() {
            std::ptr::copy_nonoverlapping(w.as_ptr(), GlobalLock(h) as *mut u16, w.len());
            GlobalUnlock(h);
            SetClipboardData(13, h);
        }
        CloseClipboard();
    }
}

// ---------------------------------------------------------------- notifications, login items

extern "sysv64" fn un_ask(_o: Id, _s: Sel, _opt: u64, b: usize) {
    let b = copy_block(b);
    later(move || {
        call2(b, 1, 0);
    });
}
extern "sysv64" fn un_settings(_o: Id, _s: Sel, b: usize) {
    let b = copy_block(b);
    later(move || {
        call1(b, make("UNNotificationSettings"));
    });
}
extern "sysv64" fn un_add(_o: Id, _s: Sel, req: Id, b: usize) {
    let c = prop(req, "content");
    appkit::more::balloon(&nsstr(prop(c, "title")), &nsstr(prop(c, "body")));
    let b = copy_block(b);
    later(move || {
        call1(b, 0);
    });
}
extern "sysv64" fn un_request(c: usize, s: Sel, id: Id, content: Id, trigger: Id) -> Id {
    let o = fresh(c, s);
    set_prop(o, "identifier", id);
    set_prop(o, "content", content);
    set_prop(o, "trigger", trigger);
    o
}
extern "sysv64" fn give_empty(_o: Id, _s: Sel, b: usize) {
    let b = copy_block(b);
    later(move || {
        call1(b, arr(&[]));
    });
}
extern "sysv64" fn loc_format(_c: usize, _s: Sel, k: Id, args: Id) -> Id {
    let t = nsstr(send3(send0(host_class("NSBundle"), sel!("mainBundle")), sel!("localizedStringForKey:value:table:"), k, 0, 0));
    let mut args = array_items(args).into_iter();
    let mut parts = t.split("%@");
    let mut o = parts.next().unwrap_or("").to_string();
    for p in parts {
        o += &args.next().map(nsstr).unwrap_or_default();
        o += p;
    }
    str_ar(&o)
}
/// Autostart entries of the current user.
fn login_key(write: bool) -> Option<winreg::RegKey> {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
    let f = if write { KEY_READ | KEY_WRITE } else { KEY_READ };
    winreg::RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(r"Software\Microsoft\Windows\CurrentVersion\Run", f).ok()
}
fn login_name() -> String {
    format!("Machdock.{}", foundation::info_string("CFBundleIdentifier").unwrap_or_else(foundation::process_name))
}
extern "sysv64" fn sm_status(_o: Id, _s: Sel) -> i64 {
    login_key(false).is_some_and(|k| k.get_value::<String, _>(login_name()).is_ok()) as i64
}
extern "sysv64" fn sm_register(_o: Id, _s: Sel, err: *mut Id) -> i8 {
    if appkit::test_mode() {
        return 1;
    }
    let exe = std::env::current_exe().unwrap_or_default();
    let app = found2::to_win(&foundation::bundle_path());
    let ok = login_key(true).is_some_and(|k| k.set_value(login_name(), &format!("\"{}\" --run \"{}\"", exe.display(), app.display())).is_ok());
    if !ok {
        out(err, make_error("SMAppServiceErrorDomain", 1, "Der Autostart konnte nicht eingerichtet werden."));
    }
    ok as i8
}
extern "sysv64" fn sm_unregister(_o: Id, _s: Sel, _err: *mut Id) -> i8 {
    if !appkit::test_mode()
        && let Some(k) = login_key(true)
    {
        let _ = k.delete_value(login_name());
    }
    1
}

// ---------------------------------------------------------------- network requests

struct Response {
    status: i64,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}
extern "sysv64" fn rq_url(o: Id, _s: Sel, u: Id) -> Id {
    set_prop(o, "URL", u);
    o
}
extern "sysv64" fn rq_cls(c: usize, s: Sel, u: Id) -> Id {
    rq_url(fresh(c, s), s, u)
}
extern "sysv64" fn rq_set_header(o: Id, _s: Sel, v: Id, k: Id) {
    let mut d = prop(o, "headers");
    if d == 0 {
        d = fresh(host_class("NSMutableDictionary"), 0);
        set_prop(o, "headers", d);
    }
    if v != 0 {
        send2(d, sel!("setObject:forKey:"), v, k);
    }
}
extern "sysv64" fn rq_headers(o: Id, _s: Sel) -> Id {
    prop(o, "headers")
}
extern "sysv64" fn rq_header(o: Id, _s: Sel, k: Id) -> Id {
    send1(prop(o, "headers"), sel!("objectForKey:"), k)
}
extern "sysv64" fn rq_set_headers(o: Id, _s: Sel, d: Id) {
    set_prop(o, "headers", ar(send0(d, sel!("mutableCopy"))))
}
extern "sysv64" fn rq_copy(o: Id, _s: Sel, _z: usize) -> Id {
    let n = create_instance(host_class("NSMutableURLRequest"), 0);
    for k in ["URL", "headers", "HTTPMethod", "HTTPBody", "timeoutInterval"] {
        set_prop(n, k, prop(o, k));
    }
    n
}
fn fetch(url: &str, method: &str, headers: &[(String, String)], body: Vec<u8>) -> Result<Response, String> {
    use std::io::Read;
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("Nicht unterstützte Adresse".into());
    }
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(60))).http_status_as_error(false).build().into();
    let mut b = ureq::http::Request::builder().method(method).uri(url);
    for (k, v) in headers {
        b = b.header(k, v);
    }
    let mut r = agent.run(b.body(body).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let headers = r.headers().iter().map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").to_string())).collect();
    let status = r.status().as_u16() as i64;
    let mut d = Vec::new();
    r.body_mut().as_reader().take(512 << 20).read_to_end(&mut d).map_err(|e| e.to_string())?;
    Ok(Response { status, headers, body: d })
}
extern "sysv64" fn se_with(c: usize, _s: Sel, conf: Id) -> Id {
    let o = fresh(c, 0);
    set_prop(o, "configuration", conf);
    o
}
extern "sysv64" fn se_with3(c: usize, _s: Sel, conf: Id, d: Id, _q: Id) -> Id {
    let o = se_with(c, 0, conf);
    set_prop(o, "delegate", d);
    o
}
fn new_task(sess: Id, req: Id, block: usize, kind: &'static str) -> Id {
    let t = make(kind);
    set_prop(t, "session", sess);
    set_prop(t, "originalRequest", req);
    set_prop(t, "currentRequest", req);
    set_prop(t, "block", copy_block(block));
    t
}
fn request_for(u: Id) -> Id {
    rq_cls(host_class("NSURLRequest"), 0, u)
}
extern "sysv64" fn se_data_req(o: Id, _s: Sel, r: Id, b: usize) -> Id {
    new_task(o, r, b, "NSURLSessionDataTask")
}
extern "sysv64" fn se_data_url(o: Id, _s: Sel, u: Id, b: usize) -> Id {
    new_task(o, request_for(u), b, "NSURLSessionDataTask")
}
extern "sysv64" fn se_data_req1(o: Id, _s: Sel, r: Id) -> Id {
    new_task(o, r, 0, "NSURLSessionDataTask")
}
extern "sysv64" fn se_data_url1(o: Id, _s: Sel, u: Id) -> Id {
    new_task(o, request_for(u), 0, "NSURLSessionDataTask")
}
extern "sysv64" fn se_dl_req(o: Id, _s: Sel, r: Id, b: usize) -> Id {
    new_task(o, r, b, "NSURLSessionDownloadTask")
}
extern "sysv64" fn se_dl_url(o: Id, _s: Sel, u: Id, b: usize) -> Id {
    new_task(o, request_for(u), b, "NSURLSessionDownloadTask")
}
extern "sysv64" fn tk_cancel(o: Id, _s: Sel) {
    set_prop(o, "cancelled", int(1));
}
extern "sysv64" fn tk_resume(t: Id, _s: Sel) {
    if prop(t, "started") != 0 {
        return;
    }
    set_prop(t, "started", int(1));
    retain(t);
    let req = prop(t, "originalRequest");
    let url = nsstr(send0(send0(req, sel!("URL")), sel!("absoluteString")));
    let method = match nsstr(send0(req, sel!("HTTPMethod"))) {
        m if m.is_empty() => "GET".into(),
        m => m,
    };
    let body = data_bytes(send0(req, sel!("HTTPBody")));
    let headers: Vec<(String, String)> = dict_entries(send0(req, sel!("allHTTPHeaderFields"))).into_iter().map(|(k, v)| (nsstr(k), nsstr(v))).collect();
    std::thread::spawn(move || {
        let r = fetch(&url, &method, &headers, body);
        later(move || task_done(t, &url, r));
    });
}
fn task_done(t: Id, url: &str, r: Result<Response, String>) {
    let block = prop(t, "block");
    let sess = prop(t, "session");
    let d = prop(sess, "delegate");
    let cancelled = prop(t, "cancelled") != 0;
    let dl = is_kind(t, "NSURLSessionDownloadTask");
    let r = if cancelled { Err("abgebrochen".into()) } else { r };
    let err = match &r {
        Ok(_) => 0,
        Err(e) => make_error("NSURLErrorDomain", if cancelled { -999 } else { -1004 }, e),
    };
    let (mut data, mut resp, mut file) = (0, 0, 0);
    if let Ok(r) = r {
        resp = make("NSHTTPURLResponse");
        set_prop(resp, "URL", send1(host_class("NSURL"), sel!("URLWithString:"), str_ar(url)));
        set_prop(resp, "statusCode", int(r.status));
        let h: Vec<(Id, Id)> = r.headers.iter().map(|(k, v)| (str_ar(k), str_ar(v))).collect();
        set_prop(resp, "allHeaderFields", ar(new_dict(&h)));
        set_prop(resp, "expectedContentLength", int(r.body.len() as i64));
        set_prop(t, "response", resp);
        if dl {
            let p = std::env::temp_dir().join(format!("machdock-{:x}-{t:x}.tmp", std::process::id()));
            if std::fs::write(&p, &r.body).is_ok() {
                file = send1(host_class("NSURL"), sel!("fileURLWithPath:"), str_ar(&found2::to_guest(&p)));
            }
        } else {
            data = data_ar(r.body);
        }
    }
    let tell = |s: Sel, x: Id| {
        if responds(d, s) {
            send3(d, s, sess, t, x);
        }
    };
    if block != 0 {
        call3(block, if dl { file } else { data }, resp, err);
    } else if d != 0 {
        if data != 0 {
            tell(sel!("URLSession:dataTask:didReceiveData:"), data);
        }
        if file != 0 {
            tell(sel!("URLSession:downloadTask:didFinishDownloadingToURL:"), file);
        }
        tell(sel!("URLSession:task:didCompleteWithError:"), err);
    }
    release(t);
}
extern "sysv64" fn rs_header(o: Id, _s: Sel, k: Id) -> Id {
    let k = nsstr(k).to_lowercase();
    dict_entries(prop(o, "allHeaderFields")).into_iter().find(|e| nsstr(e.0).to_lowercase() == k).map_or(0, |e| e.1)
}

// ---------------------------------------------------------------- NSURLComponents

extern "sysv64" fn uc_string(c: usize, _s: Sel, s: Id) -> Id {
    ar(uc_init(send0(c, sel!("alloc")), 0, s))
}
extern "sysv64" fn uc_url(c: usize, _s: Sel, u: Id, _r: u64) -> Id {
    uc_string(c, 0, send0(u, sel!("absoluteString")))
}
extern "sysv64" fn uc_init_url(o: Id, _s: Sel, u: Id, _r: u64) -> Id {
    uc_init(o, 0, send0(u, sel!("absoluteString")))
}
fn unpct(s: &str) -> String {
    let b = s.as_bytes();
    let (mut v, mut i) = (Vec::new(), 0);
    while i < b.len() {
        match (b[i], s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(x)) => {
                v.push(x);
                i += 3;
            }
            (c, _) => {
                v.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&v).into_owned()
}
fn pct(s: &str, extra: &str) -> String {
    let ok = |b: u8| b.is_ascii_alphanumeric() || b"-._~".contains(&b) || extra.as_bytes().contains(&b);
    s.bytes().map(|b| if ok(b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
extern "sysv64" fn uc_init(o: Id, _s: Sel, s: Id) -> Id {
    let t = nsstr(s);
    let mut rest = t.as_str();
    if let Some((a, f)) = rest.split_once('#') {
        rest = a;
        set_prop(o, "fragment", str_ar(&unpct(f)));
    }
    if let Some((a, q)) = rest.split_once('?') {
        rest = a;
        set_prop(o, "percentEncodedQuery", str_ar(q));
    }
    if let Some((a, r)) = rest.split_once(':').filter(|(a, _)| !a.contains('/') && !a.is_empty()) {
        set_prop(o, "scheme", str_ar(a));
        rest = r;
    }
    if let Some(r) = rest.strip_prefix("//") {
        let (auth, p) = r.split_at(r.find('/').unwrap_or(r.len()));
        let host = auth.rsplit_once('@').map_or(auth, |x| x.1);
        match host.rsplit_once(':').and_then(|(h, p)| Some((h, p.parse::<i64>().ok()?))) {
            Some((h, p)) => {
                set_prop(o, "host", str_ar(h));
                set_prop(o, "port", int(p));
            }
            None => set_prop(o, "host", str_ar(host)),
        }
        rest = p;
    }
    set_prop(o, "path", str_ar(&unpct(rest)));
    o
}
fn uc_text(o: Id) -> String {
    let p = |k: &str| nsstr(prop(o, k));
    let mut t = String::new();
    if prop(o, "scheme") != 0 {
        t += &format!("{}:", p("scheme"));
    }
    if prop(o, "host") != 0 {
        t += &format!("//{}", p("host"));
        if let Some(n) = num_of(prop(o, "port")) {
            t += &format!(":{}", n.i());
        }
    }
    t += &pct(&p("path"), "/:@!$&'()*+,;=");
    if prop(o, "percentEncodedQuery") != 0 {
        t += &format!("?{}", p("percentEncodedQuery"));
    }
    if prop(o, "fragment") != 0 {
        t += &format!("#{}", pct(&p("fragment"), "/?:@!$&'()*+,;="));
    }
    t
}
extern "sysv64" fn uc_out_url(o: Id, _s: Sel) -> Id {
    send1(host_class("NSURL"), sel!("URLWithString:"), str_ar(&uc_text(o)))
}
extern "sysv64" fn uc_out_string(o: Id, _s: Sel) -> Id {
    str_ar(&uc_text(o))
}
extern "sysv64" fn uc_query(o: Id, _s: Sel) -> Id {
    match prop(o, "percentEncodedQuery") {
        0 => 0,
        q => str_ar(&unpct(&nsstr(q))),
    }
}
extern "sysv64" fn uc_set_query(o: Id, _s: Sel, q: Id) {
    set_prop(o, "percentEncodedQuery", if q == 0 { 0 } else { str_ar(&pct(&nsstr(q), "/?:@!$&'()*+,;=")) })
}
extern "sysv64" fn uc_items(o: Id, _s: Sel) -> Id {
    let q = prop(o, "percentEncodedQuery");
    if q == 0 {
        return 0;
    }
    let item = |p: &str| {
        let (k, v) = p.split_once('=').map_or((p, None), |(k, v)| (k, Some(v)));
        qi_make(host_class("NSURLQueryItem"), 0, str_ar(&unpct(k)), v.map_or(0, |v| str_ar(&unpct(v))))
    };
    let v: Vec<Id> = nsstr(q).split('&').map(item).collect();
    arr(&v)
}
extern "sysv64" fn uc_set_items(o: Id, _s: Sel, l: Id) {
    if l == 0 {
        return set_prop(o, "percentEncodedQuery", 0);
    }
    let text = |i: Id| {
        let k = pct(&nsstr(prop(i, "name")), "");
        if prop(i, "value") == 0 { k } else { format!("{k}={}", pct(&nsstr(prop(i, "value")), "/?:@!$'()*,")) }
    };
    let v: Vec<String> = array_items(l).into_iter().map(text).collect();
    set_prop(o, "percentEncodedQuery", str_ar(&v.join("&")));
}
extern "sysv64" fn qi_make(c: usize, _s: Sel, n: Id, v: Id) -> Id {
    ar(qi_init(send0(c, sel!("alloc")), 0, n, v))
}
extern "sysv64" fn qi_init(o: Id, _s: Sel, n: Id, v: Id) -> Id {
    set_prop(o, "name", n);
    set_prop(o, "value", v);
    o
}

// ---------------------------------------------------------------- formatters

fn bytes_text(n: i64, binary: bool) -> String {
    const U: [&str; 6] = ["Byte", "KB", "MB", "GB", "TB", "PB"];
    let step = if binary { 1024.0 } else { 1000.0 };
    let (mut x, mut i) = (n as f64, 0);
    while x.abs() >= step && i < 5 {
        x /= step;
        i += 1;
    }
    let s = match i {
        0 => format!("{n}"),
        1 => format!("{x:.0}"),
        2 => format!("{x:.1}"),
        _ => format!("{x:.2}"),
    };
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').replace('.', ",") } else { s };
    format!("{s} {}", U[i])
}
extern "sysv64" fn bf_string(_o: Id, _s: Sel, n: i64) -> Id {
    str_ar(&bytes_text(n, false))
}
extern "sysv64" fn bf_style(_c: usize, _s: Sel, n: i64, style: i64) -> Id {
    str_ar(&bytes_text(n, style == 1 || style == 3))
}
/// Units (NSCalendarUnit bit, seconds, names) a time span is split into.
const UNITS: [(i64, i64, &str, &str, &str, &str); 4] = [
    (16, 86400, "Tag", "Tage", "Tg.", "d"),
    (32, 3600, "Stunde", "Stunden", "Std.", "h"),
    (64, 60, "Minute", "Minuten", "Min.", "m"),
    (128, 1, "Sekunde", "Sekunden", "Sek.", "s"),
];
fn span_text(o: Id, secs: f64) -> String {
    let p = |k: &str| num_of(prop(o, k)).map_or(0, |n| n.i());
    let units = if p("allowedUnits") == 0 { 0xE0 } else { p("allowedUnits") };
    let style = p("unitsStyle");
    let mut s = secs.max(0.0).round() as i64;
    let mut v: Vec<String> = Vec::new();
    for (bit, n, sg, pl, short, ab) in UNITS {
        if units & bit == 0 {
            continue;
        }
        let x = s / n;
        s %= n;
        match style {
            0 if x > 0 || !v.is_empty() || n <= 60 => v.push(if v.is_empty() { format!("{x}") } else { format!("{x:02}") }),
            0 => {}
            _ if x == 0 => {}
            3 | 4 => v.push(format!("{x} {}", if x == 1 { sg } else { pl })),
            2 => v.push(format!("{x} {short}")),
            _ => v.push(format!("{x}{ab}")),
        }
    }
    if v.is_empty() {
        v.push(if style >= 3 { "0 Sekunden".into() } else { "0".into() });
    }
    if p("maximumUnitCount") > 0 {
        v.truncate(p("maximumUnitCount") as usize);
    }
    let t = v.join(if style == 0 { ":" } else if style >= 3 { ", " } else { " " });
    if p("includesTimeRemainingPhrase") != 0 { format!("{t} verbleibend") } else { t }
}
extern "sysv64" fn cf_interval(o: Id, _s: Sel, t: f64) -> Id {
    str_ar(&span_text(o, t))
}
extern "sysv64" fn cf_between(o: Id, _s: Sel, a: Id, b: Id) -> Id {
    let t = |d: Id| num_of(d).map_or(0.0, |n| n.f());
    str_ar(&span_text(o, t(b) - t(a)))
}

// ---------------------------------------------------------------- appearance, colour spaces, sound

extern "sysv64" fn named(c: usize, _s: Sel, n: Id) -> Id {
    let o = fresh(c, 0);
    set_prop(o, "name", n);
    o
}
extern "sysv64" fn ap_current(c: usize, s: Sel) -> Id {
    let o = singleton(c, s);
    if prop(o, "name") == 0 {
        set_prop(o, "name", str_ar("NSAppearanceNameAqua"));
    }
    o
}
extern "sysv64" fn ap_of(_o: Id, s: Sel) -> Id {
    ap_current(host_class("NSAppearance"), s)
}
extern "sysv64" fn ap_best(o: Id, _s: Sel, names: Id) -> Id {
    let mine = nsstr(prop(o, "name"));
    let l: Vec<(Id, String)> = array_items(names).into_iter().map(|n| (n, nsstr(n))).collect();
    let alike = |n: &str| n.contains("Dark") == mine.contains("Dark");
    l.iter().find(|n| n.1 == mine).or_else(|| l.iter().find(|n| alike(&n.1))).map_or(0, |n| n.0)
}
extern "sysv64" fn ap_perform(_o: Id, _s: Sel, b: usize) {
    call0(b)
}
extern "sysv64" fn so_play(_o: Id, _s: Sel) -> i8 {
    if !appkit::test_mode() {
        // SAFETY: plain call.
        unsafe { windows_sys::Win32::System::Diagnostics::Debug::MessageBeep(0) };
    }
    1
}

// ---------------------------------------------------------------- assertions

extern "sysv64" fn as_method(_o: Id, _s: Sel, sel: Sel, who: Id, file: Id, line: i64, what: Id) {
    eprintln!("[macrt] Assertion in -[{} {}], {}:{line}: {}", class_name(class_of(who)), sel_name(sel), nsstr(file), describe(what));
}
extern "sysv64" fn as_function(_o: Id, _s: Sel, f: Id, file: Id, line: i64, what: Id) {
    eprintln!("[macrt] Assertion in {}, {}:{line}: {}", nsstr(f), nsstr(file), describe(what));
}

// ---------------------------------------------------------------- applications and files

extern "sysv64" fn ws_open_app(_o: Id, _s: Sel, _u: Id, _c: Id, b: usize) {
    let b = copy_block(b);
    later(move || {
        call2(b, 0, make_error("NSCocoaErrorDomain", 4, "Dieses Programm gibt es unter Windows nicht."));
    });
}
extern "sysv64" fn ws_reveal(_o: Id, _s: Sel, urls: Id) {
    for u in array_items(urls) {
        let p = found2::to_win(&nsstr(send0(u, sel!("path"))));
        if appkit::test_mode() {
            eprintln!("[reveal] {}", p.display());
        } else if p.exists() {
            let _ = std::process::Command::new("explorer.exe").arg("/select,").arg(&p).spawn();
        }
    }
}

// ---------------------------------------------------------------- blocks for notification observers

extern "sysv64" fn nc_block(o: Id, _s: Sel, name: Id, obj: Id, _queue: Id, b: usize) -> Id {
    let t = create_instance(host_class("WMBlockObserver"), 0);
    put(t, "block", copy_block(b));
    let s = sel!("addObserver:selector:name:object:");
    let ir = resolve_send(o, s, class_of(o));
    // SAFETY: the method's documented signature.
    let f: extern "sysv64" fn(Id, Sel, Id, Sel, Id, Id) = unsafe { std::mem::transmute(ir.imp) };
    f(ir.recv, s, t, sel!("wmNote:"), name, obj);
    t
}
extern "sysv64" fn bo_note(o: Id, _s: Sel, n: Id) {
    call1(get(o, "block"), n);
}

// ---------------------------------------------------------------- NSTask

/// Number of things that want the computer to stay awake.
static AWAKE: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
pub fn keep_awake(d: i32) {
    use windows_sys::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
    let n = AWAKE.fetch_add(d, Ordering::SeqCst) + d;
    // The state belongs to the calling thread; the main thread lives as long as the program.
    later(move || {
        // SAFETY: plain call.
        unsafe { SetThreadExecutionState(if n > 0 { ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED } else { ES_CONTINUOUS }) };
        if appkit::test_mode() {
            eprintln!("[awake] {n}");
        }
    });
}
/// `/usr/bin/caffeinate [-t seconds]`, the Mac's keep-awake tool. True if the task is that tool.
fn caffeinate(o: Id) -> bool {
    let p = match prop(o, "launchPath") {
        0 => nsstr(send0(prop(o, "executableURL"), sel!("path"))),
        p => nsstr(p),
    };
    if !p.ends_with("/caffeinate") {
        return false;
    }
    set_prop(o, "running", int(1));
    keep_awake(1);
    let a: Vec<String> = array_items(prop(o, "arguments")).into_iter().map(nsstr).collect();
    if let Some(t) = a.iter().position(|x| x == "-t").and_then(|i| a.get(i + 1)?.parse::<u64>().ok()) {
        retain(o);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(t));
            later(move || {
                task_end(o);
                release(o);
            });
        });
    }
    true
}
fn task_end(o: Id) {
    if num_of(prop(o, "running")).is_none_or(|n| n.i() == 0) {
        return;
    }
    set_prop(o, "running", int(0));
    keep_awake(-1);
    retain(o);
    later(move || {
        call1(prop(o, "terminationHandler"), o);
        release(o);
    });
}
extern "sysv64" fn ta_launch(o: Id, _s: Sel, err: *mut Id) -> i8 {
    if caffeinate(o) {
        return 1;
    }
    set_prop(o, "failed", int(1));
    out(err, make_error("NSPOSIXErrorDomain", 2, "Andere Mac-Programme können unter Machdock nicht gestartet werden."));
    0
}
extern "sysv64" fn ta_launch0(o: Id, s: Sel) {
    ta_launch(o, s, std::ptr::null_mut());
}
extern "sysv64" fn ta_make(c: usize, s: Sel, path: Id, args: Id) -> Id {
    let t = fresh(c, s);
    set_prop(t, "launchPath", path);
    set_prop(t, "arguments", args);
    ta_launch0(t, s);
    t
}
extern "sysv64" fn ta_make_url(c: usize, s: Sel, url: Id, args: Id, err: *mut Id, b: usize) -> Id {
    let t = fresh(c, s);
    set_prop(t, "executableURL", url);
    set_prop(t, "arguments", args);
    ta_set_handler(t, s, b);
    if ta_launch(t, s, err) != 0 { t } else { 0 }
}
extern "sysv64" fn ta_stop(o: Id, _s: Sel) {
    task_end(o)
}
extern "sysv64" fn ta_status(o: Id, _s: Sel) -> i32 {
    if prop(o, "failed") != 0 { 127 } else { 0 }
}
extern "sysv64" fn ta_set_handler(o: Id, _s: Sel, b: usize) {
    set_prop(o, "terminationHandler", copy_block(b))
}

// ---------------------------------------------------------------- Sparkle (updates Mac apps in place)

extern "sysv64" fn sp_updater(o: Id, _s: Sel) -> Id {
    if !is_kind(o, "SPUStandardUpdaterController") {
        return o;
    }
    if prop(o, "updater") == 0 {
        set_prop(o, "updater", make("SPUUpdater"));
    }
    prop(o, "updater")
}
extern "sysv64" fn sp_check(_o: Id, _s: Sel) {
    appkit::more::balloon("Keine Updates über Machdock", "Neue Versionen dieser Mac-App bitte als DMG laden und in Machdock öffnen.");
}

// ---------------------------------------------------------------- tables

pub fn extend(defs: &mut Vec<ClassDef>) {
    macro_rules! cls {
        ($name:literal : $sup:literal, class { $($($c:literal)|+ => $cf:expr),* $(,)? } inst { $($($i:literal)|+ => $if:expr),* $(,)? }) => {
            appkit::more::add(
                defs, $name, $sup,
                &[$($(($c, crate::macrt::arm::sig::note(file!(), stringify!($cf), $cf as *const () as usize))),+),*] as &[(&'static str, usize)],
                &[$($(($i, crate::macrt::arm::sig::note(file!(), stringify!($if), $if as *const () as usize))),+),*] as &[(&'static str, usize)],
            );
        };
    }
    cls!("NSBlock": "NSObject", class {} inst { "copyWithZone:" | "copy" => bl_copy });
    cls!("NSValue": "NSObject", class {
        "valueWithRect:" => v_rect, "valueWithPoint:" => v_point, "valueWithSize:" => v_size, "valueWithRange:" => v_range,
        "valueWithPointer:" | "valueWithNonretainedObject:" => v_ptr, "valueWithBytes:objCType:" | "value:withObjCType:" => v_bytes,
    } inst {
        "initWithBytes:objCType:" => v_init_bytes, "rectValue" => v_get_rect, "pointValue" | "sizeValue" => v_get_point, "rangeValue" => v_get_range,
        "pointerValue" | "nonretainedObjectValue" => v_get_ptr, "getValue:" => v_get, "getValue:size:" => v_get_sized, "objCType" => v_type,
        "isEqual:" | "isEqualToValue:" => v_equal, "hash" => v_hash, "copyWithZone:" => copy_me,
    });
    cls!("NSNumber": "NSObject", class {} inst { "objCType" => v_type });
    cls!("NSValueTransformer": "NSObject", class {
        "valueTransformerForName:" => vt_named, "setValueTransformer:forName:" => vt_register, "allowsReverseTransformation" => one,
    } inst { "transformedValue:" => vt_value, "reverseTransformedValue:" => vt_value });
    cls!("NSPredicate": "NSObject", class {
        "predicateWithFormat:" => asm::t_predicate, "predicateWithFormat:argumentArray:" => pr_args, "predicateWithBlock:" => pr_block,
        "predicateWithValue:" => pr_value,
    } inst { "evaluateWithObject:" | "evaluateWithObject:substitutionVariables:" => pr_eval, "copyWithZone:" => copy_me });
    cls!("NSArray": "NSObject", class {} inst { "filteredArrayUsingPredicate:" => a_filtered, "sortedArrayUsingDescriptors:" => a_sorted });
    cls!("NSSet": "NSObject", class {} inst { "filteredSetUsingPredicate:" => a_filtered, "sortedArrayUsingDescriptors:" => a_sorted });
    cls!("NSSortDescriptor": "NSObject", class {
        "sortDescriptorWithKey:ascending:" => sd_make, "sortDescriptorWithKey:ascending:selector:" => sd_make_sel,
    } inst {
        "initWithKey:ascending:" => sd_init2, "initWithKey:ascending:selector:" => sd_init, "key" => p_get, "ascending" => b_get, "copyWithZone:" => copy_me,
    });
    cls!("NSCache": "NSObject", class {} inst {
        "objectForKey:" => ca_get, "setObject:forKey:" => ca_set, "setObject:forKey:cost:" => ca_set_cost, "removeObjectForKey:" => ca_remove,
        "removeAllObjects" => ca_clear,
    });
    cls!("NSMapTable": "NSObject", class {
        "strongToStrongObjectsMapTable" | "strongToWeakObjectsMapTable" | "weakToStrongObjectsMapTable" | "weakToWeakObjectsMapTable"
            | "mapTableWithKeyOptions:valueOptions:" => fresh,
    } inst {
        "initWithKeyOptions:valueOptions:capacity:" => me, "objectForKey:" => ca_get, "setObject:forKey:" => ca_set, "removeObjectForKey:" => ca_remove,
        "removeAllObjects" => ca_clear, "count" => ca_count, "keyEnumerator" => ca_keys, "objectEnumerator" => ca_objects,
    });
    macro_rules! pasteboard {
        ($name:literal) => {
            cls!($name: "NSObject", class { "generalPasteboard" => singleton, "pasteboardWithName:" => pb_named, "pasteboardWithUniqueName" => fresh } inst {
                "changeCount" => pb_count, "clearContents" => pb_clear, "declareTypes:owner:" => pb_declare, "setString:forType:" => pb_set_string,
                "setData:forType:" => pb_set_data, "stringForType:" => pb_string, "dataForType:" => pb_data, "types" => pb_types,
                "availableTypeFromArray:" => pb_available, "writeObjects:" => pb_write, "readObjectsForClasses:options:" => pb_read,
                "pasteboardItems" => pb_item_list,
            });
        };
    }
    pasteboard!("NSPasteboard");
    pasteboard!("NSPasteboardItem");
    cls!("UNUserNotificationCenter": "NSObject", class { "currentNotificationCenter" => singleton } inst {
        "requestAuthorizationWithOptions:completionHandler:" => un_ask, "getNotificationSettingsWithCompletionHandler:" => un_settings,
        "addNotificationRequest:withCompletionHandler:" => un_add, "setDelegate:" => p_set, "delegate" => p_get, "setNotificationCategories:" => zero,
        "removeAllDeliveredNotifications" | "removeAllPendingNotificationRequests" | "removeDeliveredNotificationsWithIdentifiers:"
            | "removePendingNotificationRequestsWithIdentifiers:" => zero,
        "getDeliveredNotificationsWithCompletionHandler:" | "getPendingNotificationRequestsWithCompletionHandler:" => give_empty,
    });
    cls!("UNNotificationSettings": "NSObject", class {} inst {
        "authorizationStatus" | "alertSetting" | "soundSetting" | "badgeSetting" | "alertStyle" => two,
    });
    cls!("UNNotificationRequest": "NSObject", class { "requestWithIdentifier:content:trigger:" => un_request } inst {
        "identifier" | "content" | "trigger" => p_get,
    });
    cls!("NSString": "NSObject", class { "localizedUserNotificationStringForKey:arguments:" => loc_format } inst {});
    props(defs, "UNNotificationContent", "NSObject", &[("title subtitle body sound badge userInfo categoryIdentifier threadIdentifier attachments", 'o')]);
    cls!("UNMutableNotificationContent": "UNNotificationContent", class {} inst {});
    cls!("SMAppService": "NSObject", class {
        "mainAppService" => singleton, "loginItemServiceWithIdentifier:" | "agentServiceWithPlistName:" => fresh, "openSystemSettingsLoginItems" => zero,
    } inst { "status" => sm_status, "registerAndReturnError:" => sm_register, "unregisterAndReturnError:" => sm_unregister });

    props(defs, "NSURLRequest", "NSObject", &[("URL HTTPMethod HTTPBody", 'o'), ("timeoutInterval", 'f'), ("cachePolicy", 'i'), ("HTTPShouldHandleCookies", 'b')]);
    cls!("NSURLRequest": "NSObject", class { "requestWithURL:" | "requestWithURL:cachePolicy:timeoutInterval:" => rq_cls } inst {
        "initWithURL:" | "initWithURL:cachePolicy:timeoutInterval:" => rq_url,
        "setValue:forHTTPHeaderField:" | "addValue:forHTTPHeaderField:" => rq_set_header, "allHTTPHeaderFields" => rq_headers,
        "setAllHTTPHeaderFields:" => rq_set_headers, "valueForHTTPHeaderField:" => rq_header, "copyWithZone:" | "mutableCopyWithZone:" => rq_copy,
    });
    cls!("NSMutableURLRequest": "NSURLRequest", class {} inst {});
    props(defs, "NSURLSessionConfiguration", "NSObject", &[("timeoutIntervalForRequest timeoutIntervalForResource", 'f'), ("requestCachePolicy", 'i'), ("URLCache HTTPAdditionalHeaders", 'o')]);
    cls!("NSURLSessionConfiguration": "NSObject", class {
        "defaultSessionConfiguration" | "ephemeralSessionConfiguration" | "backgroundSessionConfigurationWithIdentifier:" => fresh,
    } inst {});
    cls!("NSURLSession": "NSObject", class {
        "sharedSession" => singleton, "sessionWithConfiguration:" => se_with, "sessionWithConfiguration:delegate:delegateQueue:" => se_with3,
    } inst {
        "configuration" | "delegate" => p_get, "dataTaskWithRequest:completionHandler:" => se_data_req, "dataTaskWithURL:completionHandler:" => se_data_url,
        "dataTaskWithRequest:" => se_data_req1, "dataTaskWithURL:" => se_data_url1, "downloadTaskWithRequest:completionHandler:" => se_dl_req,
        "downloadTaskWithURL:completionHandler:" => se_dl_url, "invalidateAndCancel" | "finishTasksAndInvalidate" => zero,
    });
    props(defs, "NSURLSessionTask", "NSObject", &[("taskDescription originalRequest currentRequest response error", 'o')]);
    cls!("NSURLSessionTask": "NSObject", class {} inst {
        "resume" => tk_resume, "cancel" => tk_cancel, "suspend" | "state" => zero, "taskIdentifier" => me,
    });
    cls!("NSURLSessionDataTask": "NSURLSessionTask", class {} inst {});
    cls!("NSURLSessionDownloadTask": "NSURLSessionTask", class {} inst {});
    props(defs, "NSURLResponse", "NSObject", &[("URL MIMEType suggestedFilename textEncodingName", 'o'), ("expectedContentLength", 'i')]);
    cls!("NSHTTPURLResponse": "NSURLResponse", class {} inst { "statusCode" => i_get, "allHeaderFields" => p_get, "valueForHTTPHeaderField:" => rs_header });
    props(defs, "NSURLComponents", "NSObject", &[("scheme host port path fragment percentEncodedQuery user password", 'o')]);
    cls!("NSURLComponents": "NSObject", class { "componentsWithString:" => uc_string, "componentsWithURL:resolvingAgainstBaseURL:" => uc_url } inst {
        "initWithString:" => uc_init, "initWithURL:resolvingAgainstBaseURL:" => uc_init_url, "URL" => uc_out_url, "string" => uc_out_string,
        "query" => uc_query, "setQuery:" => uc_set_query, "queryItems" => uc_items, "setQueryItems:" => uc_set_items, "copyWithZone:" => copy_me,
    });
    cls!("NSURLQueryItem": "NSObject", class { "queryItemWithName:value:" => qi_make } inst { "initWithName:value:" => qi_init, "name" | "value" => p_get });

    cls!("NSByteCountFormatter": "NSFormatter", class { "stringFromByteCount:countStyle:" => bf_style } inst { "stringFromByteCount:" => bf_string });
    props(defs, "NSDateComponentsFormatter", "NSFormatter", &[
        ("allowedUnits unitsStyle maximumUnitCount zeroFormattingBehavior", 'i'),
        ("includesTimeRemainingPhrase includesApproximationPhrase", 'b'),
        ("calendar", 'o'),
    ]);
    cls!("NSDateComponentsFormatter": "NSFormatter", class {} inst { "stringFromTimeInterval:" => cf_interval, "stringFromDate:toDate:" => cf_between });
    cls!("NSAppearance": "NSObject", class {
        "appearanceNamed:" => named, "currentAppearance" | "currentDrawingAppearance" => ap_current, "setCurrentAppearance:" => zero,
    } inst {
        "name" => p_get, "bestMatchFromAppearancesWithNames:" => ap_best, "performAsCurrentDrawingAppearance:" => ap_perform, "allowsVibrancy" => zero,
    });
    for c in ["NSApplication", "NSView", "NSWindow"] {
        appkit::more::add(defs, c, "NSResponder", &[], &[("effectiveAppearance", crate::macrt::arm::sig::note(file!(), stringify!(ap_of), ap_of as *const () as usize))]);
    }
    cls!("NSColorSpace": "NSObject", class {
        "sRGBColorSpace" | "deviceRGBColorSpace" | "genericRGBColorSpace" | "displayP3ColorSpace" | "extendedSRGBColorSpace" | "genericGrayColorSpace"
            | "deviceGrayColorSpace" => singleton,
    } inst { "colorSpaceModel" => one });
    cls!("NSSound": "NSObject", class { "soundNamed:" => named } inst {
        "play" => so_play, "stop" | "pause" => one, "isPlaying" => zero, "name" => p_get,
        "initWithContentsOfURL:byReference:" | "initWithContentsOfFile:byReference:" => me,
    });
    cls!("NSAppleEventManager": "NSObject", class { "sharedAppleEventManager" => singleton } inst {
        "setEventHandler:andSelector:forEventClass:andEventID:" | "removeEventHandlerForEventClass:andEventID:" | "currentAppleEvent" => zero,
    });
    cls!("NSAssertionHandler": "NSObject", class { "currentHandler" => singleton } inst {
        "handleFailureInMethod:object:file:lineNumber:description:" => as_method, "handleFailureInFunction:file:lineNumber:description:" => as_function,
    });
    props(defs, "NSWorkspaceOpenConfiguration", "NSObject", &[
        ("arguments environment", 'o'),
        ("activates hides createsNewApplicationInstance addsToRecentItems promptsUserIfNeeded", 'b'),
    ]);
    cls!("NSWorkspaceOpenConfiguration": "NSObject", class { "configuration" => fresh } inst {});
    cls!("NSWorkspace": "NSObject", class {} inst {
        "openApplicationAtURL:configuration:completionHandler:" => ws_open_app, "activateFileViewerSelectingURLs:" => ws_reveal,
        "URLForApplicationWithBundleIdentifier:" | "accessibilityDisplayShouldReduceMotion" | "accessibilityDisplayShouldReduceTransparency"
            | "accessibilityDisplayShouldIncreaseContrast" => zero,
    });
    cls!("WMBlockObserver": "NSObject", class {} inst { "wmNote:" => bo_note });
    cls!("NSNotificationCenter": "NSObject", class {} inst { "addObserverForName:object:queue:usingBlock:" => nc_block });
    props(defs, "NSShadow", "NSObject", &[("shadowColor", 'o'), ("shadowBlurRadius", 'f'), ("shadowOffset", 's')]);
    cls!("NSShadow": "NSObject", class {} inst { "set" => zero, "copyWithZone:" => copy_me });
    props(defs, "NSTask", "NSObject", &[
        ("launchPath executableURL arguments standardOutput standardError standardInput currentDirectoryURL currentDirectoryPath environment", 'o'),
        ("qualityOfService", 'i'),
    ]);
    cls!("NSTask": "NSObject", class {
        "launchedTaskWithLaunchPath:arguments:" => ta_make, "launchedTaskWithExecutableURL:arguments:error:terminationHandler:" => ta_make_url,
    } inst {
        "launchAndReturnError:" => ta_launch, "launch" => ta_launch0, "terminate" | "interrupt" => ta_stop, "isRunning" => b_get,
        "terminationStatus" => ta_status, "setTerminationHandler:" => ta_set_handler, "terminationHandler" => p_get,
        "processIdentifier" | "terminationReason" => one,
    });
    cls!("NSTrackingArea": "NSObject", class {} inst { "initWithRect:options:owner:userInfo:" => me });
    cls!("OS_os_log": "OS_object", class {} inst {});
    cls!("TISInputSource": "NSObject", class {} inst {});
    cls!("CFRunLoopSource": "NSObject", class {} inst {});
    cls!("NSSearchField": "NSTextField", class {} inst { "recentSearches" => no_items });
    cls!("NSSwitch": "NSButton", class {} inst {});
    for c in ["SUUpdater", "SPUUpdater", "SPUStandardUpdaterController", "SPUStandardUserDriver"] {
        props(defs, c, "NSObject", &[
            ("automaticallyChecksForUpdates automaticallyDownloadsUpdates sendsSystemProfile canCheckForUpdates sessionInProgress", 'b'),
            ("feedURL delegate lastUpdateCheckDate userDriver", 'o'),
        ]);
    }
    macro_rules! sparkle {
        ($($name:literal)*) => { $(
            cls!($name: "NSObject", class { "sharedUpdater" => singleton, "updaterForBundle:" => fresh } inst {
                "initWithStartingUpdater:updaterDelegate:userDriverDelegate:" | "initWithUpdaterDelegate:userDriverDelegate:"
                    | "initWithHostBundle:applicationBundle:userDriver:delegate:" | "initWithHostBundle:delegate:" => me,
                "startUpdater" | "startUpdater:" => one, "checkForUpdates" | "checkForUpdates:" => sp_check, "checkForUpdatesInBackground" => zero,
                "updater" => sp_updater, "updateCheckInterval" => fzero,
            });
        )* };
    }
    sparkle!("SUUpdater" "SPUUpdater" "SPUStandardUpdaterController" "SPUStandardUserDriver");
}
