//! Key-value observing: observers of key paths, and setters of the program's own classes that report changes.
//!
//! A setter `setX:` of a guest class is replaced by `t_kvo` when somebody observes `x`. The trampoline
//! swaps the return address, so that the setter keeps all its arguments (also those on the stack).

use super::foundation::{Num, num_ar, nsstr, str_ar};
use super::*;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone)]
struct Obs {
    /// Object and key that change.
    leaf: Id,
    key: String,
    root: Id,
    path: String,
    who: Id,
    ctx: usize,
    opts: u64,
}
static OBSERVERS: Mutex<Vec<Obs>> = Mutex::new(Vec::new());
static OBSERVED: AtomicBool = AtomicBool::new(false);
/// Original implementations of hooked setters by (class, selector).
static HOOKS: Mutex<Option<HashMap<(usize, Sel), usize>>> = Mutex::new(None);

fn observers<R>(f: impl FnOnce(&mut Vec<Obs>) -> R) -> R {
    f(&mut OBSERVERS.lock().unwrap_or_else(|e| e.into_inner()))
}
struct Call {
    obj: Id,
    sel: Sel,
    cls: usize,
    key: String,
    ret: usize,
    old: Vec<(Obs, Id)>,
}
thread_local! {
    static CALLS: RefCell<Vec<Call>> = const { RefCell::new(Vec::new()) };
}
fn key_of(sel: Sel) -> String {
    let n = sel_name(sel);
    let n = n.trim_start_matches("set").trim_end_matches(':');
    let mut c = n.chars();
    c.next().into_iter().flat_map(|f| f.to_lowercase()).chain(c).collect()
}
fn old_values(o: Id, key: &str) -> Vec<(Obs, Id)> {
    let l: Vec<Obs> = observers(|l| l.iter().filter(|x| x.leaf == o && x.key == key).cloned().collect());
    l.into_iter()
        .map(|x| {
            let v = if x.opts & 2 != 0 { retain(kvc::value_at(x.root, &x.path)) } else { 0 };
            (x, v)
        })
        .collect()
}
/// Before a hooked setter: returns the original method and puts `after` in place of the return address.
extern "sysv64" fn enter(o: Id, sel: Sel, ret: *mut usize) -> usize {
    let below = CALLS.with_borrow(|c| c.last().filter(|c| c.obj == o && c.sel == sel).map(|c| c.cls));
    let mut cls = class_of(o);
    let mut skipping = below.is_some();
    let mut found = None;
    while cls != 0 {
        let imp = HOOKS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|h| h.get(&(cls, sel)).copied());
        if let Some(i) = imp {
            if skipping {
                skipping = Some(cls) != below;
            } else {
                found = Some((cls, i));
                break;
            }
        }
        cls = rt(|r| r.classes.get(&cls).map_or(0, |c| c.sup));
    }
    let Some((cls, imp)) = found else { fatal(&format!("KVO: Methode {} fehlt", sel_name(sel))) };
    let key = key_of(sel);
    let old = if below.is_some() { Vec::new() } else { old_values(o, &key) };
    retain(o);
    // SAFETY: `ret` is the slot of the return address in the trampoline's caller frame.
    let back = unsafe { std::ptr::replace(ret, crate::macrt::arm::sig::note(file!(), stringify!(after), after as *const () as usize)) };
    CALLS.with_borrow_mut(|c| c.push(Call { obj: o, sel, cls, key, ret: back, old }));
    imp
}
extern "sysv64" fn leave() -> usize {
    let Some(c) = CALLS.with_borrow_mut(|c| c.pop()) else { fatal("KVO: Rücksprung fehlt") };
    for (x, old) in &c.old {
        tell(x, *old);
        release(*old);
    }
    if !c.old.is_empty() {
        kvc::refresh(0);
    }
    let _ = c.key;
    release(c.obj);
    c.ret
}
#[unsafe(naked)]
unsafe extern "sysv64" fn t_kvo() {
    core::arch::naked_asm!(
        "push rbp",
        "mov rbp, rsp",
        "sub rsp, 192",
        "mov [rsp], rdi",
        "mov [rsp+8], rsi",
        "mov [rsp+16], rdx",
        "mov [rsp+24], rcx",
        "mov [rsp+32], r8",
        "mov [rsp+40], r9",
        "mov [rsp+48], rax",
        "movaps [rsp+64], xmm0",
        "movaps [rsp+80], xmm1",
        "movaps [rsp+96], xmm2",
        "movaps [rsp+112], xmm3",
        "lea rdx, [rbp+8]",
        "call {enter}",
        "mov r11, rax",
        "mov rdi, [rsp]",
        "mov rsi, [rsp+8]",
        "mov rdx, [rsp+16]",
        "mov rcx, [rsp+24]",
        "mov r8, [rsp+32]",
        "mov r9, [rsp+40]",
        "mov rax, [rsp+48]",
        "movaps xmm0, [rsp+64]",
        "movaps xmm1, [rsp+80]",
        "movaps xmm2, [rsp+96]",
        "movaps xmm3, [rsp+112]",
        "leave",
        "jmp r11",
        enter = sym enter,
    )
}
/// Where hooked setters return to: the stack is as after the caller's `call`.
#[unsafe(naked)]
unsafe extern "sysv64" fn after() {
    core::arch::naked_asm!(
        "sub rsp, 16",
        "call {leave}",
        "add rsp, 16",
        "jmp rax",
        leave = sym leave,
    )
}

fn hook(o: Id, key: &str) {
    if key.is_empty() {
        return;
    }
    let sel = sel_intern(format!("set{}{}:", key[..1].to_uppercase(), &key[1..]).as_bytes());
    let mut cls = class_of(o);
    while cls != 0 {
        let (imp, host, sup) = rt(|r| r.classes.get(&cls).map_or((None, true, 0), |c| (c.methods.get(&sel).copied(), c.host, c.sup)));
        if host {
            return;
        }
        let t = t_kvo as *const () as usize;
        if let Some(i) = imp
            && i != t
        {
            HOOKS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert((cls, sel), i);
            rt(|r| {
                if let Some(c) = r.classes.get_mut(&cls) {
                    c.methods.insert(sel, t);
                }
                r.flush_cache();
            });
        }
        cls = sup;
    }
}

extern "sysv64" fn kv_add(o: Id, _s: Sel, who: Id, key: Id, opts: u64, ctx: usize) {
    let path = nsstr(key);
    let (leaf, k) = match path.rsplit_once('.') {
        Some((p, k)) => (kvc::value_at(o, p), k.to_string()),
        None => (o, path.clone()),
    };
    hook(leaf, &k);
    let x = Obs { leaf, key: k, root: o, path, who, ctx, opts };
    observers(|l| l.push(x.clone()));
    OBSERVED.store(true, Ordering::SeqCst);
    if opts & 4 != 0 {
        tell(&x, 0);
    }
}
extern "sysv64" fn kv_remove(o: Id, _s: Sel, who: Id, key: Id) {
    let k = nsstr(key);
    observers(|l| l.retain(|x| !(x.root == o && x.path == k && x.who == who)));
}
extern "sysv64" fn kv_remove_ctx(o: Id, _s: Sel, who: Id, key: Id, ctx: usize) {
    let k = nsstr(key);
    observers(|l| l.retain(|x| !(x.root == o && x.path == k && x.who == who && x.ctx == ctx)));
}
pub extern "sysv64" fn kv_did(o: Id, _s: Sel, key: Id) {
    changed(o, &nsstr(key))
}
fn tell(x: &Obs, old: Id) {
    let s = sel!("observeValueForKeyPath:ofObject:change:context:");
    if !observers(|l| l.iter().any(|y| y.who == x.who && y.root == x.root && y.ctx == x.ctx && y.path == x.path)) || !responds(x.who, s) {
        return;
    }
    let some = |v: Id| if v == 0 { send0(host_class("NSNull"), sel!("null")) } else { v };
    let mut info = vec![(str_ar("kind"), num_ar(Num::I(1)))];
    if x.opts & 1 != 0 {
        info.push((str_ar("new"), some(kvc::value_at(x.root, &x.path))));
    }
    if x.opts & 2 != 0 && old != 0 {
        info.push((str_ar("old"), old));
    }
    let ir = resolve_send(x.who, s, class_of(x.who));
    // SAFETY: -observeValueForKeyPath:ofObject:change:context:.
    let f: extern "sysv64" fn(Id, Sel, Id, Id, Id, usize) = unsafe { std::mem::transmute(ir.imp) };
    f(ir.recv, s, str_ar(&x.path), x.root, ar(foundation::new_dict(&info)), x.ctx);
}
/// A property of `o` has a new value.
pub fn changed(o: Id, key: &str) {
    if !OBSERVED.load(Ordering::Relaxed) {
        return;
    }
    let l: Vec<Obs> = observers(|l| l.iter().filter(|x| x.leaf == o && x.key == key).cloned().collect());
    for x in l {
        tell(&x, 0);
    }
}
/// The object is gone.
pub fn forget(o: Id) {
    if OBSERVED.load(Ordering::Relaxed) {
        observers(|l| l.retain(|x| x.root != o && x.leaf != o && x.who != o));
    }
}
pub fn reset() {
    observers(|l| l.clear());
}
extern "sysv64" fn kp_affecting(_c: usize, _s: Sel, _k: Id) -> Id {
    send0(host_class("NSSet"), sel!("set"))
}
extern "sysv64" fn kp_auto(_c: usize, _s: Sel, _k: Id) -> i8 {
    1
}
pub fn extend(defs: &mut Vec<ClassDef>) {
    appkit::more::add(
        defs,
        "NSObject",
        "",
        &[
            ("keyPathsForValuesAffectingValueForKey:", crate::macrt::arm::sig::note(file!(), stringify!(kp_affecting), kp_affecting as *const () as usize)),
            ("automaticallyNotifiesObserversForKey:", crate::macrt::arm::sig::note(file!(), stringify!(kp_auto), kp_auto as *const () as usize)),
        ],
        &[
            ("addObserver:forKeyPath:options:context:", crate::macrt::arm::sig::note(file!(), stringify!(kv_add), kv_add as *const () as usize)),
            ("removeObserver:forKeyPath:", crate::macrt::arm::sig::note(file!(), stringify!(kv_remove), kv_remove as *const () as usize)),
            ("removeObserver:forKeyPath:context:", crate::macrt::arm::sig::note(file!(), stringify!(kv_remove_ctx), kv_remove_ctx as *const () as usize)),
            ("didChangeValueForKey:", crate::macrt::arm::sig::note(file!(), stringify!(kv_did), kv_did as *const () as usize)),
        ],
    );
}
