//! More AppKit: what views, windows, screens, images and alerts answer about themselves.

use super::appkit::{self, Kind, new_color_ar, vread, vwrite, wread};
use super::foundation::{array_items, new_dict, nsstr, num_of, str_ar};
use super::sysfw::{arr, call1, fresh, int, later, leak, make, on, prop, set_prop};
use super::*;

extern "sysv64" fn zero() -> usize {
    0
}
extern "sysv64" fn one() -> usize {
    1
}
extern "sysv64" fn me(o: Id, _s: Sel) -> Id {
    o
}
extern "sysv64" fn fone() -> f64 {
    1.0
}
extern "sysv64" fn no_rect() -> Rect {
    Rect::default()
}

// ---------------------------------------------------------------- views

/// Size a view wants to have: controls as large as their content, others around their subviews.
fn fitting(o: Id) -> Size {
    let (f, kind, subs) = vread(o, |d| (d.frame, d.kind, d.subviews.clone()));
    if matches!(kind, Kind::Button | Kind::TextField | Kind::PopUp) && responds(o, sel!("sizeToFit")) {
        send0(o, sel!("sizeToFit"));
        let z = vread(o, |d| d.frame);
        vwrite(o, |d| d.frame = f);
        return Size { w: z.w, h: z.h };
    }
    if f.w > 0.0 && f.h > 0.0 || subs.is_empty() {
        return Size { w: f.w, h: f.h };
    }
    let mut z = Size::default();
    for s in subs {
        let f = vread(s, |d| d.frame);
        z = Size { w: z.w.max(f.x + f.w), h: z.h.max(f.y + f.h) };
    }
    z
}
extern "sysv64" fn v_fitting(o: Id, _s: Sel) -> Size {
    if let Some(z) = appkit::autolayout::fitting(o) {
        return z;
    }
    fitting(o)
}
extern "sysv64" fn v_intrinsic(o: Id, _s: Sel) -> Size {
    match vread(o, |d| d.kind) {
        Kind::Button | Kind::TextField | Kind::PopUp => fitting(o),
        _ => Size { w: -1.0, h: -1.0 },
    }
}
extern "sysv64" fn v_visible(o: Id, _s: Sel) -> Rect {
    vread(o, |d| Rect { x: 0.0, y: 0.0, w: d.frame.w, h: d.frame.h })
}
fn convert(o: Id, r: Rect, other: Id, to: bool) -> Rect {
    let s = if to { sel!("convertPoint:toView:") } else { sel!("convertPoint:fromView:") };
    let ir = resolve_send(o, s, class_of(o));
    // SAFETY: the method's documented signature.
    let f: extern "sysv64" fn(Id, Sel, Point, Id) -> Point = unsafe { std::mem::transmute(ir.imp) };
    let a = f(ir.recv, s, Point { x: r.x, y: r.y }, other);
    let b = f(ir.recv, s, Point { x: r.x + r.w, y: r.y + r.h }, other);
    Rect { x: a.x.min(b.x), y: a.y.min(b.y), w: r.w, h: r.h }
}
extern "sysv64" fn v_rect_to(o: Id, _s: Sel, r: Rect, v: Id) -> Rect {
    convert(o, r, v, true)
}
extern "sysv64" fn v_rect_from(o: Id, _s: Sel, r: Rect, v: Id) -> Rect {
    convert(o, r, v, false)
}
extern "sysv64" fn v_descendant(o: Id, _s: Sel, p: Id) -> i8 {
    let mut v = o;
    for _ in 0..1000 {
        if v == p {
            return 1;
        }
        v = vread(v, |d| d.superview);
        if v == 0 {
            break;
        }
    }
    0
}
/// `point` is in the coordinates of the superview.
extern "sysv64" fn v_hit(o: Id, s: Sel, p: Point) -> Id {
    let (f, hidden, subs) = vread(o, |d| (d.frame, d.hidden, d.subviews.clone()));
    if hidden || p.x < f.x || p.y < f.y || p.x >= f.x + f.w || p.y >= f.y + f.h {
        return 0;
    }
    let q = Point { x: p.x - f.x, y: p.y - f.y };
    for v in subs.into_iter().rev() {
        let ir = resolve_send(v, s, class_of(v));
        // SAFETY: -hitTest: takes a point and returns a view.
        let g: extern "sysv64" fn(Id, Sel, Point) -> Id = unsafe { std::mem::transmute(ir.imp) };
        let h = g(ir.recv, s, q);
        if h != 0 {
            return h;
        }
    }
    o
}
extern "sysv64" fn v_in_rect(_o: Id, _s: Sel, p: Point, r: Rect) -> i8 {
    (p.x >= r.x && p.x < r.x + r.w && p.y >= r.y && p.y < r.y + r.h) as i8
}
extern "sysv64" fn v_set_subviews(o: Id, _s: Sel, l: Id) {
    for v in vread(o, |d| d.subviews.clone()) {
        send0(v, sel!("removeFromSuperview"));
    }
    for v in array_items(l) {
        send1(o, sel!("addSubview:"), v);
    }
}
extern "sysv64" fn v_replace(o: Id, _s: Sel, old: Id, new: Id) {
    send1(o, sel!("addSubview:"), new);
    send0(old, sel!("removeFromSuperview"));
}
extern "sysv64" fn v_layer(o: Id, _s: Sel) -> Id {
    if prop(o, "wmLayer") == 0 {
        set_prop(o, "wmLayer", make("CALayer"));
    }
    prop(o, "wmLayer")
}
extern "sysv64" fn v_set_layer(o: Id, _s: Sel, l: Id) {
    set_prop(o, "wmLayer", l)
}
extern "sysv64" fn v_wants_layer(o: Id, _s: Sel) -> i8 {
    (prop(o, "wmLayer") != 0) as i8
}
extern "sysv64" fn v_sort(_o: Id, _s: Sel) {}

// Segments, alerts: suppression checkbox

extern "sysv64" fn al_suppress(o: Id, _s: Sel) -> Id {
    if prop(o, "wmSuppress") == 0 {
        set_prop(o, "wmSuppress", make("NSButton"));
    }
    prop(o, "wmSuppress")
}
extern "sysv64" fn al_sheet(o: Id, _s: Sel, _w: Id, b: usize) {
    let b = sysfw::copy_block(b);
    retain(o);
    later(move || {
        let r = send0(o, sel!("runModal"));
        call1(b, r);
        release(o);
    });
}

// ---------------------------------------------------------------- windows and screens

extern "sysv64" fn w_screen(_o: Id, _s: Sel) -> Id {
    send0(host_class("NSScreen"), sel!("mainScreen"))
}
extern "sysv64" fn w_number(o: Id, _s: Sel) -> i64 {
    wread(o, |d| d.hwnd) as i64
}
extern "sysv64" fn w_to_screen(o: Id, _s: Sel, r: Rect) -> Rect {
    let f = send_rect0(o, sel!("frame"));
    Rect { x: r.x + f.x, y: r.y + f.y, ..r }
}
extern "sysv64" fn w_from_screen(o: Id, _s: Sel, r: Rect) -> Rect {
    let f = send_rect0(o, sel!("frame"));
    Rect { x: r.x - f.x, y: r.y - f.y, ..r }
}
extern "sysv64" fn w_point_to_screen(o: Id, s: Sel, p: Point) -> Point {
    let r = w_to_screen(o, s, Rect { x: p.x, y: p.y, w: 0.0, h: 0.0 });
    Point { x: r.x, y: r.y }
}
extern "sysv64" fn w_point_from_screen(o: Id, s: Sel, p: Point) -> Point {
    let r = w_from_screen(o, s, Rect { x: p.x, y: p.y, w: 0.0, h: 0.0 });
    Point { x: r.x, y: r.y }
}
const TITLE: f64 = 28.0;
extern "sysv64" fn w_frame_for(o: Id, _s: Sel, r: Rect) -> Rect {
    let t = if wread(o, |d| d.style) & 1 != 0 { TITLE } else { 0.0 };
    Rect { h: r.h + t, ..r }
}
extern "sysv64" fn w_content_for(o: Id, _s: Sel, r: Rect) -> Rect {
    let t = if wread(o, |d| d.style) & 1 != 0 { TITLE } else { 0.0 };
    Rect { h: (r.h - t).max(0.0), ..r }
}
extern "sysv64" fn w_cls_frame_for(_c: usize, _s: Sel, r: Rect, style: u64) -> Rect {
    Rect { h: r.h + if style & 1 != 0 { TITLE } else { 0.0 }, ..r }
}
extern "sysv64" fn w_set_frame_origin_name(o: Id, _s: Sel, n: Id) -> i8 {
    set_prop(o, "frameAutosaveName", n);
    0
}
extern "sysv64" fn w_add_child(o: Id, _s: Sel, w: Id, _order: i64) {
    let mut l = array_items(prop(o, "childWindows"));
    l.push(w);
    set_prop(o, "childWindows", arr(&l));
    // not retained by the child
    set_prop(w, "wmParent", int(o as i64));
    send1(w, sel!("orderFront:"), 0);
}
extern "sysv64" fn w_remove_child(o: Id, _s: Sel, w: Id) {
    let l: Vec<Id> = array_items(prop(o, "childWindows")).into_iter().filter(|x| *x != w).collect();
    set_prop(o, "childWindows", arr(&l));
    set_prop(w, "wmParent", 0);
}
extern "sysv64" fn w_children(o: Id, _s: Sel) -> Id {
    arr(&array_items(prop(o, "childWindows")))
}
extern "sysv64" fn w_parent(o: Id, _s: Sel) -> Id {
    num_of(prop(o, "wmParent")).map_or(0, |n| n.i() as usize)
}
extern "sysv64" fn w_begin_sheet(_o: Id, _s: Sel, w: Id, b: usize) {
    set_prop(w, "wmSheet", sysfw::copy_block(b));
    send0(w, sel!("center"));
    send1(w, sel!("makeKeyAndOrderFront:"), 0);
}
extern "sysv64" fn w_end_sheet(o: Id, s: Sel, w: Id) {
    w_end_sheet_code(o, s, w, -1000)
}
extern "sysv64" fn w_end_sheet_code(_o: Id, _s: Sel, w: Id, code: i64) {
    send1(w, sel!("orderOut:"), 0);
    let b = prop(w, "wmSheet");
    call1(b, code as usize);
    set_prop(w, "wmSheet", 0);
}
extern "sysv64" fn w_min(o: Id, _s: Sel) -> Size {
    wread(o, |d| d.min_size)
}
extern "sysv64" fn w_bg(o: Id, _s: Sel) -> Id {
    match wread(o, |d| d.bg) {
        Some(c) => new_color_ar(c),
        None => send0(host_class("NSColor"), sel!("windowBackgroundColor")),
    }
}
extern "sysv64" fn sc_descr(_o: Id, _s: Sel) -> Id {
    let v = [(str_ar("NSScreenNumber"), int(1)), (str_ar("NSDeviceIsScreen"), str_ar("YES"))];
    ar(new_dict(&v))
}
extern "sysv64" fn sc_name(_o: Id, _s: Sel) -> Id {
    str_ar("Bildschirm")
}
extern "sysv64" fn sc_fps(_o: Id, _s: Sel) -> i64 {
    60
}

// ---------------------------------------------------------------- application, events

extern "sysv64" fn app_icon(_o: Id, _s: Sel) -> Id {
    appkit::more::image_named("NSApplicationIcon")
}
extern "sysv64" fn ev_time(_o: Id, _s: Sel) -> f64 {
    // SAFETY: plain call.
    unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() as f64 / 1000.0 }
}
extern "sysv64" fn ev_delay(_o: Id, _s: Sel) -> f64 {
    0.5
}
extern "sysv64" fn ev_interval(_o: Id, _s: Sel) -> f64 {
    1.0 / 30.0
}
/// First object that can handle an action, as `sendAction:` would find it.
extern "sysv64" fn app_target(o: Id, _s: Sel, a: Sel, to: Id, _from: Id) -> Id {
    if to != 0 {
        return if responds(to, a) { to } else { 0 };
    }
    let w = send0(o, sel!("keyWindow"));
    let first = if w != 0 { send0(w, sel!("firstResponder")) } else { 0 };
    chain::target(a, 0, &[first, w, o, send0(o, sel!("delegate")), gaps::document_controller()])
}

// ---------------------------------------------------------------- images, colours, fonts

extern "sysv64" fn im_handler(c: usize, _s: Sel, z: Size, flipped: u64, b: usize) -> Id {
    let o = send0(c, sel!("alloc"));
    let s = sel!("initWithSize:");
    let ir = resolve_send(o, s, class_of(o));
    // SAFETY: -initWithSize:; then the block `BOOL (^)(NSRect)`.
    let o = unsafe { std::mem::transmute::<usize, extern "sysv64" fn(Id, Sel, Size) -> Id>(ir.imp)(ir.recv, s, z) };
    let _ = on(flipped);
    send0(o, sel!("lockFocus"));
    if b != 0 {
        // SAFETY: as above.
        let f: extern "sysv64" fn(usize, Rect) -> usize = unsafe { std::mem::transmute(*((b + 16) as *const usize)) };
        f(b, Rect { x: 0.0, y: 0.0, w: z.w, h: z.h });
    }
    send0(o, sel!("unlockFocus"));
    ar(o)
}
extern "sysv64" fn im_draw_hints(o: Id, _s: Sel, r: Rect, _from: Rect, op: u64, frac: f64, _flip: u64, _hints: Id) {
    let s = sel!("drawInRect:fromRect:operation:fraction:");
    let ir = resolve_send(o, s, class_of(o));
    // SAFETY: the method's documented signature.
    let f: extern "sysv64" fn(Id, Sel, Rect, Rect, u64, f64) = unsafe { std::mem::transmute(ir.imp) };
    f(ir.recv, s, r, Rect::default(), op, frac);
}
/// System colours of the light appearance: name, red, green, blue, alpha.
const COLORS: [(&str, [f64; 4]); 22] = [
    ("systemTealColor", [0.35, 0.68, 0.77, 1.0]),
    ("systemIndigoColor", [0.35, 0.34, 0.84, 1.0]),
    ("systemGrayColor", [0.56, 0.56, 0.58, 1.0]),
    ("systemYellowColor", [1.0, 0.8, 0.0, 1.0]),
    ("systemPurpleColor", [0.69, 0.32, 0.87, 1.0]),
    ("systemBrownColor", [0.64, 0.52, 0.37, 1.0]),
    ("systemPinkColor", [1.0, 0.18, 0.33, 1.0]),
    ("systemMintColor", [0.0, 0.78, 0.75, 1.0]),
    ("systemCyanColor", [0.33, 0.75, 0.94, 1.0]),
    ("quaternaryLabelColor", [0.0, 0.0, 0.0, 0.1]),
    ("placeholderTextColor", [0.0, 0.0, 0.0, 0.25]),
    ("selectedMenuItemTextColor", [1.0, 1.0, 1.0, 1.0]),
    ("alternateSelectedControlTextColor", [1.0, 1.0, 1.0, 1.0]),
    ("selectedTextColor", [0.0, 0.0, 0.0, 1.0]),
    ("selectedControlTextColor", [0.0, 0.0, 0.0, 1.0]),
    ("selectedControlColor", [0.7, 0.84, 1.0, 1.0]),
    ("unemphasizedSelectedContentBackgroundColor", [0.86, 0.86, 0.86, 1.0]),
    ("unemphasizedSelectedTextBackgroundColor", [0.86, 0.86, 0.86, 1.0]),
    ("headerTextColor", [0.0, 0.0, 0.0, 0.85]),
    ("windowFrameTextColor", [0.0, 0.0, 0.0, 0.85]),
    ("shadowColor", [0.0, 0.0, 0.0, 1.0]),
    ("highlightColor", [1.0, 1.0, 1.0, 1.0]),
];
extern "sysv64" fn col_named(_c: usize, s: Sel) -> Id {
    let n = sel_name(s);
    COLORS.iter().find(|c| c.0 == n).map_or(0, |c| new_color_ar(c.1))
}
extern "sysv64" fn col_blend(o: Id, _s: Sel, t: f64, p: Id) -> Id {
    let (a, b) = (appkit::color_of(o).unwrap_or_default(), appkit::color_of(p).unwrap_or_default());
    new_color_ar(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t.clamp(0.0, 1.0)))
}
/// `colorNamed:` from the asset catalogue.
extern "sysv64" fn col_asset(_c: usize, _s: Sel, n: Id) -> Id {
    if let Some(c) = appkit::more::catalog_color(&nsstr(n)) {
        return new_color_ar(c);
    }
    if nsstr(n).contains("ccent") { send0(host_class("NSColor"), sel!("controlAccentColor")) } else { 0 }
}
extern "sysv64" fn col_bundle(c: usize, s: Sel, n: Id, b: Id) -> Id {
    match appkit::more::color_in(b, &nsstr(n)) {
        Some(c) => new_color_ar(c),
        None => col_asset(c, s, n),
    }
}
extern "sysv64" fn col_rgb(o: Id, _s: Sel) -> Id {
    appkit::color_of(o).map_or(0, new_color_ar)
}
extern "sysv64" fn col_dynamic(_c: usize, _s: Sel, _n: Id, b: usize) -> Id {
    call1(b, send0(host_class("NSAppearance"), sel!("currentAppearance")))
}
extern "sysv64" fn fo_size(_c: usize, _s: Sel, size: i64) -> f64 {
    match size {
        1 => 11.0,
        2 => 9.0,
        _ => 13.0,
    }
}
extern "sysv64" fn fo_menu(c: usize, _s: Sel, z: f64) -> Id {
    let s = sel!("systemFontOfSize:");
    let ir = resolve_send(c, s, class_of(c));
    // SAFETY: +systemFontOfSize:.
    unsafe { std::mem::transmute::<usize, extern "sysv64" fn(Id, Sel, f64) -> Id>(ir.imp)(ir.recv, s, if z > 0.0 { z } else { 13.0 }) }
}
extern "sysv64" fn fo_ascender(o: Id, _s: Sel) -> f64 {
    send_f64_0(o, sel!("pointSize")) * 0.967
}
extern "sysv64" fn fo_descender(o: Id, _s: Sel) -> f64 {
    send_f64_0(o, sel!("pointSize")) * -0.211
}
extern "sysv64" fn fo_x(o: Id, _s: Sel) -> f64 {
    send_f64_0(o, sel!("pointSize")) * 0.526
}
extern "sysv64" fn fo_from(_c: usize, _s: Sel, d: Id, size: f64) -> Id {
    fo_menu(host_class("NSFont"), 0, if size > 0.0 { size } else { send_f64_0(d, sel!("pointSize")) })
}
extern "sysv64" fn bt_image(c: usize, s: Sel, img: Id, t: Id, a: Sel) -> Id {
    let b = fresh(c, s);
    send1(b, sel!("setImage:"), img);
    send1(b, sel!("setTarget:"), t);
    send1(b, sel!("setAction:"), a);
    b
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
    cls!("NSView": "NSResponder", class { "requiresConstraintBasedLayout" => zero } inst {
        "fittingSize" => v_fitting, "intrinsicContentSize" => v_intrinsic, "invalidateIntrinsicContentSize" | "setNeedsLayout" | "viewWillDraw"
            | "viewDidChangeEffectiveAppearance" | "viewDidChangeBackingProperties" | "viewDidHide" | "viewDidUnhide" | "noteFocusRingMaskChanged" => zero,
        "visibleRect" => v_visible, "convertRect:toView:" => v_rect_to, "convertRect:fromView:" => v_rect_from, "isDescendantOf:" => v_descendant,
        "hitTest:" => v_hit, "mouse:inRect:" => v_in_rect, "setSubviews:" => v_set_subviews, "replaceSubview:with:" => v_replace,
        "layer" | "makeBackingLayer" => v_layer, "setLayer:" => v_set_layer, "wantsLayer" => v_wants_layer, "userInterfaceLayoutDirection" => zero,
        "safeAreaInsets" | "alignmentRectInsets" => no_rect, "inLiveResize" | "isRotatedFromBase" | "needsDisplay" | "needsLayout" | "isInFullScreenMode" => zero,
        "needsPanelToBecomeKey" | "canBecomeKeyView" | "acceptsFirstMouse:" | "translatesAutoresizingMaskIntoConstraints" => one,
        "sortSubviewsUsingFunction:context:" => v_sort,
    });
    sysfw::props(defs, "NSControl", "NSView", &[("formatter", 'o'), ("controlSize lineBreakMode", 'i')]);
    // A control and its cell are one object here: cell settings go to the control.
    cls!("NSControl": "NSView", class {} inst {
        "controlView" => me, "currentEditor" => zero, "cellSize" => v_fitting, "abortEditing" => zero,
        "validateEditing" => zero,
    });
    cls!("NSButton": "NSControl", class { "buttonWithImage:target:action:" => bt_image } inst {});
    sysfw::props(defs, "NSWindow", "NSResponder", &[
        ("level collectionBehavior animationBehavior toolbarStyle titlebarSeparatorStyle titleVisibility", 'i'),
        ("ignoresMouseEvents hidesOnDeactivate floatingPanel hasShadow movable movableByWindowBackground opaque releasedWhenClosed canHide becomesKeyOnlyIfNeeded worksWhenModal titlebarAppearsTransparent", 'b'),
        ("subtitle frameAutosaveName appearanceSource initialFirstResponder tabbingIdentifier", 'o'),
    ]);
    cls!("NSWindow": "NSResponder", class { "frameRectForContentRect:styleMask:" => w_cls_frame_for, "setAllowsAutomaticWindowTabbing:" => zero } inst {
        "screen" | "deepestScreen" => w_screen, "windowNumber" => w_number, "convertRectToScreen:" => w_to_screen, "convertRectFromScreen:" => w_from_screen,
        "convertPointToScreen:" => w_point_to_screen, "convertPointFromScreen:" => w_point_from_screen,
        "frameRectForContentRect:" => w_frame_for, "contentRectForFrameRect:" => w_content_for, "setFrameUsingName:" | "setFrameUsingName:force:" => w_set_frame_origin_name,
        "saveFrameUsingName:" => zero, "addChildWindow:ordered:" => w_add_child, "removeChildWindow:" => w_remove_child, "childWindows" => w_children,
        "parentWindow" | "sheetParent" => w_parent, "beginSheet:completionHandler:" => w_begin_sheet, "endSheet:" => w_end_sheet,
        "endSheet:returnCode:" => w_end_sheet_code, "attachedSheet" | "isMiniaturized" | "isZoomed" | "isSheet" | "resignKeyWindow" | "becomeKeyWindow"
            | "becomeMainWindow" | "resignMainWindow" | "windowTitlebarLayoutDirection" | "isDocumentEdited" | "inLiveResize" | "endEditingFor:" | "invalidateCursorRectsForView:" => zero,
        "backgroundColor" => w_bg, "minSize" | "contentMinSize" => w_min, "backingScaleFactor" => fone, "alphaValue" => fone,
        "canBecomeKeyWindow" | "canBecomeMainWindow" | "isOnActiveSpace" => one,
    });
    cls!("NSPanel": "NSWindow", class {} inst {});
    cls!("NSScreen": "NSObject", class { "deepestScreen" => w_screen, "screensHaveSeparateSpaces" => zero } inst {
        "deviceDescription" => sc_descr, "localizedName" => sc_name, "maximumFramesPerSecond" => sc_fps, "safeAreaInsets" => no_rect, "depth" => one,
        "colorSpace" => col_space, "canRepresentDisplayGamut:" => sc_gamut,
    });
    sysfw::props(defs, "NSAlert", "NSObject", &[("showsSuppressionButton", 'b'), ("accessoryView icon delegate", 'o')]);
    cls!("NSAlert": "NSObject", class {} inst {
        "suppressionButton" => al_suppress, "beginSheetModalForWindow:completionHandler:" => al_sheet, "layout" => zero, "window" => zero,
    });
    cls!("NSApplication": "NSResponder", class {} inst {
        "applicationIconImage" => app_icon, "targetForAction:to:from:" => app_target, "userInterfaceLayoutDirection" | "isHidden" | "sendEvent:"
            | "nextEventMatchingMask:untilDate:inMode:dequeue:" | "postEvent:atStart:" | "replyToApplicationShouldTerminate:" | "modalWindow"
            | "registerForRemoteNotifications" | "toggleTouchBarCustomizationPalette:" => zero,
        "occlusionState" => occlusion, "isFullKeyboardAccessEnabled" => zero,
    });
    cls!("NSEvent": "NSObject", class { "keyRepeatDelay" => ev_delay, "keyRepeatInterval" => ev_interval, "doubleClickInterval" => ev_delay } inst {
        "timestamp" => ev_time, "subtype" | "data1" | "data2" | "eventNumber" | "isDirectionInvertedFromDevice" | "trackingArea" => zero,
    });
    cls!("NSImage": "NSObject", class { "imageWithSize:flipped:drawingHandler:" => im_handler } inst {
        "drawInRect:fromRect:operation:fraction:respectFlipped:hints:" => im_draw_hints, "imageWithSymbolConfiguration:" => me,
        "setSymbolConfiguration:" | "addRepresentation:" | "removeRepresentation:" | "recache" | "setCapInsets:" | "setResizingMode:" | "setCacheMode:" => zero,
        "representations" => no_reps,
    });
    for (n, _) in COLORS {
        appkit::more::add(defs, "NSColor", "NSObject", &[(leak(n.to_string()), crate::macrt::arm::sig::note(file!(), stringify!(col_named), col_named as *const () as usize))], &[]);
    }
    cls!("NSColor": "NSObject", class { "colorNamed:" => col_asset, "colorNamed:bundle:" => col_bundle, "colorWithName:dynamicProvider:" => col_dynamic,
        "colorWithColorSpace:components:count:" => col_parts } inst { "sRGBColor" => col_rgb,
        "blendedColorWithFraction:ofColor:" => col_blend, "colorUsingColorSpaceName:" | "colorWithSystemEffect:" => me,
        "colorSpace" => col_space, "numberOfComponents" => four,
    });
    cls!("NSFont": "NSObject", class {
        "systemFontSizeForControlSize:" => fo_size, "menuFontOfSize:" | "menuBarFontOfSize:" | "controlContentFontOfSize:" | "titleBarFontOfSize:" => fo_menu,
        "fontWithDescriptor:size:" => fo_from,
    } inst {
        "fontDescriptor" | "fontDescriptorWithSymbolicTraits:" | "fontDescriptorWithDesign:" | "fontDescriptorByAddingAttributes:" | "printerFont" | "screenFont" => me,
        "ascender" => fo_ascender, "descender" => fo_descender, "capHeight" => fo_ascender, "xHeight" => fo_x, "leading" => fzero,
    });
    sysfw::props(defs, "NSMenuItem", "NSObject", &[("toolTip badge identifier view", 'o'), ("alternate allowsKeyEquivalentWhenHidden allowsAutomaticKeyEquivalentLocalization", 'b')]);
    sysfw::props(defs, "CALayer", "NSObject", &[
        ("backgroundColor borderColor shadowColor contents mask delegate name cornerCurve contentsGravity actions compositingFilter shadowPath colors locations path fillColor strokeColor string font foregroundColor", 'o'),
        ("cornerRadius borderWidth opacity_ shadowRadius zPosition contentsScale rasterizationScale lineWidth fontSize strokeEnd strokeStart", 'f'),
        ("masksToBounds opaque geometryFlipped shouldRasterize drawsAsynchronously needsDisplayOnBoundsChange wrapped", 'b'),
        ("maskedCorners autoresizingMask", 'i'),
    ]);
    cls!("CALayer": "NSObject", class { "layer" => fresh } inst {
        "addSublayer:" | "insertSublayer:atIndex:" | "removeFromSuperlayer" | "addAnimation:forKey:" | "removeAnimationForKey:" | "removeAllAnimations"
            | "setNeedsDisplay" | "setNeedsLayout" | "layoutIfNeeded" | "displayIfNeeded" | "animationForKey:" | "superlayer" | "setFrame:" | "setBounds:"
            | "setPosition:" | "setAnchorPoint:" | "setOpacity:" | "setShadowOpacity:" | "setShadowOffset:" | "setTransform:" | "setSublayers:" => zero,
        "sublayers" => no_reps, "frame" | "bounds" => no_rect, "presentationLayer" | "modelLayer" => me,
    });
    for c in ["CAShapeLayer", "CAGradientLayer", "CATextLayer", "CAReplicatorLayer", "CAEmitterLayer"] {
        appkit::more::add(defs, c, "CALayer", &[], &[]);
    }
    cls!("CATransaction": "NSObject", class {
        "begin" | "commit" | "flush" | "setDisableActions:" | "setAnimationDuration:" | "setAnimationTimingFunction:" => zero, "setCompletionBlock:" => ca_done,
    } inst {});
    cls!("CAMediaTimingFunction": "NSObject", class { "functionWithName:" | "functionWithControlPoints::::" => fresh } inst {});
    let anim = [
        ("keyPath fromValue toValue byValue values keyTimes timingFunction timingFunctions fillMode delegate animations path type subtype calculationMode", 'o'),
        ("duration beginTime speed_ repeatCount_ repeatDuration damping stiffness mass initialVelocity", 'f'),
        ("autoreverses removedOnCompletion additive cumulative", 'b'),
    ];
    sysfw::props(defs, "CAAnimation", "NSObject", &anim);
    cls!("CAAnimation": "NSObject", class { "animation" | "animationWithKeyPath:" => fresh } inst { "setRepeatCount:" | "setSpeed:" => zero });
    for c in ["CAPropertyAnimation", "CABasicAnimation", "CAKeyframeAnimation", "CASpringAnimation", "CAAnimationGroup", "CATransition"] {
        appkit::more::add(defs, c, "CAAnimation", &[], &[]);
    }
}
extern "sysv64" fn ca_done(_c: usize, _s: Sel, b: usize) {
    let b = sysfw::copy_block(b);
    later(move || sysfw::call0(b));
}
extern "sysv64" fn fzero() -> f64 {
    0.0
}
extern "sysv64" fn four() -> i64 {
    4
}
extern "sysv64" fn col_space(_o: Id, _s: Sel) -> Id {
    send0(host_class("NSColorSpace"), sel!("sRGBColorSpace"))
}
/// One number is a grey, three a colour; what is left over is the opacity.
extern "sysv64" fn col_parts(_c: usize, _s: Sel, _space: Id, parts: *const f64, n: usize) -> Id {
    if parts.is_null() || n == 0 || n > 5 {
        return 0;
    }
    // SAFETY: the caller passes `n` numbers.
    let p = unsafe { std::slice::from_raw_parts(parts, n) };
    appkit::new_color_ar(match *p {
        [g] => [g, g, g, 1.0],
        [g, a] => [g, g, g, a],
        [r, g, b] => [r, g, b, 1.0],
        [r, g, b, a] => [r, g, b, a],
        [c, m, y, k, a] => [(1.0 - c) * (1.0 - k), (1.0 - m) * (1.0 - k), (1.0 - y) * (1.0 - k), a],
        _ => return 0,
    })
}
extern "sysv64" fn sc_gamut(_o: Id, _s: Sel, gamut: i64) -> i8 {
    (gamut == 1) as i8 // sRGB
}
extern "sysv64" fn no_reps(_o: Id, _s: Sel) -> Id {
    arr(&[])
}
extern "sysv64" fn occlusion() -> u64 {
    2 // visible
}
