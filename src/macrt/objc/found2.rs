//! Second Foundation part: files, URLs, data, errors, sets, regular expressions,
//! character sets, dates, locks and operation queues (what Swift programs use).

use super::foundation::*;
use super::*;
use std::any::Any;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const NSNOTFOUND: u64 = i64::MAX as u64;

// ---------------------------------------------------------------- helpers

pub fn set_any<T: Any + Send>(o: Id, v: T) {
    rt(|r| r.payload.insert(o, Payload::Any(Box::new(v))));
}
pub fn any<T: Any + Send, R>(o: Id, f: impl FnOnce(&mut T) -> R) -> Option<R> {
    rt(|r| match r.payload.get_mut(&o) {
        Some(Payload::Any(b)) => b.downcast_mut::<T>().map(f),
        _ => None,
    })
}
fn obj<T: Any + Send>(cls: &str, v: T) -> Id {
    let o = create_instance(host_class(cls), 0);
    set_any(o, v);
    ar(o)
}
/// Named slot holding a retained object.
pub fn put(o: Id, key: &'static str, v: Id) {
    retain(v);
    let old = rt(|r| {
        let k = (o, sel_intern(key.as_bytes()));
        if v == 0 { r.assoc.remove(&k) } else { r.assoc.insert(k, v) }
    });
    release(old.unwrap_or(0));
}
pub fn get(o: Id, key: &'static str) -> Id {
    let k = sel_intern(key.as_bytes());
    rt(|r| r.assoc.get(&(o, k)).copied()).unwrap_or(0)
}
pub fn shared(key: &'static str, make: impl FnOnce() -> Id) -> Id {
    if let Some(p) = rt(|r| r.singletons.get(key).copied()) {
        return p;
    }
    let o = make();
    rt(|r| {
        r.rc.remove(&o);
        r.singletons.insert(key, o)
    });
    o
}
/// SAFETY-relevant: writes an optional out-parameter of the guest.
fn out<T>(p: *mut T, v: T) {
    if !p.is_null() {
        // SAFETY: guest out-pointer.
        unsafe { p.write_unaligned(v) }
    }
}
fn null_obj() -> Id {
    send0(host_class("NSNull"), sel!("null"))
}
fn arr(v: &[Id]) -> Id {
    ar(new_array(v))
}
fn strs<S: AsRef<str>>(v: impl IntoIterator<Item = S>) -> Id {
    let v: Vec<Id> = v.into_iter().map(|s| str_ar(s.as_ref())).collect();
    arr(&v)
}

/// Windows path for a guest path.
pub fn to_win(p: &str) -> PathBuf {
    PathBuf::from(shims::map_path(p))
}
/// Guest path (`/C:/…`) for a Windows path.
pub fn to_guest(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let s = s.strip_prefix("//?/").unwrap_or(&s).to_string();
    if s.as_bytes().get(1) == Some(&b':') { format!("/{s}") } else { s }
}

// ---------------------------------------------------------------- NSError

pub fn make_error(domain: &str, code: i64, text: &str) -> Id {
    let info = new_dict(&[(str_ar("NSLocalizedDescription"), str_ar(text))]);
    let e = error_of(str_ar(domain), code, info);
    release(info);
    ar(e)
}
fn error_of(domain: Id, code: i64, info: Id) -> Id {
    let o = create_instance(host_class("NSError"), 0);
    err_fill(o, domain, code, info)
}
fn err_fill(o: Id, domain: Id, code: i64, info: Id) -> Id {
    set_any(o, code);
    let domain = if domain == 0 { str_ar("NSCocoaErrorDomain") } else { domain };
    put(o, "domain", domain);
    put(o, "info", info);
    // Swift reads these fields directly: an empty domain means "a Swift error, not filled in yet",
    // and it would then write into the object
    // SAFETY: NSError objects are 40 bytes long (see the class registration).
    unsafe {
        *((o + 0x10) as *mut i64) = code;
        *((o + 0x18) as *mut Id) = domain;
        *((o + 0x20) as *mut Id) = info;
    }
    o
}
fn io_error(e: &std::io::Error, path: &str, write: bool) -> Id {
    use std::io::ErrorKind::*;
    let code = match (e.kind(), write) {
        (NotFound, false) => 260,
        (NotFound, true) => 4,
        (PermissionDenied, false) => 257,
        (PermissionDenied, true) => 513,
        (AlreadyExists, _) => 516,
        (_, false) => 256,
        (_, true) => 512,
    };
    make_error("NSCocoaErrorDomain", code, &format!("„{path}“: {e}"))
}
/// Reports an io::Result through an NSError out-parameter.
fn check<T>(r: std::io::Result<T>, path: &str, write: bool, err: *mut Id) -> Option<T> {
    match r {
        Ok(v) => Some(v),
        Err(e) => {
            out(err, io_error(&e, path, write));
            None
        }
    }
}
extern "sysv64" fn er_init(o: Id, _s: Sel, d: Id, code: i64, info: Id) -> Id {
    err_fill(o, d, code, info)
}
extern "sysv64" fn er_with(c: usize, _s: Sel, d: Id, code: i64, info: Id) -> Id {
    ar(err_fill(send0(c, sel!("alloc")), d, code, info))
}
extern "sysv64" fn er_domain(o: Id, _s: Sel) -> Id {
    get(o, "domain")
}
extern "sysv64" fn er_code(o: Id, _s: Sel) -> i64 {
    any(o, |c: &mut i64| *c).unwrap_or(0)
}
extern "sysv64" fn er_info(o: Id, _s: Sel) -> Id {
    match get(o, "info") {
        0 => ar(new_dict(&[])),
        i => i,
    }
}
extern "sysv64" fn er_text(o: Id, _s: Sel) -> Id {
    let i = send0(o, sel!("userInfo"));
    match dict_get(i, str_ar("NSLocalizedDescription")) {
        0 => str_ar(&format!(
            "Der Vorgang konnte nicht abgeschlossen werden. ({}-Fehler {})",
            nsstr(send0(o, sel!("domain"))),
            send_i64_0(o, sel!("code"))
        )),
        t => t,
    }
}

// ---------------------------------------------------------------- NSData

pub fn new_data(cls: usize, v: Vec<u8>) -> Id {
    let o = create_instance(cls, 0);
    set_any(o, v);
    o
}
fn data_ar(v: Vec<u8>) -> Id {
    ar(new_data(host_class("NSData"), v))
}
pub fn data_bytes(o: Id) -> Vec<u8> {
    if o == 0 {
        return Vec::new();
    }
    if !guest_implements(o, sel!("bytes"))
        && let Some(v) = any(o, |v: &mut Vec<u8>| v.clone())
    {
        return v;
    }
    let n = send0(o, sel!("length"));
    let p = send0(o, sel!("bytes"));
    // SAFETY: -bytes/-length of a guest NSData subclass.
    unsafe { raw(p as *const u8, n) }.to_vec()
}
/// SAFETY: `p` is readable for `n` bytes.
unsafe fn raw<'a>(p: *const u8, n: usize) -> &'a [u8] {
    if n == 0 || p.is_null() { &[] } else { std::slice::from_raw_parts(p, n) }
}
extern "sysv64" fn da_init(o: Id, _s: Sel) -> Id {
    set_any(o, Vec::<u8>::new());
    o
}
extern "sysv64" fn da_new(c: usize, _s: Sel) -> Id {
    ar(new_data(c, Vec::new()))
}
extern "sysv64" fn da_bytes_len(c: usize, _s: Sel, p: *const u8, n: usize) -> Id {
    // SAFETY: guest buffer.
    ar(new_data(c, unsafe { raw(p, n) }.to_vec()))
}
extern "sysv64" fn da_init_bytes(o: Id, _s: Sel, p: *const u8, n: usize) -> Id {
    // SAFETY: guest buffer.
    set_any(o, unsafe { raw(p, n) }.to_vec());
    o
}
extern "sysv64" fn da_init_nocopy(o: Id, _s: Sel, p: *const u8, n: usize, free: u64) -> Id {
    da_init_bytes(o, 0, p, n);
    if free & 0xFF != 0 {
        shims::misc::s_free(p as *mut u8);
    }
    o
}
extern "sysv64" fn da_init_dealloc(o: Id, _s: Sel, p: *const u8, n: usize, block: usize) -> Id {
    da_init_bytes(o, 0, p, n);
    if block != 0 {
        // SAFETY: block `void (^)(void *bytes, NSUInteger length)`.
        unsafe {
            let f: extern "sysv64" fn(usize, *const u8, usize) = std::mem::transmute(*((block + 16) as *const usize));
            f(block, p, n);
        }
    }
    o
}
extern "sysv64" fn da_init_data(o: Id, _s: Sel, d: Id) -> Id {
    set_any(o, data_bytes(d));
    o
}
extern "sysv64" fn da_with_data(c: usize, _s: Sel, d: Id) -> Id {
    ar(new_data(c, data_bytes(d)))
}
extern "sysv64" fn da_init_cap(o: Id, _s: Sel, _n: usize) -> Id {
    da_init(o, 0)
}
extern "sysv64" fn da_init_len(o: Id, _s: Sel, n: usize) -> Id {
    set_any(o, vec![0u8; n]);
    o
}
fn read_into(o: Id, path: &str, err: *mut Id) -> Id {
    match check(std::fs::read(to_win(path)), path, false, err) {
        Some(v) => {
            set_any(o, v);
            o
        }
        None => {
            release(o);
            0
        }
    }
}
extern "sysv64" fn da_init_file(o: Id, _s: Sel, p: Id) -> Id {
    read_into(o, &nsstr(p), std::ptr::null_mut())
}
extern "sysv64" fn da_init_file_opt(o: Id, _s: Sel, p: Id, _opt: u64, err: *mut Id) -> Id {
    read_into(o, &nsstr(p), err)
}
extern "sysv64" fn da_init_url(o: Id, _s: Sel, u: Id) -> Id {
    read_into(o, &url_path(u), std::ptr::null_mut())
}
extern "sysv64" fn da_init_url_opt(o: Id, _s: Sel, u: Id, _opt: u64, err: *mut Id) -> Id {
    read_into(o, &url_path(u), err)
}
extern "sysv64" fn da_of_file(c: usize, _s: Sel, p: Id) -> Id {
    ar(da_init_file(send0(c, sel!("alloc")), 0, p))
}
extern "sysv64" fn da_of_url(c: usize, _s: Sel, p: Id) -> Id {
    ar(da_init_url(send0(c, sel!("alloc")), 0, p))
}
extern "sysv64" fn da_len(o: Id, _s: Sel) -> usize {
    any(o, |v: &mut Vec<u8>| v.len()).unwrap_or(0)
}
extern "sysv64" fn da_ptr(o: Id, _s: Sel) -> usize {
    any(o, |v: &mut Vec<u8>| v.as_mut_ptr() as usize).unwrap_or(0)
}
extern "sysv64" fn da_get_range(o: Id, _s: Sel, buf: *mut u8, r: NSRange) {
    let v = data_bytes(o);
    let a = (r.loc as usize).min(v.len());
    let b = a.saturating_add(r.len as usize).min(v.len());
    // SAFETY: guest buffer of r.len bytes.
    unsafe { std::ptr::copy_nonoverlapping(v[a..b].as_ptr(), buf, b - a) }
}
extern "sysv64" fn da_get_len(o: Id, _s: Sel, buf: *mut u8, n: u64) {
    da_get_range(o, 0, buf, NSRange { loc: 0, len: n })
}
extern "sysv64" fn da_sub(o: Id, _s: Sel, r: NSRange) -> Id {
    let v = data_bytes(o);
    let a = (r.loc as usize).min(v.len());
    data_ar(v[a..a.saturating_add(r.len as usize).min(v.len())].to_vec())
}
extern "sysv64" fn da_equal(o: Id, _s: Sel, p: Id) -> i8 {
    (o == p || is_kind(p, "NSData") && data_bytes(o) == data_bytes(p)) as i8
}
extern "sysv64" fn da_hash(o: Id, _s: Sel) -> u64 {
    hash_str(&String::from_utf8_lossy(&data_bytes(o)))
}
extern "sysv64" fn da_copy(o: Id, _s: Sel, _z: usize) -> Id {
    new_data(host_class("NSData"), data_bytes(o))
}
extern "sysv64" fn da_mcopy(o: Id, _s: Sel, _z: usize) -> Id {
    new_data(host_class("NSMutableData"), data_bytes(o))
}
extern "sysv64" fn da_append(o: Id, _s: Sel, p: *const u8, n: usize) {
    // SAFETY: guest buffer.
    let b = unsafe { raw(p, n) }.to_vec();
    any(o, |v: &mut Vec<u8>| v.extend(b));
}
extern "sysv64" fn da_append_data(o: Id, _s: Sel, d: Id) {
    let b = data_bytes(d);
    any(o, |v: &mut Vec<u8>| v.extend(b));
}
extern "sysv64" fn da_set_len(o: Id, _s: Sel, n: usize) {
    any(o, |v: &mut Vec<u8>| v.resize(n, 0));
}
extern "sysv64" fn da_descr(o: Id, _s: Sel) -> Id {
    let hex: String = data_bytes(o).iter().take(64).map(|b| format!("{b:02x}")).collect();
    str_ar(&format!("<{hex}>"))
}
extern "sysv64" fn da_write_file(o: Id, _s: Sel, p: Id, _at: u64) -> i8 {
    std::fs::write(to_win(&nsstr(p)), data_bytes(o)).is_ok() as i8
}
extern "sysv64" fn da_write_file_opt(o: Id, _s: Sel, p: Id, _opt: u64, err: *mut Id) -> i8 {
    let p = nsstr(p);
    check(std::fs::write(to_win(&p), data_bytes(o)), &p, true, err).is_some() as i8
}
extern "sysv64" fn da_write_url(o: Id, _s: Sel, u: Id, opt: u64, err: *mut Id) -> i8 {
    da_write_file_opt(o, 0, str_ar(&url_path(u)), opt, err)
}
extern "sysv64" fn da_enumerate(o: Id, _s: Sel, block: usize) {
    let (p, n) = (send0(o, sel!("bytes")), send0(o, sel!("length")));
    let mut stop = 0u8;
    // SAFETY: block `void (^)(const void *, NSRange, BOOL *)`.
    unsafe {
        let f: extern "sysv64" fn(usize, usize, NSRange, *mut u8) = std::mem::transmute(*((block + 16) as *const usize));
        f(block, p, NSRange { loc: 0, len: n as u64 }, &mut stop);
    }
}

// ---------------------------------------------------------------- NSURL

#[derive(Clone)]
struct Url {
    s: String,
    /// File URL without a trailing slash that names a directory is marked by "/" in `s`.
    base: Option<String>,
}

const URL_OK: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~!$&'()*+,;=:@/";
fn pct(s: &str, ok: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if ok.as_bytes().contains(&b) { o.push(b as char) } else { o += &format!("%{b:02X}") }
    }
    o
}
fn unpct(s: &str) -> String {
    let b = s.as_bytes();
    let mut o = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(v) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            o.push(v);
            i += 3;
            continue;
        }
        o.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&o).into_owned()
}
fn cwd() -> String {
    to_guest(&std::env::current_dir().unwrap_or_default())
}
fn file_url(path: &str, dir: Option<bool>) -> Url {
    let mut p = path.replace('\\', "/");
    if p.as_bytes().get(1) == Some(&b':') {
        p.insert(0, '/');
    }
    if !p.starts_with('/') {
        p = format!("{}/{p}", cwd().trim_end_matches('/'));
    }
    let is_dir = dir.unwrap_or_else(|| p.ends_with('/') || to_win(&p).is_dir());
    let t = p.trim_end_matches('/');
    let p = if t.is_empty() || is_dir { format!("{t}/") } else { t.to_string() };
    Url { s: format!("file://{}", pct(&p, URL_OK)), base: None }
}
fn split_scheme(s: &str) -> Option<(&str, &str)> {
    let i = s.find(':')?;
    let ok = i > 0 && s[..i].chars().enumerate().all(|(k, c)| c.is_ascii_alphabetic() || k > 0 && (c.is_ascii_digit() || "+-.".contains(c)));
    ok.then(|| (&s[..i], &s[i + 1..]))
}
/// (authority, path, query, fragment)
fn url_parts(s: &str) -> (Option<String>, String, Option<String>, Option<String>) {
    let rest = split_scheme(s).map_or(s, |p| p.1);
    let (rest, frag) = rest.split_once('#').map_or((rest, None), |(a, b)| (a, Some(b.to_string())));
    let (rest, query) = rest.split_once('?').map_or((rest, None), |(a, b)| (a, Some(b.to_string())));
    match rest.strip_prefix("//") {
        Some(r) => {
            let i = r.find('/').unwrap_or(r.len());
            (Some(r[..i].to_string()), r[i..].to_string(), query, frag)
        }
        None => (None, rest.to_string(), query, frag),
    }
}
fn clean_path(p: &str) -> String {
    let mut v: Vec<&str> = Vec::new();
    for c in p.split('/') {
        match c {
            "" | "." => {}
            ".." => {
                v.pop();
            }
            c => v.push(c),
        }
    }
    let slash = (p.ends_with('/') || p.ends_with("/.") || p.ends_with("/..")) && !v.is_empty();
    format!("/{}{}", v.join("/"), if slash { "/" } else { "" })
}
fn join_url(base: &str, rel: &str) -> String {
    if split_scheme(rel).is_some() {
        return rel.to_string();
    }
    let Some((scheme, _)) = split_scheme(base) else { return rel.to_string() };
    let (auth, path, _, _) = url_parts(base);
    let pre = format!("{scheme}:{}", auth.map(|a| format!("//{a}")).unwrap_or_default());
    if rel.starts_with("//") {
        return format!("{scheme}:{rel}");
    }
    let (rp, tail) = rel.split_at(rel.find(['?', '#']).unwrap_or(rel.len()));
    if rp.is_empty() {
        return format!("{pre}{path}{tail}");
    }
    let p = if rp.starts_with('/') { rp.to_string() } else { format!("{}/{rp}", path.rsplit_once('/').map_or("", |x| x.0)) };
    format!("{pre}{}{tail}", clean_path(&p))
}
fn url(o: Id) -> Url {
    any(o, |u: &mut Url| u.clone()).unwrap_or(Url { s: String::new(), base: None })
}
fn url_abs(o: Id) -> String {
    let u = url(o);
    match &u.base {
        Some(b) => join_url(b, &u.s),
        None => u.s,
    }
}
fn new_url(u: Url) -> Id {
    obj("NSURL", u)
}
fn with_path(o: Id, f: impl FnOnce(String) -> String) -> Id {
    let s = url_abs(o);
    let (auth, path, q, fr) = url_parts(&s);
    let mut n = split_scheme(&s).map(|p| format!("{}:", p.0)).unwrap_or_default();
    if let Some(a) = auth {
        n += &format!("//{a}");
    }
    n += &f(path);
    if let Some(q) = q {
        n += &format!("?{q}");
    }
    if let Some(x) = fr {
        n += &format!("#{x}");
    }
    new_url(Url { s: n, base: None })
}
pub fn url_path(o: Id) -> String {
    let p = unpct(&url_parts(&url_abs(o)).1);
    if p.len() > 1 { p.trim_end_matches('/').to_string() } else { p }
}
extern "sysv64" fn u_init_file(o: Id, _s: Sel, p: Id) -> Id {
    set_any(o, file_url(&nsstr(p), None));
    o
}
extern "sysv64" fn u_init_file_dir(o: Id, _s: Sel, p: Id, d: u64) -> Id {
    set_any(o, file_url(&nsstr(p), Some(d & 0xFF != 0)));
    o
}
fn rel_file(p: Id, base: Id) -> String {
    let p = nsstr(p);
    if base == 0 || p.starts_with('/') { p } else { format!("{}/{p}", url_path(base)) }
}
extern "sysv64" fn u_init_file_rel(o: Id, _s: Sel, p: Id, base: Id) -> Id {
    set_any(o, file_url(&rel_file(p, base), None));
    o
}
extern "sysv64" fn u_init_file_dir_rel(o: Id, _s: Sel, p: Id, d: u64, base: Id) -> Id {
    set_any(o, file_url(&rel_file(p, base), Some(d & 0xFF != 0)));
    o
}
extern "sysv64" fn u_file(_c: usize, _s: Sel, p: Id) -> Id {
    new_url(file_url(&nsstr(p), None))
}
extern "sysv64" fn u_file_dir(_c: usize, _s: Sel, p: Id, d: u64) -> Id {
    new_url(file_url(&nsstr(p), Some(d & 0xFF != 0)))
}
extern "sysv64" fn u_init_rel(o: Id, _s: Sel, p: Id, base: Id) -> Id {
    let s = nsstr(p);
    if p == 0 || s.chars().any(|c| c.is_whitespace() || "<>\"{}|\\^`".contains(c)) || s.is_empty() && base == 0 {
        release(o);
        return 0;
    }
    let base = (base != 0 && split_scheme(&s).is_none()).then(|| url_abs(base));
    set_any(o, Url { s, base });
    o
}
extern "sysv64" fn u_init_str(o: Id, _s: Sel, p: Id) -> Id {
    u_init_rel(o, 0, p, 0)
}
extern "sysv64" fn u_str(c: usize, _s: Sel, p: Id) -> Id {
    ar(u_init_rel(send0(c, sel!("alloc")), 0, p, 0))
}
extern "sysv64" fn u_str_rel(c: usize, _s: Sel, p: Id, b: Id) -> Id {
    ar(u_init_rel(send0(c, sel!("alloc")), 0, p, b))
}
extern "sysv64" fn u_abs_string(o: Id, _s: Sel) -> Id {
    str_ar(&url_abs(o))
}
extern "sysv64" fn u_rel_string(o: Id, _s: Sel) -> Id {
    str_ar(&url(o).s)
}
extern "sysv64" fn u_abs_url(o: Id, _s: Sel) -> Id {
    if url(o).base.is_none() { o } else { new_url(Url { s: url_abs(o), base: None }) }
}
extern "sysv64" fn u_base(o: Id, _s: Sel) -> Id {
    url(o).base.map_or(0, |s| new_url(Url { s, base: None }))
}
extern "sysv64" fn u_scheme(o: Id, _s: Sel) -> Id {
    split_scheme(&url_abs(o)).map_or(0, |p| str_ar(p.0))
}
fn host_port(o: Id) -> (Option<String>, Option<i64>, Option<String>) {
    let Some(a) = url_parts(&url_abs(o)).0.filter(|a| !a.is_empty()) else { return (None, None, None) };
    let (user, h) = a.rsplit_once('@').map_or((None, a.as_str()), |(u, h)| (Some(u.to_string()), h));
    match h.rsplit_once(':').and_then(|(h, p)| p.parse().ok().map(|p| (h, p))) {
        Some((h, p)) => (Some(h.to_string()), Some(p), user),
        None => (Some(h.to_string()), None, user),
    }
}
fn opt_str(s: Option<String>) -> Id {
    s.map_or(0, |s| str_ar(&s))
}
extern "sysv64" fn u_host(o: Id, _s: Sel) -> Id {
    opt_str(host_port(o).0)
}
extern "sysv64" fn u_port(o: Id, _s: Sel) -> Id {
    host_port(o).1.map_or(0, |p| num_ar(Num::I(p)))
}
extern "sysv64" fn u_user(o: Id, _s: Sel) -> Id {
    opt_str(host_port(o).2)
}
extern "sysv64" fn u_query(o: Id, _s: Sel) -> Id {
    opt_str(url_parts(&url_abs(o)).2)
}
extern "sysv64" fn u_fragment(o: Id, _s: Sel) -> Id {
    opt_str(url_parts(&url_abs(o)).3)
}
extern "sysv64" fn u_path(o: Id, _s: Sel) -> Id {
    str_ar(&url_path(o))
}
extern "sysv64" fn u_is_file(o: Id, _s: Sel) -> i8 {
    url_abs(o).starts_with("file:") as i8
}
extern "sysv64" fn u_is_dir(o: Id, _s: Sel) -> i8 {
    url_parts(&url_abs(o)).1.ends_with('/') as i8
}
extern "sysv64" fn u_fsr(o: Id, _s: Sel) -> usize {
    send0(str_ar(&url_path(o)), sel!("UTF8String"))
}
extern "sysv64" fn u_get_fsr(o: Id, _s: Sel, buf: *mut u8, n: usize) -> i8 {
    let p = url_path(o);
    if p.len() >= n {
        return 0;
    }
    // SAFETY: guest buffer of n bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(p.as_ptr(), buf, p.len());
        *buf.add(p.len()) = 0;
    }
    1
}
extern "sysv64" fn u_components(o: Id, _s: Sel) -> Id {
    path_components(&url_path(o))
}
extern "sysv64" fn u_last(o: Id, _s: Sel) -> Id {
    let p = url_path(o);
    str_ar(if p == "/" { "/" } else { p.rsplit('/').next().unwrap_or("") })
}
fn ext_of(p: &str) -> &str {
    let n = p.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    n.rsplit_once('.').filter(|(a, e)| !a.is_empty() && !e.contains(' ')).map_or("", |x| x.1)
}
extern "sysv64" fn u_ext(o: Id, _s: Sel) -> Id {
    str_ar(ext_of(&url_path(o)))
}
fn append(o: Id, c: &str, dir: Option<bool>) -> Id {
    let is_file = u_is_file(o, 0) != 0;
    with_path(o, |p| {
        let mut n = format!("{}/{}", p.trim_end_matches('/'), pct(c.trim_start_matches('/'), URL_OK));
        let d = dir.unwrap_or_else(|| c.ends_with('/') || is_file && to_win(&unpct(&n)).is_dir());
        n = n.trim_end_matches('/').to_string();
        if d { n + "/" } else { n }
    })
}
extern "sysv64" fn u_append(o: Id, _s: Sel, c: Id) -> Id {
    append(o, &nsstr(c), None)
}
extern "sysv64" fn u_append_dir(o: Id, _s: Sel, c: Id, d: u64) -> Id {
    append(o, &nsstr(c), Some(d & 0xFF != 0))
}
extern "sysv64" fn u_del_last(o: Id, _s: Sel) -> Id {
    with_path(o, |p| {
        let t = p.trim_end_matches('/');
        match t.rsplit_once('/') {
            Some((a, _)) => format!("{a}/"),
            None => "/".into(),
        }
    })
}
extern "sysv64" fn u_add_ext(o: Id, _s: Sel, e: Id) -> Id {
    let e = pct(&nsstr(e), URL_OK);
    with_path(o, |p| {
        let t = p.trim_end_matches('/');
        format!("{t}.{e}{}", if p.ends_with('/') { "/" } else { "" })
    })
}
extern "sysv64" fn u_del_ext(o: Id, _s: Sel) -> Id {
    with_path(o, |p| {
        let t = p.trim_end_matches('/');
        let e = ext_of(t);
        let n = if e.is_empty() { t } else { &t[..t.len() - e.len() - 1] };
        format!("{n}{}", if p.ends_with('/') { "/" } else { "" })
    })
}
extern "sysv64" fn u_standard(o: Id, _s: Sel) -> Id {
    with_path(o, |p| if p.starts_with('/') { clean_path(&p) } else { p })
}
extern "sysv64" fn u_equal(o: Id, _s: Sel, p: Id) -> i8 {
    (o == p || is_kind(p, "NSURL") && url_abs(o) == url_abs(p)) as i8
}
extern "sysv64" fn u_hash(o: Id, _s: Sel) -> u64 {
    hash_str(&url_abs(o))
}
extern "sysv64" fn u_reachable(o: Id, _s: Sel, err: *mut Id) -> i8 {
    let p = url_path(o);
    check(std::fs::metadata(to_win(&p)), &p, false, err).is_some() as i8
}
fn ns_date(t: std::io::Result<std::time::SystemTime>) -> Id {
    let t = t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64());
    date_ar(t)
}
fn resource(o: Id, key: &str) -> Option<Id> {
    let p = url_path(o);
    let w = to_win(&p);
    let l = std::fs::symlink_metadata(&w).ok()?;
    let m = std::fs::metadata(&w).unwrap_or_else(|_| l.clone());
    let b = |v: bool| Some(num_ar(Num::B(v)));
    let name = p.rsplit('/').next().unwrap_or("");
    match key {
        "NSURLIsDirectoryKey" => b(l.is_dir()),
        "NSURLIsRegularFileKey" => b(l.is_file()),
        "NSURLIsSymbolicLinkKey" => b(l.file_type().is_symlink()),
        "NSURLIsAliasFileKey" => b(l.file_type().is_symlink()),
        "NSURLIsHiddenKey" => b(name.starts_with('.')),
        "NSURLIsPackageKey" => b(m.is_dir() && name.ends_with(".app")),
        "NSURLIsReadableKey" | "NSURLIsExecutableKey" => b(true),
        "NSURLIsWritableKey" => b(!m.permissions().readonly()),
        "NSURLFileSizeKey" | "NSURLTotalFileSizeKey" => Some(num_ar(Num::I(m.len() as i64))),
        "NSURLCreationDateKey" => Some(ns_date(m.created())),
        "NSURLContentModificationDateKey" => Some(ns_date(m.modified())),
        "NSURLNameKey" | "NSURLLocalizedNameKey" => Some(str_ar(name)),
        "_NSURLPathKey" | "NSURLPathKey" => Some(str_ar(&p)),
        _ => None,
    }
}
extern "sysv64" fn u_resources(o: Id, _s: Sel, keys: Id, err: *mut Id) -> Id {
    if u_reachable(o, 0, err) == 0 {
        return 0;
    }
    let e: Vec<(Id, Id)> = array_items(keys).into_iter().filter_map(|k| Some((k, resource(o, &nsstr(k))?))).collect();
    ar(new_dict(&e))
}
extern "sysv64" fn u_get_resource(o: Id, _s: Sel, val: *mut Id, key: Id, err: *mut Id) -> i8 {
    if u_reachable(o, 0, err) == 0 {
        return 0;
    }
    out(val, resource(o, &nsstr(key)).unwrap_or(0));
    1
}

// ---------------------------------------------------------------- paths of NSString

fn path_components(p: &str) -> Id {
    let mut v: Vec<&str> = if p.starts_with('/') { vec!["/"] } else { vec![] };
    v.extend(p.split('/').filter(|c| !c.is_empty()));
    strs(v)
}
extern "sysv64" fn s_path_components(o: Id, _s: Sel) -> Id {
    path_components(&nsstr(o))
}
fn home() -> String {
    to_guest(Path::new(&std::env::var("USERPROFILE").unwrap_or_default()))
}
extern "sysv64" fn s_tilde(o: Id, _s: Sel) -> Id {
    let s = nsstr(o);
    match s.strip_prefix('~') {
        Some(r) if r.is_empty() || r.starts_with('/') => str_ar(&(home() + r)),
        _ => str_ar(&s),
    }
}
extern "sysv64" fn s_is_abs(o: Id, _s: Sel) -> i8 {
    nsstr(o).starts_with(['/', '~']) as i8
}
extern "sysv64" fn s_std_path(o: Id, _s: Sel) -> Id {
    let s = nsstr(s_tilde(o, 0));
    if s.starts_with('/') { str_ar(clean_path(&s).trim_end_matches('/')) } else { str_ar(&s) }
}
extern "sysv64" fn s_del_ext(o: Id, _s: Sel) -> Id {
    let s = nsstr(o);
    let e = ext_of(&s);
    str_ar(if e.is_empty() { &s } else { &s[..s.len() - e.len() - 1] })
}
extern "sysv64" fn s_add_ext(o: Id, _s: Sel, e: Id) -> Id {
    str_ar(&format!("{}.{}", nsstr(o), nsstr(e)))
}

// ---------------------------------------------------------------- more NSString

fn decode(b: &[u8], enc: u64) -> Option<String> {
    let u = |be: bool| {
        let v: Vec<u16> =
            b.as_chunks::<2>().0.iter().map(|c| if be { u16::from_be_bytes(*c) } else { u16::from_le_bytes(*c) }).collect();
        String::from_utf16(&v).ok().map(|s| s.trim_start_matches('\u{FEFF}').to_string())
    };
    if let Some(r) = texts::decode(b, enc) {
        return r;
    }
    match enc {
        10 | 0x9400_0100 => u(b.starts_with(&[0xFE, 0xFF])),
        0x9000_0100 => u(true),
        5 | 9 | 12 | 30 => Some(b.iter().map(|&c| c as char).collect()),
        _ => std::str::from_utf8(b).ok().map(|s| s.trim_start_matches('\u{FEFF}').to_string()),
    }
}
fn encode(s: &str, enc: u64, lossy: bool) -> Option<Vec<u8>> {
    if let Some(r) = texts::encode(s, enc, lossy) {
        return r;
    }
    let lim = match enc {
        10 => return Some([0xFF, 0xFE].into_iter().chain(s.encode_utf16().flat_map(|u| u.to_le_bytes())).collect()),
        0x9400_0100 => return Some(s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect()),
        0x9000_0100 => return Some(s.encode_utf16().flat_map(|u| u.to_be_bytes()).collect()),
        1 => 128,
        5 | 12 => 256,
        _ => return Some(s.as_bytes().to_vec()),
    };
    s.chars().map(|c| if (c as u32) < lim { Some(c as u8) } else { lossy.then_some(b'?') }).collect()
}
extern "sysv64" fn s_data(o: Id, _s: Sel, enc: u64) -> Id {
    encode(&nsstr(o), enc, false).map_or(0, data_ar)
}
extern "sysv64" fn s_data_lossy(o: Id, _s: Sel, enc: u64, l: u64) -> Id {
    encode(&nsstr(o), enc, l & 0xFF != 0).map_or(0, data_ar)
}
fn str_or_nil(o: Id, s: Option<String>) -> Id {
    match s {
        Some(s) => {
            set_str(o, s);
            o
        }
        None => {
            release(o);
            0
        }
    }
}
extern "sysv64" fn s_init_data(o: Id, _s: Sel, d: Id, enc: u64) -> Id {
    str_or_nil(o, decode(&data_bytes(d), enc))
}
extern "sysv64" fn s_init_bytes_nocopy(o: Id, _s: Sel, p: *mut u8, n: usize, enc: u64, free: u64) -> Id {
    // SAFETY: guest buffer.
    let r = decode(unsafe { raw(p, n) }, enc);
    if r.is_some() && free & 0xFF != 0 {
        shims::misc::s_free(p);
    }
    str_or_nil(o, r)
}
fn read_text(o: Id, path: &str, enc: u64, err: *mut Id) -> Id {
    let Some(b) = check(std::fs::read(to_win(path)), path, false, err) else { return str_or_nil(o, None) };
    let r = decode(&b, enc);
    if r.is_none() {
        out(err, make_error("NSCocoaErrorDomain", 261, &format!("„{path}“ hat eine andere Textkodierung.")));
    }
    str_or_nil(o, r)
}
extern "sysv64" fn s_init_file(o: Id, _s: Sel, p: Id, enc: u64, err: *mut Id) -> Id {
    read_text(o, &nsstr(p), enc, err)
}
extern "sysv64" fn s_init_url(o: Id, _s: Sel, u: Id, enc: u64, err: *mut Id) -> Id {
    read_text(o, &url_path(u), enc, err)
}
extern "sysv64" fn s_init_file_used(o: Id, _s: Sel, p: Id, used: *mut u64, err: *mut Id) -> Id {
    out(used, 4);
    read_text(o, &nsstr(p), 4, err)
}
extern "sysv64" fn s_init_url_used(o: Id, _s: Sel, u: Id, used: *mut u64, err: *mut Id) -> Id {
    out(used, 4);
    read_text(o, &url_path(u), 4, err)
}
extern "sysv64" fn s_of_file(c: usize, _s: Sel, p: Id, enc: u64, err: *mut Id) -> Id {
    ar(s_init_file(send0(c, sel!("alloc")), 0, p, enc, err))
}
extern "sysv64" fn s_of_url(c: usize, _s: Sel, p: Id, enc: u64, err: *mut Id) -> Id {
    ar(s_init_url(send0(c, sel!("alloc")), 0, p, enc, err))
}
fn write_text(o: Id, path: &str, enc: u64, err: *mut Id) -> i8 {
    let b = encode(&nsstr(o), enc, true).unwrap_or_default();
    check(std::fs::write(to_win(path), b), path, true, err).is_some() as i8
}
extern "sysv64" fn s_write_file(o: Id, _s: Sel, p: Id, _at: u64, enc: u64, err: *mut Id) -> i8 {
    write_text(o, &nsstr(p), enc, err)
}
extern "sysv64" fn s_write_url(o: Id, _s: Sel, u: Id, _at: u64, enc: u64, err: *mut Id) -> i8 {
    write_text(o, &url_path(u), enc, err)
}
fn units(o: Id) -> Vec<u16> {
    nsstr(o).encode_utf16().collect()
}
fn slice(u: &[u16], r: NSRange) -> &[u16] {
    let a = (r.loc as usize).min(u.len());
    &u[a..a.saturating_add(r.len as usize).min(u.len())]
}
fn fold(u: &[u16]) -> Vec<u16> {
    u.iter().map(|&c| char::from_u32(c as u32).and_then(|c| c.to_lowercase().next()).map_or(c, |l| l as u32 as u16)).collect()
}
/// Literal search; options: 1 case-insensitive, 4 backwards, 8 anchored, 1024 regular expression.
fn find(h: &[u16], n: &[u16], opts: u64, r: NSRange) -> NSRange {
    let none = NSRange { loc: NSNOTFOUND, len: 0 };
    if opts & 1024 != 0 {
        let p = String::from_utf16_lossy(n);
        return Regex::open(&p, opts & 1).and_then(|x| x.matches(h, r, true).into_iter().next()).map_or(none, |m| m[0]);
    }
    let base = (r.loc as usize).min(h.len());
    let mut s = slice(h, r).to_vec();
    let mut n = n.to_vec();
    if opts & 1 != 0 {
        s = fold(&s);
        n = fold(&n);
    }
    if n.is_empty() || n.len() > s.len() {
        return none;
    }
    let last = s.len() - n.len();
    let hit = |i: usize| s[i..i + n.len()] == n[..];
    let f = match (opts & 8 != 0, opts & 4 != 0) {
        (true, false) => hit(0).then_some(0),
        (true, true) => hit(last).then_some(last),
        (false, false) => (0..=last).find(|&i| hit(i)),
        (false, true) => (0..=last).rev().find(|&i| hit(i)),
    };
    f.map_or(none, |i| NSRange { loc: (base + i) as u64, len: n.len() as u64 })
}
extern "sysv64" fn s_find_range(o: Id, _s: Sel, n: Id, opts: u64, r: NSRange) -> NSRange {
    find(&units(o), &units(n), opts, r)
}
extern "sysv64" fn s_find_opts(o: Id, _s: Sel, n: Id, opts: u64) -> NSRange {
    let u = units(o);
    find(&u, &units(n), opts, NSRange { loc: 0, len: u.len() as u64 })
}
extern "sysv64" fn s_replace_opts(o: Id, _s: Sel, a: Id, b: Id, opts: u64, r: NSRange) -> Id {
    let u = units(o);
    let (n, w) = (units(a), units(b));
    if opts & 1024 != 0 {
        let p = String::from_utf16_lossy(&n);
        return Regex::open(&p, opts & 1).map_or(o, |x| str_ar(&x.replace(&u, r, &nsstr(b))));
    }
    let end = r.loc.saturating_add(r.len).min(u.len() as u64);
    let mut pos = r.loc.min(end);
    let mut res = u[..pos as usize].to_vec();
    loop {
        let f = find(&u, &n, opts & !4, NSRange { loc: pos, len: end - pos });
        if f.loc == NSNOTFOUND {
            break;
        }
        res.extend(&u[pos as usize..f.loc as usize]);
        res.extend(&w);
        pos = f.loc + f.len;
    }
    res.extend(&u[pos as usize..]);
    str_ar(&String::from_utf16_lossy(&res))
}
extern "sysv64" fn s_replace_range(o: Id, _s: Sel, r: NSRange, b: Id) -> Id {
    let mut u = units(o);
    let a = (r.loc as usize).min(u.len());
    let e = a.saturating_add(r.len as usize).min(u.len());
    u.splice(a..e, units(b));
    str_ar(&String::from_utf16_lossy(&u))
}
extern "sysv64" fn s_get_chars(o: Id, _s: Sel, buf: *mut u16, r: NSRange) {
    let u = units(o);
    let v = slice(&u, r);
    // SAFETY: guest buffer of r.len units.
    unsafe { std::ptr::copy_nonoverlapping(v.as_ptr(), buf, v.len()) }
}
#[allow(clippy::too_many_arguments)]
extern "sysv64" fn s_get_bytes(o: Id, _s: Sel, buf: *mut u8, max: usize, used: *mut usize, enc: u64, opts: u64, r: NSRange, left: *mut NSRange) -> i8 {
    let u = units(o);
    let v = slice(&u, r);
    let enc = if enc == 10 { 0x9400_0100 } else { enc };
    let (mut n, mut taken) = (0usize, 0usize);
    // Whole characters only, as many as fit.
    for c in char::decode_utf16(v.iter().copied()) {
        let c = c.unwrap_or('\u{FFFD}');
        let Some(b) = encode(c.encode_utf8(&mut [0; 4]), enc, opts & 1 != 0) else { break };
        if !buf.is_null() {
            if n + b.len() > max {
                break;
            }
            // SAFETY: guest buffer of `max` bytes.
            unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), buf.add(n), b.len()) };
        }
        n += b.len();
        taken += c.len_utf16();
    }
    // SAFETY: optional guest out parameters.
    unsafe {
        if !used.is_null() {
            *used = n;
        }
        if !left.is_null() {
            *left = NSRange { loc: r.loc + taken as u64, len: (v.len() - taken) as u64 };
        }
    }
    (taken > 0 || v.is_empty()) as i8
}
extern "sysv64" fn s_upper_loc(o: Id, _s: Sel, _l: Id) -> Id {
    str_ar(&nsstr(o).to_uppercase())
}
extern "sysv64" fn s_lower_loc(o: Id, _s: Sel, _l: Id) -> Id {
    str_ar(&nsstr(o).to_lowercase())
}
extern "sysv64" fn s_cmp_opts(o: Id, _s: Sel, b: Id, opts: u64) -> i64 {
    let (a, b) = (nsstr(o), nsstr(b));
    let (a, b) = if opts & 1 != 0 { (a.to_lowercase(), b.to_lowercase()) } else { (a, b) };
    if opts & 64 != 0 { natural_cmp(&a, &b) as i64 } else { a.encode_utf16().cmp(b.encode_utf16()) as i64 }
}
/// Comparison that orders digit runs by value ("a2" < "a10").
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    fn run(s: &mut std::iter::Peekable<std::str::Chars>) -> Option<(u128, String)> {
        let c = *s.peek()?;
        let mut t = String::new();
        if c.is_ascii_digit() {
            while let Some(c) = s.next_if(|c| c.is_ascii_digit()) {
                t.push(c);
            }
            return Some((t.parse().unwrap_or(u128::MAX), String::new()));
        }
        s.next();
        Some((0, c.to_string()))
    }
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (run(&mut x), run(&mut y)) {
            (None, None) => return std::cmp::Ordering::Equal,
            (p, q) if p != q => return p.map(|v| (v.1, v.0)).cmp(&q.map(|v| (v.1, v.0))),
            _ => {}
        }
    }
}
extern "sysv64" fn s_cmp_std(o: Id, _s: Sel, b: Id) -> i64 {
    s_cmp_opts(o, 0, b, 1 | 64)
}
extern "sysv64" fn s_same(o: Id, _s: Sel) -> Id {
    o
}
extern "sysv64" fn s_unpct(o: Id, _s: Sel) -> Id {
    str_ar(&unpct(&nsstr(o)))
}
extern "sysv64" fn s_pct(o: Id, _s: Sel, set: Id) -> Id {
    let cs = charset(set);
    let r: String = nsstr(o)
        .chars()
        .map(|c| if c.is_ascii() && has(&cs, c as u32) { c.to_string() } else { pct(&c.to_string(), "") })
        .collect();
    str_ar(&r)
}
extern "sysv64" fn s_pad(o: Id, _s: Sel, n: usize, p: Id, at: usize) -> Id {
    let mut u = units(o);
    let p = units(p);
    if u.len() >= n {
        u.truncate(n);
    } else if !p.is_empty() {
        let mut i = at;
        while u.len() < n {
            u.push(p[i % p.len()]);
            i += 1;
        }
    }
    str_ar(&String::from_utf16_lossy(&u))
}
extern "sysv64" fn s_fast_enc(_o: Id, _s: Sel) -> u64 {
    4
}
extern "sysv64" fn s_can_enc(o: Id, _s: Sel, enc: u64) -> i8 {
    encode(&nsstr(o), enc, false).is_some() as i8
}
extern "sysv64" fn s_line_range(o: Id, _s: Sel, r: NSRange) -> NSRange {
    let u = units(o);
    let nl = |c: u16| c == 10 || c == 13 || c == 0x2028 || c == 0x2029;
    let mut a = (r.loc as usize).min(u.len());
    while a > 0 && !nl(u[a - 1]) {
        a -= 1;
    }
    let mut e = ((r.loc + r.len) as usize).min(u.len());
    if !(r.len > 0 && e > 0 && nl(u[e - 1])) {
        while e < u.len() && !nl(u[e]) {
            e += 1;
        }
        if e < u.len() {
            e += if u[e] == 13 && u.get(e + 1) == Some(&10) { 2 } else { 1 };
        }
    }
    NSRange { loc: a as u64, len: (e - a) as u64 }
}
extern "sysv64" fn s_enum_lines(o: Id, _s: Sel, block: usize) {
    let mut stop = 0u8;
    for l in nsstr(o).lines() {
        // SAFETY: block `void (^)(NSString *, BOOL *)`.
        unsafe {
            let f: extern "sysv64" fn(usize, Id, *mut u8) = std::mem::transmute(*((block + 16) as *const usize));
            f(block, str_ar(l), &mut stop);
        }
        if stop != 0 {
            break;
        }
    }
}
extern "sysv64" fn s_split_set(o: Id, _s: Sel, set: Id) -> Id {
    let cs = charset(set);
    let s = nsstr(o);
    strs(s.split(|c: char| has(&cs, c as u32)))
}
extern "sysv64" fn s_trim(o: Id, _s: Sel, set: Id) -> Id {
    let cs = charset(set);
    str_ar(nsstr(o).trim_matches(|c: char| has(&cs, c as u32)))
}
extern "sysv64" fn s_find_set(o: Id, _s: Sel, set: Id, opts: u64, r: NSRange) -> NSRange {
    let cs = charset(set);
    let t = String::from_utf16_lossy(slice(&units(o), r));
    let mut pos = r.loc;
    let mut hit = NSRange { loc: NSNOTFOUND, len: 0 };
    for c in t.chars() {
        let n = c.len_utf16() as u64;
        if has(&cs, c as u32) {
            hit = NSRange { loc: pos, len: n };
            if opts & 4 == 0 {
                break;
            }
        }
        pos += n;
    }
    hit
}
extern "sysv64" fn s_find_set_all(o: Id, _s: Sel, set: Id) -> NSRange {
    s_find_set(o, 0, set, 0, NSRange { loc: 0, len: u64::MAX >> 2 })
}
extern "sysv64" fn s_fmt_locale(o: Id, _s: Sel, fmt: Id, _loc: Id, va: *mut shims::fmt::VaList) -> Id {
    // SAFETY: SysV va_list argument.
    let t = if va.is_null() { nsstr(fmt) } else { format_ns(fmt, unsafe { &mut *va }) };
    set_str(o, t);
    o
}

extern "sysv64" fn s_common_prefix(o: Id, _s: Sel, p: Id, opts: u64) -> Id {
    let (a, b) = (units(o), units(p));
    let (x, y) = if opts & 1 != 0 { (fold(&a), fold(&b)) } else { (a.clone(), b) };
    let mut n = x.iter().zip(&y).take_while(|(a, b)| a == b).count();
    if n > 0 && n < a.len() && (0xDC00..0xE000).contains(&a[n]) {
        n -= 1;
    }
    str_ar(&String::from_utf16_lossy(&a[..n]))
}
extern "sysv64" fn s_capitalized(o: Id, _s: Sel) -> Id {
    let mut start = true;
    let mut r = String::new();
    for c in nsstr(o).chars() {
        if start { r.extend(c.to_uppercase()) } else { r.extend(c.to_lowercase()) }
        start = !(c.is_alphanumeric() || c == '\'');
    }
    str_ar(&r)
}
extern "sysv64" fn s_capitalized_loc(o: Id, _s: Sel, _l: Id) -> Id {
    s_capitalized(o, 0)
}
extern "sysv64" fn s_cmp_range(o: Id, _s: Sel, b: Id, opts: u64, r: NSRange) -> i64 {
    s_cmp_opts(str_ar(&String::from_utf16_lossy(slice(&units(o), r))), 0, b, opts)
}
extern "sysv64" fn s_cmp_ci(o: Id, _s: Sel, b: Id) -> i64 {
    s_cmp_opts(o, 0, b, 1)
}
extern "sysv64" fn s_contains_std(o: Id, _s: Sel, b: Id) -> i8 {
    (s_find_opts(o, 0, b, 1).loc != NSNOTFOUND) as i8
}
fn strip_marks(c: char) -> char {
    let l = c.to_lowercase().next().unwrap_or(c);
    let b = match l {
        'à'..='å' => 'a',
        'ç' => 'c',
        'è'..='ë' => 'e',
        'ì'..='ï' => 'i',
        'ñ' => 'n',
        'ò'..='ö' => 'o',
        'ù'..='ü' => 'u',
        'ý' | 'ÿ' => 'y',
        _ => return c,
    };
    if c.is_uppercase() { b.to_ascii_uppercase() } else { b }
}
extern "sysv64" fn s_fold(o: Id, _s: Sel, opts: u64, _l: Id) -> Id {
    let mut t = nsstr(o);
    if opts & 128 != 0 {
        t = t.chars().map(strip_marks).collect();
    }
    str_ar(&if opts & 1 != 0 { t.to_lowercase() } else { t })
}
/// Start and length of the user-perceived character at UTF-16 index `i` (surrogates, marks, joiners).
fn composed(u: &[u16], i: usize) -> (usize, usize) {
    let ext = |k: usize| {
        u.get(k).is_some_and(|&c| {
            (0xDC00..0xE000).contains(&c) || (0x300..0x370).contains(&c) || (0xFE00..0xFE10).contains(&c) || c == 0x200D
        }) || k > 0 && u.get(k - 1) == Some(&0x200D) && k < u.len()
    };
    let mut a = i.min(u.len());
    while a > 0 && ext(a) {
        a -= 1;
    }
    let mut e = (i + 1).min(u.len());
    while ext(e) {
        e += 1;
    }
    (a, e.saturating_sub(a))
}
extern "sysv64" fn s_composed_at(o: Id, _s: Sel, i: usize) -> NSRange {
    let (a, n) = composed(&units(o), i);
    NSRange { loc: a as u64, len: n as u64 }
}
extern "sysv64" fn s_composed_range(o: Id, _s: Sel, r: NSRange) -> NSRange {
    let u = units(o);
    let (a, n) = composed(&u, r.loc as usize);
    let end = if r.len == 0 { a + n } else { let (b, m) = composed(&u, (r.loc + r.len - 1) as usize); b + m };
    NSRange { loc: a as u64, len: (end - a) as u64 }
}
extern "sysv64" fn s_line_start(o: Id, _s: Sel, start: *mut u64, end: *mut u64, cend: *mut u64, r: NSRange) {
    let l = s_line_range(o, 0, r);
    let u = units(o);
    let mut c = (l.loc + l.len) as usize;
    out(start, l.loc);
    out(end, c as u64);
    while c > l.loc as usize && matches!(u[c - 1], 10 | 13 | 0x2028 | 0x2029) {
        c -= 1;
    }
    out(cend, c as u64);
}
extern "sysv64" fn s_enum_sub(o: Id, _s: Sel, r: NSRange, opts: u64, block: usize) {
    let u = units(o);
    let end = r.loc.saturating_add(r.len).min(u.len() as u64) as usize;
    let mut pos = r.loc as usize;
    let mut parts: Vec<(NSRange, NSRange)> = Vec::new();
    let word = |i: usize| char::from_u32(u[i] as u32).is_none_or(|c| c.is_alphanumeric() || c == '\'');
    while pos < end {
        let (a, n, full) = match opts & 0xFF {
            0 | 1 => {
                let l = s_line_range(o, 0, NSRange { loc: pos as u64, len: 0 });
                let full = (l.loc + l.len) as usize - pos;
                let mut n = full;
                while n > 0 && matches!(u[pos + n - 1], 10 | 13 | 0x2028 | 0x2029) {
                    n -= 1;
                }
                (pos, n, full)
            }
            3 => {
                let mut a = pos;
                while a < end && !word(a) {
                    a += 1;
                }
                let mut e = a;
                while e < end && word(e) {
                    e += 1;
                }
                if a == e {
                    break;
                }
                (a, e - a, e - pos)
            }
            _ => {
                let (_, n) = composed(&u, pos);
                (pos, n.max(1), n.max(1))
            }
        };
        parts.push((NSRange { loc: a as u64, len: n as u64 }, NSRange { loc: pos as u64, len: full as u64 }));
        pos += full.max(1);
    }
    if opts & 256 != 0 {
        parts.reverse();
    }
    let mut stop = 0u8;
    for (s, full) in parts {
        let t = if opts & 512 != 0 { 0 } else { str_ar(&String::from_utf16_lossy(slice(&u, s))) };
        // SAFETY: block `void (^)(NSString *, NSRange, NSRange, BOOL *)`.
        unsafe {
            let f: extern "sysv64" fn(usize, Id, NSRange, NSRange, *mut u8) = std::mem::transmute(*((block + 16) as *const usize));
            f(block, t, s, full, &mut stop);
        }
        if stop != 0 {
            break;
        }
    }
}

// ---------------------------------------------------------------- NSCharacterSet

pub type Bits = Arc<Vec<u64>>;
const WORDS: usize = 0x11_0000 / 64;

fn build(f: impl Fn(char) -> bool) -> Bits {
    let mut v = vec![0u64; WORDS];
    for c in (0..0x11_0000u32).filter_map(char::from_u32).filter(|&c| f(c)) {
        v[c as usize / 64] |= 1 << (c as u32 % 64);
    }
    Arc::new(v)
}
fn has(b: &Bits, c: u32) -> bool {
    b.get(c as usize / 64).is_some_and(|w| w >> (c % 64) & 1 != 0)
}
pub(super) fn charset(o: Id) -> Bits {
    any(o, |b: &mut Bits| b.clone()).unwrap_or_else(|| build(|_| false))
}
fn predefined(name: &'static str) -> Id {
    shared(name, || {
        let url = |extra: &'static str| build(move |c| c.is_ascii_alphanumeric() || "-._~!$&'()*+,;=".contains(c) || extra.contains(c));
        let b = match name {
            "control" | "illegal" => build(|c| c.is_control()),
            "whitespace" => build(|c| c == '\t' || c.is_whitespace() && !"\n\r\u{b}\u{c}\u{85}\u{2028}\u{2029}".contains(c)),
            "whitespaceNL" => build(char::is_whitespace),
            "digit" => build(|c| c.is_numeric() && c.to_digit(10).is_some() || c.is_numeric() && !c.is_ascii() && char::is_numeric(c)),
            "letter" => build(char::is_alphabetic),
            "lower" => build(char::is_lowercase),
            "upper" | "capitalized" => build(char::is_uppercase),
            "nonbase" => build(|c| matches!(c as u32, 0x300..=0x36F | 0x1AB0..=0x1AFF | 0x20D0..=0x20FF | 0xFE00..=0xFE0F)),
            "alnum" => build(char::is_alphanumeric),
            "punct" => build(|c| {
                c.is_ascii_punctuation() && !"$+<=>^`|~".contains(c)
                    || matches!(c as u32, 0xA1 | 0xA7 | 0xAB | 0xB6 | 0xB7 | 0xBB | 0xBF | 0x2010..=0x2027 | 0x2030..=0x205E | 0x3001..=0x3003 | 0x3008..=0x3011)
            }),
            "symbol" => build(|c| "$+<=>^`|~".contains(c) || matches!(c as u32, 0xA2..=0xA6 | 0xA8 | 0xA9 | 0xAC | 0xAE..=0xB1 | 0xB4 | 0xD7 | 0xF7 | 0x20A0..=0x20CF | 0x2100..=0x2BFF)),
            "newline" => build(|c| "\n\r\u{b}\u{c}\u{85}\u{2028}\u{2029}".contains(c)),
            "urlUser" | "urlPassword" => url(""),
            "urlHost" => url(":[]"),
            "urlPath" => url("/:@"),
            "urlQuery" | "urlFragment" => url("/:@?"),
            _ => build(|_| false),
        };
        let o = create_instance(host_class("NSCharacterSet"), 0);
        set_any(o, b);
        o
    })
}
macro_rules! predefined_sets {
    ($($f:ident => $n:literal),*) => { $(extern "sysv64" fn $f(_c: usize, _s: Sel) -> Id { predefined($n) })* };
}
predefined_sets!(c_control => "control", c_ws => "whitespace", c_wsnl => "whitespaceNL", c_digit => "digit", c_letter => "letter",
    c_lower => "lower", c_upper => "upper", c_alnum => "alnum", c_punct => "punct", c_symbol => "symbol", c_newline => "newline",
    c_user => "urlUser", c_host => "urlHost", c_path => "urlPath", c_query => "urlQuery", c_frag => "urlFragment", c_nonbase => "nonbase");
fn new_set(mutable: bool, b: Bits) -> Id {
    let o = create_instance(host_class(if mutable { "NSMutableCharacterSet" } else { "NSCharacterSet" }), 0);
    set_any(o, b);
    o
}
fn of_chars(s: &str) -> Bits {
    let mut v = vec![0u64; WORDS];
    s.chars().for_each(|c| v[c as usize / 64] |= 1 << (c as u32 % 64));
    Arc::new(v)
}
fn of_range(loc: i64, len: i64) -> Bits {
    let mut v = vec![0u64; WORDS];
    for c in loc.max(0)..loc.saturating_add(len).min(0x11_0000) {
        v[c as usize / 64] |= 1 << (c as u64 % 64);
    }
    Arc::new(v)
}
fn zip(a: &Bits, b: &Bits, f: impl Fn(u64, u64) -> u64) -> Bits {
    Arc::new(a.iter().zip(b.iter()).map(|(x, y)| f(*x, *y)).collect())
}
extern "sysv64" fn c_in_string(_c: usize, _s: Sel, s: Id) -> Id {
    ar(new_set(false, of_chars(&nsstr(s))))
}
extern "sysv64" fn c_inverted(o: Id, _s: Sel) -> Id {
    ar(cf_inverted(0, o))
}
extern "sysv64" fn c_member(o: Id, _s: Sel, c: u16) -> i8 {
    has(&charset(o), c as u32) as i8
}
pub(super) extern "sysv64" fn cf_member(o: Id, c: u32) -> u8 {
    has(&charset(o), c) as u8
}
extern "sysv64" fn cf_predefined(k: i64) -> Id {
    const N: [&str; 15] = [
        "control", "whitespace", "whitespaceNL", "digit", "letter", "lower", "upper", "nonbase", "decomposable", "alnum", "punct",
        "illegal", "capitalized", "symbol", "newline",
    ];
    predefined(N.get((k - 1) as usize).copied().unwrap_or("illegal"))
}
extern "sysv64" fn cf_url_user() -> Id {
    predefined("urlUser")
}
extern "sysv64" fn cf_url_host() -> Id {
    predefined("urlHost")
}
extern "sysv64" fn cf_url_path() -> Id {
    predefined("urlPath")
}
extern "sysv64" fn cf_url_query() -> Id {
    predefined("urlQuery")
}
extern "sysv64" fn cf_url_frag() -> Id {
    predefined("urlFragment")
}
pub(super) extern "sysv64" fn cf_with_range(_a: usize, loc: i64, len: i64) -> Id {
    new_set(false, of_range(loc, len))
}
extern "sysv64" fn cf_with_string(_a: usize, s: Id) -> Id {
    new_set(false, of_chars(&nsstr(s)))
}
pub(super) extern "sysv64" fn cf_mutable(_a: usize) -> Id {
    new_set(true, Arc::new(vec![0; WORDS]))
}
pub(super) extern "sysv64" fn cf_mcopy(_a: usize, o: Id) -> Id {
    new_set(true, charset(o))
}
extern "sysv64" fn cf_inverted(_a: usize, o: Id) -> Id {
    new_set(false, Arc::new(charset(o).iter().map(|w| !w).collect()))
}
pub(super) extern "sysv64" fn cf_invert(o: Id) {
    set_any::<Bits>(o, Arc::new(charset(o).iter().map(|w| !w).collect()))
}
pub(super) extern "sysv64" fn cf_add_range(o: Id, loc: i64, len: i64) {
    set_any(o, zip(&charset(o), &of_range(loc, len), |a, b| a | b))
}
pub(super) extern "sysv64" fn cf_del_range(o: Id, loc: i64, len: i64) {
    set_any(o, zip(&charset(o), &of_range(loc, len), |a, b| a & !b))
}
pub(super) extern "sysv64" fn cf_add_string(o: Id, s: Id) {
    set_any(o, zip(&charset(o), &of_chars(&nsstr(s)), |a, b| a | b))
}
pub(super) extern "sysv64" fn cf_del_string(o: Id, s: Id) {
    set_any(o, zip(&charset(o), &of_chars(&nsstr(s)), |a, b| a & !b))
}
pub(super) extern "sysv64" fn cf_union(o: Id, p: Id) {
    set_any(o, zip(&charset(o), &charset(p), |a, b| a | b))
}
pub(super) extern "sysv64" fn cf_intersect(o: Id, p: Id) {
    set_any(o, zip(&charset(o), &charset(p), |a, b| a & b))
}
extern "sysv64" fn cf_superset(o: Id, p: Id) -> u8 {
    charset(o).iter().zip(charset(p).iter()).all(|(a, b)| b & !a == 0) as u8
}
extern "sysv64" fn cf_plane(o: Id, p: i64) -> u8 {
    charset(o).iter().skip(p.max(0) as usize * 1024).take(1024).any(|w| *w != 0) as u8
}

// ---------------------------------------------------------------- NSRegularExpression (ICU)

struct Regex {
    h: usize,
}
// SAFETY: the ICU handle is only used while the owning object is locked or owned.
unsafe impl Send for Regex {}
impl Drop for Regex {
    fn drop(&mut self) {
        let f: extern "system" fn(usize) = icu_fn("uregex_close");
        f(self.h);
    }
}
fn icu_fn<F: Copy>(n: &str) -> F {
    const { assert!(size_of::<F>() == size_of::<usize>()) };
    let p = shims::cxx::icu(n);
    // SAFETY: F is a function pointer type matching the documented ICU signature.
    unsafe { std::mem::transmute_copy(&p) }
}
impl Regex {
    /// `opts` are NSRegularExpressionOptions.
    fn open(p: &str, opts: u64) -> Option<Regex> {
        let mut fl = 0u32;
        for (ns, icu) in [(1, 2), (2, 4), (4, 16), (8, 32), (16, 8), (32, 1), (64, 256)] {
            if opts & ns != 0 {
                fl |= icu;
            }
        }
        let u: Vec<u16> = p.encode_utf16().collect();
        let mut st = 0i32;
        let mut pe = [0u8; 128];
        let f: extern "system" fn(*const u16, i32, u32, *mut u8, *mut i32) -> usize = icu_fn("uregex_open");
        let h = f(u.as_ptr(), u.len() as i32, fl, pe.as_mut_ptr(), &mut st);
        (st <= 0 && h != 0).then_some(Regex { h })
    }
    /// All matches inside `r`: ranges of the groups 0…n.
    fn matches(&self, text: &[u16], r: NSRange, first: bool) -> Vec<Vec<NSRange>> {
        let mut st = 0i32;
        let set: extern "system" fn(usize, *const u16, i32, *mut i32) = icu_fn("uregex_setText");
        let region: extern "system" fn(usize, i32, i32, *mut i32) = icu_fn("uregex_setRegion");
        let next: extern "system" fn(usize, *mut i32) -> i8 = icu_fn("uregex_findNext");
        let groups: extern "system" fn(usize, *mut i32) -> i32 = icu_fn("uregex_groupCount");
        let start: extern "system" fn(usize, i32, *mut i32) -> i32 = icu_fn("uregex_start");
        let end: extern "system" fn(usize, i32, *mut i32) -> i32 = icu_fn("uregex_end");
        let t = if text.is_empty() { &[0u16][..] } else { text };
        set(self.h, t.as_ptr(), text.len() as i32, &mut st);
        let a = r.loc.min(text.len() as u64);
        let b = a.saturating_add(r.len).min(text.len() as u64);
        region(self.h, a as i32, b as i32, &mut st);
        let n = groups(self.h, &mut st);
        let mut v = Vec::new();
        while st <= 0 && next(self.h, &mut st) != 0 {
            let m = (0..=n)
                .map(|g| match start(self.h, g, &mut st) {
                    -1 => NSRange { loc: NSNOTFOUND, len: 0 },
                    s => NSRange { loc: s as u64, len: (end(self.h, g, &mut st) - s) as u64 },
                })
                .collect();
            v.push(m);
            if first {
                break;
            }
        }
        v
    }
    fn replace(&self, text: &[u16], r: NSRange, template: &str) -> String {
        let mut res = Vec::new();
        let mut pos = 0usize;
        for m in self.matches(text, r, false) {
            res.extend(&text[pos..m[0].loc as usize]);
            res.extend(expand(text, &m, template));
            pos = (m[0].loc + m[0].len) as usize;
        }
        res.extend(&text[pos..]);
        String::from_utf16_lossy(&res)
    }
}
/// `$1` and `\$` in replacement templates.
fn expand(text: &[u16], m: &[NSRange], t: &str) -> Vec<u16> {
    let mut v = Vec::new();
    let mut it = t.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\\' => v.extend(it.next().unwrap_or('\\').encode_utf16(&mut [0; 2]).iter()),
            '$' if it.peek().is_some_and(char::is_ascii_digit) => {
                let mut g = 0usize;
                while let Some(d) = it.peek().and_then(|c| c.to_digit(10)) {
                    if g > 0 && g * 10 + d as usize >= m.len() {
                        break;
                    }
                    g = g * 10 + d as usize;
                    it.next();
                }
                if let Some(r) = m.get(g).filter(|r| r.loc != NSNOTFOUND) {
                    v.extend(slice(text, *r));
                }
            }
            c => v.extend(c.encode_utf16(&mut [0; 2]).iter()),
        }
    }
    v
}
extern "sysv64" fn re_init(o: Id, _s: Sel, p: Id, opts: u64, err: *mut Id) -> Id {
    match Regex::open(&nsstr(p), opts) {
        Some(r) => {
            set_any(o, r);
            put(o, "pattern", p);
            o
        }
        None => {
            out(err, make_error("NSCocoaErrorDomain", 2048, &format!("Ungültiger regulärer Ausdruck „{}“.", nsstr(p))));
            release(o);
            0
        }
    }
}
extern "sysv64" fn re_new(c: usize, _s: Sel, p: Id, opts: u64, err: *mut Id) -> Id {
    ar(re_init(send0(c, sel!("alloc")), 0, p, opts, err))
}
extern "sysv64" fn re_pattern(o: Id, _s: Sel) -> Id {
    get(o, "pattern")
}
fn re_run(o: Id, s: Id, r: NSRange, first: bool) -> Vec<Vec<NSRange>> {
    let u = units(s);
    any(o, |x: &mut Regex| x.matches(&u, r, first)).unwrap_or_default()
}
fn result(m: Vec<NSRange>) -> Id {
    obj("NSTextCheckingResult", m)
}
extern "sysv64" fn re_all(o: Id, _s: Sel, s: Id, _opt: u64, r: NSRange) -> Id {
    let v: Vec<Id> = re_run(o, s, r, false).into_iter().map(result).collect();
    arr(&v)
}
extern "sysv64" fn re_first(o: Id, _s: Sel, s: Id, _opt: u64, r: NSRange) -> Id {
    re_run(o, s, r, true).into_iter().next().map_or(0, result)
}
extern "sysv64" fn re_count(o: Id, _s: Sel, s: Id, _opt: u64, r: NSRange) -> u64 {
    re_run(o, s, r, false).len() as u64
}
extern "sysv64" fn re_first_range(o: Id, _s: Sel, s: Id, _opt: u64, r: NSRange) -> NSRange {
    re_run(o, s, r, true).first().map_or(NSRange { loc: NSNOTFOUND, len: 0 }, |m| m[0])
}
extern "sysv64" fn re_enum(o: Id, _s: Sel, s: Id, _opt: u64, r: NSRange, block: usize) {
    let mut stop = 0u8;
    for m in re_run(o, s, r, false) {
        // SAFETY: block `void (^)(NSTextCheckingResult *, NSMatchingFlags, BOOL *)`.
        unsafe {
            let f: extern "sysv64" fn(usize, Id, u64, *mut u8) = std::mem::transmute(*((block + 16) as *const usize));
            f(block, result(m), 0, &mut stop);
        }
        if stop != 0 {
            break;
        }
    }
}
extern "sysv64" fn re_replace(o: Id, _s: Sel, s: Id, _opt: u64, r: NSRange, t: Id) -> Id {
    let (u, t) = (units(s), nsstr(t));
    str_ar(&any(o, |x: &mut Regex| x.replace(&u, r, &t)).unwrap_or_default())
}
extern "sysv64" fn tr_range(o: Id, _s: Sel) -> NSRange {
    tr_range_at(o, 0, 0)
}
extern "sysv64" fn tr_range_at(o: Id, _s: Sel, i: usize) -> NSRange {
    any(o, |v: &mut Vec<NSRange>| v.get(i).copied()).flatten().unwrap_or(NSRange { loc: NSNOTFOUND, len: 0 })
}
extern "sysv64" fn tr_count(o: Id, _s: Sel) -> usize {
    any(o, |v: &mut Vec<NSRange>| v.len()).unwrap_or(0)
}

// ---------------------------------------------------------------- NSFileManager, NSFileHandle

extern "sysv64" fn fm_default(_c: usize, _s: Sel) -> Id {
    shared("NSFileManager", || create_instance(host_class("NSFileManager"), 0))
}
extern "sysv64" fn fm_cwd(_o: Id, _s: Sel) -> Id {
    str_ar(&cwd())
}
extern "sysv64" fn fm_chdir(_o: Id, _s: Sel, p: Id) -> i8 {
    std::env::set_current_dir(to_win(&nsstr(p))).is_ok() as i8
}
extern "sysv64" fn fm_exists(_o: Id, _s: Sel, p: Id) -> i8 {
    (p != 0 && to_win(&nsstr(p)).exists()) as i8
}
extern "sysv64" fn fm_exists_dir(_o: Id, _s: Sel, p: Id, d: *mut u8) -> i8 {
    let w = to_win(&nsstr(p));
    out(d, w.is_dir() as u8);
    w.exists() as i8
}
extern "sysv64" fn fm_attrs(_o: Id, _s: Sel, p: Id, err: *mut Id) -> Id {
    let p = nsstr(p);
    let Some(m) = check(std::fs::symlink_metadata(to_win(&p)), &p, false, err) else { return 0 };
    let t = if m.file_type().is_symlink() {
        "NSFileTypeSymbolicLink"
    } else if m.is_dir() {
        "NSFileTypeDirectory"
    } else {
        "NSFileTypeRegular"
    };
    let mode = if m.is_dir() { 0o755 } else { 0o644 };
    ar(new_dict(&[
        (str_ar("NSFileType"), str_ar(t)),
        (str_ar("NSFileSize"), num_ar(Num::I(m.len() as i64))),
        (str_ar("NSFileCreationDate"), ns_date(m.created())),
        (str_ar("NSFileModificationDate"), ns_date(m.modified())),
        (str_ar("NSFilePosixPermissions"), num_ar(Num::I(mode))),
    ]))
}
extern "sysv64" fn fm_set_attrs(_o: Id, _s: Sel, _a: Id, _p: Id, _err: *mut Id) -> i8 {
    1
}
fn list(p: &str, err: *mut Id) -> Option<Vec<String>> {
    let rd = check(std::fs::read_dir(to_win(p)), p, false, err)?;
    let mut v: Vec<String> = rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    Some(v)
}
extern "sysv64" fn fm_list(_o: Id, _s: Sel, p: Id, err: *mut Id) -> Id {
    list(&nsstr(p), err).map_or(0, strs)
}
extern "sysv64" fn fm_list_url(_o: Id, _s: Sel, u: Id, _keys: Id, opts: u64, err: *mut Id) -> Id {
    let p = url_path(u);
    let Some(v) = list(&p, err) else { return 0 };
    let v: Vec<Id> = v.iter().filter(|n| opts & 4 == 0 || !n.starts_with('.')).map(|n| new_url(file_url(&format!("{p}/{n}"), None))).collect();
    arr(&v)
}
fn mkdir(p: &str, all: bool, err: *mut Id) -> i8 {
    let w = to_win(p);
    check(if all { std::fs::create_dir_all(w) } else { std::fs::create_dir(w) }, p, true, err).is_some() as i8
}
extern "sysv64" fn fm_mkdir(_o: Id, _s: Sel, p: Id, all: u64, _a: Id, err: *mut Id) -> i8 {
    mkdir(&nsstr(p), all & 0xFF != 0, err)
}
extern "sysv64" fn fm_mkdir_url(_o: Id, _s: Sel, u: Id, all: u64, _a: Id, err: *mut Id) -> i8 {
    mkdir(&url_path(u), all & 0xFF != 0, err)
}
fn remove(p: &str, err: *mut Id) -> i8 {
    let w = to_win(p);
    let r = std::fs::symlink_metadata(&w).and_then(|m| if m.is_dir() { std::fs::remove_dir_all(&w) } else { std::fs::remove_file(&w) });
    check(r, p, true, err).is_some() as i8
}
extern "sysv64" fn fm_remove(_o: Id, _s: Sel, p: Id, err: *mut Id) -> i8 {
    remove(&nsstr(p), err)
}
extern "sysv64" fn fm_remove_url(_o: Id, _s: Sel, u: Id, err: *mut Id) -> i8 {
    remove(&url_path(u), err)
}
fn copy(a: &str, b: &str, mv: bool, err: *mut Id) -> i8 {
    let (x, y) = (to_win(a), to_win(b));
    let r = if y.exists() {
        Err(std::io::ErrorKind::AlreadyExists.into())
    } else if mv {
        std::fs::rename(x, y)
    } else {
        std::fs::copy(x, y).map(|_| ())
    };
    check(r, b, true, err).is_some() as i8
}
extern "sysv64" fn fm_copy(_o: Id, _s: Sel, a: Id, b: Id, err: *mut Id) -> i8 {
    copy(&nsstr(a), &nsstr(b), false, err)
}
extern "sysv64" fn fm_move(_o: Id, _s: Sel, a: Id, b: Id, err: *mut Id) -> i8 {
    copy(&nsstr(a), &nsstr(b), true, err)
}
extern "sysv64" fn fm_copy_url(_o: Id, _s: Sel, a: Id, b: Id, err: *mut Id) -> i8 {
    copy(&url_path(a), &url_path(b), false, err)
}
extern "sysv64" fn fm_move_url(_o: Id, _s: Sel, a: Id, b: Id, err: *mut Id) -> i8 {
    copy(&url_path(a), &url_path(b), true, err)
}
extern "sysv64" fn fm_contents(_o: Id, _s: Sel, p: Id) -> Id {
    std::fs::read(to_win(&nsstr(p))).map_or(0, data_ar)
}
extern "sysv64" fn fm_create(_o: Id, _s: Sel, p: Id, d: Id, _a: Id) -> i8 {
    std::fs::write(to_win(&nsstr(p)), data_bytes(d)).is_ok() as i8
}
extern "sysv64" fn fm_readable(_o: Id, _s: Sel, p: Id) -> i8 {
    to_win(&nsstr(p)).exists() as i8
}
extern "sysv64" fn fm_tmp(_o: Id, _s: Sel) -> Id {
    new_url(file_url(&to_guest(&std::env::temp_dir()), Some(true)))
}
extern "sysv64" fn fm_home(_o: Id, _s: Sel) -> Id {
    new_url(file_url(&home(), Some(true)))
}
/// NSSearchPathDirectory → Windows folder (below the user profile).
fn search_dir(d: u64) -> Option<String> {
    let env = |k: &str| to_guest(Path::new(&std::env::var(k).unwrap_or_default()));
    Some(match d {
        5 => env("APPDATA"),
        9 => home() + "/Documents",
        12 => home() + "/Desktop",
        13 => env("LOCALAPPDATA") + "/Machdock/Caches",
        14 => env("APPDATA"),
        15 => home() + "/Downloads",
        17 => home() + "/Videos",
        18 => home() + "/Music",
        19 => home() + "/Pictures",
        1 => env("ProgramFiles"),
        _ => return None,
    })
}
extern "sysv64" fn fm_urls(_o: Id, _s: Sel, d: u64, _m: u64) -> Id {
    let v: Vec<Id> = search_dir(d).map(|p| new_url(file_url(&p, Some(true)))).into_iter().collect();
    arr(&v)
}
extern "sysv64" fn c_search_paths(d: u64, _m: u64, _tilde: u64) -> Id {
    strs(search_dir(d))
}

enum Handle {
    Fd(i32),
    File(std::fs::File),
}
extern "sysv64" fn fh_std(_c: usize, s: Sel) -> Id {
    let (n, k) = match sel_name(s).as_str() {
        "fileHandleWithStandardInput" => (0, "fh0"),
        "fileHandleWithStandardOutput" => (1, "fh1"),
        _ => (2, "fh2"),
    };
    shared(k, || {
        let o = create_instance(host_class("NSFileHandle"), 0);
        set_any(o, Handle::Fd(n));
        o
    })
}
extern "sysv64" fn fh_open(_c: usize, s: Sel, p: Id) -> Id {
    let w = to_win(&nsstr(p));
    let n = sel_name(s);
    let f = match n.as_str() {
        "fileHandleForReadingAtPath:" => std::fs::File::open(w),
        "fileHandleForWritingAtPath:" => std::fs::OpenOptions::new().write(true).open(w),
        _ => std::fs::OpenOptions::new().read(true).write(true).open(w),
    };
    f.map_or(0, |f| obj("NSFileHandle", Handle::File(f)))
}
extern "sysv64" fn fh_open_url(_c: usize, s: Sel, u: Id, err: *mut Id) -> Id {
    let w = to_win(&url_path(u));
    let n = sel_name(s);
    let r = match n.as_str() {
        "fileHandleForReadingFromURL:error:" => std::fs::File::open(&w),
        "fileHandleForWritingToURL:error:" => std::fs::OpenOptions::new().write(true).open(&w),
        _ => std::fs::OpenOptions::new().read(true).write(true).open(&w),
    };
    match r {
        Ok(f) => obj("NSFileHandle", Handle::File(f)),
        Err(e) => {
            if !err.is_null() {
                let code = if e.kind() == std::io::ErrorKind::NotFound { 4 } else { 257 };
                // SAFETY: NSError** of the caller.
                unsafe { *err = make_error("NSCocoaErrorDomain", code, &e.to_string()) };
            }
            0
        }
    }
}
fn fh_part(o: Id, n: usize) -> Option<Vec<u8>> {
    use std::io::Read;
    any(o, |h: &mut Handle| match h {
        Handle::File(f) => {
            let mut b = Vec::new();
            f.take(n as u64).read_to_end(&mut b).ok().map(|_| b)
        }
        _ => Some(Vec::new()),
    })
    .flatten()
}
extern "sysv64" fn fh_read_n(o: Id, _s: Sel, n: usize) -> Id {
    ar(new_data(host_class("NSData"), fh_part(o, n).unwrap_or_default()))
}
extern "sysv64" fn fh_read_up(o: Id, s: Sel, n: usize, _err: *mut Id) -> Id {
    fh_read_n(o, s, n)
}
extern "sysv64" fn fh_read_end(o: Id, s: Sel, _err: *mut Id) -> Id {
    fh_read_n(o, s, isize::MAX as usize)
}
extern "sysv64" fn fh_seek(o: Id, _s: Sel, at: u64) {
    use std::io::Seek;
    any(o, |h: &mut Handle| {
        if let Handle::File(f) = h {
            let _ = f.seek(std::io::SeekFrom::Start(at));
        }
    });
}
extern "sysv64" fn fh_seek_err(o: Id, s: Sel, at: u64, _err: *mut Id) -> i8 {
    fh_seek(o, s, at);
    1
}
extern "sysv64" fn fh_offset(o: Id, _s: Sel) -> u64 {
    use std::io::Seek;
    any(o, |h: &mut Handle| if let Handle::File(f) = h { f.stream_position().unwrap_or(0) } else { 0 }).unwrap_or(0)
}
extern "sysv64" fn fh_write_err(o: Id, s: Sel, d: Id, _err: *mut Id) -> i8 {
    fh_write(o, s, d);
    1
}
extern "sysv64" fn fh_close(o: Id, _s: Sel, _err: *mut Id) -> i8 {
    if any(o, |h: &mut Handle| matches!(h, Handle::File(_))) == Some(true) {
        set_any(o, Handle::Fd(-1));
    }
    1
}
extern "sysv64" fn fh_write(o: Id, _s: Sel, d: Id) {
    use std::io::Write;
    let b = data_bytes(d);
    let fd = any(o, |h: &mut Handle| match h {
        Handle::Fd(n) => Some(*n),
        Handle::File(f) => {
            let _ = f.write_all(&b);
            None
        }
    });
    if let Some(Some(fd)) = fd {
        shims::with(|s| {
            let so = shims::STDOUTP.get();
            s.flush_file(so);
            let _ = s.fd_write(fd, &b);
        });
    }
}
extern "sysv64" fn fh_read_all(o: Id, _s: Sel) -> Id {
    use std::io::Read;
    let mut v = Vec::new();
    let std_in = any(o, |h: &mut Handle| match h {
        Handle::Fd(n) => *n == 0,
        Handle::File(f) => {
            let _ = f.read_to_end(&mut v);
            false
        }
    });
    if std_in == Some(true) {
        let _ = std::io::stdin().read_to_end(&mut v);
    }
    data_ar(v)
}
extern "sysv64" fn fh_fd(o: Id, _s: Sel) -> i32 {
    any(o, |h: &mut Handle| if let Handle::Fd(n) = h { *n } else { -1 }).unwrap_or(-1)
}
extern "sysv64" fn fh_seek_end(o: Id, _s: Sel) -> u64 {
    use std::io::Seek;
    any(o, |h: &mut Handle| if let Handle::File(f) = h { f.seek(std::io::SeekFrom::End(0)).unwrap_or(0) } else { 0 }).unwrap_or(0)
}

fn walk(p: &str, opts: u64, v: &mut Vec<String>) {
    for n in list(p, std::ptr::null_mut()).unwrap_or_default() {
        if opts & 4 != 0 && n.starts_with('.') {
            continue;
        }
        let f = format!("{}/{n}", p.trim_end_matches('/'));
        let dir = std::fs::symlink_metadata(to_win(&f)).is_ok_and(|m| m.is_dir());
        v.push(f.clone());
        if dir && opts & 1 == 0 && !(opts & 2 != 0 && n.ends_with(".app")) {
            walk(&f, opts, v);
        }
    }
}
extern "sysv64" fn fm_enum_url(_o: Id, _s: Sel, u: Id, _keys: Id, opts: u64, _h: usize) -> Id {
    let mut v = Vec::new();
    walk(&url_path(u), opts, &mut v);
    let v: Vec<Id> = v.iter().map(|p| new_url(file_url(p, None))).collect();
    enumerator_of("NSDirectoryEnumerator", &v)
}
extern "sysv64" fn fm_enum_path(_o: Id, _s: Sel, p: Id) -> Id {
    let root = nsstr(p);
    let mut v = Vec::new();
    walk(&root, 0, &mut v);
    let cut = root.trim_end_matches('/').len() + 1;
    let v: Vec<Id> = v.iter().map(|p| str_ar(p.get(cut..).unwrap_or(p))).collect();
    enumerator_of("NSDirectoryEnumerator", &v)
}

// ---------------------------------------------------------------- locks, operations

struct Lock(Box<[u64; 8]>);
fn lock_addr(o: Id) -> usize {
    if let Some(a) = any(o, |l: &mut Lock| l.0.as_mut_ptr() as usize) {
        return a;
    }
    set_any(o, Lock(Box::new([0; 8])));
    lock_addr(o)
}
extern "sysv64" fn l_init(o: Id, _s: Sel) -> Id {
    lock_addr(o);
    o
}
extern "sysv64" fn l_lock(o: Id, _s: Sel) {
    shims::darwin::s_mutex_lock(lock_addr(o));
}
extern "sysv64" fn l_unlock(o: Id, _s: Sel) {
    shims::darwin::s_mutex_unlock(lock_addr(o));
}
extern "sysv64" fn l_try(o: Id, _s: Sel) -> i8 {
    (shims::darwin::s_mutex_trylock(lock_addr(o)) == 0) as i8
}
extern "sysv64" fn ignore1(_o: Id, _s: Sel, _a: usize) {}
extern "sysv64" fn zero(_o: Id, _s: Sel) -> usize {
    0
}
extern "sysv64" fn put_name(o: Id, _s: Sel, v: Id) {
    put(o, "name", v)
}
extern "sysv64" fn get_name(o: Id, _s: Sel) -> Id {
    get(o, "name")
}
// ---------------------------------------------------------------- NSTask (not available)

extern "sysv64" fn task_launch(_o: Id, _s: Sel, err: *mut Id) -> i8 {
    out(err, make_error("NSPOSIXErrorDomain", 2, "Andere Mac-Programme können unter Machdock nicht gestartet werden."));
    0
}
extern "sysv64" fn task_status(_o: Id, _s: Sel) -> i32 {
    127
}
extern "sysv64" fn pipe_handle(o: Id, _s: Sel) -> Id {
    if get(o, "fh") == 0 {
        put(o, "fh", obj("NSFileHandle", Handle::Fd(-1)));
    }
    get(o, "fh")
}

// ---------------------------------------------------------------- NSSet, NSEnumerator

fn set_from(cls: usize, items: &[Id]) -> Id {
    fill_set(create_instance(cls, 0), items)
}
fn fill_set(o: Id, items: &[Id]) -> Id {
    let mut v: Vec<Id> = Vec::new();
    let mut seen: HashMap<u64, Vec<Id>> = HashMap::new();
    for &i in items {
        let b = seen.entry(send0(i, sel!("hash")) as u64).or_default();
        if !b.iter().any(|&x| objects_equal(x, i)) {
            b.push(i);
            v.push(retain(i));
        }
    }
    rt(|r| r.payload.insert(o, Payload::Array(v)));
    o
}
extern "sysv64" fn se_init(o: Id, _s: Sel) -> Id {
    fill_set(o, &[])
}
extern "sysv64" fn se_new(c: usize, _s: Sel) -> Id {
    ar(set_from(c, &[]))
}
extern "sysv64" fn se_init_arr(o: Id, _s: Sel, a: Id) -> Id {
    fill_set(o, &array_items(a))
}
extern "sysv64" fn se_with_arr(c: usize, _s: Sel, a: Id) -> Id {
    ar(set_from(c, &array_items(a)))
}
extern "sysv64" fn se_with_obj(c: usize, _s: Sel, a: Id) -> Id {
    ar(set_from(c, &[a]))
}
extern "sysv64" fn se_init_objs(o: Id, _s: Sel, p: *const Id, n: usize) -> Id {
    // SAFETY: guest array of n objects.
    let v = if n == 0 { vec![] } else { unsafe { std::slice::from_raw_parts(p, n) }.to_vec() };
    fill_set(o, &v)
}
fn find_in(o: Id, x: Id) -> Option<Id> {
    array_items(o).into_iter().find(|&i| objects_equal(i, x))
}
extern "sysv64" fn se_member(o: Id, _s: Sel, x: Id) -> Id {
    find_in(o, x).unwrap_or(0)
}
extern "sysv64" fn se_contains(o: Id, _s: Sel, x: Id) -> i8 {
    find_in(o, x).is_some() as i8
}
extern "sysv64" fn se_all(o: Id, _s: Sel) -> Id {
    arr(&array_items(o))
}
extern "sysv64" fn se_any(o: Id, _s: Sel) -> Id {
    array_items(o).first().copied().unwrap_or(0)
}
extern "sysv64" fn se_add(o: Id, _s: Sel, x: Id) {
    if x != 0 && find_in(o, x).is_none() {
        retain(x);
        rt(|r| {
            if let Some(Payload::Array(v)) = r.payload.get_mut(&o) {
                v.push(x);
            }
        });
    }
}
extern "sysv64" fn se_remove(o: Id, _s: Sel, x: Id) {
    let Some(f) = find_in(o, x) else { return };
    rt(|r| {
        if let Some(Payload::Array(v)) = r.payload.get_mut(&o) {
            v.retain(|&i| i != f);
        }
    });
    release(f);
}
extern "sysv64" fn se_equal(o: Id, _s: Sel, p: Id) -> i8 {
    let (a, b) = (array_items(o), array_items(p));
    (a.len() == b.len() && a.iter().all(|&x| b.iter().any(|&y| objects_equal(x, y)))) as i8
}
extern "sysv64" fn se_copy(o: Id, _s: Sel, _z: usize) -> Id {
    set_from(host_class("NSSet"), &array_items(o))
}
extern "sysv64" fn se_mcopy(o: Id, _s: Sel, _z: usize) -> Id {
    set_from(host_class("NSMutableSet"), &array_items(o))
}
extern "sysv64" fn cf_set_values(o: Id, p: *mut Id) {
    for (i, x) in array_items(o).into_iter().enumerate() {
        // SAFETY: guest buffer for all members.
        unsafe { *p.add(i) = x };
    }
}
fn enumerator(items: &[Id]) -> Id {
    enumerator_of("NSEnumerator", items)
}
fn enumerator_of(cls: &str, items: &[Id]) -> Id {
    let e = obj(cls, 0usize);
    put(e, "items", arr(items));
    e
}
extern "sysv64" fn en_next(o: Id, _s: Sel) -> Id {
    let items = array_items(get(o, "items"));
    any(o, |i: &mut usize| {
        *i += 1;
        items.get(*i - 1).copied().unwrap_or(0)
    })
    .unwrap_or(0)
}
extern "sysv64" fn en_fast(o: Id, _s: Sel, st: *mut u64, buf: *mut Id, _len: u64) -> u64 {
    let x = en_next(o, 0);
    // SAFETY: NSFastEnumerationState (state, itemsPtr, mutationsPtr) and a buffer with ≥ 1 slot.
    unsafe {
        if *st == 0 {
            *st = 1;
            *st.add(2) = st.add(3) as u64;
        }
        *st.add(1) = buf as u64;
        if x == 0 {
            return 0;
        }
        *buf = x;
    }
    1
}
extern "sysv64" fn en_all(o: Id, _s: Sel) -> Id {
    let items = array_items(get(o, "items"));
    let at = any(o, |i: &mut usize| std::mem::replace(i, usize::MAX >> 1)).unwrap_or(0);
    arr(items.get(at..).unwrap_or(&[]))
}
extern "sysv64" fn co_objects(o: Id, _s: Sel) -> Id {
    enumerator(&array_items(o))
}
extern "sysv64" fn di_keys(o: Id, _s: Sel) -> Id {
    let v: Vec<Id> = dict_entries(o).iter().map(|e| e.0).collect();
    enumerator(&v)
}
extern "sysv64" fn di_objects(o: Id, _s: Sel) -> Id {
    let v: Vec<Id> = dict_entries(o).iter().map(|e| e.1).collect();
    enumerator(&v)
}
extern "sysv64" fn di_get_all(o: Id, _s: Sel, objs: *mut Id, keys: *mut Id, n: usize) {
    for (i, (k, v)) in dict_entries(o).into_iter().take(n).enumerate() {
        // SAFETY: optional guest buffers with n slots.
        unsafe {
            if !objs.is_null() {
                *objs.add(i) = v;
            }
            if !keys.is_null() {
                *keys.add(i) = k;
            }
        }
    }
}
extern "sysv64" fn di_enum(o: Id, _s: Sel, block: usize) {
    let mut stop = 0u8;
    for (k, v) in dict_entries(o) {
        // SAFETY: block `void (^)(id key, id obj, BOOL *stop)`.
        unsafe {
            let f: extern "sysv64" fn(usize, Id, Id, *mut u8) = std::mem::transmute(*((block + 16) as *const usize));
            f(block, k, v, &mut stop);
        }
        if stop != 0 {
            break;
        }
    }
}
extern "sysv64" fn di_equal(o: Id, _s: Sel, p: Id) -> i8 {
    let (a, b) = (dict_entries(o), dict_entries(p));
    (o == p || is_kind(p, "NSDictionary") && a.len() == b.len() && a.iter().all(|&(k, v)| objects_equal(v, dict_get(p, k)))) as i8
}
extern "sysv64" fn di_hash(o: Id, _s: Sel) -> u64 {
    dict_entries(o).len() as u64
}
extern "sysv64" fn co_enum(o: Id, _s: Sel, block: usize) {
    let mut stop = 0u8;
    let is_set = is_kind(o, "NSSet");
    for (i, x) in array_items(o).into_iter().enumerate() {
        // SAFETY: block `void (^)(id, [NSUInteger,] BOOL *)`.
        unsafe {
            let p = *((block + 16) as *const usize);
            if is_set {
                let f: extern "sysv64" fn(usize, Id, *mut u8) = std::mem::transmute(p);
                f(block, x, &mut stop);
            } else {
                let f: extern "sysv64" fn(usize, Id, usize, *mut u8) = std::mem::transmute(p);
                f(block, x, i, &mut stop);
            }
        }
        if stop != 0 {
            break;
        }
    }
}
extern "sysv64" fn ar_get(o: Id, _s: Sel, buf: *mut Id, r: NSRange) {
    for (i, x) in array_items(o).into_iter().skip(r.loc as usize).take(r.len as usize).enumerate() {
        // SAFETY: guest buffer with r.len slots.
        unsafe { *buf.add(i) = x };
    }
}
extern "sysv64" fn ar_sub(o: Id, _s: Sel, r: NSRange) -> Id {
    let v: Vec<Id> = array_items(o).into_iter().skip(r.loc as usize).take(r.len as usize).collect();
    arr(&v)
}

// ---------------------------------------------------------------- property lists, JSON

pub fn to_plist(o: Id) -> Option<plist::Value> {
    if is_str(o) {
        return Some(plist::Value::String(nsstr(o)));
    }
    if let Some(n) = num_of(o) {
        return Some(if is_kind(o, "NSDate") {
            let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs_f64(n.f().max(0.0));
            plist::Value::Date(t.into())
        } else {
            match n {
                Num::I(i) => plist::Value::Integer(i.into()),
                Num::U(i) => plist::Value::Integer(i.into()),
                Num::D(d) => plist::Value::Real(d),
                Num::B(b) => plist::Value::Boolean(b),
            }
        });
    }
    if is_kind(o, "NSDictionary") {
        let mut d = plist::Dictionary::new();
        for (k, v) in dict_entries(o) {
            d.insert(nsstr(k), to_plist(v)?);
        }
        return Some(plist::Value::Dictionary(d));
    }
    if is_kind(o, "NSArray") {
        return array_items(o).into_iter().map(to_plist).collect::<Option<Vec<_>>>().map(plist::Value::Array);
    }
    is_kind(o, "NSData").then(|| plist::Value::Data(data_bytes(o)))
}
fn from_plist(v: &plist::Value) -> Id {
    match v {
        plist::Value::Data(d) => data_ar(d.clone()),
        plist::Value::Date(d) => {
            let t: std::time::SystemTime = (*d).into();
            ns_date(Ok(t))
        }
        plist::Value::Array(a) => {
            let v: Vec<Id> = a.iter().map(from_plist).collect();
            arr(&v)
        }
        plist::Value::Dictionary(d) => {
            let e: Vec<(Id, Id)> = d.iter().map(|(k, v)| (str_ar(k), from_plist(v))).collect();
            ar(new_dict(&e))
        }
        v => plist_to_obj(v),
    }
}
extern "sysv64" fn pl_read(_c: usize, _s: Sel, d: Id, _o: u64, fmt: *mut u64, err: *mut Id) -> Id {
    out(fmt, 100);
    match plist::Value::from_reader(std::io::Cursor::new(data_bytes(d))) {
        Ok(v) => from_plist(&v),
        Err(e) => {
            out(err, make_error("NSCocoaErrorDomain", 3840, &e.to_string()));
            0
        }
    }
}
extern "sysv64" fn pl_write(_c: usize, _s: Sel, o: Id, fmt: u64, _opt: u64, err: *mut Id) -> Id {
    let mut b = Vec::new();
    let ok = to_plist(o).is_some_and(|v| if fmt == 200 { v.to_writer_binary(&mut b) } else { v.to_writer_xml(&mut b) }.is_ok());
    if ok {
        return data_ar(b);
    }
    out(err, make_error("NSCocoaErrorDomain", 3851, "Kein gültiges Property-List-Objekt."));
    0
}
fn dict_file(p: &str) -> Option<Id> {
    if p == "/System/Library/CoreServices/SystemVersion.plist" {
        let s = |t| str_ar(t);
        return Some(ar(new_dict(&[
            (s("ProductName"), s("Mac OS X")),
            (s("ProductVersion"), s(&os_version_text())),
            (s("ProductUserVisibleVersion"), s(&os_version_text())),
            (s("ProductBuildVersion"), s("18D109")),
        ])));
    }
    let v = plist::Value::from_file(to_win(p)).ok()?;
    v.as_dictionary().is_some().then(|| from_plist(&v))
}
extern "sysv64" fn di_file(_c: usize, _s: Sel, p: Id) -> Id {
    dict_file(&nsstr(p)).unwrap_or(0)
}
/// Takes the place of the object that `alloc` made.
fn di_instead(o: Id, d: Option<Id>) -> Id {
    release(o);
    d.map_or(0, retain)
}
extern "sysv64" fn di_init_file(o: Id, _s: Sel, p: Id) -> Id {
    di_instead(o, dict_file(&nsstr(p)))
}
extern "sysv64" fn di_init_url(o: Id, _s: Sel, p: Id) -> Id {
    di_instead(o, dict_file(&url_path(p)))
}
extern "sysv64" fn di_url(_c: usize, _s: Sel, p: Id) -> Id {
    dict_file(&url_path(p)).unwrap_or(0)
}
/// Large lists (tens of thousands of entries) are common: objects are made in batches, equal keys
/// share one string. Returns an autoreleased object.
fn from_json(v: &serde_json::Value) -> Id {
    use serde_json::Value::*;
    if !matches!(v, Array(_) | Object(_)) {
        return from_json_small(v);
    }
    struct Make<'a> {
        b: Batch,
        str: usize,
        num: usize,
        arr: usize,
        dict: usize,
        null: Id,
        keys: HashMap<&'a str, (Id, usize)>,
    }
    impl<'a> Make<'a> {
        fn text(&mut self, s: &str) -> Id {
            self.b.add(self.str, Payload::Str(super::foundation::StrBuf::new(s.to_string())))
        }
        fn make(&mut self, v: &'a serde_json::Value) -> Id {
            match v {
                Null => retain(self.null),
                Bool(b) => retain(super::cf::boolean(*b)),
                Number(n) => {
                    let n = n.as_i64().map(Num::I).or(n.as_u64().map(Num::U)).unwrap_or(Num::D(n.as_f64().unwrap_or(0.0)));
                    self.b.add(self.num, Payload::Num(n))
                }
                String(s) => self.text(s),
                Array(a) => {
                    let v = a.iter().map(|x| self.make(x)).collect();
                    self.b.add(self.arr, Payload::Array(v))
                }
                Object(m) => {
                    let e = m
                        .iter()
                        .map(|(k, x)| {
                            let id = match self.keys.get_mut(k.as_str()) {
                                Some(e) => {
                                    e.1 += 1;
                                    e.0
                                }
                                None => {
                                    let id = self.text(k);
                                    self.keys.insert(k, (id, 1));
                                    id
                                }
                            };
                            (id, self.make(x))
                        })
                        .collect();
                    self.b.add(self.dict, Payload::Dict(e))
                }
            }
        }
    }
    let [str, num, arr, dict] = ["NSString", "NSNumber", "NSArray", "NSDictionary"].map(host_class);
    let mut m = Make { b: Batch::new(), str, num, arr, dict, null: null_obj(), keys: HashMap::new() };
    let o = m.make(v);
    m.b.finish();
    rt(|r| {
        for (id, n) in m.keys.values() {
            if let Some(c) = r.rc.get_mut(id) {
                *c += n - 1;
            }
        }
    });
    ar(o)
}
fn from_json_small(v: &serde_json::Value) -> Id {
    use serde_json::Value::*;
    match v {
        Null => null_obj(),
        Bool(b) => num_ar(Num::B(*b)),
        Number(n) => num_ar(n.as_i64().map(Num::I).or(n.as_u64().map(Num::U)).unwrap_or(Num::D(n.as_f64().unwrap_or(0.0)))),
        String(s) => str_ar(s),
        Array(a) => {
            let v: Vec<Id> = a.iter().map(from_json).collect();
            arr(&v)
        }
        Object(m) => {
            let e: Vec<(Id, Id)> = m.iter().map(|(k, v)| (str_ar(k), from_json(v))).collect();
            ar(new_dict(&e))
        }
    }
}
fn to_json(o: Id) -> Option<serde_json::Value> {
    use serde_json::Value;
    if is_str(o) {
        return Some(Value::String(nsstr(o)));
    }
    if let Some(n) = num_of(o) {
        return Some(match n {
            Num::I(i) => i.into(),
            Num::U(i) => i.into(),
            Num::D(d) => Value::from(d),
            Num::B(b) => b.into(),
        });
    }
    if is_kind(o, "NSDictionary") {
        return dict_entries(o).into_iter().map(|(k, v)| Some((nsstr(k), to_json(v)?))).collect::<Option<serde_json::Map<_, _>>>().map(Value::Object);
    }
    if is_kind(o, "NSArray") {
        return array_items(o).into_iter().map(to_json).collect::<Option<Vec<_>>>().map(Value::Array);
    }
    is_kind(o, "NSNull").then_some(Value::Null)
}
extern "sysv64" fn js_read(_c: usize, _s: Sel, d: Id, _o: u64, err: *mut Id) -> Id {
    match serde_json::from_slice(&data_bytes(d)) {
        Ok(v) => from_json(&v),
        Err(e) => {
            out(err, make_error("NSCocoaErrorDomain", 3840, &e.to_string()));
            0
        }
    }
}
extern "sysv64" fn js_write(_c: usize, _s: Sel, o: Id, opt: u64, err: *mut Id) -> Id {
    let b = to_json(o).and_then(|v| if opt & 1 != 0 { serde_json::to_vec_pretty(&v) } else { serde_json::to_vec(&v) }.ok());
    match b {
        Some(b) => data_ar(b),
        None => {
            out(err, make_error("NSCocoaErrorDomain", 3852, "Kein gültiges JSON-Objekt."));
            0
        }
    }
}
extern "sysv64" fn js_valid(_c: usize, _s: Sel, o: Id) -> i8 {
    to_json(o).is_some() as i8
}

// ---------------------------------------------------------------- dates, locale

pub fn date_ar(unix: f64) -> Id {
    ar(new_num(host_class("NSDate"), Num::D(unix)))
}
const REF: f64 = 978_307_200.0;
extern "sysv64" fn d_init_ref(o: Id, _s: Sel, t: f64) -> Id {
    set_num(o, Num::D(t + REF))
}
extern "sysv64" fn d_init_unix(o: Id, _s: Sel, t: f64) -> Id {
    set_num(o, Num::D(t))
}
pub(super) fn unix(o: Id) -> f64 {
    num_of(o).map_or(0.0, |n| n.f())
}
extern "sysv64" fn d_ref(o: Id, _s: Sel) -> f64 {
    unix(o) - REF
}
extern "sysv64" fn d_with_unix(_c: usize, _s: Sel, t: f64) -> Id {
    date_ar(t)
}
extern "sysv64" fn d_with_ref(_c: usize, _s: Sel, t: f64) -> Id {
    date_ar(t + REF)
}
extern "sysv64" fn d_with_now(_c: usize, _s: Sel, t: f64) -> Id {
    date_ar(now_unix() + t)
}
extern "sysv64" fn d_adding(o: Id, _s: Sel, t: f64) -> Id {
    date_ar(unix(o) + t)
}
extern "sysv64" fn d_compare(o: Id, _s: Sel, p: Id) -> i64 {
    unix(o).total_cmp(&unix(p)) as i64
}
extern "sysv64" fn d_equal(o: Id, _s: Sel, p: Id) -> i8 {
    (is_kind(p, "NSDate") && unix(o) == unix(p)) as i8
}
extern "sysv64" fn d_hash(o: Id, _s: Sel) -> u64 {
    unix(o).to_bits()
}
extern "sysv64" fn d_descr(o: Id, _s: Sel) -> Id {
    str_ar(&format_date(unix(o), "yyyy-MM-dd HH:mm:ss Z", 0))
}
/// (year, month, day) of days since 1970-01-01, and back.
pub(super) fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m, doy - (153 * mp + 2) / 5 + 1)
}
pub(super) fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = y - (m <= 2) as i64;
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}
/// Seconds east of UTC of the local time zone at `t`.
fn local_offset(t: f64) -> i64 {
    let mut tm = [0u8; 64];
    let sec = t.floor() as i64;
    shims::misc::s_localtime_r(&sec, tm.as_mut_ptr());
    let g = |i: usize| i32::from_le_bytes([tm[i * 4], tm[i * 4 + 1], tm[i * 4 + 2], tm[i * 4 + 3]]) as i64;
    days(g(5) + 1900, g(4) + 1, g(3)) * 86_400 + g(2) * 3600 + g(1) * 60 + g(0) - sec
}
pub(super) fn tz_offset(tz: Id, t: f64) -> i64 {
    any(tz, |o: &mut Option<i64>| *o).flatten().unwrap_or_else(|| local_offset(t))
}
const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const WDAYS: [&str; 7] = ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"];
/// Splits a Unicode date pattern into (letter, count) fields and literal text.
fn pattern(p: &str) -> Vec<(char, usize, String)> {
    let mut v: Vec<(char, usize, String)> = Vec::new();
    let mut it = p.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\'' {
            let mut t = String::new();
            for c in it.by_ref() {
                if c == '\'' {
                    break;
                }
                t.push(c);
            }
            v.push(('\0', 0, if t.is_empty() { "'".into() } else { t }));
        } else if c.is_ascii_alphabetic() {
            let mut n = 1;
            while it.next_if_eq(&c).is_some() {
                n += 1;
            }
            v.push((c, n, String::new()));
        } else {
            v.push(('\0', 0, c.to_string()));
        }
    }
    v
}
fn format_date(t: f64, pat: &str, off: i64) -> String {
    let l = t.floor() as i64 + off;
    let (d, s) = (l.div_euclid(86_400), l.rem_euclid(86_400));
    let (y, m, day) = civil(d);
    let (h, mi, se) = (s / 3600, s / 60 % 60, s % 60);
    let mut o = String::new();
    for (c, n, lit) in pattern(pat) {
        let mut num = |v: i64| o += &format!("{v:0n$}");
        match c {
            'y' | 'Y' | 'u' if n == 2 => num(y % 100),
            'y' | 'Y' | 'u' => num(y),
            'M' | 'L' if n == 3 => o += &MONTHS[m as usize - 1][..3],
            'M' | 'L' if n >= 4 => o += MONTHS[m as usize - 1],
            'M' | 'L' => num(m),
            'd' => num(day),
            'E' | 'c' => o += if n >= 4 { WDAYS[d.rem_euclid(7) as usize] } else { &WDAYS[d.rem_euclid(7) as usize][..3] },
            'H' => num(h),
            'h' => num((h + 11) % 12 + 1),
            'm' => num(mi),
            's' => num(se),
            'S' => o += &format!("{:.*}", n, t.rem_euclid(1.0)).trim_start_matches("0.").chars().take(n).collect::<String>(),
            'a' => o += if h < 12 { "AM" } else { "PM" },
            'Z' | 'X' | 'x' | 'z' | 'O' => {
                let a = off.abs();
                if c == 'X' && off == 0 {
                    o.push('Z');
                } else {
                    let colon = if n == 3 && c != 'Z' && c != 'z' || n == 5 { ":" } else { "" };
                    o += &format!("{}{:02}{colon}{:02}", if off < 0 { '-' } else { '+' }, a / 3600, a / 60 % 60);
                }
            }
            '\0' => o += &lit,
            _ => {}
        }
    }
    o
}
fn parse_date(s: &str, pat: &str, off: impl Fn(f64) -> i64) -> Option<f64> {
    let (mut y, mut m, mut d, mut h, mut mi, mut se, mut fr) = (2000, 1, 1, 0, 0, 0, 0.0);
    let (mut pm, mut z) = (None, None);
    let mut r = s;
    let f = pattern(pat);
    for (k, (c, n, lit)) in f.iter().enumerate() {
        if *c == '\0' {
            r = r.strip_prefix(lit.as_str())?;
            continue;
        }
        let adjacent = f.get(k + 1).is_some_and(|x| x.0 != '\0');
        let digits = r.bytes().take(if adjacent { *n } else { 9 }).take_while(u8::is_ascii_digit).count();
        let mut num = || -> Option<i64> {
            let v = r[..digits].parse().ok()?;
            r = &r[digits..];
            Some(v)
        };
        match c {
            'y' | 'Y' | 'u' => {
                y = num()?;
                if *n == 2 {
                    y += 2000;
                }
            }
            'M' | 'L' if *n >= 3 => {
                let i = MONTHS.iter().position(|x| r.to_lowercase().starts_with(&x[..3].to_lowercase()))?;
                m = i as i64 + 1;
                r = r.get(if *n == 3 { 3 } else { MONTHS[i].len() }..)?;
            }
            'M' | 'L' => m = num()?,
            'd' => d = num()?,
            'H' | 'h' => h = num()?,
            'm' => mi = num()?,
            's' => se = num()?,
            'S' => fr = num()? as f64 / 10f64.powi(digits as i32),
            'a' => {
                pm = Some(r.to_lowercase().starts_with('p'));
                r = r.get(2..)?;
            }
            'E' => r = r.trim_start_matches(char::is_alphabetic),
            'Z' | 'X' | 'x' | 'z' => {
                if let Some(x) = r.strip_prefix('Z').or(r.strip_prefix("GMT")).or(r.strip_prefix("UTC")) {
                    z = Some(0);
                    r = x;
                } else {
                    let neg = r.starts_with('-');
                    let t: String = r.get(1..)?.chars().take_while(|c| c.is_ascii_digit() || *c == ':').collect();
                    r = &r[1 + t.len()..];
                    let t = t.replace(':', "");
                    let v = t.get(..2)?.parse::<i64>().ok()? * 3600 + t.get(2..4).map_or(Some(0), |x| x.parse::<i64>().ok())? * 60;
                    z = Some(if neg { -v } else { v });
                }
            }
            _ => {}
        }
    }
    if !r.is_empty() || !(1..=12).contains(&m) || !(1..=31).contains(&d) || h > 24 || mi > 59 || se > 60 {
        return None;
    }
    if let Some(pm) = pm {
        h = h % 12 + if pm { 12 } else { 0 };
    }
    let l = (days(y, m, d) * 86_400 + h * 3600 + mi * 60 + se) as f64 + fr;
    Some(l - z.unwrap_or_else(|| off(l)) as f64)
}
#[derive(Clone, Default)]
struct DateFmt {
    pattern: String,
    date_style: u64,
    time_style: u64,
}
fn df(o: Id) -> DateFmt {
    any(o, |d: &mut DateFmt| d.clone()).unwrap_or_default()
}
fn df_pattern(o: Id) -> String {
    let d = df(o);
    if !d.pattern.is_empty() {
        return d.pattern;
    }
    let a = ["", "dd.MM.yy", "dd.MM.yyyy", "d. MMMM yyyy", "EEEE, d. MMMM yyyy"][d.date_style.min(4) as usize];
    let b = ["", "HH:mm", "HH:mm:ss", "HH:mm:ss Z", "HH:mm:ss Z"][d.time_style.min(4) as usize];
    [a, b].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(", ")
}
fn df_edit(o: Id, f: impl FnOnce(&mut DateFmt)) {
    let mut d = df(o);
    f(&mut d);
    set_any(o, d);
}
extern "sysv64" fn df_set_fmt(o: Id, _s: Sel, p: Id) {
    let p = nsstr(p);
    df_edit(o, |d| d.pattern = p)
}
extern "sysv64" fn df_get_fmt(o: Id, _s: Sel) -> Id {
    str_ar(&df_pattern(o))
}
extern "sysv64" fn df_set_ds(o: Id, _s: Sel, v: u64) {
    df_edit(o, |d| d.date_style = v)
}
extern "sysv64" fn df_set_ts(o: Id, _s: Sel, v: u64) {
    df_edit(o, |d| d.time_style = v)
}
extern "sysv64" fn df_string(o: Id, _s: Sel, d: Id) -> Id {
    let t = unix(d);
    str_ar(&format_date(t, &df_pattern(o), tz_offset(get(o, "tz"), t)))
}
extern "sysv64" fn df_date(o: Id, _s: Sel, s: Id) -> Id {
    let tz = get(o, "tz");
    parse_date(&nsstr(s), &df_pattern(o), |t| tz_offset(tz, t)).map_or(0, date_ar)
}
extern "sysv64" fn df_set_tz(o: Id, _s: Sel, z: Id) {
    put(o, "tz", z)
}
extern "sysv64" fn df_tz(o: Id, _s: Sel) -> Id {
    match get(o, "tz") {
        0 => tz_local(0, 0),
        z => z,
    }
}
extern "sysv64" fn df_set_loc(o: Id, _s: Sel, l: Id) {
    put(o, "locale", l)
}
extern "sysv64" fn df_loc(o: Id, _s: Sel) -> Id {
    match get(o, "locale") {
        0 => lo_current(0, 0),
        l => l,
    }
}
extern "sysv64" fn df_template(_c: usize, _s: Sel, t: Id, _o: u64, _l: Id) -> Id {
    let t = nsstr(t);
    let pick = |cs: &str| t.chars().filter(|c| cs.contains(*c)).collect::<String>();
    let d: Vec<String> = [pick("d"), pick("ML"), pick("y")].into_iter().filter(|s| !s.is_empty()).collect();
    let h: Vec<String> = [pick("jHh").replace('j', "H"), pick("m"), pick("s")].into_iter().filter(|s| !s.is_empty()).collect();
    str_ar(&[d.join("."), h.join(":")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" "))
}
extern "sysv64" fn tz_local(_c: usize, _s: Sel) -> Id {
    shared("NSTimeZone.local", || {
        let o = create_instance(host_class("NSTimeZone"), 0);
        set_any::<Option<i64>>(o, None);
        o
    })
}
extern "sysv64" fn tz_secs(_c: usize, _s: Sel, n: i64) -> Id {
    obj("NSTimeZone", Some(n))
}
fn tz_by_name(n: &str) -> Option<i64> {
    match n {
        "UTC" | "GMT" | "Etc/UTC" | "Zulu" | "Z" => Some(0),
        _ => {
            let r = n.strip_prefix("GMT").or(n.strip_prefix("UTC"))?;
            let v: i64 = r[1..].split(':').next()?.parse().ok()?;
            Some(if r.starts_with('-') { -v } else { v } * if v >= 100 { 36 } else { 3600 })
        }
    }
}
extern "sysv64" fn tz_init_name(o: Id, _s: Sel, n: Id) -> Id {
    match tz_by_name(&nsstr(n)) {
        Some(v) => {
            set_any(o, Some(v));
            o
        }
        None => {
            release(o);
            0
        }
    }
}
extern "sysv64" fn tz_named(_c: usize, _s: Sel, n: Id) -> Id {
    tz_by_name(&nsstr(n)).map_or(0, |v| obj("NSTimeZone", Some(v)))
}
extern "sysv64" fn tz_from_gmt(o: Id, _s: Sel) -> i64 {
    tz_offset(o, now_unix())
}
extern "sysv64" fn tz_from_gmt_at(o: Id, _s: Sel, d: Id) -> i64 {
    tz_offset(o, unix(d))
}
extern "sysv64" fn tz_name(o: Id, _s: Sel) -> Id {
    let v = tz_offset(o, now_unix());
    str_ar(&if v == 0 { "GMT".into() } else { format!("GMT{}{:02}{:02}", if v < 0 { '-' } else { '+' }, v.abs() / 3600, v.abs() / 60 % 60) })
}
fn user_locale() -> String {
    use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
    let mut b = [0u16; 85];
    // SAFETY: buffer with the documented maximum length.
    let n = unsafe { GetUserDefaultLocaleName(b.as_mut_ptr(), 85) };
    String::from_utf16_lossy(&b[..(n - 1).max(0) as usize]).replace('-', "_")
}
extern "sysv64" fn lo_current(_c: usize, _s: Sel) -> Id {
    shared("NSLocale.current", || {
        let o = create_instance(host_class("NSLocale"), 0);
        set_any(o, user_locale());
        o
    })
}
extern "sysv64" fn lo_init(o: Id, _s: Sel, n: Id) -> Id {
    set_any(o, nsstr(n));
    o
}
extern "sysv64" fn lo_with(_c: usize, _s: Sel, n: Id) -> Id {
    obj("NSLocale", nsstr(n))
}
extern "sysv64" fn lo_id(o: Id, _s: Sel) -> Id {
    str_ar(&any(o, |s: &mut String| s.clone()).unwrap_or_default())
}
extern "sysv64" fn lo_langs(_c: usize, _s: Sel) -> Id {
    strs([user_locale().replace('_', "-")])
}
extern "sysv64" fn lo_get(o: Id, _s: Sel, k: Id) -> Id {
    let id = any(o, |s: &mut String| s.clone()).unwrap_or_default();
    let (lang, reg) = id.split_once('_').unwrap_or((&id, ""));
    let k = nsstr(k);
    match () {
        _ if k.contains("Language") => str_ar(lang),
        _ if k.contains("Country") && !reg.is_empty() => str_ar(reg),
        _ if k.contains("Decimal") => str_ar(if lang == "de" { "," } else { "." }),
        _ if k.contains("Grouping") => str_ar(if lang == "de" { "." } else { "," }),
        _ if k.contains("Metric") => num_ar(Num::B(reg != "US")),
        _ if k.contains("Identifier") => str_ar(&id),
        _ => 0,
    }
}

// ---------------------------------------------------------------- NSUUID, NSProcessInfo

extern "sysv64" fn uu_init(o: Id, _s: Sel) -> Id {
    let mut b = [0u8; 16];
    shims::darwin::s_uuid_generate(b.as_mut_ptr());
    set_any(o, b);
    o
}
extern "sysv64" fn uu_new(c: usize, _s: Sel) -> Id {
    ar(uu_init(send0(c, sel!("alloc")), 0))
}
extern "sysv64" fn uu_init_bytes(o: Id, _s: Sel, p: *const [u8; 16]) -> Id {
    // SAFETY: 16 readable bytes.
    set_any(o, unsafe { *p });
    o
}
extern "sysv64" fn uu_get(o: Id, _s: Sel, p: *mut [u8; 16]) {
    out(p, any(o, |b: &mut [u8; 16]| *b).unwrap_or_default());
}
extern "sysv64" fn uu_string(o: Id, _s: Sel) -> Id {
    let b = any(o, |b: &mut [u8; 16]| *b).unwrap_or_default();
    let mut t = [0u8; 37];
    shims::darwin::s_uuid_unparse(b.as_ptr(), t.as_mut_ptr());
    str_ar(&String::from_utf8_lossy(&t[..36]))
}
#[repr(C)]
struct OsVersion {
    major: i64,
    minor: i64,
    patch: i64,
}
/// The macOS version apps are told: 10.14.3, or what the app needs at least when that is newer.
pub fn os_version() -> (i64, i64, i64) {
    static V: std::sync::OnceLock<(i64, i64, i64)> = std::sync::OnceLock::new();
    *V.get_or_init(|| {
        let min = foundation::info_string("LSMinimumSystemVersion").unwrap_or_default();
        let mut p = min.split('.').map(|x| x.trim().parse().unwrap_or(0));
        let v = (p.next().unwrap_or(0), p.next().unwrap_or(0), p.next().unwrap_or(0));
        v.max((10, 14, 3))
    })
}
pub fn os_version_text() -> String {
    let (a, b, c) = os_version();
    if c == 0 { format!("{a}.{b}") } else { format!("{a}.{b}.{c}") }
}
extern "sysv64" fn pi_version(_o: Id, _s: Sel) -> OsVersion {
    let (major, minor, patch) = os_version();
    OsVersion { major, minor, patch }
}
extern "sysv64" fn pi_at_least(_o: Id, _s: Sel, v: OsVersion) -> i8 {
    ((v.major, v.minor, v.patch) <= os_version()) as i8
}
extern "sysv64" fn pi_uptime(_o: Id, _s: Sel) -> f64 {
    // SAFETY: plain query.
    unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() as f64 / 1000.0 }
}
/// No direct access to the characters: Swift copies them instead.
extern "sysv64" fn s_no_contents(_o: Id, _s: Sel, _nul: u64) -> usize {
    0
}
extern "sysv64" fn pi_activity(_o: Id, _s: Sel, _opt: u64, _r: Id) -> Id {
    _r
}
extern "sysv64" fn pi_unique(_o: Id, _s: Sel) -> Id {
    send0(uu_new(host_class("NSUUID"), 0), sel!("UUIDString"))
}

// ---------------------------------------------------------------- NSBundle, NSThread

fn resource_file(o: Id, name: &str, ext: &str, sub: &str) -> Option<PathBuf> {
    let root = super::foundation::resources_of(o);
    let file = if ext.is_empty() || name.ends_with(&format!(".{ext}")) { name.to_string() } else { format!("{name}.{}", ext.trim_start_matches('.')) };
    let lang = user_locale();
    let lang = lang.split('_').next().unwrap_or("en");
    [sub.to_string(), format!("{lang}.lproj"), "Base.lproj".into(), "en.lproj".into(), "English.lproj".into()]
        .iter()
        .map(|d| root.join(d).join(&file))
        .find(|p| p.exists())
}
extern "sysv64" fn bu_url(o: Id, _s: Sel, n: Id, e: Id) -> Id {
    resource_file(o, &nsstr(n), &nsstr(e), "").map_or(0, |p| new_url(file_url(&to_guest(&p), None)))
}
extern "sysv64" fn bu_url_in(o: Id, _s: Sel, n: Id, e: Id, d: Id) -> Id {
    resource_file(o, &nsstr(n), &nsstr(e), &nsstr(d)).map_or(0, |p| new_url(file_url(&to_guest(&p), None)))
}
extern "sysv64" fn bu_path(o: Id, _s: Sel, n: Id, e: Id) -> Id {
    resource_file(o, &nsstr(n), &nsstr(e), "").map_or(0, |p| str_ar(&to_guest(&p)))
}
extern "sysv64" fn bu_path_in(o: Id, _s: Sel, n: Id, e: Id, d: Id) -> Id {
    resource_file(o, &nsstr(n), &nsstr(e), &nsstr(d)).map_or(0, |p| str_ar(&to_guest(&p)))
}
fn bu_list(o: Id, e: Id, d: Id) -> Vec<PathBuf> {
    let (e, d) = (nsstr(e).to_ascii_lowercase(), nsstr(d));
    let dir = super::foundation::resources_of(o).join(d);
    let mut l: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| e.is_empty() || p.extension().is_some_and(|x| x.to_string_lossy().to_ascii_lowercase() == e.trim_start_matches('.'))).collect();
    l.sort();
    l
}
extern "sysv64" fn bu_paths(o: Id, _s: Sel, e: Id, d: Id) -> Id {
    arr(&bu_list(o, e, d).iter().map(|p| str_ar(&to_guest(p))).collect::<Vec<_>>())
}
extern "sysv64" fn bu_urls(o: Id, _s: Sel, e: Id, d: Id) -> Id {
    arr(&bu_list(o, e, d).iter().map(|p| new_url(file_url(&to_guest(p), None))).collect::<Vec<_>>())
}
extern "sysv64" fn bu_bundle_url(o: Id, _s: Sel) -> Id {
    new_url(file_url(&to_guest(&to_win(&super::foundation::path_of_bundle(o))), Some(true)))
}
extern "sysv64" fn bu_res_url(o: Id, _s: Sel) -> Id {
    new_url(file_url(&to_guest(&super::foundation::resources_of(o)), Some(true)))
}
/// Bundle of the framework or plug-in whose image holds the class.
extern "sysv64" fn bu_for_class(_c: usize, _s: Sel, k: usize) -> Id {
    let file = crate::macrt::images::images(|l| l.iter().find(|i| k >= i.base && k < i.base + i.size).map(|i| i.path.to_string_lossy().replace('\\', "/")));
    let dir = file.as_deref().and_then(|f| {
        Path::new(f).ancestors().find(|p| p.extension().is_some_and(|e| ["framework", "bundle", "appex", "xpc", "plugin", "app"].iter().any(|x| e == *x)))
    });
    match dir {
        Some(d) if d.extension().is_some_and(|e| e != "app") => ar(super::appkit::extra::bundle_at(&d.to_string_lossy())),
        _ => send0(host_class("NSBundle"), sel!("mainBundle")),
    }
}
/// Info.plist with the translations of InfoPlist.strings.
extern "sysv64" fn bu_localized_info(o: Id, _s: Sel) -> Id {
    let mut d = super::foundation::plist_of(o).unwrap_or_default();
    if let Some(p) = resource_file(o, "InfoPlist", "strings", "") {
        for (k, v) in parse_strings(&std::fs::read(p).unwrap_or_default()) {
            d.insert(k, plist::Value::String(v));
        }
    }
    super::foundation::plist_to_obj(&plist::Value::Dictionary(d))
}
extern "sysv64" fn bu_localized(o: Id, _s: Sel, k: Id, v: Id, t: Id) -> Id {
    static CACHE: Mutex<Vec<((Id, String), HashMap<String, String>)>> = Mutex::new(Vec::new());
    let name = if t == 0 { "Localizable".to_string() } else { nsstr(t) };
    let table = (o, if name.is_empty() { "Localizable".to_string() } else { name });
    let key = nsstr(k);
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if !c.iter().any(|e| e.0 == table) {
        let m = resource_file(o, &table.1, "strings", "").map(|p| parse_strings(&std::fs::read(p).unwrap_or_default())).unwrap_or_default();
        c.push((table.clone(), m));
    }
    let hit = c.iter().find(|e| e.0 == table).and_then(|e| e.1.get(&key).cloned());
    drop(c);
    match hit {
        Some(s) => str_ar(&s),
        None if v != 0 && !nsstr(v).is_empty() => v,
        None => k,
    }
}
/// `.strings` file: binary/XML property list or `"key" = "value";` text.
pub fn parse_strings(b: &[u8]) -> HashMap<String, String> {
    if let Ok(plist::Value::Dictionary(d)) = plist::Value::from_reader(std::io::Cursor::new(b)) {
        return d.into_iter().filter_map(|(k, v)| Some((k, v.into_string()?))).collect();
    }
    let t = if b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xFE, 0xFF]) { decode(b, 10) } else { decode(b, 4) }.unwrap_or_default();
    // The XML reader knows UTF-8 only.
    if t.trim_start_matches('\u{FEFF}').starts_with("<?xml")
        && let Some(at) = t.find("?>")
        && let Ok(plist::Value::Dictionary(d)) = plist::Value::from_reader_xml(std::io::Cursor::new(&t.as_bytes()[at + 2..]))
    {
        return d.into_iter().filter_map(|(k, v)| Some((k, v.into_string()?))).collect();
    }
    let mut v: Vec<String> = Vec::new();
    let mut it = t.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '/' if it.peek() == Some(&'*') => {
                let mut last = ' ';
                it.next();
                for c in it.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
            }
            '/' if it.peek() == Some(&'/') => while it.next_if(|c| *c != '\n').is_some() {},
            '"' => {
                let mut s = String::new();
                while let Some(c) = it.next() {
                    match c {
                        '"' => break,
                        '\\' => match it.next() {
                            Some('n') => s.push('\n'),
                            Some('t') => s.push('\t'),
                            Some(c) => s.push(c),
                            None => {}
                        },
                        c => s.push(c),
                    }
                }
                v.push(s);
            }
            _ => {}
        }
    }
    v.as_chunks::<2>().0.iter().map(|[k, v]| (k.clone(), v.clone())).collect()
}
extern "sysv64" fn th_main(_o: Id, _s: Sel) -> i8 {
    crate::macrt::rt::is_main_thread() as i8
}
extern "sysv64" fn th_current(_c: usize, _s: Sel) -> Id {
    let main = crate::macrt::rt::is_main_thread();
    shared(if main { "NSThread.main" } else { "NSThread.other" }, || create_instance(host_class("NSThread"), 0))
}
extern "sysv64" fn th_sleep(_c: usize, _s: Sel, t: f64) {
    std::thread::sleep(std::time::Duration::from_secs_f64(t.clamp(0.0, 1e6)));
}

// ---------------------------------------------------------------- tables

pub fn function_symbol(name: &str) -> Option<usize> {
    macro_rules! t {
        ($($n:literal => $f:expr),* $(,)?) => {
            match name { $($n => Some(crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize)),)* _ => None }
        };
    }
    t! {
        "NSSearchPathForDirectoriesInDomains" => c_search_paths,
        "CFSetGetValues" => cf_set_values,
        "CFCharacterSetGetPredefined" => cf_predefined,
        "_CFURLComponentsGetURLUserAllowedCharacterSet" => cf_url_user,
        "_CFURLComponentsGetURLPasswordAllowedCharacterSet" => cf_url_user,
        "_CFURLComponentsGetURLHostAllowedCharacterSet" => cf_url_host,
        "_CFURLComponentsGetURLPathAllowedCharacterSet" => cf_url_path,
        "_CFURLComponentsGetURLQueryAllowedCharacterSet" => cf_url_query,
        "_CFURLComponentsGetURLFragmentAllowedCharacterSet" => cf_url_frag,
        "CFCharacterSetIsLongCharacterMember" => cf_member,
        "CFCharacterSetIsCharacterMember" => cf_member,
        "CFCharacterSetCreateWithCharactersInRange" => cf_with_range,
        "CFCharacterSetCreateWithCharactersInString" => cf_with_string,
        "CFCharacterSetCreateMutable" => cf_mutable,
        "CFCharacterSetCreateMutableCopy" => cf_mcopy,
        "CFCharacterSetCreateInvertedSet" => cf_inverted,
        "CFCharacterSetInvert" => cf_invert,
        "CFCharacterSetAddCharactersInRange" => cf_add_range,
        "CFCharacterSetRemoveCharactersInRange" => cf_del_range,
        "CFCharacterSetAddCharactersInString" => cf_add_string,
        "CFCharacterSetRemoveCharactersInString" => cf_del_string,
        "CFCharacterSetUnion" => cf_union,
        "CFCharacterSetIntersect" => cf_intersect,
        "CFCharacterSetIsSupersetOfSet" => cf_superset,
        "CFCharacterSetHasMemberInPlane" => cf_plane,
    }
}

/// Adds classes and methods to the basic definitions.
pub fn extend(defs: &mut Vec<ClassDef>) {
    macro_rules! cls {
        ($name:literal : $sup:literal, class { $($c:literal => $cf:expr),* $(,)? } inst { $($i:literal => $if:expr),* $(,)? }) => {{
            let at = match defs.iter().position(|d| d.name == $name) {
                Some(i) => i,
                None => { defs.push(ClassDef::new($name, Some($sup))); defs.len() - 1 }
            };
            let _ = at;
            $(defs[at].cmethods.push(($c, crate::macrt::arm::sig::note(file!(), stringify!($cf), $cf as *const () as usize)));)*
            $(defs[at].imethods.push(($i, crate::macrt::arm::sig::note(file!(), stringify!($if), $if as *const () as usize)));)*
        }};
    }
    cls!("NSError": "NSObject", class { "errorWithDomain:code:userInfo:" => er_with } inst {
        "initWithDomain:code:userInfo:" => er_init, "domain" => er_domain, "code" => er_code, "userInfo" => er_info,
        "localizedDescription" => er_text, "description" => er_text, "copyWithZone:" => retain_self,
    });
    cls!("NSData": "NSObject", class {
        "data" => da_new, "dataWithBytes:length:" => da_bytes_len, "dataWithData:" => da_with_data,
        "dataWithContentsOfFile:" => da_of_file, "dataWithContentsOfURL:" => da_of_url,
    } inst {
        "init" => da_init, "initWithBytes:length:" => da_init_bytes, "initWithBytesNoCopy:length:freeWhenDone:" => da_init_nocopy,
        "initWithBytesNoCopy:length:deallocator:" => da_init_dealloc, "initWithData:" => da_init_data,
        "initWithContentsOfFile:" => da_init_file, "initWithContentsOfFile:options:error:" => da_init_file_opt,
        "initWithContentsOfURL:" => da_init_url, "initWithContentsOfURL:options:error:" => da_init_url_opt,
        "length" => da_len, "bytes" => da_ptr, "getBytes:range:" => da_get_range, "getBytes:length:" => da_get_len,
        "subdataWithRange:" => da_sub, "isEqual:" => da_equal, "isEqualToData:" => da_equal, "hash" => da_hash,
        "copyWithZone:" => da_copy, "mutableCopyWithZone:" => da_mcopy, "description" => da_descr,
        "writeToFile:atomically:" => da_write_file, "writeToFile:options:error:" => da_write_file_opt,
        "writeToURL:options:error:" => da_write_url, "enumerateByteRangesUsingBlock:" => da_enumerate,
    });
    cls!("NSMutableData": "NSData", class {} inst {
        "mutableBytes" => da_ptr, "appendBytes:length:" => da_append, "appendData:" => da_append_data, "setLength:" => da_set_len,
        "initWithCapacity:" => da_init_cap, "initWithLength:" => da_init_len,
    });
    cls!("NSURL": "NSObject", class {
        "fileURLWithPath:" => u_file, "fileURLWithPath:isDirectory:" => u_file_dir, "URLWithString:" => u_str,
        "URLWithString:relativeToURL:" => u_str_rel,
    } inst {
        "initFileURLWithPath:" => u_init_file, "initFileURLWithPath:isDirectory:" => u_init_file_dir,
        "initFileURLWithPath:relativeToURL:" => u_init_file_rel, "initFileURLWithPath:isDirectory:relativeToURL:" => u_init_file_dir_rel,
        "initWithString:" => u_init_str, "initWithString:relativeToURL:" => u_init_rel,
        "absoluteString" => u_abs_string, "relativeString" => u_rel_string, "absoluteURL" => u_abs_url, "baseURL" => u_base,
        "scheme" => u_scheme, "host" => u_host, "port" => u_port, "user" => u_user, "query" => u_query, "fragment" => u_fragment,
        "path" => u_path, "relativePath" => u_path, "isFileURL" => u_is_file, "hasDirectoryPath" => u_is_dir,
        "fileSystemRepresentation" => u_fsr, "getFileSystemRepresentation:maxLength:" => u_get_fsr,
        "pathComponents" => u_components, "lastPathComponent" => u_last, "pathExtension" => u_ext,
        "URLByAppendingPathComponent:" => u_append, "URLByAppendingPathComponent:isDirectory:" => u_append_dir,
        "URLByDeletingLastPathComponent" => u_del_last, "URLByAppendingPathExtension:" => u_add_ext,
        "URLByDeletingPathExtension" => u_del_ext, "standardizedURL" => u_standard, "URLByStandardizingPath" => u_standard,
        "URLByResolvingSymlinksInPath" => u_standard, "filePathURL" => s_same, "isEqual:" => u_equal, "hash" => u_hash,
        "copyWithZone:" => retain_self, "description" => u_abs_string, "checkResourceIsReachableAndReturnError:" => u_reachable,
        "resourceValuesForKeys:error:" => u_resources, "getResourceValue:forKey:error:" => u_get_resource,
        "startAccessingSecurityScopedResource" => obj_yes, "stopAccessingSecurityScopedResource" => noop,
        "isFileReferenceURL" => zero, "parameterString" => zero, "password" => zero, "removeAllCachedResourceValues" => noop,
    });
    cls!("NSString": "NSObject", class {
        "stringWithContentsOfFile:encoding:error:" => s_of_file, "stringWithContentsOfURL:encoding:error:" => s_of_url,
        "defaultCStringEncoding" => s_fast_enc,
    } inst {
        "pathComponents" => s_path_components, "stringByExpandingTildeInPath" => s_tilde, "isAbsolutePath" => s_is_abs,
        "stringByStandardizingPath" => s_std_path, "stringByResolvingSymlinksInPath" => s_std_path,
        "stringByDeletingPathExtension" => s_del_ext, "stringByAppendingPathExtension:" => s_add_ext,
        "dataUsingEncoding:" => s_data, "dataUsingEncoding:allowLossyConversion:" => s_data_lossy,
        "initWithData:encoding:" => s_init_data, "initWithBytesNoCopy:length:encoding:freeWhenDone:" => s_init_bytes_nocopy,
        "initWithContentsOfFile:encoding:error:" => s_init_file, "initWithContentsOfURL:encoding:error:" => s_init_url,
        "initWithContentsOfFile:usedEncoding:error:" => s_init_file_used, "initWithContentsOfURL:usedEncoding:error:" => s_init_url_used,
        "writeToFile:atomically:encoding:error:" => s_write_file, "writeToURL:atomically:encoding:error:" => s_write_url,
        "rangeOfString:options:" => s_find_opts, "rangeOfString:options:range:" => s_find_range,
        "rangeOfString:options:range:locale:" => s_find_range,
        "stringByReplacingOccurrencesOfString:withString:options:range:" => s_replace_opts,
        "stringByReplacingCharactersInRange:withString:" => s_replace_range, "getCharacters:range:" => s_get_chars,
        "getBytes:maxLength:usedLength:encoding:options:range:remainingRange:" => s_get_bytes,
        "uppercaseStringWithLocale:" => s_upper_loc, "lowercaseStringWithLocale:" => s_lower_loc,
        "compare:options:" => s_cmp_opts, "localizedStandardCompare:" => s_cmp_std,
        "precomposedStringWithCanonicalMapping" => s_same, "decomposedStringWithCanonicalMapping" => s_same,
        "stringByRemovingPercentEncoding" => s_unpct, "stringByAddingPercentEncodingWithAllowedCharacters:" => s_pct,
        "stringByPaddingToLength:withString:startingAtIndex:" => s_pad, "_fastCStringContents:" => s_fast_c, "_fastCharacterContents" => s_no_contents, "fastestEncoding" => s_fast_enc, "smallestEncoding" => s_fast_enc,
        "canBeConvertedToEncoding:" => s_can_enc, "lineRangeForRange:" => s_line_range, "paragraphRangeForRange:" => s_line_range,
        "enumerateLinesUsingBlock:" => s_enum_lines, "componentsSeparatedByCharactersInSet:" => s_split_set,
        "stringByTrimmingCharactersInSet:" => s_trim, "rangeOfCharacterFromSet:options:range:" => s_find_set,
        "rangeOfCharacterFromSet:" => s_find_set_all, "initWithFormat:locale:arguments:" => s_fmt_locale,
        "commonPrefixWithString:options:" => s_common_prefix, "capitalizedString" => s_capitalized,
        "localizedCapitalizedString" => s_capitalized, "capitalizedStringWithLocale:" => s_capitalized_loc,
        "compare:options:range:" => s_cmp_range, "compare:options:range:locale:" => s_cmp_range,
        "localizedCaseInsensitiveCompare:" => s_cmp_ci, "localizedStandardContainsString:" => s_contains_std,
        "stringByFoldingWithOptions:locale:" => s_fold, "rangeOfComposedCharacterSequenceAtIndex:" => s_composed_at,
        "rangeOfComposedCharacterSequencesForRange:" => s_composed_range, "getLineStart:end:contentsEnd:forRange:" => s_line_start,
        "getParagraphStart:end:contentsEnd:forRange:" => s_line_start,
        "enumerateSubstringsInRange:options:usingBlock:" => s_enum_sub,
    });
    cls!("NSCharacterSet": "NSObject", class {
        "whitespaceCharacterSet" => c_ws, "whitespaceAndNewlineCharacterSet" => c_wsnl, "controlCharacterSet" => c_control,
        "decimalDigitCharacterSet" => c_digit, "letterCharacterSet" => c_letter, "lowercaseLetterCharacterSet" => c_lower,
        "uppercaseLetterCharacterSet" => c_upper, "alphanumericCharacterSet" => c_alnum, "punctuationCharacterSet" => c_punct,
        "symbolCharacterSet" => c_symbol, "newlineCharacterSet" => c_newline, "nonBaseCharacterSet" => c_nonbase,
        "URLUserAllowedCharacterSet" => c_user, "URLPasswordAllowedCharacterSet" => c_user, "URLHostAllowedCharacterSet" => c_host,
        "URLPathAllowedCharacterSet" => c_path, "URLQueryAllowedCharacterSet" => c_query, "URLFragmentAllowedCharacterSet" => c_frag,
        "characterSetWithCharactersInString:" => c_in_string,
    } inst { "invertedSet" => c_inverted, "characterIsMember:" => c_member, "copyWithZone:" => retain_self });
    cls!("NSMutableCharacterSet": "NSCharacterSet", class {} inst {});
    cls!("NSRegularExpression": "NSObject", class { "regularExpressionWithPattern:options:error:" => re_new } inst {
        "initWithPattern:options:error:" => re_init, "pattern" => re_pattern, "matchesInString:options:range:" => re_all,
        "firstMatchInString:options:range:" => re_first, "numberOfMatchesInString:options:range:" => re_count,
        "rangeOfFirstMatchInString:options:range:" => re_first_range, "enumerateMatchesInString:options:range:usingBlock:" => re_enum,
        "stringByReplacingMatchesInString:options:range:withTemplate:" => re_replace, "copyWithZone:" => retain_self,
    });
    cls!("NSTextCheckingResult": "NSObject", class {} inst {
        "range" => tr_range, "rangeAtIndex:" => tr_range_at, "numberOfRanges" => tr_count, "copyWithZone:" => retain_self,
    });
    cls!("NSFileManager": "NSObject", class { "defaultManager" => fm_default } inst {
        "currentDirectoryPath" => fm_cwd, "changeCurrentDirectoryPath:" => fm_chdir, "fileExistsAtPath:" => fm_exists,
        "fileExistsAtPath:isDirectory:" => fm_exists_dir, "attributesOfItemAtPath:error:" => fm_attrs,
        "setAttributes:ofItemAtPath:error:" => fm_set_attrs, "contentsOfDirectoryAtPath:error:" => fm_list,
        "contentsOfDirectoryAtURL:includingPropertiesForKeys:options:error:" => fm_list_url,
        "createDirectoryAtPath:withIntermediateDirectories:attributes:error:" => fm_mkdir,
        "createDirectoryAtURL:withIntermediateDirectories:attributes:error:" => fm_mkdir_url,
        "removeItemAtPath:error:" => fm_remove, "removeItemAtURL:error:" => fm_remove_url,
        "copyItemAtPath:toPath:error:" => fm_copy, "moveItemAtPath:toPath:error:" => fm_move,
        "copyItemAtURL:toURL:error:" => fm_copy_url, "moveItemAtURL:toURL:error:" => fm_move_url,
        "contentsAtPath:" => fm_contents, "createFileAtPath:contents:attributes:" => fm_create,
        "isReadableFileAtPath:" => fm_readable, "isWritableFileAtPath:" => fm_readable, "isExecutableFileAtPath:" => fm_readable,
        "temporaryDirectory" => fm_tmp, "homeDirectoryForCurrentUser" => fm_home, "URLsForDirectory:inDomains:" => fm_urls,
        "enumeratorAtURL:includingPropertiesForKeys:options:errorHandler:" => fm_enum_url, "enumeratorAtPath:" => fm_enum_path,
    });
    cls!("NSFileHandle": "NSObject", class {
        "fileHandleWithStandardInput" => fh_std, "fileHandleWithStandardOutput" => fh_std, "fileHandleWithStandardError" => fh_std,
        "fileHandleForReadingAtPath:" => fh_open, "fileHandleForWritingAtPath:" => fh_open, "fileHandleForUpdatingAtPath:" => fh_open,
        "fileHandleForReadingFromURL:error:" => fh_open_url, "fileHandleForWritingToURL:error:" => fh_open_url, "fileHandleForUpdatingURL:error:" => fh_open_url,
    } inst {
        "writeData:" => fh_write, "readDataToEndOfFile" => fh_read_all, "availableData" => fh_read_all, "fileDescriptor" => fh_fd,
        "readDataOfLength:" => fh_read_n, "readDataUpToLength:error:" => fh_read_up, "readDataToEndOfFileAndReturnError:" => fh_read_end,
        "seekToFileOffset:" => fh_seek, "seekToOffset:error:" => fh_seek_err, "offsetInFile" => fh_offset, "writeData:error:" => fh_write_err,
        "closeAndReturnError:" => fh_close, "closeFile" => fh_close, "synchronizeFile" => noop, "seekToEndOfFile" => fh_seek_end,
    });
    cls!("NSLock": "NSObject", class {} inst {
        "init" => l_init, "lock" => l_lock, "unlock" => l_unlock, "tryLock" => l_try, "setName:" => put_name, "name" => get_name,
    });
    cls!("NSRecursiveLock": "NSLock", class {} inst {});
    cls!("NSTask": "NSObject", class {} inst {
        "setExecutableURL:" => ignore1, "setLaunchPath:" => ignore1, "setArguments:" => ignore1, "setStandardOutput:" => ignore1,
        "setStandardError:" => ignore1, "setStandardInput:" => ignore1, "setCurrentDirectoryURL:" => ignore1, "setEnvironment:" => ignore1,
        "launchAndReturnError:" => task_launch, "launch" => noop, "waitUntilExit" => noop, "terminationStatus" => task_status,
    });
    cls!("NSPipe": "NSObject", class {} inst { "fileHandleForReading" => pipe_handle, "fileHandleForWriting" => pipe_handle });
    cls!("NSSet": "NSObject", class { "set" => se_new, "setWithArray:" => se_with_arr, "setWithObject:" => se_with_obj } inst {
        "init" => se_init, "initWithArray:" => se_init_arr, "initWithSet:" => se_init_arr, "initWithObjects:count:" => se_init_objs,
        "count" => a_count, "member:" => se_member, "containsObject:" => se_contains, "allObjects" => se_all, "anyObject" => se_any,
        "objectEnumerator" => co_objects, "countByEnumeratingWithState:objects:count:" => coll_enumerate, "isEqual:" => se_equal,
        "isEqualToSet:" => se_equal, "hash" => a_count, "copyWithZone:" => se_copy, "mutableCopyWithZone:" => se_mcopy,
        "description" => coll_description, "enumerateObjectsUsingBlock:" => co_enum,
    });
    cls!("NSMutableSet": "NSSet", class {} inst { "addObject:" => se_add, "removeObject:" => se_remove });
    cls!("NSEnumerator": "NSObject", class {} inst {
        "nextObject" => en_next, "allObjects" => en_all, "countByEnumeratingWithState:objects:count:" => en_fast,
    });
    cls!("NSDirectoryEnumerator": "NSEnumerator", class {} inst { "skipDescendants" => noop, "skipDescendents" => noop });
    cls!("NSArray": "NSObject", class {} inst {
        "objectEnumerator" => co_objects, "getObjects:range:" => ar_get, "subarrayWithRange:" => ar_sub, "hash" => a_count,
        "enumerateObjectsUsingBlock:" => co_enum,
    });
    cls!("NSDictionary": "NSObject", class { "dictionaryWithContentsOfFile:" => di_file, "dictionaryWithContentsOfURL:" => di_url } inst {
        "initWithContentsOfFile:" => di_init_file, "initWithContentsOfURL:" => di_init_url,
        "keyEnumerator" => di_keys, "objectEnumerator" => di_objects, "getObjects:andKeys:count:" => di_get_all,
        "enumerateKeysAndObjectsUsingBlock:" => di_enum, "isEqual:" => di_equal, "isEqualToDictionary:" => di_equal, "hash" => di_hash,
    });
    cls!("NSPropertyListSerialization": "NSObject", class {
        "propertyListWithData:options:format:error:" => pl_read, "dataWithPropertyList:format:options:error:" => pl_write,
    } inst {});
    cls!("NSJSONSerialization": "NSObject", class {
        "JSONObjectWithData:options:error:" => js_read, "dataWithJSONObject:options:error:" => js_write, "isValidJSONObject:" => js_valid,
    } inst {});
    cls!("NSDate": "NSObject", class {
        "dateWithTimeIntervalSince1970:" => d_with_unix, "dateWithTimeIntervalSinceReferenceDate:" => d_with_ref,
        "dateWithTimeIntervalSinceNow:" => d_with_now,
    } inst {
        "initWithTimeIntervalSinceReferenceDate:" => d_init_ref, "initWithTimeIntervalSince1970:" => d_init_unix,
        "timeIntervalSinceReferenceDate" => d_ref, "dateByAddingTimeInterval:" => d_adding, "compare:" => d_compare,
        "isEqual:" => d_equal, "isEqualToDate:" => d_equal, "hash" => d_hash, "description" => d_descr,
    });
    cls!("NSDateFormatter": "NSObject", class { "dateFormatFromTemplate:options:locale:" => df_template } inst {
        "setDateFormat:" => df_set_fmt, "dateFormat" => df_get_fmt, "setDateStyle:" => df_set_ds, "setTimeStyle:" => df_set_ts,
        "stringFromDate:" => df_string, "dateFromString:" => df_date, "setTimeZone:" => df_set_tz, "timeZone" => df_tz,
        "setLocale:" => df_set_loc, "locale" => df_loc,
    });
    cls!("NSTimeZone": "NSObject", class {
        "localTimeZone" => tz_local, "systemTimeZone" => tz_local, "defaultTimeZone" => tz_local, "timeZoneForSecondsFromGMT:" => tz_secs,
        "timeZoneWithAbbreviation:" => tz_named, "timeZoneWithName:" => tz_named,
    } inst {
        "initWithName:" => tz_init_name, "secondsFromGMT" => tz_from_gmt, "secondsFromGMTForDate:" => tz_from_gmt_at, "name" => tz_name,
        "abbreviation" => tz_name, "copyWithZone:" => retain_self,
    });
    cls!("NSLocale": "NSObject", class {
        "currentLocale" => lo_current, "autoupdatingCurrentLocale" => lo_current, "systemLocale" => lo_current,
        "localeWithLocaleIdentifier:" => lo_with, "preferredLanguages" => lo_langs,
    } inst {
        "initWithLocaleIdentifier:" => lo_init, "localeIdentifier" => lo_id, "objectForKey:" => lo_get, "copyWithZone:" => retain_self,
    });
    cls!("NSUUID": "NSObject", class { "UUID" => uu_new } inst {
        "init" => uu_init, "initWithUUIDBytes:" => uu_init_bytes, "getUUIDBytes:" => uu_get, "UUIDString" => uu_string,
        "description" => uu_string, "copyWithZone:" => retain_self,
    });
    cls!("NSProcessInfo": "NSObject", class {} inst {
        "operatingSystemVersion" => pi_version, "isOperatingSystemAtLeastVersion:" => pi_at_least, "systemUptime" => pi_uptime,
        "beginActivityWithOptions:reason:" => pi_activity, "endActivity:" => ignore1, "globallyUniqueString" => pi_unique,
        "disableAutomaticTermination:" => ignore1, "disableSuddenTermination" => noop, "enableSuddenTermination" => noop,
    });
    cls!("NSBundle": "NSObject", class { "bundleForClass:" => bu_for_class } inst {
        "URLForResource:withExtension:" => bu_url, "pathForResource:ofType:" => bu_path, "URLForResource:withExtension:subdirectory:" => bu_url_in,
        "pathForResource:ofType:inDirectory:" => bu_path_in, "pathsForResourcesOfType:inDirectory:" => bu_paths, "URLsForResourcesWithExtension:subdirectory:" => bu_urls, "bundleURL" => bu_bundle_url,
        "resourceURL" => bu_res_url, "localizedStringForKey:value:table:" => bu_localized, "localizedInfoDictionary" => bu_localized_info,
    });
    cls!("NSThread": "NSObject", class {
        "isMainThread" => th_main, "currentThread" => th_current, "mainThread" => th_current, "sleepForTimeInterval:" => th_sleep,
    } inst { "isMainThread" => th_main, "setName:" => put_name, "name" => get_name });
}
