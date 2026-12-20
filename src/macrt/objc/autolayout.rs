//! Auto Layout for views made by code: their constraints, stack views and grid views become
//! rules for the solver in `simplex.rs`; the result is written into the frames.
//!
//! Views of interface files keep the frames stored there and count as fixed.

use super::super::simplex::{REQUIRED, Rel, Solver};
use super::*;
use crate::macrt::objc::foundation::{array_items, nsstr};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

/// Arranged views of a stack.
#[derive(Clone)]
struct Stack {
    views: Vec<Id>,
    gaps: HashMap<Id, f64>,
    /// Views added to the trailing (3) or centre (2) gravity area.
    gravity: HashMap<Id, i64>,
    insets: [f64; 4],
    align: i64,
    spread: i64,
    hug: [f32; 2],
    keep_hidden: bool,
}
impl Default for Stack {
    fn default() -> Self {
        Stack { views: Vec::new(), gaps: HashMap::new(), gravity: HashMap::new(), insets: [0.0; 4], align: 0, spread: -1, hug: [250.0; 2], keep_hidden: false }
    }
}
#[derive(Clone, Default)]
struct Line {
    /// Placement inside the cell (0: inherited).
    place: i64,
    size: f64,
    pad: [f64; 2],
    hidden: bool,
}
#[derive(Clone, Default)]
struct Grid {
    rows: Vec<Vec<Id>>,
    row: Vec<Line>,
    col: Vec<Line>,
    gap: [f64; 2],
    place: [i64; 2],
    /// Placement of single cells: (row, column) → x, y.
    cells: HashMap<(usize, usize), [i64; 2]>,
}
#[derive(Default)]
struct Extra {
    /// Places itself by constraints (`translatesAutoresizingMaskIntoConstraints` = NO).
    auto_: bool,
    hug: Option<[f32; 2]>,
    keep: Option<[f32; 2]>,
    max_width: f64,
    stack: Option<Stack>,
    grid: Option<Grid>,
    guides: Vec<Id>,
    /// Size at the last `layout`.
    laid: Option<(f64, f64)>,
    needs_layout: bool,
    updated: bool,
}
thread_local! {
    static EXTRA: RefCell<HashMap<Id, Extra>> = RefCell::new(HashMap::new());
    static DIRTY: Cell<bool> = const { Cell::new(false) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
}
fn ex<R>(v: Id, f: impl FnOnce(&mut Extra) -> R) -> R {
    EXTRA.with_borrow_mut(|e| f(e.entry(v).or_default()))
}
fn peek<R: Default>(v: Id, f: impl FnOnce(&Extra) -> R) -> R {
    EXTRA.with_borrow(|e| e.get(&v).map(f).unwrap_or_default())
}
pub fn touch() {
    DIRTY.set(true);
}
pub fn is_auto(v: Id) -> bool {
    peek(v, |e| e.auto_)
}
/// The object is gone.
pub fn forget(o: Id) {
    let gone = EXTRA.try_with(|e| e.try_borrow_mut().ok().and_then(|mut e| e.remove(&o))).ok().flatten();
    for g in gone.map(|e| e.guides).unwrap_or_default() {
        release(g);
    }
    extra::drop_constraints(|a, b| a == o || b == o);
}
/// `v` leaves its superview: constraints between it and the outside go away.
pub fn removed(v: Id) {
    if EXTRA.with_borrow(|e| e.is_empty()) {
        return;
    }
    let mut all = HashSet::new();
    fn tree(v: Id, all: &mut HashSet<Id>) {
        if all.insert(v) {
            all.extend(peek(v, |e| e.guides.clone()));
            for s in vread(v, |d| d.subviews.clone()) {
                tree(s, all);
            }
        }
    }
    tree(v, &mut all);
    extra::drop_constraints(|a, b| b != 0 && all.contains(&a) != all.contains(&b));
    touch();
}

// ---------------------------------------------------------------- sizes

/// Frame minus alignment rectangle: left, top, right, bottom.
fn insets(v: Id) -> [f64; 4] {
    vread(v, |d| {
        if d.kind == Kind::Button && matches!(d.btn_type, 0 | 1 | 2 | 5 | 6 | 7) && d.bezel == 1 && d.bordered { [6.0, 4.0, 6.0, 7.0] }
        else if d.kind == Kind::PopUp { [2.0, 2.0, 2.0, 3.0] }
        else { [0.0; 4] }
    })
}
/// Size a view wants by itself; -1: none.
pub fn natural(v: Id) -> Size {
    let (kind, edit, font, text, f, multi, img) = vread(v, |d| Some((d.kind, is_edit(d), view_font(d), d.text.clone(), d.frame, more::wraps(d), d.image))).unwrap_or_default();
    let none = Size { w: -1.0, h: -1.0 };
    match kind {
        Kind::Button if vread(v, |d| d.btn_type) == 8 => Size { w: 38.0, h: 22.0 },
        Kind::Button | Kind::PopUp | Kind::Segmented => {
            let z = fit(v);
            let i = insets(v);
            let plain = kind == Kind::Button && !vread(v, |d| d.bordered);
            if plain {
                let t = if text.is_empty() { (0.0, 0.0) } else { win::measure(&text, font.size, font.bold, font.mono) };
                let p = if img != 0 { more::image_size(img) } else { Size::default() };
                let gap = if img != 0 && !text.is_empty() { 4.0 } else { 0.0 };
                return Size { w: t.0 + p.w + gap, h: t.1.max(p.h).max(1.0) };
            }
            Size { w: z.w - i[0] - i[2], h: z.h - i[1] - i[3] }
        }
        Kind::TextField if edit => Size { w: -1.0, h: (win::measure("X", font.size, false, font.mono).1 + 6.0).max(21.0) },
        Kind::TextField => {
            let z = win::measure(&text, font.size, font.bold, font.mono);
            let max = peek(v, |e| e.max_width);
            if max > 0.0 && multi && z.0 + 6.0 > max {
                let r = extra::wrapped_text(&text, font, max - 6.0);
                return Size { w: r.w.ceil() + 6.0, h: r.h.ceil().max(16.0) };
            }
            Size { w: z.0 + 6.0, h: (z.1 + 1.0).max(16.0) }
        }
        Kind::Image if img != 0 => more::image_size(img),
        Kind::Slider => if f.h > f.w { Size { w: 20.0, h: -1.0 } } else { Size { w: -1.0, h: 20.0 } },
        Kind::Stepper => Size { w: 15.0, h: 24.0 },
        Kind::Progress => if f.w > 0.0 && (f.w - f.h).abs() < 1.0 { Size { w: f.w, h: f.h } } else { Size { w: -1.0, h: 6.0 } },
        _ => none,
    }
}
fn fit(v: Id) -> Size {
    let f = vread(v, |d| d.frame);
    send0(v, sel!("sizeToFit"));
    let z = vread(v, |d| d.frame);
    vwrite(v, |d| d.frame = f);
    Size { w: z.w, h: z.h }
}
fn wanted(v: Id) -> Size {
    let s = sel!("intrinsicContentSize");
    if !guest_implements(v, s) {
        return natural(v);
    }
    let ir = resolve_send(v, s, class_of(v));
    // SAFETY: -intrinsicContentSize.
    let f: extern "sysv64" fn(Id, Sel) -> Size = unsafe { std::mem::transmute(ir.imp) };
    f(ir.recv, s)
}

// ---------------------------------------------------------------- rules

#[derive(Clone, Default)]
struct Ex {
    t: Vec<(usize, f64)>,
    c: f64,
}
impl Ex {
    fn num(c: f64) -> Ex {
        Ex { t: Vec::new(), c }
    }
    fn plus(&self, o: &Ex, k: f64) -> Ex {
        let mut r = self.clone();
        r.c += o.c * k;
        for &(v, a) in &o.t {
            match r.t.iter_mut().find(|x| x.0 == v) {
                Some(x) => x.1 += a * k,
                None => r.t.push((v, a * k)),
            }
        }
        r.t.retain(|x| x.1 != 0.0);
        r
    }
    fn add(&self, c: f64) -> Ex {
        Ex { t: self.t.clone(), c: self.c + c }
    }
}
/// Left, top, width, height from the top left corner of the root.
type Box4 = [Ex; 4];
const PRIO_BASE: f64 = 1.012;
fn weight(p: f32) -> f64 {
    if p >= 1000.0 { REQUIRED } else { PRIO_BASE.powf(p.max(0.0) as f64) }
}
struct Pass {
    s: Solver,
    root: Id,
    size: Box4,
    /// Frames (not alignment rectangles).
    boxes: HashMap<Id, Box4>,
    autos: Vec<Id>,
    /// Widths of texts with several lines after the first round.
    widths: HashMap<Id, f64>,
}
impl Pass {
    fn rule(&mut self, a: &Ex, rel: Rel, b: &Ex, p: f32) {
        let d = a.plus(b, -1.0);
        if d.t.is_empty() {
            return;
        }
        let w = weight(p);
        if !self.s.add(&d.t, d.c, rel, w) {
            self.s.add(&d.t, d.c, rel, PRIO_BASE.powf(999.0));
        }
    }
    fn value(&self, e: &Ex) -> f64 {
        e.c + e.t.iter().map(|(v, k)| self.s.value(*v) * k).sum::<f64>()
    }
    fn fresh(&mut self) -> Box4 {
        std::array::from_fn(|_| Ex { t: vec![(self.s.var(), 1.0)], c: 0.0 })
    }
    /// Frame of a view or layout guide below the root.
    fn boxed(&mut self, v: Id) -> Option<Box4> {
        if let Some(b) = self.boxes.get(&v) {
            return Some(b.clone());
        }
        if v == self.root {
            return Some(self.size.clone());
        }
        if !is_view(v) {
            let (owner, inset) = guide(v)?;
            let o = self.boxed(owner)?;
            let b = match inset {
                Some(i) => [o[0].add(i), o[1].add(i), o[2].add(-2.0 * i), o[3].add(-2.0 * i)],
                None => {
                    let b = self.fresh();
                    for i in [2, 3] {
                        self.rule(&b[i], Rel::Ge, &Ex::num(0.0), 1000.0);
                        self.rule(&b[i], Rel::Eq, &Ex::num(0.0), 1.0);
                    }
                    b
                }
            };
            self.boxes.insert(v, b.clone());
            return Some(b);
        }
        let p = vread(v, |d| d.superview);
        if p == 0 {
            return None;
        }
        let pb = self.boxed(p)?;
        let b = if is_auto(v) {
            self.autos.push(v);
            self.fresh()
        } else {
            let (f, m) = vread(v, |d| (d.frame, d.autoresize));
            let (pf, flipped, pk) = vread(p, |d| (d.frame, d.flipped, d.kind));
            let (dw, dh) = (pb[2].add(-pf.w), pb[3].add(-pf.h));
            let free = |bits: [u64; 3]| bits.map(|b| m & b != 0);
            let (h, u) = (free([1, 2, 4]), free([8, 16, 32]));
            let share = |x: [bool; 3], i: usize| if x[i] { 1.0 / x.iter().filter(|b| **b).count() as f64 } else { 0.0 };
            let stretch = pk == Kind::Scroll && vread(v, |d| d.kind) == Kind::Clip;
            if stretch {
                [pb[0].add(f.x), pb[1].add(if flipped { f.y } else { pf.h - f.y - f.h }), pb[2].add(f.w - pf.w), pb[3].add(f.h - pf.h)]
            } else {
                let w = Ex::num(f.w).plus(&dw, share(h, 1));
                let hh = Ex::num(f.h).plus(&dh, share(u, 1));
                let x = pb[0].add(f.x).plus(&dw, share(h, 0));
                let y = Ex::num(f.y).plus(&dh, share(u, 0));
                let top = if flipped { pb[1].plus(&y, 1.0) } else { pb[1].plus(&pb[3], 1.0).plus(&y, -1.0).plus(&hh, -1.0) };
                [x, top, w, hh]
            }
        };
        self.boxes.insert(v, b.clone());
        if is_auto(v) {
            self.start(v, &b);
        }
        Some(b)
    }
    /// Alignment rectangle.
    fn rect(&mut self, v: Id) -> Option<Box4> {
        let b = self.boxed(v)?;
        let i = if is_view(v) { insets(v) } else { [0.0; 4] };
        Some([b[0].add(i[0]), b[1].add(i[1]), b[2].add(-i[0] - i[2]), b[3].add(-i[1] - i[3])])
    }
    /// Rules every view has: not below zero, its own size, and a weak wish to stay where it is.
    fn start(&mut self, v: Id, b: &Box4) {
        let i = insets(v);
        let zero = Ex::num(0.0);
        self.rule(&b[2], Rel::Ge, &Ex::num(i[0] + i[2]), 1000.0);
        self.rule(&b[3], Rel::Ge, &Ex::num(i[1] + i[3]), 1000.0);
        let (p, kind) = vread(v, |d| (d.superview, d.kind));
        if let Some(pb) = self.boxes.get(&p).cloned().or_else(|| (p == self.root).then(|| self.size.clone())) {
            self.weak(&b[0], &pb[0]);
            self.weak(&b[1], &pb[1]);
        }
        let mut z = wanted(v);
        if let Some(w) = self.widths.get(&v).copied() {
            let (text, font) = vread(v, |d| Some((d.text.clone(), view_font(d)))).unwrap_or_default();
            z.h = extra::wrapped_text(&text, font, w - 6.0).h.ceil().max(16.0);
        }
        let label = kind == Kind::TextField && !vread(v, is_edit);
        let hug = peek(v, |e| e.hug).unwrap_or(if label { [251.0, 750.0] } else if matches!(kind, Kind::Button | Kind::PopUp | Kind::Segmented) { [250.0, 750.0] } else { [250.0; 2] });
        let keep = peek(v, |e| e.keep).unwrap_or([750.0; 2]);
        let spare = [i[0] + i[2], i[1] + i[3]];
        for (n, size) in [z.w, z.h].into_iter().enumerate() {
            if size >= 0.0 {
                let e = Ex::num(size + spare[n]);
                self.rule(&b[2 + n], Rel::Le, &e, hug[n].min(999.0));
                self.rule(&b[2 + n], Rel::Ge, &e, keep[n].min(999.0));
            } else {
                self.weak(&b[2 + n], &zero);
            }
        }
    }
    fn weak(&mut self, a: &Ex, b: &Ex) {
        let d = a.plus(b, -1.0);
        self.s.add(&d.t, d.c, Rel::Eq, 0.01);
    }
    fn edge(&mut self, v: Id, at: i64) -> Option<Ex> {
        let b = self.rect(v)?;
        let half = |a: &Ex, b: &Ex| a.plus(b, 0.5);
        Some(match at {
            1 | 5 => b[0].clone(),
            2 | 6 => b[0].plus(&b[2], 1.0),
            3 => b[1].clone(),
            4 => b[1].plus(&b[3], 1.0),
            7 => b[2].clone(),
            8 => b[3].clone(),
            9 => half(&b[0], &b[2]),
            10 => half(&b[1], &b[3]),
            11 => b[1].plus(&b[3], 1.0).add(-descent(v)),
            12 => {
                let (size, h) = vread(v, |d| Some((view_font(d).size, d.kind != Kind::Plain))).unwrap_or_default();
                if h { b[1].add(size * 1.0) } else { b[1].clone() }
            }
            _ => return None,
        })
    }
    fn stack(&mut self, o: Id, k: &Stack) -> Option<()> {
        let b = self.boxed(o)?;
        let (vertical, gap) = vread(o, |d| (d.state == 1, d.gap));
        let (m, x) = if vertical { (1, 0) } else { (0, 1) };
        // top, left, bottom, right
        let i = [k.insets[1], k.insets[0], k.insets[3], k.insets[2]];
        let views: Vec<Id> = k.views.iter().copied().filter(|v| k.keep_hidden || !vread(*v, |d| d.hidden)).collect();
        let (start, end) = (b[m].add(i[m]), b[m].plus(&b[m + 2], 1.0).add(-i[m + 2]));
        let (near, far) = (b[x].add(i[x]), b[x].plus(&b[x + 2], 1.0).add(-i[x + 2]));
        let mut prev: Option<(Id, Ex)> = None;
        let mut first: Option<Box4> = None;
        let flexible = matches!(k.spread, 3 | 4);
        let space = flexible.then(|| {
            let v = self.s.var();
            let e = Ex { t: vec![(v, 1.0)], c: 0.0 };
            self.rule(&e, Rel::Ge, &Ex::num(gap), 1000.0);
            e
        });
        // gravity areas: leading, centre, trailing
        let order = |v: &Id| k.gravity.get(v).copied().unwrap_or(1);
        let mut sorted = views.clone();
        sorted.sort_by_key(order);
        let areas = k.spread < 0 && sorted.iter().any(|v| order(v) > 1);
        for &v in &sorted {
            let r = self.rect(v)?;
            let size = r[m + 2].clone();
            match &prev {
                None => self.rule(&r[m], if areas && order(&v) > 1 { Rel::Ge } else { Rel::Eq }, &start, 1000.0),
                Some((p, at)) => {
                    let own = k.gaps.get(p).copied().unwrap_or(gap);
                    let next = match &space {
                        Some(s) => at.plus(s, 1.0),
                        None => at.add(own),
                    };
                    self.rule(&r[m], if areas && order(p) != order(&v) { Rel::Ge } else { Rel::Eq }, &next, 1000.0);
                }
            }
            if let (1, Some(f)) = (k.spread, &first) {
                self.rule(&size, Rel::Eq, &f[m + 2].clone(), 1000.0);
            }
            // across
            let (lo, hi) = (r[x].clone(), r[x].plus(&r[x + 2], 1.0));
            self.rule(&lo, Rel::Ge, &near, 1000.0);
            self.rule(&hi, Rel::Le, &far, 1000.0);
            match k.align {
                1 | 3 | 5 => self.rule(&lo, Rel::Eq, &near, 1000.0),
                2 | 4 | 6 => self.rule(&hi, Rel::Eq, &far, 1000.0),
                7 | 8 => {
                    self.rule(&lo, Rel::Eq, &near, 1000.0);
                    self.rule(&hi, Rel::Eq, &far, 1000.0);
                }
                11 | 12 if !vertical => {
                    let (a, f) = (self.edge(v, 12)?, *sorted.first()?);
                    let z = self.edge(f, 12)?;
                    self.rule(&a, Rel::Eq, &z, 1000.0);
                    self.weak(&lo, &near);
                }
                _ => {
                    let (mid, all) = (r[x].plus(&r[x + 2], 0.5), b[x].add(i[x]).plus(&b[x + 2].add(-i[x] - i[x + 2]), 0.5));
                    self.rule(&mid, Rel::Eq, &all, 1000.0);
                    // views without a size of their own take the whole width
                    if vread(v, |d| d.kind == Kind::Plain) {
                        self.weak(&lo, &near);
                    }
                }
            }
            let at = r[m].plus(&size, 1.0);
            first.get_or_insert(r);
            prev = Some((v, at));
        }
        if areas {
            let mid: Vec<Id> = sorted.iter().copied().filter(|v| order(v) == 2).collect();
            if let (Some(a), Some(z)) = (mid.first(), mid.last()) {
                let (a, z) = (self.rect(*a)?, self.rect(*z)?);
                let sum = a[m].plus(&z[m], 1.0).plus(&z[m + 2], 1.0);
                self.rule(&sum, Rel::Eq, &start.plus(&end, 1.0), 490.0);
            }
        }
        match prev {
            Some((v, at)) => {
                let tight = k.spread >= 0 || areas && order(&v) == 3;
                self.rule(&at, if tight { Rel::Eq } else { Rel::Le }, &end, 1000.0);
                self.rule(&end, Rel::Le, &at, k.hug[m].min(999.0));
            }
            None => self.rule(&b[m + 2], Rel::Eq, &Ex::num(i[m] + i[m + 2]), 2.0),
        }
        self.rule(&b[x + 2], Rel::Eq, &Ex::num(i[x] + i[x + 2]), k.hug[x].min(999.0) - 1.0);
        Some(())
    }
    fn grid(&mut self, o: Id, g: &Grid) -> Option<()> {
        let b = self.boxed(o)?;
        let n = g.rows.iter().map(|r| r.len()).max().unwrap_or(0);
        for axis in 0..2 {
            let count = if axis == 0 { n } else { g.rows.len() };
            let lines = if axis == 0 { &g.col } else { &g.row };
            let mut at = b[axis].clone();
            let mut started = false;
            for i in 0..count {
                let line = lines.get(i).cloned().unwrap_or_default();
                let cells: Vec<(Id, i64)> = if axis == 0 { (0..g.rows.len()).filter_map(|r| Some((*g.rows[r].get(i)?, g.cells.get(&(r, i)).map_or(0, |c| c[0])))).collect() } else { g.rows[i].iter().enumerate().map(|(c, v)| (*v, g.cells.get(&(i, c)).map_or(0, |c| c[1]))).collect() };
                let cells: Vec<(Id, i64)> = cells.into_iter().filter(|c| c.0 != 0 && is_view(c.0)).collect();
                if line.hidden || !cells.is_empty() && cells.iter().all(|c| vread(c.0, |d| d.hidden)) && axis == 1 {
                    continue;
                }
                let lo = at.add(line.pad[0] + if started { g.gap[axis] } else { 0.0 });
                started = true;
                let size = Ex { t: vec![(self.s.var(), 1.0)], c: 0.0 };
                self.rule(&size, Rel::Ge, &Ex::num(0.0), 1000.0);
                if line.size > 0.0 {
                    self.rule(&size, Rel::Eq, &Ex::num(line.size), 1000.0);
                } else {
                    self.rule(&size, Rel::Eq, &Ex::num(0.0), 240.0);
                }
                let hi = lo.plus(&size, 1.0);
                for (v, own) in cells {
                    let r = self.rect(v)?;
                    let end = r[axis].plus(&r[axis + 2], 1.0);
                    self.rule(&r[axis], Rel::Ge, &lo, 1000.0);
                    self.rule(&end, Rel::Le, &hi, 1000.0);
                    let place = [own, line.place, g.place[axis]].into_iter().find(|p| *p > 1).unwrap_or(2);
                    match place {
                        3 => self.rule(&end, Rel::Eq, &hi, 1000.0),
                        4 => self.rule(&r[axis].plus(&r[axis + 2], 0.5), Rel::Eq, &lo.plus(&size, 0.5), 1000.0),
                        5 => {
                            self.rule(&r[axis], Rel::Eq, &lo, 1000.0);
                            self.rule(&end, Rel::Eq, &hi, 1000.0);
                        }
                        _ => self.rule(&r[axis], Rel::Eq, &lo, 1000.0),
                    }
                }
                at = hi.add(line.pad[1]);
            }
            let end = b[axis].plus(&b[axis + 2], 1.0);
            self.rule(&at, Rel::Le, &end, 1000.0);
            self.rule(&end, Rel::Le, &at, 245.0);
        }
        Some(())
    }
}
/// Distance of the baseline from the bottom.
fn descent(v: Id) -> f64 {
    let (size, kind) = vread(v, |d| Some((view_font(d).size, d.kind))).unwrap_or_default();
    match kind {
        Kind::TextField | Kind::Text => (size * 0.3).round(),
        Kind::Button | Kind::PopUp | Kind::Segmented => (size * 0.42).round(),
        _ => 0.0,
    }
}
/// Owner of a layout guide and, for the built-in ones, its distance from the owner's edges.
fn guide(o: Id) -> Option<(Id, Option<f64>)> {
    if o == 0 {
        return None;
    }
    if class_name(class_of(o)) == "NSWindow" || is_kind(o, "NSWindow") {
        return Some((wread(o, |d| d.content), Some(0.0)));
    }
    found2::any(o, |x: &mut GuideKind| (x.owner, x.inset)).filter(|g| g.0 != 0)
}
#[derive(Default)]
struct GuideKind {
    /// Not retained.
    owner: Id,
    inset: Option<f64>,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// The root has exactly its present size.
    Fixed,
    /// The root may change its size if its content needs it.
    Window,
    /// Smallest size that fits.
    Fit,
}
fn walk(v: Id, out: &mut Vec<Id>) {
    out.push(v);
    for s in vread(v, |d| d.subviews.clone()) {
        walk(s, out);
    }
}
/// Solves the tree below `root`; None if nothing in it uses Auto Layout.
fn solve(root: Id, mode: Mode, widths: HashMap<Id, f64>) -> Option<(Pass, Vec<Id>)> {
    let mut all = Vec::new();
    walk(root, &mut all);
    let busy = EXTRA.with_borrow(|e| all.iter().any(|v| e.get(v).is_some_and(|x| x.auto_ || x.stack.is_some() || x.grid.is_some())));
    if !busy {
        return None;
    }
    for &v in &all {
        if guest_implements(v, sel!("updateConstraints")) && !ex(v, |e| std::mem::replace(&mut e.updated, true)) {
            send0(v, sel!("updateConstraints"));
        }
    }
    let f = vread(root, |d| d.frame);
    let mut p = Pass { s: Solver::default(), root, size: std::array::from_fn(|_| Ex::default()), boxes: HashMap::new(), autos: Vec::new(), widths };
    if mode == Mode::Fixed {
        p.size = [Ex::num(0.0), Ex::num(0.0), Ex::num(f.w), Ex::num(f.h)];
    } else {
        let (w, h) = (Ex { t: vec![(p.s.var(), 1.0)], c: 0.0 }, Ex { t: vec![(p.s.var(), 1.0)], c: 0.0 });
        p.size = [Ex::num(0.0), Ex::num(0.0), w.clone(), h.clone()];
        for (e, now) in [(w, f.w), (h, f.h)] {
            p.rule(&e, Rel::Ge, &Ex::num(0.0), 1000.0);
            if mode == Mode::Fit {
                p.rule(&e, Rel::Eq, &Ex::num(0.0), 50.0);
            } else {
                p.rule(&e, Rel::Eq, &Ex::num(now), 500.0);
            }
        }
        if mode == Mode::Fit {
            let z = wanted(root);
            for (i, n) in [z.w, z.h].into_iter().enumerate().filter(|x| x.1 >= 0.0) {
                let e = p.size[2 + i].clone();
                p.rule(&e, Rel::Ge, &Ex::num(n), 750.0);
            }
        }
    }
    let inside: HashSet<Id> = all.iter().copied().collect();
    let member = |v: Id| v == 0 || inside.contains(&v) || !is_view(v) && guide(v).is_some_and(|g| inside.contains(&g.0));
    for &v in &all {
        if is_auto(v) {
            p.boxed(v);
        }
    }
    for c in extra::code_constraints() {
        if !member(c.a) || !member(c.b) || c.a == 0 {
            continue;
        }
        let Some(l) = p.edge(c.a, c.at_a) else { continue };
        let r = if c.b == 0 || c.at_b == 0 { Ex::num(c.c) } else { p.edge(c.b, c.at_b).map_or(Ex::num(c.c), |e| Ex::num(c.c).plus(&e, c.mul)) };
        p.rule(&l, [Rel::Le, Rel::Eq, Rel::Ge][(c.rel.signum() + 1) as usize], &r, c.prio);
    }
    for &v in &all {
        if let Some(k) = peek(v, |e| e.stack.clone()) {
            p.stack(v, &k);
        }
        if let Some(g) = peek(v, |e| e.grid.clone()) {
            p.grid(v, &g);
        }
    }
    p.s.solve();
    Some((p, all))
}
/// As `solve`, with a second round for texts whose height depends on their width.
fn solved(root: Id, mode: Mode) -> Option<(Pass, Vec<Id>)> {
    let (p, all) = solve(root, mode, HashMap::new())?;
    let mut widths = HashMap::new();
    for &v in &p.autos {
        if vread(v, |d| d.kind == Kind::TextField && !is_edit(d) && more::wraps(d)) {
            let w = p.value(&p.boxes[&v][2]);
            if w > 12.0 && w + 1.0 < wanted(v).w {
                widths.insert(v, w);
            }
        }
    }
    if widths.is_empty() { Some((p, all)) } else { solve(root, mode, widths) }
}
/// Size of `v` with its content as small as possible; None without Auto Layout inside.
pub fn fitting(v: Id) -> Option<Size> {
    let (p, _) = solved(v, Mode::Fit)?;
    let i = insets(v);
    Some(Size { w: (p.value(&p.size[2]) - 0.01).ceil() - i[0] - i[2], h: (p.value(&p.size[3]) - 0.01).ceil() - i[1] - i[3] })
}
/// Lays out the tree of a window (or a view without one).
fn place(root: Id, w: Id, fixed: bool) -> bool {
    let nib = !is_auto(root) && !peek(root, |e| e.stack.is_some() || e.grid.is_some()) && !extra::code_constraints().iter().any(|c| c.a == root || c.b == root);
    let Some((p, all)) = solved(root, if fixed || nib || w == 0 { Mode::Fixed } else { Mode::Window }) else { return false };
    let mut changed = false;
    let (rw, rh) = (p.value(&p.size[2]).round(), p.value(&p.size[3]).round());
    let f = vread(root, |d| d.frame);
    if w != 0 && ((rw - f.w).abs() > 0.5 || (rh - f.h).abs() > 0.5) {
        send_size(w, sel!("setContentSize:"), Size { w: rw, h: rh });
        changed = true;
    }
    let abs = |b: &Box4| -> [f64; 4] {
        let v: [f64; 4] = std::array::from_fn(|i| p.value(&b[i]));
        let (l, t) = (v[0].round(), v[1].round());
        [l, t, (v[0] + v[2]).round() - l, (v[1] + v[3]).round() - t]
    };
    extra::hold(w, || {
        for &v in &all {
            if v == root || !is_auto(v) {
                continue;
            }
            let Some(b) = p.boxes.get(&v) else { continue };
            let sup = vread(v, |d| d.superview);
            let pb = if sup == root { [0.0, 0.0, rw, rh] } else { p.boxes.get(&sup).map(abs).unwrap_or_default() };
            let (n, flipped) = (abs(b), vread(sup, |d| d.flipped));
            let y = n[1] - pb[1];
            let r = Rect { x: n[0] - pb[0], y: if flipped { y } else { pb[3] - y - n[3] }, w: n[2].max(0.0), h: n[3].max(0.0) };
            if vread(v, |d| d.frame) != r {
                vwrite(v, |d| d.autoresize = 0);
                set_view_frame(v, r);
                changed = true;
            }
        }
    });
    changed
}
/// Calls the program's own `layout` of views whose size changed.
fn call_layout(root: Id) {
    let mut all = Vec::new();
    walk(root, &mut all);
    for v in all {
        if !guest_implements(v, sel!("layout")) {
            continue;
        }
        let z = vread(v, |d| (d.frame.w, d.frame.h));
        if ex(v, |e| {
            let due = e.needs_layout || e.laid != Some(z);
            e.needs_layout = false;
            e.laid = Some(z);
            due
        }) {
            send0(v, sel!("layout"));
        }
    }
}
fn run(root: Id, w: Id, fixed: bool) {
    if root == 0 || BUSY.replace(true) {
        return;
    }
    for _ in 0..3 {
        DIRTY.set(false);
        place(root, w, fixed);
        call_layout(root);
        if !DIRTY.get() {
            break;
        }
    }
    DIRTY.set(false);
    BUSY.set(false);
}
/// Before waiting for the next event: lay out every window if something changed.
pub fn flush() {
    if !DIRTY.get() || BUSY.get() {
        return;
    }
    for w in app(|a| a.windows.clone()) {
        if wread(w, |d| d.visible) {
            run(wread(w, |d| d.content), w, false);
        }
    }
    DIRTY.set(false);
}
pub fn flush_window(w: Id, fixed: bool) {
    run(wread(w, |d| d.content), w, fixed);
}
fn root_of(v: Id) -> (Id, Id) {
    let w = vread(v, |d| d.window);
    if w != 0 {
        return (wread(w, |d| d.content), w);
    }
    let mut r = v;
    while let p @ 1.. = vread(r, |d| d.superview) {
        r = p;
    }
    (r, 0)
}
extern "sysv64" fn v_layout_now(o: Id, _s: Sel) {
    let (r, w) = root_of(o);
    run(r, w, false);
}
extern "sysv64" fn w_layout_now(o: Id, _s: Sel) {
    flush_window(o, false);
}
pub fn send_size(o: Id, s: Sel, z: Size) {
    let ir = resolve_send(o, s, class_of(o));
    // SAFETY: method with one CGSize argument.
    let f: extern "sysv64" fn(Id, Sel, Size) = unsafe { std::mem::transmute(ir.imp) };
    f(ir.recv, s, z);
}

// ---------------------------------------------------------------- methods of NSView

extern "sysv64" fn v_set_tamic(o: Id, _s: Sel, b: u64) {
    ex(o, |e| e.auto_ = b & 0xFF == 0);
    touch();
}
extern "sysv64" fn v_tamic(o: Id, _s: Sel) -> i8 {
    !is_auto(o) as i8
}
extern "sysv64" fn v_needs_layout(o: Id, _s: Sel, b: u64) {
    if b & 0xFF != 0 {
        ex(o, |e| e.needs_layout = true);
        touch();
    }
}
extern "sysv64" fn v_needs_update(o: Id, _s: Sel, b: u64) {
    if b & 0xFF != 0 {
        ex(o, |e| e.updated = false);
        touch();
    }
}
extern "sysv64" fn v_changed(_o: Id, _s: Sel) {
    touch();
}
extern "sysv64" fn v_intrinsic(o: Id, _s: Sel) -> Size {
    natural(o)
}
fn both(now: Option<[f32; 2]>, start: [f32; 2], axis: i64, p: f32) -> [f32; 2] {
    let mut v = now.unwrap_or(start);
    v[(axis & 1) as usize] = p;
    v
}
extern "sysv64" fn v_set_hug(o: Id, _s: Sel, p: f32, axis: i64) {
    ex(o, |e| e.hug = Some(both(e.hug, [250.0; 2], axis, p)));
    touch();
}
extern "sysv64" fn v_set_keep(o: Id, _s: Sel, p: f32, axis: i64) {
    ex(o, |e| e.keep = Some(both(e.keep, [750.0; 2], axis, p)));
    touch();
}
extern "sysv64" fn v_hug(o: Id, _s: Sel, axis: i64) -> f32 {
    peek(o, |e| e.hug).unwrap_or([250.0; 2])[(axis & 1) as usize]
}
extern "sysv64" fn v_keep(o: Id, _s: Sel, axis: i64) -> f32 {
    peek(o, |e| e.keep).unwrap_or([750.0; 2])[(axis & 1) as usize]
}
extern "sysv64" fn v_set_max_width(o: Id, _s: Sel, w: f64) {
    ex(o, |e| e.max_width = w);
    touch();
}
extern "sysv64" fn v_max_width(o: Id, _s: Sel) -> f64 {
    peek(o, |e| e.max_width)
}
extern "sysv64" fn v_add_constraint(_o: Id, _s: Sel, c: Id) {
    send1(c, sel!("setActive:"), 1);
}
extern "sysv64" fn v_add_constraints(_o: Id, _s: Sel, v: Id) {
    for c in array_items(v) {
        send1(c, sel!("setActive:"), 1);
    }
}
extern "sysv64" fn v_remove_constraint(_o: Id, _s: Sel, c: Id) {
    send1(c, sel!("setActive:"), 0);
}
extern "sysv64" fn v_remove_constraints(_o: Id, _s: Sel, v: Id) {
    for c in array_items(v) {
        send1(c, sel!("setActive:"), 0);
    }
}
/// Constraints held by the view: those on itself and between its descendants.
extern "sysv64" fn v_constraints(o: Id, _s: Sel) -> Id {
    let under = |v: Id| {
        let mut x = vread(v, |d| d.superview);
        let mut n = 0;
        while x != 0 && x != o && n < 500 {
            x = vread(x, |d| d.superview);
            n += 1;
        }
        x == o
    };
    let near = |v: Id| v == 0 || v == o || vread(v, |d| d.superview) == o;
    let hits: Vec<Id> = extra::active_constraints()
        .into_iter()
        .filter(|(_, a, b)| *a == o && near(*b) || *b == o && near(*a) || *a != 0 && *b != 0 && near(*a) && near(*b) && under(*a))
        .map(|x| x.0)
        .collect();
    ar(foundation::new_array(&hits))
}

// guides
fn built_in_guide(o: Id, key: &'static str, inset: f64) -> Id {
    let g = found2::get(o, key);
    if g != 0 {
        return g;
    }
    let g = ar(create_instance(host_class("NSLayoutGuide"), 0));
    found2::set_any(g, GuideKind { owner: o, inset: Some(inset) });
    found2::put(o, key, g);
    g
}
extern "sysv64" fn v_safe_guide(o: Id, _s: Sel) -> Id {
    built_in_guide(o, "guide:safe", 0.0)
}
extern "sysv64" fn v_margins_guide(o: Id, _s: Sel) -> Id {
    built_in_guide(o, "guide:margins", 20.0)
}
extern "sysv64" fn v_add_guide(o: Id, _s: Sel, g: Id) {
    found2::set_any(g, GuideKind { owner: o, inset: None });
    retain(g);
    ex(o, |e| e.guides.push(g));
    touch();
}
extern "sysv64" fn v_remove_guide(o: Id, _s: Sel, g: Id) {
    ex(o, |e| e.guides.retain(|x| *x != g));
    extra::drop_constraints(|a, b| a == g || b == g);
    found2::set_any(g, GuideKind::default());
    release(g);
}
extern "sysv64" fn v_guides(o: Id, _s: Sel) -> Id {
    ar(foundation::new_array(&peek(o, |e| e.guides.clone())))
}
extern "sysv64" fn g_owner(o: Id, _s: Sel) -> Id {
    guide(o).map_or(0, |g| g.0)
}
extern "sysv64" fn w_content_guide(o: Id, _s: Sel) -> Id {
    let c = wread(o, |d| d.content);
    if c == 0 { 0 } else { built_in_guide(c, "guide:window", 0.0) }
}

// ---------------------------------------------------------------- stack views

/// Stack of an interface file: its children have final frames already.
pub fn from_nib(o: Id) -> bool {
    !peek(o, |e| e.stack.is_some()) && !vread(o, |d| d.subviews.is_empty())
}
fn st<R>(o: Id, f: impl FnOnce(&mut Stack) -> R) -> R {
    touch();
    if !peek(o, |e| e.stack.is_some()) {
        vwrite(o, |d| d.gap = 8.0);
    }
    ex(o, |e| {
        f(e.stack.get_or_insert_with(Stack::default))
    })
}
fn put_in(o: Id, v: Id, at: Option<usize>, gravity: i64) {
    if v == 0 {
        return;
    }
    if from_nib(o) {
        more::stack_add(o, v);
        return;
    }
    if vread(v, |d| d.superview) != o {
        add_subview(o, v);
    }
    ex(v, |e| e.auto_ = true);
    st(o, |k| {
        k.views.retain(|x| *x != v);
        let n = k.views.len();
        k.views.insert(at.unwrap_or(n).min(n), v);
        if gravity > 1 {
            k.gravity.insert(v, gravity);
        } else {
            k.gravity.remove(&v);
        }
    });
}
extern "sysv64" fn s_add(o: Id, _s: Sel, v: Id) {
    put_in(o, v, None, 1)
}
extern "sysv64" fn s_insert(o: Id, _s: Sel, v: Id, at: i64) {
    put_in(o, v, Some(at.max(0) as usize), 1)
}
extern "sysv64" fn s_add_gravity(o: Id, _s: Sel, v: Id, g: i64) {
    put_in(o, v, None, g)
}
extern "sysv64" fn s_insert_gravity(o: Id, _s: Sel, v: Id, at: u64, g: i64) {
    put_in(o, v, Some(at as usize), g)
}
extern "sysv64" fn s_remove(o: Id, _s: Sel, v: Id) {
    st(o, |k| k.views.retain(|x| *x != v));
}
extern "sysv64" fn s_remove_view(o: Id, s: Sel, v: Id) {
    s_remove(o, s, v);
    remove_from_superview(v);
}
extern "sysv64" fn s_set_views(o: Id, s: Sel, v: Id, g: i64) {
    for x in peek(o, |e| e.stack.as_ref().map(|k| k.views.clone())).unwrap_or_default() {
        if peek(o, |e| e.stack.as_ref().map(|k| k.gravity.get(&x).copied().unwrap_or(1))) == Some(g.max(1)) {
            s_remove_view(o, s, x);
        }
    }
    for x in array_items(v) {
        put_in(o, x, None, g);
    }
}
extern "sysv64" fn s_views(o: Id, _s: Sel) -> Id {
    let v = peek(o, |e| e.stack.as_ref().map(|k| k.views.clone())).unwrap_or_else(|| vread(o, |d| d.subviews.clone()));
    ar(foundation::new_array(&v))
}
extern "sysv64" fn s_with(c: usize, _s: Sel, v: Id) -> Id {
    let o = send0(send0(c, sel!("alloc")), sel!("init"));
    ex(o, |e| e.auto_ = true);
    for x in array_items(v) {
        put_in(o, x, None, 1);
    }
    st(o, |_| ());
    ar(o)
}
extern "sysv64" fn s_set_orientation(o: Id, _s: Sel, n: i64) {
    vwrite(o, |d| d.state = n);
    if from_nib(o) { more::stack_layout(o) } else { touch() }
}
extern "sysv64" fn s_orientation(o: Id, _s: Sel) -> i64 {
    vread(o, |d| d.state)
}
extern "sysv64" fn s_set_spacing(o: Id, _s: Sel, g: f64) {
    if from_nib(o) {
        vwrite(o, |d| d.gap = g);
        return more::stack_layout(o);
    }
    st(o, |_| ());
    vwrite(o, |d| d.gap = g);
}
extern "sysv64" fn s_spacing(o: Id, _s: Sel) -> f64 {
    vread(o, |d| d.gap)
}
extern "sysv64" fn s_set_align(o: Id, _s: Sel, a: i64) {
    if !from_nib(o) {
        st(o, |k| k.align = a);
    }
}
extern "sysv64" fn s_align(o: Id, _s: Sel) -> i64 {
    peek(o, |e| e.stack.as_ref().map_or(0, |k| k.align))
}
extern "sysv64" fn s_set_spread(o: Id, _s: Sel, a: i64) {
    if !from_nib(o) {
        st(o, |k| k.spread = a);
    }
}
extern "sysv64" fn s_spread(o: Id, _s: Sel) -> i64 {
    peek(o, |e| Some(e.stack.as_ref().map_or(-1, |k| k.spread))).unwrap_or(-1)
}
extern "sysv64" fn s_set_gap(o: Id, _s: Sel, g: f64, v: Id) {
    if !from_nib(o) {
        // the largest number means "the usual spacing"
        st(o, |k| if g > 1e30 { k.gaps.remove(&v) } else { k.gaps.insert(v, g) });
    }
}
extern "sysv64" fn s_gap(o: Id, _s: Sel, v: Id) -> f64 {
    peek(o, |e| e.stack.as_ref().and_then(|k| k.gaps.get(&v).copied())).unwrap_or(f32::MAX as f64)
}
extern "sysv64" fn s_set_insets(o: Id, _s: Sel, i: Rect) {
    if !from_nib(o) {
        // NSEdgeInsets: top, left, bottom, right
        st(o, |k| k.insets = [i.x, i.y, i.w, i.h]);
    }
}
extern "sysv64" fn s_insets(o: Id, _s: Sel) -> Rect {
    let i = peek(o, |e| e.stack.as_ref().map_or([0.0; 4], |k| k.insets));
    Rect { x: i[0], y: i[1], w: i[2], h: i[3] }
}
extern "sysv64" fn s_set_hug(o: Id, _s: Sel, p: f32, axis: i64) {
    if !from_nib(o) {
        st(o, |k| k.hug[(axis & 1) as usize] = p);
    }
}
extern "sysv64" fn s_hug(o: Id, _s: Sel, axis: i64) -> f32 {
    peek(o, |e| Some(e.stack.as_ref().map_or(250.0, |k| k.hug[(axis & 1) as usize]))).unwrap_or(250.0)
}
extern "sysv64" fn s_set_detach(o: Id, _s: Sel, b: u64) {
    if !from_nib(o) {
        st(o, |k| k.keep_hidden = b & 0xFF == 0);
    }
}
extern "sysv64" fn s_detach(o: Id, _s: Sel) -> i8 {
    !peek(o, |e| e.stack.as_ref().is_some_and(|k| k.keep_hidden)) as i8
}
extern "sysv64" fn nothing_p(_o: Id, _s: Sel, _p: f32, _a: usize) {}

// ---------------------------------------------------------------- grid views

/// What a row, column or cell object stands for.
#[derive(Clone, Copy, Default)]
struct Part {
    grid: Id,
    row: usize,
    col: usize,
    /// 0 column, 1 row, 2 cell
    kind: usize,
}
fn gr<R>(o: Id, f: impl FnOnce(&mut Grid) -> R) -> R {
    touch();
    ex(o, |e| f(e.grid.get_or_insert_with(|| Grid { gap: [6.0; 2], place: [2, 2], ..Default::default() })))
}
fn part(grid: Id, kind: usize, row: usize, col: usize) -> Id {
    let o = ar(create_instance(host_class(["NSGridColumn", "NSGridRow", "NSGridCell"][kind]), 0));
    found2::set_any(o, Part { grid, row, col, kind });
    o
}
fn pt(o: Id) -> Part {
    found2::any(o, |p: &mut Part| *p).unwrap_or_default()
}
fn line<R: Default>(o: Id, f: impl FnOnce(&mut Line) -> R) -> R {
    let p = pt(o);
    if p.grid == 0 {
        return R::default();
    }
    gr(p.grid, |g| {
        let (l, i) = if p.kind == 0 { (&mut g.col, p.col) } else { (&mut g.row, p.row) };
        if l.len() <= i {
            l.resize(i + 1, Line::default());
        }
        f(&mut l[i])
    })
}
fn empty_cell() -> Id {
    found2::shared("NSGridCell.empty", || create_instance(host_class("NSView"), 0))
}
fn cell_view(o: Id, v: Id) -> Id {
    if v == 0 || v == empty_cell() || !is_view(v) {
        return 0;
    }
    if vread(v, |d| d.superview) != o {
        add_subview(o, v);
    }
    ex(v, |e| e.auto_ = true);
    v
}
extern "sysv64" fn gr_with(c: usize, _s: Sel, rows: Id) -> Id {
    let o = send0(send0(c, sel!("alloc")), sel!("init"));
    ex(o, |e| e.auto_ = true);
    for r in array_items(rows) {
        gr_add_row(o, 0, r);
    }
    gr(o, |_| ());
    ar(o)
}
extern "sysv64" fn gr_sized(c: usize, _s: Sel, cols: i64, rows: i64) -> Id {
    let o = send0(send0(c, sel!("alloc")), sel!("init"));
    ex(o, |e| e.auto_ = true);
    gr(o, |g| g.rows = vec![vec![0; cols.max(0) as usize]; rows.max(0) as usize]);
    ar(o)
}
extern "sysv64" fn gr_add_row(o: Id, _s: Sel, views: Id) -> Id {
    let v: Vec<Id> = array_items(views).into_iter().map(|v| cell_view(o, v)).collect();
    let n = gr(o, |g| {
        g.rows.push(v);
        g.rows.len() - 1
    });
    part(o, 1, n, 0)
}
extern "sysv64" fn gr_insert_row(o: Id, _s: Sel, at: i64, views: Id) -> Id {
    let v: Vec<Id> = array_items(views).into_iter().map(|v| cell_view(o, v)).collect();
    let n = gr(o, |g| {
        let n = (at.max(0) as usize).min(g.rows.len());
        g.rows.insert(n, v);
        if g.row.len() > n {
            g.row.insert(n, Line::default());
        }
        g.cells = g.cells.drain().map(|((r, c), p)| ((if r >= n { r + 1 } else { r }, c), p)).collect();
        n
    });
    part(o, 1, n, 0)
}
extern "sysv64" fn gr_add_col(o: Id, _s: Sel, views: Id) -> Id {
    let v: Vec<Id> = array_items(views).into_iter().map(|v| cell_view(o, v)).collect();
    let n = gr(o, |g| {
        let n = g.rows.iter().map(|r| r.len()).max().unwrap_or(0);
        for (i, v) in v.into_iter().enumerate() {
            if g.rows.len() <= i {
                g.rows.push(Vec::new());
            }
            g.rows[i].resize(n, 0);
            g.rows[i].push(v);
        }
        n
    });
    part(o, 0, 0, n)
}
extern "sysv64" fn gr_remove_row(o: Id, _s: Sel, at: i64) {
    let gone = gr(o, |g| {
        let i = at as usize;
        if i >= g.rows.len() {
            return Vec::new();
        }
        if i < g.row.len() {
            g.row.remove(i);
        }
        g.cells = g.cells.drain().filter(|((r, _), _)| *r != i).map(|((r, c), p)| ((if r > i { r - 1 } else { r }, c), p)).collect();
        g.rows.remove(i)
    });
    gone.into_iter().filter(|v| *v != 0).for_each(remove_from_superview);
}
extern "sysv64" fn gr_rows(o: Id, _s: Sel) -> i64 {
    gr(o, |g| g.rows.len() as i64)
}
extern "sysv64" fn gr_cols(o: Id, _s: Sel) -> i64 {
    gr(o, |g| g.rows.iter().map(|r| r.len()).max().unwrap_or(0) as i64)
}
extern "sysv64" fn gr_row(o: Id, _s: Sel, i: i64) -> Id {
    part(o, 1, i as usize, 0)
}
extern "sysv64" fn gr_col(o: Id, _s: Sel, i: i64) -> Id {
    part(o, 0, 0, i as usize)
}
extern "sysv64" fn gr_cell(o: Id, _s: Sel, c: i64, r: i64) -> Id {
    part(o, 2, r as usize, c as usize)
}
extern "sysv64" fn gr_cell_for(o: Id, _s: Sel, v: Id) -> Id {
    let at = gr(o, |g| g.rows.iter().enumerate().find_map(|(r, l)| Some((r, l.iter().position(|x| *x == v)?))));
    at.map_or(0, |(r, c)| part(o, 2, r, c))
}
extern "sysv64" fn gr_set_row_gap(o: Id, _s: Sel, v: f64) {
    gr(o, |g| g.gap[1] = v)
}
extern "sysv64" fn gr_set_col_gap(o: Id, _s: Sel, v: f64) {
    gr(o, |g| g.gap[0] = v)
}
extern "sysv64" fn gr_set_x(o: Id, _s: Sel, v: i64) {
    gr(o, |g| g.place[0] = v)
}
extern "sysv64" fn gr_set_y(o: Id, _s: Sel, v: i64) {
    gr(o, |g| g.place[1] = v)
}
extern "sysv64" fn pa_place(o: Id, _s: Sel, v: i64) {
    line(o, |l| l.place = v)
}
extern "sysv64" fn pa_size(o: Id, _s: Sel, v: f64) {
    line(o, |l| l.size = if v > 1e30 { 0.0 } else { v })
}
extern "sysv64" fn pa_before(o: Id, _s: Sel, v: f64) {
    line(o, |l| l.pad[0] = v)
}
extern "sysv64" fn pa_after(o: Id, _s: Sel, v: f64) {
    line(o, |l| l.pad[1] = v)
}
extern "sysv64" fn pa_set_hidden(o: Id, _s: Sel, b: u64) {
    line(o, |l| l.hidden = b & 0xFF != 0);
    let p = pt(o);
    let views = gr(p.grid, |g| if p.kind == 1 { g.rows.get(p.row).cloned().unwrap_or_default() } else { g.rows.iter().filter_map(|r| r.get(p.col).copied()).collect() });
    for v in views.into_iter().filter(|v| *v != 0) {
        send1(v, sel!("setHidden:"), (b & 0xFF) as usize);
    }
}
extern "sysv64" fn pa_hidden(o: Id, _s: Sel) -> i8 {
    line(o, |l| l.hidden) as i8
}
extern "sysv64" fn pa_count(o: Id, _s: Sel) -> i64 {
    let p = pt(o);
    if p.kind == 1 { gr_cols(p.grid, 0) } else { gr_rows(p.grid, 0) }
}
extern "sysv64" fn pa_cell(o: Id, _s: Sel, i: i64) -> Id {
    let p = pt(o);
    if p.kind == 1 { part(p.grid, 2, p.row, i as usize) } else { part(p.grid, 2, i as usize, p.col) }
}
extern "sysv64" fn pa_index_merge(_o: Id, _s: Sel, _r: extra::Range) {}
extern "sysv64" fn ce_view(o: Id, _s: Sel) -> Id {
    let p = pt(o);
    gr(p.grid, |g| g.rows.get(p.row).and_then(|r| r.get(p.col)).copied().unwrap_or(0))
}
extern "sysv64" fn ce_set_view(o: Id, s: Sel, v: Id) {
    let p = pt(o);
    let old = ce_view(o, s);
    if old == v {
        return;
    }
    let v = cell_view(p.grid, v);
    gr(p.grid, |g| {
        if g.rows.len() <= p.row {
            g.rows.resize(p.row + 1, Vec::new());
        }
        if g.rows[p.row].len() <= p.col {
            g.rows[p.row].resize(p.col + 1, 0);
        }
        g.rows[p.row][p.col] = v;
    });
    if old != 0 {
        remove_from_superview(old);
    }
}
extern "sysv64" fn ce_set_x(o: Id, _s: Sel, v: i64) {
    let p = pt(o);
    gr(p.grid, |g| g.cells.entry((p.row, p.col)).or_default()[0] = v)
}
extern "sysv64" fn ce_set_y(o: Id, _s: Sel, v: i64) {
    let p = pt(o);
    gr(p.grid, |g| g.cells.entry((p.row, p.col)).or_default()[1] = v)
}
extern "sysv64" fn ce_row(o: Id, _s: Sel) -> Id {
    let p = pt(o);
    part(p.grid, 1, p.row, 0)
}
extern "sysv64" fn ce_col(o: Id, _s: Sel) -> Id {
    let p = pt(o);
    part(p.grid, 0, 0, p.col)
}

// ---------------------------------------------------------------- visual format

extern "sysv64" fn visual_format(_c: usize, _s: Sel, f: Id, opts: u64, metrics: Id, views: Id) -> Id {
    let text = nsstr(f);
    let made = parse_format(&text, opts, &|n| {
        let v = if metrics == 0 { 0 } else { send1(metrics, sel!("objectForKey:"), str_ar(n)) };
        (v != 0).then(|| foundation::num_of(v).map_or(0.0, |n| n.f()))
    }, &|n| if views == 0 { 0 } else { send1(views, sel!("objectForKey:"), str_ar(n)) });
    let v = made.unwrap_or_else(|| {
        eprintln!("[layout] Formatangabe nicht verstanden: {text}");
        Vec::new()
    });
    ar(foundation::new_array(&v))
}
type Limit = (i64, String, f32);
/// `(>=20@750,==other)` → relations, names or numbers, priorities.
fn limits(s: &str) -> Option<Vec<Limit>> {
    s.split(',')
        .map(|p| {
            let p = p.trim();
            let (rel, p) = if let Some(r) = p.strip_prefix(">=") { (1, r) } else if let Some(r) = p.strip_prefix("<=") { (-1, r) } else { (0, p.strip_prefix("==").unwrap_or(p)) };
            let (v, prio) = p.split_once('@').unwrap_or((p, "1000"));
            Some((rel, v.trim().to_string(), prio.trim().parse().ok()?))
        })
        .collect()
}
fn parse_format(text: &str, opts: u64, metric: &dyn Fn(&str) -> Option<f64>, view: &dyn Fn(&str) -> Id) -> Option<Vec<Id>> {
    let (vertical, mut s) = if let Some(r) = text.strip_prefix("V:") { (true, r) } else { (false, text.strip_prefix("H:").unwrap_or(text)) };
    let (lead, trail, size) = if vertical { (3, 4, 8) } else { (5, 6, 7) };
    let number = |n: &str| n.parse::<f64>().ok().or_else(|| metric(n));
    let mut out = Vec::new();
    let mut gap: Option<Vec<Limit>> = None;
    let mut open = false; // starts at the superview's edge
    let mut prev: Id = 0;
    let mut all = Vec::new();
    if let Some(r) = s.strip_prefix('|') {
        open = true;
        s = r;
    }
    let link = |a: Id, at_a: i64, b: Id, at_b: i64, gap: &Option<Vec<Limit>>, usual: f64, out: &mut Vec<Id>| -> Option<()> {
        let one = [(0, usual.to_string(), 1000.0)];
        for (rel, v, p) in gap.as_deref().unwrap_or(&one) {
            let c = if v.is_empty() { usual } else { number(v)? };
            out.push(extra::code_constraint(a, at_a, *rel, b, at_b, 1.0, c, *p));
        }
        Some(())
    };
    while !s.is_empty() {
        if let Some(r) = s.strip_prefix('-') {
            if let Some(r) = r.strip_prefix('(') {
                let (inner, rest) = r.split_once(')')?;
                gap = Some(limits(inner)?);
                s = rest.strip_prefix('-')?;
            } else if r.starts_with(['[', '|']) {
                gap = Some(vec![(0, String::new(), 1000.0)]);
                s = r;
            } else {
                let (inner, rest) = r.split_once('-')?;
                gap = Some(limits(inner)?);
                s = rest;
            }
        } else if let Some(r) = s.strip_prefix('[') {
            let (inner, rest) = r.split_once(']')?;
            let (name, lim) = match inner.split_once('(') {
                Some((n, l)) => (n, limits(l.strip_suffix(')')?)?),
                None => (inner, Vec::new()),
            };
            let v = view(name.trim());
            if v == 0 {
                return None;
            }
            for (rel, x, p) in lim {
                match number(&x) {
                    Some(n) => out.push(extra::code_constraint(v, size, rel, 0, 0, 1.0, n, p)),
                    None => out.push(extra::code_constraint(v, size, rel, view(&x), size, 1.0, 0.0, p)),
                }
            }
            if prev != 0 {
                link(v, lead, prev, trail, &gap.take().or(Some(vec![(0, "0".into(), 1000.0)])), 8.0, &mut out)?;
            } else if open {
                let sup = vread(v, |d| d.superview);
                link(v, lead, sup, lead, &gap.take().or(Some(vec![(0, "0".into(), 1000.0)])), 20.0, &mut out)?;
            }
            all.push(v);
            prev = v;
            s = rest;
        } else if let Some(r) = s.strip_prefix('|') {
            let sup = vread(prev, |d| d.superview);
            link(sup, trail, prev, trail, &gap.take().or(Some(vec![(0, "0".into(), 1000.0)])), 20.0, &mut out)?;
            s = r;
        } else {
            return None;
        }
    }
    for p in all.windows(2) {
        for at in 1..13 {
            if opts & (1 << at) != 0 {
                out.push(extra::code_constraint(p[1], at, 0, p[0], at, 1.0, 0.0, 1000.0));
            }
        }
    }
    Some(out)
}

pub fn extend(defs: &mut Vec<ClassDef>) {
    macro_rules! cls {
        ($name:literal : $sup:literal, class { $($c:literal => $cf:expr),* $(,)? } inst { $($($i:literal)|+ => $if:expr),* $(,)? }) => {
            more::add(defs, $name, $sup, &[$(($c, crate::macrt::arm::sig::note(file!(), stringify!($cf), $cf as *const () as usize))),*], &[$($(($i, crate::macrt::arm::sig::note(file!(), stringify!($if), $if as *const () as usize))),+),*]);
        };
    }
    cls!("NSView": "NSResponder", class {} inst {
        "setTranslatesAutoresizingMaskIntoConstraints:" => v_set_tamic, "translatesAutoresizingMaskIntoConstraints" => v_tamic,
        "setNeedsLayout:" => v_needs_layout, "setNeedsUpdateConstraints:" => v_needs_update, "layoutSubtreeIfNeeded" => v_layout_now,
        "updateConstraintsForSubtreeIfNeeded" | "invalidateIntrinsicContentSize" => v_changed, "intrinsicContentSize" => v_intrinsic,
        "setContentHuggingPriority:forOrientation:" => v_set_hug, "contentHuggingPriorityForOrientation:" => v_hug,
        "setContentCompressionResistancePriority:forOrientation:" => v_set_keep, "contentCompressionResistancePriorityForOrientation:" => v_keep,
        "addConstraint:" => v_add_constraint, "addConstraints:" => v_add_constraints, "removeConstraint:" => v_remove_constraint,
        "removeConstraints:" => v_remove_constraints, "constraints" => v_constraints,
        "safeAreaLayoutGuide" => v_safe_guide, "layoutMarginsGuide" => v_margins_guide, "addLayoutGuide:" => v_add_guide, "removeLayoutGuide:" => v_remove_guide, "layoutGuides" => v_guides,
    });
    cls!("NSTextField": "NSControl", class {} inst { "setPreferredMaxLayoutWidth:" => v_set_max_width, "preferredMaxLayoutWidth" => v_max_width });
    cls!("NSLayoutGuide": "NSObject", class {} inst { "owningView" => g_owner });
    cls!("NSWindow": "NSResponder", class {} inst { "layoutIfNeeded" => w_layout_now, "contentLayoutGuide" => w_content_guide });
    cls!("NSLayoutConstraint": "NSObject", class { "constraintsWithVisualFormat:options:metrics:views:" => visual_format } inst {});
    cls!("NSStackView": "NSView", class { "stackViewWithViews:" => s_with } inst {
        "addArrangedSubview:" => s_add, "insertArrangedSubview:atIndex:" => s_insert, "removeArrangedSubview:" => s_remove, "arrangedSubviews" | "views" => s_views,
        "addView:inGravity:" => s_add_gravity, "insertView:atIndex:inGravity:" => s_insert_gravity, "removeView:" => s_remove_view, "setViews:inGravity:" => s_set_views,
        "setOrientation:" => s_set_orientation, "orientation" => s_orientation, "setSpacing:" => s_set_spacing, "spacing" => s_spacing,
        "setAlignment:" => s_set_align, "alignment" => s_align, "setDistribution:" => s_set_spread, "distribution" => s_spread,
        "setCustomSpacing:afterView:" => s_set_gap, "customSpacingAfterView:" => s_gap, "setEdgeInsets:" => s_set_insets, "edgeInsets" => s_insets,
        "setHuggingPriority:forOrientation:" => s_set_hug, "huggingPriorityForOrientation:" => s_hug,
        "setClippingResistancePriority:forOrientation:" | "setVisibilityPriority:forView:" => nothing_p,
        "setDetachesHiddenViews:" => s_set_detach, "detachesHiddenViews" => s_detach,
    });
    cls!("NSGridView": "NSView", class { "gridViewWithViews:" => gr_with, "gridViewWithNumberOfColumns:rows:" => gr_sized } inst {
        "addRowWithViews:" => gr_add_row, "insertRowAtIndex:withViews:" => gr_insert_row, "addColumnWithViews:" => gr_add_col, "removeRowAtIndex:" => gr_remove_row,
        "numberOfRows" => gr_rows, "numberOfColumns" => gr_cols, "rowAtIndex:" => gr_row, "columnAtIndex:" => gr_col,
        "cellAtColumnIndex:rowIndex:" => gr_cell, "cellForView:" => gr_cell_for, "setRowSpacing:" => gr_set_row_gap, "setColumnSpacing:" => gr_set_col_gap,
        "setXPlacement:" => gr_set_x, "setYPlacement:" => gr_set_y, "setRowAlignment:" | "mergeCellsInHorizontalRange:verticalRange:" => v_changed,
    });
    for (n, size) in [("NSGridRow", "setHeight:"), ("NSGridColumn", "setWidth:")] {
        more::add(defs, n, "NSObject", &[], &[
            (size, crate::macrt::arm::sig::note(file!(), stringify!(pa_size), pa_size as *const () as usize)), ("setXPlacement:", crate::macrt::arm::sig::note(file!(), stringify!(pa_place), pa_place as *const () as usize)), ("setYPlacement:", crate::macrt::arm::sig::note(file!(), stringify!(pa_place), pa_place as *const () as usize)),
            ("setTopPadding:", crate::macrt::arm::sig::note(file!(), stringify!(pa_before), pa_before as *const () as usize)), ("setLeadingPadding:", crate::macrt::arm::sig::note(file!(), stringify!(pa_before), pa_before as *const () as usize)),
            ("setBottomPadding:", crate::macrt::arm::sig::note(file!(), stringify!(pa_after), pa_after as *const () as usize)), ("setTrailingPadding:", crate::macrt::arm::sig::note(file!(), stringify!(pa_after), pa_after as *const () as usize)),
            ("setHidden:", crate::macrt::arm::sig::note(file!(), stringify!(pa_set_hidden), pa_set_hidden as *const () as usize)), ("isHidden", crate::macrt::arm::sig::note(file!(), stringify!(pa_hidden), pa_hidden as *const () as usize)), ("setRowAlignment:", crate::macrt::arm::sig::note(file!(), stringify!(v_changed), v_changed as *const () as usize)),
            ("numberOfCells", crate::macrt::arm::sig::note(file!(), stringify!(pa_count), pa_count as *const () as usize)), ("cellAtIndex:", crate::macrt::arm::sig::note(file!(), stringify!(pa_cell), pa_cell as *const () as usize)), ("mergeCellsInRange:", crate::macrt::arm::sig::note(file!(), stringify!(pa_index_merge), pa_index_merge as *const () as usize)),
        ]);
    }
    cls!("NSGridCell": "NSObject", class { } inst {
        "contentView" => ce_view, "setContentView:" => ce_set_view, "setXPlacement:" => ce_set_x, "setYPlacement:" => ce_set_y, "row" => ce_row, "column" => ce_col,
        "setRowAlignment:" | "setCustomPlacementConstraints:" => v_changed,
    });
    extern "sysv64" fn empty(_c: usize, _s: Sel) -> Id {
        empty_cell()
    }
    more::add(defs, "NSGridCell", "NSObject", &[("emptyContentView", crate::macrt::arm::sig::note(file!(), stringify!(empty), empty as *const () as usize))], &[]);
}
