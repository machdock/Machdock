//! CoreGraphics: contexts, paths, gradients, images and transforms, drawn with
//! tiny-skia into the 32-bit bitmap that the view paints from. Text goes through GDI.
//!
//! The bitmap holds BGRA while tiny-skia writes RGBA, so colours are passed with red
//! and blue swapped.

use super::*;
use crate::macrt::objc::car::Bitmap;
use crate::macrt::objc::found2::{any, get, put, set_any};
use std::sync::Arc;
use tiny_skia as ts;

// ---------------------------------------------------------------- transforms

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aff {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub tx: f64,
    pub ty: f64,
}
pub const IDENT: Aff = Aff { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx: 0.0, ty: 0.0 };
/// `CGAffineTransformIdentity`.
pub static IDENTITY: Aff = IDENT;
pub static RECT_NULL: Rect = Rect { x: f64::INFINITY, y: f64::INFINITY, w: 0.0, h: 0.0 };
pub static RECT_INFINITE: Rect = Rect { x: -8.98846567431158e307, y: -8.98846567431158e307, w: f64::MAX, h: f64::MAX };

impl Aff {
    /// First `self`, then `o`.
    pub fn then(self, o: Aff) -> Aff {
        Aff {
            a: self.a * o.a + self.b * o.c,
            b: self.a * o.b + self.b * o.d,
            c: self.c * o.a + self.d * o.c,
            d: self.c * o.b + self.d * o.d,
            tx: self.tx * o.a + self.ty * o.c + o.tx,
            ty: self.tx * o.b + self.ty * o.d + o.ty,
        }
    }
    pub fn pt(self, p: Point) -> Point {
        Point { x: self.a * p.x + self.c * p.y + self.tx, y: self.b * p.x + self.d * p.y + self.ty }
    }
    fn det(self) -> f64 {
        self.a * self.d - self.b * self.c
    }
    pub fn scale(self) -> f64 {
        self.det().abs().sqrt()
    }
    fn inverse(self) -> Aff {
        let d = self.det();
        if d == 0.0 || !d.is_finite() {
            return self;
        }
        Aff {
            a: self.d / d,
            b: -self.b / d,
            c: -self.c / d,
            d: self.a / d,
            tx: (self.c * self.ty - self.d * self.tx) / d,
            ty: (self.b * self.tx - self.a * self.ty) / d,
        }
    }
    fn ts(self) -> ts::Transform {
        ts::Transform::from_row(self.a as f32, self.b as f32, self.c as f32, self.d as f32, self.tx as f32, self.ty as f32)
    }
    pub fn rect(self, r: Rect) -> Rect {
        let p = [
            Point { x: r.x, y: r.y },
            Point { x: r.x + r.w, y: r.y },
            Point { x: r.x, y: r.y + r.h },
            Point { x: r.x + r.w, y: r.y + r.h },
        ]
        .map(|p| self.pt(p));
        bounds(&p)
    }
}
fn bounds(p: &[Point]) -> Rect {
    if p.is_empty() {
        return RECT_NULL;
    }
    let f = |s: f64, g: fn(f64, f64) -> f64, k: fn(&Point) -> f64| p.iter().map(k).fold(s, g);
    let (x0, x1) = (f(f64::MAX, f64::min, |p| p.x), f(f64::MIN, f64::max, |p| p.x));
    let (y0, y1) = (f(f64::MAX, f64::min, |p| p.y), f(f64::MIN, f64::max, |p| p.y));
    Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
}

extern "sysv64" fn af_concat(a: Aff, b: Aff) -> Aff {
    a.then(b)
}
extern "sysv64" fn af_invert(a: Aff) -> Aff {
    a.inverse()
}
extern "sysv64" fn af_make(a: f64, b: f64, c: f64, d: f64, tx: f64, ty: f64) -> Aff {
    Aff { a, b, c, d, tx, ty }
}
extern "sysv64" fn af_make_scale(x: f64, y: f64) -> Aff {
    Aff { a: x, d: y, ..IDENT }
}
extern "sysv64" fn af_make_move(x: f64, y: f64) -> Aff {
    Aff { tx: x, ty: y, ..IDENT }
}
extern "sysv64" fn af_make_rot(r: f64) -> Aff {
    let (s, c) = r.sin_cos();
    Aff { a: c, b: s, c: -s, d: c, ..IDENT }
}
extern "sysv64" fn af_scale(t: Aff, x: f64, y: f64) -> Aff {
    af_make_scale(x, y).then(t)
}
extern "sysv64" fn af_move(t: Aff, x: f64, y: f64) -> Aff {
    af_make_move(x, y).then(t)
}
extern "sysv64" fn af_rot(t: Aff, r: f64) -> Aff {
    af_make_rot(r).then(t)
}
extern "sysv64" fn af_equal(a: Aff, b: Aff) -> u8 {
    (a == b) as u8
}
extern "sysv64" fn af_is_ident(a: Aff) -> u8 {
    (a == IDENT) as u8
}
extern "sysv64" fn af_point(p: Point, t: Aff) -> Point {
    t.pt(p)
}
extern "sysv64" fn af_size(s: Size, t: Aff) -> Size {
    Size { w: t.a * s.w + t.c * s.h, h: t.b * s.w + t.d * s.h }
}
extern "sysv64" fn af_rect(r: Rect, t: Aff) -> Rect {
    t.rect(r)
}

// ---------------------------------------------------------------- rectangles

fn std(r: Rect) -> Rect {
    let mut r = r;
    if r.w < 0.0 {
        r.x += r.w;
        r.w = -r.w;
    }
    if r.h < 0.0 {
        r.y += r.h;
        r.h = -r.h;
    }
    r
}
fn is_null(r: Rect) -> bool {
    r.x == f64::INFINITY || r.y == f64::INFINITY
}
extern "sysv64" fn r_std(r: Rect) -> Rect {
    std(r)
}
extern "sysv64" fn r_w(r: Rect) -> f64 {
    r.w.abs()
}
extern "sysv64" fn r_h(r: Rect) -> f64 {
    r.h.abs()
}
extern "sysv64" fn r_minx(r: Rect) -> f64 {
    std(r).x
}
extern "sysv64" fn r_miny(r: Rect) -> f64 {
    std(r).y
}
extern "sysv64" fn r_midx(r: Rect) -> f64 {
    let r = std(r);
    r.x + r.w / 2.0
}
extern "sysv64" fn r_midy(r: Rect) -> f64 {
    let r = std(r);
    r.y + r.h / 2.0
}
extern "sysv64" fn r_maxx(r: Rect) -> f64 {
    let r = std(r);
    r.x + r.w
}
extern "sysv64" fn r_maxy(r: Rect) -> f64 {
    let r = std(r);
    r.y + r.h
}
extern "sysv64" fn r_inset(r: Rect, dx: f64, dy: f64) -> Rect {
    let r = std(r);
    let o = Rect { x: r.x + dx, y: r.y + dy, w: r.w - 2.0 * dx, h: r.h - 2.0 * dy };
    if o.w < 0.0 || o.h < 0.0 { RECT_NULL } else { o }
}
extern "sysv64" fn r_offset(r: Rect, dx: f64, dy: f64) -> Rect {
    if is_null(r) { r } else { Rect { x: r.x + dx, y: r.y + dy, ..r } }
}
extern "sysv64" fn r_integral(r: Rect) -> Rect {
    if is_null(r) {
        return r;
    }
    let r = std(r);
    let (x, y) = (r.x.floor(), r.y.floor());
    Rect { x, y, w: (r.x + r.w).ceil() - x, h: (r.y + r.h).ceil() - y }
}
extern "sysv64" fn r_union(a: Rect, b: Rect) -> Rect {
    if is_null(a) {
        return b;
    }
    if is_null(b) {
        return a;
    }
    let (a, b) = (std(a), std(b));
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect { x, y, w: (a.x + a.w).max(b.x + b.w) - x, h: (a.y + a.h).max(b.y + b.h) - y }
}
extern "sysv64" fn r_intersection(a: Rect, b: Rect) -> Rect {
    let (a, b) = (std(a), std(b));
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let (w, h) = ((a.x + a.w).min(b.x + b.w) - x, (a.y + a.h).min(b.y + b.h) - y);
    if is_null(a) || is_null(b) || w < 0.0 || h < 0.0 { RECT_NULL } else { Rect { x, y, w, h } }
}
extern "sysv64" fn r_intersects(a: Rect, b: Rect) -> u8 {
    !is_null(r_intersection(a, b)) as u8
}
extern "sysv64" fn r_contains(r: Rect, p: Point) -> u8 {
    let r = std(r);
    (p.x >= r.x && p.x < r.x + r.w && p.y >= r.y && p.y < r.y + r.h) as u8
}
extern "sysv64" fn r_contains_rect(a: Rect, b: Rect) -> u8 {
    (r_union(a, b) == std(a)) as u8
}
extern "sysv64" fn r_is_empty(r: Rect) -> u8 {
    (is_null(r) || r.w == 0.0 || r.h == 0.0) as u8
}
extern "sysv64" fn r_is_null(r: Rect) -> u8 {
    is_null(r) as u8
}
extern "sysv64" fn r_is_infinite(r: Rect) -> u8 {
    (r == RECT_INFINITE) as u8
}
extern "sysv64" fn r_equal(a: Rect, b: Rect) -> u8 {
    (std(a) == std(b)) as u8
}
extern "sysv64" fn p_equal(a: Point, b: Point) -> u8 {
    (a.x == b.x && a.y == b.y) as u8
}
extern "sysv64" fn s_equal(a: Size, b: Size) -> u8 {
    (a.w == b.w && a.h == b.h) as u8
}
extern "sysv64" fn r_divide(r: Rect, slice: *mut Rect, rest: *mut Rect, amount: f64, edge: u32) {
    let r = std(r);
    let n = amount.max(0.0);
    let (a, b) = match edge {
        0 => (Rect { w: n.min(r.w), ..r }, Rect { x: r.x + n.min(r.w), w: (r.w - n).max(0.0), ..r }),
        1 => (Rect { h: n.min(r.h), ..r }, Rect { y: r.y + n.min(r.h), h: (r.h - n).max(0.0), ..r }),
        2 => (Rect { x: r.x + (r.w - n).max(0.0), w: n.min(r.w), ..r }, Rect { w: (r.w - n).max(0.0), ..r }),
        _ => (Rect { y: r.y + (r.h - n).max(0.0), h: n.min(r.h), ..r }, Rect { h: (r.h - n).max(0.0), ..r }),
    };
    // SAFETY: guest out-pointers.
    unsafe {
        if !slice.is_null() {
            slice.write_unaligned(a);
        }
        if !rest.is_null() {
            rest.write_unaligned(b);
        }
    }
}

// ---------------------------------------------------------------- path geometry

#[derive(Clone, Copy, Debug)]
pub enum Seg {
    Move(Point),
    Line(Point),
    Curve(Point, Point, Point),
    Close,
}

const K: f64 = 0.552_284_749_831;

fn oval_segs(r: Rect, out: &mut Vec<Seg>) {
    let (cx, cy, rx, ry) = (r.x + r.w / 2.0, r.y + r.h / 2.0, r.w / 2.0, r.h / 2.0);
    let p = |x: f64, y: f64| Point { x: cx + x * rx, y: cy + y * ry };
    out.push(Seg::Move(p(1.0, 0.0)));
    out.push(Seg::Curve(p(1.0, K), p(K, 1.0), p(0.0, 1.0)));
    out.push(Seg::Curve(p(-K, 1.0), p(-1.0, K), p(-1.0, 0.0)));
    out.push(Seg::Curve(p(-1.0, -K), p(-K, -1.0), p(0.0, -1.0)));
    out.push(Seg::Curve(p(K, -1.0), p(1.0, -K), p(1.0, 0.0)));
    out.push(Seg::Close);
}
fn round_segs(r: Rect, rx: f64, ry: f64, out: &mut Vec<Seg>) {
    let r = std(r);
    let (rx, ry) = (rx.abs().min(r.w / 2.0), ry.abs().min(r.h / 2.0));
    let (x0, y0, x1, y1) = (r.x, r.y, r.x + r.w, r.y + r.h);
    let p = |x: f64, y: f64| Point { x, y };
    let (kx, ky) = (rx * (1.0 - K), ry * (1.0 - K));
    out.push(Seg::Move(p(x0 + rx, y0)));
    out.push(Seg::Line(p(x1 - rx, y0)));
    out.push(Seg::Curve(p(x1 - kx, y0), p(x1, y0 + ky), p(x1, y0 + ry)));
    out.push(Seg::Line(p(x1, y1 - ry)));
    out.push(Seg::Curve(p(x1, y1 - ky), p(x1 - kx, y1), p(x1 - rx, y1)));
    out.push(Seg::Line(p(x0 + rx, y1)));
    out.push(Seg::Curve(p(x0 + kx, y1), p(x0, y1 - ky), p(x0, y1 - ry)));
    out.push(Seg::Line(p(x0, y0 + ry)));
    out.push(Seg::Curve(p(x0, y0 + ky), p(x0 + kx, y0), p(x0 + rx, y0)));
    out.push(Seg::Close);
}
fn rect_segs(r: Rect, out: &mut Vec<Seg>) {
    let p = |x: f64, y: f64| Point { x, y };
    out.push(Seg::Move(p(r.x, r.y)));
    out.push(Seg::Line(p(r.x + r.w, r.y)));
    out.push(Seg::Line(p(r.x + r.w, r.y + r.h)));
    out.push(Seg::Line(p(r.x, r.y + r.h)));
    out.push(Seg::Close);
}
/// Arc from `a0` to `a1` (radians); `joined`: connect to the current point with a line.
fn arc_segs(c: Point, r: f64, a0: f64, a1: f64, clockwise: bool, joined: bool, out: &mut Vec<Seg>) {
    use std::f64::consts::TAU;
    let full = (a1 - a0).abs() >= TAU;
    let sweep = match (full, clockwise) {
        (true, false) => TAU,
        (true, true) => -TAU,
        (_, false) => (a1 - a0).rem_euclid(TAU),
        (_, true) => -(a0 - a1).rem_euclid(TAU),
    };
    let at = |a: f64| Point { x: c.x + r * a.cos(), y: c.y + r * a.sin() };
    out.push(if joined { Seg::Line(at(a0)) } else { Seg::Move(at(a0)) });
    let n = (sweep.abs() / (TAU / 4.0)).ceil().max(1.0);
    let step = sweep / n;
    let k = 4.0 / 3.0 * (step / 4.0).tan() * r;
    for i in 0..n as usize {
        let (a, b) = (a0 + step * i as f64, a0 + step * (i + 1) as f64);
        let (p, q) = (at(a), at(b));
        out.push(Seg::Curve(
            Point { x: p.x - k * a.sin(), y: p.y + k * a.cos() },
            Point { x: q.x + k * b.sin(), y: q.y - k * b.cos() },
            q,
        ));
    }
}
/// Rounded corner at `p1` between the current point and `p2`.
fn arc_to(cur: Point, p1: Point, p2: Point, r: f64, out: &mut Vec<Seg>) {
    let (ax, ay, bx, by) = (cur.x - p1.x, cur.y - p1.y, p2.x - p1.x, p2.y - p1.y);
    let (la, lb) = (ax.hypot(ay), bx.hypot(by));
    let cross = ax * by - ay * bx;
    if la == 0.0 || lb == 0.0 || cross.abs() < 1e-9 || r == 0.0 {
        out.push(Seg::Line(p1));
        return;
    }
    let half = ((ax * bx + ay * by) / (la * lb)).clamp(-1.0, 1.0).acos() / 2.0;
    let d = r / half.tan();
    let (a, b) = (Point { x: p1.x + ax / la * d, y: p1.y + ay / la * d }, Point { x: p1.x + bx / lb * d, y: p1.y + by / lb * d });
    let k = 4.0 / 3.0 * ((std::f64::consts::PI - 2.0 * half) / 4.0).tan() * r;
    out.push(Seg::Line(a));
    out.push(Seg::Curve(
        Point { x: a.x - ax / la * k, y: a.y - ay / la * k },
        Point { x: b.x - bx / lb * k, y: b.y - by / lb * k },
        b,
    ));
}

pub fn segs(ops: &[PathOp]) -> Vec<Seg> {
    let mut v = Vec::with_capacity(ops.len());
    for o in ops {
        match *o {
            PathOp::Move(p) => v.push(Seg::Move(p)),
            PathOp::Line(p) => v.push(Seg::Line(p)),
            PathOp::Curve(a, b, p) => v.push(Seg::Curve(a, b, p)),
            PathOp::Rect(r) => rect_segs(r, &mut v),
            PathOp::Oval(r) => oval_segs(r, &mut v),
            PathOp::Round(r, x, y) => round_segs(r, x, y, &mut v),
            PathOp::Close => v.push(Seg::Close),
        }
    }
    v
}
fn mapped(s: Seg, t: Aff) -> Seg {
    match s {
        Seg::Move(p) => Seg::Move(t.pt(p)),
        Seg::Line(p) => Seg::Line(t.pt(p)),
        Seg::Curve(a, b, p) => Seg::Curve(t.pt(a), t.pt(b), t.pt(p)),
        Seg::Close => Seg::Close,
    }
}
fn to_op(s: Seg) -> PathOp {
    match s {
        Seg::Move(p) => PathOp::Move(p),
        Seg::Line(p) => PathOp::Line(p),
        Seg::Curve(a, b, p) => PathOp::Curve(a, b, p),
        Seg::Close => PathOp::Close,
    }
}
fn last_point(v: &[Seg]) -> Option<Point> {
    let mut start = None;
    let mut cur = None;
    for s in v {
        match *s {
            Seg::Move(p) => {
                start = Some(p);
                cur = start;
            }
            Seg::Line(p) | Seg::Curve(_, _, p) => cur = Some(p),
            Seg::Close => cur = start,
        }
    }
    cur
}
fn skia_path(v: &[Seg]) -> Option<ts::Path> {
    let mut b = ts::PathBuilder::with_capacity(v.len(), v.len() * 2);
    let ok = |p: Point| p.x.is_finite() && p.y.is_finite() && p.x.abs() < 1e7 && p.y.abs() < 1e7;
    for s in v {
        match *s {
            Seg::Move(p) if ok(p) => b.move_to(p.x as f32, p.y as f32),
            Seg::Line(p) if ok(p) => {
                if b.is_empty() {
                    b.move_to(p.x as f32, p.y as f32)
                } else {
                    b.line_to(p.x as f32, p.y as f32)
                }
            }
            Seg::Curve(p, q, r) if ok(p) && ok(q) && ok(r) => b.cubic_to(p.x as f32, p.y as f32, q.x as f32, q.y as f32, r.x as f32, r.y as f32),
            Seg::Close => b.close(),
            _ => {}
        }
    }
    b.finish()
}

// ---------------------------------------------------------------- canvas

#[derive(Clone)]
pub struct State {
    pub ctm: Aff,
    pub fill: [f64; 4],
    pub stroke: [f64; 4],
    width: f64,
    cap: i32,
    join: i32,
    miter: f64,
    dash: Vec<f64>,
    phase: f64,
    alpha: f64,
    blend: ts::BlendMode,
    aa: bool,
    clip: Option<Arc<ts::Mask>>,
    /// Bounding box of the clip in pixels (for GDI text).
    clip_box: Option<RECT>,
}

fn blend_mode(cg: u32) -> ts::BlendMode {
    use ts::BlendMode::*;
    const M: [ts::BlendMode; 28] = [
        SourceOver, Multiply, Screen, Overlay, Darken, Lighten, ColorDodge, ColorBurn, SoftLight, HardLight, Difference, Exclusion, Hue, Saturation,
        Color, Luminosity, Clear, Source, SourceIn, SourceOut, SourceAtop, DestinationOver, DestinationIn, DestinationOut, DestinationAtop, Xor,
        Multiply, Plus,
    ];
    M.get(cg as usize).copied().unwrap_or(SourceOver)
}
extern "sysv64" fn cx_blend(id: Id, m: u32) {
    canvas(id, |c| c.st.blend = blend_mode(m));
}

/// One drawing surface.
pub struct Canvas {
    pub hdc: usize,
    bits: usize,
    w: u32,
    h: u32,
    bmp: usize,
    old: usize,
    /// Created by the guest (bitmap context).
    own: bool,
    /// A window: everything below is opaque, whatever GDI left in the alpha bytes.
    solid: bool,
    pub st: State,
    stack: Vec<State>,
    path: Vec<Seg>,
}

/// Payload of a CGContext object.
pub struct Mark;
static CANVASES: Mutex<Option<HashMap<Id, Canvas>>> = Mutex::new(None);
/// Drawing targets of the running `drawRect:` calls, innermost last.
static CURRENT: Mutex<Vec<Id>> = Mutex::new(Vec::new());

fn canvas<R>(id: Id, f: impl FnOnce(&mut Canvas) -> R) -> Option<R> {
    CANVASES.lock().unwrap_or_else(|e| e.into_inner()).as_mut()?.get_mut(&id).map(f)
}
pub fn current() -> Id {
    CURRENT.lock().unwrap_or_else(|e| e.into_inner()).last().copied().unwrap_or(0)
}
/// The canvas AppKit drawing calls go to.
pub fn with_ctx<R>(f: impl FnOnce(&mut Canvas) -> R) -> Option<R> {
    canvas(current(), f)
}
pub fn reset() {
    *GLYPHS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *CANVASES.lock().unwrap_or_else(|e| e.into_inner()) = None;
    CURRENT.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

fn base_state(ctm: Aff) -> State {
    State {
        ctm,
        fill: [0.0, 0.0, 0.0, 1.0],
        stroke: [0.0, 0.0, 0.0, 1.0],
        width: 1.0,
        cap: 0,
        join: 0,
        miter: 10.0,
        dash: Vec::new(),
        phase: 0.0,
        alpha: 1.0,
        blend: ts::BlendMode::SourceOver,
        aa: true,
        clip: None,
        clip_box: None,
    }
}
fn new_canvas(w: i32, h: i32, ctm: Aff, own: bool) -> Option<Canvas> {
    if w <= 0 || h <= 0 || w > 16_000 || h > 16_000 {
        return None;
    }
    // SAFETY: memory DC with a DIB section of w*h*4 bytes, freed in `drop_canvas`.
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let Some((bmp, bits)) = more::dib(dc, w, h) else {
            DeleteDC(dc);
            return None;
        };
        let old = SelectObject(dc, bmp as HGDIOBJ);
        Some(Canvas {
            hdc: dc as usize,
            bits: bits as usize,
            w: w as u32,
            h: h as u32,
            bmp: bmp as usize,
            old: old as usize,
            own, solid: !own,
            st: base_state(ctm),
            stack: Vec::new(),
            path: Vec::new(),
        })
    }
}
fn drop_canvas(c: Canvas) {
    // SAFETY: objects created in `new_canvas`.
    unsafe {
        SelectObject(c.hdc as HDC, c.old as HGDIOBJ);
        DeleteObject(c.bmp as HGDIOBJ);
        DeleteDC(c.hdc as HDC);
    }
}
fn add_canvas(c: Canvas) -> Id {
    let o = create_instance(host_class("CGContext"), 0);
    set_any(o, Mark);
    CANVASES.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(o, c);
    o
}
/// Starts painting a view: a canvas of `w`×`h` pixels. Returns its id and DC.
pub fn begin(w: i32, h: i32, scale: f64, height: f64, flipped: bool) -> Option<(Id, usize)> {
    let ctm = if flipped { Aff { a: scale, d: scale, ..IDENT } } else { Aff { a: scale, d: -scale, ty: height * scale, ..IDENT } };
    let c = new_canvas(w, h, ctm, false)?;
    let dc = c.hdc;
    let id = add_canvas(c);
    CURRENT.lock().unwrap_or_else(|e| e.into_inner()).push(id);
    Some((id, dc))
}
/// Moves the origin of a fresh canvas (pixels).
pub fn shift(id: Id, x: f64, y: f64) {
    canvas(id, |c| (c.st.ctm.tx, c.st.ctm.ty) = (c.st.ctm.tx + x, c.st.ctm.ty + y));
}
/// Ends the innermost `begin`; `show` gets the finished picture.
pub fn end(id: Id, show: impl FnOnce(usize)) {
    CURRENT.lock().unwrap_or_else(|e| e.into_inner()).retain(|&x| x != id);
    let c = CANVASES.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|m| m.remove(&id));
    if let Some(c) = c {
        show(c.hdc);
        drop_canvas(c);
    }
    release(id);
}
/// Images being drawn by `lockFocus` (image, canvas).
static FOCUS: Mutex<Vec<(Id, Id)>> = Mutex::new(Vec::new());
pub fn focus(img: Id, z: Size) {
    if let Some((id, _)) = begin((z.w * 2.0).ceil() as i32, (z.h * 2.0).ceil() as i32, 2.0, z.h, false) {
        canvas(id, |c| c.solid = false);
        FOCUS.lock().unwrap_or_else(|e| e.into_inner()).push((img, id));
    }
}
pub fn unfocus(img: Id) -> Option<Bitmap> {
    let id = {
        let mut f = FOCUS.lock().unwrap_or_else(|e| e.into_inner());
        let at = f.iter().rposition(|x| x.0 == img)?;
        f.remove(at).1
    };
    let b = picture(id, 2.0);
    end(id, |_| {});
    b
}
fn picture(id: Id, scale: f64) -> Option<Bitmap> {
    canvas(id, |c| {
        // SAFETY: the DIB section of the canvas holds w*h*4 bytes.
        let px = unsafe {
            GdiFlush();
            std::slice::from_raw_parts(c.bits as *const u8, c.w as usize * c.h as usize * 4)
        };
        Bitmap { w: c.w as usize, h: c.h as usize, scale, bgra: px.to_vec(), gray: false }
    })
}
/// Copy of what has been drawn so far.
pub fn snapshot() -> Option<Bitmap> {
    picture(current(), with_ctx(|c| c.scale())?)
}
/// The guest released a bitmap context.
pub fn disposed(id: Id) {
    let c = CANVASES.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|m| if m.get(&id).is_some_and(|c| c.own) { m.remove(&id) } else { None });
    if let Some(c) = c {
        drop_canvas(c);
    }
}

/// Anti-aliased rounded rectangle in pixels on the surface behind `hdc`.
pub fn px_round(hdc: usize, r: RECT, rad: f64, fill: [f64; 4], line: Option<[f64; 4]>) {
    with_ctx(|c| {
        if c.hdc != hdc {
            return;
        }
        let mut old = c.st.clone();
        let half = if line.is_some() { 0.5 } else { 0.0 };
        let b = Rect { x: r.left as f64 + half, y: r.top as f64 + half, w: (r.right - r.left) as f64 - 2.0 * half, h: (r.bottom - r.top) as f64 - 2.0 * half };
        let mut v = Vec::new();
        round_segs(b, rad, rad, &mut v);
        c.st = State { fill, stroke: line.unwrap_or(fill), ..base_state(IDENT) };
        c.fill_segs(&v, false);
        if line.is_some() {
            c.stroke_segs(&v, 1.0);
        }
        std::mem::swap(&mut c.st, &mut old);
    });
}

/// Simple pictures that macOS itself provides by name, drawn on a 16-point grid.
pub fn symbol(name: &str) -> Option<super::super::car::Bitmap> {
    let l: &[&[(f32, f32)]] = match name {
        "NSAddTemplate" => &[&[(3.0, 8.0), (13.0, 8.0)], &[(8.0, 3.0), (8.0, 13.0)]],
        "NSRemoveTemplate" => &[&[(3.0, 8.0), (13.0, 8.0)]],
        "NSGoLeftTemplate" | "NSLeftFacingTriangleTemplate" => &[&[(10.0, 3.0), (5.0, 8.0), (10.0, 13.0)]],
        "NSGoRightTemplate" | "NSRightFacingTriangleTemplate" => &[&[(6.0, 3.0), (11.0, 8.0), (6.0, 13.0)]],
        "NSStopProgressTemplate" => &[&[(4.0, 4.0), (12.0, 12.0)], &[(12.0, 4.0), (4.0, 12.0)]],
        "NSMenuCheckmark" | "NSMenuOnStateTemplate" => &[&[(3.5, 8.5), (6.5, 12.0), (12.5, 4.0)]],
        "NSMenuMixedState" | "NSMenuMixedStateTemplate" => &[&[(4.0, 8.0), (12.0, 8.0)]],
        "NSListViewTemplate" => &[&[(3.0, 4.5), (13.0, 4.5)], &[(3.0, 8.0), (13.0, 8.0)], &[(3.0, 11.5), (13.0, 11.5)]],
        "NSActionTemplate" | "NSPreferencesGeneral" | "NSAdvanced" => &[
            &[(8.0, 1.5), (8.0, 4.5)], &[(8.0, 11.5), (8.0, 14.5)], &[(1.5, 8.0), (4.5, 8.0)], &[(11.5, 8.0), (14.5, 8.0)],
            &[(3.4, 3.4), (5.5, 5.5)], &[(10.5, 10.5), (12.6, 12.6)], &[(12.6, 3.4), (10.5, 5.5)], &[(5.5, 10.5), (3.4, 12.6)],
            &[(8.0, 4.5), (10.5, 5.5), (11.5, 8.0), (10.5, 10.5), (8.0, 11.5), (5.5, 10.5), (4.5, 8.0), (5.5, 5.5), (8.0, 4.5)],
        ],
        "NSRefreshTemplate" => &[&[(12.5, 5.5), (10.5, 3.6), (8.0, 3.0), (5.0, 4.0), (3.2, 6.5), (3.2, 9.5), (5.0, 12.0), (8.0, 13.0), (11.0, 12.0), (12.8, 9.5)], &[(12.8, 2.5), (12.8, 5.8), (9.5, 5.8)]],
        _ => {
            let g = super::glyph::draw(super::glyph::named(name)?, 64)?;
            return Some(super::super::car::Bitmap { w: 64, h: 64, scale: 4.0, bgra: g.take(), gray: true });
        }
    };
    const K: f32 = 4.0;
    let mut px = ts::Pixmap::new(64, 64)?;
    let mut b = ts::PathBuilder::new();
    for line in l {
        for (i, p) in line.iter().enumerate() {
            if i == 0 { b.move_to(p.0 * K, p.1 * K) } else { b.line_to(p.0 * K, p.1 * K) }
        }
    }
    let st = ts::Stroke { width: 1.5 * K, line_cap: ts::LineCap::Round, line_join: ts::LineJoin::Round, ..Default::default() };
    px.stroke_path(&b.finish()?, &ts::Paint::default(), &st, ts::Transform::identity(), None);
    Some(super::super::car::Bitmap { w: 64, h: 64, scale: K as f64, bgra: px.take(), gray: true })
}

/// Machdock's own simple drawings for the names of SF symbols, on a 16-point grid.
/// `x.circle` / `x.circle.fill` put the sign `x` into a ring or cut it out of a disc.
pub fn sf_symbol(name: &str) -> Option<super::super::car::Bitmap> {
    const N: u32 = 128;
    const K: f32 = 8.0;
    let mut px = ts::Pixmap::new(N, N)?;
    let pen = |w: f32| ts::Stroke { width: w * K, line_cap: ts::LineCap::Round, line_join: ts::LineJoin::Round, ..Default::default() };
    let id = ts::Transform::identity();
    let ink = ts::Paint { anti_alias: true, ..Default::default() };
    let disc = |r: f32| ts::PathBuilder::from_circle(8.0 * K, 8.0 * K, r * K);
    if name == "largecircle.fill.circle" {
        px.stroke_path(&disc(6.8)?, &ink, &pen(1.2), id, None);
        px.fill_path(&disc(4.4)?, &ink, ts::FillRule::Winding, id, None);
    } else {
        let full = name.ends_with(".fill");
        let stem = name.strip_suffix(".fill").unwrap_or(name);
        let (sign, ring, square) = match (stem.strip_suffix(".circle"), stem.strip_suffix(".square")) {
            (Some(s), _) => (s, true, false),
            (_, Some(s)) => (s, true, true),
            _ => (stem, matches!(stem, "circle" | "square"), stem == "square"),
        };
        let frame = if square { ts::PathBuilder::from_rect(ts::Rect::from_xywh(1.8 * K, 1.8 * K, 12.4 * K, 12.4 * K)?) } else { disc(6.8)? };
        if ring && full {
            px.fill_path(&frame, &ink, ts::FillRule::Winding, id, None);
        } else if ring {
            px.stroke_path(&frame, &ink, &pen(1.2), id, None);
        }
        let (z, o) = if ring { (0.62, 8.0 * 0.38) } else { (1.0, 0.0) };
        let cut = ring && full;
        if let Some(g) = super::glyph::code(stem).filter(|_| !known(sign)).or_else(|| super::glyph::code(sign).filter(|_| !known(sign))).and_then(|c| super::glyph::draw(c, (N as f32 * z) as i32)) {
            let p = ts::PixmapPaint { blend_mode: if cut { ts::BlendMode::DestinationOut } else { ts::BlendMode::SourceOver }, ..Default::default() };
            px.draw_pixmap((o * K) as i32, (o * K) as i32, g.as_ref(), &p, id, None);
        } else if sign != stem || !ring {
            let (lines, solid) = sf_lines(sign);
            let p = ts::Paint { anti_alias: true, blend_mode: if cut { ts::BlendMode::DestinationOut } else { ts::BlendMode::SourceOver }, ..Default::default() };
            let mut b = ts::PathBuilder::new();
            for l in &lines {
                for (i, q) in l.iter().enumerate() {
                    let (x, y) = ((q.0 * z + o) * K, (q.1 * z + o) * K);
                    if i == 0 { b.move_to(x, y) } else { b.line_to(x, y) }
                }
                if l.len() > 2 && l.first() == l.last() {
                    b.close();
                }
            }
            let path = b.finish()?;
            if solid || full && !ring {
                px.fill_path(&path, &p, ts::FillRule::EvenOdd, id, None);
            }
            px.stroke_path(&path, &p, &pen(if ring { 1.2 } else { 1.4 }), id, None);
        }
    }
    Some(super::super::car::Bitmap { w: N as usize, h: N as usize, scale: K as f64, bgra: px.take(), gray: true })
}
/// Is there a drawing for this sign in `sf_lines`?
fn known(sign: &str) -> bool {
    ["arrow.clockwise", "arrow.counterclockwise", "arrow.down", "arrow.left", "arrow.right", "arrow.up", "bell", "bolt", "bookmark", "calendar", "checkmark", "chevron.backward", "chevron.down", "chevron.forward", "chevron.left", "chevron.right", "chevron.up", "clock", "doc", "doc.text", "ellipsis", "envelope", "exclamationmark", "folder", "gear", "gearshape", "gearshape.2", "heart", "house", "info", "line.3.horizontal.decrease", "line.horizontal.3", "line.horizontal.3.decrease", "list.bullet", "list.dash", "lock", "magnifyingglass", "minus", "multiply", "pause", "pencil", "person", "play", "plus", "questionmark", "square.and.arrow.up", "star", "stop", "trash", "xmark"].contains(&sign)
}
/// Lines of a sign and whether it is always solid.
fn sf_lines(name: &str) -> (Vec<Vec<(f32, f32)>>, bool) {
    let arc = |cx: f32, cy: f32, r: f32, a: f32, b: f32| -> Vec<(f32, f32)> {
        (0..=32).map(|i| (a + (b - a) * i as f32 / 32.0).to_radians()).map(|t| (cx + r * t.cos(), cy + r * t.sin())).collect()
    };
    let l = |p: &[&[(f32, f32)]]| p.iter().map(|x| x.to_vec()).collect::<Vec<_>>();
    let ring = |cx, cy, r| arc(cx, cy, r, 0.0, 360.0);
    let mut solid = false;
    let v = match name {
        "checkmark" => l(&[&[(3.0, 8.8), (6.4, 12.4), (13.0, 3.8)]]),
        "xmark" | "multiply" => l(&[&[(3.5, 3.5), (12.5, 12.5)], &[(12.5, 3.5), (3.5, 12.5)]]),
        "plus" => l(&[&[(8.0, 2.5), (8.0, 13.5)], &[(2.5, 8.0), (13.5, 8.0)]]),
        "minus" => l(&[&[(2.5, 8.0), (13.5, 8.0)]]),
        "ellipsis" => {
            solid = true;
            vec![ring(3.0, 8.0, 0.8), ring(8.0, 8.0, 0.8), ring(13.0, 8.0, 0.8)]
        }
        "chevron.down" => l(&[&[(2.5, 5.2), (8.0, 10.8), (13.5, 5.2)]]),
        "chevron.up" => l(&[&[(2.5, 10.8), (8.0, 5.2), (13.5, 10.8)]]),
        "chevron.right" | "chevron.forward" => l(&[&[(5.2, 2.5), (10.8, 8.0), (5.2, 13.5)]]),
        "chevron.left" | "chevron.backward" => l(&[&[(10.8, 2.5), (5.2, 8.0), (10.8, 13.5)]]),
        "arrow.down" => l(&[&[(8.0, 2.5), (8.0, 13.5)], &[(3.8, 9.3), (8.0, 13.5), (12.2, 9.3)]]),
        "arrow.up" => l(&[&[(8.0, 13.5), (8.0, 2.5)], &[(3.8, 6.7), (8.0, 2.5), (12.2, 6.7)]]),
        "arrow.right" => l(&[&[(2.5, 8.0), (13.5, 8.0)], &[(9.3, 3.8), (13.5, 8.0), (9.3, 12.2)]]),
        "arrow.left" => l(&[&[(13.5, 8.0), (2.5, 8.0)], &[(6.7, 3.8), (2.5, 8.0), (6.7, 12.2)]]),
        "arrow.clockwise" => vec![arc(8.0, 8.6, 5.2, -50.0, 270.0), vec![(11.6, 1.6), (11.6, 4.8), (8.2, 4.8)]],
        "arrow.counterclockwise" => vec![arc(8.0, 8.6, 5.2, 230.0, -90.0), vec![(4.4, 1.6), (4.4, 4.8), (7.8, 4.8)]],
        "line.horizontal.3" | "list.dash" => l(&[&[(2.5, 4.0), (13.5, 4.0)], &[(2.5, 8.0), (13.5, 8.0)], &[(2.5, 12.0), (13.5, 12.0)]]),
        "line.horizontal.3.decrease" | "line.3.horizontal.decrease" => l(&[&[(2.0, 4.5), (14.0, 4.5)], &[(4.2, 8.0), (11.8, 8.0)], &[(6.4, 11.5), (9.6, 11.5)]]),
        "list.bullet" => l(&[&[(5.5, 4.0), (14.0, 4.0)], &[(5.5, 8.0), (14.0, 8.0)], &[(5.5, 12.0), (14.0, 12.0)], &[(2.2, 4.0), (2.3, 4.0)], &[(2.2, 8.0), (2.3, 8.0)], &[(2.2, 12.0), (2.3, 12.0)]]),
        "gear" | "gearshape" | "gearshape.2" => {
            let teeth = (0..8).map(|i| (i as f32 * 45.0).to_radians()).map(|t| vec![(8.0 + 4.9 * t.cos(), 8.0 + 4.9 * t.sin()), (8.0 + 6.6 * t.cos(), 8.0 + 6.6 * t.sin())]);
            [ring(8.0, 8.0, 4.8), ring(8.0, 8.0, 1.8)].into_iter().chain(teeth).collect()
        }
        "folder" => l(&[&[(1.8, 12.8), (1.8, 3.4), (6.0, 3.4), (7.4, 5.0), (14.2, 5.0), (14.2, 12.8), (1.8, 12.8)]]),
        "doc" | "doc.text" => l(&[&[(3.5, 1.8), (9.0, 1.8), (12.5, 5.3), (12.5, 14.2), (3.5, 14.2), (3.5, 1.8)]]),
        "trash" => l(&[&[(3.6, 4.2), (4.4, 14.0), (11.6, 14.0), (12.4, 4.2)], &[(2.2, 4.2), (13.8, 4.2)], &[(6.2, 4.0), (6.2, 2.2), (9.8, 2.2), (9.8, 4.0)]]),
        "magnifyingglass" => vec![ring(6.8, 6.8, 4.6), vec![(10.2, 10.2), (14.0, 14.0)]],
        "pencil" => l(&[&[(2.4, 13.6), (3.2, 10.4), (11.4, 2.2), (13.8, 4.6), (5.6, 12.8), (2.4, 13.6)]]),
        "house" => l(&[&[(1.8, 8.2), (8.0, 2.4), (14.2, 8.2)], &[(3.6, 7.0), (3.6, 13.6), (12.4, 13.6), (12.4, 7.0)]]),
        "person" => vec![ring(8.0, 5.0, 2.8), arc(8.0, 14.0, 5.2, 180.0, 360.0)],
        "bell" => l(&[&[(3.0, 11.6), (4.4, 9.8), (4.6, 5.6), (6.4, 3.2), (8.0, 2.8), (9.6, 3.2), (11.4, 5.6), (11.6, 9.8), (13.0, 11.6), (3.0, 11.6)], &[(7.0, 13.8), (9.0, 13.8)]]),
        "calendar" => l(&[&[(2.2, 3.4), (13.8, 3.4), (13.8, 13.8), (2.2, 13.8), (2.2, 3.4)], &[(2.2, 6.6), (13.8, 6.6)], &[(5.2, 1.8), (5.2, 4.4)], &[(10.8, 1.8), (10.8, 4.4)]]),
        "clock" => vec![ring(8.0, 8.0, 6.6), vec![(8.0, 4.0), (8.0, 8.2), (11.0, 9.6)]],
        "envelope" => l(&[&[(1.8, 3.6), (14.2, 3.6), (14.2, 12.6), (1.8, 12.6), (1.8, 3.6)], &[(1.8, 4.0), (8.0, 9.2), (14.2, 4.0)]]),
        "lock" => vec![vec![(3.6, 7.2), (12.4, 7.2), (12.4, 14.0), (3.6, 14.0), (3.6, 7.2)], vec![(5.2, 7.2), (5.2, 4.8)], arc(8.0, 4.8, 2.8, 180.0, 360.0), vec![(10.8, 4.8), (10.8, 7.2)]],
        "star" => {
            let p = |i: i32| ((i as f32) * 36.0 - 90.0).to_radians();
            vec![(0..=10).map(|i| { let r = if i % 2 == 0 { 6.8 } else { 2.9 }; (8.0 + r * p(i % 10).cos(), 8.4 + r * p(i % 10).sin()) }).collect()]
        }
        "heart" => vec![(0..=48).map(|i| { let t = (i % 48) as f32 * std::f32::consts::TAU / 48.0; (8.0 + 6.2 * t.sin().powi(3), 7.6 - 0.4 * (13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos())) }).collect()],
        "play" => l(&[&[(4.4, 2.6), (13.4, 8.0), (4.4, 13.4), (4.4, 2.6)]]),
        "pause" => l(&[&[(5.2, 3.0), (5.2, 13.0)], &[(10.8, 3.0), (10.8, 13.0)]]),
        "stop" => l(&[&[(3.4, 3.4), (12.6, 3.4), (12.6, 12.6), (3.4, 12.6), (3.4, 3.4)]]),
        "info" => l(&[&[(8.0, 2.8), (8.0, 3.0)], &[(6.4, 6.6), (8.2, 6.6), (8.2, 13.0)], &[(6.0, 13.0), (10.4, 13.0)]]),
        "exclamationmark" => l(&[&[(8.0, 2.2), (8.0, 9.6)], &[(8.0, 13.0), (8.0, 13.2)]]),
        "questionmark" => vec![arc(8.0, 5.4, 3.0, 180.0, 420.0), vec![(9.5, 8.0), (8.0, 9.2), (8.0, 10.2)], vec![(8.0, 13.2), (8.0, 13.4)]],
        "bookmark" => l(&[&[(4.0, 2.0), (12.0, 2.0), (12.0, 14.0), (8.0, 10.6), (4.0, 14.0), (4.0, 2.0)]]),
        "bolt" => l(&[&[(9.2, 1.6), (3.6, 9.0), (7.6, 9.0), (6.8, 14.4), (12.4, 7.0), (8.4, 7.0), (9.2, 1.6)]]),
        "square.and.arrow.up" => l(&[&[(5.4, 6.0), (3.2, 6.0), (3.2, 14.0), (12.8, 14.0), (12.8, 6.0), (10.6, 6.0)], &[(8.0, 10.0), (8.0, 1.8)], &[(5.2, 4.4), (8.0, 1.8), (10.8, 4.4)]]),
        _ => {
            eprintln!("[macrt] Symbol „{name}“ wird noch vereinfacht gezeigt");
            l(&[&[(3.4, 3.4), (12.6, 3.4), (12.6, 12.6), (3.4, 12.6), (3.4, 3.4)]])
        }
    };
    (v, solid)
}

/// Anti-aliased polyline in pixels on the surface behind `hdc`.
pub fn px_line(hdc: usize, pts: &[(f64, f64)], width: f64, color: [f64; 4]) {
    with_ctx(|c| {
        if c.hdc != hdc {
            return;
        }
        let v: Vec<Seg> = pts.iter().enumerate().map(|(i, &(x, y))| if i == 0 { Seg::Move(Point { x, y }) } else { Seg::Line(Point { x, y }) }).collect();
        let mut old = c.st.clone();
        c.st = State { stroke: color, cap: 1, join: 1, ..base_state(IDENT) };
        c.stroke_segs(&v, width);
        std::mem::swap(&mut c.st, &mut old);
    });
}

fn skia_color(c: [f64; 4], alpha: f64) -> ts::Color {
    let f = |v: f64| if v.is_finite() { v.clamp(0.0, 1.0) as f32 } else { 0.0 };
    ts::Color::from_rgba(f(c[2]), f(c[1]), f(c[0]), f(c[3] * alpha)).unwrap_or(ts::Color::TRANSPARENT)
}

impl Canvas {
    fn draw(&mut self, f: impl FnOnce(&mut ts::PixmapMut, Option<&ts::Mask>)) {
        let clip = self.st.clip.clone();
        // SAFETY: our own DIB section of w*h*4 bytes; GDI is flushed before we write.
        let px = unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.bits as *mut u8, self.w as usize * self.h as usize * 4)
        };
        if let Some(mut p) = ts::PixmapMut::from_bytes(px, self.w, self.h) {
            f(&mut p, clip.as_deref());
        }
    }
    fn paint(&self, c: [f64; 4]) -> ts::Paint<'static> {
        let mut p = ts::Paint::default();
        p.set_color(skia_color(c, self.st.alpha));
        p.anti_alias = self.st.aa;
        p.blend_mode = match self.st.blend {
            // every view has its own layer on the Mac: "copy" replaces nothing of what lies behind it
            ts::BlendMode::SourceIn | ts::BlendMode::SourceAtop | ts::BlendMode::Source if self.solid => ts::BlendMode::SourceOver,
            ts::BlendMode::Clear if self.solid => ts::BlendMode::Destination,
            b => b,
        };
        p
    }
    /// `rect` with another way of mixing (numbers of `CGBlendMode`).
    pub fn fill_rect_mixed(&mut self, r: Rect, mode: u32) {
        let old = std::mem::replace(&mut self.st.blend, blend_mode(mode));
        self.fill_rect_px(r);
        self.st.blend = old;
    }
    /// `v` in pixels.
    fn fill_segs(&mut self, v: &[Seg], even_odd: bool) {
        if self.st.fill[3] * self.st.alpha <= 0.0 && self.st.blend == ts::BlendMode::SourceOver {
            return;
        }
        let Some(path) = skia_path(v) else { return };
        let paint = self.paint(self.st.fill);
        let rule = if even_odd { ts::FillRule::EvenOdd } else { ts::FillRule::Winding };
        self.draw(|px, m| px.fill_path(&path, &paint, rule, ts::Transform::identity(), m));
    }
    fn stroke_segs(&mut self, v: &[Seg], width: f64) {
        if self.st.stroke[3] * self.st.alpha <= 0.0 || width <= 0.0 {
            return;
        }
        let Some(path) = skia_path(v) else { return };
        let k = self.st.ctm.scale();
        let paint = self.paint(self.st.stroke);
        let dash = if self.st.dash.is_empty() {
            None
        } else {
            let mut d: Vec<f32> = self.st.dash.iter().map(|v| (v * k) as f32).collect();
            if d.len() % 2 == 1 {
                d.extend(d.clone());
            }
            ts::StrokeDash::new(d, (self.st.phase * k) as f32)
        };
        let s = ts::Stroke {
            width: (width * k) as f32,
            miter_limit: self.st.miter as f32,
            line_cap: [ts::LineCap::Butt, ts::LineCap::Round, ts::LineCap::Square][self.st.cap.clamp(0, 2) as usize],
            line_join: [ts::LineJoin::Miter, ts::LineJoin::Round, ts::LineJoin::Bevel][self.st.join.clamp(0, 2) as usize],
            dash,
        };
        self.draw(|px, m| px.stroke_path(&path, &paint, &s, ts::Transform::identity(), m));
    }
    fn user(&self, v: &[Seg]) -> Vec<Seg> {
        v.iter().map(|&s| mapped(s, self.st.ctm)).collect()
    }
    pub fn fill_ops(&mut self, ops: &[PathOp]) {
        let v = self.user(&segs(ops));
        self.fill_segs(&v, false);
    }
    pub fn stroke_ops(&mut self, ops: &[PathOp], width: f64) {
        let v = self.user(&segs(ops));
        self.stroke_segs(&v, width);
    }
    /// Rectangle on whole pixels.
    pub fn fill_rect_px(&mut self, r: Rect) {
        let p = self.px_rect(r);
        let v = [(p.left, p.top), (p.right, p.top), (p.right, p.bottom), (p.left, p.bottom)].map(|p| Point { x: p.0 as f64, y: p.1 as f64 });
        self.fill_segs(&[Seg::Move(v[0]), Seg::Line(v[1]), Seg::Line(v[2]), Seg::Line(v[3]), Seg::Close], false);
    }
    pub fn px_rect(&self, r: Rect) -> RECT {
        let d = self.st.ctm.rect(std(r));
        RECT { left: d.x.round() as i32, top: d.y.round() as i32, right: (d.x + d.w).round() as i32, bottom: (d.y + d.h).round() as i32 }
    }
    /// Whether y grows downwards on the screen.
    pub fn flipped(&self) -> bool {
        self.st.ctm.d > 0.0
    }
    pub fn scale(&self) -> f64 {
        self.st.ctm.scale()
    }
    /// Shape in user space, filled or (with `pen` = width, cap, join, miter, phase, dash…) stroked.
    pub fn shape(&mut self, ops: &[PathOp], paint: &[f64], even_odd: bool, pen: &[f64]) {
        let v = self.user(&segs(ops));
        let kind = paint.first().copied().unwrap_or(-1.0) as i32;
        if kind == 0 && paint.len() >= 5 {
            let c = [paint[1], paint[2], paint[3], paint[4]];
            let old = self.st.clone();
            if pen.is_empty() {
                self.st.fill = c;
                self.fill_segs(&v, even_odd);
            } else {
                self.st.stroke = c;
                self.pen(pen);
                self.stroke_segs(&v, pen[0]);
            }
            self.st = old;
            return;
        }
        let Some(list) = paint.get(6..).filter(|_| kind == 1 || kind == 2) else { return };
        let mut s: Vec<(f64, [f64; 4])> = list.as_chunks::<5>().0.iter().map(|c| (c[0], [c[1], c[2], c[3], c[4]])).collect();
        s.sort_by(|a, b| a.0.total_cmp(&b.0));
        let stops = s.into_iter().map(|(p, c)| ts::GradientStop::new(p.clamp(0.0, 1.0) as f32, skia_color(c, self.st.alpha))).collect();
        let (a, b) = (self.st.ctm.pt(Point { x: paint[1], y: paint[2] }), self.st.ctm.pt(Point { x: paint[3], y: paint[4] }));
        let id = ts::Transform::identity();
        let shader = if kind == 1 {
            ts::LinearGradient::new(tp(a), tp(b), stops, ts::SpreadMode::Pad, id)
        } else {
            ts::RadialGradient::new(tp(a), tp(a), (paint[4].max(0.01) * self.st.ctm.scale()) as f32, stops, ts::SpreadMode::Pad, id)
        };
        let (Some(shader), Some(path)) = (shader, skia_path(&v)) else { return };
        let p = ts::Paint { shader, anti_alias: true, ..Default::default() };
        if pen.is_empty() {
            let rule = if even_odd { ts::FillRule::EvenOdd } else { ts::FillRule::Winding };
            self.draw(|px, m| px.fill_path(&path, &p, rule, id, m));
        } else {
            let st = ts::Stroke { width: (pen[0] * self.st.ctm.scale()) as f32, ..Default::default() };
            self.draw(|px, m| px.stroke_path(&path, &p, &st, id, m));
        }
    }
    fn pen(&mut self, p: &[f64]) {
        let g = |i: usize, d: f64| p.get(i).copied().unwrap_or(d);
        self.st.cap = g(1, 0.0) as i32;
        self.st.join = g(2, 0.0) as i32;
        self.st.miter = g(3, 10.0);
        self.st.phase = g(4, 0.0);
        self.st.dash = p.get(5..).unwrap_or(&[]).to_vec();
        if self.st.dash.iter().all(|d| *d <= 0.0) {
            self.st.dash.clear();
        }
    }
    pub fn shift(&mut self, t: Aff, alpha: f64) {
        self.save();
        self.st.ctm = t.then(self.st.ctm);
        self.st.alpha *= alpha;
    }
    pub fn clip_ops(&mut self, ops: &[PathOp]) {
        self.save();
        let v = self.user(&segs(ops));
        self.clip(&v, false);
    }
    /// Clips to whole pixels.
    pub fn clip_px(&mut self, r: Rect) {
        self.save();
        let p = self.px_rect(r);
        let mut v = Vec::new();
        rect_segs(Rect { x: p.left as f64, y: p.top as f64, w: (p.right - p.left) as f64, h: (p.bottom - p.top) as f64 }, &mut v);
        self.clip(&v, false);
    }
    /// Whether the current transform neither turns nor skews.
    pub fn upright(&self) -> bool {
        self.st.ctm.b.abs() < 1e-9 && self.st.ctm.c.abs() < 1e-9
    }
    /// Rounded rectangle on whole pixels, with the current clip and transparency.
    pub fn round(&mut self, r: Rect, rad: f64, color: [f64; 4], line: f64) {
        let k = self.st.ctm.scale();
        let old = self.st.clone();
        let mut v = Vec::new();
        if self.upright() {
            let p = self.px_rect(r);
            let w = if line > 0.0 { (line * k).max(1.0) } else { 0.0 };
            let b = Rect { x: p.left as f64 + w / 2.0, y: p.top as f64 + w / 2.0, w: ((p.right - p.left).max(1)) as f64 - w, h: ((p.bottom - p.top).max(1)) as f64 - w };
            round_segs(b, rad * k, rad * k, &mut v);
            self.st.ctm = IDENT;
            self.st.fill = color;
            self.st.stroke = color;
            self.st.dash.clear();
            if line > 0.0 { self.stroke_segs(&v, w) } else { self.fill_segs(&v, false) }
        } else {
            round_segs(r, rad, rad, &mut v);
            let v = self.user(&v);
            self.st.fill = color;
            self.st.stroke = color;
            if line > 0.0 { self.stroke_segs(&v, line) } else { self.fill_segs(&v, false) }
        }
        self.st = old;
    }
    /// Premultiplied BGRA picture of exactly `w`×`h` pixels at a pixel position.
    pub fn stamp(&mut self, x: i32, y: i32, w: i32, h: i32, px: &[u8]) {
        let Some(src) = ts::PixmapRef::from_bytes(px, w.max(0) as u32, h.max(0) as u32) else { return };
        let paint = ts::PixmapPaint { opacity: self.st.alpha.clamp(0.0, 1.0) as f32, ..Default::default() };
        self.draw(|p, m| p.draw_pixmap(x, y, src, &paint, ts::Transform::identity(), m));
    }
    /// Like `stamp`, for pictures that are turned; `t` goes from picture pixels to user space.
    pub fn stamp_turned(&mut self, t: Aff, w: i32, h: i32, px: &[u8]) {
        let Some(src) = ts::PixmapRef::from_bytes(px, w.max(0) as u32, h.max(0) as u32) else { return };
        let paint = ts::PixmapPaint { opacity: self.st.alpha.clamp(0.0, 1.0) as f32, quality: ts::FilterQuality::Bilinear, ..Default::default() };
        let t = t.then(self.st.ctm);
        self.draw(|p, m| p.draw_pixmap(0, 0, src, &paint, t.ts(), m));
    }
    /// Text drawn by GDI, put on the picture with clip and transparency.
    pub fn text(&mut self, t: &str, r: RECT, f: FontSpec, color: [f64; 4], how: u32) {
        let (w, hh) = (r.right - r.left, r.bottom - r.top);
        let a = (color[3] * self.st.alpha).clamp(0.0, 1.0);
        if w <= 0 || hh <= 0 || w > 16_000 || hh > 16_000 || a <= 0.0 || t.is_empty() {
            return;
        }
        // nothing to do outside the picture
        if r.right <= 0 || r.bottom <= 0 || r.left >= self.w as i32 || r.top >= self.h as i32 {
            return;
        }
        let k = self.st.ctm.scale();
        let wt = wide(t);
        let mut cover = vec![0u8; w as usize * hh as usize];
        // SAFETY: own memory DC and DIB section of w*hh*4 bytes, freed below; font restored.
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if let Some((bmp, bits)) = more::dib(dc, w, hh) {
                let old = SelectObject(dc, bmp as HGDIOBJ);
                std::ptr::write_bytes(bits, 0, w as usize * hh as usize * 4);
                let of = SelectObject(dc, win::font(f.size, f.bold, f.mono, k) as HGDIOBJ);
                SetBkMode(dc, 1);
                SetTextColor(dc, 0xFF_FFFF);
                let mut q = RECT { left: 0, top: 0, right: w, bottom: hh };
                DrawTextW(dc, wt.as_ptr(), (wt.len() - 1) as i32, &mut q, how | 0x800);
                GdiFlush();
                let px = std::slice::from_raw_parts(bits, cover.len() * 4);
                for (c, p) in cover.iter_mut().zip(px.as_chunks::<4>().0) {
                    *c = ((p[0] as u32 + p[1] as u32 + p[2] as u32) / 3) as u8;
                }
                SelectObject(dc, of);
                SelectObject(dc, old);
                DeleteObject(bmp as HGDIOBJ);
            }
            DeleteDC(dc);
        }
        let mut px = vec![0u8; cover.len() * 4];
        // dark text needs a little more weight than plain coverage gives
        let dark = 0.3 * color[0] + 0.59 * color[1] + 0.11 * color[2] < 0.6;
        for (p, &c) in px.as_chunks_mut::<4>().0.iter_mut().zip(&cover) {
            if c != 0 {
                let c = c as f64 / 255.0;
                let v = if dark { c.powf(0.8) } else { c } * color[3] * 255.0;
                *p = [(color[2] * v) as u8, (color[1] * v) as u8, (color[0] * v) as u8, v as u8];
            }
        }
        self.stamp(r.left, r.top, w, hh, &px);
    }
    pub fn clip_gdi(&self, on: bool) {
        // SAFETY: clip region of our own DC.
        unsafe {
            SelectClipRgn(self.hdc as HDC, std::ptr::null_mut());
            if on && let Some(r) = self.st.clip_box {
                IntersectClipRect(self.hdc as HDC, r.left, r.top, r.right, r.bottom);
            }
        }
    }
    fn clip(&mut self, v: &[Seg], even_odd: bool) {
        let rule = if even_odd { ts::FillRule::EvenOdd } else { ts::FillRule::Winding };
        let mut m = match &self.st.clip {
            Some(m) => (**m).clone(),
            None => {
                let Some(mut m) = ts::Mask::new(self.w, self.h) else { return };
                m.data_mut().fill(255);
                m
            }
        };
        match skia_path(v) {
            Some(p) => m.intersect_path(&p, rule, self.st.aa, ts::Transform::identity()),
            None => m.data_mut().fill(0),
        }
        self.st.clip = Some(Arc::new(m));
        let pts: Vec<Point> = v
            .iter()
            .filter_map(|s| match *s {
                Seg::Move(p) | Seg::Line(p) | Seg::Curve(_, _, p) => Some(p),
                Seg::Close => None,
            })
            .collect();
        let b = bounds(&pts);
        let mut n = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        if !is_null(b) {
            n = RECT { left: b.x.floor() as i32, top: b.y.floor() as i32, right: (b.x + b.w).ceil() as i32, bottom: (b.y + b.h).ceil() as i32 };
        }
        if let Some(o) = self.st.clip_box {
            n = RECT { left: n.left.max(o.left), top: n.top.max(o.top), right: n.right.min(o.right), bottom: n.bottom.min(o.bottom) };
        }
        self.st.clip_box = Some(n);
    }
    fn fill_shader(&mut self, shader: ts::Shader<'static>) {
        let paint = ts::Paint { shader, anti_alias: false, ..Default::default() };
        let Some(r) = ts::Rect::from_xywh(0.0, 0.0, self.w as f32, self.h as f32) else { return };
        self.draw(|px, m| px.fill_rect(r, &paint, ts::Transform::identity(), m));
    }
    fn image(&mut self, r: Rect, b: &Bitmap) {
        let Some(src) = ts::PixmapRef::from_bytes(&b.bgra, b.w as u32, b.h as u32) else { return };
        let t = Aff { a: r.w / b.w as f64, b: 0.0, c: 0.0, d: -r.h / b.h as f64, tx: r.x, ty: r.y + r.h }.then(self.st.ctm);
        let paint = ts::PixmapPaint { opacity: self.st.alpha.clamp(0.0, 1.0) as f32, quality: ts::FilterQuality::Bilinear, ..Default::default() };
        self.draw(|px, m| px.draw_pixmap(0, 0, src, &paint, t.ts(), m));
    }
    pub fn save(&mut self) {
        if self.stack.len() < 10_000 {
            self.stack.push(self.st.clone());
        }
    }
    pub fn restore(&mut self) {
        if let Some(s) = self.stack.pop() {
            self.st = s;
        }
    }
    fn take_path(&mut self) -> Vec<Seg> {
        std::mem::take(&mut self.path)
    }
    fn push(&mut self, s: Seg) {
        let s = mapped(s, self.st.ctm);
        self.path.push(s);
    }
}

// ---------------------------------------------------------------- CGContext

macro_rules! ctx {
    ($($f:ident($c:ident $(, $a:ident: $t:ty)*) $b:block)*) => { $(
        extern "sysv64" fn $f(id: Id $(, $a: $t)*) {
            canvas(id, |$c| $b);
        }
    )* };
}
ctx! {
    cx_save(c) { c.save() }
    cx_restore(c) { c.restore() }
    cx_concat(c, t: Aff) { c.st.ctm = t.then(c.st.ctm) }
    cx_move_ctm(c, x: f64, y: f64) { c.st.ctm = af_make_move(x, y).then(c.st.ctm) }
    cx_scale(c, x: f64, y: f64) { c.st.ctm = af_make_scale(x, y).then(c.st.ctm) }
    cx_rot(c, r: f64) { c.st.ctm = af_make_rot(r).then(c.st.ctm) }
    cx_begin(c) { c.path.clear() }
    cx_close(c) { c.path.push(Seg::Close) }
    cx_move(c, x: f64, y: f64) { c.push(Seg::Move(Point { x, y })) }
    cx_line(c, x: f64, y: f64) { c.push(Seg::Line(Point { x, y })) }
    cx_curve(c, ax: f64, ay: f64, bx: f64, by: f64, x: f64, y: f64) {
        c.push(Seg::Curve(Point { x: ax, y: ay }, Point { x: bx, y: by }, Point { x, y }))
    }
    cx_rect(c, r: Rect) {
        let mut v = Vec::new();
        rect_segs(r, &mut v);
        v.into_iter().for_each(|s| c.push(s))
    }
    cx_ellipse(c, r: Rect) {
        let mut v = Vec::new();
        oval_segs(r, &mut v);
        v.into_iter().for_each(|s| c.push(s))
    }
    cx_arc(c, x: f64, y: f64, r: f64, a0: f64, a1: f64, cw: i32) {
        let mut v = Vec::new();
        arc_segs(Point { x, y }, r, a0, a1, cw != 0, !c.path.is_empty(), &mut v);
        v.into_iter().for_each(|s| c.push(s))
    }
    cx_fill_path(c) { let v = c.take_path(); c.fill_segs(&v, false) }
    cx_eofill_path(c) { let v = c.take_path(); c.fill_segs(&v, true) }
    cx_stroke_path(c) { let v = c.take_path(); let w = c.st.width; c.stroke_segs(&v, w) }
    cx_draw_path(c, mode: i32) {
        let v = c.take_path();
        if matches!(mode, 0 | 1 | 3 | 4) {
            c.fill_segs(&v, mode == 1 || mode == 4);
        }
        if mode >= 2 {
            let w = c.st.width;
            c.stroke_segs(&v, w);
        }
    }
    cx_clip(c) { let v = c.take_path(); c.clip(&v, false) }
    cx_eoclip(c) { let v = c.take_path(); c.clip(&v, true) }
    cx_clip_rect(c, r: Rect) {
        let mut v = Vec::new();
        rect_segs(r, &mut v);
        let v = c.user(&v);
        c.path.clear();
        c.clip(&v, false)
    }
    cx_fill_rect(c, r: Rect) { c.fill_ops(&[PathOp::Rect(r)]) }
    cx_stroke_rect(c, r: Rect) { let w = c.st.width; c.stroke_ops(&[PathOp::Rect(r)], w) }
    cx_stroke_rect_w(c, r: Rect, w: f64) { c.stroke_ops(&[PathOp::Rect(r)], w) }
    cx_fill_ellipse(c, r: Rect) { c.fill_ops(&[PathOp::Oval(r)]) }
    cx_stroke_ellipse(c, r: Rect) { let w = c.st.width; c.stroke_ops(&[PathOp::Oval(r)], w) }
    cx_set_width(c, w: f64) { c.st.width = w }
    cx_set_cap(c, n: i32) { c.st.cap = n }
    cx_set_join(c, n: i32) { c.st.join = n }
    cx_set_miter(c, n: f64) { c.st.miter = n }
    cx_set_alpha(c, a: f64) { c.st.alpha = a }
    cx_set_aa(c, b: u64) { c.st.aa = b & 0xFF != 0 }
    cx_fill_gray(c, g: f64, a: f64) { c.st.fill = [g, g, g, a] }
    cx_stroke_gray(c, g: f64, a: f64) { c.st.stroke = [g, g, g, a] }
    cx_fill_rgb(c, r: f64, g: f64, b: f64, a: f64) { c.st.fill = [r, g, b, a] }
    cx_stroke_rgb(c, r: f64, g: f64, b: f64, a: f64) { c.st.stroke = [r, g, b, a] }
}
extern "sysv64" fn cx_nothing(_c: Id, _a: usize, _b: usize) {}

// ---------------------------------------------------------------- glyphs
//
// A glyph is the UTF-16 unit it stands for; a CGFont is the NSFont it was made from.

/// Font and text matrix of the contexts that draw glyphs.
static GLYPHS: Mutex<Option<HashMap<Id, (FontSpec, Aff)>>> = Mutex::new(None);
fn glyph_state<R>(id: Id, f: impl FnOnce(&mut (FontSpec, Aff)) -> R) -> R {
    f(GLYPHS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).entry(id).or_insert((FontSpec::default(), IDENT)))
}
extern "sysv64" fn cx_set_font(id: Id, font: Id) {
    let s = font_spec(font);
    glyph_state(id, |g| g.0 = FontSpec { size: g.0.size, ..s });
}
extern "sysv64" fn cx_set_font_size(id: Id, size: f64) {
    glyph_state(id, |g| g.0.size = size);
}
extern "sysv64" fn cx_set_text_matrix(id: Id, m: Aff) {
    glyph_state(id, |g| g.1 = m);
}
extern "sysv64" fn cx_text_matrix(id: Id) -> Aff {
    glyph_state(id, |g| g.1)
}
extern "sysv64" fn cx_show_glyphs(id: Id, glyphs: *const u16, at: *const Point, n: usize) {
    if glyphs.is_null() || at.is_null() || n == 0 || n > 100_000 {
        return;
    }
    // SAFETY: two arrays of `n` entries from the guest.
    let (t, p) = unsafe { (std::slice::from_raw_parts(glyphs, n), std::slice::from_raw_parts(at, n)) };
    let (f, m) = glyph_state(id, |g| *g);
    canvas(id, |g| {
        let c = g.st.fill;
        let c = if c[3] < 1.0 { [0, 1, 2, 3].map(|i| if i < 3 { c[i] * c[3] + 1.0 - c[3] } else { 1.0 }) } else { c };
        g.clip_gdi(true);
        // SAFETY: text drawing into the DC of this canvas; font and alignment restored afterwards.
        unsafe {
            let hdc = g.hdc as HDC;
            let of = SelectObject(hdc, win::font(f.size, f.bold, f.mono, g.scale()) as HGDIOBJ);
            SetBkMode(hdc, 1);
            SetTextColor(hdc, win::rgb(c));
            let oa = SetTextAlign(hdc, 24); // TA_BASELINE
            for (ch, q) in t.iter().zip(p) {
                let d = g.st.ctm.pt(Point { x: q.x + m.tx, y: q.y + m.ty });
                ExtTextOutW(hdc, d.x.round() as i32, d.y.round() as i32, 0, std::ptr::null(), ch, 1, std::ptr::null());
            }
            SetTextAlign(hdc, oa);
            SelectObject(hdc, of);
        }
        g.clip_gdi(false);
    });
}
extern "sysv64" fn cx_to_device(id: Id, p: Point) -> Point {
    canvas(id, |c| c.st.ctm.pt(p)).unwrap_or(p)
}
extern "sysv64" fn cx_to_user(id: Id, p: Point) -> Point {
    canvas(id, |c| c.st.ctm.inverse().pt(p)).unwrap_or(p)
}
extern "sysv64" fn ct_graphics_font(font: Id, _attrs: usize) -> Id {
    retain(font)
}
extern "sysv64" fn ct_with_graphics_font(font: Id, _matrix: usize, _attrs: usize, size: f64) -> Id {
    let s = font_spec(font);
    retain(new_font_ar(FontSpec { size: if size > 0.0 { size } else { 12.0 }, ..s }))
}
extern "sysv64" fn ct_glyphs(_font: Id, chars: *const u16, glyphs: *mut u16, n: usize) -> u8 {
    if chars.is_null() || glyphs.is_null() {
        return 0;
    }
    // SAFETY: two arrays of `n` entries from the guest.
    unsafe { std::ptr::copy(chars, glyphs, n) };
    1
}
extern "sysv64" fn ct_advances(font: Id, _orientation: u32, glyphs: *const u16, out: *mut Size, n: usize) -> f64 {
    if glyphs.is_null() {
        return 0.0;
    }
    // SAFETY: `n` glyphs from the guest, and room for as many sizes if asked for.
    let t = unsafe { std::slice::from_raw_parts(glyphs, n) };
    let mut w = Vec::new();
    extra::textkit::advances(t, font_spec(font), &mut w);
    for (i, a) in w.iter().enumerate() {
        if !out.is_null() {
            // SAFETY: as above.
            unsafe { out.add(i).write_unaligned(Size { w: *a as f64, h: 0.0 }) };
        }
    }
    w.iter().map(|a| *a as f64).sum()
}
extern "sysv64" fn ct_traits(_font: Id) -> Id {
    retain(foundation::new_dict(&[]))
}
extern "sysv64" fn cx_set_fill(id: Id, col: Id) {
    let k = color_of(col).unwrap_or([0.0; 4]);
    canvas(id, |c| c.st.fill = k);
}
extern "sysv64" fn cx_set_stroke(id: Id, col: Id) {
    let k = color_of(col).unwrap_or([0.0; 4]);
    canvas(id, |c| c.st.stroke = k);
}
extern "sysv64" fn cx_clear_rect(id: Id, r: Rect) {
    canvas(id, |c| {
        let p = c.px_rect(r);
        // a view is never transparent: clearing shows white there
        let paint = ts::Paint { shader: ts::Shader::SolidColor(if c.own { ts::Color::TRANSPARENT } else { ts::Color::WHITE }), blend_mode: ts::BlendMode::Source, ..Default::default() };
        if let Some(r) = ts::Rect::from_ltrb(p.left as f32, p.top as f32, p.right as f32, p.bottom as f32) {
            c.draw(|px, m| px.fill_rect(r, &paint, ts::Transform::identity(), m));
        }
    });
}
fn guest_slice<'a, T>(p: *const T, n: u64) -> &'a [T] {
    if p.is_null() || n == 0 || n > 10_000_000 {
        return &[];
    }
    // SAFETY: guest array of n elements.
    unsafe { std::slice::from_raw_parts(p, n as usize) }
}
extern "sysv64" fn cx_add_lines(id: Id, p: *const Point, n: u64) {
    let v = guest_slice(p, n);
    canvas(id, |c| v.iter().enumerate().for_each(|(i, &p)| c.push(if i == 0 { Seg::Move(p) } else { Seg::Line(p) })));
}
extern "sysv64" fn cx_segments(id: Id, p: *const Point, n: u64) {
    let v = guest_slice(p, n);
    canvas(id, |c| {
        let s: Vec<Seg> = v.iter().enumerate().map(|(i, &p)| if i % 2 == 0 { Seg::Move(p) } else { Seg::Line(p) }).collect();
        let s = c.user(&s);
        c.path.clear();
        let w = c.st.width;
        c.stroke_segs(&s, w);
    });
}
extern "sysv64" fn cx_fill_rects(id: Id, p: *const Rect, n: u64) {
    let v: Vec<PathOp> = guest_slice(p, n).iter().map(|&r| PathOp::Rect(r)).collect();
    canvas(id, |c| c.fill_ops(&v));
}
extern "sysv64" fn cx_add_rects(id: Id, p: *const Rect, n: u64) {
    for &r in guest_slice(p, n) {
        cx_rect(id, r);
    }
}
extern "sysv64" fn cx_clip_rects(id: Id, p: *const Rect, n: u64) {
    let v: Vec<PathOp> = guest_slice(p, n).iter().map(|&r| PathOp::Rect(r)).collect();
    canvas(id, |c| {
        let s = c.user(&segs(&v));
        c.clip(&s, false)
    });
}
extern "sysv64" fn cx_quad(id: Id, cx: f64, cy: f64, x: f64, y: f64) {
    canvas(id, |c| {
        let t = c.st.ctm;
        let (q, e) = (t.pt(Point { x: cx, y: cy }), t.pt(Point { x, y }));
        let s = last_point(&c.path).unwrap_or(q);
        c.path.push(quad(s, q, e));
    });
}
fn quad(s: Point, q: Point, e: Point) -> Seg {
    let k = |a: f64, b: f64| a + (b - a) * 2.0 / 3.0;
    Seg::Curve(Point { x: k(s.x, q.x), y: k(s.y, q.y) }, Point { x: k(e.x, q.x), y: k(e.y, q.y) }, e)
}
extern "sysv64" fn cx_arc_to(id: Id, x1: f64, y1: f64, x2: f64, y2: f64, r: f64) {
    canvas(id, |c| {
        let inv = c.st.ctm.inverse();
        let Some(cur) = last_point(&c.path).map(|p| inv.pt(p)) else { return };
        let mut v = Vec::new();
        arc_to(cur, Point { x: x1, y: y1 }, Point { x: x2, y: y2 }, r, &mut v);
        v.into_iter().for_each(|s| c.push(s))
    });
}
extern "sysv64" fn cx_add_path(id: Id, p: Id) {
    let v = segs(&path_ops(p).0);
    canvas(id, |c| v.into_iter().for_each(|s| c.push(s)));
}
extern "sysv64" fn cx_set_dash(id: Id, phase: f64, p: *const f64, n: u64) {
    let v = guest_slice(p, n).to_vec();
    canvas(id, |c| {
        c.st.phase = phase;
        c.st.dash = if v.iter().all(|&x| x <= 0.0) { Vec::new() } else { v };
    });
}
extern "sysv64" fn cx_ctm(id: Id) -> Aff {
    canvas(id, |c| c.st.ctm).unwrap_or(IDENT)
}
extern "sysv64" fn cx_clip_box(id: Id) -> Rect {
    canvas(id, |c| {
        let full = RECT { left: 0, top: 0, right: c.w as i32, bottom: c.h as i32 };
        let r = c.st.clip_box.unwrap_or(full);
        c.st.ctm.inverse().rect(Rect { x: r.left as f64, y: r.top as f64, w: (r.right - r.left).max(0) as f64, h: (r.bottom - r.top).max(0) as f64 })
    })
    .unwrap_or_default()
}
extern "sysv64" fn cx_path_empty(id: Id) -> u8 {
    canvas(id, |c| c.path.is_empty()).unwrap_or(true) as u8
}
extern "sysv64" fn cx_path_point(id: Id) -> Point {
    canvas(id, |c| last_point(&c.path).map(|p| c.st.ctm.inverse().pt(p))).flatten().unwrap_or_default()
}
extern "sysv64" fn cx_path_copy(id: Id) -> Id {
    let v = canvas(id, |c| {
        let t = c.st.ctm.inverse();
        c.path.iter().map(|&s| to_op(mapped(s, t))).collect::<Vec<_>>()
    });
    path_obj(v.unwrap_or_default())
}

// ---------------------------------------------------------------- bitmap contexts and images

extern "sysv64" fn bm_create(_data: usize, w: u64, h: u64, _bpc: u64, _bpr: u64, _space: Id, _info: u32) -> Id {
    // the origin is at the bottom left
    match new_canvas(w.min(20_000) as i32, h.min(20_000) as i32, Aff { d: -1.0, ty: h as f64, ..IDENT }, true) {
        Some(c) => add_canvas(c),
        None => 0,
    }
}
extern "sysv64" fn bm_w(id: Id) -> u64 {
    canvas(id, |c| c.w as u64).unwrap_or(0)
}
extern "sysv64" fn bm_h(id: Id) -> u64 {
    canvas(id, |c| c.h as u64).unwrap_or(0)
}
extern "sysv64" fn bm_data(id: Id) -> usize {
    canvas(id, |c| c.bits).unwrap_or(0)
}
extern "sysv64" fn bm_bpr(id: Id) -> u64 {
    canvas(id, |c| c.w as u64 * 4).unwrap_or(0)
}
extern "sysv64" fn bm_image(id: Id) -> Id {
    let b = canvas(id, |c| {
        // SAFETY: our own DIB section.
        let px = unsafe {
            GdiFlush();
            std::slice::from_raw_parts(c.bits as *const u8, c.w as usize * c.h as usize * 4)
        };
        Bitmap { w: c.w as usize, h: c.h as usize, scale: 1.0, bgra: px.to_vec(), gray: false }
    });
    b.map_or(0, new_image)
}
/// A CGImage (+1).
pub fn new_image(b: Bitmap) -> Id {
    let o = create_instance(host_class("CGImage"), 0);
    set_any(o, b);
    o
}
pub fn image_bitmap(o: Id) -> Option<Bitmap> {
    any(o, |b: &mut Bitmap| b.clone())
}
extern "sysv64" fn img_w(o: Id) -> u64 {
    any(o, |b: &mut Bitmap| b.w as u64).unwrap_or(0)
}
extern "sysv64" fn img_h(o: Id) -> u64 {
    any(o, |b: &mut Bitmap| b.h as u64).unwrap_or(0)
}
extern "sysv64" fn img_crop(o: Id, r: Rect) -> Id {
    let n = any(o, |b: &mut Bitmap| {
        let r = r_integral(r_intersection(r, Rect { x: 0.0, y: 0.0, w: b.w as f64, h: b.h as f64 }));
        if is_null(r) || r.w < 1.0 || r.h < 1.0 {
            return None;
        }
        let (x, y, w, h) = (r.x as usize, r.y as usize, r.w as usize, r.h as usize);
        let bgra = (y..y + h).flat_map(|l| b.bgra[(l * b.w + x) * 4..(l * b.w + x + w) * 4].to_vec()).collect();
        Some(Bitmap { w, h, scale: b.scale, bgra, gray: b.gray })
    })
    .flatten();
    n.map_or(0, new_image)
}
extern "sysv64" fn cx_draw_image(id: Id, r: Rect, img: Id) {
    let Some(b) = image_bitmap(img) else { return };
    canvas(id, |c| c.image(r, &b));
}

// ---------------------------------------------------------------- colours and gradients

extern "sysv64" fn zero() -> usize {
    0
}
extern "sysv64" fn space() -> Id {
    create_instance(host_class("CGColorSpace"), 0)
}
extern "sysv64" fn space_n(_s: Id) -> u64 {
    3
}
extern "sysv64" fn space_model(_s: Id) -> i32 {
    1
}
extern "sysv64" fn col_create(_space: Id, p: *const f64) -> Id {
    match guest_slice(p, 4) {
        [r, g, b, a] => retain(new_color_ar([*r, *g, *b, *a])),
        _ => 0,
    }
}
extern "sysv64" fn col_rgb(r: f64, g: f64, b: f64, a: f64) -> Id {
    retain(new_color_ar([r, g, b, a]))
}
extern "sysv64" fn col_gray(g: f64, a: f64) -> Id {
    retain(new_color_ar([g, g, g, a]))
}
extern "sysv64" fn col_copy_alpha(c: Id, a: f64) -> Id {
    let k = color_of(c).unwrap_or([0.0; 4]);
    retain(new_color_ar([k[0], k[1], k[2], a]))
}
extern "sysv64" fn col_alpha(c: Id) -> f64 {
    color_of(c).map_or(0.0, |k| k[3])
}
extern "sysv64" fn col_n(_c: Id) -> u64 {
    4
}
extern "sysv64" fn col_parts(c: Id) -> *const f64 {
    static SEEN: Mutex<Option<HashMap<[u64; 4], usize>>> = Mutex::new(None);
    let k = color_of(c).unwrap_or([0.0; 4]);
    let mut g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let p = *g.get_or_insert_with(HashMap::new).entry(k.map(f64::to_bits)).or_insert_with(|| Box::leak(Box::new(k)).as_ptr() as usize);
    p as *const f64
}
extern "sysv64" fn col_space(_c: Id) -> Id {
    ar(space())
}
extern "sysv64" fn col_equal(a: Id, b: Id) -> u8 {
    (a == b || a != 0 && b != 0 && color_of(a) == color_of(b)) as u8
}
extern "sysv64" fn col_const(name: Id) -> Id {
    new_color_ar(match nsstr(name).as_str() {
        "kCGColorWhite" => [1.0; 4],
        "kCGColorClear" => [0.0; 4],
        _ => [0.0, 0.0, 0.0, 1.0],
    })
}

type Stops = Vec<(f64, [f64; 4])>;
fn new_gradient(s: Stops) -> Id {
    let o = create_instance(host_class("CGGradient"), 0);
    set_any(o, s);
    o
}
fn spread(n: usize, loc: *const f64) -> Vec<f64> {
    if loc.is_null() {
        (0..n).map(|i| i as f64 / (n.max(2) - 1) as f64).collect()
    } else {
        guest_slice(loc, n as u64).to_vec()
    }
}
extern "sysv64" fn gr_colors(_space: Id, colors: Id, loc: *const f64) -> Id {
    let c: Vec<[f64; 4]> = foundation::array_items(colors).into_iter().map(|c| color_of(c).unwrap_or([0.0; 4])).collect();
    new_gradient(spread(c.len(), loc).into_iter().zip(c).collect())
}
extern "sysv64" fn gr_parts(_space: Id, p: *const f64, loc: *const f64, n: u64) -> Id {
    let c: Vec<[f64; 4]> = guest_slice(p, n * 4).as_chunks::<4>().0.to_vec();
    new_gradient(spread(c.len(), loc).into_iter().zip(c).collect())
}
fn stops(g: Id, alpha: f64) -> Vec<ts::GradientStop> {
    let mut s = any(g, |s: &mut Stops| s.clone()).unwrap_or_default();
    s.sort_by(|a, b| a.0.total_cmp(&b.0));
    s.into_iter().map(|(p, c)| ts::GradientStop::new(p.clamp(0.0, 1.0) as f32, skia_color(c, alpha))).collect()
}
fn tp(p: Point) -> ts::Point {
    ts::Point::from_xy(p.x as f32, p.y as f32)
}
extern "sysv64" fn cx_linear(id: Id, g: Id, a: Point, b: Point, opts: u32) {
    let alpha = canvas(id, |c| c.st.alpha).unwrap_or(1.0);
    let s = stops(g, alpha);
    canvas(id, |c| {
        let (p, q) = (c.st.ctm.pt(a), c.st.ctm.pt(b));
        let Some(sh) = ts::LinearGradient::new(tp(p), tp(q), s, ts::SpreadMode::Pad, ts::Transform::identity()) else { return };
        c.save();
        let (dx, dy) = (q.x - p.x, q.y - p.y);
        let l = dx.hypot(dy);
        // without the "extend" options only the strip between both ends is painted
        if opts & 3 != 3 && l > 0.0 {
            let (far, nx, ny) = (30_000.0, -dy / l, dx / l);
            let at = |m: Point, along: f64, side: f64| Point { x: m.x + dx / l * along + nx * side, y: m.y + dy / l * along + ny * side };
            let (s0, s1) = (if opts & 1 != 0 { -far } else { 0.0 }, if opts & 2 != 0 { far } else { 0.0 });
            c.clip(&[Seg::Move(at(p, s0, far)), Seg::Line(at(q, s1, far)), Seg::Line(at(q, s1, -far)), Seg::Line(at(p, s0, -far)), Seg::Close], false);
        }
        c.fill_shader(sh);
        c.restore();
    });
}
extern "sysv64" fn cx_radial(id: Id, g: Id, a: Point, _r0: f64, b: Point, r1: f64, opts: u32) {
    let alpha = canvas(id, |c| c.st.alpha).unwrap_or(1.0);
    let s = stops(g, alpha);
    canvas(id, |c| {
        let (p, q, r) = (c.st.ctm.pt(a), c.st.ctm.pt(b), r1 * c.st.ctm.scale());
        let Some(sh) = ts::RadialGradient::new(tp(p), tp(q), r as f32, s, ts::SpreadMode::Pad, ts::Transform::identity()) else { return };
        c.save();
        if opts & 2 == 0 {
            let mut v = Vec::new();
            oval_segs(Rect { x: q.x - r, y: q.y - r, w: 2.0 * r, h: 2.0 * r }, &mut v);
            c.clip(&v, false);
        }
        c.fill_shader(sh);
        c.restore();
    });
}

// ---------------------------------------------------------------- CGPath

/// A path object (+1).
fn path_obj(ops: Vec<PathOp>) -> Id {
    let o = create_instance(host_class("CGPath"), 0);
    rt(|r| r.payload.insert(o, Payload::Path(Box::new(PathData { ops, width: 1.0 }))));
    o
}
fn path_add(p: Id, m: *const Aff, v: Vec<Seg>) {
    // SAFETY: optional guest transform.
    let t = if m.is_null() { IDENT } else { unsafe { m.read_unaligned() } };
    for s in v {
        path_push(p, to_op(mapped(s, t)));
    }
}
/// For Machdock's SwiftUI: 0 move | 1 line | 2 curve | 3 close, each with its points.
pub fn ops_of(n: &[f64]) -> Vec<PathOp> {
    let (mut v, mut i) = (Vec::new(), 0);
    let p = |i: usize| Point { x: n.get(i).copied().unwrap_or(0.0), y: n.get(i + 1).copied().unwrap_or(0.0) };
    while i < n.len() {
        match n[i] as i32 {
            0 => v.push(PathOp::Move(p(i + 1))),
            1 => v.push(PathOp::Line(p(i + 1))),
            2 => v.push(PathOp::Curve(p(i + 1), p(i + 3), p(i + 5))),
            _ => v.push(PathOp::Close),
        }
        i += match n[i] as i32 { 0 | 1 => 3, 2 => 7, _ => 1 };
    }
    v
}
pub fn numbers_of(ops: &[PathOp]) -> Vec<f64> {
    let mut v = Vec::new();
    for s in segs(ops) {
        match s {
            Seg::Move(p) => v.extend([0.0, p.x, p.y]),
            Seg::Line(p) => v.extend([1.0, p.x, p.y]),
            Seg::Curve(a, b, p) => v.extend([2.0, a.x, a.y, b.x, b.y, p.x, p.y]),
            Seg::Close => v.push(3.0),
        }
    }
    v
}
pub fn new_path(ops: Vec<PathOp>) -> Id {
    path_obj(ops)
}
extern "sysv64" fn pa_new() -> Id {
    path_obj(Vec::new())
}
extern "sysv64" fn pa_copy(p: Id) -> Id {
    path_obj(path_ops(p).0)
}
extern "sysv64" fn pa_copy_t(p: Id, m: *const Aff) -> Id {
    let o = pa_new();
    path_add(o, m, segs(&path_ops(p).0));
    o
}
extern "sysv64" fn pa_with_rect(r: Rect, m: *const Aff) -> Id {
    let o = pa_new();
    path_add(o, m, segs(&[PathOp::Rect(r)]));
    o
}
extern "sysv64" fn pa_with_oval(r: Rect, m: *const Aff) -> Id {
    let o = pa_new();
    path_add(o, m, segs(&[PathOp::Oval(r)]));
    o
}
extern "sysv64" fn pa_with_round(r: Rect, rx: f64, ry: f64, m: *const Aff) -> Id {
    let o = pa_new();
    path_add(o, m, segs(&[PathOp::Round(r, rx, ry)]));
    o
}
extern "sysv64" fn pa_move(p: Id, m: *const Aff, x: f64, y: f64) {
    path_add(p, m, vec![Seg::Move(Point { x, y })])
}
extern "sysv64" fn pa_line(p: Id, m: *const Aff, x: f64, y: f64) {
    path_add(p, m, vec![Seg::Line(Point { x, y })])
}
extern "sysv64" fn pa_curve(p: Id, m: *const Aff, ax: f64, ay: f64, bx: f64, by: f64, x: f64, y: f64) {
    path_add(p, m, vec![Seg::Curve(Point { x: ax, y: ay }, Point { x: bx, y: by }, Point { x, y })])
}
extern "sysv64" fn pa_quad(p: Id, m: *const Aff, cx: f64, cy: f64, x: f64, y: f64) {
    // SAFETY: optional guest transform.
    let t = if m.is_null() { IDENT } else { unsafe { m.read_unaligned() } };
    let (q, e) = (t.pt(Point { x: cx, y: cy }), t.pt(Point { x, y }));
    let s = last_point(&segs(&path_ops(p).0)).unwrap_or(q);
    path_push(p, to_op(quad(s, q, e)));
}
extern "sysv64" fn pa_arc(p: Id, m: *const Aff, x: f64, y: f64, r: f64, a0: f64, a1: f64, cw: u64) {
    let mut v = Vec::new();
    arc_segs(Point { x, y }, r, a0, a1, cw & 0xFF != 0, !path_ops(p).0.is_empty(), &mut v);
    path_add(p, m, v)
}
extern "sysv64" fn pa_rel_arc(p: Id, m: *const Aff, x: f64, y: f64, r: f64, a0: f64, d: f64) {
    let mut v = Vec::new();
    arc_segs(Point { x, y }, r, a0, a0 + d, d < 0.0, !path_ops(p).0.is_empty(), &mut v);
    path_add(p, m, v)
}
extern "sysv64" fn pa_arc_to(p: Id, m: *const Aff, x1: f64, y1: f64, x2: f64, y2: f64, r: f64) {
    let Some(cur) = last_point(&segs(&path_ops(p).0)) else { return };
    let mut v = Vec::new();
    arc_to(cur, Point { x: x1, y: y1 }, Point { x: x2, y: y2 }, r, &mut v);
    path_add(p, m, v)
}
extern "sysv64" fn pa_rect(p: Id, m: *const Aff, r: Rect) {
    path_add(p, m, segs(&[PathOp::Rect(r)]))
}
extern "sysv64" fn pa_rects(p: Id, m: *const Aff, r: *const Rect, n: u64) {
    for &r in guest_slice(r, n) {
        pa_rect(p, m, r);
    }
}
extern "sysv64" fn pa_oval(p: Id, m: *const Aff, r: Rect) {
    path_add(p, m, segs(&[PathOp::Oval(r)]))
}
extern "sysv64" fn pa_round(p: Id, m: *const Aff, r: Rect, rx: f64, ry: f64) {
    path_add(p, m, segs(&[PathOp::Round(r, rx, ry)]))
}
extern "sysv64" fn pa_lines(p: Id, m: *const Aff, v: *const Point, n: u64) {
    let v = guest_slice(v, n).iter().enumerate().map(|(i, &p)| if i == 0 { Seg::Move(p) } else { Seg::Line(p) }).collect();
    path_add(p, m, v)
}
extern "sysv64" fn pa_add(p: Id, m: *const Aff, q: Id) {
    path_add(p, m, segs(&path_ops(q).0))
}
extern "sysv64" fn pa_close(p: Id) {
    path_push(p, PathOp::Close)
}
extern "sysv64" fn pa_empty(p: Id) -> u8 {
    path_ops(p).0.is_empty() as u8
}
extern "sysv64" fn pa_point(p: Id) -> Point {
    last_point(&segs(&path_ops(p).0)).unwrap_or_default()
}
pub fn path_bounds(p: Id) -> Rect {
    match skia_path(&segs(&path_ops(p).0)).and_then(|p| p.compute_tight_bounds()) {
        Some(b) => Rect { x: b.x() as f64, y: b.y() as f64, w: b.width() as f64, h: b.height() as f64 },
        None => RECT_NULL,
    }
}
extern "sysv64" fn pa_bounds(p: Id) -> Rect {
    path_bounds(p)
}
extern "sysv64" fn pa_contains(p: Id, m: *const Aff, at: Point, eo: u64) -> u8 {
    // SAFETY: optional guest transform.
    let t = if m.is_null() { IDENT } else { unsafe { m.read_unaligned() } };
    contains(&segs(&path_ops(p).0), t.pt(at), eo & 0xFF != 0) as u8
}
/// Point in path (curves in 16 steps).
pub fn contains(v: &[Seg], at: Point, even_odd: bool) -> bool {
    let mut lines: Vec<(Point, Point)> = Vec::new();
    let (mut start, mut cur) = (Point::default(), Point::default());
    for s in v {
        match *s {
            Seg::Move(p) => {
                lines.push((cur, start));
                (start, cur) = (p, p);
            }
            Seg::Line(p) => {
                lines.push((cur, p));
                cur = p;
            }
            Seg::Curve(a, b, e) => {
                let s0 = cur;
                for i in 1..=16 {
                    let t = i as f64 / 16.0;
                    let u = 1.0 - t;
                    let f = |p: f64, a: f64, b: f64, e: f64| u * u * u * p + 3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t * e;
                    let p = Point { x: f(s0.x, a.x, b.x, e.x), y: f(s0.y, a.y, b.y, e.y) };
                    lines.push((cur, p));
                    cur = p;
                }
            }
            Seg::Close => {
                lines.push((cur, start));
                cur = start;
            }
        }
    }
    lines.push((cur, start));
    let mut wind = 0i32;
    for (a, b) in lines {
        if (a.y <= at.y) != (b.y <= at.y) {
            let x = a.x + (at.y - a.y) / (b.y - a.y) * (b.x - a.x);
            if x > at.x {
                wind += if b.y > a.y { 1 } else { -1 };
            }
        }
    }
    if even_odd { wind % 2 != 0 } else { wind != 0 }
}

// ---------------------------------------------------------------- NSGraphicsContext

extern "sysv64" fn gc_current(_c: usize, _s: Sel) -> Id {
    match current() {
        0 => 0,
        id => gc_with(0, 0, id, 0),
    }
}
extern "sysv64" fn gc_with(_c: usize, _s: Sel, cg: Id, _flipped: u64) -> Id {
    let o = create_instance(host_class("NSGraphicsContext"), 0);
    put(o, "cg", cg);
    ar(o)
}
extern "sysv64" fn gc_cg(o: Id, _s: Sel) -> Id {
    get(o, "cg")
}
extern "sysv64" fn gc_flipped(o: Id, _s: Sel) -> i8 {
    canvas(get(o, "cg"), |c| c.flipped()).unwrap_or(false) as i8
}
extern "sysv64" fn gc_set_current(_c: usize, _s: Sel, o: Id) {
    let id = get(o, "cg");
    let mut g = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
    if g.len() > 64 {
        g.remove(1);
    }
    if id != 0 {
        g.push(id);
    }
}
extern "sysv64" fn gc_save(_c: usize, _s: Sel) {
    with_ctx(|c| c.save());
}
extern "sysv64" fn gc_restore(_c: usize, _s: Sel) {
    with_ctx(|c| c.restore());
}
extern "sysv64" fn gc_isave(o: Id, _s: Sel) {
    canvas(get(o, "cg"), |c| c.save());
}
extern "sysv64" fn gc_irestore(o: Id, _s: Sel) {
    canvas(get(o, "cg"), |c| c.restore());
}
extern "sysv64" fn gc_set_aa(o: Id, _s: Sel, b: u64) {
    canvas(get(o, "cg"), |c| c.st.aa = b & 0xFF != 0);
}
extern "sysv64" fn ignore(_o: Id, _s: Sel, _a: usize) {}
extern "sysv64" fn bp_curve(o: Id, _s: Sel, p: Point, a: Point, b: Point) {
    path_push(o, PathOp::Curve(a, b, p))
}
extern "sysv64" fn bp_arc(o: Id, _s: Sel, c: Point, r: f64, a0: f64, a1: f64, cw: u64) {
    let mut v = Vec::new();
    arc_segs(c, r, a0.to_radians(), a1.to_radians(), cw & 0xFF != 0, !path_ops(o).0.is_empty(), &mut v);
    v.into_iter().for_each(|s| path_push(o, to_op(s)));
}
extern "sysv64" fn bp_arc_ccw(o: Id, s: Sel, c: Point, r: f64, a0: f64, a1: f64) {
    bp_arc(o, s, c, r, a0, a1, 0)
}
extern "sysv64" fn bp_append_round(o: Id, _s: Sel, r: Rect, rx: f64, ry: f64) {
    path_push(o, PathOp::Round(r, rx, ry))
}
extern "sysv64" fn bp_append_path(o: Id, _s: Sel, p: Id) {
    path_ops(p).0.into_iter().for_each(|x| path_push(o, x));
}
extern "sysv64" fn bp_clip(o: Id, _s: Sel) {
    let v = segs(&path_ops(o).0);
    with_ctx(|c| {
        let v = c.user(&v);
        c.clip(&v, false)
    });
}
extern "sysv64" fn bp_bounds(o: Id, _s: Sel) -> Rect {
    path_bounds(o)
}
extern "sysv64" fn bp_contains(o: Id, _s: Sel, p: Point) -> i8 {
    contains(&segs(&path_ops(o).0), p, false) as i8
}
extern "sysv64" fn bp_is_empty(o: Id, _s: Sel) -> i8 {
    path_ops(o).0.is_empty() as i8
}
extern "sysv64" fn bp_clear(o: Id, _s: Sel) {
    rt(|r| {
        if let Some(Payload::Path(p)) = r.payload.get_mut(&o) {
            p.ops.clear();
        }
    });
}

// NSGradient --------------------------------------------------------

extern "sysv64" fn ng_two(o: Id, _s: Sel, a: Id, b: Id) -> Id {
    set_any(o, vec![(0.0, color_of(a).unwrap_or([0.0; 4])), (1.0, color_of(b).unwrap_or([0.0; 4]))]);
    o
}
extern "sysv64" fn ng_colors(o: Id, _s: Sel, a: Id) -> Id {
    let c: Vec<[f64; 4]> = foundation::array_items(a).into_iter().map(|c| color_of(c).unwrap_or([0.0; 4])).collect();
    let s: Stops = spread(c.len(), std::ptr::null()).into_iter().zip(c).collect();
    set_any(o, s);
    o
}
extern "sysv64" fn ng_draw_rect(o: Id, _s: Sel, r: Rect, angle: f64) {
    let id = current();
    let (s, c) = angle.to_radians().sin_cos();
    let m = Point { x: r.x + r.w / 2.0, y: r.y + r.h / 2.0 };
    let l = (r.w * c).abs() / 2.0 + (r.h * s).abs() / 2.0;
    cx_save(id);
    cx_clip_rect(id, r);
    cx_linear(id, o, Point { x: m.x - c * l, y: m.y - s * l }, Point { x: m.x + c * l, y: m.y + s * l }, 3);
    cx_restore(id);
}

pub fn function_symbol(name: &str) -> Option<usize> {
    macro_rules! t {
        ($($($n:literal)|+ => $f:expr),* $(,)?) => {
            match name { $($($n)|+ => Some(crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize)),)* _ => None }
        };
    }
    t! {
        "CGAffineTransformConcat" => af_concat, "CGAffineTransformInvert" => af_invert, "CGAffineTransformMake" => af_make,
        "CGAffineTransformMakeScale" => af_make_scale, "CGAffineTransformMakeTranslation" => af_make_move,
        "CGAffineTransformMakeRotation" => af_make_rot, "CGAffineTransformScale" => af_scale, "CGAffineTransformTranslate" => af_move,
        "CGAffineTransformRotate" => af_rot, "CGAffineTransformEqualToTransform" => af_equal, "CGAffineTransformIsIdentity" => af_is_ident,
        "CGPointApplyAffineTransform" => af_point, "CGSizeApplyAffineTransform" => af_size, "CGRectApplyAffineTransform" => af_rect,
        "CGRectStandardize" => r_std, "CGRectGetWidth" => r_w, "CGRectGetHeight" => r_h, "CGRectGetMinX" => r_minx, "CGRectGetMinY" => r_miny,
        "CGRectGetMidX" => r_midx, "CGRectGetMidY" => r_midy, "CGRectGetMaxX" => r_maxx, "CGRectGetMaxY" => r_maxy,
        "CGRectInset" | "NSInsetRect" => r_inset, "CGRectOffset" | "NSOffsetRect" => r_offset, "CGRectIntegral" | "NSIntegralRect" => r_integral,
        "CGRectUnion" | "NSUnionRect" => r_union, "CGRectIntersection" | "NSIntersectionRect" => r_intersection,
        "CGRectIntersectsRect" | "NSIntersectsRect" => r_intersects, "CGRectContainsPoint" => r_contains,
        "CGRectContainsRect" | "NSContainsRect" => r_contains_rect, "CGRectIsEmpty" | "NSIsEmptyRect" => r_is_empty, "CGRectIsNull" => r_is_null,
        "CGRectIsInfinite" => r_is_infinite, "CGRectEqualToRect" | "NSEqualRects" => r_equal, "CGPointEqualToPoint" | "NSEqualPoints" => p_equal,
        "CGSizeEqualToSize" | "NSEqualSizes" => s_equal, "CGRectDivide" => r_divide,
        "CGContextSaveGState" => cx_save, "CGContextRestoreGState" => cx_restore, "CGContextConcatCTM" => cx_concat,
        "CGContextTranslateCTM" => cx_move_ctm, "CGContextScaleCTM" => cx_scale, "CGContextRotateCTM" => cx_rot, "CGContextGetCTM" => cx_ctm,
        "CGContextBeginPath" => cx_begin, "CGContextClosePath" => cx_close, "CGContextMoveToPoint" => cx_move, "CGContextAddLineToPoint" => cx_line,
        "CGContextAddCurveToPoint" => cx_curve, "CGContextAddQuadCurveToPoint" => cx_quad, "CGContextAddRect" => cx_rect,
        "CGContextAddRects" => cx_add_rects, "CGContextAddEllipseInRect" => cx_ellipse, "CGContextAddArc" => cx_arc,
        "CGContextAddArcToPoint" => cx_arc_to, "CGContextAddLines" => cx_add_lines, "CGContextAddPath" => cx_add_path,
        "CGContextFillPath" => cx_fill_path, "CGContextEOFillPath" => cx_eofill_path, "CGContextStrokePath" => cx_stroke_path,
        "CGContextDrawPath" => cx_draw_path, "CGContextClip" => cx_clip, "CGContextEOClip" => cx_eoclip, "CGContextClipToRect" => cx_clip_rect,
        "CGContextClipToRects" => cx_clip_rects, "CGContextFillRect" => cx_fill_rect, "CGContextFillRects" => cx_fill_rects,
        "CGContextStrokeRect" => cx_stroke_rect, "CGContextStrokeRectWithWidth" => cx_stroke_rect_w, "CGContextFillEllipseInRect" => cx_fill_ellipse,
        "CGContextStrokeEllipseInRect" => cx_stroke_ellipse, "CGContextStrokeLineSegments" => cx_segments, "CGContextClearRect" => cx_clear_rect,
        "CGContextSetLineWidth" => cx_set_width, "CGContextSetLineCap" => cx_set_cap, "CGContextSetLineJoin" => cx_set_join,
        "CGContextSetMiterLimit" => cx_set_miter, "CGContextSetLineDash" => cx_set_dash, "CGContextSetAlpha" => cx_set_alpha,
        "CGContextSetShouldAntialias" | "CGContextSetAllowsAntialiasing" => cx_set_aa,
        "CGContextSetBlendMode" => cx_blend,
        "CGContextSetInterpolationQuality" | "CGContextSetShouldSmoothFonts" | "CGContextSetTextDrawingMode"
            | "CGContextFlush" | "CGContextSynchronize" | "CGContextSetShadow" | "CGContextSetShadowWithColor"
            | "CGContextSetTextPosition" | "CGContextBeginTransparencyLayer" | "CGContextEndTransparencyLayer" => cx_nothing,
        "CGContextSetTextMatrix" => cx_set_text_matrix, "CGContextGetTextMatrix" => cx_text_matrix, "CGContextSetFont" => cx_set_font,
        "CGContextSetFontSize" => cx_set_font_size, "CGContextShowGlyphsAtPositions" => cx_show_glyphs,
        "CGContextConvertPointToDeviceSpace" => cx_to_device, "CGContextConvertPointToUserSpace" => cx_to_user,
        "CTFontCopyGraphicsFont" => ct_graphics_font, "CTFontCreateWithGraphicsFont" => ct_with_graphics_font,
        "CTFontGetGlyphsForCharacters" => ct_glyphs, "CTFontGetAdvancesForGlyphs" => ct_advances, "CTFontCopyTraits" => ct_traits,
        "CGContextSetFillColorWithColor" => cx_set_fill, "CGContextSetStrokeColorWithColor" => cx_set_stroke,
        "CGContextSetGrayFillColor" => cx_fill_gray, "CGContextSetGrayStrokeColor" => cx_stroke_gray,
        "CGContextSetRGBFillColor" => cx_fill_rgb, "CGContextSetRGBStrokeColor" => cx_stroke_rgb,
        "CGContextGetClipBoundingBox" => cx_clip_box, "CGContextIsPathEmpty" => cx_path_empty, "CGContextGetPathCurrentPoint" => cx_path_point,
        "CGContextCopyPath" => cx_path_copy, "CGContextDrawLinearGradient" => cx_linear, "CGContextDrawRadialGradient" => cx_radial,
        "CGContextDrawImage" => cx_draw_image,
        "CGContextRelease" | "CGColorRelease" | "CGPathRelease" | "CGImageRelease" | "CGGradientRelease" | "CGColorSpaceRelease" => super::super::o_release,
        "CGContextRetain" | "CGColorRetain" | "CGPathRetain" | "CGImageRetain" | "CGGradientRetain" | "CGColorSpaceRetain" => super::super::o_retain,
        "CGBitmapContextCreate" => bm_create, "CGBitmapContextCreateImage" => bm_image, "CGBitmapContextGetWidth" => bm_w,
        "CGBitmapContextGetHeight" => bm_h, "CGBitmapContextGetData" => bm_data, "CGBitmapContextGetBytesPerRow" => bm_bpr,
        "CGImageGetWidth" => img_w, "CGImageGetHeight" => img_h, "CGImageCreateWithImageInRect" => img_crop,
        "CGColorSpaceCreateDeviceRGB" | "CGColorSpaceCreateDeviceGray" | "CGColorSpaceCreateWithName" => space,
        "CGColorSpaceGetNumberOfComponents" => space_n, "CGColorSpaceGetModel" => space_model,
        "CGColorSpaceGetBaseColorSpace" | "CGColorSpaceGetColorTableCount" => zero,
        "CGColorCreate" => col_create, "CGColorCreateGenericRGB" | "CGColorCreateSRGB" => col_rgb, "CGColorCreateGenericGray" => col_gray,
        "CGColorCreateCopyWithAlpha" => col_copy_alpha, "CGColorGetAlpha" => col_alpha, "CGColorGetNumberOfComponents" => col_n,
        "CGColorGetComponents" => col_parts, "CGColorGetColorSpace" => col_space, "CGColorEqualToColor" => col_equal, "CGColorGetConstantColor" => col_const,
        "CGGradientCreateWithColors" => gr_colors, "CGGradientCreateWithColorComponents" => gr_parts,
        "CGPathCreateMutable" => pa_new, "CGPathCreateMutableCopy" | "CGPathCreateCopy" => pa_copy,
        "CGPathCreateCopyByTransformingPath" | "CGPathCreateMutableCopyByTransformingPath" => pa_copy_t, "CGPathCreateWithRect" => pa_with_rect,
        "CGPathCreateWithEllipseInRect" => pa_with_oval, "CGPathCreateWithRoundedRect" => pa_with_round, "CGPathMoveToPoint" => pa_move,
        "CGPathAddLineToPoint" => pa_line, "CGPathAddCurveToPoint" => pa_curve, "CGPathAddQuadCurveToPoint" => pa_quad, "CGPathAddArc" => pa_arc,
        "CGPathAddRelativeArc" => pa_rel_arc, "CGPathAddArcToPoint" => pa_arc_to, "CGPathAddRect" => pa_rect, "CGPathAddRects" => pa_rects,
        "CGPathAddEllipseInRect" => pa_oval, "CGPathAddRoundedRect" => pa_round, "CGPathAddLines" => pa_lines, "CGPathAddPath" => pa_add,
        "CGPathCloseSubpath" => pa_close, "CGPathIsEmpty" => pa_empty, "CGPathGetCurrentPoint" => pa_point,
        "CGPathGetBoundingBox" | "CGPathGetPathBoundingBox" => pa_bounds, "CGPathContainsPoint" => pa_contains,
    }
}
pub fn data_symbol(name: &str) -> Option<usize> {
    match name {
        "CGAffineTransformIdentity" => Some(&raw const IDENTITY as usize),
        "CGRectNull" => Some(&raw const RECT_NULL as usize),
        "CGRectInfinite" => Some(&raw const RECT_INFINITE as usize),
        _ => None,
    }
}

pub fn extend(defs: &mut Vec<ClassDef>) {
    use super::more::add;
    for c in ["CGContext", "CGImage", "CGColorSpace", "CGGradient", "CGPath"] {
        add(defs, c, "NSObject", &[], &[]);
    }
    macro_rules! m { ($($s:literal => $f:expr),* $(,)?) => { &[$(($s, crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize))),*] }; }
    add(defs, "NSGraphicsContext", "NSObject", m! {
        "currentContext" => gc_current, "graphicsContextWithCGContext:flipped:" => gc_with, "graphicsContextWithGraphicsPort:flipped:" => gc_with,
        "setCurrentContext:" => gc_set_current, "saveGraphicsState" => gc_save, "restoreGraphicsState" => gc_restore,
    }, m! {
        "CGContext" => gc_cg, "graphicsPort" => gc_cg, "isFlipped" => gc_flipped, "saveGraphicsState" => gc_isave,
        "restoreGraphicsState" => gc_irestore, "setShouldAntialias:" => gc_set_aa, "setImageInterpolation:" => ignore,
        "setCompositingOperation:" => ignore, "flushGraphics" => ignore,
    });
    add(defs, "NSBezierPath", "NSObject", &[], m! {
        "curveToPoint:controlPoint1:controlPoint2:" => bp_curve,
        "appendBezierPathWithArcWithCenter:radius:startAngle:endAngle:clockwise:" => bp_arc,
        "appendBezierPathWithArcWithCenter:radius:startAngle:endAngle:" => bp_arc_ccw,
        "appendBezierPathWithRoundedRect:xRadius:yRadius:" => bp_append_round, "appendBezierPath:" => bp_append_path,
        "addClip" => bp_clip, "setClip" => bp_clip, "bounds" => bp_bounds, "containsPoint:" => bp_contains, "isEmpty" => bp_is_empty,
        "removeAllPoints" => bp_clear, "setLineCapStyle:" => ignore, "setLineJoinStyle:" => ignore, "setWindingRule:" => ignore,
    });
    add(defs, "NSGradient", "NSObject", &[], m! {
        "initWithStartingColor:endingColor:" => ng_two, "initWithColors:" => ng_colors, "drawInRect:angle:" => ng_draw_rect,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transforms_follow_quartz() {
        let t = af_make_scale(2.0, 3.0).then(af_make_move(10.0, 20.0));
        assert_eq!(t.pt(Point { x: 1.0, y: 1.0 }), Point { x: 12.0, y: 23.0 });
        let i = t.then(t.inverse());
        assert!((i.a - 1.0).abs() < 1e-12 && i.tx.abs() < 1e-12 && i.ty.abs() < 1e-12);
        // translate acts in the already scaled space
        assert_eq!(af_move(af_make_scale(2.0, 2.0), 5.0, 0.0).pt(Point::default()), Point { x: 10.0, y: 0.0 });
    }

    #[test]
    fn rectangles_and_paths() {
        let r = Rect { x: 10.0, y: 10.0, w: -4.0, h: 6.0 };
        assert_eq!((r_minx(r), r_maxx(r), r_midy(r)), (6.0, 10.0, 13.0));
        assert!(is_null(r_inset(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, 3.0, 0.0)));
        let v = segs(&[PathOp::Oval(Rect { x: 0.0, y: 0.0, w: 10.0, h: 10.0 })]);
        assert!(contains(&v, Point { x: 5.0, y: 5.0 }, false));
        assert!(!contains(&v, Point { x: 0.5, y: 0.5 }, false));
        let mut a = Vec::new();
        arc_segs(Point::default(), 1.0, 0.0, std::f64::consts::PI, false, false, &mut a);
        let e = last_point(&a).unwrap_or_default();
        assert!((e.x + 1.0).abs() < 1e-9 && e.y.abs() < 1e-9);
    }

    #[test]
    fn canvas_draws_with_clip_and_colour_order() {
        let mut c = new_canvas(20, 20, Aff { d: -1.0, ty: 20.0, ..IDENT }, true).expect("canvas");
        c.st.fill = [1.0, 0.0, 0.0, 1.0];
        let mut v = Vec::new();
        rect_segs(Rect { x: 0.0, y: 0.0, w: 10.0, h: 10.0 }, &mut v);
        let v = c.user(&v);
        c.clip(&v, false);
        c.fill_ops(&[PathOp::Rect(Rect { x: 0.0, y: 0.0, w: 20.0, h: 20.0 })]);
        // SAFETY: the canvas owns these 20*20 pixels.
        let px = unsafe { std::slice::from_raw_parts(c.bits as *const u8, 1600) };
        // bottom left in Quartz = last rows of the bitmap; BGRA order
        assert_eq!(&px[(19 * 20 + 1) * 4..][..4], &[0, 0, 255, 255]);
        assert_eq!(&px[4..8], &[0, 0, 0, 0]);
        drop_canvas(c);
    }
}
