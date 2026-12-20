//! NSAttributedString and its mutable kinds: UTF-16 text with attribute runs.

use super::*;
use crate::macrt::objc::sysfw::make;
use std::collections::HashSet;

#[derive(Default, Clone)]
pub struct Rich {
    pub text: Vec<u16>,
    /// End offset and attribute dictionary of each run; runs are never empty.
    pub runs: Vec<(usize, Id)>,
}
impl Rich {
    pub fn new(text: Vec<u16>, attrs: Id) -> Rich {
        let runs = if text.is_empty() { Vec::new() } else { vec![(text.len(), attrs)] };
        Rich { text, runs }
    }
    /// Index of the run that contains `at` (number of runs at the end).
    fn run(&self, at: usize) -> usize {
        self.runs.partition_point(|r| r.0 <= at)
    }
    fn start(&self, run: usize) -> usize {
        if run == 0 { 0 } else { self.runs[run - 1].0 }
    }
    /// Index of the run starting at `at`, splitting one if needed.
    fn split(&mut self, at: usize) -> usize {
        let i = self.run(at);
        if i < self.runs.len() && self.start(i) < at {
            let a = self.runs[i].1;
            self.runs.insert(i, (at, a));
            return i + 1;
        }
        i
    }
    pub fn at(&self, i: usize) -> (Range, Id) {
        let r = self.run(i);
        match self.runs.get(r) {
            Some(&(end, a)) => (Range { loc: self.start(r), len: end - self.start(r) }, a),
            None => (Range { loc: self.text.len(), len: 0 }, 0),
        }
    }
    /// Runs within `from..to`: (start, end, attributes).
    pub fn within(&self, from: usize, to: usize) -> Vec<(usize, usize, Id)> {
        let mut v = Vec::new();
        let mut i = self.run(from);
        while i < self.runs.len() && self.start(i) < to {
            v.push((self.start(i).max(from), self.runs[i].0.min(to), self.runs[i].1));
            i += 1;
        }
        v
    }
    /// Joins equal neighbours around the runs `a..b`.
    fn join(&mut self, a: usize, b: usize) {
        let mut i = b.min(self.runs.len().saturating_sub(1));
        while i > a.saturating_sub(1) {
            if self.runs[i].1 == self.runs[i - 1].1 {
                self.runs.remove(i - 1);
            }
            i -= 1;
        }
    }
    pub fn set(&mut self, from: usize, to: usize, attrs: Id) {
        let to = to.min(self.text.len());
        if from >= to {
            return;
        }
        let a = self.split(from);
        let b = self.split(to);
        self.runs.splice(a..b, [(to, attrs)]);
        self.join(a, a + 1);
    }
    pub fn replace(&mut self, from: usize, to: usize, new: &Rich) {
        let n = self.text.len();
        let (from, to) = (from.min(n), to.min(n).max(from.min(n)));
        let a = self.split(from);
        let b = self.split(to);
        self.text.splice(from..to, new.text.iter().copied());
        let added = new.text.len();
        for r in &mut self.runs[b..] {
            r.0 = r.0 - (to - from) + added;
        }
        self.runs.splice(a..b, new.runs.iter().map(|r| (r.0 + from, r.1)));
        self.join(a, a + new.runs.len());
    }
    pub fn sub(&self, from: usize, to: usize) -> Rich {
        let n = self.text.len();
        let (from, to) = (from.min(n), to.min(n).max(from.min(n)));
        Rich { text: self.text[from..to].to_vec(), runs: self.within(from, to).into_iter().map(|r| (r.1 - from, r.2)).collect() }
    }
    pub fn string(&self) -> String {
        String::from_utf16_lossy(&self.text)
    }
}

#[derive(Default)]
struct Store {
    rich: Rich,
    /// Dictionaries kept alive in the list "attrs".
    known: HashSet<Id>,
    /// Dictionaries made from another one and a changed attribute.
    merged: HashMap<(Id, Vec<(String, Id)>), Id>,
}
fn with<R>(o: Id, f: impl FnOnce(&mut Store) -> R) -> R {
    if any(o, |_: &mut Store| ()).is_none() {
        set_any(o, Store::default());
    }
    any(o, f).unwrap_or_else(|| fatal("NSAttributedString ohne Inhalt"))
}
/// Text kept by a class of the program itself (a subclass of NSTextStorage).
fn foreign(o: Id) -> bool {
    guest_implements(o, sel!("string"))
}
pub fn rich(o: Id) -> Rich {
    if o == 0 {
        return Rich::default();
    }
    if !foreign(o) {
        return with(o, |s| s.rich.clone());
    }
    let text: Vec<u16> = nsstr(send0(o, sel!("string"))).encode_utf16().collect();
    let mut runs = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let mut r = Range::default();
        let a = send2(o, sel!("attributesAtIndex:effectiveRange:"), at, &raw mut r as usize);
        let end = (r.loc + r.len).clamp(at + 1, text.len());
        runs.push((end, a));
        at = end;
    }
    Rich { text, runs }
}
/// A look at the text without copying it.
pub fn look<R>(o: Id, f: impl FnOnce(&Rich) -> R) -> R {
    if o == 0 || foreign(o) { f(&rich(o)) } else { with(o, |s| f(&s.rich)) }
}
/// Keeps an attribute dictionary alive as long as the text.
fn keep(o: Id, a: Id) -> Id {
    if a == 0 || with(o, |s| s.known.contains(&a)) {
        return a;
    }
    let a = if is_kind(a, "NSMutableDictionary") { ar(send0(a, sel!("copy"))) } else { a };
    if get(o, "attrs") == 0 {
        put(o, "attrs", send0(host_class("NSMutableArray"), sel!("array")));
    }
    send1(get(o, "attrs"), sel!("addObject:"), a);
    with(o, |s| s.known.insert(a));
    a
}
fn keep_all(o: Id, mut r: Rich) -> Rich {
    for x in &mut r.runs {
        x.1 = keep(o, x.1);
    }
    r
}
fn set_rich(o: Id, r: Rich) {
    let r = keep_all(o, r);
    with(o, |s| s.rich = r);
    put(o, "string", 0);
}
/// Replaces `old` characters at `loc` by `new` blanks without attributes.
pub fn fill(o: Id, loc: usize, old: usize, new: usize) {
    with(o, |s| s.rich.replace(loc, loc + old, &Rich::new(vec![32; new], 0)));
    put(o, "string", 0);
}
pub fn new_rich(cls: &str, r: Rich) -> Id {
    let o = make(cls);
    set_rich(o, r);
    o
}
/// Tells a text storage what changed: 1 attributes, 2 characters.
fn edited(o: Id, mask: usize, loc: usize, len: usize, delta: isize) {
    if is_kind(o, "NSTextStorage") {
        super::textkit::send4(o, sel!("edited:range:changeInLength:"), mask, loc, len, delta as usize);
    }
}
pub extern "sysv64" fn as_init(o: Id, _s: Sel) -> Id {
    set_rich(o, Rich::default());
    o
}
pub extern "sysv64" fn as_init_str(o: Id, _s: Sel, t: Id) -> Id {
    as_init_attrs(o, 0, t, 0)
}
pub extern "sysv64" fn as_init_attrs(o: Id, _s: Sel, t: Id, a: Id) -> Id {
    set_rich(o, Rich::new(nsstr(t).encode_utf16().collect(), a));
    o
}
pub extern "sysv64" fn as_init_copy(o: Id, _s: Sel, t: Id) -> Id {
    let r = rich(t);
    set_rich(o, r);
    o
}
pub extern "sysv64" fn as_set_rich(o: Id, _s: Sel, t: Id) {
    let n = send0(o, sel!("length"));
    send3(o, sel!("replaceCharactersInRange:withAttributedString:"), 0, n, t);
}
pub extern "sysv64" fn as_string(o: Id, _s: Sel) -> Id {
    if get(o, "string") == 0 {
        put(o, "string", str_ar(&with(o, |s| s.rich.string())));
    }
    ar(retain(get(o, "string")))
}
pub extern "sysv64" fn as_len(o: Id, _s: Sel) -> usize {
    look(o, |r| r.text.len())
}
pub extern "sysv64" fn as_copy(o: Id, _s: Sel, _z: usize) -> Id {
    retain(new_rich("NSAttributedString", rich(o)))
}
pub extern "sysv64" fn as_mutable(o: Id, _s: Sel, _z: usize) -> Id {
    retain(new_rich("NSMutableAttributedString", rich(o)))
}
pub fn out_range(p: *mut Range, r: Range) {
    if !p.is_null() {
        // SAFETY: optional guest out-pointer.
        unsafe { p.write_unaligned(r) };
    }
}
pub extern "sysv64" fn as_attrs_at(o: Id, _s: Sel, i: usize, p: *mut Range) -> Id {
    let (r, a) = with(o, |s| s.rich.at(i));
    out_range(p, r);
    if a != 0 { a } else { ar(foundation::new_dict(&[])) }
}
pub extern "sysv64" fn as_attrs_long(o: Id, _s: Sel, i: usize, p: *mut Range, loc: usize, len: usize) -> Id {
    let (r, a) = look(o, |x| x.at(i));
    let (from, to) = (r.loc.max(loc), (r.loc + r.len).min(loc.saturating_add(len)));
    out_range(p, Range { loc: from, len: to.saturating_sub(from) });
    if a != 0 { a } else { ar(foundation::new_dict(&[])) }
}
pub extern "sysv64" fn as_attr_at(o: Id, _s: Sel, name: Id, i: usize, p: *mut Range) -> Id {
    let a = send2(o, sel!("attributesAtIndex:effectiveRange:"), i, p as usize);
    attr_lookup(a, &nsstr(name))
}
pub fn same_value(a: Id, b: Id) -> bool {
    a == b || a != 0 && b != 0 && send_bool1(a, sel!("isEqual:"), b)
}
/// Stretches in which one attribute has the same value, inside `loc..loc+len`.
fn stretches(o: Id, name: &str, loc: usize, len: usize) -> Vec<(Range, Id)> {
    let mut v: Vec<(Range, Id)> = Vec::new();
    for (a, b, d) in look(o, |r| r.within(loc, loc.saturating_add(len))) {
        let x = attr_lookup(d, name);
        match v.last_mut() {
            Some((r, old)) if same_value(*old, x) => r.len = b - r.loc,
            _ => v.push((Range { loc: a, len: b - a }, x)),
        }
    }
    v
}
pub extern "sysv64" fn as_attr_long(o: Id, _s: Sel, name: Id, i: usize, p: *mut Range, within: Range) -> Id {
    // five register arguments come first: the range lies on the stack as a whole
    let (loc, len) = (within.loc, within.len);
    let hit = stretches(o, &nsstr(name), loc, len).into_iter().find(|(r, _)| i >= r.loc && i < r.loc + r.len);
    let (r, v) = hit.unwrap_or((Range { loc: i, len: 0 }, 0));
    out_range(p, r);
    v
}
/// Calls a block (value, range, stop); true to go on.
fn each(b: usize, v: Id, r: Range) -> bool {
    let mut stop = 0u8;
    // SAFETY: block of the guest with this signature.
    unsafe {
        let f: extern "sysv64" fn(usize, Id, usize, usize, *mut u8) = std::mem::transmute(*((b + 16) as *const usize));
        f(b, v, r.loc, r.len, &mut stop);
    }
    stop == 0
}
pub extern "sysv64" fn as_enum_attr(o: Id, _s: Sel, name: Id, loc: usize, len: usize, opts: u64, b: usize) {
    let mut v = stretches(o, &nsstr(name), loc, len);
    if opts & 2 != 0 {
        v.reverse();
    }
    for (r, x) in v {
        let x = if x != 0 { ar(retain(x)) } else { 0 };
        if !each(b, x, r) {
            break;
        }
    }
}
pub extern "sysv64" fn as_enum_attrs(o: Id, _s: Sel, loc: usize, len: usize, opts: u64, b: usize) {
    let mut v = look(o, |r| r.within(loc, loc.saturating_add(len)));
    if opts & 2 != 0 {
        v.reverse();
    }
    for (a, e, d) in v {
        let d = if d != 0 { ar(retain(d)) } else { ar(foundation::new_dict(&[])) };
        if !each(b, d, Range { loc: a, len: e - a }) {
            break;
        }
    }
}
pub extern "sysv64" fn as_sub(o: Id, _s: Sel, loc: usize, len: usize) -> Id {
    new_rich("NSAttributedString", look(o, |r| r.sub(loc, loc.saturating_add(len))))
}
pub extern "sysv64" fn as_equal(o: Id, _s: Sel, x: Id) -> i8 {
    if o == x {
        return 1;
    }
    if x == 0 || !is_kind(x, "NSAttributedString") {
        return 0;
    }
    let (a, b) = (rich(o), rich(x));
    let same = |a: Id, b: Id| a == b || send_bool1(if a != 0 { a } else { ar(foundation::new_dict(&[])) }, sel!("isEqual:"), if b != 0 { b } else { ar(foundation::new_dict(&[])) });
    (a.text == b.text && a.runs.len() == b.runs.len() && a.runs.iter().zip(&b.runs).all(|(p, q)| p.0 == q.0 && same(p.1, q.1))) as i8
}
fn merged(o: Id, old: Id, new: &[(String, Id, Id)]) -> Id {
    let key = (old, new.iter().map(|n| (n.0.clone(), n.2)).collect::<Vec<_>>());
    if let Some(d) = with(o, |s| s.merged.get(&key).copied()) {
        return d;
    }
    let mut e = if old == 0 { Vec::new() } else { dict_entries(old) };
    for (n, k, v) in new {
        e.retain(|x| nsstr(x.0) != *n);
        if *v != 0 {
            e.push((*k, *v));
        }
    }
    let d = keep(o, ar(foundation::new_dict(&e)));
    with(o, |s| s.merged.insert(key, d));
    d
}
/// Changes attributes of `loc..loc+len`; a value of 0 removes one.
fn change(o: Id, loc: usize, len: usize, new: &[(String, Id, Id)]) {
    if foreign(o) {
        for (a, b, d) in look(o, |r| r.within(loc, loc.saturating_add(len))) {
            let mut e = if d == 0 { Vec::new() } else { dict_entries(d) };
            for (n, k, v) in new {
                e.retain(|x| nsstr(x.0) != *n);
                if *v != 0 {
                    e.push((*k, *v));
                }
            }
            send3(o, sel!("setAttributes:range:"), ar(foundation::new_dict(&e)), a, b - a);
        }
        return;
    }
    for (a, b, d) in with(o, |s| s.rich.within(loc, loc.saturating_add(len))) {
        let n = merged(o, d, new);
        if n != d {
            with(o, |s| s.rich.set(a, b, n));
        }
    }
    edited(o, 1, loc, len, 0);
}
pub extern "sysv64" fn as_set_attrs(o: Id, _s: Sel, a: Id, loc: usize, len: usize) {
    let a = keep(o, a);
    with(o, |s| s.rich.set(loc, loc.saturating_add(len), a));
    edited(o, 1, loc, len, 0);
}
pub extern "sysv64" fn as_add_attrs(o: Id, _s: Sel, a: Id, loc: usize, len: usize) {
    if a != 0 {
        let e: Vec<_> = dict_entries(a).into_iter().map(|(k, v)| (nsstr(k), k, v)).collect();
        change(o, loc, len, &e)
    }
}
pub extern "sysv64" fn as_add_attr(o: Id, _s: Sel, k: Id, v: Id, loc: usize, len: usize) {
    change(o, loc, len, &[(nsstr(k), k, v)])
}
pub extern "sysv64" fn as_remove_attr(o: Id, _s: Sel, k: Id, loc: usize, len: usize) {
    change(o, loc, len, &[(nsstr(k), k, 0)])
}
pub extern "sysv64" fn as_append(o: Id, _s: Sel, t: Id) {
    let n = send0(o, sel!("length"));
    send3(o, sel!("replaceCharactersInRange:withAttributedString:"), n, 0, t);
}
pub extern "sysv64" fn as_insert(o: Id, _s: Sel, t: Id, at: usize) {
    send3(o, sel!("replaceCharactersInRange:withAttributedString:"), at, 0, t);
}
pub extern "sysv64" fn as_delete(o: Id, _s: Sel, loc: usize, len: usize) {
    send3(o, sel!("replaceCharactersInRange:withString:"), loc, len, str_ar(""));
}
fn swap(o: Id, loc: usize, len: usize, new: Rich) {
    let new = keep_all(o, new);
    let (n, total) = (new.text.len(), with(o, |s| s.rich.text.len()));
    let len = len.min(total.saturating_sub(loc));
    with(o, |s| s.rich.replace(loc, loc + len, &new));
    put(o, "string", 0);
    edited(o, if new.runs.is_empty() { 2 } else { 3 }, loc, len, n as isize - len as isize);
}
pub extern "sysv64" fn as_replace(o: Id, _s: Sel, loc: usize, len: usize, t: Id) {
    let new: Vec<u16> = nsstr(t).encode_utf16().collect();
    // new text takes the attributes of the first replaced character, or of the one before
    let a = with(o, |s| s.rich.at(if len == 0 && loc > 0 { loc - 1 } else { loc }).1);
    swap(o, loc, len, Rich::new(new, a));
}
pub extern "sysv64" fn as_replace_rich(o: Id, _s: Sel, loc: usize, len: usize, t: Id) {
    if foreign(o) {
        let new = rich(t);
        send3(o, sel!("replaceCharactersInRange:withString:"), loc, len, send0(t, sel!("string")));
        let mut at = 0;
        for (end, a) in new.runs {
            send3(o, sel!("setAttributes:range:"), if a != 0 { a } else { ar(foundation::new_dict(&[])) }, loc + at, end - at);
            at = end;
        }
        return;
    }
    let new = if is_kind(t, "NSAttributedString") { rich(t) } else { Rich::new(nsstr(t).encode_utf16().collect(), 0) };
    swap(o, loc, len, new);
}
pub extern "sysv64" fn as_set_string(o: Id, _s: Sel, t: Id) {
    let n = send0(o, sel!("length"));
    send3(o, sel!("replaceCharactersInRange:withString:"), 0, n, t);
}
/// Parts of the text with one font each, for drawing on one line.
fn parts(o: Id) -> Vec<(String, Id)> {
    look(o, |r| r.within(0, r.text.len()).into_iter().map(|(a, b, d)| (String::from_utf16_lossy(&r.text[a..b]), d)).collect())
}
pub extern "sysv64" fn as_size(o: Id, _s: Sel) -> Size {
    let mut z = Size::default();
    for (t, a) in parts(o) {
        let (f, _) = text_attrs(a);
        let (w, hh) = win::measure(&t, f.size, f.bold, f.mono);
        z.w += w;
        z.h = z.h.max(hh);
    }
    z
}
pub extern "sysv64" fn as_draw_at(o: Id, _s: Sel, p: Point) {
    let mut x = p.x;
    for (t, a) in parts(o) {
        let (f, _) = text_attrs(a);
        let (w, hh) = win::measure(&t, f.size, f.bold, f.mono);
        draw_text(&t, Rect { x, y: p.y, w, h: hh }, a, false);
        x += w;
    }
}
pub extern "sysv64" fn as_draw_in(o: Id, s: Sel, r: Rect) {
    match &parts(o)[..] {
        [(t, a)] => draw_text(t, r, *a, true),
        _ => as_draw_at(o, s, Point { x: r.x, y: r.y }),
    }
}
pub extern "sysv64" fn as_draw_opts(o: Id, s: Sel, r: Rect, _opts: u64, _ctx: Id) {
    as_draw_in(o, s, r)
}
pub extern "sysv64" fn as_bounds(o: Id, _s: Sel, max: Size, _opts: u64, _ctx: Id) -> Rect {
    let p = parts(o);
    wrapped(&p.iter().map(|x| x.0.as_str()).collect::<String>(), text_attrs(p.first().map_or(0, |r| r.1)).0, max)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn t(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }
    #[test]
    fn runs_follow_edits() {
        let mut r = Rich::new(t("Hallo Welt"), 1);
        r.set(6, 10, 2);
        assert_eq!(r.runs, [(6, 1), (10, 2)]);
        r.replace(3, 7, &Rich::new(t("--"), 3));
        assert_eq!((r.string().as_str(), r.runs.clone()), ("Hal--elt", vec![(3, 1), (5, 3), (8, 2)]));
        r.set(0, 8, 4);
        assert_eq!(r.runs, [(8, 4)]);
        r.replace(0, 8, &Rich::default());
        assert!(r.runs.is_empty() && r.text.is_empty());
        r.replace(0, 0, &Rich::new(t("ab"), 5));
        r.replace(2, 2, &Rich::new(t("cd"), 5));
        assert_eq!((r.string().as_str(), r.runs.clone(), r.at(3).1), ("abcd", vec![(4, 5)], 5));
        assert_eq!(r.sub(1, 3).runs, [(2, 5)]);
    }
}
