//! Key-value coding for any object and Cocoa bindings (a control shows a value and writes it back).

use super::foundation::{Num, array_items, dict_entries, nsstr, num_ar, num_of, str_ar};
use super::sysfw::{arr, int, one, singleton, zero};
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

/// Type string of the guest method `sel`, looked up in the class records.
fn method_types(mut cls: usize, sel: Sel) -> Option<String> {
    let want = sel_name(sel);
    for _ in 0..64 {
        let (host, sup) = rt(|r| r.classes.get(&cls).map(|c| (c.host, c.sup)))?;
        if host {
            return None;
        }
        // SAFETY: class_t of a loaded image: bits at 32, class_ro_t with its method list at 32.
        unsafe {
            let ro = (*((cls + 32) as *const usize)) & 0x0000_7FFF_FFFF_FFF8;
            let list = if ro == 0 { 0 } else { *((ro + 32) as *const usize) };
            if list != 0 {
                let (flags, n) = (*(list as *const u32), *((list + 4) as *const u32) as usize);
                let size = (flags & 0xFFFC) as usize;
                for m in (0..n).map(|i| list + 8 + i * size) {
                    let (name, types) = if flags & 0x8000_0000 != 0 {
                        let rel = |a: usize| (a as isize + *(a as *const i32) as isize) as usize;
                        (*(rel(m) as *const usize), rel(m + 4))
                    } else {
                        (*(m as *const usize), *((m + 8) as *const usize))
                    };
                    if types != 0 && (name == sel || name != 0 && shims::cstring_lossy(name as *const u8) == want) {
                        return Some(shims::cstring_lossy(types as *const u8));
                    }
                }
            }
        }
        cls = sup;
    }
    None
}
/// First type character of the part `t`, without qualifiers.
fn type_char(t: &str) -> u8 {
    t.bytes().find(|c| !b"rnNoORV".contains(c)).unwrap_or(b'@')
}
fn boxed(o: Id, s: Sel, t: u8) -> Id {
    match t {
        b'd' => num_ar(Num::D(send_f64_0(o, s))),
        b'f' => {
            let ir = resolve_send(o, s, class_of(o));
            // SAFETY: a getter returning float.
            let f: extern "sysv64" fn(Id, Sel) -> f32 = unsafe { std::mem::transmute(ir.imp) };
            num_ar(Num::D(f(ir.recv, s) as f64))
        }
        b'B' | b'c' | b'C' => num_ar(Num::B(send_bool0(o, s))),
        b'i' | b's' => int(send0(o, s) as i32 as i64),
        b'I' | b'S' => int(send0(o, s) as u32 as i64),
        b'q' | b'l' => int(send_i64_0(o, s)),
        b'Q' | b'L' => num_ar(Num::U(send0(o, s) as u64)),
        b'r' => {
            let ir = resolve_send(o, s, class_of(o));
            // SAFETY: a getter returning a rectangle.
            let f: extern "sysv64" fn(Id, Sel) -> Rect = unsafe { std::mem::transmute(ir.imp) };
            super::sysfw::rect_value(f(ir.recv, s))
        }
        b'z' => {
            let ir = resolve_send(o, s, class_of(o));
            // SAFETY: a getter returning a size.
            let f: extern "sysv64" fn(Id, Sel) -> Size = unsafe { std::mem::transmute(ir.imp) };
            super::sysfw::size_value(f(ir.recv, s))
        }
        _ => send0(o, s),
    }
}
/// Getters of the system's own classes that do not return an object.
fn host_type(name: &str) -> u8 {
    match name {
        "doubleValue" | "floatValue" | "alphaValue" | "timeIntervalSince1970" => b'd',
        "isEnabled" | "enabled" | "isHidden" | "hidden" | "boolValue" | "isEditable" | "editable" | "isSelected" => b'B',
        "count" | "length" | "integerValue" | "intValue" | "tag" | "state" | "selectedSegment" | "indexOfSelectedItem" | "selectedTag" | "hash" => b'q',
        "frame" | "bounds" | "visibleFrame" | "visibleRect" | "contentLayoutRect" => b'r',
        "contentSize" | "frameSize" | "size" | "intrinsicContentSize" => b'z',
        "active" | "visible" | "running" | "terminated" | "finishedLaunching" | "loading" => b'B',
        "processIdentifier" | "activationPolicy" | "windowNumber" | "level" | "numberOfItems" => b'q',
        // isVisible, isKeyWindow …
        n if n.len() > 2 && n.starts_with("is") && n.as_bytes()[2].is_ascii_uppercase() => b'B',
        _ => b'@',
    }
}
/// `-valueForKey:` for anything.
pub fn value_for(o: Id, key: &str) -> Id {
    if o == 0 || key.is_empty() {
        return 0;
    }
    if is_kind(o, "NSDictionary") {
        return send1(o, sel!("objectForKey:"), str_ar(key));
    }
    if is_kind(o, "NSArray") || is_kind(o, "NSSet") {
        if key == "@count" {
            return int(array_items(o).len() as i64);
        }
        let v: Vec<Id> = array_items(o)
            .into_iter()
            .map(|x| match value_for(x, key) {
                0 => send0(host_class("NSNull"), sel!("null")),
                v => v,
            })
            .collect();
        return arr(&v);
    }
    if key == "self" {
        return o;
    }
    let cap = key.chars().next().map(|c| format!("is{}{}", c.to_uppercase(), &key[c.len_utf8()..])).unwrap_or_default();
    for k in [key, &cap] {
        let s = sel_intern(k.as_bytes());
        if responds(o, s) {
            let t = method_types(class_of(o), s).or_else(|| types_of_imp(resolve_send(o, s, class_of(o)).imp)).map_or_else(|| {
                let imp = resolve_send(o, s, class_of(o)).imp;
                super::sysfw::getter_type(imp).unwrap_or_else(|| host_type(k))
            }, |t| if t.starts_with("{CGRect") { b'r' } else if t.starts_with("{CGSize") { b'z' } else { type_char(&t) });
            return boxed(o, s, t);
        }
    }
    if guest_implements(o, sel!("valueForUndefinedKey:")) {
        return send1(o, sel!("valueForUndefinedKey:"), str_ar(key));
    }
    eprintln!("[macrt] valueForKey: {} hat kein „{key}“", class_name(class_of(o)));
    0
}
pub fn value_at(mut o: Id, path: &str) -> Id {
    for k in path.split('.') {
        if k.starts_with('@') && k != "@count" {
            continue;
        }
        o = value_for(o, k);
    }
    o
}
/// `-setValue:forKey:` with unboxing for setters that take plain numbers.
pub fn set_value(o: Id, key: &str, v: Id) {
    if o == 0 || key.is_empty() {
        return;
    }
    if is_kind(o, "NSMutableDictionary") {
        let k = str_ar(key);
        if v == 0 { send1(o, sel!("removeObjectForKey:"), k) } else { send2(o, sel!("setObject:forKey:"), v, k) };
        return;
    }
    let cap: String = key.chars().next().map(|c| format!("{}{}", c.to_uppercase(), &key[c.len_utf8()..])).unwrap_or_default();
    let s = sel_intern(format!("set{cap}:").as_bytes());
    if !responds(o, s) {
        return appkit::set_key(o, key, v);
    }
    let t = match method_types(class_of(o), s).or_else(|| types_of_imp(resolve_send(o, s, class_of(o)).imp)) {
        // "v24@0:8q16": return, self, _cmd, argument.
        Some(t) => t.split(|c: char| c.is_ascii_digit()).filter(|p| !p.is_empty()).nth(3).map_or(b'@', type_char),
        None => host_type(key),
    };
    let n = num_of(v);
    let ir = resolve_send(o, s, class_of(o));
    // SAFETY: a setter with the argument type its type string names.
    unsafe {
        match t {
            b'd' => std::mem::transmute::<usize, extern "sysv64" fn(Id, Sel, f64)>(ir.imp)(ir.recv, s, n.map_or(0.0, |n| n.f())),
            b'f' => std::mem::transmute::<usize, extern "sysv64" fn(Id, Sel, f32)>(ir.imp)(ir.recv, s, n.map_or(0.0, |n| n.f()) as f32),
            b'@' | b'#' | b'^' => {
                send1(o, s, v);
            }
            _ => {
                send1(o, s, n.map_or(0, |n| n.i()) as usize);
            }
        }
    }
}
extern "sysv64" fn kvc_get(o: Id, _s: Sel, k: Id) -> Id {
    value_for(o, &nsstr(k))
}
extern "sysv64" fn kvc_path(o: Id, _s: Sel, k: Id) -> Id {
    value_at(o, &nsstr(k))
}
extern "sysv64" fn kvc_set(o: Id, _s: Sel, v: Id, k: Id) {
    let k = nsstr(k);
    set_value(o, &k, v);
    appkit::extra::changed(o, &k);
}
fn set_at(o: Id, path: &str, v: Id) {
    let (t, k) = match path.rsplit_once('.') {
        Some((p, k)) => (value_at(o, p), k),
        None => (o, path),
    };
    set_value(t, k, v);
    appkit::extra::changed(t, k);
}
extern "sysv64" fn kvc_set_path(o: Id, _s: Sel, v: Id, k: Id) {
    set_at(o, &nsstr(k), v)
}

// ---------------------------------------------------------------- bindings

#[derive(Clone)]
struct Binding {
    view: Id,
    name: String,
    obj: Id,
    path: String,
    /// Value transformer (0 = none).
    tr: usize,
}
static BINDINGS: Mutex<Vec<Binding>> = Mutex::new(Vec::new());
static BUSY: AtomicBool = AtomicBool::new(false);
/// `tr` for NSNegateBoolean.
const NEGATE: usize = usize::MAX;

fn list() -> MutexGuard<'static, Vec<Binding>> {
    BINDINGS.lock().unwrap_or_else(|e| e.into_inner())
}
fn truth(v: Id) -> bool {
    num_of(v).is_some_and(|n| n.f() != 0.0)
}
pub fn bind(view: Id, name: &str, obj: Id, path: &str, options: Id) {
    if view == 0 || obj == 0 {
        return;
    }
    let opts = dict_entries(options);
    let opt = |k: &str| opts.iter().find(|e| nsstr(e.0) == k).map_or(0, |e| e.1);
    let tr = match (opt("NSValueTransformer"), opt("NSValueTransformerName")) {
        (0, 0) => 0,
        (0, n) if nsstr(n).contains("Negate") => NEGATE,
        (0, n) => send1(host_class("NSValueTransformer"), sel!("valueTransformerForName:"), n),
        (t, _) => t,
    };
    if tr != NEGATE {
        retain(tr);
    }
    let b = Binding { view, name: name.to_string(), obj, path: path.to_string(), tr };
    list().retain(|x| !(x.view == view && x.name == name));
    list().push(b.clone());
    show(&b);
}
/// The object is gone.
pub fn forget(o: Id) {
    if let Ok(mut l) = BINDINGS.try_lock() {
        l.retain(|b| b.view != o && b.obj != o);
    }
}
fn show(b: &Binding) {
    let v = value_at(b.obj, &b.path);
    let v = match b.tr {
        0 => v,
        NEGATE => num_ar(Num::B(!truth(v))),
        t => send1(t, sel!("transformedValue:"), v),
    };
    let n = num_of(v);
    let i = n.map_or(0, |n| n.i()) as usize;
    let o = b.view;
    let name = b.name.trim_end_matches(|c: char| c.is_ascii_digit());
    match name {
        "value" if is_kind(o, "NSButton") => {
            send1(o, sel!("setState:"), truth(v) as usize);
        }
        "value" | "displayPatternValue" if v == 0 => {
            send1(o, sel!("setStringValue:"), str_ar(""));
        }
        "value" | "displayPatternValue" => {
            send1(o, sel!("setObjectValue:"), v);
        }
        "enabled" | "hidden" | "editable" => {
            let s = match name {
                "enabled" => sel!("setEnabled:"),
                "hidden" => sel!("setHidden:"),
                _ => sel!("setEditable:"),
            };
            send1(o, s, n.map_or(v != 0, |n| n.f() != 0.0) as usize);
        }
        "selectedTag" => {
            send1(o, sel!("selectItemWithTag:"), i);
        }
        "selectedIndex" => {
            send1(o, if is_kind(o, "NSSegmentedControl") { sel!("setSelectedSegment:") } else { sel!("selectItemAtIndex:") }, i);
        }
        "title" | "label" => {
            send1(o, sel!("setTitle:"), if v == 0 { str_ar("") } else { v });
        }
        _ => {
            if v != 0 {
                set_value(o, name, v);
            }
        }
    }
}
/// The user changed the control `v`: bound values follow.
pub fn control_changed(v: Id) {
    if BUSY.load(Ordering::Relaxed) {
        return;
    }
    let l: Vec<Binding> = list().iter().filter(|b| b.view == v).cloned().collect();
    for b in l {
        let x = match b.name.as_str() {
            "value" if is_kind(v, "NSButton") => num_ar(Num::B(send_i64_0(v, sel!("state")) != 0)),
            "value" if is_kind(v, "NSSlider") || is_kind(v, "NSStepper") => num_ar(Num::D(send_f64_0(v, sel!("doubleValue")))),
            "value" => {
                let t = send0(v, sel!("stringValue"));
                match nsstr(t).trim().parse::<i64>() {
                    Ok(i) if num_of(value_at(b.obj, &b.path)).is_some() => int(i),
                    _ => t,
                }
            }
            "selectedTag" => int(send_i64_0(v, sel!("selectedTag"))),
            "selectedIndex" => int(send_i64_0(v, sel!("indexOfSelectedItem"))),
            _ => continue,
        };
        let x = match b.tr {
            0 => x,
            NEGATE => num_ar(Num::B(!truth(x))),
            t => send1(t, sel!("reverseTransformedValue:"), x),
        };
        BUSY.store(true, Ordering::Relaxed);
        set_at(b.obj, &b.path, x);
        BUSY.store(false, Ordering::Relaxed);
        refresh(v);
    }
}
/// Shows all bound values again (except in the control that just changed).
pub fn refresh(but: Id) {
    if BUSY.swap(true, Ordering::Relaxed) {
        return;
    }
    let l: Vec<Binding> = list().iter().filter(|b| b.view != but).cloned().collect();
    l.iter().for_each(show);
    BUSY.store(false, Ordering::Relaxed);
}
extern "sysv64" fn o_bind(o: Id, _s: Sel, name: Id, to: Id, path: Id, opt: Id) {
    bind(o, &nsstr(name), to, &nsstr(path), opt)
}
extern "sysv64" fn o_unbind(o: Id, _s: Sel, name: Id) {
    let n = nsstr(name);
    list().retain(|b| !(b.view == o && b.name == n));
}
pub extern "sysv64" fn defaults(_o: Id, _s: Sel) -> Id {
    send0(host_class("NSUserDefaults"), sel!("standardUserDefaults"))
}

pub fn extend(defs: &mut Vec<ClassDef>) {
    appkit::more::add(defs, "NSObject", "", &[], &[
        ("valueForKey:", crate::macrt::arm::sig::note(file!(), stringify!(kvc_get), kvc_get as *const () as usize)),
        ("valueForKeyPath:", crate::macrt::arm::sig::note(file!(), stringify!(kvc_path), kvc_path as *const () as usize)),
        ("setValue:forKey:", crate::macrt::arm::sig::note(file!(), stringify!(kvc_set), kvc_set as *const () as usize)),
        ("setValue:forKeyPath:", crate::macrt::arm::sig::note(file!(), stringify!(kvc_set_path), kvc_set_path as *const () as usize)),
        ("bind:toObject:withKeyPath:options:", crate::macrt::arm::sig::note(file!(), stringify!(o_bind), o_bind as *const () as usize)),
        ("unbind:", crate::macrt::arm::sig::note(file!(), stringify!(o_unbind), o_unbind as *const () as usize)),
    ]);
    appkit::more::add(defs, "NSUserDefaultsController", "NSObject", &[("sharedUserDefaultsController", crate::macrt::arm::sig::note(file!(), stringify!(singleton), singleton as *const () as usize))], &[
        ("values", crate::macrt::arm::sig::note(file!(), stringify!(defaults), defaults as *const () as usize)),
        ("defaults", crate::macrt::arm::sig::note(file!(), stringify!(defaults), defaults as *const () as usize)),
        ("appliesImmediately", crate::macrt::arm::sig::note(file!(), stringify!(one), one as *const () as usize)),
        ("save:", crate::macrt::arm::sig::note(file!(), stringify!(zero), zero as *const () as usize)),
        ("revert:", crate::macrt::arm::sig::note(file!(), stringify!(zero), zero as *const () as usize)),
    ]);
}
