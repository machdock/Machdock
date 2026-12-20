//! TextKit 1: text storage editing, line layout and drawing of laid out text.
//! One glyph stands for one UTF-16 unit; glyph and character indexes are the same.

use super::rich::{look, out_range, rich, same_value};
use super::*;
use crate::macrt::objc::foundation::{array_items, num_of};
use windows_sys::Win32::Foundation::SIZE;
use crate::macrt::objc::sysfw::{arr, make, prop, props, set_prop};
use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};

/// Sends a message with an exact signature.
macro_rules! msg {
    ($o:expr, $s:literal, ($($a:expr => $t:ty),*) -> $r:ty) => {{
        let (o, s): (Id, Sel) = ($o, sel!($s));
        let ir = resolve_send(o, s, class_of(o));
        // SAFETY: the documented signature of the method.
        let f: extern "sysv64" fn(Id, Sel $(, $t)*) -> $r = unsafe { std::mem::transmute(ir.imp) };
        f(ir.recv, s $(, $a)*)
    }};
}
pub(super) use msg;

pub fn send4(o: Id, s: Sel, a: usize, b: usize, c: usize, d: usize) -> usize {
    let ir = resolve_send(o, s, class_of(o));
    // SAFETY: four pointer-sized arguments.
    let f: extern "sysv64" fn(Id, Sel, usize, usize, usize, usize) -> usize = unsafe { std::mem::transmute(ir.imp) };
    f(ir.recv, s, a, b, c, d)
}

// ---------------------------------------------------------------- links without ownership

#[derive(Default)]
struct Weak {
    map: HashMap<(Id, &'static str), Id>,
    used: HashSet<Id>,
}
static WEAK: LazyLock<Mutex<Weak>> = LazyLock::new(Default::default);
pub fn wk(o: Id, k: &'static str) -> Id {
    WEAK.lock().unwrap_or_else(|e| e.into_inner()).map.get(&(o, k)).copied().unwrap_or(0)
}
pub fn set_wk(o: Id, k: &'static str, v: Id) {
    let mut w = WEAK.lock().unwrap_or_else(|e| e.into_inner());
    w.used.extend([o, v]);
    w.map.insert((o, k), v);
}
/// An object is gone.
pub fn forget(o: Id) {
    {
        let mut w = WEAK.lock().unwrap_or_else(|e| e.into_inner());
        if w.used.remove(&o) {
            w.map.retain(|k, v| k.0 != o && *v != o);
        }
    }
    EDITS.lock().unwrap_or_else(|e| e.into_inner()).remove(&o);
    super::textview::forget(o);
}

// ---------------------------------------------------------------- NSTextStorage

#[derive(Default, Clone, Copy)]
struct Edit {
    depth: usize,
    mask: usize,
    loc: usize,
    len: usize,
    delta: isize,
    running: bool,
}
static EDITS: LazyLock<Mutex<HashMap<Id, Edit>>> = LazyLock::new(Default::default);
fn edit<R>(o: Id, f: impl FnOnce(&mut Edit) -> R) -> R {
    f(EDITS.lock().unwrap_or_else(|e| e.into_inner()).entry(o).or_default())
}
extern "sysv64" fn ts_begin(o: Id, _s: Sel) {
    edit(o, |e| e.depth += 1)
}
extern "sysv64" fn ts_end(o: Id, _s: Sel) {
    let go = edit(o, |e| {
        e.depth = e.depth.saturating_sub(1);
        e.depth == 0 && e.mask != 0 && !e.running
    });
    if go {
        send0(o, sel!("processEditing"));
    }
}
extern "sysv64" fn ts_edited(o: Id, _s: Sel, mask: usize, r: Range, delta: isize) {
    let go = edit(o, |e| {
        let new_end = r.loc + (r.len as isize + delta).max(0) as usize;
        if e.mask == 0 {
            (e.loc, e.len, e.delta) = (r.loc, new_end - r.loc, delta);
        } else {
            let old_end = e.loc + e.len;
            let end = if old_end > r.loc + r.len { (old_end as isize + delta).max(0) as usize } else { old_end.min(r.loc) };
            let loc = e.loc.min(r.loc);
            (e.loc, e.len, e.delta) = (loc, end.max(new_end) - loc, e.delta + delta);
        }
        e.mask |= mask;
        e.depth == 0 && !e.running
    });
    if go {
        send0(o, sel!("processEditing"));
    }
}
fn ts_note(o: Id, will: bool, e: Edit) {
    let del = wk(o, "delegate");
    let r = Range { loc: e.loc, len: e.len };
    if del != 0 {
        if will && responds(del, sel!("textStorage:willProcessEditing:range:changeInLength:")) {
            msg!(del, "textStorage:willProcessEditing:range:changeInLength:", (o => Id, e.mask => usize, r => Range, e.delta => isize) -> ());
        } else if !will && responds(del, sel!("textStorage:didProcessEditing:range:changeInLength:")) {
            msg!(del, "textStorage:didProcessEditing:range:changeInLength:", (o => Id, e.mask => usize, r => Range, e.delta => isize) -> ());
        }
    }
    let (s, n) = if will { (sel!("textStorageWillProcessEditing:"), "NSTextStorageWillProcessEditingNotification") } else { (sel!("textStorageDidProcessEditing:"), "NSTextStorageDidProcessEditingNotification") };
    notify(del, s, n, o);
}
extern "sysv64" fn ts_process(o: Id, _s: Sel) {
    edit(o, |e| e.running = true);
    let t = pool_push();
    ts_note(o, true, edit(o, |e| *e));
    ts_note(o, false, edit(o, |e| *e));
    let e = edit(o, |e| std::mem::take(e));
    let r = Range { loc: e.loc, len: e.len };
    for lm in array_items(get(o, "lms")) {
        msg!(lm, "processEditingForTextStorage:edited:range:changeInLength:invalidatedRange:", (o => Id, e.mask => usize, r => Range, e.delta => isize, r => Range) -> ());
    }
    pool_pop(t);
}
extern "sysv64" fn ts_mask(o: Id, _s: Sel) -> usize {
    edit(o, |e| e.mask)
}
extern "sysv64" fn ts_range(o: Id, _s: Sel) -> Range {
    edit(o, |e| if e.mask == 0 { Range { loc: i64::MAX as usize, len: 0 } } else { Range { loc: e.loc, len: e.len } })
}
extern "sysv64" fn ts_delta(o: Id, _s: Sel) -> isize {
    edit(o, |e| e.delta)
}
extern "sysv64" fn ts_lms(o: Id, _s: Sel) -> Id {
    arr(&array_items(get(o, "lms")))
}
extern "sysv64" fn ts_add_lm(o: Id, _s: Sel, lm: Id) {
    let mut v = array_items(get(o, "lms"));
    if lm == 0 || v.contains(&lm) {
        return;
    }
    let old = wk(lm, "storage");
    if old != 0 {
        send1(old, sel!("removeLayoutManager:"), lm);
    }
    v.push(lm);
    put(o, "lms", arr(&v));
    msg!(lm, "setTextStorage:", (o => Id) -> ());
}
extern "sysv64" fn ts_remove_lm(o: Id, _s: Sel, lm: Id) {
    retain(lm);
    let v: Vec<Id> = array_items(get(o, "lms")).into_iter().filter(|x| *x != lm).collect();
    put(o, "lms", arr(&v));
    if wk(lm, "storage") == o {
        msg!(lm, "setTextStorage:", (0 => Id) -> ());
    }
    release(lm);
}
extern "sysv64" fn ts_font(o: Id, _s: Sel) -> Id {
    attr_lookup(look(o, |r| r.at(0).1), "NSFontAttributeName")
}
extern "sysv64" fn ts_set_font(o: Id, _s: Sel, f: Id) {
    let n = send0(o, sel!("length"));
    send4(o, sel!("addAttribute:value:range:"), str_ar("NSFontAttributeName"), f, 0, n);
}
extern "sysv64" fn ts_set_color(o: Id, _s: Sel, c: Id) {
    let n = send0(o, sel!("length"));
    send4(o, sel!("addAttribute:value:range:"), str_ar("NSForegroundColorAttributeName"), c, 0, n);
}
extern "sysv64" fn g_delegate(o: Id, _s: Sel) -> Id {
    wk(o, "delegate")
}
extern "sysv64" fn s_delegate(o: Id, _s: Sel, d: Id) {
    set_wk(o, "delegate", d)
}

// ---------------------------------------------------------------- NSTextContainer

#[derive(Clone)]
struct Cont {
    size: Size,
    pad: f64,
    track_w: bool,
    track_h: bool,
}
fn cont<R>(o: Id, f: impl FnOnce(&mut Cont) -> R) -> R {
    if any(o, |_: &mut Cont| ()).is_none() {
        set_any(o, Cont { size: Size { w: 1.0e7, h: 1.0e7 }, pad: 5.0, track_w: false, track_h: false });
    }
    any(o, f).unwrap_or_else(|| fatal("NSTextContainer ohne Inhalt"))
}
extern "sysv64" fn tc_init(o: Id, _s: Sel, z: Size) -> Id {
    cont(o, |c| c.size = Size { w: if z.w <= 0.0 { 1.0e7 } else { z.w }, h: if z.h <= 0.0 { 1.0e7 } else { z.h } });
    o
}
extern "sysv64" fn tc_init0(o: Id, _s: Sel) -> Id {
    msg!(o, "initWithSize:", (Size::default() => Size) -> Id)
}
extern "sysv64" fn tc_size(o: Id, _s: Sel) -> Size {
    cont(o, |c| c.size)
}
fn geometry(o: Id) {
    let lm = wk(o, "lm");
    if lm != 0 {
        send1(lm, sel!("textContainerChangedGeometry:"), o);
    }
}
extern "sysv64" fn tc_set_size(o: Id, _s: Sel, z: Size) {
    let old = cont(o, |c| std::mem::replace(&mut c.size, Size { w: if z.w <= 0.0 { 1.0e7 } else { z.w }, h: if z.h <= 0.0 { 1.0e7 } else { z.h } }));
    if (old.w - z.w).abs() > 0.01 {
        geometry(o);
    }
}
extern "sysv64" fn tc_pad(o: Id, _s: Sel) -> f64 {
    cont(o, |c| c.pad)
}
extern "sysv64" fn tc_set_pad(o: Id, _s: Sel, p: f64) {
    cont(o, |c| c.pad = p);
    geometry(o)
}
extern "sysv64" fn tc_track_w(o: Id, _s: Sel) -> i8 {
    cont(o, |c| c.track_w) as i8
}
extern "sysv64" fn tc_set_track_w(o: Id, _s: Sel, b: u64) {
    cont(o, |c| c.track_w = on(b))
}
extern "sysv64" fn tc_track_h(o: Id, _s: Sel) -> i8 {
    cont(o, |c| c.track_h) as i8
}
extern "sysv64" fn tc_set_track_h(o: Id, _s: Sel, b: u64) {
    cont(o, |c| c.track_h = on(b))
}
extern "sysv64" fn tc_lm(o: Id, _s: Sel) -> Id {
    wk(o, "lm")
}
extern "sysv64" fn tc_set_lm(o: Id, _s: Sel, lm: Id) {
    set_wk(o, "lm", lm)
}
extern "sysv64" fn tc_view(o: Id, _s: Sel) -> Id {
    wk(o, "view")
}
extern "sysv64" fn tc_set_view(o: Id, _s: Sel, v: Id) {
    set_wk(o, "view", v);
    if v != 0 {
        super::textview::adopt(v, o);
    }
}
extern "sysv64" fn tc_proposed(o: Id, _s: Sel, r: Rect, _at: usize, _dir: i64, rest: *mut Rect) -> Rect {
    if !rest.is_null() {
        // SAFETY: optional guest out-pointer.
        unsafe { rest.write_unaligned(Rect::default()) };
    }
    let z = cont(o, |c| c.size);
    Rect { x: r.x.max(0.0), y: r.y, w: r.w.min(z.w - r.x.max(0.0)).max(0.0), h: r.h }
}

// ---------------------------------------------------------------- fonts

#[derive(Clone, Copy)]
pub struct Metrics {
    pub asc: f64,
    pub desc: f64,
    /// Width of the characters 32…126 of a font with equal widths, otherwise 0.
    pub fixed: f64,
}
fn unit() -> f64 {
    win::scale_of(0).max(0.5)
}
fn dc() -> usize {
    static DC: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = DC.load(Ordering::SeqCst);
    if d != 0 {
        return d;
    }
    // SAFETY: a memory DC kept for measuring.
    let d = unsafe { CreateCompatibleDC(std::ptr::null_mut()) } as usize;
    DC.store(d, Ordering::SeqCst);
    d
}
static DC_LOCK: Mutex<()> = Mutex::new(());
pub fn metrics(f: FontSpec) -> Metrics {
    static KNOWN: LazyLock<Mutex<HashMap<(u64, bool, bool), Metrics>>> = LazyLock::new(Default::default);
    let key = (f.size.to_bits(), f.bold, f.mono);
    if let Some(m) = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return *m;
    }
    let k = unit();
    let font = win::font(f.size, f.bold, f.mono, k);
    let _g = DC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: our own DC and cached font.
    let m = unsafe {
        let d = dc() as HDC;
        let old = SelectObject(d, font as HGDIOBJ);
        let mut t: TEXTMETRICW = std::mem::zeroed();
        GetTextMetricsW(d, &mut t);
        let mut z: SIZE = std::mem::zeroed();
        let w: Vec<u16> = "MMMMMMMMMM".encode_utf16().collect();
        GetTextExtentPoint32W(d, w.as_ptr(), 10, &mut z);
        SelectObject(d, old);
        Metrics { asc: t.tmAscent as f64 / k, desc: t.tmDescent as f64 / k, fixed: if f.mono { z.cx as f64 / 10.0 / k } else { 0.0 } }
    };
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).insert(key, m);
    m
}
/// Adds the width of each UTF-16 unit of `t` to `out`.
pub fn advances(t: &[u16], f: FontSpec, out: &mut Vec<f32>) {
    let m = metrics(f);
    if m.fixed > 0.0 && t.iter().all(|c| (32..127).contains(c)) {
        out.extend(std::iter::repeat_n(m.fixed as f32, t.len()));
        return;
    }
    let k = unit();
    let font = win::font(f.size, f.bold, f.mono, k);
    let _g = DC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: our own DC and cached font; the buffers hold as many entries as the text.
    unsafe {
        let d = dc() as HDC;
        let old = SelectObject(d, font as HGDIOBJ);
        let mut at = 0;
        while at < t.len() {
            let mut n = (t.len() - at).min(2000);
            if at + n < t.len() && n > 1 && (0xD800..0xDC00).contains(&t[at + n - 1]) {
                n -= 1;
            }
            let (mut dx, mut z, mut fit) = (vec![0i32; n], std::mem::zeroed::<SIZE>(), 0i32);
            GetTextExtentExPointW(d, t[at..].as_ptr(), n as i32, i32::MAX, &mut fit, dx.as_mut_ptr(), &mut z);
            let mut last = 0;
            for x in dx {
                out.push(((x - last).max(0) as f64 / k) as f32);
                last = x.max(last);
            }
            at += n;
        }
        SelectObject(d, old);
    }
}

// ---------------------------------------------------------------- attributes of a run

#[derive(Clone)]
pub struct Style {
    pub font: FontSpec,
    pub color: Option<[f64; 4]>,
    pub back: Option<[f64; 4]>,
    pub under: i64,
    pub strike: i64,
    pub attach: Id,
    pub kern: f64,
    pub base: f64,
    pub para: Para,
}
impl Default for Style {
    fn default() -> Self {
        Style { font: FontSpec { size: 12.0, ..Default::default() }, color: None, back: None, under: 0, strike: 0, attach: 0, kern: 0.0, base: 0.0, para: Para::default() }
    }
}
/// Looked up attributes, for the length of one layout or drawing pass.
#[derive(Default)]
pub struct Styles(HashMap<Id, Style>);
impl Styles {
    pub fn get(&mut self, a: Id) -> &Style {
        self.0.entry(a).or_insert_with(|| style(a))
    }
}
fn style(a: Id) -> Style {
    let mut s = Style::default();
    if a == 0 {
        return s;
    }
    let num = |v: Id| num_of(v).map_or(0.0, |n| n.f());
    for (k, v) in dict_entries(a) {
        match nsstr(k).as_str() {
            "NSFontAttributeName" | "NSFont" if v != 0 => s.font = font_spec(v),
            "NSForegroundColorAttributeName" | "NSColor" => s.color = color_of(v),
            "NSBackgroundColorAttributeName" | "NSBackgroundColor" => s.back = color_of(v),
            "NSUnderlineStyleAttributeName" | "NSUnderline" => s.under = num(v) as i64,
            "NSStrikethroughStyleAttributeName" | "NSStrikethrough" => s.strike = num(v) as i64,
            "NSAttachmentAttributeName" | "NSAttachment" => s.attach = v,
            "NSKernAttributeName" | "NSKern" => s.kern = num(v),
            "NSBaselineOffsetAttributeName" | "NSBaselineOffset" => s.base = num(v),
            "NSParagraphStyleAttributeName" | "NSParagraphStyle" => s.para = any(v, |p: &mut Para| p.clone()).unwrap_or_default(),
            _ => {}
        }
    }
    s
}

// ---------------------------------------------------------------- NSLayoutManager

#[derive(Clone, Default, Debug)]
pub struct Line {
    pub start: usize,
    /// End with and without the line break.
    pub end: usize,
    pub vis: usize,
    pub frag: Rect,
    pub used: Rect,
    /// Distance of the base line from the top of the fragment.
    pub base: f64,
    /// Left edges of the characters from the left of the fragment, one more than there are visible ones.
    pub xs: Vec<f32>,
}
impl Line {
    pub fn x(&self, i: usize) -> f64 {
        self.frag.x + self.xs.get(i.saturating_sub(self.start)).or(self.xs.last()).copied().unwrap_or(0.0) as f64
    }
    /// Index of the character at `x` and how far into it that is.
    fn hit(&self, x: f64) -> (usize, f64) {
        let x = (x - self.frag.x) as f32;
        let n = self.vis - self.start;
        let i = self.xs[..n.min(self.xs.len())].partition_point(|v| *v <= x).saturating_sub(1);
        if n == 0 {
            return (self.start, 0.0);
        }
        let (a, b) = (self.xs[i], self.xs[i + 1]);
        (self.start + i, if b > a { (((x - a) / (b - a)) as f64).clamp(0.0, 1.0) } else { 0.0 })
    }
}
#[derive(Default)]
struct Lm {
    conts: Vec<Id>,
    lines: Vec<Line>,
    extra: Option<(Rect, Rect)>,
    /// Characters whose lines are missing in `lines`.
    dirty: Option<(usize, usize)>,
    busy: bool,
    /// NSMutableAttributedString holding the temporary attributes.
    temp: Id,
}
fn lm<R>(o: Id, f: impl FnOnce(&mut Lm) -> R) -> R {
    if any(o, |_: &mut Lm| ()).is_none() {
        set_any(o, Lm { dirty: Some((0, usize::MAX)), ..Default::default() });
    }
    any(o, f).unwrap_or_else(|| fatal("NSLayoutManager ohne Inhalt"))
}
impl Lm {
    /// Line holding character `i` (number of lines at the end).
    fn line(&self, i: usize) -> usize {
        self.lines.partition_point(|l| l.end <= i)
    }
    fn clear(&mut self) {
        self.lines.clear();
        self.extra = None;
        self.dirty = Some((0, usize::MAX));
    }
    /// Takes the paragraphs around the old range `a..b` out; what follows moves by `delta`.
    fn invalidate(&mut self, a: usize, b: usize, delta: isize) {
        if self.dirty == Some((0, usize::MAX)) {
            return;
        }
        let (mut a, mut b) = (a.saturating_sub(1), b);
        if let Some((da, db)) = self.dirty {
            (a, b) = (a.min(da), b.max(db));
        }
        let mut i = self.line(a);
        while i > 0 && self.lines[i - 1].vis == self.lines[i - 1].end {
            i -= 1;
        }
        let mut j = self.line(b);
        if j < self.lines.len() && (self.lines[j].start <= b) {
            while j < self.lines.len() {
                j += 1;
                if self.lines[j - 1].vis < self.lines[j - 1].end {
                    break;
                }
            }
        }
        let from = self.lines.get(i).map_or(a, |l| l.start.min(a));
        let to = if j > i { self.lines[j - 1].end.max(b) } else { b };
        self.lines.drain(i..j.max(i));
        let move_ = |x: usize| (x as isize + delta).max(0) as usize;
        for l in &mut self.lines[i..] {
            (l.start, l.end, l.vis) = (move_(l.start), move_(l.end), move_(l.vis));
        }
        self.dirty = Some((from, move_(to).max(from)));
    }
}

/// What the layout needs to know about the delegate and the container.
struct Ask {
    o: Id,
    del: Id,
    tc: Id,
    size: Size,
    pad: f64,
    propose: bool,
    set_rect: bool,
    by_word: bool,
    action: bool,
    control_box: bool,
    spacing: bool,
    before: bool,
    after: bool,
}
impl Ask {
    fn new(o: Id, tc: Id) -> Ask {
        let del = wk(o, "delegate");
        let (size, pad) = if tc != 0 { cont(tc, |c| (c.size, c.pad)) } else { (Size { w: 1.0e7, h: 1.0e7 }, 5.0) };
        Ask {
            o,
            del,
            tc,
            size,
            pad,
            propose: guest_implements(tc, sel!("lineFragmentRectForProposedRect:atIndex:writingDirection:remainingRect:")),
            set_rect: responds(del, sel!("layoutManager:shouldSetLineFragmentRect:lineFragmentUsedRect:baselineOffset:inTextContainer:forGlyphRange:")),
            by_word: responds(del, sel!("layoutManager:shouldBreakLineByWordBeforeCharacterAtIndex:")),
            action: responds(del, sel!("layoutManager:shouldUseAction:forControlCharacterAtIndex:")),
            control_box: responds(del, sel!("layoutManager:boundingBoxForControlGlyphAtIndex:forTextContainer:proposedLineFragment:glyphPosition:characterIndex:")),
            spacing: responds(del, sel!("layoutManager:lineSpacingAfterGlyphAtIndex:withProposedLineFragmentRect:")),
            before: responds(del, sel!("layoutManager:paragraphSpacingBeforeGlyphAtIndex:withProposedLineFragmentRect:")),
            after: responds(del, sel!("layoutManager:paragraphSpacingAfterGlyphAtIndex:withProposedLineFragmentRect:")),
        }
    }
    fn wraps(&self) -> bool {
        self.size.w < 1.0e6
    }
    fn proposed(&self, at: usize, y: f64, h: f64) -> Rect {
        let r = Rect { x: 0.0, y, w: self.size.w, h };
        if !self.propose {
            return r;
        }
        let mut rest = Rect::default();
        msg!(self.tc, "lineFragmentRectForProposedRect:atIndex:writingDirection:remainingRect:", (r => Rect, at => usize, 0 => i64, &mut rest => *mut Rect) -> Rect)
    }
}
fn is_break(c: u16) -> bool {
    matches!(c, 0x0A | 0x0D | 0x85 | 0x2028 | 0x2029)
}
/// End of the paragraph containing `at`: without and with its line break.
pub fn para_end(t: &[u16], at: usize) -> (usize, usize) {
    let n = t[at..].iter().position(|c| is_break(*c)).map_or(t.len(), |p| at + p);
    let e = if n >= t.len() { n } else if t[n] == 0x0D && t.get(n + 1) == Some(&0x0A) { n + 2 } else { n + 1 };
    (n, e)
}
pub fn para_start(t: &[u16], at: usize) -> usize {
    let mut i = at.min(t.len());
    if i > 0 && i < t.len() && t[i] == 0x0A && t[i - 1] == 0x0D {
        i -= 1;
    }
    t[..i].iter().rposition(|c| is_break(*c)).map_or(0, |p| p + 1)
}
fn wide_script(c: u16) -> bool {
    matches!(c, 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF)
}
/// May a line end before character `i`?
fn may_break(t: &[u16], i: usize) -> bool {
    let (p, c) = (t[i - 1], t[i]);
    let space = |c: u16| matches!(c, 0x20 | 0x09 | 0x3000 | 0x2000..=0x200B);
    !space(c) && (space(p) || (p == 0x2D && !(0x30..0x3A).contains(&c)) || wide_script(p) || wide_script(c))
}
fn break_before(a: &Ask, t: &[u16], base: usize, from: usize, i: usize) -> usize {
    for b in (from + 1..=i).rev() {
        if may_break(t, b) && (!a.by_word || msg!(a.del, "layoutManager:shouldBreakLineByWordBeforeCharacterAtIndex:", (a.o => Id, base + b => usize) -> i8) != 0) {
            return b;
        }
    }
    if i < t.len() && (0xDC00..0xE000).contains(&t[i]) && i > from + 1 { i - 1 } else { i.max(from + 1) }
}
fn attachment_size(a: Id) -> Rect {
    let b = send_rect0(a, sel!("bounds"));
    if b.w > 0.0 || b.h > 0.0 {
        return b;
    }
    let i = send0(a, sel!("image"));
    if i == 0 {
        return Rect { x: 0.0, y: 0.0, w: 32.0, h: 32.0 };
    }
    let z = msg!(i, "size", () -> Size);
    Rect { x: 0.0, y: 0.0, w: z.w, h: z.h }
}

/// Lays out one paragraph (`t` with its line break; its first character is `base` in the text).
fn paragraph(a: &Ask, styles: &mut Styles, base: usize, t: &[u16], runs: &[(usize, usize, Id)], y: &mut f64, out: &mut Vec<Line>) {
    let vis = para_end(t, 0).0;
    let para = styles.get(runs.first().map_or(0, |r| r.2)).para.clone();
    // width of every character; tabs get theirs while the lines are filled
    let mut adv: Vec<f32> = Vec::with_capacity(vis);
    let mut tall: Vec<(usize, f64, f64)> = Vec::new();
    for &(s, e, d) in runs {
        let st = styles.get(d).clone();
        let m = metrics(st.font);
        let (mut up, mut down) = (m.asc, m.desc);
        let e = e.min(vis);
        let mut i = s;
        while i < e {
            let c = t[i];
            if c == 0xFFFC && st.attach != 0 {
                let r = attachment_size(st.attach);
                (up, down) = (up.max(r.y + r.h), down.max(-r.y));
                adv.push(r.w as f32);
                i += 1;
            } else if c < 0x20 || c == 0x7F {
                let mut w = 0.0;
                if c != 9 && a.action {
                    let act = msg!(a.del, "layoutManager:shouldUseAction:forControlCharacterAtIndex:", (a.o => Id, 1 => usize, base + i => usize) -> usize);
                    if act & 2 != 0 && a.control_box {
                        let r = Rect { x: 0.0, y: *y, w: a.size.w, h: up + down };
                        w = msg!(a.del, "layoutManager:boundingBoxForControlGlyphAtIndex:forTextContainer:proposedLineFragment:glyphPosition:characterIndex:", (a.o => Id, base + i => usize, a.tc => Id, r => Rect, Point::default() => Point, base + i => usize) -> Rect).w;
                    }
                }
                adv.push(w as f32);
                i += 1;
            } else {
                let n = t[i..e].iter().position(|c| *c < 0x20 || *c == 0x7F || *c == 0xFFFC && st.attach != 0).map_or(e, |p| i + p);
                let n = if n == i { i + 1 } else { n };
                advances(&t[i..n], st.font, &mut adv);
                if st.kern != 0.0 {
                    for x in &mut adv[i..] {
                        *x += st.kern as f32;
                    }
                }
                i = n;
            }
        }
        tall.push((e.max(s), up, down));
    }
    adv.resize(vis, 0.0);
    let mut ls = 0;
    let mut first = true;
    loop {
        // fonts of a wrapped line are those of the whole paragraph's runs it touches
        let room = |s: usize, e: usize| {
            let mut z = (0f64, 0f64);
            let mut from = 0;
            for &(end, u, d) in &tall {
                if from <= e && end >= s {
                    z = (z.0.max(u), z.1.max(d));
                }
                from = end;
            }
            z
        };
        let guess = room(ls, ls);
        let gap = if first && !out.is_empty() { para.before } else { 0.0 };
        let gap = gap + if first && a.before { msg!(a.del, "layoutManager:paragraphSpacingBeforeGlyphAtIndex:withProposedLineFragmentRect:", (a.o => Id, base + ls => usize, Rect::default() => Rect) -> f64) } else { 0.0 };
        let mut frag = a.proposed(base + ls, *y, guess.0 + guess.1);
        let indent = if first { para.first } else { para.head };
        let left = a.pad + indent;
        let right = if para.tail > 0.0 { para.tail + a.pad } else { frag.w - a.pad + para.tail };
        let wrap = a.wraps() && matches!(para.brk, 0 | 1);
        let mut x = left;
        let mut xs: Vec<f32> = vec![x as f32];
        let mut i = ls;
        let mut le = vis;
        while i < vis {
            let w = if t[i] == 9 {
                let at = x - a.pad;
                let stop = para.tabs.iter().copied().find(|s| *s > at + 0.01).unwrap_or_else(|| {
                    let step = if para.tab > 0.0 { para.tab } else { 28.0 };
                    ((at / step + 0.0001).floor() + 1.0) * step
                });
                stop - at
            } else {
                adv[i] as f64
            };
            if wrap && x + w > right + 0.01 && i > ls && !matches!(t[i], 0x20 | 0x3000) {
                le = if para.brk == 1 { i } else { break_before(a, t, base, ls, i) };
                break;
            }
            x += w;
            xs.push(x as f32);
            i += 1;
        }
        xs.truncate(le - ls + 1);
        let last = le >= vis;
        let (up, down) = room(ls, le);
        let mut height = up + down;
        if para.mult > 0.0 {
            height *= para.mult;
        }
        if para.max > 0.0 {
            height = height.min(para.max);
        }
        height = height.max(para.min);
        let mut base_y = gap + height - down;
        // what ends the line may hang over the edge
        let mut ink = le;
        while ink > ls && t[ink - 1] == 0x20 {
            ink -= 1;
        }
        let w = xs[ink - ls] as f64 - left;
        if a.wraps() && matches!(para.align, 1 | 2) {
            let free = (right - left - w).max(0.0);
            let dx = (if para.align == 2 { free / 2.0 } else { free }) as f32;
            xs.iter_mut().for_each(|x| *x += dx);
        }
        let end = if last { t.len() } else { le };
        let spacing = para.spacing + if a.spacing { msg!(a.del, "layoutManager:lineSpacingAfterGlyphAtIndex:withProposedLineFragmentRect:", (a.o => Id, (base + end).saturating_sub(1) => usize, frag => Rect) -> f64) } else { 0.0 };
        frag = Rect { y: *y, h: gap + height + spacing, ..frag };
        let mut used = Rect { x: frag.x + xs[0] as f64 - indent - a.pad, y: *y, w: w + indent + 2.0 * a.pad, h: gap + height };
        if a.set_rect {
            let r = Range { loc: base + ls, len: end - ls };
            msg!(a.del, "layoutManager:shouldSetLineFragmentRect:lineFragmentUsedRect:baselineOffset:inTextContainer:forGlyphRange:",
                (a.o => Id, &mut frag => *mut Rect, &mut used => *mut Rect, &mut base_y => *mut f64, a.tc => Id, r => Range) -> i8);
        }
        *y = frag.y + frag.h;
        out.push(Line { start: base + ls, end: base + end, vis: base + le, frag, used, base: base_y, xs });
        if last {
            break;
        }
        ls = le;
        first = false;
    }
    *y += para.after + if a.after { msg!(a.del, "layoutManager:paragraphSpacingAfterGlyphAtIndex:withProposedLineFragmentRect:", (a.o => Id, (base + t.len()).saturating_sub(1) => usize, Rect::default() => Rect) -> f64) } else { 0.0 };
}

/// Lays out what is missing. False while a layout is running already.
pub fn ensure(o: Id) -> bool {
    let storage = wk(o, "storage");
    let Some((dirty, tc)) = lm(o, |l| if l.busy { None } else { Some((l.dirty, l.conts.first().copied().unwrap_or(0))) }) else { return false };
    let Some((from, to)) = dirty else { return true };
    if storage == 0 || edit(storage, |e| e.running || e.depth > 0 && e.mask & 2 != 0) {
        return false;
    }
    lm(o, |l| l.busy = true);
    let pool = pool_push();
    let a = Ask::new(o, tc);
    let mut styles = Styles::default();
    let n = look(storage, |r| r.text.len());
    let (from, to) = (from.min(n), to.min(n));
    let (at, mut y) = lm(o, |l| {
        let at = l.lines.partition_point(|x| x.end <= from);
        (at, if at > 0 { l.lines[at - 1].frag.y + l.lines[at - 1].frag.h } else { 0.0 })
    });
    let top = y;
    let mut new = Vec::new();
    let mut p = from;
    while p < to {
        let (t, runs) = look(storage, |r| {
            let e = para_end(&r.text, p).1;
            (r.text[p..e].to_vec(), r.within(p, e))
        });
        let runs: Vec<_> = runs.into_iter().map(|r| (r.0 - p, r.1 - p, r.2)).collect();
        paragraph(&a, &mut styles, p, &t, &runs, &mut y, &mut new);
        p += t.len();
    }
    let ends_open = n == 0 || look(storage, |r| is_break(r.text[n - 1]));
    let old_next = lm(o, |l| {
        let count = new.len();
        let next = l.lines.get(at).map(|x| x.frag.y);
        l.lines.splice(at..at, new);
        if let Some(q) = next {
            let dy = y - q;
            if dy != 0.0 {
                for x in &mut l.lines[at + count..] {
                    x.frag.y += dy;
                    x.used.y += dy;
                }
            }
        }
        l.dirty = None;
        l.extra = None;
        next
    });
    let _ = (old_next, top);
    let bottom = lm(o, |l| l.lines.last().map_or(0.0, |x| x.frag.y + x.frag.h));
    if ends_open {
        let d = if n > 0 { look(storage, |r| r.at(n - 1).1) } else { let v = wk(tc, "view"); if v != 0 { super::textview::typing(v) } else { 0 } };
        let m = metrics(styles.get(d).font);
        let r = a.proposed(n, bottom, m.asc + m.desc);
        let r = Rect { y: bottom, h: m.asc + m.desc, ..r };
        let u = Rect { w: 2.0 * a.pad, ..r };
        msg!(o, "setExtraLineFragmentRect:usedRect:textContainer:", (r => Rect, u => Rect, tc => Id) -> ());
    }
    lm(o, |l| l.busy = false);
    if responds(a.del, sel!("layoutManager:didCompleteLayoutForTextContainer:atEnd:")) {
        msg!(a.del, "layoutManager:didCompleteLayoutForTextContainer:atEnd:", (o => Id, tc => Id, 1 => i8) -> ());
    }
    pool_pop(pool);
    true
}
fn with_lines<R>(o: Id, f: impl FnOnce(&Lm) -> R) -> R {
    ensure(o);
    lm(o, |l| f(l))
}
fn len(o: Id) -> usize {
    match wk(o, "storage") {
        0 => 0,
        s => look(s, |r| r.text.len()),
    }
}
pub fn lines<R>(o: Id, f: impl FnOnce(&[Line], Option<(Rect, Rect)>) -> R) -> R {
    with_lines(o, |l| f(&l.lines, l.extra))
}
/// Right and lower edge of the laid out text.
pub fn extent(o: Id) -> Size {
    with_lines(o, |l| {
        let mut z = Size::default();
        for x in &l.lines {
            z.w = z.w.max(x.used.x + x.used.w);
            z.h = x.frag.y + x.frag.h;
        }
        if let Some((r, u)) = l.extra {
            z = Size { w: z.w.max(u.x + u.w), h: r.y + r.h };
        }
        z
    })
}
/// Visible stretches of a character range: one rectangle for each line.
pub fn rects(o: Id, r: Range, full: bool) -> Vec<Rect> {
    let (a, b) = (r.loc, r.loc + r.len);
    with_lines(o, |l| {
        let mut v = Vec::new();
        for x in &l.lines[l.line(a).min(l.lines.len())..] {
            if x.start >= b && b > a || x.start > b {
                break;
            }
            let left = x.x(a.max(x.start));
            let right = if full && b > x.vis && (b > x.end || x.vis < x.end) { x.frag.x + x.frag.w } else { x.x(b.min(x.vis)) };
            v.push(Rect { x: left, y: x.frag.y, w: (right - left).max(0.0), h: x.frag.h });
            if b <= x.end {
                break;
            }
        }
        if v.is_empty()
            && let Some((e, _)) = l.extra
            && a >= l.lines.last().map_or(0, |x| x.end)
        {
            v.push(Rect { x: e.x + l.conts.first().map_or(5.0, |_| 5.0), y: e.y, w: 0.0, h: e.h });
        }
        v
    })
}
fn union(v: &[Rect]) -> Rect {
    let Some(&f) = v.first() else { return Rect::default() };
    v.iter().fold(f, |a, b| {
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        Rect { x, y, w: (a.x + a.w).max(b.x + b.w) - x, h: (a.y + a.h).max(b.y + b.h) - y }
    })
}
/// Character at a point and how far into it.
pub fn at_point(o: Id, p: Point) -> (usize, f64) {
    let n = len(o);
    with_lines(o, |l| {
        if let Some((e, _)) = l.extra
            && p.y >= e.y
        {
            return (n, 0.0);
        }
        let i = l.lines.partition_point(|x| x.frag.y + x.frag.h <= p.y);
        match l.lines.get(i).or(l.lines.last()) {
            Some(x) => {
                let (c, f) = x.hit(p.x);
                // right of a line: before its line break
                if f >= 1.0 && c + 1 >= x.vis && x.vis < x.end { (x.vis, 0.0) } else { (c, f) }
            }
            None => (0, 0.0),
        }
    })
}
fn visible(o: Id, r: Rect) -> Range {
    with_lines(o, |l| {
        let a = l.lines.partition_point(|x| x.frag.y + x.frag.h <= r.y);
        let b = l.lines.partition_point(|x| x.frag.y < r.y + r.h);
        if a >= b {
            return Range { loc: l.lines.get(a).map_or(l.lines.last().map_or(0, |x| x.end), |x| x.start), len: 0 };
        }
        Range { loc: l.lines[a].start, len: l.lines[b - 1].end - l.lines[a].start }
    })
}
fn changed(o: Id) {
    for c in lm(o, |l| l.conts.clone()) {
        let v = wk(c, "view");
        if v != 0 {
            super::textview::layout_changed(v);
        }
    }
}

extern "sysv64" fn lm_init(o: Id, _s: Sel) -> Id {
    lm(o, |_| ());
    o
}
extern "sysv64" fn lm_storage(o: Id, _s: Sel) -> Id {
    wk(o, "storage")
}
extern "sysv64" fn lm_set_storage(o: Id, _s: Sel, st: Id) {
    set_wk(o, "storage", st);
    lm(o, |l| {
        l.clear();
        l.temp = 0
    });
    changed(o);
}
extern "sysv64" fn lm_replace_storage(o: Id, _s: Sel, st: Id) {
    let old = wk(o, "storage");
    retain(o);
    if old != 0 {
        for x in array_items(get(old, "lms")) {
            send1(old, sel!("removeLayoutManager:"), x);
            send1(st, sel!("addLayoutManager:"), x);
        }
    } else {
        send1(st, sel!("addLayoutManager:"), o);
    }
    release(o);
}
extern "sysv64" fn lm_conts(o: Id, _s: Sel) -> Id {
    arr(&lm(o, |l| l.conts.clone()))
}
extern "sysv64" fn lm_add_cont(o: Id, s: Sel, c: Id) {
    lm_insert_cont(o, s, c, usize::MAX)
}
extern "sysv64" fn lm_insert_cont(o: Id, _s: Sel, c: Id, at: usize) {
    let v = lm(o, |l| {
        let at = at.min(l.conts.len());
        l.conts.insert(at, c);
        l.clear();
        l.conts.clone()
    });
    put(o, "conts", arr(&v));
    send1(c, sel!("setLayoutManager:"), o);
}
extern "sysv64" fn lm_remove_cont(o: Id, _s: Sel, at: usize) {
    let (c, v) = lm(o, |l| {
        let c = if at < l.conts.len() { l.conts.remove(at) } else { 0 };
        l.clear();
        (c, l.conts.clone())
    });
    if c != 0 {
        send1(c, sel!("setLayoutManager:"), 0);
    }
    put(o, "conts", arr(&v));
}
extern "sysv64" fn lm_geometry(o: Id, _s: Sel, _c: Id) {
    lm(o, |l| l.clear());
    changed(o);
}
extern "sysv64" fn lm_first_view(o: Id, _s: Sel) -> Id {
    lm(o, |l| l.conts.clone()).into_iter().map(|c| wk(c, "view")).find(|v| *v != 0).unwrap_or(0)
}
extern "sysv64" fn lm_process(o: Id, _s: Sel, _st: Id, mask: usize, r: Range, delta: isize, _inv: Range) {
    let old = (r.len as isize - delta).max(0) as usize;
    let temp = lm(o, |l| {
        l.invalidate(r.loc, r.loc + old, if mask & 2 != 0 { delta } else { 0 });
        l.temp
    });
    if mask & 2 != 0 && temp != 0 {
        super::rich::fill(temp, r.loc, old, r.len);
    }
    for c in lm(o, |l| l.conts.clone()) {
        let v = wk(c, "view");
        if v != 0 && mask & 2 != 0 {
            super::textview::text_edited(v, r.loc, old, r.len);
        }
    }
    changed(o);
}
extern "sysv64" fn lm_extra_set(o: Id, _s: Sel, r: Rect, u: Rect, _c: Id) {
    lm(o, |l| l.extra = Some((r, u)))
}
extern "sysv64" fn lm_extra(o: Id, _s: Sel) -> Rect {
    with_lines(o, |l| l.extra).unwrap_or_default().0
}
extern "sysv64" fn lm_extra_used(o: Id, _s: Sel) -> Rect {
    with_lines(o, |l| l.extra).unwrap_or_default().1
}
extern "sysv64" fn lm_extra_cont(o: Id, _s: Sel) -> Id {
    with_lines(o, |l| if l.extra.is_some() { l.conts.first().copied().unwrap_or(0) } else { 0 })
}
extern "sysv64" fn lm_used(o: Id, _s: Sel, _c: Id) -> Rect {
    let z = extent(o);
    Rect { x: 0.0, y: 0.0, w: z.w, h: z.h }
}
extern "sysv64" fn lm_len(o: Id, _s: Sel) -> usize {
    len(o)
}
extern "sysv64" fn lm_same(_o: Id, _s: Sel, i: usize) -> usize {
    i
}
extern "sysv64" fn lm_valid(o: Id, _s: Sel, i: usize) -> i8 {
    (i < len(o)) as i8
}
extern "sysv64" fn lm_same_range(o: Id, _s: Sel, r: Range, p: *mut Range) -> Range {
    let n = len(o);
    let loc = r.loc.min(n);
    let r = Range { loc, len: r.len.min(n - loc) };
    out_range(p, r);
    r
}
extern "sysv64" fn lm_cont_range(o: Id, _s: Sel, _c: Id) -> Range {
    Range { loc: 0, len: len(o) }
}
extern "sysv64" fn lm_cont_at(o: Id, _s: Sel, _i: usize, p: *mut Range) -> Id {
    out_range(p, Range { loc: 0, len: len(o) });
    lm(o, |l| l.conts.first().copied().unwrap_or(0))
}
fn line_at(o: Id, i: usize) -> Option<Line> {
    with_lines(o, |l| l.lines.get(l.line(i)).or(l.lines.last()).cloned())
}
extern "sysv64" fn lm_frag(o: Id, _s: Sel, i: usize, p: *mut Range) -> Rect {
    let Some(l) = line_at(o, i) else { return lm_extra(o, 0) };
    out_range(p, Range { loc: l.start, len: l.end - l.start });
    l.frag
}
extern "sysv64" fn lm_frag_used(o: Id, _s: Sel, i: usize, p: *mut Range) -> Rect {
    let Some(l) = line_at(o, i) else { return lm_extra_used(o, 0) };
    out_range(p, Range { loc: l.start, len: l.end - l.start });
    l.used
}
extern "sysv64" fn lm_location(o: Id, _s: Sel, i: usize) -> Point {
    line_at(o, i).map_or(Point::default(), |l| Point { x: l.x(i) - l.frag.x, y: l.base })
}
extern "sysv64" fn lm_base_delta(_o: Id, _s: Sel, _i: usize) -> f64 {
    0.0
}
extern "sysv64" fn lm_bounding(o: Id, _s: Sel, r: Range, _c: Id) -> Rect {
    union(&rects(o, r, false))
}
extern "sysv64" fn lm_visible(o: Id, _s: Sel, r: Rect, _c: Id) -> Range {
    visible(o, r)
}
extern "sysv64" fn lm_at(o: Id, _s: Sel, p: Point, _c: Id, part: *mut f64) -> usize {
    let (i, f) = at_point(o, p);
    if !part.is_null() {
        // SAFETY: optional guest out-pointer.
        unsafe { part.write(f) };
    }
    i.min(len(o).saturating_sub(1))
}
extern "sysv64" fn lm_at2(o: Id, s: Sel, p: Point, c: Id) -> usize {
    lm_at(o, s, p, c, std::ptr::null_mut())
}
extern "sysv64" fn lm_fraction(o: Id, _s: Sel, p: Point, _c: Id) -> f64 {
    at_point(o, p).1
}
fn rect_array(o: Id, v: Vec<Rect>, n: *mut usize) -> *const Rect {
    if !n.is_null() {
        // SAFETY: guest out-pointer.
        unsafe { n.write(v.len()) };
    }
    // the array lives until the next question, like the original
    let bytes: Vec<u8> = v.iter().flat_map(|r| [r.x, r.y, r.w, r.h]).flat_map(|x| x.to_ne_bytes()).collect();
    let d = crate::macrt::objc::sysfw::data_ar(bytes);
    put(o, "rects", d);
    send0(d, sel!("bytes")) as *const Rect
}
extern "sysv64" fn lm_rect_array(o: Id, _s: Sel, r: Range, _sel: Range, _c: Id, n: *mut usize) -> *const Rect {
    rect_array(o, rects(o, r, true), n)
}
/// Calls a block with a rectangle and a stop flag.
fn rect_block(b: usize, r: Rect, extra: Option<(Rect, Id, Range)>) -> bool {
    let mut stop = 0u8;
    // SAFETY: blocks of the guest with the documented signatures.
    unsafe {
        let f = *((b + 16) as *const usize);
        match extra {
            None => std::mem::transmute::<usize, extern "sysv64" fn(usize, Rect, *mut u8)>(f)(b, r, &mut stop),
            Some((u, c, g)) => std::mem::transmute::<usize, extern "sysv64" fn(usize, Rect, Rect, Id, Range, *mut u8)>(f)(b, r, u, c, g, &mut stop),
        }
    }
    stop == 0
}
extern "sysv64" fn lm_enum_rects(o: Id, _s: Sel, r: Range, inside: Range, _c: Id, b: usize) {
    let full = inside.loc < i64::MAX as usize && inside.len > 0;
    for x in rects(o, r, full) {
        if !rect_block(b, x, None) {
            break;
        }
    }
}
extern "sysv64" fn lm_enum_lines(o: Id, _s: Sel, r: Range, b: usize) {
    let (v, c) = with_lines(o, |l| {
        let a = l.line(r.loc).min(l.lines.len());
        let v: Vec<(Rect, Rect, Range)> = l.lines[a..].iter().take_while(|x| x.start < r.loc + r.len.max(1)).map(|x| (x.frag, x.used, Range { loc: x.start, len: x.end - x.start })).collect();
        (v, l.conts.first().copied().unwrap_or(0))
    });
    for (f, u, g) in v {
        if !rect_block(b, f, Some((u, c, g))) {
            break;
        }
    }
}
extern "sysv64" fn lm_insertions(o: Id, _s: Sel, i: usize, _alt: i8, _disp: i8, pos: *mut f64, idx: *mut usize) -> usize {
    let Some(l) = line_at(o, i) else { return 0 };
    let n = l.vis - l.start + 1;
    for k in 0..n {
        // SAFETY: the guest provides room for a line's characters.
        unsafe {
            if !pos.is_null() {
                pos.add(k).write(l.xs[k] as f64);
            }
            if !idx.is_null() {
                idx.add(k).write(l.start + k);
            }
        }
    }
    n
}
extern "sysv64" fn lm_glyphs(o: Id, _s: Sel, r: Range, g: *mut u16, props: *mut isize, chars: *mut usize, bidi: *mut u8) -> usize {
    let t = look(wk(o, "storage"), |x| x.text.get(r.loc..r.loc + r.len).map(<[u16]>::to_vec)).unwrap_or_default();
    for (k, c) in t.iter().enumerate() {
        // SAFETY: the guest provides room for the whole range.
        unsafe {
            if !g.is_null() {
                g.add(k).write(*c);
            }
            if !props.is_null() {
                props.add(k).write(if *c < 0x20 { 4 } else { 0 });
            }
            if !chars.is_null() {
                chars.add(k).write(r.loc + k);
            }
            if !bidi.is_null() {
                bidi.add(k).write(0);
            }
        }
    }
    t.len()
}
extern "sysv64" fn lm_glyph_prop(o: Id, _s: Sel, i: usize) -> isize {
    if look(wk(o, "storage"), |x| x.text.get(i).is_some_and(|c| *c < 0x20)) { 4 } else { 0 }
}
extern "sysv64" fn lm_glyph_at(o: Id, _s: Sel, i: usize) -> u16 {
    look(wk(o, "storage"), |x| x.text.get(i).copied()).unwrap_or(0)
}
extern "sysv64" fn lm_line_height(_o: Id, _s: Sel, f: Id) -> f64 {
    let m = metrics(font_spec(f));
    m.asc + m.desc
}
extern "sysv64" fn lm_line_base(_o: Id, _s: Sel, f: Id) -> f64 {
    metrics(font_spec(f)).asc
}
extern "sysv64" fn lm_ensure(o: Id, _s: Sel) {
    ensure(o);
}
extern "sysv64" fn lm_inv_layout(o: Id, _s: Sel, r: Range, p: *mut Range) {
    lm(o, |l| if r.loc == 0 && r.len >= l.lines.last().map_or(0, |x| x.end) { l.clear() } else { l.invalidate(r.loc, r.loc + r.len, 0) });
    out_range(p, r);
    changed(o);
}
extern "sysv64" fn lm_inv_glyphs(o: Id, s: Sel, r: Range, _delta: isize, p: *mut Range) {
    lm_inv_layout(o, s, r, p)
}
extern "sysv64" fn lm_inv_display(o: Id, _s: Sel, _r: Range) {
    for c in lm(o, |l| l.conts.clone()) {
        more::repaint(wk(c, "view"));
    }
}

// temporary attributes

fn temp(o: Id) -> Id {
    let t = lm(o, |l| l.temp);
    if t != 0 {
        return t;
    }
    let t = make("NSMutableAttributedString");
    super::rich::fill(t, 0, 0, len(o));
    put(o, "temp", t);
    lm(o, |l| l.temp = t);
    t
}
fn clipped(o: Id, r: Range) -> Range {
    let n = len(o);
    let loc = r.loc.min(n);
    Range { loc, len: r.len.min(n - loc) }
}
extern "sysv64" fn tmp_add(o: Id, s: Sel, k: Id, v: Id, r: Range) {
    let r = clipped(o, r);
    send4(temp(o), sel!("addAttribute:value:range:"), k, v, r.loc, r.len);
    lm_inv_display(o, s, r);
}
extern "sysv64" fn tmp_add_all(o: Id, s: Sel, d: Id, r: Range) {
    let r = clipped(o, r);
    send3(temp(o), sel!("addAttributes:range:"), d, r.loc, r.len);
    lm_inv_display(o, s, r);
}
extern "sysv64" fn tmp_set(o: Id, s: Sel, d: Id, r: Range) {
    let r = clipped(o, r);
    send3(temp(o), sel!("setAttributes:range:"), d, r.loc, r.len);
    lm_inv_display(o, s, r);
}
extern "sysv64" fn tmp_remove(o: Id, s: Sel, k: Id, r: Range) {
    if lm(o, |l| l.temp) == 0 {
        return;
    }
    let r = clipped(o, r);
    send3(temp(o), sel!("removeAttribute:range:"), k, r.loc, r.len);
    lm_inv_display(o, s, r);
}
/// During an edit the temporary attributes are still as long as the old text: nothing past their end.
fn tmp_past(o: Id, i: usize, p: *mut Range, end: usize) -> bool {
    let n = look(temp(o), |r| r.text.len());
    if i < n {
        return false;
    }
    if !p.is_null() {
        // SAFETY: out-pointer of the guest.
        unsafe { p.write_unaligned(Range { loc: i, len: end.saturating_sub(i).max(1) }) };
    }
    true
}
extern "sysv64" fn tmp_at(o: Id, _s: Sel, i: usize, p: *mut Range) -> Id {
    if tmp_past(o, i, p, len(o)) {
        return 0;
    }
    send2(temp(o), sel!("attributesAtIndex:effectiveRange:"), i, p as usize)
}
extern "sysv64" fn tmp_at_long(o: Id, _s: Sel, i: usize, p: *mut Range, r: Range) -> Id {
    if tmp_past(o, i, p, r.loc + r.len) {
        return 0;
    }
    let r = clipped(o, r);
    send4(temp(o), sel!("attributesAtIndex:longestEffectiveRange:inRange:"), i, p as usize, r.loc, r.len)
}
extern "sysv64" fn tmp_one(o: Id, _s: Sel, k: Id, i: usize, p: *mut Range) -> Id {
    if tmp_past(o, i, p, len(o)) {
        return 0;
    }
    send3(temp(o), sel!("attribute:atIndex:effectiveRange:"), k, i, p as usize)
}
extern "sysv64" fn tmp_one_long(o: Id, _s: Sel, k: Id, i: usize, p: *mut Range, r: Range) -> Id {
    if tmp_past(o, i, p, r.loc + r.len) {
        return 0;
    }
    let r = clipped(o, r);
    msg!(temp(o), "attribute:atIndex:longestEffectiveRange:inRange:", (k => Id, i => usize, p => *mut Range, r => Range) -> Id)
}

// ---------------------------------------------------------------- drawing

/// Text whose characters start at the given places (user space), on a base line.
pub fn draw_chars(t: &[u16], xs: &[f64], y: f64, f: FontSpec, c: [f64; 4]) {
    if t.is_empty() {
        return;
    }
    let c = if c[3] < 1.0 { [0, 1, 2, 3].map(|i| if i < 3 { c[i] * c[3] + 1.0 - c[3] } else { 1.0 }) } else { c };
    quartz::with_ctx(|g| {
        let px: Vec<i32> = xs.iter().map(|x| g.px_rect(Rect { x: *x, y, w: 0.0, h: 0.0 }).left).collect();
        let dx: Vec<i32> = px.windows(2).map(|w| w[1] - w[0]).collect();
        let top = g.px_rect(Rect { x: 0.0, y, w: 0.0, h: 0.0 }).top;
        g.clip_gdi(true);
        // SAFETY: text drawing into the active paint DC; font and alignment restored afterwards.
        unsafe {
            let hdc = g.hdc as HDC;
            let of = SelectObject(hdc, win::font(f.size, f.bold, f.mono, g.scale()) as HGDIOBJ);
            SetBkMode(hdc, 1);
            SetTextColor(hdc, win::rgb(c));
            let oa = SetTextAlign(hdc, 24); // TA_BASELINE
            ExtTextOutW(hdc, px[0], top, 0, std::ptr::null(), t.as_ptr(), t.len() as u32, dx.as_ptr());
            SetTextAlign(hdc, oa);
            SelectObject(hdc, of);
        }
        g.clip_gdi(false);
    });
}
fn fill(r: Rect, c: [f64; 4]) {
    send0(new_color_ar(c), sel!("set"));
    rect_fill(r);
}
/// Lines touched by a range (cloned, without the parts of long lines outside the window).
fn touched(o: Id, r: Range) -> Vec<Line> {
    with_lines(o, |l| {
        let a = l.line(r.loc).min(l.lines.len());
        l.lines[a..].iter().take_while(|x| x.start < r.loc + r.len).cloned().collect()
    })
}
extern "sysv64" fn lm_draw_glyphs(o: Id, _s: Sel, r: Range, p: Point) {
    let (st, tmp) = (wk(o, "storage"), lm(o, |l| l.temp));
    if st == 0 {
        return;
    }
    let view = lm_first_view(o, 0);
    let ink = if view != 0 { super::textview::ink(view) } else { [0.0, 0.0, 0.0, 1.0] };
    let mut styles = Styles::default();
    for l in touched(o, r) {
        let (a, b) = (l.start.max(r.loc), l.vis.min(r.loc + r.len));
        if a >= b {
            continue;
        }
        let y = p.y + l.frag.y + l.base;
        let runs = look(st, |x| x.within(a, b));
        let over = if tmp != 0 { look(tmp, |x| x.within(a, b)) } else { Vec::new() };
        for (s, e, d) in runs {
            let base = styles.get(d).clone();
            // pieces with the same temporary attributes
            let mut cuts: Vec<(usize, usize, Id)> = over.iter().filter(|t| t.0 < e && t.1 > s).map(|t| (t.0.max(s), t.1.min(e), t.2)).collect();
            if cuts.is_empty() {
                cuts.push((s, e, 0));
            }
            let text = look(st, |x| x.text[s..e].to_vec());
            for (u, v, t) in cuts {
                let mut z = base.clone();
                if t != 0 {
                    let q = styles.get(t);
                    z.color = q.color.or(z.color);
                    z.under = if q.under != 0 { q.under } else { z.under };
                }
                let c = z.color.unwrap_or(ink);
                // control characters and attachments are not drawn as text
                let mut i = u;
                while i < v {
                    let ch = text[i - s];
                    if ch == 0xFFFC && z.attach != 0 {
                        let b = attachment_size(z.attach);
                        let img = send0(z.attach, sel!("image"));
                        if img != 0 {
                            let to = Rect { x: p.x + l.x(i), y: y - b.y - b.h, w: b.w, h: b.h };
                            msg!(img, "drawInRect:fromRect:operation:fraction:respectFlipped:hints:", (to => Rect, Rect::default() => Rect, 2 => u64, 1.0 => f64, 1 => i8, 0 => Id) -> ());
                        }
                        i += 1;
                        continue;
                    }
                    if ch < 0x20 {
                        i += 1;
                        continue;
                    }
                    let n = text[i - s..v - s].iter().position(|c| *c < 0x20 || *c == 0xFFFC && z.attach != 0).map_or(v, |k| i + k).min(i + 4000);
                    let xs: Vec<f64> = (i..=n).map(|k| p.x + l.x(k)).collect();
                    draw_chars(&text[i - s..n - s], &xs, y - z.base, z.font, c);
                    i = n;
                }
                for (on, at) in [(z.under, y + 1.5), (z.strike, y - metrics(z.font).asc * 0.3)] {
                    if on != 0 {
                        let (x0, x1) = (p.x + l.x(u), p.x + l.x(v));
                        fill(Rect { x: x0, y: at, w: x1 - x0, h: if on & 2 != 0 { 2.0 } else { 1.0 } }, c);
                    }
                }
            }
        }
    }
}
extern "sysv64" fn lm_draw_back(o: Id, _s: Sel, r: Range, p: Point) {
    let (st, tmp) = (wk(o, "storage"), lm(o, |l| l.temp));
    if st == 0 {
        return;
    }
    let mut styles = Styles::default();
    for src in [st, tmp] {
        if src == 0 {
            continue;
        }
        for (a, b, d) in look(src, |x| x.within(r.loc, r.loc + r.len)) {
            if let Some(c) = styles.get(d).back {
                paint_back(o, Range { loc: a, len: b - a }, p, c, false);
            }
        }
    }
    let v = lm_first_view(o, 0);
    if v != 0 {
        let c = super::textview::selection_color(v);
        for q in super::textview::selected(v) {
            let (a, b) = (q.loc.max(r.loc), (q.loc + q.len).min(r.loc + r.len));
            if a < b {
                paint_back(o, Range { loc: a, len: b - a }, p, c, true);
            }
        }
    }
}
fn paint_back(o: Id, r: Range, p: Point, c: [f64; 4], full: bool) {
    let v: Vec<Rect> = rects(o, r, full).into_iter().map(|q| Rect { x: q.x + p.x, y: q.y + p.y, ..q }).collect();
    send0(new_color_ar(c), sel!("set"));
    msg!(o, "fillBackgroundRectArray:count:forCharacterRange:color:", (v.as_ptr() => *const Rect, v.len() => usize, r => Range, new_color_ar(c) => Id) -> ());
}
extern "sysv64" fn lm_fill_rects(_o: Id, _s: Sel, v: *const Rect, n: usize, _r: Range, _c: Id) {
    for i in 0..n {
        // SAFETY: array of `n` rectangles from the caller.
        rect_fill(unsafe { v.add(i).read_unaligned() });
    }
}

// ---------------------------------------------------------------- attachments, tab stops

extern "sysv64" fn at_init(o: Id, _s: Sel, data: Id, ty: Id) -> Id {
    set_prop(o, "contents", data);
    set_prop(o, "fileType", ty);
    o
}
extern "sysv64" fn at_bounds(o: Id, _s: Sel) -> Rect {
    any(o, |r: &mut Rect| *r).unwrap_or_default()
}
extern "sysv64" fn at_set_bounds(o: Id, _s: Sel, r: Rect) {
    set_any(o, r)
}
extern "sysv64" fn as_attachment(_c: usize, _s: Sel, a: Id) -> Id {
    let d = ar(foundation::new_dict(&[(str_ar("NSAttachmentAttributeName"), a)]));
    super::rich::new_rich("NSAttributedString", rich::Rich::new(vec![0xFFFC], d))
}
extern "sysv64" fn tab_init(o: Id, _s: Sel, _align: i64, at: f64, _opts: Id) -> Id {
    set_any(o, at);
    o
}
extern "sysv64" fn tab_init_type(o: Id, _s: Sel, _ty: u64, at: f64) -> Id {
    set_any(o, at);
    o
}
extern "sysv64" fn tab_at(o: Id, _s: Sel) -> f64 {
    any(o, |x: &mut f64| *x).unwrap_or(0.0)
}

// ---------------------------------------------------------------- rulers

extern "sysv64" fn ru_init(o: Id, _s: Sel, sv: Id, dir: i64) -> Id {
    let o = send_id_rect(o, sel!("initWithFrame:"), Rect { x: 0.0, y: 0.0, w: 16.0, h: 16.0 });
    set_wk(o, "scroll", sv);
    set_prop(o, "orientation", crate::macrt::objc::sysfw::int(dir));
    msg!(o, "setRuleThickness:", (16.0 => f64) -> ());
    o
}
extern "sysv64" fn ru_scroll(o: Id, _s: Sel) -> Id {
    wk(o, "scroll")
}
extern "sysv64" fn ru_set_scroll(o: Id, _s: Sel, v: Id) {
    set_wk(o, "scroll", v)
}
extern "sysv64" fn ru_client(o: Id, _s: Sel) -> Id {
    wk(o, "client")
}
extern "sysv64" fn ru_set_client(o: Id, _s: Sel, v: Id) {
    set_wk(o, "client", v)
}
extern "sysv64" fn ru_thick(o: Id, _s: Sel) -> f64 {
    send_f64_0(o, sel!("ruleThickness")) + send_f64_0(o, sel!("reservedThicknessForMarkers")) + send_f64_0(o, sel!("reservedThicknessForAccessoryView"))
}
extern "sysv64" fn ru_set_thick(o: Id, _s: Sel, t: f64) {
    set_prop(o, "ruleThickness", foundation::num_ar(foundation::Num::D(t)));
    let w = vread(o, |d| d.window);
    if w != 0 {
        relayout(w);
    }
}
extern "sysv64" fn ru_draw(o: Id, _s: Sel, r: Rect) {
    msg!(o, "drawHashMarksAndLabelsInRect:", (r => Rect) -> ());
}
extern "sysv64" fn ru_flipped(o: Id, _s: Sel) -> i8 {
    let c = wk(o, "client");
    (c == 0 || send_bool0(c, sel!("isFlipped"))) as i8
}
/// Shown ruler left of the document of a scroll view.
pub fn ruler(sv: Id) -> Id {
    let on = |n: &str| num_of(prop(sv, n)).is_some_and(|n| n.i() != 0);
    if on("rulersVisible") && on("hasVerticalRuler") { prop(sv, "verticalRulerView") } else { 0 }
}
fn sync_ruler(sv: Id) {
    let v = prop(sv, "verticalRulerView");
    if v != 0 {
        if ruler(sv) == v {
            if vread(v, |d| d.superview) != sv {
                add_subview(sv, v);
            }
        } else if vread(v, |d| d.superview) == sv {
            remove_from_superview(v);
        }
    }
    let w = vread(sv, |d| d.window);
    if w != 0 {
        relayout(w);
    }
}
extern "sysv64" fn sv_set_ruler(sv: Id, _s: Sel, v: Id) {
    let old = prop(sv, "verticalRulerView");
    if old != 0 && old != v && vread(old, |d| d.superview) == sv {
        remove_from_superview(old);
    }
    set_prop(sv, "verticalRulerView", v);
    if v != 0 {
        set_wk(v, "scroll", sv);
    }
    sync_ruler(sv);
}
extern "sysv64" fn sv_rulers_on(sv: Id, _s: Sel, b: u64) {
    set_prop(sv, "rulersVisible", crate::macrt::objc::sysfw::int(on(b) as i64));
    sync_ruler(sv);
}
extern "sysv64" fn sv_has_ruler(sv: Id, _s: Sel, b: u64) {
    set_prop(sv, "hasVerticalRuler", crate::macrt::objc::sysfw::int(on(b) as i64));
    sync_ruler(sv);
}

pub fn extend(defs: &mut Vec<ClassDef>) {
    macro_rules! cls {
        ($name:literal : $sup:literal, class { $($c:literal => $cf:expr),* $(,)? } inst { $($i:literal => $if:expr),* $(,)? }) => {
            more::add(defs, $name, $sup, &[$(($c, crate::macrt::arm::sig::note(file!(), stringify!($cf), $cf as *const () as usize))),*], &[$(($i, crate::macrt::arm::sig::note(file!(), stringify!($if), $if as *const () as usize))),*]);
        };
    }
    cls!("NSTextStorage": "NSMutableAttributedString", class {} inst {
        "beginEditing" => ts_begin, "endEditing" => ts_end, "edited:range:changeInLength:" => ts_edited, "processEditing" => ts_process, "editedMask" => ts_mask, "editedRange" => ts_range,
        "changeInLength" => ts_delta, "layoutManagers" => ts_lms, "addLayoutManager:" => ts_add_lm, "removeLayoutManager:" => ts_remove_lm, "delegate" => g_delegate, "setDelegate:" => s_delegate,
        "font" => ts_font, "setFont:" => ts_set_font, "setForegroundColor:" => ts_set_color, "fixesAttributesLazily" => yes, "ensureAttributesAreFixedInRange:" => nothing, "invalidateAttributesInRange:" => nothing,
    });
    cls!("NSTextContainer": "NSObject", class {} inst {
        "init" => tc_init0, "initWithSize:" => tc_init, "initWithContainerSize:" => tc_init, "size" => tc_size, "setSize:" => tc_set_size, "containerSize" => tc_size, "setContainerSize:" => tc_set_size,
        "lineFragmentPadding" => tc_pad, "setLineFragmentPadding:" => tc_set_pad, "widthTracksTextView" => tc_track_w, "setWidthTracksTextView:" => tc_set_track_w,
        "heightTracksTextView" => tc_track_h, "setHeightTracksTextView:" => tc_set_track_h, "layoutManager" => tc_lm, "setLayoutManager:" => tc_set_lm, "textView" => tc_view, "setTextView:" => tc_set_view,
        "lineFragmentRectForProposedRect:atIndex:writingDirection:remainingRect:" => tc_proposed, "isSimpleRectangularTextContainer" => yes,
    });
    props(defs, "NSTextContainer", "NSObject", &[("exclusionPaths", 'o'), ("lineBreakMode maximumNumberOfLines", 'i')]);
    cls!("NSLayoutManager": "NSObject", class {} inst {
        "init" => lm_init, "textStorage" => lm_storage, "setTextStorage:" => lm_set_storage, "attributedString" => lm_storage, "replaceTextStorage:" => lm_replace_storage, "delegate" => g_delegate, "setDelegate:" => s_delegate,
        "textContainers" => lm_conts, "addTextContainer:" => lm_add_cont, "insertTextContainer:atIndex:" => lm_insert_cont, "removeTextContainerAtIndex:" => lm_remove_cont, "textContainerChangedGeometry:" => lm_geometry,
        "textContainerChangedTextView:" => nothing, "firstTextView" => lm_first_view, "textViewForBeginningOfSelection" => lm_first_view,
        "processEditingForTextStorage:edited:range:changeInLength:invalidatedRange:" => lm_process,
        "setExtraLineFragmentRect:usedRect:textContainer:" => lm_extra_set, "extraLineFragmentRect" => lm_extra, "extraLineFragmentUsedRect" => lm_extra_used, "extraLineFragmentTextContainer" => lm_extra_cont,
        "usedRectForTextContainer:" => lm_used, "numberOfGlyphs" => lm_len, "characterIndexForGlyphAtIndex:" => lm_same, "glyphIndexForCharacterAtIndex:" => lm_same, "isValidGlyphIndex:" => lm_valid,
        "glyphRangeForCharacterRange:actualCharacterRange:" => lm_same_range, "characterRangeForGlyphRange:actualGlyphRange:" => lm_same_range, "glyphRangeForTextContainer:" => lm_cont_range,
        "textContainerForGlyphAtIndex:effectiveRange:" => lm_cont_at, "textContainerForGlyphAtIndex:effectiveRange:withoutAdditionalLayout:" => lm_cont_at,
        "lineFragmentRectForGlyphAtIndex:effectiveRange:" => lm_frag, "lineFragmentRectForGlyphAtIndex:effectiveRange:withoutAdditionalLayout:" => lm_frag,
        "lineFragmentUsedRectForGlyphAtIndex:effectiveRange:" => lm_frag_used, "lineFragmentUsedRectForGlyphAtIndex:effectiveRange:withoutAdditionalLayout:" => lm_frag_used,
        "locationForGlyphAtIndex:" => lm_location, "boundingRectForGlyphRange:inTextContainer:" => lm_bounding, "glyphRangeForBoundingRect:inTextContainer:" => lm_visible,
        "glyphRangeForBoundingRectWithoutAdditionalLayout:inTextContainer:" => lm_visible, "glyphIndexForPoint:inTextContainer:fractionOfDistanceThroughGlyph:" => lm_at, "glyphIndexForPoint:inTextContainer:" => lm_at2,
        "characterIndexForPoint:inTextContainer:fractionOfDistanceBetweenInsertionPoints:" => lm_at, "fractionOfDistanceThroughGlyphForPoint:inTextContainer:" => lm_fraction,
        "rectArrayForCharacterRange:withinSelectedCharacterRange:inTextContainer:rectCount:" => lm_rect_array, "rectArrayForGlyphRange:withinSelectedGlyphRange:inTextContainer:rectCount:" => lm_rect_array,
        "enumerateEnclosingRectsForGlyphRange:withinSelectedGlyphRange:inTextContainer:usingBlock:" => lm_enum_rects, "enumerateLineFragmentsForGlyphRange:usingBlock:" => lm_enum_lines,
        "getLineFragmentInsertionPointsForCharacterAtIndex:alternatePositions:inDisplayOrder:positions:characterIndexes:" => lm_insertions,
        "getGlyphsInRange:glyphs:properties:characterIndexes:bidiLevels:" => lm_glyphs, "propertyForGlyphAtIndex:" => lm_glyph_prop, "CGGlyphAtIndex:" => lm_glyph_at, "glyphAtIndex:" => lm_glyph_at,
        "defaultLineHeightForFont:" => lm_line_height, "defaultBaselineOffsetForFont:" => lm_line_base, "baselineOffsetForGlyphAtIndex:" => lm_base_delta,
        "ensureLayoutForCharacterRange:" => lm_ensure, "ensureLayoutForGlyphRange:" => lm_ensure, "ensureLayoutForTextContainer:" => lm_ensure, "ensureLayoutForBoundingRect:inTextContainer:" => lm_ensure,
        "ensureGlyphsForCharacterRange:" => lm_ensure, "ensureGlyphsForGlyphRange:" => lm_ensure, "firstUnlaidCharacterIndex" => lm_len, "firstUnlaidGlyphIndex" => lm_len,
        "invalidateLayoutForCharacterRange:actualCharacterRange:" => lm_inv_layout, "invalidateGlyphsForCharacterRange:changeInLength:actualCharacterRange:" => lm_inv_glyphs,
        "invalidateDisplayForCharacterRange:" => lm_inv_display, "invalidateDisplayForGlyphRange:" => lm_inv_display,
        "addTemporaryAttribute:value:forCharacterRange:" => tmp_add, "addTemporaryAttributes:forCharacterRange:" => tmp_add_all, "setTemporaryAttributes:forCharacterRange:" => tmp_set,
        "removeTemporaryAttribute:forCharacterRange:" => tmp_remove, "temporaryAttributesAtCharacterIndex:effectiveRange:" => tmp_at, "temporaryAttributesAtCharacterIndex:longestEffectiveRange:inRange:" => tmp_at_long,
        "temporaryAttribute:atCharacterIndex:effectiveRange:" => tmp_one, "temporaryAttribute:atCharacterIndex:longestEffectiveRange:inRange:" => tmp_one_long,
        "drawGlyphsForGlyphRange:atPoint:" => lm_draw_glyphs, "drawBackgroundForGlyphRange:atPoint:" => lm_draw_back, "fillBackgroundRectArray:count:forCharacterRange:color:" => lm_fill_rects,
    });
    props(defs, "NSLayoutManager", "NSObject", &[
        ("usesFontLeading allowsNonContiguousLayout hasNonContiguousLayout backgroundLayoutEnabled showsInvisibleCharacters showsControlCharacters usesDefaultHyphenation limitsLayoutForSuspiciousContents", 'b'),
        ("typesetterBehavior", 'i'), ("typesetter", 'o'),
    ]);
    cls!("NSTextAttachment": "NSObject", class {} inst { "initWithData:ofType:" => at_init, "bounds" => at_bounds, "setBounds:" => at_set_bounds });
    props(defs, "NSTextAttachment", "NSObject", &[("image contents fileType fileWrapper attachmentCell", 'o'), ("lineLayoutPadding", 'f')]);
    cls!("NSAttributedString": "NSObject", class { "attributedStringWithAttachment:" => as_attachment } inst {});
    cls!("NSTextTab": "NSObject", class {} inst { "initWithTextAlignment:location:options:" => tab_init, "initWithType:location:" => tab_init_type, "location" => tab_at });
    cls!("NSRulerView": "NSView", class {} inst {
        "initWithScrollView:orientation:" => ru_init, "scrollView" => ru_scroll, "setScrollView:" => ru_set_scroll, "clientView" => ru_client, "setClientView:" => ru_set_client,
        "requiredThickness" => ru_thick, "setRuleThickness:" => ru_set_thick, "drawRect:" => ru_draw, "drawHashMarksAndLabelsInRect:" => nothing_r, "isFlipped" => ru_flipped, "invalidateHashMarks" => nil,
    });
    props(defs, "NSRulerView", "NSView", &[("ruleThickness reservedThicknessForMarkers reservedThicknessForAccessoryView originOffset", 'f'), ("orientation", 'i'), ("markers accessoryView measurementUnits", 'o')]);
    cls!("NSScrollView": "NSView", class {} inst { "setVerticalRulerView:" => sv_set_ruler, "setRulersVisible:" => sv_rulers_on, "setHasVerticalRuler:" => sv_has_ruler });
    props(defs, "NSScrollView", "NSView", &[("horizontalRulerView", 'o'), ("hasHorizontalRuler", 'b')]);
    for n in ["verticalRulerView", "rulersVisible", "hasVerticalRuler"] {
        let k = if n == "verticalRulerView" { 'o' } else { 'b' };
        getter(defs, n, k);
    }
}
/// Only the getter: the setter above does more.
fn getter(defs: &mut Vec<ClassDef>, n: &'static str, k: char) {
    let mut own = Vec::new();
    props(&mut own, "NSScrollView", "NSView", &[(n, k)]);
    let d = own.remove(0);
    let v: Vec<_> = d.imethods.into_iter().filter(|m| !m.0.starts_with("set")).collect();
    more::add(defs, "NSScrollView", "NSView", &[], &v);
}
/// Same attributes at both ends of an edit (for tests and typing).
pub fn same(a: Id, b: Id) -> bool {
    same_value(a, b)
}
#[allow(dead_code)]
fn all(o: Id) -> rich::Rich {
    rich(o)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn t(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }
    #[test]
    fn paragraphs_end_at_every_kind_of_break() {
        let s = t("ab\r\ncd\n\nx");
        assert_eq!((para_end(&s, 0), para_end(&s, 4), para_end(&s, 7), para_end(&s, 8)), ((2, 4), (6, 7), (7, 8), (9, 9)));
        assert_eq!((para_start(&s, 2), para_start(&s, 3), para_start(&s, 5), para_start(&s, 9)), (0, 0, 4, 8));
    }
    #[test]
    fn lines_break_at_words_and_wide_letters() {
        let s = t("ab cd-e 漢字");
        let v: Vec<usize> = (1..s.len()).filter(|i| may_break(&s, *i)).collect();
        assert_eq!(v, [3, 6, 8, 9]);
    }
    fn line(a: usize, b: usize, hard: bool) -> Line {
        Line { start: a, end: b, vis: b - hard as usize, xs: vec![0.0; b - a + 1], ..Default::default() }
    }
    #[test]
    fn an_edit_takes_out_whole_paragraphs_only() {
        let mut l = Lm { lines: vec![line(0, 5, true), line(5, 9, false), line(9, 12, true), line(12, 20, true)], ..Default::default() };
        l.invalidate(10, 10, 1);
        assert_eq!(l.dirty, Some((5, 13)));
        assert_eq!(l.lines.iter().map(|x| (x.start, x.end)).collect::<Vec<_>>(), [(0, 5), (13, 21)]);
        // a second change before the next layout
        l.invalidate(14, 15, -1);
        assert_eq!((l.dirty, l.lines.len()), (Some((5, 20)), 1));
    }
    #[test]
    fn a_point_finds_its_character() {
        let l = Line { start: 3, end: 6, vis: 6, xs: vec![5.0, 15.0, 25.0, 35.0], ..Default::default() };
        assert_eq!((l.hit(0.0).0, l.hit(17.0).0, l.hit(99.0)), (3, 4, (5, 1.0)));
        assert_eq!((l.x(4), l.x(50)), (15.0, 35.0));
    }
}
