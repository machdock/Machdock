//! Who handles an action: the chain from the focused view over its view controllers, the window
//! and its controller to the program, and the parents of view controllers.

use super::*;
use std::sync::{LazyLock, Mutex};

#[derive(Default)]
struct Links {
    /// view → its view controller
    owner: HashMap<Id, Id>,
    /// view controller → parent
    parent: HashMap<Id, Id>,
    /// set by the program
    next: HashMap<Id, Id>,
    /// everything the tables point to
    used: std::collections::HashSet<Id>,
}
static LINKS: LazyLock<Mutex<Links>> = LazyLock::new(Default::default);

fn links<R>(f: impl FnOnce(&mut Links) -> R) -> R {
    f(&mut LINKS.lock().unwrap_or_else(|e| e.into_inner()))
}
pub fn forget(o: Id) {
    links(|l| {
        for m in [&mut l.owner, &mut l.parent, &mut l.next] {
            m.remove(&o);
        }
        if l.used.remove(&o) {
            for m in [&mut l.owner, &mut l.parent, &mut l.next] {
                m.retain(|_, v| *v != o);
            }
        }
    })
}
pub fn set_owner(view: Id, vc: Id) {
    if view != 0 {
        links(|l| {
            l.used.insert(vc);
            l.owner.insert(view, vc)
        });
    }
}
pub fn set_parent(vc: Id, parent: Id) {
    links(|l| {
        if parent == 0 {
            l.parent.remove(&vc);
        } else {
            l.used.insert(parent);
            l.parent.insert(vc, parent);
        }
    });
}
pub fn parent(vc: Id) -> Id {
    links(|l| l.parent.get(&vc).copied()).unwrap_or(0)
}
fn above(view: Id) -> Id {
    match send0(view, sel!("superview")) {
        0 => send0(view, sel!("window")),
        s => s,
    }
}
pub fn next(o: Id) -> Id {
    let (set, owner) = links(|l| (l.next.get(&o).copied(), l.owner.get(&o).copied()));
    if let Some(n) = set {
        return n;
    }
    if is_kind(o, "NSView") {
        return owner.filter(|v| *v != 0).unwrap_or_else(|| above(o));
    }
    if is_kind(o, "NSViewController") {
        let loaded = send0(o, sel!("isViewLoaded")) & 0xFF != 0;
        let up = if loaded { above(send0(o, sel!("view"))) } else { 0 };
        return if up != 0 { up } else { parent(o) };
    }
    if is_kind(o, "NSWindow") { send0(o, sel!("windowController")) } else { 0 }
}
extern "sysv64" fn r_next(o: Id, _s: Sel) -> Id {
    next(o)
}
extern "sysv64" fn r_set_next(o: Id, _s: Sel, n: Id) {
    links(|l| {
        l.used.insert(n);
        l.next.insert(o, n)
    });
}
extern "sysv64" fn r_try(o: Id, _s: Sel, a: Sel, x: Id) -> i8 {
    let mut r = o;
    for _ in 0..200 {
        if r == 0 {
            break;
        }
        if responds(r, a) {
            send1(r, a, x);
            return 1;
        }
        r = send0(r, sel!("nextResponder"));
    }
    0
}
extern "sysv64" fn r_supplemental(o: Id, _s: Sel, a: Sel, x: Id) -> Id {
    if responds(o, a) {
        return o;
    }
    match send0(o, sel!("nextResponder")) {
        0 => 0,
        n => send2(n, sel!("supplementalTargetForAction:sender:"), a, x),
    }
}
/// The object for an action without a target, looked for from each of `starts`.
pub fn target(a: Sel, sender: Id, starts: &[Id]) -> Id {
    for &first in starts {
        let mut r = first;
        for _ in 0..200 {
            if r == 0 {
                break;
            }
            if responds(r, a) {
                return r;
            }
            if is_kind(r, "NSResponder") {
                let t = send2(r, sel!("supplementalTargetForAction:sender:"), a, sender);
                if t != 0 && responds(t, a) {
                    return t;
                }
            }
            for s in [sel!("delegate"), sel!("document")] {
                let window = is_kind(r, "NSWindow") && s == sel!("delegate") || is_kind(r, "NSWindowController") && s == sel!("document");
                let d = if window && responds(r, s) { send0(r, s) } else { 0 };
                if d != 0 && responds(d, a) {
                    return d;
                }
            }
            r = send0(r, sel!("nextResponder"));
        }
    }
    0
}

extern "sysv64" fn vc_parent(o: Id, _s: Sel) -> Id {
    parent(o)
}
extern "sysv64" fn vc_leave(o: Id, _s: Sel) {
    let p = parent(o);
    if p != 0 {
        set_parent(o, 0);
        appkit::more::vc_drop_child(p, o);
    }
}
extern "sysv64" fn vc_set_parent(o: Id, _s: Sel, p: Id) {
    set_parent(o, p)
}

pub fn extend(d: &mut Vec<ClassDef>) {
    use super::appkit::more::add;
    macro_rules! l {
        ($($n:literal => $f:expr),* $(,)?) => { &[$(($n, crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize))),*] };
    }
    add(d, "NSResponder", "NSObject", &[], l! {
        "nextResponder" => r_next, "setNextResponder:" => r_set_next, "tryToPerform:with:" => r_try, "supplementalTargetForAction:sender:" => r_supplemental,
    });
    add(d, "NSViewController", "NSResponder", &[], l! { "parentViewController" => vc_parent, "setParentViewController:" => vc_set_parent, "removeFromParentViewController" => vc_leave });
}
