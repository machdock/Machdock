//! NSTextView: shows, selects and edits the text of a text storage.

use super::rich::{Rich, look, rich, same_value};
use super::textkit::{self, msg, send4, set_wk, wk};
use super::*;
use crate::macrt::objc::foundation::array_items;
use crate::macrt::objc::sysfw::{arr, make, prop, props};
use std::sync::{LazyLock, Mutex};

const NONE: usize = i64::MAX as usize;

struct Tv {
    cont: Id,
    sel: Vec<Range>,
    /// Fixed and moving end of the selection.
    anchor: usize,
    head: usize,
    /// Place the caret wants to keep while it moves up and down.
    goal: Option<f64>,
    marked: Option<Range>,
    /// What a double (1) or triple click (2) selects.
    grain: i64,
    press: Range,
    inset: Size,
    min: Size,
    max: Size,
    tall: bool,
    wide: bool,
    fitting: bool,
    back: [f64; 4],
    caret: Option<[f64; 4]>,
    undo: bool,
    /// The last undo record may still grow.
    open: bool,
    began: bool,
    surrogate: u16,
}
static VIEWS: LazyLock<Mutex<HashMap<Id, Tv>>> = LazyLock::new(Default::default);

pub fn forget(o: Id) {
    VIEWS.lock().unwrap_or_else(|e| e.into_inner()).remove(&o);
}
fn known(o: Id) -> bool {
    VIEWS.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&o)
}
fn fresh(o: Id, cont: Id) {
    let t = Tv {
        cont,
        sel: vec![Range::default()],
        anchor: 0,
        head: 0,
        goal: None,
        marked: None,
        grain: 0,
        press: Range::default(),
        inset: Size::default(),
        min: Size::default(),
        max: Size { w: 1.0e7, h: 1.0e7 },
        tall: true,
        wide: false,
        fitting: false,
        back: [1.0; 4],
        caret: None,
        undo: false,
        open: false,
        began: false,
        surrogate: 0,
    };
    VIEWS.lock().unwrap_or_else(|e| e.into_inner()).insert(o, t);
}
fn tv<R>(o: Id, f: impl FnOnce(&mut Tv) -> R) -> R {
    if !known(o) {
        setup(o);
    }
    let mut g = VIEWS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_mut(&o).unwrap_or_else(|| fatal("NSTextView ohne Inhalt")))
}
/// Storage, layout manager and container of a view made without them.
fn setup(o: Id) {
    let (text, f) = vread(o, |d| (d.text.clone(), d.frame));
    let (st, lm, tc) = (make("NSTextStorage"), make("NSLayoutManager"), make("NSTextContainer"));
    msg!(tc, "initWithSize:", (Size { w: f.w, h: 1.0e7 } => Size) -> Id);
    fresh(o, tc);
    send1(tc, sel!("setWidthTracksTextView:"), 1);
    send1(lm, sel!("addTextContainer:"), tc);
    send1(st, sel!("addLayoutManager:"), lm);
    put(o, "container", tc);
    put(o, "storage", st);
    set_wk(tc, "view", o);
    if !text.is_empty() {
        set_string(o, &text);
    }
}
/// A container got this view.
pub fn adopt(v: Id, tc: Id) {
    if known(v) && tv(v, |t| t.cont) == tc {
        return;
    }
    if known(v) { tv(v, |t| t.cont = tc) } else { fresh(v, tc) }
    put(v, "container", tc);
    put(v, "storage", storage(v));
}
pub fn manager(o: Id) -> Id {
    wk(tv(o, |t| t.cont), "lm")
}
fn storage(o: Id) -> Id {
    match manager(o) {
        0 => 0,
        m => wk(m, "storage"),
    }
}
fn text_len(o: Id) -> usize {
    look(storage(o), |r| r.text.len())
}
pub fn text(o: Id) -> String {
    look(storage(o), Rich::string)
}
fn set_string(o: Id, t: &str) {
    let st = storage(o);
    let n = text_len(o);
    let a = send0(o, sel!("typingAttributes"));
    let new = super::rich::new_rich("NSAttributedString", Rich::new(t.encode_utf16().collect(), a));
    send3(st, sel!("replaceCharactersInRange:withAttributedString:"), 0, n, new);
}

// ---------------------------------------------------------------- look

pub fn ink(o: Id) -> [f64; 4] {
    vread(o, |d| d.text_color).unwrap_or([0.0, 0.0, 0.0, 1.0])
}
fn focused(o: Id) -> bool {
    let hw = vread(o, |d| d.hwnd);
    // SAFETY: trivial query.
    hw != 0 && unsafe { GetFocus() } as usize == hw
}
pub fn selection_color(o: Id) -> [f64; 4] {
    let a = get(o, "selattrs");
    let c = if a != 0 { color_of(attr_lookup(a, "NSBackgroundColorAttributeName")) } else { None };
    if focused(o) || test_mode() { c.unwrap_or([0.70, 0.84, 1.0, 1.0]) } else { [0.86, 0.86, 0.86, 1.0] }
}
pub fn selected(o: Id) -> Vec<Range> {
    tv(o, |t| t.sel.iter().copied().filter(|r| r.len > 0).collect())
}
fn origin(o: Id) -> Point {
    msg!(o, "textContainerOrigin", () -> Point)
}
/// Attributes new text gets.
pub fn typing(o: Id) -> Id {
    let t = get(o, "typing");
    if t != 0 {
        return t;
    }
    let mut e = Vec::new();
    let font = match get(o, "font") {
        0 => new_font_ar(vread(o, |d| d.font).unwrap_or(FontSpec { size: 12.0, ..Default::default() })),
        f => f,
    };
    e.push((str_ar("NSFontAttributeName"), font));
    if let Some(c) = vread(o, |d| d.text_color) {
        e.push((str_ar("NSForegroundColorAttributeName"), new_color_ar(c)));
    }
    let p = get(o, "para");
    if p != 0 {
        e.push((str_ar("NSParagraphStyleAttributeName"), p));
    }
    let d = ar(foundation::new_dict(&e));
    put(o, "typing", d);
    d
}

// ---------------------------------------------------------------- size

/// The frame changed: the container follows.
pub fn resized(o: Id) {
    if !known(o) {
        return;
    }
    let w = vread(o, |d| d.frame.w);
    let (tc, inset) = tv(o, |t| (t.cont, t.inset));
    if tc != 0 && send_bool0(tc, sel!("widthTracksTextView")) {
        let z = msg!(tc, "size", () -> Size);
        let w = (w - 2.0 * inset.w).max(1.0);
        if (z.w - w).abs() > 0.01 {
            msg!(tc, "setSize:", (Size { w, h: z.h } => Size) -> ());
        }
    }
}
fn set_size(o: Id, w: f64, h: f64) {
    if vread(o, |d| (d.frame.w - w).abs() > 0.01 || (d.frame.h - h).abs() > 0.01) {
        msg!(o, "setFrameSize:", (Size { w, h } => Size) -> ());
    }
}
/// Makes the view as large as its text, at least as large as `area`.
pub fn fit(o: Id, area: Size) {
    if tv(o, |t| std::mem::replace(&mut t.fitting, true)) {
        return;
    }
    HOLD.fetch_add(1, Ordering::SeqCst);
    let (tc, inset, tall, wide) = tv(o, |t| (t.cont, t.inset, t.tall, t.wide));
    let tracks = tc != 0 && send_bool0(tc, sel!("widthTracksTextView"));
    if tracks || !wide {
        set_size(o, area.w, vread(o, |d| d.frame.h).max(area.h));
    }
    let m = manager(o);
    if m != 0 {
        let z = textkit::extent(m);
        let w = if tracks || !wide { area.w } else { area.w.max(z.w + 2.0 * inset.w) };
        set_size(o, w, if tall { area.h.max(z.h + 2.0 * inset.h) } else { area.h });
    }
    HOLD.fetch_sub(1, Ordering::SeqCst);
    tv(o, |t| t.fitting = false);
}
/// Lines moved or changed.
pub fn layout_changed(o: Id) {
    let (w, sup) = vread(o, |d| (d.window, d.superview));
    if w == 0 || tv(o, |t| t.fitting) {
        return;
    }
    let m = manager(o);
    if m != 0 && vread(sup, |d| d.kind == Kind::Clip) {
        let area = vread(sup, |d| Size { w: d.frame.w, h: d.frame.h });
        let old = vread(o, |d| d.frame);
        fit(o, area);
        if vread(o, |d| d.frame) != old && !held() {
            relayout(w);
        }
    }
    repaint(o);
    let sv = sv_enclosing(o, 0);
    let r = if sv != 0 { textkit::ruler(sv) } else { 0 };
    if r != 0 {
        repaint(r);
    }
}
/// The text changed from `old` to `new` characters at `loc`: the selection moves along.
pub fn text_edited(o: Id, loc: usize, old: usize, new: usize) {
    if !known(o) {
        return;
    }
    let shift = |x: usize| if x >= loc + old { x - old + new } else { x.min(loc + new) };
    tv(o, |t| {
        for r in &mut t.sel {
            let (a, b) = (shift(r.loc), shift(r.loc + r.len));
            *r = Range { loc: a.min(b), len: b.max(a) - a.min(b) };
        }
        (t.anchor, t.head, t.goal) = (shift(t.anchor), shift(t.head), None);
    });
}

// ---------------------------------------------------------------- drawing

extern "sysv64" fn tv_draw(o: Id, _s: Sel, r: Rect) {
    if vread(o, |d| d.draws_bg) {
        msg!(o, "drawViewBackgroundInRect:", (r => Rect) -> ());
    }
    let m = manager(o);
    if m == 0 {
        return;
    }
    let p = origin(o);
    let tc = tv(o, |t| t.cont);
    let at = Rect { x: r.x - p.x, y: r.y - p.y, ..r };
    let g = msg!(m, "glyphRangeForBoundingRect:inTextContainer:", (at => Rect, tc => Id) -> Range);
    if g.len > 0 {
        msg!(m, "drawBackgroundForGlyphRange:atPoint:", (g => Range, p => Point) -> ());
        msg!(m, "drawGlyphsForGlyphRange:atPoint:", (g => Range, p => Point) -> ());
    }
    if text_len(o) == 0 {
        let ph = prop(o, "placeholderAttributedString");
        if ph != 0 {
            super::rich::as_draw_at(ph, 0, Point { x: p.x + 5.0, y: p.y });
        }
    }
}
extern "sysv64" fn tv_draw_back(o: Id, _s: Sel, r: Rect) {
    send0(new_color_ar(tv(o, |t| t.back)), sel!("set"));
    rect_fill(r);
}
/// Place of the caret in the view.
fn caret_rect(o: Id) -> Rect {
    let at = tv(o, |t| t.head);
    let p = origin(o);
    let m = manager(o);
    if m == 0 {
        return Rect::default();
    }
    textkit::lines(m, |l, extra| {
        let i = l.partition_point(|x| x.end <= at);
        match (l.get(i), extra, l.last()) {
            (Some(x), _, _) => Rect { x: p.x + x.x(at), y: p.y + x.frag.y, w: 1.0, h: x.frag.h },
            (None, Some((e, _)), _) => Rect { x: p.x + e.x + 5.0, y: p.y + e.y, w: 1.0, h: e.h },
            (None, None, Some(x)) => Rect { x: p.x + x.x(at), y: p.y + x.frag.y, w: 1.0, h: x.frag.h },
            _ => Rect { x: p.x + 5.0, y: p.y, w: 1.0, h: 15.0 },
        }
    })
}
/// Shows or hides the blinking caret of the system.
pub fn place_caret(o: Id) {
    if !focused(o) {
        return;
    }
    let (hw, off, ed) = vread(o, |d| (d.hwnd, d.off, d.editable));
    let show = ed && tv(o, |t| t.sel.len() == 1 && t.sel[0].len == 0);
    let s = win::scale_of(hw);
    let r = caret_rect(o);
    // SAFETY: the caret belongs to the focused window of this thread.
    unsafe {
        if !show {
            DestroyCaret();
            return;
        }
        CreateCaret(h(hw), std::ptr::null_mut(), s.round().max(1.0) as i32, (r.h * s).round().max(1.0) as i32);
        SetCaretPos(((r.x - off.0) * s).round() as i32, ((r.y - off.1) * s).round() as i32);
        ShowCaret(h(hw));
    }
}
/// The window of an input method opens at the caret.
pub fn input_method(o: Id) {
    use windows_sys::Win32::UI::Input::Ime::{CFS_POINT, COMPOSITIONFORM, ImmGetContext, ImmReleaseContext, ImmSetCompositionWindow};
    let (hw, off) = vread(o, |d| (d.hwnd, d.off));
    let (s, r) = (win::scale_of(hw), caret_rect(o));
    // SAFETY: input context of our own window, released again.
    unsafe {
        let c = ImmGetContext(h(hw));
        if !c.is_null() {
            let mut f: COMPOSITIONFORM = std::mem::zeroed();
            f.dwStyle = CFS_POINT;
            f.ptCurrentPos = POINT { x: ((r.x - off.0) * s) as i32, y: ((r.y - off.1) * s) as i32 };
            ImmSetCompositionWindow(c, &f);
            ImmReleaseContext(h(hw), c);
        }
    }
}

// ---------------------------------------------------------------- selection

fn ranges_obj(v: &[Range]) -> Id {
    let c = host_class("NSValue");
    arr(&v.iter().map(|r| msg!(c, "valueWithRange:", (*r => Range) -> Id)).collect::<Vec<_>>())
}
fn ranges_of(a: Id) -> Vec<Range> {
    array_items(a).into_iter().map(|v| msg!(v, "rangeValue", () -> Range)).collect()
}
fn select_all_of(o: Id, v: &[Range], still: bool) {
    msg!(o, "setSelectedRanges:affinity:stillSelecting:", (ranges_obj(v) => Id, 0 => u64, still as i8 => i8) -> ());
}
fn select(o: Id, r: Range) {
    select_all_of(o, &[r], false)
}
fn select_moving(o: Id, anchor: usize, head: usize, still: bool) {
    select_all_of(o, &[Range { loc: anchor.min(head), len: anchor.abs_diff(head) }], still);
    tv(o, |t| (t.anchor, t.head) = (anchor, head));
    place_caret(o);
}
extern "sysv64" fn tv_set_ranges(o: Id, _s: Sel, a: Id, _aff: u64, _still: i8) {
    let n = text_len(o);
    let mut v: Vec<Range> = ranges_of(a).into_iter().filter(|r| r.loc <= n).map(|r| Range { loc: r.loc, len: r.len.min(n - r.loc) }).collect();
    if v.is_empty() {
        return;
    }
    let old = tv(o, |t| t.sel.clone());
    let del = vread(o, |d| d.delegate);
    if responds(del, sel!("textView:willChangeSelectionFromCharacterRanges:toCharacterRanges:")) {
        v = ranges_of(send3(del, sel!("textView:willChangeSelectionFromCharacterRanges:toCharacterRanges:"), o, ranges_obj(&old), ranges_obj(&v)));
    } else if v.len() == 1 && responds(del, sel!("textView:willChangeSelectionFromCharacterRange:toCharacterRange:")) {
        v = vec![msg!(del, "textView:willChangeSelectionFromCharacterRange:toCharacterRange:", (o => Id, old[0] => Range, v[0] => Range) -> Range)];
    }
    let Some(&last) = v.last() else { return };
    let same = v.len() == old.len() && v.iter().zip(&old).all(|(a, b)| a.loc == b.loc && a.len == b.len);
    tv(o, |t| {
        (t.anchor, t.head) = (last.loc, last.loc + last.len);
        t.sel = v;
        t.goal = None;
        if !same {
            t.open = false;
        }
    });
    if !same {
        // the next text continues the attributes found here
        if send_bool0(o, sel!("isRichText")) {
            let at = last.loc.saturating_sub((last.len == 0) as usize);
            let a = look(storage(o), |r| r.at(at).1);
            if a != 0 {
                put(o, "typing", a);
            }
        }
        let u = make("NSMutableDictionary");
        send2(u, sel!("setObject:forKey:"), array_items(ranges_obj(&old))[0], str_ar("NSOldSelectedCharacterRange"));
        let n = new_notification(str_ar("NSTextViewDidChangeSelectionNotification"), o, u);
        if responds(del, sel!("textViewDidChangeSelection:")) {
            send1(del, sel!("textViewDidChangeSelection:"), n);
        }
        foundation::post(n);
        release(n);
    }
    repaint(o);
    place_caret(o);
}
extern "sysv64" fn tv_set_ranges1(o: Id, _s: Sel, a: Id) {
    msg!(o, "setSelectedRanges:affinity:stillSelecting:", (a => Id, 0 => u64, 0 => i8) -> ());
}
extern "sysv64" fn tv_set_range(o: Id, _s: Sel, r: Range) {
    select(o, r)
}
extern "sysv64" fn tv_set_range3(o: Id, _s: Sel, r: Range, _aff: u64, still: i8) {
    select_all_of(o, &[r], still != 0)
}
extern "sysv64" fn tv_range(o: Id, _s: Sel) -> Range {
    tv(o, |t| t.sel.first().copied()).unwrap_or_default()
}
extern "sysv64" fn tv_ranges(o: Id, _s: Sel) -> Id {
    ranges_obj(&tv(o, |t| t.sel.clone()))
}
extern "sysv64" fn tv_scroll_range(o: Id, _s: Sel, r: Range) {
    let m = manager(o);
    if m == 0 {
        return;
    }
    let p = origin(o);
    let v = textkit::rects(m, r, false);
    let Some(&first) = v.first() else { return };
    // the moving end counts when the stretch is long
    let q = if tv(o, |t| t.head) == r.loc + r.len { *v.last().unwrap_or(&first) } else { first };
    show(o, Rect { x: p.x + q.x, y: p.y + q.y, ..q });
}
fn show(o: Id, r: Rect) {
    let clip = vread(o, |d| d.superview);
    if !vread(clip, |d| d.kind == Kind::Clip) {
        return;
    }
    let ((x, y), w, hh) = vread(clip, |d| (d.scroll, d.frame.w, d.frame.h));
    let doc = vread(o, |d| d.frame.w);
    let ny = if r.y < y { r.y } else { (r.y + r.h - hh).max(y) };
    let nx = if doc <= w {
        0.0
    } else if r.x < x {
        (r.x - 20.0).max(0.0)
    } else {
        (r.x + r.w.min(40.0) + 20.0 - w).max(x)
    };
    if (nx, ny) != (x, y) {
        scroll_xy(clip, nx, ny);
    }
}
fn show_head(o: Id) {
    show(o, caret_rect(o));
    place_caret(o);
}

// ---------------------------------------------------------------- editing

fn should(o: Id, r: &[Range], t: &[Id]) -> bool {
    send_bool2_raw(o, sel!("shouldChangeTextInRanges:replacementStrings:"), ranges_obj(r), if t.is_empty() { 0 } else { arr(t) }) != 0
}
fn plain_of(x: Id) -> Id {
    if is_kind(x, "NSAttributedString") { send0(x, sel!("string")) } else { x }
}
/// Replaces ranges (in order, not overlapping) the way typing does. False if it was refused.
fn replace(o: Id, r: &[Range], t: &[Id]) -> bool {
    if !should(o, r, &t.iter().map(|&x| plain_of(x)).collect::<Vec<_>>()) {
        return false;
    }
    let st = storage(o);
    let a = send0(o, sel!("typingAttributes"));
    let keep = send_bool0(o, sel!("isRichText"));
    send0(st, sel!("beginEditing"));
    for (q, &x) in r.iter().zip(t).rev() {
        let new = if keep && is_kind(x, "NSAttributedString") {
            x
        } else {
            super::rich::new_rich("NSAttributedString", Rich::new(nsstr(plain_of(x)).encode_utf16().collect(), a))
        };
        send3(st, sel!("replaceCharactersInRange:withAttributedString:"), q.loc, q.len, new);
    }
    send0(st, sel!("endEditing"));
    true
}
extern "sysv64" fn tv_should1(o: Id, _s: Sel, r: Range, t: Id) -> i8 {
    should(o, &[r], if t == 0 { &[][..] } else { std::slice::from_ref(&t) }) as i8
}
extern "sysv64" fn tv_should(o: Id, _s: Sel, r: Id, t: Id) -> i8 {
    let (ed, del) = vread(o, |d| (d.editable, d.delegate));
    if !ed {
        return 0;
    }
    let (v, texts) = (ranges_of(r), array_items(t));
    if !tv(o, |t| std::mem::replace(&mut t.began, true)) {
        if responds(del, sel!("textShouldBeginEditing:")) && !send_bool1(del, sel!("textShouldBeginEditing:"), o) {
            tv(o, |t| t.began = false);
            return 0;
        }
        notify(del, sel!("textDidBeginEditing:"), "NSTextDidBeginEditingNotification", o);
    }
    if responds(del, sel!("textView:shouldChangeTextInRanges:replacementStrings:")) {
        if msg!(del, "textView:shouldChangeTextInRanges:replacementStrings:", (o => Id, r => Id, t => Id) -> i8) == 0 {
            return 0;
        }
    } else if responds(del, sel!("textView:shouldChangeTextInRange:replacementString:")) {
        for (k, q) in v.iter().enumerate() {
            if msg!(del, "textView:shouldChangeTextInRange:replacementString:", (o => Id, *q => Range, texts.get(k).copied().unwrap_or(0) => Id) -> i8) == 0 {
                return 0;
            }
        }
    }
    if t != 0 {
        record(o, &v, &texts);
    }
    1
}
extern "sysv64" fn tv_did(o: Id, _s: Sel) {
    let del = vread(o, |d| d.delegate);
    notify(del, sel!("textDidChange:"), "NSTextDidChangeNotification", o);
    kvc::control_changed(o);
    repaint(o);
}
/// Where the pieces stand after ranges were replaced by texts of the given lengths.
fn after(r: &[Range], lens: &[usize]) -> Vec<Range> {
    let mut moved = 0isize;
    r.iter()
        .zip(lens)
        .map(|(q, n)| {
            let loc = (q.loc as isize + moved) as usize;
            moved += *n as isize - q.len as isize;
            Range { loc, len: *n }
        })
        .collect()
}
fn select_keeping_undo(o: Id, v: &[Range]) {
    let open = tv(o, |t| t.open);
    select_all_of(o, v, false);
    tv(o, |t| t.open = open);
}
fn insert(o: Id, t: Id, at: Range) {
    let (sel, marked) = tv(o, |v| (v.sel.clone(), v.marked.take()));
    let r = if at.loc != NONE { vec![at] } else { marked.map_or(sel, |m| vec![m]) };
    let n = send0(t, sel!("length"));
    if !replace(o, &r, &vec![t; r.len()]) {
        return;
    }
    let ends: Vec<Range> = after(&r, &vec![n; r.len()]).into_iter().map(|q| Range { loc: q.loc + n, len: 0 }).collect();
    select_keeping_undo(o, &ends);
    send0(o, sel!("didChangeText"));
    show_head(o);
}
extern "sysv64" fn tv_insert(o: Id, _s: Sel, t: Id) {
    msg!(o, "insertText:replacementRange:", (t => Id, Range { loc: NONE, len: 0 } => Range) -> ());
}
extern "sysv64" fn tv_insert_at(o: Id, _s: Sel, t: Id, r: Range) {
    insert(o, t, r)
}
fn type_text(o: Id, t: &str) {
    tv_insert(o, 0, str_ar(t))
}
fn delete(o: Id, r: Range) {
    if r.len > 0 && replace(o, &[r], &[str_ar("")]) {
        select_keeping_undo(o, &[Range { loc: r.loc, len: 0 }]);
        send0(o, sel!("didChangeText"));
        show_head(o);
    }
}
fn delete_selection(o: Id) -> bool {
    let some = !selected(o).is_empty();
    if some {
        insert(o, str_ar(""), Range { loc: NONE, len: 0 });
    }
    some
}

// ---------------------------------------------------------------- undo

struct Rec {
    /// Place and length of the new text.
    parts: Vec<Range>,
}
fn undo_manager(o: Id) -> Id {
    if tv(o, |t| t.undo) { send0(o, sel!("undoManager")) } else { 0 }
}
extern "sysv64" fn tv_undo_manager(o: Id, _s: Sel) -> Id {
    let (del, w) = vread(o, |d| (d.delegate, d.window));
    let ask = |who: Id, s: Sel, x: Id| if responds(who, s) { send1(who, s, x) } else { 0 };
    let u = ask(del, sel!("undoManagerForTextView:"), o);
    if u != 0 {
        return u;
    }
    if w != 0 {
        let u = ask(wread(w, |d| d.delegate), sel!("windowWillReturnUndoManager:"), w);
        if u != 0 {
            return u;
        }
        let doc = send0(send0(w, sel!("windowController")), sel!("document"));
        if responds(doc, sel!("undoManager")) {
            return send0(doc, sel!("undoManager"));
        }
    }
    let home = if w != 0 { w } else { o };
    if get(home, "undoManager") == 0 {
        put(home, "undoManager", make("NSUndoManager"));
    }
    get(home, "undoManager")
}
fn piece(o: Id, q: Range) -> Rich {
    look(storage(o), |x| x.sub(q.loc, q.loc + q.len))
}
fn rich_obj(r: Rich) -> Id {
    super::rich::new_rich("NSAttributedString", r)
}
/// Remembers what the ranges hold now; `new` will replace it.
fn record(o: Id, r: &[Range], new: &[Id]) {
    let u = undo_manager(o);
    if u == 0 || !send_bool0(u, sel!("isUndoRegistrationEnabled")) {
        return;
    }
    let lens: Vec<usize> = new.iter().map(|t| send0(*t, sel!("length"))).collect();
    let busy = send_bool0(u, sel!("isUndoing")) || send_bool0(u, sel!("isRedoing"));
    let last = get(o, "undorec");
    if !busy && r.len() == 1 && last != 0 && tv(o, |t| t.open) {
        let (q, n) = (r[0], lens.first().copied().unwrap_or(0));
        let brk = new.first().is_some_and(|t| nsstr(*t).contains(['\n', '\r']));
        let grown = any(last, |x: &mut Rec| {
            let p = &mut x.parts[0];
            if q.len == 0 && n > 0 && !brk && p.len > 0 && p.loc + p.len == q.loc {
                p.len += n;
                return 1;
            }
            if n == 0 && p.len == 0 && q.len > 0 && q.loc + q.len == p.loc {
                p.loc = q.loc;
                return 2;
            }
            0
        });
        match grown {
            Some(1) => return,
            Some(2) => {
                let mut t = piece(o, q);
                let n = t.text.len();
                t.replace(n, n, &rich(array_items(get(last, "texts"))[0]));
                put(last, "texts", arr(&[rich_obj(t)]));
                return;
            }
            _ => {}
        }
    }
    let x = make("NSObject");
    set_any(x, Rec { parts: after(r, &lens) });
    put(x, "texts", arr(&r.iter().map(|q| rich_obj(piece(o, *q))).collect::<Vec<_>>()));
    put(o, "undorec", if busy { 0 } else { x });
    tv(o, |t| t.open = !busy && r.len() == 1);
    send3(u, sel!("registerUndoWithTarget:selector:object:"), o, sel!("_machdockUndo:"), x);
}
extern "sysv64" fn tv_undo_step(o: Id, _s: Sel, x: Id) {
    let Some(r) = any(x, |r: &mut Rec| r.parts.clone()) else { return };
    let t = array_items(get(x, "texts"));
    let plain: Vec<Id> = t.iter().map(|x| plain_of(*x)).collect();
    if !should(o, &r, &plain) {
        return;
    }
    let st = storage(o);
    send0(st, sel!("beginEditing"));
    for (q, x) in r.iter().zip(&t).rev() {
        send3(st, sel!("replaceCharactersInRange:withAttributedString:"), q.loc, q.len, *x);
    }
    send0(st, sel!("endEditing"));
    let lens: Vec<usize> = t.iter().map(|x| send0(*x, sel!("length"))).collect();
    select_all_of(o, &after(&r, &lens), false);
    send0(o, sel!("didChangeText"));
    show_head(o);
}
extern "sysv64" fn tv_undo(o: Id, _s: Sel, _x: Id) {
    tv(o, |t| t.open = false);
    send0(undo_manager(o), sel!("undo"));
}
extern "sysv64" fn tv_redo(o: Id, _s: Sel, _x: Id) {
    tv(o, |t| t.open = false);
    send0(undo_manager(o), sel!("redo"));
}
extern "sysv64" fn tv_break_undo(o: Id, _s: Sel) {
    tv(o, |t| t.open = false)
}
extern "sysv64" fn tv_allow_undo(o: Id, _s: Sel, b: u64) {
    tv(o, |t| t.undo = on(b))
}
extern "sysv64" fn tv_allows_undo(o: Id, _s: Sel) -> i8 {
    tv(o, |t| t.undo) as i8
}

// ---------------------------------------------------------------- moving

fn mark(c: u16) -> bool {
    matches!(c, 0x0300..=0x036F | 0x200D | 0xFE00..=0xFE0F | 0x20D0..=0x20FF | 0xDC00..=0xDFFF)
}
fn step_right(t: &[u16], i: usize) -> usize {
    let mut k = (i + 1).min(t.len());
    if i < t.len() && t[i] == 13 && t.get(k) == Some(&10) {
        return k + 1;
    }
    while k < t.len() && (mark(t[k]) || t[k - 1] == 0x200D) {
        k += 1;
    }
    k
}
fn step_left(t: &[u16], i: usize) -> usize {
    let mut k = i.saturating_sub(1);
    if k > 0 && t[k] == 10 && t[k - 1] == 13 {
        return k - 1;
    }
    while k > 0 && (mark(t[k]) || t[k - 1] == 0x200D) {
        k -= 1;
    }
    k
}
/// 0 space, 1 letters and digits, 2 line breaks, 3 others
fn class(c: u16) -> u8 {
    match c {
        9 | 0x20 | 0xA0 | 0x3000 => 0,
        10 | 13 | 0x2028 | 0x2029 | 0x85 => 2,
        0x5F | 0xD800..=0xDFFF => 1,
        _ if char::from_u32(c as u32).is_some_and(char::is_alphanumeric) => 1,
        _ => 3,
    }
}
fn word_right(t: &[u16], mut i: usize) -> usize {
    while i < t.len() && class(t[i]) != 1 {
        i += 1;
    }
    while i < t.len() && class(t[i]) == 1 {
        i += 1;
    }
    i
}
fn word_left(t: &[u16], mut i: usize) -> usize {
    while i > 0 && class(t[i - 1]) != 1 {
        i -= 1;
    }
    while i > 0 && class(t[i - 1]) == 1 {
        i -= 1;
    }
    i
}
/// Stretch a double click selects.
pub fn word_at(t: &[u16], i: usize) -> Range {
    let Some(&c) = t.get(i).or(t.last()) else { return Range::default() };
    let i = i.min(t.len() - 1);
    let k = class(c);
    if k >= 2 {
        return Range { loc: i, len: 1 };
    }
    let (mut a, mut b) = (i, i + 1);
    while a > 0 && class(t[a - 1]) == k {
        a -= 1;
    }
    while b < t.len() && class(t[b]) == k {
        b += 1;
    }
    Range { loc: a, len: b - a }
}
fn para_at(t: &[u16], a: usize, b: usize) -> Range {
    let a = textkit::para_start(t, a);
    Range { loc: a, len: textkit::para_end(t, b.min(t.len())).1 - a }
}
/// Start and visible end of the line the caret stands in.
fn line_of(o: Id, at: usize) -> (usize, usize) {
    textkit::lines(manager(o), |l, _| {
        let i = l.partition_point(|x| x.end <= at);
        let n = l.len();
        // the end of a wrapped line is the start of the next one
        l.get(i).or(l.last().filter(|x| x.vis == x.end)).map_or((at, at), |x| (x.start, if x.vis == x.end && i + 1 < n { (x.vis - 1).max(x.start) } else { x.vis }))
    })
}
/// `by` lines up (negative) or down from the caret.
fn vertical(o: Id, at: usize, by: i64) -> (usize, f64) {
    let goal = tv(o, |t| t.goal);
    textkit::lines(manager(o), |l, extra| {
        let n = l.last().map_or(0, |x| x.end);
        let mut i = l.partition_point(|x| x.end <= at) as i64;
        let count = l.len() as i64 + extra.is_some() as i64;
        if i >= count {
            i = count - 1;
        }
        let x = goal.unwrap_or_else(|| l.get(i.max(0) as usize).map_or(5.0, |q| q.x(at)));
        let to = i + by;
        if to < 0 {
            return (0, x);
        }
        let Some(q) = l.get(to as usize) else { return (n, x) };
        let len = q.vis - q.start;
        let mut k = (0..=len).collect::<Vec<_>>().partition_point(|v| q.x(q.start + v) < x);
        if k > len || k > 0 && x - q.x(q.start + k - 1) < q.x(q.start + k) - x {
            k -= 1;
        }
        // the end of a wrapped line belongs to the next one
        if k == len && len > 0 && q.vis == q.end && (to as usize) + 1 < l.len() {
            k -= 1;
        }
        (q.start + k, x)
    })
}
fn page(o: Id) -> i64 {
    let hh = vread(vread(o, |d| d.superview), |d| d.frame.h);
    ((hh / caret_rect(o).h.max(1.0)) as i64 - 1).max(1)
}
/// Where a movement command leads from `at`.
fn target(o: Id, what: &str, at: usize) -> Option<(usize, Option<f64>)> {
    let st = storage(o);
    let t = |f: &dyn Fn(&[u16]) -> usize| look(st, |r| f(&r.text));
    let to = match what {
        "Left" | "Backward" => t(&|x| step_left(x, at)),
        "Right" | "Forward" => t(&|x| step_right(x, at)),
        "WordLeft" | "WordBackward" => t(&|x| word_left(x, at)),
        "WordRight" | "WordForward" => t(&|x| word_right(x, at)),
        "ToBeginningOfLine" | "ToLeftEndOfLine" => {
            // first to the text, then to the very beginning
            let (a, e) = line_of(o, at);
            let ink = t(&|x| x[a..e].iter().position(|c| class(*c) != 0).map_or(a, |n| a + n));
            if at == ink { a } else { ink }
        }
        "ToEndOfLine" | "ToRightEndOfLine" => line_of(o, at).1,
        "ToBeginningOfParagraph" => t(&|x| textkit::para_start(x, at)),
        "ToEndOfParagraph" => t(&|x| textkit::para_end(x, at.min(x.len())).0),
        "ParagraphBackward" => t(&|x| textkit::para_start(x, at.saturating_sub(1))),
        "ParagraphForward" => t(&|x| textkit::para_end(x, at.min(x.len())).1),
        "ToBeginningOfDocument" => 0,
        "ToEndOfDocument" => text_len(o),
        "Up" | "Down" | "pageUp" | "pageDown" => {
            let n = if what.starts_with("page") { page(o) } else { 1 };
            let (x, g) = vertical(o, at, if what.ends_with("Up") { -n } else { n });
            return Some((x, Some(g)));
        }
        _ => return None,
    };
    Some((to, None))
}
fn command(o: Id, name: &str) {
    let n = name.trim_end_matches(':');
    let (r, anchor, head) = tv(o, |t| (t.sel.first().copied().unwrap_or_default(), t.anchor, t.head));
    if let Some(k) = n.strip_prefix("move").or(n.starts_with("page").then_some(n)) {
        let (k, extend) = match k.strip_suffix("AndModifySelection") {
            Some(k) => (k, true),
            None => (k, false),
        };
        let mut from = head;
        if !extend && r.len > 0 {
            // a selection collapses to its edge
            match k {
                "Left" | "Backward" => return select_moving(o, r.loc, r.loc, false),
                "Right" | "Forward" => return select_moving(o, r.loc + r.len, r.loc + r.len, false),
                "Up" | "pageUp" => from = r.loc,
                "Down" | "pageDown" => from = r.loc + r.len,
                _ => {}
            }
        }
        if let Some((to, goal)) = target(o, k, from) {
            select_moving(o, if extend { anchor } else { to }, to, false);
            tv(o, |t| t.goal = goal);
            show_head(o);
        }
        return;
    }
    if let Some(k) = n.strip_prefix("delete") {
        if delete_selection(o) {
            return;
        }
        let k = match k {
            "ToBeginningOfLine" => "ToBeginningOfParagraph",
            "ToEndOfLine" => "ToEndOfParagraph",
            "BackwardByDecomposingPreviousCharacter" => "Backward",
            k => k,
        };
        if let Some((to, _)) = target(o, k, head) {
            // at the end of a line its break goes
            let to = if to == head && k == "ToEndOfParagraph" { look(storage(o), |t| step_right(&t.text, head)) } else { to };
            delete(o, Range { loc: to.min(head), len: to.abs_diff(head) });
        }
        return;
    }
    let clip = vread(o, |d| d.superview);
    let (y, hh) = vread(clip, |d| (d.scroll.1, d.frame.h));
    let total = vread(o, |d| d.frame.h);
    let scroll = |to: f64| scroll_to(clip, to.clamp(0.0, (total - hh).max(0.0)));
    match n {
        "insertNewline" | "insertLineBreak" | "insertNewlineIgnoringFieldEditor" | "insertParagraphSeparator" => type_text(o, "\n"),
        "insertTab" | "insertTabIgnoringFieldEditor" => type_text(o, "\t"),
        "selectAll" => select(o, Range { loc: 0, len: text_len(o) }),
        "selectWord" => {
            let w = look(storage(o), |t| word_at(&t.text, head));
            select(o, w)
        }
        "selectParagraph" => {
            let w = look(storage(o), |t| para_at(&t.text, r.loc, r.loc + r.len));
            select(o, w)
        }
        "selectLine" => {
            let (a, b) = line_of(o, head);
            select(o, Range { loc: a, len: b - a })
        }
        "copy" | "cut" => {
            if selected(o).is_empty() {
                return;
            }
            let pb = send0(host_class("NSPasteboard"), sel!("generalPasteboard"));
            let types = send0(o, sel!("writablePasteboardTypes"));
            if send_bool2_raw(o, sel!("writeSelectionToPasteboard:types:"), pb, types) != 0 && n == "cut" {
                delete_selection(o);
            }
        }
        "paste" | "pasteAsPlainText" | "pasteAsRichText" => {
            let pb = send0(host_class("NSPasteboard"), sel!("generalPasteboard"));
            if n == "pasteAsPlainText" {
                send2(o, sel!("readSelectionFromPasteboard:type:"), pb, str_ar("public.utf8-plain-text"));
            } else {
                send1(o, sel!("readSelectionFromPasteboard:"), pb);
            }
        }
        "scrollPageDown" => scroll(y + hh - 20.0),
        "scrollPageUp" => scroll(y - hh + 20.0),
        "scrollLineDown" => scroll(y + 17.0),
        "scrollLineUp" => scroll(y - 17.0),
        "scrollToBeginningOfDocument" => scroll(0.0),
        "scrollToEndOfDocument" => scroll(total),
        "centerSelectionInVisibleArea" => scroll(caret_rect(o).y - hh / 2.0),
        "uppercaseWord" | "lowercaseWord" | "capitalizeWord" => {
            let w = if r.len > 0 { r } else { look(storage(o), |t| word_at(&t.text, head)) };
            let t = piece(o, w).string();
            let t = match n {
                "uppercaseWord" => t.to_uppercase(),
                "lowercaseWord" => t.to_lowercase(),
                _ => nsstr(send0(str_ar(&t), sel!("capitalizedString"))),
            };
            insert(o, str_ar(&t), w);
        }
        "transpose" => {
            let t = look(storage(o), |t| if head > 0 && head < t.text.len() { String::from_utf16_lossy(&[t.text[head], t.text[head - 1]]) } else { String::new() });
            if !t.is_empty() {
                insert(o, str_ar(&t), Range { loc: head - 1, len: 2 });
            }
        }
        _ => {}
    }
}
extern "sysv64" fn tv_command(o: Id, s: Sel, _x: Id) {
    command(o, &sel_name(s))
}
extern "sysv64" fn tv_do(o: Id, _s: Sel, c: Sel) {
    let del = vread(o, |d| d.delegate);
    if responds(del, sel!("textView:doCommandBySelector:")) && send_bool2_raw(del, sel!("textView:doCommandBySelector:"), o, c) != 0 {
        return;
    }
    if responds(o, c) {
        send1(o, c, o);
    }
}

// ---------------------------------------------------------------- keys and mouse

const SHIFT: u64 = 1 << 17;
const ALT: u64 = 1 << 19;
const CTRL: u64 = 1 << 20;

/// Command for a Windows key: the habits of Windows with the names of the Mac.
fn key_command(vk: u16, mods: u64) -> Option<&'static str> {
    let (shift, ctrl, alt) = (mods & SHIFT != 0, mods & CTRL != 0, mods & ALT != 0);
    let pick = |a: &'static str, b: &'static str| Some(if shift { b } else { a });
    if ctrl && alt {
        return None;
    }
    match (vk, ctrl || alt) {
        (0x25, false) => pick("moveLeft:", "moveLeftAndModifySelection:"),
        (0x25, true) => pick("moveWordLeft:", "moveWordLeftAndModifySelection:"),
        (0x27, false) => pick("moveRight:", "moveRightAndModifySelection:"),
        (0x27, true) => pick("moveWordRight:", "moveWordRightAndModifySelection:"),
        (0x26, false) => pick("moveUp:", "moveUpAndModifySelection:"),
        (0x28, false) => pick("moveDown:", "moveDownAndModifySelection:"),
        (0x26, true) => pick("moveToBeginningOfParagraph:", "moveParagraphBackwardAndModifySelection:"),
        (0x28, true) => pick("moveToEndOfParagraph:", "moveParagraphForwardAndModifySelection:"),
        (0x24, false) => pick("moveToLeftEndOfLine:", "moveToLeftEndOfLineAndModifySelection:"),
        (0x24, true) => pick("moveToBeginningOfDocument:", "moveToBeginningOfDocumentAndModifySelection:"),
        (0x23, false) => pick("moveToRightEndOfLine:", "moveToRightEndOfLineAndModifySelection:"),
        (0x23, true) => pick("moveToEndOfDocument:", "moveToEndOfDocumentAndModifySelection:"),
        (0x21, _) => pick("pageUp:", "pageUpAndModifySelection:"),
        (0x22, _) => pick("pageDown:", "pageDownAndModifySelection:"),
        (0x0D, _) => Some("insertNewline:"),
        (0x09, false) => pick("insertTab:", "insertBacktab:"),
        (0x08, false) => Some("deleteBackward:"),
        (0x08, true) => Some("deleteWordBackward:"),
        (0x2E, false) => pick("deleteForward:", "cut:"),
        (0x2E, true) => Some("deleteWordForward:"),
        (0x2D, false) if shift => Some("paste:"),
        (0x2D, true) => Some("copy:"),
        (0x1B, false) => Some("cancelOperation:"),
        (0x41, true) if ctrl => Some("selectAll:"),
        (0x43, true) if ctrl => Some("copy:"),
        (0x58, true) if ctrl => Some("cut:"),
        (0x56, true) if ctrl => Some("paste:"),
        (0x5A, true) if ctrl => pick("undo:", "redo:"),
        (0x59, true) if ctrl => Some("redo:"),
        _ => None,
    }
}
/// Character macOS puts into the event of a key that writes nothing.
fn key_char(vk: u16) -> u32 {
    match vk {
        0x26 => 0xF700,
        0x28 => 0xF701,
        0x25 => 0xF702,
        0x27 => 0xF703,
        0x2E => 0xF728,
        0x24 => 0xF729,
        0x23 => 0xF72B,
        0x21 => 0xF72C,
        0x22 => 0xF72D,
        0x08 => 0x7F,
        0x0D | 0x09 | 0x1B => vk as u32,
        _ => char::from_u32(vk as u32).map_or(0, |c| c.to_ascii_lowercase() as u32),
    }
}
fn send_key(o: Id, vk: u16, ch: u32, mods: u64) {
    let code = more::KEYS.iter().find(|k| k.0 == vk).map_or(0xFF, |k| k.1);
    let w = vread(o, |d| d.window);
    let e = more::set_event(EventData { kind: 10, mods, window: w, code, ch, ..Default::default() });
    send1(o, sel!("keyDown:"), e);
}
/// A key was pressed in the view. False: the system shall make a character of it.
pub fn key(o: Id, vk: u16) -> bool {
    if key_command(vk, key_mods()).is_none() {
        return false;
    }
    send_key(o, vk, key_char(vk), key_mods());
    true
}
/// A character from the keyboard or an input method.
pub fn typed(o: Id, c: u16) {
    if c < 0x20 || c == 0x7F {
        return;
    }
    if (0xD800..0xDC00).contains(&c) {
        tv(o, |t| t.surrogate = c);
        return;
    }
    let hi = tv(o, |t| std::mem::take(&mut t.surrogate));
    let ch = if (0xDC00..0xE000).contains(&c) { char::decode_utf16([hi, c]).next().and_then(Result::ok).map_or(0xFFFD, |c| c as u32) } else { c as u32 };
    // SAFETY: plain query of the keyboard layout.
    let vk = if c < 0x100 { (unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::VkKeyScanW(c) }) as u16 & 0xFF } else { 0 };
    // AltGr arrives as Ctrl and Alt: the character is what counts
    send_key(o, vk, ch, key_mods() & SHIFT);
}
extern "sysv64" fn tv_key_down(o: Id, _s: Sel, e: Id) {
    send1(o, sel!("interpretKeyEvents:"), arr(&[e]));
}
extern "sysv64" fn tv_interpret(o: Id, _s: Sel, a: Id) {
    for e in array_items(a) {
        let d = event(e);
        let text = d.ch >= 0x20 && d.ch != 0x7F && !(0xF700..0xF900).contains(&d.ch) && d.mods & CTRL == 0;
        if text {
            if let Some(c) = char::from_u32(d.ch) {
                type_text(o, &c.to_string());
            }
            continue;
        }
        let vk = more::KEYS.iter().find(|k| k.1 == d.code).map_or(0, |k| k.0);
        if let Some(c) = key_command(vk, d.mods) {
            send1(o, sel!("doCommandBySelector:"), sel_intern(c.as_bytes()));
        }
    }
}
fn in_container(o: Id, p: Point) -> (usize, f64) {
    let q = origin(o);
    textkit::at_point(manager(o), Point { x: p.x - q.x, y: p.y - q.y })
}
fn index_at(o: Id, p: Point) -> usize {
    let (i, f) = in_container(o, p);
    let n = text_len(o);
    if f > 0.5 { look(storage(o), |r| step_right(&r.text, i)).min(n) } else { i.min(n) }
}
fn grain(o: Id, g: i64, i: usize) -> Range {
    look(storage(o), |r| match g {
        1 => word_at(&r.text, i),
        2 => para_at(&r.text, i, i),
        _ => Range { loc: i, len: 0 },
    })
}
extern "sysv64" fn tv_mouse_down(o: Id, _s: Sel, e: Id) {
    let d = event(e);
    let w = vread(o, |d| d.window);
    if w != 0 && send0(w, sel!("firstResponder")) != o {
        send1(w, sel!("makeFirstResponder:"), o);
    }
    if !send_bool0(o, sel!("isSelectable")) {
        return;
    }
    let p = window_to_view(o, d.loc);
    let i = index_at(o, p);
    if d.mods & SHIFT != 0 {
        let a = tv(o, |t| {
            (t.grain, t.press) = (0, Range { loc: t.anchor, len: 0 });
            t.anchor
        });
        return select_moving(o, a, i, true);
    }
    let g = (d.clicks - 1).clamp(0, 2);
    // a double click on a letter counts for that letter, not for the gap next to it
    let r = grain(o, g, if g > 0 { in_container(o, p).0 } else { i });
    tv(o, |t| (t.grain, t.press) = (g, r));
    select_moving(o, r.loc, r.loc + r.len, true);
}
extern "sysv64" fn tv_mouse_drag(o: Id, _s: Sel, e: Id) {
    if !send_bool0(o, sel!("isSelectable")) {
        return;
    }
    let i = index_at(o, window_to_view(o, event(e).loc));
    let (g, p) = tv(o, |t| (t.grain, t.press));
    let r = grain(o, g, i);
    if r.loc < p.loc {
        select_moving(o, p.loc + p.len, r.loc, true);
    } else {
        select_moving(o, p.loc, (r.loc + r.len).max(p.loc + p.len), true);
    }
    show_head(o);
}
extern "sysv64" fn tv_mouse_up(o: Id, _s: Sel, _e: Id) {
    let (a, b, one) = tv(o, |t| (t.anchor, t.head, t.sel.len() == 1));
    if one {
        select_moving(o, a, b, false);
    }
}
/// Focus came or went.
pub fn focus(o: Id, on: bool) {
    if on {
        app(|a| a.responder = o);
        send0(o, sel!("becomeFirstResponder"));
        place_caret(o);
    } else {
        // SAFETY: only this thread's caret.
        unsafe { DestroyCaret() };
        send0(o, sel!("resignFirstResponder"));
        if tv(o, |t| std::mem::take(&mut t.began)) {
            notify(vread(o, |d| d.delegate), sel!("textDidEndEditing:"), "NSTextDidEndEditingNotification", o);
        }
    }
    repaint(o);
}

// ---------------------------------------------------------------- properties

extern "sysv64" fn tv_init(o: Id, _s: Sel, f: Rect, tc: Id) -> Id {
    let o = v_init_with_frame(o, 0, f);
    if tc != 0 {
        fresh(o, tc);
        put(o, "container", tc);
        send1(tc, sel!("setTextView:"), o);
        put(o, "storage", storage(o));
        resized(o);
    }
    o
}
extern "sysv64" fn tv_container(o: Id, _s: Sel) -> Id {
    tv(o, |t| t.cont)
}
extern "sysv64" fn tv_manager(o: Id, _s: Sel) -> Id {
    manager(o)
}
extern "sysv64" fn tv_storage(o: Id, _s: Sel) -> Id {
    storage(o)
}
extern "sysv64" fn tv_set_container(o: Id, _s: Sel, tc: Id) {
    send1(tc, sel!("setTextView:"), o);
}
extern "sysv64" fn tv_string(o: Id, _s: Sel) -> Id {
    match storage(o) {
        0 => str_ar(""),
        s => send0(s, sel!("string")),
    }
}
extern "sysv64" fn tv_set_string(o: Id, _s: Sel, t: Id) {
    set_string(o, &nsstr(t));
    repaint(o);
}
extern "sysv64" fn tv_font(o: Id, _s: Sel) -> Id {
    let a = look(storage(o), |r| r.at(0).1);
    match attr_lookup(a, "NSFontAttributeName") {
        0 => attr_lookup(send0(o, sel!("typingAttributes")), "NSFontAttributeName"),
        f => f,
    }
}
/// One attribute for the whole text and for what is typed next.
fn everywhere(o: Id, k: &str, v: Id) {
    let e: Vec<(Id, Id)> = dict_entries(typing(o)).into_iter().filter(|x| nsstr(x.0) != k).chain((v != 0).then(|| (str_ar(k), v))).collect();
    put(o, "typing", ar(foundation::new_dict(&e)));
    let (st, n) = (storage(o), text_len(o));
    if n == 0 {
        if manager(o) != 0 {
            send1(manager(o), sel!("textContainerChangedGeometry:"), tv(o, |t| t.cont));
        }
    } else if v != 0 {
        send4(st, sel!("addAttribute:value:range:"), str_ar(k), v, 0, n);
    } else {
        send3(st, sel!("removeAttribute:range:"), str_ar(k), 0, n);
    }
}
extern "sysv64" fn tv_set_font(o: Id, _s: Sel, f: Id) {
    if f == 0 || same_value(get(o, "font"), f) {
        return;
    }
    put(o, "font", f);
    let spec = font_spec(f);
    vwrite(o, |d| d.font = Some(spec));
    everywhere(o, "NSFontAttributeName", f);
}
extern "sysv64" fn tv_color(o: Id, _s: Sel) -> Id {
    new_color_ar(ink(o))
}
extern "sysv64" fn tv_set_color(o: Id, _s: Sel, c: Id) {
    let rgba = color_of(c);
    vwrite(o, |d| d.text_color = rgba);
    everywhere(o, "NSForegroundColorAttributeName", c);
}
extern "sysv64" fn tv_para(o: Id, _s: Sel) -> Id {
    get(o, "para")
}
extern "sysv64" fn tv_set_para(o: Id, _s: Sel, p: Id) {
    put(o, "para", p);
}
extern "sysv64" fn tv_typing(o: Id, _s: Sel) -> Id {
    typing(o)
}
extern "sysv64" fn tv_set_typing(o: Id, _s: Sel, a: Id) {
    put(o, "typing", if a != 0 { ar(send0(a, sel!("copy"))) } else { 0 });
    notify(vread(o, |d| d.delegate), sel!("textViewDidChangeTypingAttributes:"), "NSTextViewDidChangeTypingAttributesNotification", o);
}
extern "sysv64" fn tv_back(o: Id, _s: Sel) -> Id {
    new_color_ar(tv(o, |t| t.back))
}
extern "sysv64" fn tv_set_back(o: Id, _s: Sel, c: Id) {
    if let Some(c) = color_of(c) {
        tv(o, |t| t.back = c);
    }
    repaint(o);
}
extern "sysv64" fn tv_draws(o: Id, _s: Sel) -> i8 {
    vread(o, |d| d.draws_bg) as i8
}
extern "sysv64" fn tv_set_draws(o: Id, _s: Sel, b: u64) {
    vwrite(o, |d| d.draws_bg = on(b));
    repaint(o);
}
extern "sysv64" fn tv_editable(o: Id, _s: Sel) -> i8 {
    vread(o, |d| d.editable) as i8
}
extern "sysv64" fn tv_set_editable(o: Id, _s: Sel, b: u64) {
    vwrite(o, |d| {
        d.editable = on(b);
        d.selectable |= on(b);
    });
}
extern "sysv64" fn tv_selectable(o: Id, _s: Sel) -> i8 {
    vread(o, |d| d.selectable) as i8
}
extern "sysv64" fn tv_set_selectable(o: Id, _s: Sel, b: u64) {
    vwrite(o, |d| {
        d.selectable = on(b);
        d.editable &= on(b);
    });
}
extern "sysv64" fn tv_caret_color(o: Id, _s: Sel) -> Id {
    new_color_ar(tv(o, |t| t.caret).unwrap_or(ink(o)))
}
extern "sysv64" fn tv_set_caret_color(o: Id, _s: Sel, c: Id) {
    let c = color_of(c);
    tv(o, |t| t.caret = c);
}
extern "sysv64" fn tv_sel_attrs(o: Id, _s: Sel) -> Id {
    match get(o, "selattrs") {
        0 => ar(foundation::new_dict(&[(str_ar("NSBackgroundColorAttributeName"), new_color_ar([0.70, 0.84, 1.0, 1.0]))])),
        a => a,
    }
}
extern "sysv64" fn tv_set_sel_attrs(o: Id, _s: Sel, a: Id) {
    put(o, "selattrs", a);
    repaint(o);
}
extern "sysv64" fn tv_inset(o: Id, _s: Sel) -> Size {
    tv(o, |t| t.inset)
}
extern "sysv64" fn tv_set_inset(o: Id, _s: Sel, z: Size) {
    tv(o, |t| t.inset = z);
    resized(o);
    layout_changed(o);
}
extern "sysv64" fn tv_origin(o: Id, _s: Sel) -> Point {
    let z = msg!(o, "textContainerInset", () -> Size);
    Point { x: z.w, y: z.h }
}
extern "sysv64" fn tv_min(o: Id, _s: Sel) -> Size {
    tv(o, |t| t.min)
}
extern "sysv64" fn tv_set_min(o: Id, _s: Sel, z: Size) {
    tv(o, |t| t.min = z)
}
extern "sysv64" fn tv_max(o: Id, _s: Sel) -> Size {
    tv(o, |t| t.max)
}
extern "sysv64" fn tv_set_max(o: Id, _s: Sel, z: Size) {
    tv(o, |t| t.max = z)
}
extern "sysv64" fn tv_tall(o: Id, _s: Sel) -> i8 {
    tv(o, |t| t.tall) as i8
}
extern "sysv64" fn tv_set_tall(o: Id, _s: Sel, b: u64) {
    tv(o, |t| t.tall = on(b))
}
extern "sysv64" fn tv_wide(o: Id, _s: Sel) -> i8 {
    tv(o, |t| t.wide) as i8
}
extern "sysv64" fn tv_set_wide(o: Id, _s: Sel, b: u64) {
    tv(o, |t| t.wide = on(b));
    layout_changed(o);
}
extern "sysv64" fn tv_size_to_fit(o: Id, _s: Sel) {
    let (f, sup) = vread(o, |d| (d.frame, d.superview));
    let min = tv(o, |t| t.min);
    let area = if vread(sup, |d| d.kind == Kind::Clip) { vread(sup, |d| Size { w: d.frame.w, h: d.frame.h }) } else { Size { w: f.w.max(min.w), h: min.h } };
    fit(o, area);
    repaint(o);
}
extern "sysv64" fn tv_index_point(o: Id, _s: Sel, p: Point) -> usize {
    index_at(o, p)
}
extern "sysv64" fn tv_marked(o: Id, _s: Sel) -> Range {
    tv(o, |t| t.marked).unwrap_or(Range { loc: NONE, len: 0 })
}
extern "sysv64" fn tv_has_marked(o: Id, _s: Sel) -> i8 {
    tv(o, |t| t.marked.is_some()) as i8
}
extern "sysv64" fn tv_set_marked(o: Id, _s: Sel, t: Id, sel: Range, at: Range) {
    let n = send0(t, sel!("length"));
    let start = if at.loc != NONE { at.loc } else { tv(o, |t| t.marked.map_or(t.sel[0].loc, |m| m.loc)) };
    insert(o, t, at);
    tv(o, |v| v.marked = (n > 0).then_some(Range { loc: start, len: n }));
    select(o, Range { loc: start + sel.loc.min(n), len: sel.len.min(n) });
}
extern "sysv64" fn tv_unmark(o: Id, _s: Sel) {
    tv(o, |t| t.marked = None)
}
extern "sysv64" fn tv_first_rect(o: Id, _s: Sel, r: Range, p: *mut Range) -> Rect {
    super::rich::out_range(p, r);
    let q = origin(o);
    let v = textkit::rects(manager(o), r, false).first().copied().unwrap_or_default();
    let f = msg!(o, "convertRect:toView:", (Rect { x: v.x + q.x, y: v.y + q.y, ..v } => Rect, 0 => Id) -> Rect);
    let w = vread(o, |d| d.window);
    if w == 0 { f } else { msg!(w, "convertRectToScreen:", (f => Rect) -> Rect) }
}
extern "sysv64" fn tv_substring(o: Id, _s: Sel, r: Range, p: *mut Range) -> Id {
    let n = text_len(o);
    let loc = r.loc.min(n);
    let r = Range { loc, len: r.len.min(n - loc) };
    super::rich::out_range(p, r);
    rich_obj(piece(o, r))
}
extern "sysv64" fn tv_write_types(_o: Id, _s: Sel) -> Id {
    arr(&[str_ar("public.utf8-plain-text")])
}
extern "sysv64" fn tv_write(o: Id, _s: Sel, pb: Id, types: Id) -> i8 {
    send2(pb, sel!("declareTypes:owner:"), types, 0);
    let mut ok = 0;
    for t in array_items(types) {
        ok |= send_bool2_raw(o, sel!("writeSelectionToPasteboard:type:"), pb, t);
    }
    ok
}
extern "sysv64" fn tv_write_one(o: Id, _s: Sel, pb: Id, ty: Id) -> i8 {
    let t: Vec<String> = selected(o).into_iter().map(|r| piece(o, r).string()).collect();
    if t.is_empty() {
        return 0;
    }
    send_bool2_raw(pb, sel!("setString:forType:"), str_ar(&t.join("\n")), ty)
}
extern "sysv64" fn tv_read(o: Id, _s: Sel, pb: Id) -> i8 {
    let t = send0(o, sel!("readablePasteboardTypes"));
    let ty = send1(pb, sel!("availableTypeFromArray:"), t);
    if ty == 0 { 0 } else { send_bool2_raw(o, sel!("readSelectionFromPasteboard:type:"), pb, ty) }
}
extern "sysv64" fn tv_read_one(o: Id, _s: Sel, pb: Id, ty: Id) -> i8 {
    let t = send1(pb, sel!("stringForType:"), ty);
    if t == 0 {
        return 0;
    }
    type_text(o, &nsstr(t).replace("\r\n", "\n"));
    1
}
extern "sysv64" fn tv_replace(o: Id, _s: Sel, r: Range, t: Id) {
    send3(storage(o), sel!("replaceCharactersInRange:withString:"), r.loc, r.len, t);
}
extern "sysv64" fn tv_word_range(o: Id, _s: Sel, r: Range, g: u64) -> Range {
    if g == 0 {
        return r;
    }
    let end = r.loc + r.len;
    let (a, b) = (grain(o, g as i64, r.loc), grain(o, g as i64, end.saturating_sub((r.len > 0) as usize)));
    let loc = a.loc.min(r.loc);
    Range { loc, len: (b.loc + b.len).max(end) - loc }
}
extern "sysv64" fn tv_user_range(o: Id, _s: Sel) -> Range {
    let r = tv_range(o, 0);
    look(storage(o), |t| {
        let mut a = r.loc;
        while a > 0 && class(t.text[a - 1]) == 1 {
            a -= 1;
        }
        Range { loc: a, len: r.loc - a }
    })
}
extern "sysv64" fn tv_change_range(o: Id, s: Sel) -> Range {
    if vread(o, |d| d.editable) { tv_range(o, s) } else { Range { loc: NONE, len: 0 } }
}
extern "sysv64" fn tv_change_ranges(o: Id, s: Sel) -> Id {
    if vread(o, |d| d.editable) { tv_ranges(o, s) } else { 0 }
}
extern "sysv64" fn tv_validate(o: Id, _s: Sel, i: Id) -> i8 {
    let edit = vread(o, |d| d.editable);
    let um = |s: Sel| {
        let u = undo_manager(o);
        u != 0 && send_bool0(u, s)
    };
    (match sel_name(send0(i, sel!("action"))).as_str() {
        "cut:" | "delete:" => edit && !selected(o).is_empty(),
        "copy:" => !selected(o).is_empty(),
        "paste:" | "pasteAsPlainText:" => edit,
        "undo:" => um(sel!("canUndo")),
        "redo:" => um(sel!("canRedo")),
        _ => true,
    }) as i8
}
extern "sysv64" fn tv_scrollable(c: usize, _s: Sel) -> Id {
    let f = Rect { x: 0.0, y: 0.0, w: 100.0, h: 100.0 };
    let sv = ar(new_view("NSScrollView", f));
    let v = ar(send_id_rect(send0(c, sel!("alloc")), sel!("initWithFrame:"), f));
    vwrite(v, |d| d.autoresize = 2);
    send1(sv, sel!("setDocumentView:"), v);
    sv
}
extern "sysv64" fn zero(_o: Id, _s: Sel) -> i64 {
    0
}
/// What the dump of a test says about a text view.
pub fn describe(o: Id) -> String {
    let t = text(o).chars().take(80).collect::<String>().replace('\n', " | ");
    let r = tv_range(o, 0);
    let n = textkit::lines(manager(o), |l, e| l.len() + e.is_some() as usize);
    format!("textview \"{t}\" auswahl {}+{} zeilen {n}", r.loc, r.len)
}
/// Typing of a test script.
pub fn script_type(o: Id, t: &str) {
    for c in t.encode_utf16() {
        if c == 10 { send_key(o, 0x0D, 0x0D, 0) } else { typed(o, c) }
    }
}

pub fn extend(defs: &mut Vec<ClassDef>) {
    macro_rules! cls {
        ($name:literal : $sup:literal, class { $($c:literal => $cf:expr),* $(,)? } inst { $($i:literal => $if:expr),* $(,)? }) => {
            more::add(defs, $name, $sup, &[$(($c, crate::macrt::arm::sig::note(file!(), stringify!($cf), $cf as *const () as usize))),*], &[$(($i, crate::macrt::arm::sig::note(file!(), stringify!($if), $if as *const () as usize))),*]);
        };
    }
    cls!("NSTextView": "NSText", class { "scrollableTextView" => tv_scrollable, "scrollablePlainDocumentContentTextView" => tv_scrollable, "scrollableDocumentContentTextView" => tv_scrollable } inst {
        "initWithFrame:textContainer:" => tv_init, "textContainer" => tv_container, "setTextContainer:" => tv_set_container, "replaceTextContainer:" => tv_set_container, "layoutManager" => tv_manager, "textStorage" => tv_storage,
        "string" => tv_string, "setString:" => tv_set_string, "isFlipped" => yes, "acceptsFirstResponder" => yes, "isOpaque" => tv_draws,
        "drawRect:" => tv_draw, "drawViewBackgroundInRect:" => tv_draw_back, "drawInsertionPointInRect:color:turnedOn:" => nothing_r, "updateInsertionPointStateAndRestartTimer:" => nothing, "shouldDrawInsertionPoint" => tv_editable,
        "font" => tv_font, "setFont:" => tv_set_font, "textColor" => tv_color, "setTextColor:" => tv_set_color, "backgroundColor" => tv_back, "setBackgroundColor:" => tv_set_back,
        "drawsBackground" => tv_draws, "setDrawsBackground:" => tv_set_draws, "insertionPointColor" => tv_caret_color, "setInsertionPointColor:" => tv_set_caret_color,
        "defaultParagraphStyle" => tv_para, "setDefaultParagraphStyle:" => tv_set_para, "typingAttributes" => tv_typing, "setTypingAttributes:" => tv_set_typing,
        "selectedTextAttributes" => tv_sel_attrs, "setSelectedTextAttributes:" => tv_set_sel_attrs,
        "isEditable" => tv_editable, "setEditable:" => tv_set_editable, "isSelectable" => tv_selectable, "setSelectable:" => tv_set_selectable,
        "textContainerInset" => tv_inset, "setTextContainerInset:" => tv_set_inset, "textContainerOrigin" => tv_origin, "minSize" => tv_min, "setMinSize:" => tv_set_min, "maxSize" => tv_max, "setMaxSize:" => tv_set_max,
        "isVerticallyResizable" => tv_tall, "setVerticallyResizable:" => tv_set_tall, "isHorizontallyResizable" => tv_wide, "setHorizontallyResizable:" => tv_set_wide, "sizeToFit" => tv_size_to_fit,
        "selectedRange" => tv_range, "setSelectedRange:" => tv_set_range, "setSelectedRange:affinity:stillSelecting:" => tv_set_range3, "selectedRanges" => tv_ranges, "setSelectedRanges:" => tv_set_ranges1,
        "setSelectedRanges:affinity:stillSelecting:" => tv_set_ranges, "selectionAffinity" => zero, "scrollRangeToVisible:" => tv_scroll_range, "showFindIndicatorForRange:" => nothing,
        "shouldChangeTextInRange:replacementString:" => tv_should1, "shouldChangeTextInRanges:replacementStrings:" => tv_should, "didChangeText" => tv_did,
        "replaceCharactersInRange:withString:" => tv_replace, "insertText:" => tv_insert, "insertText:replacementRange:" => tv_insert_at,
        "rangeForUserTextChange" => tv_change_range, "rangesForUserTextChange" => tv_change_ranges, "rangeForUserCompletion" => tv_user_range, "selectionRangeForProposedRange:granularity:" => tv_word_range,
        "undoManager" => tv_undo_manager, "_machdockUndo:" => tv_undo_step, "undo:" => tv_undo, "redo:" => tv_redo, "breakUndoCoalescing" => tv_break_undo, "allowsUndo" => tv_allows_undo, "setAllowsUndo:" => tv_allow_undo,
        "keyDown:" => tv_key_down, "interpretKeyEvents:" => tv_interpret, "doCommandBySelector:" => tv_do, "mouseDown:" => tv_mouse_down, "mouseDragged:" => tv_mouse_drag, "mouseUp:" => tv_mouse_up,
        "characterIndexForInsertionAtPoint:" => tv_index_point, "characterIndexForPoint:" => tv_index_point,
        "markedRange" => tv_marked, "hasMarkedText" => tv_has_marked, "setMarkedText:selectedRange:replacementRange:" => tv_set_marked, "unmarkText" => tv_unmark, "validAttributesForMarkedText" => empty_array,
        "firstRectForCharacterRange:actualRange:" => tv_first_rect, "attributedSubstringForProposedRange:actualRange:" => tv_substring,
        "writablePasteboardTypes" => tv_write_types, "readablePasteboardTypes" => tv_write_types, "writeSelectionToPasteboard:types:" => tv_write, "writeSelectionToPasteboard:type:" => tv_write_one,
        "readSelectionFromPasteboard:" => tv_read, "readSelectionFromPasteboard:type:" => tv_read_one,
        "validateUserInterfaceItem:" => tv_validate, "validateMenuItem:" => tv_validate, "updateRuler" => nil, "updateFontPanel" => nil, "invalidateTextContainerOrigin" => nil, "checkTextInDocument:" => nothing,
    });
    const COMMANDS: &str = "moveLeft: moveRight: moveForward: moveBackward: moveUp: moveDown: moveWordLeft: moveWordRight: moveWordForward: moveWordBackward: moveToBeginningOfLine: moveToEndOfLine: \
        moveToLeftEndOfLine: moveToRightEndOfLine: moveToBeginningOfParagraph: moveToEndOfParagraph: moveToBeginningOfDocument: moveToEndOfDocument: pageUp: pageDown: \
        moveLeftAndModifySelection: moveRightAndModifySelection: moveForwardAndModifySelection: moveBackwardAndModifySelection: moveUpAndModifySelection: moveDownAndModifySelection: \
        moveWordLeftAndModifySelection: moveWordRightAndModifySelection: moveWordForwardAndModifySelection: moveWordBackwardAndModifySelection: moveToBeginningOfLineAndModifySelection: \
        moveToEndOfLineAndModifySelection: moveToLeftEndOfLineAndModifySelection: moveToRightEndOfLineAndModifySelection: moveToBeginningOfParagraphAndModifySelection: \
        moveToEndOfParagraphAndModifySelection: moveParagraphForwardAndModifySelection: moveParagraphBackwardAndModifySelection: moveToBeginningOfDocumentAndModifySelection: \
        moveToEndOfDocumentAndModifySelection: pageUpAndModifySelection: pageDownAndModifySelection: deleteBackward: deleteForward: deleteWordBackward: deleteWordForward: \
        deleteToBeginningOfLine: deleteToEndOfLine: deleteToBeginningOfParagraph: deleteToEndOfParagraph: deleteBackwardByDecomposingPreviousCharacter: delete: insertNewline: insertLineBreak: \
        insertNewlineIgnoringFieldEditor: insertParagraphSeparator: insertTab: insertTabIgnoringFieldEditor: insertBacktab: selectAll: selectWord: selectParagraph: selectLine: copy: cut: paste: \
        pasteAsPlainText: pasteAsRichText: scrollPageDown: scrollPageUp: scrollLineDown: scrollLineUp: scrollToBeginningOfDocument: scrollToEndOfDocument: centerSelectionInVisibleArea: \
        uppercaseWord: lowercaseWord: capitalizeWord: transpose: cancelOperation: complete:";
    let v: Vec<(&'static str, usize)> = COMMANDS.split_ascii_whitespace().map(|n| (n, crate::macrt::arm::sig::note(file!(), stringify!(tv_command), tv_command as *const () as usize))).collect();
    more::add(defs, "NSTextView", "NSText", &[], &v);
    props(defs, "NSTextView", "NSText", &[
        ("richText importsGraphics allowsImageEditing allowsDocumentBackgroundColorChange usesRuler rulerVisible usesInspectorBar usesFontPanel usesFindBar usesFindPanel incrementalSearchingEnabled \
          continuousSpellCheckingEnabled grammarCheckingEnabled smartInsertDeleteEnabled automaticQuoteSubstitutionEnabled automaticDashSubstitutionEnabled automaticTextReplacementEnabled \
          automaticSpellingCorrectionEnabled automaticLinkDetectionEnabled automaticDataDetectionEnabled automaticTextCompletionEnabled usesAdaptiveColorMappingForDarkAppearance \
          usesRolloverButtonForSelection displaysLinkToolTips acceptsGlyphInfo fieldEditor", 'b'),
        ("linkTextAttributes markedTextAttributes allowedInputSourceLocales placeholderAttributedString textHighlightAttributes", 'o'),
        ("enabledTextCheckingTypes layoutOrientation inlinePredictionType writingToolsBehavior alignment selectionGranularity", 'i'),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn t(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }
    #[test]
    fn words_and_characters_are_steps() {
        let s = t("ab  cd.e\u{301}x 😀\r\ny");
        assert_eq!((word_right(&s, 0), word_right(&s, 2), word_left(&s, 6), word_left(&s, 4)), (2, 6, 4, 0));
        assert_eq!((step_right(&s, 7), step_left(&s, 9)), (9, 7));
        assert_eq!((step_right(&s, 11), step_right(&s, 13), step_left(&s, 15)), (13, 15, 13));
        let w = word_at(&s, 5);
        assert_eq!((w.loc, w.len), (4, 2));
    }
    #[test]
    fn keys_follow_windows_habits() {
        assert_eq!(key_command(0x25, CTRL), Some("moveWordLeft:"));
        assert_eq!(key_command(0x24, SHIFT), Some("moveToLeftEndOfLineAndModifySelection:"));
        assert_eq!(key_command(0x51, CTRL | ALT), None); // AltGr+Q types @
    }
    #[test]
    fn replaced_pieces_move_each_other() {
        let r = [Range { loc: 2, len: 3 }, Range { loc: 8, len: 0 }];
        let v = after(&r, &[1, 4]);
        assert_eq!((v[0].loc, v[0].len, v[1].loc, v[1].len), (2, 1, 6, 4));
    }
}
