//! Views of interface files keep the frames stored there. Their constraints are turned into
//! springs (`autoresize`) here, so that they also follow when their superview changes its size.

use super::extra::Constraint;
use super::*;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Side {
    Start,
    End,
    Mid,
}
type Node = (Id, Side);

/// Axis (0: across, 1: down) and side of an attribute; None for sizes.
fn node(at: i64) -> Option<(usize, Side)> {
    Some(match at {
        1 | 5 => (0, Side::Start),
        2 | 6 => (0, Side::End),
        9 => (0, Side::Mid),
        3 => (1, Side::Start),
        4 => (1, Side::End),
        10..=12 => (1, Side::Mid),
        _ => return None,
    })
}
/// Has a size of its own along the axis.
fn firm(v: Id, axis: usize) -> bool {
    let k = vread(v, |d| d.kind);
    match k {
        Kind::Button | Kind::TextField | Kind::PopUp | Kind::Image | Kind::Segmented | Kind::Stepper => true,
        Kind::Slider | Kind::Progress => axis == 1,
        _ => false,
    }
}

pub fn from_constraints(cons: &[Constraint]) {
    let mut by: HashMap<Id, Vec<Constraint>> = HashMap::new();
    if std::env::var_os("MACHDOCK_SPRINGS").is_some() {
        for c in cons {
            let n = |v: Id| if v == 0 { "-".into() } else if is_view(v) { let f = vread(v, |d| d.frame); format!("{}@{:x} {:?}", class_name(class_of(v)), v & 0xFFFFF, (f.x, f.y, f.w, f.h)) } else { class_name(class_of(v)) };
            eprintln!("[spring] {} .{} {} {} .{} p{}", n(c.a), c.at_a, c.rel, n(c.b), c.at_b, c.prio);
        }
    }
    for c in cons.iter().filter(|c| c.rel == 0 && c.prio > 300.0 && c.a != 0 && is_view(c.a)) {
        let up = |v: Id| if v != 0 && is_view(v) { vread(v, |d| d.superview) } else { 0 };
        // the view that holds both: their common superview or one of the two
        let s = match c.b {
            0 => up(c.a),
            b if !is_view(b) || up(b) == c.a => c.a,
            b if up(c.a) == b => b,
            b if up(c.a) == up(b) => up(b),
            _ => continue,
        };
        if s != 0 {
            by.entry(s).or_default().push(*c);
        }
    }
    for (s, cs) in &by {
        for axis in 0..2 {
            spring(*s, axis, cs);
        }
    }
    let depth = |mut v: Id| {
        let mut n = 0;
        while v != 0 && n < 99 {
            v = vread(v, |d| d.superview);
            n += 1;
        }
        n
    };
    let mut order: Vec<Id> = by.keys().copied().collect();
    order.sort_by_key(|v| (depth(*v), *v));
    for s in order {
        for axis in 0..2 {
            settle(s, axis, &by[&s]);
        }
    }
}
/// Frames in interface files can be out of date: puts views that are clearly not where their
/// constraints want them into the right place.
fn settle(s: Id, axis: usize, cs: &[Constraint]) {
    let (full, flipped) = vread(s, |d| (if axis == 0 { d.frame.w } else { d.frame.h }, d.flipped));
    let down = axis == 1 && !flipped;
    let span = |v: Id| {
        let f = vread(v, |d| d.frame);
        if axis == 0 { (f.x, f.w) } else if down { (full - f.y - f.h, f.h) } else { (f.y, f.h) }
    };
    let mut size: HashMap<Id, f64> = HashMap::new();
    for c in cs.iter().filter(|c| c.at_a == 7 + axis as i64 && (c.b == 0 || c.at_b == 0)) {
        size.insert(c.a, c.c);
    }
    let mut at: HashMap<Node, f64> = HashMap::from([((s, Side::Start), 0.0), ((s, Side::End), full)]);
    for _ in 0..cs.len() + 2 {
        let before = at.len();
        for c in cs.iter().filter(|c| c.prio > 999.0 && c.mul == 1.0 && c.b != 0) {
            let (Some((x, p)), Some((y, q))) = (node(c.at_a), node(c.at_b)) else { continue };
            if x != axis || y != axis || p == Side::Mid || q == Side::Mid {
                continue;
            }
            let (a, b) = ((c.a, p), (if is_view(c.b) { c.b } else { s }, q));
            if let Some(&v) = at.get(&b) {
                at.entry(a).or_insert(v + c.c);
            } else if let Some(&v) = at.get(&a) {
                at.entry(b).or_insert(v - c.c);
            }
        }
        for (v, z) in &size {
            if let Some(&a) = at.get(&(*v, Side::Start)) {
                at.entry((*v, Side::End)).or_insert(a + z);
            } else if let Some(&b) = at.get(&(*v, Side::End)) {
                at.entry((*v, Side::Start)).or_insert(b - z);
            }
        }
        if at.len() == before {
            break;
        }
    }
    let views: HashSet<Id> = at.keys().map(|k| k.0).filter(|v| *v != s && vread(*v, |d| d.superview) == s).collect();
    for v in views {
        let (a0, z0) = span(v);
        let (a, z) = match (at.get(&(v, Side::Start)), at.get(&(v, Side::End))) {
            (Some(a), Some(b)) if !firm(v, axis) => (*a, (b - a).max(0.0)),
            (Some(a), _) => (*a, z0),
            (_, Some(b)) => (b - z0, z0),
            _ => continue,
        };
        // small differences come from other fonts
        if (a - a0).abs() <= 8.0 && (z - z0).abs() <= 8.0 {
            continue;
        }
        let old = vwrite(v, |d| {
            let old = Size { w: d.frame.w, h: d.frame.h };
            if axis == 0 {
                (d.frame.x, d.frame.w) = (a, z);
            } else {
                (d.frame.y, d.frame.h) = (if down { full - a - z } else { a }, z);
            }
            old
        });
        resize_subviews(v, old);
    }
}

fn spring(s: Id, axis: usize, cs: &[Constraint]) {
    let mut links: HashMap<Node, Vec<Node>> = HashMap::new();
    let mut fixed: HashSet<Id> = HashSet::new();
    let mut views: HashSet<Id> = HashSet::new();
    for c in cs {
        let (Some((x, p)), q) = (node(c.at_a), node(c.at_b)) else {
            if c.at_a == 7 + axis as i64 && (c.b == 0 || c.at_b == 0) {
                fixed.insert(c.a);
                views.insert(c.a);
            }
            continue;
        };
        let Some((_, q)) = q.filter(|_| x == axis && c.b != 0) else { continue };
        let b = if is_view(c.b) { c.b } else { s };
        for (n, m) in [((c.a, p), (b, q)), ((b, q), (c.a, p))] {
            links.entry(n).or_default().push(m);
        }
        views.extend([c.a, b]);
    }
    views.remove(&s);
    let hard = fixed.clone();
    fixed.extend(views.iter().copied().filter(|v| firm(*v, axis)));
    let reach = |from: Side, without: Id, fixed: &HashSet<Id>| -> HashSet<Node> {
        let mut seen = HashSet::from([(s, from)]);
        let mut todo = vec![(s, from)];
        while let Some(n) = todo.pop() {
            let mut next = links.get(&n).cloned().unwrap_or_default();
            if n.0 != s && n.0 != without && fixed.contains(&n.0) {
                next.extend([(n.0, Side::Start), (n.0, Side::End), (n.0, Side::Mid)]);
            }
            for m in next {
                if m.0 != s && seen.insert(m) {
                    todo.push(m);
                }
            }
        }
        seen
    };
    let width = |v: Id| vread(v, |d| if axis == 0 { d.frame.w } else { d.frame.h });
    let ends = |v: Id, fixed: &HashSet<Id>| (reach(Side::Start, v, fixed).contains(&(v, Side::Start)), reach(Side::End, v, fixed).contains(&(v, Side::End)));
    // in a row of texts and buttons that reaches from edge to edge the widest one gives way
    loop {
        let soft = fixed.iter().copied().filter(|v| !hard.contains(v) && ends(*v, &fixed) == (true, true)).max_by(|a, b| width(*a).total_cmp(&width(*b)).then(a.cmp(b)));
        match soft {
            Some(v) => fixed.remove(&v),
            None => break,
        };
    }
    let flipped = vread(s, |d| d.flipped);
    let (near, far) = if axis == 0 { (1, 4) } else if flipped { (8, 32) } else { (32, 8) };
    let size = if axis == 0 { 2 } else { 16 };
    let all: Vec<HashSet<Node>> = [Side::Start, Side::End, Side::Mid].into_iter().map(|f| reach(f, 0, &fixed)).collect();
    for v in views {
        if vread(v, |d| d.superview) != s {
            continue;
        }
        let any = |r: &HashSet<Node>| [Side::Start, Side::End, Side::Mid].iter().any(|x| r.contains(&(v, *x)));
        let m = if !fixed.contains(&v) && ends(v, &fixed) == (true, true) {
            size
        } else if any(&all[0]) {
            far
        } else if any(&all[1]) {
            near
        } else if any(&all[2]) {
            near | far
        } else {
            continue;
        };
        vwrite(v, |d| d.autoresize = d.autoresize & !(near | far | size) | m);
        vwrite(s, |d| d.autoresizes_subviews = true);
    }
}
