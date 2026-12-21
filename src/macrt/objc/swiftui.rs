//! Window side of Machdock's own SwiftUI (`swiftui/` in the repository, a Swift library):
//! one canvas view that paints a display list, reports clicks, hovering and the wheel, and
//! carries real text fields. The Swift side does the layout and calls the `wm_…` functions.
//! Also a small reminder store for apps that use EventKit.

use super::more::{self, blend, repaint};
use super::quartz::{Aff, IDENT};
use super::*;
use crate::macrt::objc::found2::{any, set_any};
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char};

type Callback = extern "sysv64" fn(usize, i32, *const c_char, *const c_char);

enum Op {
    Fill { r: Rect, rad: f64, color: [f64; 4], line: f64 },
    Text { r: Rect, s: String, size: f64, flags: i32, color: [f64; 4] },
    Image { r: Rect, name: String, system: bool, color: [f64; 4] },
    /// An NSImage (retained); a colour for templates.
    Real { r: Rect, image: Id, color: Option<[f64; 4]> },
    Path { ops: Vec<PathOp>, paint: Vec<f64>, even: bool, pen: Vec<f64> },
    Push(Aff, f64),
    ClipPath(Vec<PathOp>),
    Clip(Rect),
    /// Ends the latest `Push`, `ClipPath` or `Clip`.
    Pop,
}
struct Hit {
    r: Rect,
    id: String,
    flags: i32,
    tip: String,
}
#[derive(Default)]
struct Cv {
    ctx: usize,
    f: usize,
    ops: Vec<Op>,
    hits: Vec<Hit>,
    /// Transform to the view and visible part, innermost last.
    level: Vec<(Aff, Option<Rect>)>,
    /// Plain colours painted so far, for the background of text fields.
    fills: Vec<(Rect, [f64; 4])>,
    /// Opacity from which level on.
    fade: Vec<(usize, f64)>,
    /// Real views shown inside (retained) and whether they were placed this time.
    hosted: Vec<(Id, bool)>,
    /// Gesture under way: id, start, clicks.
    drag: Option<(String, f64, f64, i32)>,
    last: Option<(std::time::Instant, f64, f64, i32)>,
    fields: HashMap<String, Id>,
    seen: Vec<String>,
    hover: Vec<String>,
    down: Option<String>,
}

impl Cv {
    fn faded(&mut self, mut c: [f64; 4]) -> [f64; 4] {
        while self.fade.last().is_some_and(|f| f.0 > self.level.len()) {
            self.fade.pop();
        }
        c[3] *= self.fade.last().map_or(1.0, |f| f.1);
        c
    }
    fn now(&self) -> (Aff, Option<Rect>) {
        self.level.last().copied().unwrap_or((IDENT, None))
    }
    /// A rectangle in view coordinates.
    fn place(&self, r: Rect) -> Rect {
        self.now().0.rect(r)
    }
    fn narrow(&mut self, r: Rect) {
        let (t, c) = self.now();
        let r = t.rect(r);
        self.level.push((t, Some(c.map_or(r, |c| meet(r, c)))));
    }
}
fn numbers<'a>(p: *const f64, n: i32) -> &'a [f64] {
    if p.is_null() || n <= 0 {
        return &[];
    }
    // SAFETY: array of `n` doubles from our own Swift library.
    unsafe { std::slice::from_raw_parts(p, n as usize) }
}

static CANVAS: Mutex<Vec<(Id, Cv)>> = Mutex::new(Vec::new());
/// Never call guest code or the object runtime inside `f`.
fn cv<R>(v: Id, f: impl FnOnce(&mut Cv) -> R) -> Option<R> {
    CANVAS.lock().unwrap_or_else(|e| e.into_inner()).iter_mut().find(|c| c.0 == v).map(|c| f(&mut c.1))
}
pub fn is_canvas(v: Id) -> bool {
    cv(v, |_| ()).is_some()
}

fn call(v: Id, kind: i32, id: &str, text: &str) {
    let Some((ctx, f)) = cv(v, |c| (c.ctx, c.f)) else { return };
    let (a, b) = (CString::new(id).unwrap_or_default(), CString::new(text.replace('\0', "")).unwrap_or_default());
    // SAFETY: callback and context handed over by `wm_canvas`; the canvas is forgotten when the context goes away.
    let f: Callback = unsafe { std::mem::transmute(f) };
    let token = pool_push();
    f(ctx, kind, a.as_ptr(), b.as_ptr());
    pool_pop(token);
}

fn text(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: C strings from our own Swift library.
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}
fn rect(p: *const f64) -> Rect {
    // SAFETY: four doubles from our own Swift library.
    let r = unsafe { std::slice::from_raw_parts(p, 4) };
    Rect { x: r[0], y: r[1], w: r[2], h: r[3] }
}
fn rgba(p: *const f64) -> [f64; 4] {
    let r = rect(p);
    [r.x, r.y, r.w, r.h]
}
fn put2(out: *mut f64, v: &[f64]) {
    // SAFETY: the Swift side passes arrays of the right length.
    unsafe { std::ptr::copy_nonoverlapping(v.as_ptr(), out, v.len()) }
}
fn meet(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    Rect { x, y, w: ((a.x + a.w).min(b.x + b.w) - x).max(0.0), h: ((a.y + a.h).min(b.y + b.h) - y).max(0.0) }
}
fn inside(r: Rect, x: f64, y: f64) -> bool {
    x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h
}

// ---------------------------------------------------------------- functions for Swift

extern "sysv64" fn wm_log(s: *const c_char) {
    eprintln!("[swiftui] {}", text(s));
}
extern "sysv64" fn wm_default_log() -> usize {
    static LOG: [usize; 8] = [0; 8];
    LOG.as_ptr() as usize
}
extern "sysv64" fn wm_translate(s: *const c_char) -> *const c_char {
    static LAST: Mutex<Option<CString>> = Mutex::new(None);
    let key = text(s);
    let b = send0(host_class("NSBundle"), sel!("mainBundle"));
    let k = foundation::str_ar(&key);
    // SAFETY: -localizedStringForKey:value:table: with object arguments.
    let f: extern "sysv64" fn(Id, Sel, Id, Id, Id) -> Id = unsafe { std::mem::transmute(imp_for(b, sel!("localizedStringForKey:value:table:")).imp) };
    let t = nsstr(f(b, sel!("localizedStringForKey:value:table:"), k, k, 0));
    let c = CString::new(t).unwrap_or_default();
    let p = c.as_ptr();
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(c);
    p
}
extern "sysv64" fn wm_color_ns(c: Id, out: *mut f64) {
    put2(out, &color_of(c).unwrap_or([0.0, 0.0, 0.0, 1.0]));
}
extern "sysv64" fn wm_color_named(n: *const c_char, out: *mut f64) -> i32 {
    match more::catalog_color(&text(n)) {
        Some(c) => {
            put2(out, &c);
            1
        }
        None => 0,
    }
}
fn spec(size: f64, flags: i32) -> FontSpec {
    FontSpec { size, bold: flags & 1 != 0, mono: flags & 64 != 0 }
}
fn width(s: &str, f: FontSpec) -> f64 {
    win::measure(s, f.size, f.bold, f.mono).0
}
/// Lines of `s` that fit into `w` points, broken at spaces, or inside words that are too long.
fn wrap(s: &str, f: FontSpec, w: f64) -> Vec<String> {
    let mut out = Vec::new();
    for para in s.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            let next = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if width(&next, f) <= w {
                line = next;
                continue;
            }
            if !line.is_empty() {
                out.push(std::mem::take(&mut line));
            }
            for c in word.chars() {
                line.push(c);
                if line.chars().count() > 1 && width(&line, f) > w {
                    line.pop();
                    out.push(std::mem::replace(&mut line, c.to_string()));
                }
            }
        }
        out.push(line);
    }
    out
}
/// Shortens a line to `w` points; `keep` = share of the room that the start of the text gets.
fn shorten(s: &str, f: FontSpec, w: f64, keep: f64) -> String {
    if width(s, f) <= w + 1.0 {
        return s.into();
    }
    let c: Vec<char> = s.chars().collect();
    let make = |n: usize| {
        let a = (n as f64 * keep).round() as usize;
        let start: String = c[..a].iter().collect();
        let end: String = c[c.len() - (n - a)..].iter().collect();
        format!("{start}…{end}")
    };
    let (mut lo, mut hi) = (0, c.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if width(&make(mid), f) <= w + 1.0 { lo = mid } else { hi = mid - 1 }
    }
    make(lo)
}
extern "sysv64" fn wm_text_size(s: *const c_char, size: f64, flags: i32, max: f64, out: *mut f64) {
    let (s, f) = (text(s), spec(size, flags));
    let (mut w, mut hh) = win::measure(&s, f.size, f.bold, f.mono);
    if max > 0.0 && w > max {
        let l = wrap(&s, f, max);
        w = l.iter().map(|l| width(l, f)).fold(0.0, f64::max);
        hh = l.len() as f64 * win::measure("X", f.size, f.bold, f.mono).1;
    }
    put2(out, &[w + 1.0, hh]);
}
extern "sysv64" fn wm_font_ns(o: Id, out: *mut f64) {
    let f = rt(|r| match r.payload.get(&o) {
        Some(Payload::Font(f)) => Some(*f),
        _ => None,
    })
    .unwrap_or_default();
    put2(out, &[f.size, f.bold as u8 as f64, f.mono as u8 as f64]);
}
fn picture(name: &str, system: bool) -> Id {
    if system { more::symbol_image(name) } else { more::image_named(name) }
}
extern "sysv64" fn wm_image_size(s: *const c_char, system: i32, size: f64, out: *mut f64) {
    if system == 1 {
        let d = (size * 1.2).round();
        return put2(out, &[d, d]);
    }
    let z = match picture(&text(s), false) {
        0 => Size { w: 0.0, h: 0.0 },
        i => more::image_size(i),
    };
    put2(out, &[z.w, z.h]);
}
extern "sysv64" fn wm_canvas(ctx: usize, f: usize) -> Id {
    let v = create_instance(host_class("WMSwiftUICanvas"), 0);
    let v = send0(v, sel!("init"));
    CANVAS.lock().unwrap_or_else(|e| e.into_inner()).push((v, Cv { ctx, f, ..Default::default() }));
    v
}
extern "sysv64" fn wm_forget(v: Id) {
    let gone = {
        let mut g = CANVAS.lock().unwrap_or_else(|e| e.into_inner());
        g.iter().position(|c| c.0 == v).map(|i| g.remove(i).1)
    };
    if let Some(c) = gone {
        drop_ops(c.ops);
        for (h, _) in c.hosted {
            send0(h, sel!("removeFromSuperview"));
            release(h);
        }
    }
}
fn drop_ops(ops: Vec<Op>) {
    for o in ops {
        if let Op::Real { image, .. } = o {
            release(image);
        }
    }
}
extern "sysv64" fn wm_bounds(v: Id, out: *mut f64) {
    let f = vread(v, |d| d.frame);
    put2(out, &[f.w, f.h]);
}
extern "sysv64" fn wm_begin(v: Id) {
    let old = cv(v, |c| {
        c.hits.clear();
        c.seen.clear();
        c.level.clear();
        c.fills.clear();
        c.fade.clear();
        c.hosted.iter_mut().for_each(|h| h.1 = false);
        std::mem::take(&mut c.ops)
    });
    drop_ops(old.unwrap_or_default());
}
extern "sysv64" fn wm_end(v: Id) {
    let gone: Vec<Id> = cv(v, |c| {
        let seen = std::mem::take(&mut c.seen);
        let mut gone = Vec::new();
        c.fields.retain(|k, f| seen.contains(k) || {
            gone.push(*f);
            false
        });
        gone.extend(c.hosted.iter().filter(|h| !h.1).map(|h| h.0));
        c.hosted.retain(|h| h.1);
        gone
    })
    .unwrap_or_default();
    for g in gone {
        send0(g, sel!("removeFromSuperview"));
        release(g);
    }
    repaint(v);
}
extern "sysv64" fn wm_fill(v: Id, r: *const f64, rad: f64, color: *const f64, line: f64) {
    let (r, color) = (rect(r), rgba(color));
    cv(v, |c| {
        if line == 0.0 && color[3] > 0.0 {
            let color = c.faded(color);
            c.fills.push((c.place(r), color));
        }
        c.ops.push(Op::Fill { r, rad, color, line });
    });
}
extern "sysv64" fn wm_text(v: Id, r: *const f64, s: *const c_char, size: f64, flags: i32, color: *const f64) {
    let (r, s, color) = (rect(r), text(s), rgba(color));
    cv(v, |c| c.ops.push(Op::Text { r, s, size, flags, color }));
}
extern "sysv64" fn wm_image(v: Id, r: *const f64, s: *const c_char, system: i32, color: *const f64) {
    let (r, name, color) = (rect(r), text(s), rgba(color));
    if system != 1 {
        let image = picture(&name, false);
        let t = system == 2 || image != 0 && more::is_template(image);
        return push_image(v, r, image, t.then_some(color));
    }
    cv(v, |c| c.ops.push(Op::Image { r, name, system: true, color }));
}
fn push_image(v: Id, r: Rect, image: Id, color: Option<[f64; 4]>) {
    if image != 0 {
        retain(image);
        if cv(v, |c| c.ops.push(Op::Real { r, image, color })).is_none() {
            release(image);
        }
    }
}
extern "sysv64" fn wm_image_ns(v: Id, r: *const f64, image: Id, template: i32, color: *const f64) {
    push_image(v, rect(r), image, (template != 0).then(|| rgba(color)));
}
extern "sysv64" fn wm_image_ns_size(image: Id, out: *mut f64) -> i32 {
    if !out.is_null() {
        let z = more::image_size(image);
        put2(out, &[z.w, z.h]);
    }
    more::is_template(image) as i32
}
extern "sysv64" fn wm_image_make(name: *const c_char, system: i32) -> Id {
    match picture(&text(name), system != 0) {
        0 => 0,
        i => retain(i),
    }
}
extern "sysv64" fn wm_image_cg(image: Id) -> Id {
    more::best_rep(image).map_or(0, quartz::new_image)
}
extern "sysv64" fn wm_push(v: Id, t: *const f64, alpha: f64) {
    let t = numbers(t, 6);
    let t = Aff { a: t[0], b: t[1], c: t[2], d: t[3], tx: t[4], ty: t[5] };
    cv(v, |c| {
        let (o, k) = c.now();
        let a = c.faded([0.0, 0.0, 0.0, alpha])[3];
        c.level.push((t.then(o), k));
        c.fade.push((c.level.len(), a));
        c.ops.push(Op::Push(t, alpha));
    });
}
extern "sysv64" fn wm_pop(v: Id) {
    cv(v, |c| {
        c.level.pop();
        c.ops.push(Op::Pop);
    });
}
extern "sysv64" fn wm_clip_path(v: Id, p: *const f64, n: i32) {
    let ops = quartz::ops_of(numbers(p, n));
    let b = bounds_of(&ops);
    cv(v, |c| {
        c.narrow(b);
        c.ops.push(Op::ClipPath(ops));
    });
}
fn bounds_of(ops: &[PathOp]) -> Rect {
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for o in ops {
        let l = match *o {
            PathOp::Move(p) | PathOp::Line(p) => vec![p],
            PathOp::Curve(p, q, r) => vec![p, q, r],
            _ => vec![],
        };
        for p in l {
            b = [b[0].min(p.x), b[1].min(p.y), b[2].max(p.x), b[3].max(p.y)];
        }
    }
    if b[0] > b[2] { Rect::default() } else { Rect { x: b[0], y: b[1], w: b[2] - b[0], h: b[3] - b[1] } }
}
extern "sysv64" fn wm_path(v: Id, p: *const f64, n: i32, paint: *const f64, pn: i32, even: i32, pen: *const f64, sn: i32) {
    let ops = quartz::ops_of(numbers(p, n));
    let (paint, pen) = (numbers(paint, pn).to_vec(), numbers(pen, sn).to_vec());
    let b = bounds_of(&ops);
    cv(v, |c| {
        if pen.is_empty() && paint.len() >= 5 && paint[0] == 0.0 {
            let color = c.faded([paint[1], paint[2], paint[3], paint[4]]);
            c.fills.push((c.place(b), color));
        }
        c.ops.push(Op::Path { ops, paint, even: even != 0, pen });
    });
}
extern "sysv64" fn wm_path_make(p: *const f64, n: i32) -> Id {
    quartz::new_path(quartz::ops_of(numbers(p, n)))
}
extern "sysv64" fn wm_path_read(p: Id, out: *mut f64, cap: i32) -> i32 {
    let ops = rt(|r| match r.payload.get(&p) {
        Some(Payload::Path(p)) => p.ops.clone(),
        _ => Vec::new(),
    });
    let n = quartz::numbers_of(&ops);
    if !out.is_null() {
        put2(out, &n[..n.len().min(cap.max(0) as usize)]);
    }
    n.len() as i32
}
extern "sysv64" fn wm_after(seconds: f64, f: usize, p: usize) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs_f64(if seconds.is_finite() { seconds.clamp(0.0, 1e6) } else { 1e6 }));
        dispatch::main_async(f, p);
    });
}
extern "sysv64" fn wm_host(v: Id, view: Id, r: *const f64) {
    let Some((r, crop, new)) = cv(v, |c| {
        let r = c.place(rect(r));
        let new = match c.hosted.iter_mut().find(|h| h.0 == view) {
            Some(h) => {
                h.1 = true;
                false
            }
            None => {
                c.hosted.push((view, true));
                true
            }
        };
        (r, c.now().1, new)
    }) else {
        return;
    };
    if new {
        retain(view);
    }
    vwrite(view, |d| d.crop = crop);
    if vread(view, |d| d.frame != r) {
        set_frame(view, r);
    }
    if vread(view, |d| d.superview != v) {
        add_subview(v, view);
    }
    crop_changed(v, view);
}
/// Through the app's own `setFrame:` if it has one.
fn set_frame(v: Id, r: Rect) {
    if guest_implements(v, sel!("setFrame:")) || guest_implements(v, sel!("setFrameSize:")) {
        let i = imp_for(v, sel!("setFrame:"));
        // SAFETY: -setFrame: takes one NSRect.
        let f: extern "sysv64" fn(Id, Sel, Rect) = unsafe { std::mem::transmute(i.imp) };
        f(i.recv, sel!("setFrame:"), r);
    } else {
        set_view_frame(v, r);
    }
}
/// The window regions have to follow when a child of the canvas scrolls.
fn crop_changed(v: Id, _child: Id) {
    let w = vread(v, |d| d.window);
    if w != 0 {
        relayout(w);
    }
}
extern "sysv64" fn wm_natural(view: Id, out: *mut f64) {
    let i = imp_for(view, sel!("intrinsicContentSize"));
    // SAFETY: -intrinsicContentSize returns an NSSize.
    let f: extern "sysv64" fn(Id, Sel) -> Size = unsafe { std::mem::transmute(i.imp) };
    let mut z = f(i.recv, sel!("intrinsicContentSize"));
    if z.w < 0.0 && z.h < 0.0 && let Some(a) = autolayout::fitting(view) {
        z = a;
    }
    // text fields take the width they get
    if vread(view, |d| d.kind == Kind::TextField && is_edit(d)) {
        z.w = -1.0;
    }
    put2(out, &[z.w, z.h]);
}
extern "sysv64" fn wm_focus(v: Id, id: *const c_char) {
    let id = text(id);
    let t = cv(v, |c| c.fields.get(&id).copied()).flatten().unwrap_or(v);
    let hw = vread(t, |d| d.hwnd);
    if hw != 0 {
        // SAFETY: our own control.
        unsafe { SetFocus(h(hw)) };
    }
}
extern "sysv64" fn wm_copy(t: *const c_char) {
    super::sysfw::copy_text(&text(t));
}
extern "sysv64" fn wm_shown(v: Id) -> i32 {
    (vread(v, |d| d.window) != 0) as i32
}
/// The SwiftUI view as a picture (+1), without a window.
extern "sysv64" fn wm_render_image(v: Id, w: f64, hh: f64, scale: f64) -> Id {
    vwrite(v, |d| d.frame = Rect { x: 0.0, y: 0.0, w, h: hh });
    call(v, 10, "", "");
    let Some((id, dc)) = quartz::begin((w * scale).ceil() as i32, (hh * scale).ceil() as i32, scale, hh, true) else { return 0 };
    paint(v, dc, scale);
    let b = quartz::snapshot();
    quartz::end(id, |_| {});
    b.map_or(0, more::image_of)
}
static SETTINGS: AtomicUsize = AtomicUsize::new(0);
extern "sysv64" fn wm_settings(f: usize) {
    SETTINGS.store(f, Ordering::SeqCst);
}
/// Opens the app's `Settings` scene. False when it has none.
pub fn settings() -> bool {
    let f = SETTINGS.load(Ordering::SeqCst);
    if f != 0 {
        // SAFETY: `void (*)(void *)` from our own Swift library.
        let f: extern "sysv64" fn(usize) = unsafe { std::mem::transmute(f) };
        f(0);
    }
    f != 0
}
static KEY_USED: AtomicUsize = AtomicUsize::new(0);
extern "sysv64" fn wm_key_used() {
    KEY_USED.store(1, Ordering::SeqCst);
}
#[repr(C)]
struct ChooseColor {
    size: u32,
    owner: usize,
    instance: usize,
    result: u32,
    custom: *mut u32,
    flags: u32,
    data: isize,
    hook: usize,
    template: usize,
}
#[link(name = "comdlg32")]
unsafe extern "system" {
    fn ChooseColorW(c: *mut ChooseColor) -> i32;
}
extern "sysv64" fn wm_pick_color(c: *mut f64) -> i32 {
    static CUSTOM: Mutex<[u32; 16]> = Mutex::new([0xFF_FFFF; 16]);
    if app(|a| a.hidden) {
        return 0;
    }
    let k = rgba(c);
    let mut own = *CUSTOM.lock().unwrap_or_else(|e| e.into_inner());
    // CC_RGBINIT | CC_FULLOPEN | CC_ANYCOLOR
    let mut q = ChooseColor { size: std::mem::size_of::<ChooseColor>() as u32, owner: 0, instance: 0, result: win::rgb(k), custom: own.as_mut_ptr(), flags: 1 | 2 | 0x100, data: 0, hook: 0, template: 0 };
    hold(0, true);
    // SAFETY: complete structure with buffers that outlive the call.
    let ok = unsafe { ChooseColorW(&mut q) } != 0;
    hold(0, false);
    *CUSTOM.lock().unwrap_or_else(|e| e.into_inner()) = own;
    if ok {
        let p = |n: u32| ((q.result >> n) & 0xFF) as f64 / 255.0;
        put2(c, &[p(0), p(8), p(16), k[3]]);
    }
    ok as i32
}
extern "sysv64" fn wm_clip(v: Id, r: *const f64, on: i32) {
    let r = rect(r);
    cv(v, |c| {
        if on != 0 {
            c.narrow(r);
            c.ops.push(Op::Clip(r));
        } else {
            c.level.pop();
            c.ops.push(Op::Pop);
        }
    });
}
extern "sysv64" fn wm_hit(v: Id, r: *const f64, id: *const c_char, flags: i32, tip: *const c_char) {
    let (r, id, tip) = (rect(r), text(id), text(tip));
    cv(v, |c| {
        let r = c.place(r);
        let r = c.now().1.map_or(r, |k| meet(r, k));
        c.hits.push(Hit { r, id, flags, tip });
    });
}
extern "sysv64" fn wm_field(v: Id, r: *const f64, id: *const c_char, s: *const c_char, prompt: *const c_char, size: f64, flags: i32) {
    let (r, id, s) = (rect(r), text(id), text(s));
    let Some((old, r, crop)) = cv(v, |c| {
        c.seen.push(id.clone());
        (c.fields.get(&id).copied(), c.place(r), c.now().1)
    }) else {
        return;
    };
    let f = old.unwrap_or_else(|| {
        let f = send0(create_instance(host_class("NSTextField"), 0), sel!("init"));
        vwrite(f, |d| {
            d.editable = true;
            d.selectable = true;
            d.placeholder = text(prompt);
            d.font = Some(FontSpec { size, bold: false, mono: false });
            d.secure = flags & 4 != 0;
            d.lines = flags & 8 != 0;
            d.alignment = if flags & 64 != 0 { 2 } else if flags & 128 != 0 { 1 } else { 0 };
            d.bezeled = flags & 1 == 0;
            d.bordered = flags & 1 == 0;
            d.draws_bg = true;
        });
        cv(v, |c| c.fields.insert(id.clone(), f));
        f
    });
    // the colour painted below the field
    let mid = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let below = cv(v, |c| c.fills.iter().rev().find(|f| inside(f.0, mid.0, mid.1)).map(|f| f.1)).flatten();
    let base = wread(vread(v, |d| d.window), |d| d.bg).unwrap_or([0.94, 0.94, 0.94, 1.0]);
    vwrite(f, |d| {
        d.enabled = flags & 2 == 0;
        if flags & 1 != 0 {
            d.fill = below.map(|c| blend(c, base));
        }
        d.crop = crop;
    });
    set_view_frame(f, r);
    crop_changed(v, f);
    if old.is_none() {
        add_subview(v, f);
    }
    if vread(f, |d| d.text != s) {
        match vread(f, |d| d.hwnd) {
            0 => set_control_text(f, &s),
            hw => {
                vwrite(f, |d| d.text = s.clone());
                win::set_text(hw, &s.replace('\n', "\r\n"));
            }
        }
    }
}

/// `Callback(ctx, kind)` in the next turn of the main loop, unless the canvas is gone by then.
extern "sysv64" fn wm_later(ctx: usize, _f: usize, kind: i32) {
    extern "sysv64" fn run(p: usize) {
        // SAFETY: box made below, consumed exactly once.
        let b = unsafe { Box::from_raw(p as *mut (usize, i32)) };
        let v = CANVAS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|c| c.1.ctx == b.0).map(|c| c.0);
        if let Some(v) = v {
            call(v, b.1, "", "");
        }
    }
    dispatch::main_async(crate::macrt::arm::sig::note(file!(), stringify!(run), run as *const () as usize), Box::into_raw(Box::new((ctx, kind))) as usize);
}

fn wm_later_for(v: Id, kind: i32) {
    if let Some(ctx) = cv(v, |c| c.ctx) {
        wm_later(ctx, 0, kind);
    }
}

// ---- menus

struct Entry {
    title: String,
    tag: i32,
    flags: i32,
}
static MENU: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
static PICK: AtomicUsize = AtomicUsize::new(0);
extern "sysv64" fn wm_menu_begin() {
    MENU.lock().unwrap_or_else(|e| e.into_inner()).clear();
}
extern "sysv64" fn wm_menu_item(t: *const c_char, tag: i32, flags: i32) {
    let title = text(t);
    MENU.lock().unwrap_or_else(|e| e.into_inner()).push(Entry { title, tag, flags });
}
extern "sysv64" fn wm_menu_run(v: Id, x: f64, y: f64) -> i32 {
    let items = std::mem::take(&mut *MENU.lock().unwrap_or_else(|e| e.into_inner()));
    if app(|a| a.hidden) {
        let t: Vec<String> = items.iter().filter(|e| e.flags & 8 == 0).map(|e| match e.flags {
            f if f & 16 != 0 => "---".into(),
            f => format!("{}{}{}", if f & 1 != 0 { "✓" } else { "" }, e.title, if f & 4 != 0 { " ▸" } else { "" }),
        }).collect();
        out_line(&format!("[menu] {}", t.join(" | ")));
        let want = PICK.swap(0, Ordering::SeqCst);
        return if want > 0 { want as i32 } else { 0 };
    }
    // SAFETY: our own menu, filled, shown and destroyed here.
    unsafe {
        let mut stack = vec![CreatePopupMenu() as usize];
        for e in &items {
            let top = *stack.last().unwrap_or(&0) as HMENU;
            let title = wide(&e.title.replace('&', "&&"));
            if e.flags & 16 != 0 {
                AppendMenuW(top, win::MF_SEPARATOR, 0, std::ptr::null());
            } else if e.flags & 4 != 0 {
                let sub = CreatePopupMenu();
                AppendMenuW(top, win::MF_POPUP, sub as usize, title.as_ptr());
                stack.push(sub as usize);
            } else if e.flags & 8 != 0 {
                if stack.len() > 1 {
                    stack.pop();
                }
            } else {
                let f = if e.flags & 1 != 0 { win::MF_CHECKED } else { 0 } | if e.flags & 2 != 0 { win::MF_GRAYED } else { 0 };
                AppendMenuW(top, f, e.tag.max(0) as usize, title.as_ptr());
            }
        }
        let hw = vread(v, |d| d.hwnd);
        let s = win::scale_of(hw);
        let mut p = POINT { x: (x * s) as i32, y: (y * s) as i32 };
        ClientToScreen(h(hw), &mut p);
        let root = vread(v, |d| d.window);
        hold(root, true);
        let c = TrackPopupMenu(stack[0] as HMENU, TPM_RETURNCMD | TPM_NONOTIFY, p.x, p.y, 0, h(wread(root, |d| d.hwnd)), std::ptr::null());
        hold(root, false);
        DestroyMenu(stack[0] as HMENU);
        c
    }
}
/// Keeps a transient popover open while its own menu or alert is up.
fn hold(_w: Id, on: bool) {
    HOLD.store(on as usize, Ordering::SeqCst);
}
static HOLD: AtomicUsize = AtomicUsize::new(0);
pub fn holding() -> bool {
    HOLD.load(Ordering::SeqCst) != 0
}
extern "sysv64" fn wm_alert(title: *const c_char, info: *const c_char, a: *const c_char, b: *const c_char) -> i32 {
    let mut l = vec![text(a)];
    if !text(b).is_empty() {
        l.push(text(b));
    }
    hold(0, true);
    let n = show_alert(&app_name(), &text(title), &text(info), &l, false);
    hold(0, false);
    n as i32
}

pub fn function_symbol(name: &str) -> Option<usize> {
    macro_rules! t {
        ($($f:ident),*) => { match name { $(stringify!($f) => Some(crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize)),)* _ => None } };
    }
    t!(
        wm_log, wm_default_log, wm_translate, wm_color_ns, wm_color_named, wm_text_size, wm_image_size, wm_canvas, wm_forget, wm_bounds, wm_begin, wm_end, wm_fill,
        wm_text, wm_image, wm_clip, wm_hit, wm_field, wm_later, wm_menu_begin, wm_menu_item, wm_menu_run, wm_alert, wm_push, wm_pop, wm_clip_path, wm_path,
        wm_path_make, wm_path_read, wm_after, wm_host, wm_natural, wm_image_ns, wm_image_ns_size, wm_image_make, wm_image_cg, wm_focus, wm_render_image, wm_shown,
        wm_font_ns, wm_pick_color, wm_settings, wm_key_used, wm_copy
    )
}

// ---------------------------------------------------------------- window events

pub fn paint(v: Id, hdc: usize, _s: f64) {
    let Some(ops) = cv(v, |c| std::mem::take(&mut c.ops)) else { return };
    let mut depth = 0;
    for o in &ops {
        match o {
            Op::Clip(r) => {
                quartz::with_ctx(|c| c.clip_px(*r));
                depth += 1;
            }
            Op::ClipPath(p) => {
                quartz::with_ctx(|c| c.clip_ops(p));
                depth += 1;
            }
            Op::Push(t, a) => {
                quartz::with_ctx(|c| c.shift(*t, *a));
                depth += 1;
            }
            Op::Pop => {
                quartz::with_ctx(|c| c.restore());
                depth -= 1;
            }
            Op::Fill { r, rad, color, line } => {
                if r.w > 0.0 && r.h > 0.0 && color[3] > 0.0 {
                    quartz::with_ctx(|c| c.round(*r, *rad, *color, *line));
                }
            }
            Op::Path { ops, paint, even, pen } => {
                quartz::with_ctx(|c| c.shape(ops, paint, *even, pen));
            }
            Op::Text { r, s: t, size, flags, color } => {
                let f = spec(*size, *flags);
                let side = if flags & 4 != 0 { DT_CENTER } else if flags & 8 != 0 { DT_RIGHT } else { 0 };
                let (t, how) = if flags & 2 != 0 {
                    let keep = if flags & 256 != 0 { 0.5 } else if flags & 512 != 0 { 0.0 } else { 1.0 };
                    (shorten(t, f, r.w, keep), DT_SINGLELINE | DT_VCENTER)
                } else {
                    let mut l = wrap(t, f, r.w);
                    let most = (flags >> 16) as usize;
                    if most > 0 && l.len() > most {
                        l.truncate(most);
                        let end = format!("{}…", l.pop().unwrap_or_default());
                        l.push(if width(&end, f) <= r.w { end } else { shorten(&format!("{end}…"), f, r.w, 1.0).replace("……", "…") });
                    }
                    (l.join("\n"), 0)
                };
                quartz::with_ctx(|c| {
                    let mut p = c.px_rect(*r);
                    // measured at another size than drawn: a few pixels more never hurt
                    let more = (c.scale() * 2.0).ceil() as i32;
                    if side != DT_RIGHT {
                        p.right += more;
                    }
                    if side != 0 {
                        p.left -= more;
                    }
                    c.text(&t, p, f, *color, how | side | 0x100);
                });
            }
            Op::Image { r, name, color, .. } => stamp(picture(name, true), *r, Some(*color)),
            Op::Real { r, image, color } => stamp(*image, *r, *color),
        }
    }
    for _ in 0..depth {
        quartz::with_ctx(|c| c.restore());
    }
    let _ = hdc;
    let mut ops = Some(ops);
    cv(v, |c| if c.ops.is_empty() { c.ops = ops.take().unwrap_or_default() });
    if let Some(o) = ops {
        drop_ops(o);
    }
}
fn stamp(img: Id, r: Rect, tint: Option<[f64; 4]>) {
    let Some((p, upright, t)) = quartz::with_ctx(|c| (c.px_rect(r), c.upright(), c.st.ctm)) else { return };
    if upright {
        let (w, hh) = (p.right - p.left, p.bottom - p.top);
        if w > 0 && hh > 0 && w < 16_000 && hh < 16_000 && let Some(px) = more::pixels(img, w as usize, hh as usize, tint) {
            quartz::with_ctx(|c| c.stamp(p.left, p.top, w, hh, &px));
        }
        return;
    }
    let k = t.scale();
    let (w, hh) = ((r.w * k).round(), (r.h * k).round());
    if w >= 1.0 && hh >= 1.0 && w < 16_000.0 && hh < 16_000.0 && let Some(px) = more::pixels(img, w as usize, hh as usize, tint) {
        quartz::with_ctx(|c| c.stamp_turned(Aff { a: r.w / w, b: 0.0, c: 0.0, d: r.h / hh, tx: r.x, ty: r.y }, w as i32, hh as i32, &px));
    }
}

/// Mouse at a point of the canvas: 0 down, 2 up, 1 moved, 3 gone.
pub fn mouse(v: Id, phase: u8, x: f64, y: f64) {
    let Some((click, over, tip)) = cv(v, |c| {
        let on = |h: &&Hit| phase != 3 && inside(h.r, x, y);
        (
            c.hits.iter().rev().filter(on).find(|h| h.flags & 5 != 0).map(|h| (h.id.clone(), h.flags)),
            c.hits.iter().filter(on).filter(|h| h.flags & 2 != 0).map(|h| h.id.clone()).collect::<Vec<_>>(),
            c.hits.iter().rev().filter(on).find(|h| !h.tip.is_empty()).map(|h| h.tip.clone()).unwrap_or_default(),
        )
    }) else {
        return;
    };
    let drag = |kind: i32| {
        if let Some((id, sx, sy, n)) = cv(v, |c| c.drag.clone()).flatten() {
            call(v, kind, &id, &format!("{sx},{sy},{x},{y},{n}"));
        }
    };
    match phase {
        0 => {
            let now = std::time::Instant::now();
            let n = cv(v, |c| {
                let n = match c.last {
                    Some((t, a, b, n)) if now.duration_since(t).as_millis() < 500 && (a - x).abs() < 4.0 && (b - y).abs() < 4.0 => n + 1,
                    _ => 1,
                };
                c.last = Some((now, x, y, n));
                n
            })
            .unwrap_or(1);
            let Some((id, flags)) = click else { return };
            if flags & 4 != 0 {
                cv(v, |c| c.drag = Some((id, x, y, n)));
                return drag(20);
            }
            cv(v, |c| c.down = Some(id.clone()));
            if flags & 64 != 0 {
                call(v, 25, &id, "1");
            }
        }
        2 => {
            if cv(v, |c| c.drag.is_some()) == Some(true) {
                drag(22);
                cv(v, |c| c.drag = None);
                return;
            }
            let down = cv(v, |c| c.down.take()).flatten();
            if let Some(d) = &down {
                let press = cv(v, |c| c.hits.iter().any(|h| h.id == *d && h.flags & 64 != 0)).unwrap_or(false);
                if press {
                    call(v, 25, d, "0");
                }
            }
            if let Some((id, _)) = click.filter(|c| Some(&c.0) == down.as_ref()) {
                call(v, 1, &id, "");
            }
        }
        _ => {
            if phase == 1 {
                drag(21);
            }
            let old = cv(v, |c| std::mem::replace(&mut c.hover, over.clone())).unwrap_or_default();
            for o in old.iter().filter(|o| !over.contains(o)) {
                call(v, 3, o, "");
            }
            for n in over.iter().filter(|n| !old.contains(n)) {
                call(v, 2, n, "");
            }
            if is_canvas(v) && vread(v, |d| d.tip != tip) {
                vwrite(v, |d| d.tip = tip);
            }
        }
    }
}
/// Right click: the context menu there, if any.
pub fn secondary(v: Id, x: f64, y: f64) -> bool {
    let id = cv(v, |c| c.hits.iter().rev().find(|h| h.flags & 8 != 0 && inside(h.r, x, y)).map(|h| h.id.clone())).flatten();
    if let Some(id) = &id {
        call(v, 24, id, &format!("{x},{y}"));
    }
    id.is_some()
}
/// Key pressed in a window: goes to the canvas with the focus, or to every canvas of the window (shortcuts).
pub fn key_down(w: Id, focus: Id, vk: u16, ch: u32, repeat: bool) -> bool {
    let mods = key_mods();
    let edit = focus != 0 && vread(focus, |d| d.kind == Kind::TextField && is_edit(d) || d.kind == Kind::Text);
    // plain typing belongs to the text field
    if edit && mods & (1 << 20 | 1 << 18) == 0 && !matches!(vk, 0x0D | 0x1B) {
        return false;
    }
    let c = match vk {
        0x25 => '\u{F702}',
        0x27 => '\u{F703}',
        0x26 => '\u{F700}',
        0x28 => '\u{F701}',
        0x24 => '\u{F729}',
        0x23 => '\u{F72B}',
        0x21 => '\u{F72C}',
        0x22 => '\u{F72D}',
        0x2E => '\u{F728}',
        0x08 => '\u{7F}',
        0x0D => '\r',
        0x1B => '\u{1B}',
        0x09 => '\t',
        0x70..=0x7B => char::from_u32(0xF704 + vk as u32 - 0x70).unwrap_or('\0'),
        _ => char::from_u32(ch).unwrap_or('\0').to_ascii_lowercase(),
    };
    if c == '\0' {
        return false;
    }
    let mut all: Vec<Id> = CANVAS.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|c| c.0).collect();
    all.retain(|&v| vread(v, |d| d.window) == w);
    all.sort_by_key(|&v| v != focus);
    for v in all {
        KEY_USED.store(0, Ordering::SeqCst);
        call(v, 23, &c.to_string(), &format!("{mods},{}", repeat as u8));
        if KEY_USED.load(Ordering::SeqCst) != 0 {
            return true;
        }
    }
    false
}
/// Wheel over the canvas; `points` > 0 scrolls up. `at` = screen pixels, or the middle.
pub fn wheel(v: Id, points: f64) -> bool {
    if !is_canvas(v) {
        return false;
    }
    let (hw, f) = vread(v, |d| (d.hwnd, d.frame));
    let s = win::scale_of(hw);
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: plain queries about our own window.
    unsafe {
        GetCursorPos(&mut p);
        ScreenToClient(h(hw), &mut p);
    }
    let (mut x, mut y) = (p.x as f64 / s, p.y as f64 / s);
    if app(|a| a.hidden) || !inside(Rect { x: 0.0, y: 0.0, ..f }, x, y) {
        (x, y) = (f.w / 2.0, f.h / 2.0);
    }
    call(v, 7, &format!("{x},{y}"), &format!("{}", -points * 4.0));
    true
}
pub fn resized(v: Id) {
    if is_canvas(v) && vread(v, |d| d.window) != 0 {
        wm_later_for(v, 8);
    }
}
/// The canvas came into a window, or left it.
pub fn moved(v: Id, shown: bool) {
    if is_canvas(v) {
        wm_later_for(v, if shown { 11 } else { 12 });
    }
}
fn owner_of(field: Id) -> Option<(Id, String)> {
    CANVAS.lock().unwrap_or_else(|e| e.into_inner()).iter().find_map(|(v, c)| c.fields.iter().find(|f| *f.1 == field).map(|f| (*v, f.0.clone())))
}
/// Text typed into one of the fields.
pub fn field_changed(field: Id) {
    if let Some((v, id)) = owner_of(field) {
        let t = vread(field, |d| d.text.clone());
        call(v, 4, &id, &t);
    }
}
pub fn field_focus(field: Id, on: bool) {
    if let Some((v, id)) = owner_of(field) {
        call(v, 6, &id, if on { "1" } else { "0" });
    }
}
/// Enter in a field.
pub fn field_enter(field: Id) -> bool {
    let Some((v, id)) = owner_of(field) else { return false };
    call(v, 5, &id, "");
    true
}

// ---- test scripts

pub fn dump(v: Id, pad: &str) -> Vec<String> {
    let n = |r: &Rect| format!("({:.0}, {:.0}, {:.0}, {:.0})", r.x, r.y, r.w, r.h);
    cv(v, |c| {
        let ops = c.ops.iter().map(|o| match o {
            Op::Fill { r, rad, color, line } => format!("{pad}{} {} r={rad:.1} #{:02x}{:02x}{:02x}/{:.2}", if *line > 0.0 { "rand" } else { "fläche" }, n(r), (color[0] * 255.0) as u8, (color[1] * 255.0) as u8, (color[2] * 255.0) as u8, color[3]),
            Op::Text { r, s, .. } => format!("{pad}text {} {s:?}", n(r)),
            Op::Image { r, name, .. } => format!("{pad}bild {} {name}", n(r)),
            Op::Real { r, color, .. } => format!("{pad}bild {} {}", n(r), if color.is_some() { "vorlage" } else { "" }),
            Op::Path { ops, paint, pen, .. } => format!("{pad}form {} farbe={:.2?} stift={pen:?}", n(&bounds_of(ops)), &paint[..paint.len().min(5)]),
            Op::Push(t, a) => format!("{pad}lage [{:.2} {:.2} {:.2} {:.2} {:.0} {:.0}] {a:.2}", t.a, t.b, t.c, t.d, t.tx, t.ty),
            Op::ClipPath(p) => format!("{pad}ausschnitt form {}", n(&bounds_of(p))),
            Op::Clip(r) => format!("{pad}ausschnitt {}", n(r)),
            Op::Pop => format!("{pad}ende"),
        });
        let hits = c.hits.iter().enumerate().map(|(i, h)| format!("{pad}treffer {i} {} {} {:?}", n(&h.r), match h.flags { f if f & 1 != 0 => "klick", f if f & 4 != 0 => "geste", f if f & 8 != 0 => "rechts", _ => "zeiger" }, h.tip));
        ops.chain(hits).collect()
    })
    .unwrap_or_default()
}
/// `hit:n` clicks, `hover:n` points at the n-th clickable/hover area; `pick:n` chooses in the next menu.
pub fn script(cmd: &str, arg: &str) {
    if cmd == "pick" {
        PICK.store(arg.trim().parse().unwrap_or(0), Ordering::SeqCst);
        return;
    }
    let i: usize = arg.trim().parse().unwrap_or(0);
    let all: Vec<Id> = CANVAS.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|c| c.0).collect();
    let Some(v) = all.into_iter().rev().find(|&v| vread(v, |d| d.window) != 0) else { return out_line("[script] keine SwiftUI-Ansicht") };
    let Some(r) = cv(v, |c| c.hits.get(i).map(|h| h.r)).flatten() else { return out_line(&format!("[script] Treffer {i} fehlt")) };
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    mouse(v, 1, x, y);
    if cmd == "hit" {
        mouse(v, 0, x, y);
        mouse(v, 2, x, y);
    }
}

// ---------------------------------------------------------------- EventKit: reminders kept by Machdock

#[derive(Clone, Default)]
struct Cal {
    id: String,
    title: String,
    color: [f64; 4],
}
#[derive(Clone, Default)]
struct Rem {
    id: String,
    title: String,
    cal: String,
    done: bool,
    created: f64,
    completed: f64,
}
#[derive(Default)]
struct Store {
    loaded: bool,
    cals: Vec<Cal>,
    rems: Vec<Rem>,
    objs: HashMap<String, Id>,
}
static STORE: Mutex<Option<Store>> = Mutex::new(None);

fn store_file() -> std::path::PathBuf {
    if let Some(p) = std::env::var_os("MACHDOCK_REMINDERS_FILE") {
        return p.into();
    }
    std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Machdock").join("Reminders.json")
}
fn store<R>(f: impl FnOnce(&mut Store) -> R) -> R {
    let mut g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    let s = g.get_or_insert_with(Store::default);
    if !s.loaded {
        s.loaded = true;
        let j: serde_json::Value = std::fs::read(store_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let t = |v: &serde_json::Value, k: &str| v[k].as_str().unwrap_or("").to_string();
        for c in j["lists"].as_array().into_iter().flatten() {
            let mut color = [0.0, 0.478, 1.0, 1.0];
            for (i, x) in c["color"].as_array().into_iter().flatten().take(3).enumerate() {
                color[i] = x.as_f64().unwrap_or(0.0);
            }
            s.cals.push(Cal { id: t(c, "id"), title: t(c, "title"), color });
        }
        for r in j["reminders"].as_array().into_iter().flatten() {
            s.rems.push(Rem { id: t(r, "id"), title: t(r, "title"), cal: t(r, "list"), done: r["done"].as_bool().unwrap_or(false), created: r["created"].as_f64().unwrap_or(0.0), completed: r["completed"].as_f64().unwrap_or(0.0) });
        }
        if s.cals.is_empty() {
            s.cals = vec![
                Cal { id: "list-1".into(), title: "Erinnerungen".into(), color: [0.0, 0.478, 1.0, 1.0] },
                Cal { id: "list-2".into(), title: "Privat".into(), color: [1.0, 0.584, 0.0, 1.0] },
                Cal { id: "list-3".into(), title: "Arbeit".into(), color: [0.157, 0.804, 0.255, 1.0] },
            ];
        }
    }
    f(s)
}
fn save_store() -> bool {
    let j = store(|s| {
        serde_json::json!({
            "lists": s.cals.iter().map(|c| serde_json::json!({"id": c.id, "title": c.title, "color": c.color[..3]})).collect::<Vec<_>>(),
            "reminders": s.rems.iter().map(|r| serde_json::json!({"id": r.id, "title": r.title, "list": r.cal, "done": r.done, "created": r.created, "completed": r.completed})).collect::<Vec<_>>(),
        })
    });
    let p = store_file();
    let _ = std::fs::create_dir_all(p.parent().unwrap_or(std::path::Path::new(".")));
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&j).unwrap_or_default()).and_then(|_| std::fs::rename(&tmp, &p)).is_ok()
}
fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}
/// The one object for a list or reminder (kept for the life of the program).
fn object(class: &str, id: &str) -> Id {
    if let Some(o) = store(|s| s.objs.get(id).copied()) {
        return o;
    }
    let o = create_instance(host_class(class), 0);
    set_any(o, id.to_string());
    store(|s| s.objs.insert(id.to_string(), o));
    o
}
fn key(o: Id) -> String {
    any(o, |s: &mut String| s.clone()).unwrap_or_default()
}
fn rem<R: Default>(o: Id, f: impl FnOnce(&mut Rem) -> R) -> R {
    let k = key(o);
    if let Some(r) = any(o, |r: &mut Rem| r.clone()) {
        // not saved yet
        let mut r = r;
        let out = f(&mut r);
        any(o, |x: &mut Rem| *x = r);
        return out;
    }
    store(|s| s.rems.iter_mut().find(|r| r.id == k).map(f)).unwrap_or_default()
}
extern "sysv64" fn ek_status(_c: Id, _s: Sel, _t: u64) -> i64 {
    3
}
extern "sysv64" fn ek_request(_o: Id, _s: Sel, _t: u64, b: usize) {
    if b != 0 {
        // SAFETY: block `void (^)(BOOL, NSError *)`.
        let f: extern "sysv64" fn(usize, i8, Id) = unsafe { std::mem::transmute(*((b + 16) as *const usize)) };
        f(b, 1, 0);
    }
}
extern "sysv64" fn ek_calendar(_o: Id, _s: Sel, id: Id) -> Id {
    let id = nsstr(id);
    if store(|s| s.cals.iter().any(|c| c.id == id)) { object("EKCalendar", &id) } else { 0 }
}
extern "sysv64" fn ek_calendars(_o: Id, _s: Sel, _t: u64) -> Id {
    let l: Vec<Id> = store(|s| s.cals.iter().map(|c| c.id.clone()).collect::<Vec<_>>()).iter().map(|i| object("EKCalendar", i)).collect();
    ar(foundation::new_array(&l))
}
extern "sysv64" fn ek_default(_o: Id, _s: Sel) -> Id {
    let id = store(|s| s.cals[0].id.clone());
    object("EKCalendar", &id)
}
extern "sysv64" fn ek_predicate(_o: Id, _s: Sel, cals: Id) -> Id {
    if cals == 0 {
        return ek_calendars(0, _s, 1);
    }
    cals
}
extern "sysv64" fn ek_fetch(_o: Id, _s: Sel, pred: Id, b: usize) -> Id {
    let want: Vec<String> = foundation::array_items(pred).into_iter().map(key).collect();
    let ids: Vec<String> = store(|s| s.rems.iter().filter(|r| want.contains(&r.cal)).map(|r| r.id.clone()).collect());
    let l: Vec<Id> = ids.iter().map(|i| object("EKReminder", i)).collect();
    // SAFETY: block `void (^)(NSArray *)`.
    let f: extern "sysv64" fn(usize, Id) = unsafe { std::mem::transmute(*((b + 16) as *const usize)) };
    f(b, ar(foundation::new_array(&l)));
    0
}
extern "sysv64" fn ek_save(_o: Id, _s: Sel, r: Id, _commit: u64, _err: usize) -> i8 {
    if let Some(mut n) = any(r, |r: &mut Rem| r.clone()) {
        n.id = format!("r-{:x}-{}", (now() * 1e6) as u64, store(|s| s.rems.len()));
        let id = n.id.clone();
        store(|s| {
            s.rems.push(n);
            s.objs.insert(id.clone(), r);
        });
        retain(r);
        set_any(r, id);
    }
    save_store() as i8
}
extern "sysv64" fn ek_remove(_o: Id, _s: Sel, r: Id, _commit: u64, _err: usize) -> i8 {
    let k = key(r);
    store(|s| s.rems.retain(|r| r.id != k));
    save_store() as i8
}
extern "sysv64" fn ek_id(o: Id, _s: Sel) -> Id {
    foundation::str_ar(&key(o))
}
fn cal<R: Default>(o: Id, f: impl FnOnce(&Cal) -> R) -> R {
    let k = key(o);
    store(|s| s.cals.iter().find(|c| c.id == k).map(f)).unwrap_or_default()
}
extern "sysv64" fn ek_cal_title(o: Id, _s: Sel) -> Id {
    foundation::str_ar(&cal(o, |c| c.title.clone()))
}
extern "sysv64" fn ek_cal_color(o: Id, _s: Sel) -> Id {
    new_color_ar(cal(o, |c| c.color))
}
extern "sysv64" fn ek_new(_c: Id, _s: Sel, _store: Id) -> Id {
    let o = create_instance(host_class("EKReminder"), 0);
    set_any(o, Rem { created: now(), cal: store(|s| s.cals[0].id.clone()), ..Default::default() });
    ar(o)
}
extern "sysv64" fn ek_title(o: Id, _s: Sel) -> Id {
    foundation::str_ar(&rem(o, |r| r.title.clone()))
}
extern "sysv64" fn ek_set_title(o: Id, _s: Sel, t: Id) {
    let t = nsstr(t);
    rem(o, |r| r.title = t);
}
extern "sysv64" fn ek_cal(o: Id, _s: Sel) -> Id {
    object("EKCalendar", &rem(o, |r| r.cal.clone()))
}
extern "sysv64" fn ek_set_cal(o: Id, _s: Sel, c: Id) {
    let k = key(c);
    rem(o, |r| r.cal = k);
}
extern "sysv64" fn ek_done(o: Id, _s: Sel) -> i8 {
    rem(o, |r| r.done) as i8
}
extern "sysv64" fn ek_set_done(o: Id, _s: Sel, b: u64) {
    rem(o, |r| {
        r.done = b & 0xFF != 0;
        r.completed = if r.done { now() } else { 0.0 };
    });
}
extern "sysv64" fn ek_created(o: Id, _s: Sel) -> Id {
    found2::date_ar(rem(o, |r| r.created))
}
extern "sysv64" fn ek_completed(o: Id, _s: Sel) -> Id {
    match rem(o, |r| r.completed) {
        0.0 => 0,
        t => found2::date_ar(t),
    }
}
extern "sysv64" fn app_settings(o: Id, s: Sel, from: Id) {
    if !settings() {
        let d = send0(o, sel!("delegate"));
        if d != 0 && responds(d, s) {
            send1(d, s, from);
        }
    }
}
extern "sysv64" fn canvas_flipped(_o: Id, _s: Sel) -> i8 {
    1
}

pub fn extend(defs: &mut Vec<ClassDef>) {
    macro_rules! cls {
        ($name:literal : $sup:literal, class { $($c:literal => $cf:expr),* $(,)? } inst { $($i:literal => $if:expr),* $(,)? }) => {
            more::add(defs, $name, $sup, &[$(($c, crate::macrt::arm::sig::note(file!(), stringify!($cf), $cf as *const () as usize))),*], &[$(($i, crate::macrt::arm::sig::note(file!(), stringify!($if), $if as *const () as usize))),*]);
        };
    }
    cls!("WMSwiftUICanvas": "NSView", class {} inst { "isFlipped" => canvas_flipped });
    cls!("NSApplication": "NSResponder", class {} inst { "showSettingsWindow:" => app_settings, "showPreferencesWindow:" => app_settings });
    cls!("EKEventStore": "NSObject", class { "authorizationStatusForEntityType:" => ek_status } inst {
        "requestAccessToEntityType:completion:" => ek_request, "calendarWithIdentifier:" => ek_calendar, "calendarsForEntityType:" => ek_calendars,
        "defaultCalendarForNewReminders" => ek_default, "predicateForRemindersInCalendars:" => ek_predicate,
        "fetchRemindersMatchingPredicate:completion:" => ek_fetch, "saveReminder:commit:error:" => ek_save, "removeReminder:commit:error:" => ek_remove,
    });
    cls!("EKCalendar": "NSObject", class {} inst { "calendarIdentifier" => ek_id, "title" => ek_cal_title, "color" => ek_cal_color });
    cls!("EKReminder": "NSObject", class { "reminderWithEventStore:" => ek_new } inst {
        "calendarItemIdentifier" => ek_id, "title" => ek_title, "setTitle:" => ek_set_title, "calendar" => ek_cal, "setCalendar:" => ek_set_cal,
        "isCompleted" => ek_done, "setCompleted:" => ek_set_done, "creationDate" => ek_created, "completionDate" => ek_completed,
    });
}
