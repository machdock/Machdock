//! NSSplitView, NSSplitViewController and NSCell.

use super::appkit::{self, vread, vwrite};
use super::foundation::{array_items, num_of, str_ar};
use super::sysfw::{arr, make, on, prop, props, set_prop};
use super::*;

// ---------------------------------------------------------------- NSSplitView

fn divider(o: Id) -> f64 {
    match num_of(prop(o, "dividerStyle")).map_or(1, |n| n.i()) {
        1 => 9.0,
        3 => 10.0,
        _ => 1.0,
    }
}
fn vertical(o: Id) -> bool {
    num_of(prop(o, "vertical")).is_some_and(|n| n.i() != 0)
}
fn panes(o: Id) -> Vec<Id> {
    vread(o, |d| d.subviews.clone()).into_iter().filter(|v| !vread(*v, |d| d.hidden) && prop(*v, "wmAccessory") == 0).collect()
}
/// Bars at the bottom (true) or top of a pane: controller, view and height of the ones shown.
fn bars(pane: Id, bottom: bool) -> Vec<(Id, f64)> {
    let it = prop(pane, "wmSplitItem");
    if it == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for c in array_items(prop(it, if bottom { "wmBottomBars" } else { "wmTopBars" })) {
        let v = send0(c, sel!("view"));
        if v == 0 || num_of(prop(c, "hidden")).is_some_and(|n| n.i() != 0) {
            continue;
        }
        let h = appkit::more::preferred_size(c).map_or(0.0, |z| z.h);
        let h = if h > 0.0 { h } else { vread(v, |d| d.frame.h) };
        out.push((v, if h > 0.0 { h } else { 24.0 }));
    }
    out
}
/// Least and greatest size of a pane, and whether it keeps its size when the window grows.
fn limits(pane: Id) -> (f64, f64, bool) {
    let it = prop(pane, "wmSplitItem");
    let n = |k: &str| num_of(prop(it, k)).map(|n| n.f());
    if it == 0 {
        return (0.0, f64::MAX, false);
    }
    let side = num_of(prop(it, "behavior")).is_some_and(|b| b.i() == 1);
    let lo = n("minimumThickness").filter(|v| *v > 0.0).unwrap_or(if side { 140.0 } else { 0.0 });
    let hi = n("maximumThickness").filter(|v| *v > 0.0).unwrap_or(f64::MAX);
    (lo, hi.max(lo), side || n("holdingPriority").is_some_and(|p| p > 250.0))
}
/// Places the panes next to each other (or below each other) in the space there is.
pub fn layout(o: Id) {
    let v = panes(o);
    let f = vread(o, |d| d.frame);
    if v.is_empty() || f.w <= 0.0 || f.h <= 0.0 {
        return;
    }
    let (side, gap) = (vertical(o), divider(o));
    let room = ((if side { f.w } else { f.h }) - gap * (v.len() - 1) as f64).max(0.0);
    let mut z: Vec<f64> = v.iter().map(|p| vread(*p, |d| if side { d.frame.w } else { d.frame.h })).collect();
    let mut lim: Vec<(f64, f64, bool)> = v.iter().map(|p| limits(*p)).collect();
    if !side {
        // a SwiftUI bar between the panes is as tall as its content
        for (p, l) in v.iter().zip(lim.iter_mut()) {
            let c = prop(prop(*p, "wmSplitItem"), "viewController");
            if c != 0 && class_name(class_of(c)).contains("NSHostingController") {
                let h = appkit::more::preferred_size(c).map_or(0.0, |z| z.h);
                if (1.0..=100.0).contains(&h) {
                    *l = (h, h, true);
                }
            }
        }
    }
    let managed = v.iter().any(|p| prop(*p, "wmSplitItem") != 0);
    if z.iter().sum::<f64>() <= 0.0 {
        z = vec![room / v.len() as f64; v.len()];
    }
    if managed {
        for (z, l) in z.iter_mut().zip(&lim) {
            *z = z.clamp(l.0, l.1);
        }
        // a side bar leaves room for what it belongs to
        for (p, z) in v.iter().zip(z.iter_mut()) {
            if v.len() > 1 && num_of(prop(prop(*p, "wmSplitItem"), "behavior")).is_some_and(|b| b.i() == 1) {
                *z = z.min((room * 0.45).max(140.0));
            }
        }
        let flex = lim.iter().rposition(|l| !l.2).unwrap_or(v.len() - 1);
        let rest: f64 = z.iter().enumerate().filter(|(i, _)| *i != flex).map(|e| e.1).sum();
        z[flex] = (room - rest).max(0.0);
    } else {
        let k = room / z.iter().sum::<f64>();
        z.iter_mut().for_each(|z| *z *= k);
    }
    let mut at = 0.0;
    for (p, z) in v.iter().zip(z) {
        let r = if side { Rect { x: at, y: 0.0, w: z, h: f.h } } else { Rect { x: 0.0, y: f.h - at - z, w: f.w, h: z } };
        at += z + gap;
        // bars of the pane take their part of it
        let mut r = r;
        for (bottom, list) in [(true, bars(*p, true)), (false, bars(*p, false))] {
            for (v, h) in list {
                let h = h.min(r.h);
                let b = if bottom { Rect { h, ..r } } else { Rect { y: r.y + r.h - h, h, ..r } };
                if bottom {
                    r.y += h;
                }
                r.h -= h;
                if vread(v, |d| d.superview) != o {
                    set_prop(v, "wmAccessory", sysfw::int(1));
                    send1(o, sel!("addSubview:"), v);
                }
                if vread(v, |d| d.frame) != b {
                    appkit::set_view_frame(v, b);
                }
            }
        }
        if vread(*p, |d| d.frame) != r {
            appkit::set_view_frame(*p, r);
        }
    }
}
extern "sysv64" fn sp_adjust(o: Id, _s: Sel) {
    layout(o)
}
extern "sysv64" fn sp_thickness(o: Id, _s: Sel) -> f64 {
    divider(o)
}
extern "sysv64" fn sp_set_position(o: Id, _s: Sel, p: f64, i: usize) {
    let (v, side, gap) = (panes(o), vertical(o), divider(o));
    if i + 1 >= v.len() {
        return;
    }
    let len = |p: Id| vread(p, |d| if side { d.frame.w } else { d.frame.h });
    let before: f64 = v[..i].iter().map(|p| len(*p) + gap).sum();
    let both = len(v[i]) + len(v[i + 1]);
    let a = (p - before).clamp(0.0, both);
    for (p, z) in [(v[i], a), (v[i + 1], both - a)] {
        vwrite(p, |d| if side { d.frame.w = z } else { d.frame.h = z });
    }
    layout(o);
}
extern "sysv64" fn sp_collapsed(_o: Id, _s: Sel, v: Id) -> i8 {
    vread(v, |d| d.hidden) as i8
}
extern "sysv64" fn sp_add(o: Id, _s: Sel, v: Id) {
    send1(o, sel!("addSubview:"), v);
    layout(o);
}
extern "sysv64" fn sp_insert(o: Id, _s: Sel, v: Id, i: usize) {
    send1(o, sel!("addSubview:"), v);
    vwrite(o, |d| {
        d.subviews.retain(|x| *x != v);
        let i = i.min(d.subviews.len());
        d.subviews.insert(i, v);
    });
    layout(o);
}
extern "sysv64" fn sp_subviews(o: Id, _s: Sel) -> Id {
    arr(&vread(o, |d| d.subviews.clone()))
}

// ---------------------------------------------------------------- NSSplitViewItem, NSSplitViewController

extern "sysv64" fn it_with(c: usize, s: Sel, vc: Id) -> Id {
    let o = sysfw::fresh(c, s);
    set_prop(o, "viewController", vc);
    let n = sel_name(s);
    let b = if n.starts_with("sidebar") { 1 } else if n.starts_with("contentList") { 2 } else if n.starts_with("inspector") { 3 } else { 0 };
    set_prop(o, "behavior", sysfw::int(b));
    o
}
fn relayout_item(it: Id) {
    let vc = prop(it, "viewController");
    let p = if vc != 0 && send0(vc, sel!("isViewLoaded")) & 0xFF != 0 { send0(vc, sel!("view")) } else { 0 };
    let sv = if p != 0 { vread(p, |d| d.superview) } else { 0 };
    if sv != 0 && is_kind(sv, "NSSplitView") {
        layout(sv);
    }
}
extern "sysv64" fn it_add_bar(o: Id, s: Sel, c: Id) {
    let key = if sel_name(s).starts_with("addBottom") { "wmBottomBars" } else { "wmTopBars" };
    let mut v = array_items(prop(o, key));
    if c != 0 && !v.contains(&c) {
        v.push(c);
        set_prop(o, key, arr(&v));
        set_prop(c, "wmBarItem", o);
        relayout_item(o);
    }
}
extern "sysv64" fn it_bars(o: Id, s: Sel) -> Id {
    arr(&array_items(prop(o, if sel_name(s).starts_with("bottom") { "wmBottomBars" } else { "wmTopBars" })))
}
extern "sysv64" fn bar_set_hidden(o: Id, _s: Sel, h: u64) {
    set_prop(o, "hidden", sysfw::int(on(h) as i64));
    if send0(o, sel!("isViewLoaded")) & 0xFF != 0 {
        send1(send0(o, sel!("view")), sel!("setHidden:"), on(h) as usize);
    }
    let it = prop(o, "wmBarItem");
    if it != 0 {
        relayout_item(it);
    }
}
extern "sysv64" fn bar_hidden(o: Id, _s: Sel) -> i8 {
    num_of(prop(o, "hidden")).is_some_and(|n| n.i() != 0) as i8
}
extern "sysv64" fn it_set_collapsed(o: Id, _s: Sel, v: u64) {
    let vc = prop(o, "viewController");
    if vc != 0 {
        let p = send0(vc, sel!("view"));
        send1(p, sel!("setHidden:"), on(v) as usize);
        layout(vread(p, |d| d.superview));
    }
    set_prop(o, "collapsed_", sysfw::int(on(v) as i64));
}
extern "sysv64" fn it_collapsed(o: Id, _s: Sel) -> i8 {
    num_of(prop(o, "collapsed_")).is_some_and(|n| n.i() != 0) as i8
}
fn split_of(o: Id) -> Id {
    if prop(o, "splitView") == 0 {
        let v = make("NSSplitView");
        set_prop(v, "vertical", sysfw::int(1));
        set_prop(v, "dividerStyle", sysfw::int(2));
        appkit::set_view_frame(v, Rect { x: 0.0, y: 0.0, w: 480.0, h: 300.0 });
        set_prop(o, "splitView", v);
    }
    prop(o, "splitView")
}
extern "sysv64" fn sc_split(o: Id, _s: Sel) -> Id {
    split_of(o)
}
fn fill(o: Id) {
    let v = split_of(o);
    let before = vread(v, |d| d.subviews.len());
    for it in array_items(prop(o, "splitViewItems")) {
        let vc = prop(it, "viewController");
        if vc == 0 {
            continue;
        }
        let p = send0(vc, sel!("view"));
        if p != 0 && vread(p, |d| d.superview) != v {
            set_prop(p, "wmSplitItem", it);
            send1(v, sel!("addSubview:"), p);
            if it_collapsed(it, 0) != 0 {
                send1(p, sel!("setHidden:"), 1);
            }
        }
    }
    // room for the panes as they were designed
    let p = panes(v);
    if p.len() > 1 && p.len() > before {
        let side = vertical(v);
        let f = vread(v, |d| d.frame);
        let z: Vec<Rect> = p.iter().map(|p| vread(*p, |d| d.frame)).collect();
        let sum = z.iter().map(|z| if side { z.w } else { z.h }).sum::<f64>().min(1000.0);
        let n = if side { Size { w: f.w.max(sum), h: z.iter().fold(f.h, |m, z| m.max(z.h)).min(700.0) } } else { Size { w: f.w, h: f.h.max(sum) } };
        if vread(v, |d| d.superview == 0 && d.window == 0) && (n.w > f.w || n.h > f.h) {
            vwrite(v, |d| d.frame = Rect { w: n.w, h: n.h, ..f });
        } else if let w = vread(v, |d| d.window)
            && w != 0
            && send0(w, sel!("contentView")) == v
            && (n.w > f.w || n.h > f.h)
        {
            super::appkit::autolayout::send_size(w, sel!("setContentSize:"), n);
        }
    }
    layout(v);
}
extern "sysv64" fn sc_load(o: Id, _s: Sel) {
    let v = split_of(o);
    send1(o, sel!("setView:"), v);
    fill(o);
}
/// AppKit pins a split view that sits inside another view of its controller to that view.
extern "sysv64" fn sc_did_load(o: Id, _s: Sel) {
    let (v, own) = (split_of(o), send0(o, sel!("view")));
    if v != own && own != 0 && vread(v, |d| d.superview) == own {
        let f = vread(own, |d| d.frame);
        send1(v, sel!("setTranslatesAutoresizingMaskIntoConstraints:"), 1);
        send1(v, sel!("setAutoresizingMask:"), 18);
        appkit::set_view_frame(v, Rect { x: 0.0, y: 0.0, w: f.w, h: f.h });
    }
    fill(o);
}
extern "sysv64" fn sc_set_items(o: Id, _s: Sel, l: Id) {
    let mut v = array_items(prop(o, "splitViewItems"));
    if is_kind(l, "NSArray") { v = array_items(l) } else { v.push(l) }
    set_prop(o, "splitViewItems", arr(&v));
    if send0(o, sel!("isViewLoaded")) & 0xFF != 0 {
        fill(o);
    }
}
extern "sysv64" fn sc_items(o: Id, _s: Sel) -> Id {
    arr(&array_items(prop(o, "splitViewItems")))
}
extern "sysv64" fn sc_add(o: Id, _s: Sel, it: Id) {
    sc_insert(o, 0, it, usize::MAX)
}
/// A child controller of a split view controller is one of its panes.
extern "sysv64" fn sc_add_child(o: Id, s: Sel, c: Id) {
    appkit::more::vc_add_child(o, s, c);
    if c != 0 && sc_item_for(o, s, c) == 0 {
        let it = it_with(host_class("NSSplitViewItem"), sel!("splitViewItemWithViewController:"), c);
        sc_insert(o, s, it, usize::MAX);
    }
}
extern "sysv64" fn sc_insert(o: Id, s: Sel, it: Id, i: usize) {
    let mut v = array_items(prop(o, "splitViewItems"));
    if v.contains(&it) {
        return;
    }
    v.insert(i.min(v.len()), it);
    let c = prop(it, "viewController");
    if c != 0 {
        appkit::more::vc_add_child(o, s, c);
    }
    sc_set_items(o, s, arr(&v));
}
extern "sysv64" fn sc_remove(o: Id, s: Sel, it: Id) {
    let v: Vec<Id> = array_items(prop(o, "splitViewItems")).into_iter().filter(|x| *x != it).collect();
    let vc = prop(it, "viewController");
    if vc != 0 {
        send0(send0(vc, sel!("view")), sel!("removeFromSuperview"));
    }
    sc_set_items(o, s, arr(&v));
}
extern "sysv64" fn sc_item_for(o: Id, _s: Sel, vc: Id) -> Id {
    array_items(prop(o, "splitViewItems")).into_iter().find(|i| prop(*i, "viewController") == vc).unwrap_or(0)
}
extern "sysv64" fn sc_toggle(o: Id, s: Sel, _from: Id) {
    let side = array_items(prop(o, "splitViewItems")).into_iter().find(|i| num_of(prop(*i, "behavior")).is_some_and(|b| b.i() == 1));
    if let Some(i) = side {
        it_set_collapsed(i, s, (it_collapsed(i, s) == 0) as u64);
    }
}

// ---------------------------------------------------------------- NSCell

fn is_guest(cls: usize) -> bool {
    rt(|r| r.classes.get(&cls).is_some_and(|c| !c.host))
}
/// Cell class the program chose for a control class.
fn cell_class(mut cls: usize) -> usize {
    while cls != 0 {
        let c = num_of(prop(cls, "wmCellClass")).map_or(0, |n| n.i() as usize);
        if c != 0 {
            return c;
        }
        cls = rt(|r| r.classes.get(&cls).map_or(0, |c| c.sup));
    }
    0
}
extern "sysv64" fn c_set_class(c: usize, _s: Sel, k: usize) {
    set_prop(c, "wmCellClass", sysfw::int(k as i64))
}
extern "sysv64" fn c_class(c: usize, _s: Sel) -> usize {
    match cell_class(c) {
        0 => host_class("NSActionCell"),
        k => k,
    }
}
/// A control and its cell are one object, unless the program has a cell class of its own.
extern "sysv64" fn c_cell(o: Id, _s: Sel) -> Id {
    let c = prop(o, "wmCell");
    if c != 0 {
        return c;
    }
    let own = if is_guest(class_of(o)) { send0(class_of(o), sel!("cellClass")) } else { cell_class(class_of(o)) };
    if own == 0 || !is_guest(own) {
        return o;
    }
    let c = send0(send0(own, sel!("alloc")), sel!("init"));
    c_set_cell(o, 0, c);
    c
}
extern "sysv64" fn c_set_cell(o: Id, _s: Sel, c: Id) {
    if c == o || c == 0 {
        return;
    }
    set_prop(o, "wmCell", c);
    // the cell does not keep its control alive
    set_prop(c, "wmControl", sysfw::int(o as i64));
}
extern "sysv64" fn ce_view(o: Id, _s: Sel) -> Id {
    num_of(prop(o, "wmControl")).map_or(0, |n| n.i() as usize)
}
extern "sysv64" fn ce_set_view(o: Id, _s: Sel, v: Id) {
    set_prop(o, "wmControl", sysfw::int(v as i64))
}
extern "sysv64" fn ce_init_text(o: Id, _s: Sel, t: Id) -> Id {
    let o = send0(o, sel!("init"));
    set_prop(o, "stringValue", t);
    o
}
extern "sysv64" fn ce_init_image(o: Id, _s: Sel, t: Id) -> Id {
    let o = send0(o, sel!("init"));
    set_prop(o, "image", t);
    o
}
extern "sysv64" fn ce_text(o: Id, _s: Sel) -> Id {
    match prop(o, "stringValue") {
        0 => str_ar(""),
        s => s,
    }
}
extern "sysv64" fn ce_size(_o: Id, _s: Sel) -> Size {
    Size { w: 100.0, h: 22.0 }
}
extern "sysv64" fn ce_rect(_o: Id, _s: Sel, r: Rect) -> Rect {
    r
}
extern "sysv64" fn ce_draw(o: Id, _s: Sel, r: Rect, v: Id) {
    let s = sel!("drawInteriorWithFrame:inView:");
    let ir = resolve_send(o, s, class_of(o));
    // SAFETY: -drawInteriorWithFrame:inView:.
    let f: extern "sysv64" fn(Id, Sel, Rect, Id) = unsafe { std::mem::transmute(ir.imp) };
    f(ir.recv, s, r, v);
}
extern "sysv64" fn zero() -> usize {
    0
}
extern "sysv64" fn one() -> usize {
    1
}
/// Draws the cell a control of the program has.
pub fn draw_cell(v: Id) -> bool {
    let c = prop(v, "wmCell");
    if c == 0 || !guest_implements(c, sel!("drawWithFrame:inView:")) && !guest_implements(c, sel!("drawInteriorWithFrame:inView:")) {
        return false;
    }
    let f = vread(v, |d| d.frame);
    let s = sel!("drawWithFrame:inView:");
    let ir = resolve_send(c, s, class_of(c));
    // SAFETY: -drawWithFrame:inView:.
    let g: extern "sysv64" fn(Id, Sel, Rect, Id) = unsafe { std::mem::transmute(ir.imp) };
    g(ir.recv, s, Rect { x: 0.0, y: 0.0, w: f.w, h: f.h }, v);
    true
}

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
    props(defs, "NSSplitView", "NSView", &[("vertical arrangesAllSubviews", 'b'), ("dividerStyle", 'i'), ("autosaveName dividerColor delegate", 'o')]);
    cls!("NSSplitView": "NSView", class {} inst {
        "adjustSubviews" | "layout" => sp_adjust, "dividerThickness" => sp_thickness, "setPosition:ofDividerAtIndex:" => sp_set_position,
        "isSubviewCollapsed:" => sp_collapsed, "addArrangedSubview:" => sp_add, "insertArrangedSubview:atIndex:" => sp_insert,
        "arrangedSubviews" => sp_subviews, "setHoldingPriority:forSubviewAtIndex:" => zero,
    });
    props(defs, "NSSplitViewItem", "NSObject", &[
        ("viewController", 'o'), ("behavior collapseBehavior titlebarSeparatorStyle", 'i'), ("canCollapse springLoaded allowsFullHeightLayout", 'b'),
        ("minimumThickness maximumThickness preferredThicknessFraction automaticMaximumThickness", 'f'), ("holdingPriority", 's'),
    ]);
    cls!("NSSplitViewItem": "NSObject", class {
        "splitViewItemWithViewController:" | "sidebarWithViewController:" | "contentListWithViewController:" | "inspectorWithViewController:" => it_with,
    } inst {
        "setCollapsed:" => it_set_collapsed, "isCollapsed" | "collapsed" => it_collapsed,
        "addBottomAlignedAccessoryViewController:" | "addTopAlignedAccessoryViewController:" => it_add_bar,
        "bottomAlignedAccessoryViewControllers" | "topAlignedAccessoryViewControllers" => it_bars,
    });
    props(defs, "NSSplitViewItemAccessoryViewController", "NSViewController", &[("automaticallyAppliesContentInsets", 'b'), ("preferredScrollEdgeEffectStyle", 'o')]);
    cls!("NSSplitViewItemAccessoryViewController": "NSViewController", class {} inst { "setHidden:" => bar_set_hidden, "isHidden" | "hidden" => bar_hidden });
    props(defs, "NSSplitViewController", "NSViewController", &[("splitView", 'o'), ("minimumThicknessForInlineSidebars", 'f')]);
    cls!("NSSplitViewController": "NSViewController", class {} inst {
        "splitView" => sc_split, "loadView" => sc_load, "addChildViewController:" => sc_add_child, "viewDidLoad" => sc_did_load, "setSplitViewItems:" => sc_set_items, "splitViewItems" => sc_items,
        "addSplitViewItem:" => sc_add, "insertSplitViewItem:atIndex:" => sc_insert, "removeSplitViewItem:" => sc_remove,
        "splitViewItemForViewController:" => sc_item_for, "toggleSidebar:" => sc_toggle,
    });
    cls!("NSControl": "NSView", class { "setCellClass:" => c_set_class, "cellClass" => c_class } inst {
        "cell" | "selectedCell" => c_cell, "setCell:" => c_set_cell,
    });
    props(defs, "NSCell", "NSObject", &[
        ("stringValue title objectValue attributedStringValue image font formatter menu representedObject target backgroundColor textColor placeholderString", 'o'),
        ("action", 'i'), ("state tag alignment controlSize lineBreakMode focusRingType backgroundStyle type imageScaling imagePosition bezelStyle controlTint highlightsBy showsStateBy", 'i'),
        ("enabled editable selectable bordered bezeled highlighted continuous scrollable wraps truncatesLastVisibleLine drawsBackground refusesFirstResponder showsFirstResponder usesSingleLineMode sendsActionOnEndEditing allowsMixedState", 'b'),
    ]);
    cls!("NSCell": "NSObject", class { "prefersTrackingUntilMouseUp" => zero } inst {
        "controlView" => ce_view, "setControlView:" => ce_set_view, "initTextCell:" => ce_init_text, "initImageCell:" => ce_init_image,
        "stringValue" => ce_text, "cellSize" => ce_size, "titleRectForBounds:" | "drawingRectForBounds:" | "imageRectForBounds:" => ce_rect,
        "drawWithFrame:inView:" => ce_draw, "drawInteriorWithFrame:inView:" | "highlight:withFrame:inView:" | "performClick:"
            | "resetCursorRect:inView:" | "sendActionOn:" | "calcDrawInfo:" => zero, "isOpaque" => zero, "acceptsFirstResponder" => one,
    });
    for (c, s) in [("NSActionCell", "NSCell"), ("NSTextFieldCell", "NSActionCell"), ("NSButtonCell", "NSActionCell"), ("NSImageCell", "NSCell"),
        ("NSSliderCell", "NSActionCell"), ("NSPopUpButtonCell", "NSButtonCell"), ("NSSearchFieldCell", "NSTextFieldCell"), ("NSSegmentedCell", "NSActionCell"),
        ("NSSecureTextFieldCell", "NSTextFieldCell"), ("NSTableHeaderCell", "NSTextFieldCell"), ("NSTokenFieldCell", "NSTextFieldCell")] {
        appkit::more::add(defs, c, s, &[], &[]);
    }
}
