//! More Foundation: index sets, calendars, set and array operations, archives of objects.

use super::foundation::{Num, array_items, dict_entries, new_array, new_dict, nsstr, num_ar, num_of, objects_equal, str_ar};
use super::found2::{any, charset, civil, days, set_any, tz_offset, unix};
use super::sysfw::{Two, arr, call1, call2, fresh, int, make, on, prop, set_prop};
use super::*;
use crate::macrt::shims::fmt::VaList;
use plist::{Dictionary, Uid, Value};
use std::collections::BTreeSet;

// ---------------------------------------------------------------- dictionaries and sets

extern "sysv64" fn d_init_objs(o: Id, _s: Sel, v: Id, k: Id) -> Id {
    for (k, v) in array_items(k).into_iter().zip(array_items(v)) {
        foundation::dict_set(o, k, v);
    }
    o
}
extern "sysv64" fn d_with_objs(c: usize, s: Sel, v: Id, k: Id) -> Id {
    ar(d_init_objs(send0(send0(c, sel!("alloc")), sel!("init")), s, v, k))
}
extern "sysv64" fn d_init_dict(o: Id, _s: Sel, d: Id) -> Id {
    let o = send0(o, sel!("init"));
    for (k, v) in dict_entries(d) {
        foundation::dict_set(o, k, v);
    }
    o
}
extern "sysv64" fn d_init_dict_copy(o: Id, s: Sel, d: Id, _c: u64) -> Id {
    d_init_dict(o, s, d)
}
/// `initWithObjectsAndKeys:`; SAFETY: object, key, …, nil.
pub unsafe fn init_pairs(o: Id, first: Id, va: &mut VaList) -> Id {
    let o = send0(o, sel!("init"));
    for (k, v) in foundation::nil_terminated_pairs(first, va) {
        foundation::dict_set(o, k, v);
    }
    o
}
/// `setWithObjects:`; SAFETY: objects up to nil.
pub unsafe fn set_objects(c: usize, first: Id, va: &mut VaList) -> Id {
    let v = foundation::nil_terminated(first, va);
    send1(c, sel!("setWithArray:"), arr(&v))
}
extern "sysv64" fn d_remove_keys(o: Id, _s: Sel, keys: Id) {
    for k in array_items(keys) {
        send1(o, sel!("removeObjectForKey:"), k);
    }
}
extern "sysv64" fn o_values_for(o: Id, _s: Sel, keys: Id) -> Id {
    let v: Vec<(Id, Id)> = array_items(keys)
        .into_iter()
        .map(|k| {
            let v = kvc::value_for(o, &nsstr(k));
            (k, if v == 0 { send0(host_class("NSNull"), sel!("null")) } else { v })
        })
        .collect();
    ar(new_dict(&v))
}
fn within(l: &[Id], x: Id) -> bool {
    l.iter().any(|i| objects_equal(*i, x))
}
extern "sysv64" fn s_subset(o: Id, _s: Sel, p: Id) -> i8 {
    let l = array_items(p);
    array_items(o).iter().all(|x| within(&l, *x)) as i8
}
extern "sysv64" fn s_intersects(o: Id, _s: Sel, p: Id) -> i8 {
    let l = array_items(p);
    array_items(o).iter().any(|x| within(&l, *x)) as i8
}
extern "sysv64" fn s_union(o: Id, _s: Sel, p: Id) {
    for x in array_items(p) {
        send1(o, sel!("addObject:"), x);
    }
}
extern "sysv64" fn s_minus(o: Id, _s: Sel, p: Id) {
    for x in array_items(p) {
        send1(o, sel!("removeObject:"), x);
    }
}
extern "sysv64" fn s_intersect(o: Id, _s: Sel, p: Id) {
    let l = array_items(p);
    for x in array_items(o) {
        if !within(&l, x) {
            send1(o, sel!("removeObject:"), x);
        }
    }
}
extern "sysv64" fn s_clear(o: Id, _s: Sel) {
    for x in array_items(o) {
        send1(o, sel!("removeObject:"), x);
    }
}
extern "sysv64" fn s_adding(o: Id, _s: Sel, p: Id) -> Id {
    let mut v = array_items(o);
    v.extend(array_items(p));
    send1(host_class("NSSet"), sel!("setWithArray:"), arr(&v))
}

// ---------------------------------------------------------------- arrays

extern "sysv64" fn a_reverse(o: Id, _s: Sel) -> Id {
    let mut v = array_items(o);
    v.reverse();
    send0(arr(&v), sel!("objectEnumerator"))
}
fn sorted_by(o: Id, b: usize) -> Vec<Id> {
    let mut v = array_items(o);
    v.sort_by(|x, y| (call2(b, *x, *y) as i64).cmp(&0));
    v
}
extern "sysv64" fn a_sorted_cmp(o: Id, _s: Sel, b: usize) -> Id {
    arr(&sorted_by(o, b))
}
extern "sysv64" fn a_sorted_opt(o: Id, _s: Sel, _opt: u64, b: usize) -> Id {
    arr(&sorted_by(o, b))
}
extern "sysv64" fn m_sort_cmp(o: Id, _s: Sel, b: usize) {
    let v = arr(&sorted_by(o, b));
    send1(o, sel!("setArray:"), v);
}
extern "sysv64" fn m_sort_desc(o: Id, _s: Sel, d: Id) {
    let v = send1(o, sel!("sortedArrayUsingDescriptors:"), d);
    send1(o, sel!("setArray:"), v);
}
extern "sysv64" fn m_filter(o: Id, _s: Sel, p: Id) {
    let v = send1(o, sel!("filteredArrayUsingPredicate:"), p);
    send1(o, sel!("setArray:"), v);
}
extern "sysv64" fn m_set_array(o: Id, _s: Sel, v: Id) {
    foundation::set_array(o, array_items(v));
}
fn retain_only(o: Id, f: impl Fn(usize, Id) -> bool) {
    let v: Vec<Id> = array_items(o).into_iter().enumerate().filter(|(i, x)| f(*i, *x)).map(|e| e.1).collect();
    foundation::set_array(o, v);
}
extern "sysv64" fn m_remove_objs(o: Id, _s: Sel, p: Id) {
    let l = array_items(p);
    retain_only(o, |_, x| !within(&l, x));
}
extern "sysv64" fn m_remove_range(o: Id, _s: Sel, loc: usize, len: usize) {
    retain_only(o, |i, _| i < loc || i >= loc + len);
}
extern "sysv64" fn m_remove_at(o: Id, _s: Sel, set: Id) {
    let s = indexes(set);
    retain_only(o, |i, _| !s.contains(&(i as u64)));
}
extern "sysv64" fn m_insert_at(o: Id, _s: Sel, objs: Id, set: Id) {
    for (x, i) in array_items(objs).into_iter().zip(indexes(set)) {
        send2(o, sel!("insertObject:atIndex:"), x, i as usize);
    }
}
extern "sysv64" fn a_at(o: Id, _s: Sel, set: Id) -> Id {
    let s = indexes(set);
    let v: Vec<Id> = array_items(o).into_iter().enumerate().filter(|(i, _)| s.contains(&(*i as u64))).map(|e| e.1).collect();
    arr(&v)
}
/// `BOOL (^)(id object, NSUInteger index, BOOL *stop)` over the elements.
fn each(o: Id, backwards: bool, b: usize, mut hit: impl FnMut(usize)) {
    // SAFETY: block literal: invoke pointer at +16.
    let f: extern "sysv64" fn(usize, Id, usize, *mut u8) -> usize = unsafe { std::mem::transmute(*((b + 16) as *const usize)) };
    let mut v: Vec<(usize, Id)> = array_items(o).into_iter().enumerate().collect();
    if backwards {
        v.reverse();
    }
    let mut stop = 0u8;
    for (i, x) in v {
        if f(b, x, i, &mut stop) & 0xFF != 0 {
            hit(i);
        }
        if stop != 0 {
            break;
        }
    }
}
extern "sysv64" fn a_enum_opt(o: Id, _s: Sel, opt: u64, b: usize) {
    each(o, opt & 2 != 0, b, |_| {});
}
extern "sysv64" fn a_index_passing(o: Id, _s: Sel, b: usize) -> i64 {
    let mut r = i64::MAX;
    each(o, false, b, |i| r = r.min(i as i64));
    r
}
extern "sysv64" fn a_indexes_passing(o: Id, _s: Sel, b: usize) -> Id {
    let mut r = BTreeSet::new();
    each(o, false, b, |i| {
        r.insert(i as u64);
    });
    index_set("NSIndexSet", r)
}

// ---------------------------------------------------------------- NSIndexSet

type Indexes = BTreeSet<u64>;
const NOT_FOUND: u64 = i64::MAX as u64;

fn indexes(o: Id) -> Indexes {
    any(o, |s: &mut Indexes| s.clone()).unwrap_or_default()
}
fn index_set(cls: &str, s: Indexes) -> Id {
    let o = create_instance(host_class(cls), 0);
    set_any(o, s);
    ar(o)
}
fn range(loc: u64, len: u64) -> Indexes {
    (loc..loc.saturating_add(len.min(1 << 24))).collect()
}
fn change(o: Id, f: impl FnOnce(&mut Indexes)) {
    let mut s = indexes(o);
    f(&mut s);
    set_any(o, s);
}
extern "sysv64" fn x_set(c: usize, _s: Sel) -> Id {
    index_set(&class_name(c), Indexes::new())
}
extern "sysv64" fn x_with(c: usize, _s: Sel, i: u64) -> Id {
    index_set(&class_name(c), range(i, 1))
}
extern "sysv64" fn x_with_range(c: usize, _s: Sel, loc: u64, len: u64) -> Id {
    index_set(&class_name(c), range(loc, len))
}
extern "sysv64" fn x_init(o: Id, _s: Sel, i: u64) -> Id {
    set_any(o, range(i, 1));
    o
}
extern "sysv64" fn x_init_range(o: Id, _s: Sel, loc: u64, len: u64) -> Id {
    set_any(o, range(loc, len));
    o
}
extern "sysv64" fn x_init_set(o: Id, _s: Sel, p: Id) -> Id {
    set_any(o, indexes(p));
    o
}
extern "sysv64" fn x_add(o: Id, _s: Sel, i: u64) {
    change(o, |s| {
        s.insert(i);
    })
}
extern "sysv64" fn x_remove(o: Id, _s: Sel, i: u64) {
    change(o, |s| {
        s.remove(&i);
    })
}
extern "sysv64" fn x_add_range(o: Id, _s: Sel, loc: u64, len: u64) {
    change(o, |s| s.extend(range(loc, len)))
}
extern "sysv64" fn x_remove_range(o: Id, _s: Sel, loc: u64, len: u64) {
    change(o, |s| s.retain(|i| *i < loc || *i >= loc.saturating_add(len)))
}
extern "sysv64" fn x_add_all(o: Id, _s: Sel, p: Id) {
    let p = indexes(p);
    change(o, |s| s.extend(p))
}
extern "sysv64" fn x_remove_some(o: Id, _s: Sel, p: Id) {
    let p = indexes(p);
    change(o, |s| s.retain(|i| !p.contains(i)))
}
extern "sysv64" fn x_clear(o: Id, _s: Sel) {
    change(o, |s| s.clear())
}
extern "sysv64" fn x_count(o: Id, _s: Sel) -> u64 {
    indexes(o).len() as u64
}
extern "sysv64" fn x_first(o: Id, _s: Sel) -> u64 {
    indexes(o).first().copied().unwrap_or(NOT_FOUND)
}
extern "sysv64" fn x_last(o: Id, _s: Sel) -> u64 {
    indexes(o).last().copied().unwrap_or(NOT_FOUND)
}
extern "sysv64" fn x_greater(o: Id, _s: Sel, i: u64) -> u64 {
    indexes(o).into_iter().find(|x| *x > i).unwrap_or(NOT_FOUND)
}
extern "sysv64" fn x_at_least(o: Id, _s: Sel, i: u64) -> u64 {
    indexes(o).into_iter().find(|x| *x >= i).unwrap_or(NOT_FOUND)
}
extern "sysv64" fn x_less(o: Id, _s: Sel, i: u64) -> u64 {
    indexes(o).into_iter().rev().find(|x| *x < i).unwrap_or(NOT_FOUND)
}
extern "sysv64" fn x_at_most(o: Id, _s: Sel, i: u64) -> u64 {
    indexes(o).into_iter().rev().find(|x| *x <= i).unwrap_or(NOT_FOUND)
}
extern "sysv64" fn x_contains(o: Id, _s: Sel, i: u64) -> i8 {
    indexes(o).contains(&i) as i8
}
extern "sysv64" fn x_contains_range(o: Id, _s: Sel, loc: u64, len: u64) -> i8 {
    let s = indexes(o);
    (len > 0 && (loc..loc + len).all(|i| s.contains(&i))) as i8
}
extern "sysv64" fn x_contains_all(o: Id, _s: Sel, p: Id) -> i8 {
    indexes(p).is_subset(&indexes(o)) as i8
}
extern "sysv64" fn x_equal(o: Id, _s: Sel, p: Id) -> i8 {
    (is_kind(p, "NSIndexSet") && indexes(o) == indexes(p)) as i8
}
extern "sysv64" fn x_copy(o: Id, _s: Sel, _z: usize) -> Id {
    retain(index_set("NSIndexSet", indexes(o)))
}
extern "sysv64" fn x_mcopy(o: Id, _s: Sel, _z: usize) -> Id {
    retain(index_set("NSMutableIndexSet", indexes(o)))
}
/// Copies indexes of `range` to the buffer and moves the range behind them.
extern "sysv64" fn x_get(o: Id, _s: Sel, p: *mut u64, max: u64, r: *mut Two) -> u64 {
    // SAFETY: the guest's buffer holds `max` indexes, the range may be nil.
    unsafe {
        let (a, n) = if r.is_null() { (0, NOT_FOUND) } else { ((*r).0, (*r).1) };
        let end = a.saturating_add(n);
        let v: Vec<u64> = indexes(o).into_iter().filter(|i| *i >= a && *i < end).take(max as usize).collect();
        std::ptr::copy_nonoverlapping(v.as_ptr(), p, v.len());
        if let Some(l) = v.last().filter(|_| !r.is_null()) {
            *r = Two(l + 1, end - l - 1);
        }
        v.len() as u64
    }
}
fn ranges(s: &Indexes) -> Vec<Two> {
    let mut v: Vec<Two> = Vec::new();
    for &i in s {
        match v.last_mut() {
            Some(r) if r.0 + r.1 == i => r.1 += 1,
            _ => v.push(Two(i, 1)),
        }
    }
    v
}
extern "sysv64" fn x_range_count(o: Id, _s: Sel) -> u64 {
    ranges(&indexes(o)).len() as u64
}
extern "sysv64" fn x_range_at(o: Id, _s: Sel, i: usize) -> Two {
    ranges(&indexes(o)).get(i).copied().unwrap_or_default()
}
extern "sysv64" fn x_enum(o: Id, _s: Sel, b: usize) {
    let mut stop = 0u8;
    for i in indexes(o) {
        call2(b, i as usize, &raw mut stop as usize);
        if stop != 0 {
            break;
        }
    }
}
extern "sysv64" fn x_enum_ranges(o: Id, _s: Sel, b: usize) {
    // SAFETY: block `void (^)(NSRange, BOOL *)`.
    let f: extern "sysv64" fn(usize, Two, *mut u8) = unsafe { std::mem::transmute(*((b + 16) as *const usize)) };
    let mut stop = 0u8;
    for r in ranges(&indexes(o)) {
        f(b, r, &mut stop);
        if stop != 0 {
            break;
        }
    }
}

// ---------------------------------------------------------------- NSCharacterSet

extern "sysv64" fn c_range(_c: usize, _s: Sel, loc: i64, len: i64) -> Id {
    ar(found2::cf_with_range(0, loc, len))
}
extern "sysv64" fn c_mutable(_c: usize, _s: Sel) -> Id {
    ar(found2::cf_mutable(0))
}
extern "sysv64" fn c_init(o: Id, _s: Sel) -> Id {
    let e = ar(found2::cf_mutable(0));
    set_any(o, charset(e));
    o
}
extern "sysv64" fn c_mcopy(o: Id, _s: Sel, _z: usize) -> Id {
    found2::cf_mcopy(0, o)
}
extern "sysv64" fn c_invert(o: Id, _s: Sel) {
    found2::cf_invert(o)
}
extern "sysv64" fn c_add_range(o: Id, _s: Sel, loc: i64, len: i64) {
    found2::cf_add_range(o, loc, len)
}
extern "sysv64" fn c_del_range(o: Id, _s: Sel, loc: i64, len: i64) {
    found2::cf_del_range(o, loc, len)
}
extern "sysv64" fn c_add_string(o: Id, _s: Sel, s: Id) {
    found2::cf_add_string(o, s)
}
extern "sysv64" fn c_del_string(o: Id, _s: Sel, s: Id) {
    found2::cf_del_string(o, s)
}
extern "sysv64" fn c_union(o: Id, _s: Sel, p: Id) {
    found2::cf_union(o, p)
}
extern "sysv64" fn c_intersect(o: Id, _s: Sel, p: Id) {
    found2::cf_intersect(o, p)
}
extern "sysv64" fn c_long_member(o: Id, _s: Sel, c: u32) -> i8 {
    found2::cf_member(o, c) as i8
}

// ---------------------------------------------------------------- NSCalendar, NSDateComponents

/// Names and NSCalendarUnit bits of the components.
const PARTS: [(&str, u64); 14] = [
    ("era", 2),
    ("year", 4),
    ("month", 8),
    ("day", 16),
    ("hour", 32),
    ("minute", 64),
    ("second", 128),
    ("weekday", 512),
    ("weekdayOrdinal", 1024),
    ("quarter", 2048),
    ("weekOfMonth", 4096),
    ("weekOfYear", 8192),
    ("yearForWeekOfYear", 16384),
    ("nanosecond", 32768),
];
fn offset(cal: Id, t: f64) -> i64 {
    match prop(cal, "timeZone") {
        0 => tz_offset(0, t),
        z => tz_offset(z, t),
    }
}
fn first_weekday(cal: Id) -> i64 {
    num_of(prop(cal, "firstWeekday")).map_or(2, |n| n.i()) // Monday
}
/// Week number in a period: the first week has at least four days of it (ISO).
fn week_of(day_of_period: i64, weekday_from_start: i64) -> i64 {
    (day_of_period - 1 - weekday_from_start + 10) / 7
}
fn part(cal: Id, t: f64, unit: u64) -> i64 {
    let s = t.floor() as i64 + offset(cal, t);
    let (day, sec) = (s.div_euclid(86_400), s.rem_euclid(86_400));
    let (y, m, d) = civil(day);
    let weekday = (day + 4).rem_euclid(7) + 1; // 1 = Sunday
    let in_week = (weekday - first_weekday(cal)).rem_euclid(7);
    match unit {
        2 => 1,
        4 => y,
        8 => m,
        16 => d,
        32 => sec / 3600,
        64 => sec / 60 % 60,
        128 => sec % 60,
        512 => weekday,
        1024 => (d - 1) / 7 + 1,
        2048 => (m - 1) / 3 + 1,
        4096 => week_of(d, in_week),
        8192 | 16384 => {
            // the week belongs to the year its fourth day is in
            let (wy, _, _) = civil(day - in_week + 3);
            if unit == 16384 { wy } else { (day - in_week + 3 - days(wy, 1, 1)) / 7 + 1 }
        }
        32768 => ((t - t.floor()) * 1e9) as i64,
        _ => i64::MAX,
    }
}
/// Local wall-clock seconds to UTC.
fn to_utc(cal: Id, wall: f64) -> f64 {
    let t = wall - offset(cal, wall) as f64;
    wall - offset(cal, t) as f64
}
fn month_len(y: i64, m: i64) -> i64 {
    days(y, m + 1, 1).max(if m == 12 { days(y + 1, 1, 1) } else { 0 }) - days(y, m, 1)
}
fn add(cal: Id, t: f64, unit: u64, n: i64) -> f64 {
    let secs = match unit {
        32 => 3600.0,
        64 => 60.0,
        128 => 1.0,
        32768 => 1e-9,
        _ => 0.0,
    };
    if secs != 0.0 {
        return t + secs * n as f64;
    }
    let wall = t + offset(cal, t) as f64;
    let (day, sec) = ((wall / 86_400.0).floor() as i64, wall.rem_euclid(86_400.0));
    let (y, m, d) = civil(day);
    let months = match unit {
        4 | 16384 => Some(12 * n),
        8 => Some(n),
        2048 => Some(3 * n),
        _ => None,
    };
    let day = match months {
        Some(k) => {
            let k = y * 12 + m - 1 + k;
            let (y, m) = (k.div_euclid(12), k.rem_euclid(12) + 1);
            days(y, m, d.min(month_len(y, m)))
        }
        None if matches!(unit, 4096 | 8192 | 256 | 1024) => day + 7 * n,
        None => day + n,
    };
    to_utc(cal, day as f64 * 86_400.0 + sec)
}
fn comp(c: Id, name: &str) -> Option<i64> {
    num_of(prop(c, name)).map(|n| n.i()).filter(|v| *v != i64::MAX)
}
fn day_start(cal: Id, t: f64) -> f64 {
    let wall = t + offset(cal, t) as f64;
    to_utc(cal, (wall / 86_400.0).floor() * 86_400.0)
}
extern "sysv64" fn cal_current(c: usize, s: Sel) -> Id {
    fresh(c, s)
}
extern "sysv64" fn cal_with(c: usize, s: Sel, id: Id) -> Id {
    cal_init(fresh(c, s), s, id)
}
extern "sysv64" fn cal_init(o: Id, _s: Sel, id: Id) -> Id {
    set_prop(o, "calendarIdentifier", id);
    o
}
extern "sysv64" fn cal_id(o: Id, _s: Sel) -> Id {
    match prop(o, "calendarIdentifier") {
        0 => str_ar("gregorian"),
        i => i,
    }
}
extern "sysv64" fn cal_first(o: Id, _s: Sel) -> i64 {
    first_weekday(o)
}
extern "sysv64" fn cal_tz(o: Id, _s: Sel) -> Id {
    match prop(o, "timeZone") {
        0 => send0(host_class("NSTimeZone"), sel!("localTimeZone")),
        z => z,
    }
}
extern "sysv64" fn cal_copy(o: Id, _s: Sel, _z: usize) -> Id {
    let n = create_instance(class_of(o), 0);
    for k in ["calendarIdentifier", "timeZone", "locale", "firstWeekday", "minimumDaysInFirstWeek"] {
        set_prop(n, k, prop(o, k));
    }
    n
}
extern "sysv64" fn cal_part(o: Id, _s: Sel, unit: u64, d: Id) -> i64 {
    part(o, unix(d), unit)
}
extern "sysv64" fn cal_parts(o: Id, _s: Sel, units: u64, d: Id) -> Id {
    let c = make("NSDateComponents");
    let t = unix(d);
    for (n, u) in PARTS {
        if units & u != 0 {
            set_prop(c, n, int(part(o, t, u)));
        }
    }
    if units & (1 << 20) != 0 {
        set_prop(c, "calendar", o);
    }
    if units & (1 << 21) != 0 {
        set_prop(c, "timeZone", cal_tz(o, 0));
    }
    c
}
extern "sysv64" fn cal_parts_in(o: Id, s: Sel, tz: Id, d: Id) -> Id {
    let c = ar(cal_copy(o, s, 0));
    set_prop(c, "timeZone", tz);
    cal_parts(c, s, u64::MAX, d)
}
extern "sysv64" fn cal_date(o: Id, _s: Sel, c: Id) -> Id {
    let g = |n: &str, d: i64| comp(c, n).unwrap_or(d);
    let cal = match prop(c, "timeZone") {
        0 => o,
        z => {
            let n = ar(cal_copy(o, 0, 0));
            set_prop(n, "timeZone", z);
            n
        }
    };
    let k = g("year", 1) * 12 + g("month", 1) - 1;
    let mut day = days(k.div_euclid(12), k.rem_euclid(12) + 1, 1) + g("day", 1) - 1;
    if let (Some(w), None) = (comp(c, "weekOfYear"), comp(c, "day")) {
        // Monday of week 1 is in the week of 4 January
        let y = comp(c, "yearForWeekOfYear").unwrap_or(g("year", 1));
        let jan4 = days(y, 1, 4);
        let first = jan4 - ((jan4 + 4).rem_euclid(7) + 1 - first_weekday(o)).rem_euclid(7);
        let wd = comp(c, "weekday").map_or(0, |d| (d - first_weekday(o)).rem_euclid(7));
        day = first + 7 * (w - 1) + wd;
    }
    let secs = g("hour", 0) * 3600 + g("minute", 0) * 60 + g("second", 0);
    let wall = (day * 86_400 + secs) as f64 + g("nanosecond", 0) as f64 / 1e9;
    found2::date_ar(to_utc(cal, wall))
}
extern "sysv64" fn cal_add_unit(o: Id, _s: Sel, unit: u64, n: i64, d: Id, _opt: u64) -> Id {
    found2::date_ar(add(o, unix(d), unit, n))
}
extern "sysv64" fn cal_add(o: Id, _s: Sel, c: Id, d: Id, _opt: u64) -> Id {
    let mut t = unix(d);
    for (n, u) in PARTS {
        if let Some(v) = comp(c, n) {
            t = add(o, t, u, v);
        }
    }
    found2::date_ar(t)
}
/// The span from `a` to `b` in the wanted units, largest first.
extern "sysv64" fn cal_between(o: Id, _s: Sel, units: u64, a: Id, b: Id, _opt: u64) -> Id {
    let c = make("NSDateComponents");
    let (mut t, end) = (unix(a), unix(b));
    for (n, u) in [("year", 4u64), ("month", 8), ("weekOfYear", 8192), ("day", 16), ("hour", 32), ("minute", 64), ("second", 128), ("nanosecond", 32768)] {
        if units & u == 0 {
            continue;
        }
        let approx = match u {
            4 => 31_556_952.0,
            8 => 2_629_746.0,
            8192 => 604_800.0,
            16 => 86_400.0,
            32 => 3600.0,
            64 => 60.0,
            128 => 1.0,
            _ => 1e-9,
        };
        let up = end >= t;
        let mut k = ((end - t) / approx).trunc() as i64;
        let passes = |k: i64| if up { add(o, t, u, k) > end } else { add(o, t, u, k) < end };
        let step = if up { 1 } else { -1 };
        if u <= 16 || u == 8192 {
            while k != 0 && passes(k) {
                k -= step;
            }
            while !passes(k + step) {
                k += step;
            }
        }
        t = add(o, t, u, k);
        set_prop(c, n, int(k));
    }
    c
}
extern "sysv64" fn cal_start(o: Id, _s: Sel, d: Id) -> Id {
    found2::date_ar(day_start(o, unix(d)))
}
extern "sysv64" fn cal_same_day(o: Id, _s: Sel, a: Id, b: Id) -> i8 {
    (day_start(o, unix(a)) == day_start(o, unix(b))) as i8
}
fn is_day(o: Id, d: Id, n: i64) -> i8 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    (day_start(o, unix(d)) == day_start(o, add(o, now, 16, n))) as i8
}
extern "sysv64" fn cal_today(o: Id, _s: Sel, d: Id) -> i8 {
    is_day(o, d, 0)
}
extern "sysv64" fn cal_yesterday(o: Id, _s: Sel, d: Id) -> i8 {
    is_day(o, d, -1)
}
extern "sysv64" fn cal_tomorrow(o: Id, _s: Sel, d: Id) -> i8 {
    is_day(o, d, 1)
}
extern "sysv64" fn cal_weekend(o: Id, _s: Sel, d: Id) -> i8 {
    matches!(part(o, unix(d), 512), 1 | 7) as i8
}
extern "sysv64" fn cal_same_unit(o: Id, _s: Sel, a: Id, b: Id, unit: u64) -> i8 {
    let key = |t: f64| PARTS.iter().filter(|p| p.1 <= unit && p.1 <= 128).map(|p| part(o, t, p.1)).collect::<Vec<_>>();
    (key(unix(a)) == key(unix(b))) as i8
}
extern "sysv64" fn cal_range(o: Id, _s: Sel, small: u64, big: u64, d: Id) -> Two {
    let t = unix(d);
    match (small, big) {
        (16, 8) => Two(1, month_len(part(o, t, 4), part(o, t, 8)) as u64),
        (16, 4) => Two(1, (days(part(o, t, 4) + 1, 1, 1) - days(part(o, t, 4), 1, 1)) as u64),
        (8, 4) => Two(1, 12),
        (512, _) => Two(1, 7),
        (32, _) => Two(0, 24),
        (64 | 128, _) => Two(0, 60),
        _ => Two(NOT_FOUND, 0),
    }
}
/// Names of months and weekdays in the language of the system.
fn names(o: Id, s: Sel) -> Id {
    let _ = o;
    let n = sel_name(s);
    let month = n.contains("onth");
    let f = make("NSDateFormatter");
    let long = !n.contains("hort");
    send1(f, sel!("setDateFormat:"), str_ar(match (month, long) {
        (true, true) => "MMMM",
        (true, false) => "MMM",
        (false, true) => "EEEE",
        (false, false) => "EEE",
    }));
    // 4 January 1970 was a Sunday.
    let v: Vec<Id> = (0..if month { 12 } else { 7 })
        .map(|i| {
            let day = if month { days(1970, i + 1, 15) } else { 3 + i };
            let t = send1(f, sel!("stringFromDate:"), found2::date_ar(day as f64 * 86_400.0 + 43_200.0));
            if n.starts_with("very") { str_ar(&nsstr(t).chars().take(1).collect::<String>()) } else { t }
        })
        .collect();
    arr(&v)
}
extern "sysv64" fn cal_names(o: Id, s: Sel) -> Id {
    names(o, s)
}
extern "sysv64" fn dc_get(o: Id, s: Sel) -> i64 {
    comp(o, &sel_name(s)).unwrap_or(i64::MAX)
}
extern "sysv64" fn dc_set(o: Id, s: Sel, v: i64) {
    let n = sel_name(s);
    set_prop(o, n.trim_start_matches("set").trim_end_matches(':'), int(v));
}
extern "sysv64" fn dc_value(o: Id, _s: Sel, unit: u64) -> i64 {
    PARTS.iter().find(|p| p.1 == unit).and_then(|p| comp(o, p.0)).unwrap_or(i64::MAX)
}
extern "sysv64" fn dc_set_value(o: Id, _s: Sel, v: i64, unit: u64) {
    if let Some(p) = PARTS.iter().find(|p| p.1 == unit) {
        set_prop(o, p.0, int(v));
    }
}
extern "sysv64" fn dc_date(o: Id, s: Sel) -> Id {
    let cal = match prop(o, "calendar") {
        0 => cal_current(host_class("NSCalendar"), s),
        c => c,
    };
    cal_date(cal, s, o)
}
extern "sysv64" fn dc_equal(a: Id, _s: Sel, b: Id) -> i8 {
    (is_kind(b, "NSDateComponents") && PARTS.iter().all(|p| comp(a, p.0) == comp(b, p.0))) as i8
}
extern "sysv64" fn dc_hash(o: Id, _s: Sel) -> u64 {
    PARTS.iter().fold(7, |h: u64, p| h.wrapping_mul(31).wrapping_add(comp(o, p.0).map_or(1, |v| v as u64)))
}
/// Settings are equal only to themselves: they must not inherit what dictionaries do, whose hash changes with their content.
extern "sysv64" fn u_same(a: Id, _s: Sel, b: Id) -> i8 {
    (a == b) as i8
}
extern "sysv64" fn u_identity(o: Id, _s: Sel) -> u64 {
    o as u64
}
extern "sysv64" fn dc_copy(o: Id, _s: Sel, _z: usize) -> Id {
    let n = create_instance(class_of(o), 0);
    for k in PARTS.iter().map(|p| p.0).chain(["calendar", "timeZone"]) {
        set_prop(n, k, prop(o, k));
    }
    n
}

// ---------------------------------------------------------------- NSUserDefaults

extern "sysv64" fn u_float(o: Id, _s: Sel, k: Id) -> f32 {
    num_of(send1(o, sel!("objectForKey:"), k)).map_or(0.0, |n| n.f() as f32)
}
extern "sysv64" fn u_set_float(o: Id, _s: Sel, v: f32, k: Id) {
    send2(o, sel!("setObject:forKey:"), num_ar(Num::D(v as f64)), k);
}
extern "sysv64" fn u_init_suite(_o: Id, _s: Sel, _n: Id) -> Id {
    // Suites share the settings of the program.
    retain(kvc::defaults(0, 0))
}
extern "sysv64" fn u_all(o: Id, _s: Sel) -> Id {
    ar(new_dict(&dict_entries(o)))
}
extern "sysv64" fn u_domain(o: Id, s: Sel, name: Id) -> Id {
    if foundation::info_string("CFBundleIdentifier") == Some(nsstr(name)) { u_all(o, s) } else { 0 }
}
extern "sysv64" fn u_set_domain(o: Id, s: Sel, d: Id, name: Id) {
    u_drop_domain(o, s, name);
    for (k, v) in dict_entries(d) {
        send2(o, sel!("setObject:forKey:"), v, k);
    }
}
extern "sysv64" fn u_drop_domain(o: Id, _s: Sel, name: Id) {
    if foundation::info_string("CFBundleIdentifier") == Some(nsstr(name)) {
        for (k, _) in dict_entries(o) {
            send1(o, sel!("removeObjectForKey:"), k);
        }
    }
}
extern "sysv64" fn u_url(o: Id, _s: Sel, k: Id) -> Id {
    let t = nsstr(send1(o, sel!("objectForKey:"), k));
    if t.is_empty() {
        return 0;
    }
    let s = if t.starts_with('/') { sel!("fileURLWithPath:") } else { sel!("URLWithString:") };
    send1(host_class("NSURL"), s, str_ar(&t))
}
extern "sysv64" fn u_set_url(o: Id, _s: Sel, u: Id, k: Id) {
    let v = if u == 0 { 0 } else { send0(u, sel!("absoluteString")) };
    send2(o, sel!("setObject:forKey:"), v, k);
}

// ---------------------------------------------------------------- odds and ends

extern "sysv64" fn s_chars(c: usize, s: Sel, p: *const u16, n: usize) -> Id {
    ar(s_init_chars(send0(c, sel!("alloc")), s, p, n))
}
extern "sysv64" fn s_init_chars(o: Id, _s: Sel, p: *const u16, n: usize) -> Id {
    // SAFETY: the guest names `n` characters.
    let t = if n == 0 { String::new() } else { String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n) }) };
    send1(o, sel!("initWithString:"), str_ar(&t))
}
extern "sysv64" fn t_init_fire(o: Id, _s: Sel, date: Id, every: f64, target: Id, s: Sel, info: Id, repeats: u64) -> Id {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let first = (unix(date) - now).max(0.0);
    release(o);
    let every = if on(repeats) { every } else { first };
    retain(appkit::timer(every, target, s, info, on(repeats)))
}
extern "sysv64" fn p_memory(_o: Id, _s: Sel) -> u64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: fills the structure, whose size is set.
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        GlobalMemoryStatusEx(&mut m);
        m.ullTotalPhys
    }
}
extern "sysv64" fn o_after_modes(o: Id, _s: Sel, s: Sel, arg: Id, delay: f64, _modes: Id) {
    appkit::schedule_perform(o, s, arg, delay)
}
extern "sysv64" fn o_class_name(o: Id, _s: Sel) -> Id {
    str_ar(&class_name(class_of(o)))
}
extern "sysv64" fn th_dict(_o: Id, _s: Sel) -> Id {
    found2::shared("NSThread.dictionary", || send0(host_class("NSMutableDictionary"), sel!("new")))
}
// ---------------------------------------------------------------- keyed archives

/// State of an archiver: finished objects and the dictionaries being filled.
#[derive(Default)]
struct Writer {
    objs: Vec<Value>,
    ids: HashMap<Id, usize>,
    classes: HashMap<String, usize>,
    open: Vec<Dictionary>,
}
fn uid(i: usize) -> Value {
    Value::Uid(Uid::new(i as u64))
}
fn with_writer<R: Default>(o: Id, f: impl FnOnce(&mut Writer) -> R) -> R {
    any(o, |w: &mut Writer| f(w)).unwrap_or_default()
}
fn class_ref(w: &mut Writer, names: Vec<String>) -> usize {
    if let Some(i) = w.classes.get(&names[0]) {
        return *i;
    }
    let mut d = Dictionary::new();
    d.insert("$classname".into(), Value::String(names[0].clone()));
    d.insert("$classes".into(), Value::Array(names.iter().cloned().map(Value::String).collect()));
    w.objs.push(Value::Dictionary(d));
    w.classes.insert(names[0].clone(), w.objs.len() - 1);
    w.objs.len() - 1
}
/// Puts an object into the archive; returns its number (0 = nil).
fn write_obj(coder: Id, o: Id) -> usize {
    if o == 0 {
        return 0;
    }
    if let Some(i) = with_writer(coder, |w| w.ids.get(&o).copied()) {
        return i;
    }
    let slot = with_writer(coder, |w| {
        w.objs.push(Value::Boolean(false));
        w.ids.insert(o, w.objs.len() - 1);
        w.objs.len() - 1
    });
    let list = |v: Vec<Id>| Value::Array(v.into_iter().map(|x| uid(write_obj(coder, x))).collect());
    let mut d = Dictionary::new();
    // Swift's own string and data classes are written like ours
    let guest = !foundation::is_str(o) && !is_kind(o, "NSData") && rt(|r| r.classes.get(&class_of(o)).is_some_and(|c| !c.host));
    let name = if guest {
        with_writer(coder, |w| w.open.push(Dictionary::new()));
        send1(o, sel!("encodeWithCoder:"), coder);
        d = with_writer(coder, |w| w.open.pop().unwrap_or_default());
        class_name(class_of(o))
    } else if is_kind(o, "NSDictionary") {
        let e = dict_entries(o);
        d.insert("NS.keys".into(), list(e.iter().map(|e| e.0).collect()));
        d.insert("NS.objects".into(), list(e.iter().map(|e| e.1).collect()));
        "NSMutableDictionary".into()
    } else if is_kind(o, "NSArray") || is_kind(o, "NSSet") {
        d.insert("NS.objects".into(), list(array_items(o)));
        if is_kind(o, "NSSet") { "NSMutableSet".into() } else { "NSMutableArray".into() }
    } else if is_kind(o, "NSDate") {
        d.insert("NS.time".into(), Value::Real(unix(o) - 978_307_200.0));
        "NSDate".into()
    } else if is_kind(o, "NSURL") {
        let t = send0(o, sel!("absoluteString"));
        d.insert("NS.base".into(), uid(0));
        d.insert("NS.relative".into(), uid(write_obj(coder, t)));
        "NSURL".into()
    } else if is_kind(o, "NSColor") {
        let c = appkit::color_of(o).unwrap_or_default();
        d.insert("NSColorSpace".into(), Value::from(1));
        d.insert("NSRGB".into(), Value::Data(format!("{} {} {} {}\0", c[0], c[1], c[2], c[3]).into_bytes()));
        "NSColor".into()
    } else {
        let v = found2::to_plist(o).unwrap_or_else(|| Value::String(String::new()));
        with_writer(coder, |w| w.objs[slot] = v);
        return slot;
    };
    with_writer(coder, |w| {
        let names = if guest { vec![name, "NSObject".into()] } else { vec![name.clone(), name.replace("Mutable", ""), "NSObject".into()] };
        let c = class_ref(w, names);
        d.insert("$class".into(), uid(c));
        w.objs[slot] = Value::Dictionary(d);
    });
    slot
}
fn new_writer() -> Id {
    let c = make("NSKeyedArchiver");
    ka_init(c, 0)
}
extern "sysv64" fn ka_init(o: Id, _s: Sel) -> Id {
    set_any(o, Writer { objs: vec![Value::String("$null".into())], open: vec![Dictionary::new()], ..Default::default() });
    o
}
extern "sysv64" fn ka_init_data(o: Id, s: Sel, data: Id) -> Id {
    set_prop(o, "out", data);
    ka_init(o, s)
}
extern "sysv64" fn ka_data(o: Id, _s: Sel) -> Id {
    let v = with_writer(o, |w| {
        let mut d = Dictionary::new();
        d.insert("$version".into(), Value::from(100_000));
        d.insert("$archiver".into(), Value::String("NSKeyedArchiver".into()));
        d.insert("$top".into(), Value::Dictionary(w.open.first().cloned().unwrap_or_default()));
        d.insert("$objects".into(), Value::Array(w.objs.clone()));
        Some(Value::Dictionary(d))
    });
    let mut b = Vec::new();
    if v.is_none_or(|v| v.to_writer_binary(&mut b).is_err()) {
        return 0;
    }
    sysfw::data_ar(b)
}
extern "sysv64" fn ka_finish(o: Id, s: Sel) {
    let d = prop(o, "out");
    if d != 0 {
        send1(d, sel!("setData:"), ka_data(o, s));
    }
}
extern "sysv64" fn ka_archive(_c: usize, s: Sel, o: Id) -> Id {
    let w = new_writer();
    let i = write_obj(w, o);
    with_writer(w, |w| w.open[0].insert("root".into(), uid(i)));
    ka_data(w, s)
}
extern "sysv64" fn ka_archive_err(c: usize, s: Sel, o: Id, _secure: u64, _err: *mut Id) -> Id {
    ka_archive(c, s, o)
}
extern "sysv64" fn ka_archive_file(c: usize, s: Sel, o: Id, path: Id) -> i8 {
    let p = found2::to_win(&nsstr(path));
    std::fs::write(p, found2::data_bytes(ka_archive(c, s, o))).is_ok() as i8
}
fn store(o: Id, k: Id, v: Value) {
    with_writer(o, |w| w.open.last_mut().map(|d| d.insert(nsstr(k), v)).is_some());
}
extern "sysv64" fn ka_obj(o: Id, _s: Sel, v: Id, k: Id) {
    let i = write_obj(o, v);
    store(o, k, uid(i));
}
extern "sysv64" fn ka_int(o: Id, _s: Sel, v: i64, k: Id) {
    store(o, k, Value::from(v));
}
extern "sysv64" fn ka_int32(o: Id, _s: Sel, v: i32, k: Id) {
    store(o, k, Value::from(v as i64));
}
extern "sysv64" fn ka_bool(o: Id, _s: Sel, v: u64, k: Id) {
    store(o, k, Value::Boolean(on(v)));
}
extern "sysv64" fn ka_double(o: Id, _s: Sel, v: f64, k: Id) {
    store(o, k, Value::Real(v));
}
extern "sysv64" fn ka_float(o: Id, _s: Sel, v: f32, k: Id) {
    store(o, k, Value::Real(v as f64));
}

/// State of an unarchiver: the archive, objects made so far and the dictionary being read.
struct Source {
    objs: Vec<Value>,
    made: HashMap<usize, Id>,
    open: Vec<Dictionary>,
}
fn with_source<R: Default>(o: Id, f: impl FnOnce(&mut Source) -> R) -> R {
    any(o, |s: &mut Source| f(s)).unwrap_or_default()
}
fn open_archive(o: Id, b: &[u8]) -> bool {
    let Some(v) = Value::from_reader(std::io::Cursor::new(b)).ok().and_then(Value::into_dictionary) else { return false };
    let get = |k: &str| v.get(k).cloned();
    let (Some(Value::Array(objs)), Some(Value::Dictionary(top))) = (get("$objects"), get("$top")) else { return false };
    set_any(o, Source { objs, made: HashMap::new(), open: vec![top] });
    true
}
fn read_obj(coder: Id, i: usize) -> Id {
    let (made, v) = with_source(coder, |s| (s.made.get(&i).copied(), s.objs.get(i).cloned()));
    if let Some(o) = made {
        return o;
    }
    let keep = |o: Id| {
        with_source(coder, |s| s.made.insert(i, o));
        o
    };
    let d = match v {
        Some(Value::Dictionary(d)) if i != 0 => d,
        Some(v) if i != 0 => return keep(foundation::plist_to_obj(&v)),
        _ => return 0,
    };
    let num = |v: &Value| match v {
        Value::Uid(u) => u.get() as usize,
        _ => 0,
    };
    let names = with_source(coder, |s| {
        let c = s.objs.get(num(d.get("$class")?))?.as_dictionary()?.clone();
        Some(c.get("$classes")?.as_array()?.iter().filter_map(|n| n.as_string().map(String::from)).collect::<Vec<_>>())
    })
    .unwrap_or_default();
    let name = names.first().cloned().unwrap_or_default();
    let list = |k: &str| -> Vec<Id> {
        d.get(k).and_then(|v| v.as_array()).map(|l| l.iter().map(|v| read_obj(coder, num(v))).collect()).unwrap_or_default()
    };
    let plain = name.replace("Mutable", "");
    match plain.as_str() {
        "NSDictionary" => {
            let o = make("NSMutableDictionary");
            for (k, v) in list("NS.keys").into_iter().zip(list("NS.objects")) {
                if k != 0 && v != 0 {
                    foundation::dict_set(o, k, v);
                }
            }
            return keep(o);
        }
        "NSArray" | "NSSet" | "NSOrderedSet" => {
            let l = list("NS.objects");
            let a = ar(new_array(&l));
            let o = if plain == "NSSet" { send1(host_class("NSMutableSet"), sel!("setWithArray:"), a) } else { ar(send0(a, sel!("mutableCopy"))) };
            return keep(o);
        }
        "NSString" | "NSAttributedString" => {
            let t = d.get("NS.string").and_then(|v| v.as_string()).map(str_ar);
            let o = t.unwrap_or_else(|| read_obj(coder, d.get("NSString").map_or(0, num)));
            if plain == "NSString" {
                return keep(o);
            }
            return keep(ar(send1(send0(host_class("NSMutableAttributedString"), sel!("alloc")), sel!("initWithString:"), o)));
        }
        "NSData" => return keep(d.get("NS.data").and_then(|v| v.as_data()).map_or(0, |b| sysfw::data_ar(b.to_vec()))),
        "NSDate" => return keep(found2::date_ar(d.get("NS.time").and_then(|v| v.as_real()).unwrap_or(0.0) + 978_307_200.0)),
        "NSURL" => {
            let t = read_obj(coder, d.get("NS.relative").map_or(0, num));
            return keep(send1(host_class("NSURL"), sel!("URLWithString:"), t));
        }
        "NSColor" => {
            let nums = |k: &str| d.get(k).and_then(|v| v.as_data()).map(|b| appkit::parse_nums(&String::from_utf8_lossy(b))).unwrap_or_default();
            let c = match (nums("NSRGB")[..].to_vec(), nums("NSWhite")[..].to_vec()) {
                (v, _) if v.len() >= 3 => [v[0], v[1], v[2], v.get(3).copied().unwrap_or(1.0)],
                (_, v) if !v.is_empty() => [v[0], v[0], v[0], v.get(1).copied().unwrap_or(1.0)],
                _ => [0.0, 0.0, 0.0, 1.0],
            };
            return keep(appkit::new_color_ar(c));
        }
        _ => {}
    }
    let Some(cls) = names.iter().map(|n| rt(|r| r.class_named(n))).find(|c| *c != 0) else { return keep(0) };
    let o = send0(cls, sel!("alloc"));
    keep(o);
    with_source(coder, |s| s.open.push(d));
    let o = ar(send1(o, sel!("initWithCoder:"), coder));
    with_source(coder, |s| s.open.pop().is_some());
    keep(o)
}
extern "sysv64" fn ku_init(o: Id, _s: Sel, data: Id) -> Id {
    if open_archive(o, &found2::data_bytes(data)) { o } else { 0 }
}
extern "sysv64" fn ku_init_err(o: Id, s: Sel, data: Id, err: *mut Id) -> Id {
    let r = ku_init(o, s, data);
    if r == 0 {
        sysfw::out(err, found2::make_error("NSCocoaErrorDomain", 4864, "Die Daten konnten nicht gelesen werden."));
    }
    r
}
fn unarchive(b: &[u8]) -> Id {
    let c = make("NSKeyedUnarchiver");
    if !open_archive(c, b) {
        return 0;
    }
    let root = with_source(c, |s| match s.open[0].get("root") {
        Some(Value::Uid(u)) => u.get() as usize,
        _ => 0,
    });
    let o = read_obj(c, root);
    ar(retain(o))
}
extern "sysv64" fn ku_data(_c: usize, _s: Sel, data: Id) -> Id {
    unarchive(&found2::data_bytes(data))
}
extern "sysv64" fn ku_class(_c: usize, _s: Sel, _cls: Id, data: Id, err: *mut Id) -> Id {
    let o = unarchive(&found2::data_bytes(data));
    if o == 0 {
        sysfw::out(err, found2::make_error("NSCocoaErrorDomain", 4864, "Die Daten konnten nicht gelesen werden."));
    }
    o
}
extern "sysv64" fn ku_data_err(c: usize, s: Sel, data: Id, err: *mut Id) -> Id {
    ku_class(c, s, 0, data, err)
}
extern "sysv64" fn ku_file(_c: usize, _s: Sel, path: Id) -> Id {
    std::fs::read(found2::to_win(&nsstr(path))).map_or(0, |b| unarchive(&b))
}
fn load(o: Id, k: Id) -> Option<Value> {
    let k = nsstr(k);
    with_source(o, |s| s.open.last().and_then(|d| d.get(&k)).cloned())
}
extern "sysv64" fn ku_obj(o: Id, _s: Sel, k: Id) -> Id {
    match load(o, k) {
        Some(Value::Uid(u)) => read_obj(o, u.get() as usize),
        Some(v) => foundation::plist_to_obj(&v),
        None => 0,
    }
}
extern "sysv64" fn ku_obj_class(o: Id, s: Sel, _c: Id, k: Id) -> Id {
    ku_obj(o, s, k)
}
extern "sysv64" fn ku_has(o: Id, _s: Sel, k: Id) -> i8 {
    load(o, k).is_some() as i8
}
extern "sysv64" fn ku_double(o: Id, _s: Sel, k: Id) -> f64 {
    match load(o, k) {
        Some(Value::Real(f)) => f,
        Some(Value::Integer(i)) => i.as_signed().unwrap_or(0) as f64,
        _ => 0.0,
    }
}
extern "sysv64" fn ku_float(o: Id, s: Sel, k: Id) -> f32 {
    ku_double(o, s, k) as f32
}
extern "sysv64" fn ku_int(o: Id, _s: Sel, k: Id) -> i64 {
    match load(o, k) {
        Some(Value::Real(f)) => f as i64,
        Some(Value::Integer(i)) => i.as_signed().unwrap_or(0),
        Some(Value::Boolean(b)) => b as i64,
        _ => 0,
    }
}
extern "sysv64" fn ku_bool(o: Id, s: Sel, k: Id) -> i8 {
    (ku_int(o, s, k) != 0) as i8
}
extern "sysv64" fn zero() -> usize {
    0
}
extern "sysv64" fn one() -> usize {
    1
}
extern "sysv64" fn e_filter(o: Id, _s: Sel, b: usize) -> Id {
    let v: Vec<Id> = array_items(o).into_iter().filter(|x| call1(b, *x) & 0xFF != 0).collect();
    arr(&v)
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
    cls!("NSDictionary": "NSObject", class {
        "dictionaryWithObjects:forKeys:" => d_with_objs, "dictionaryWithDictionary:" => d_with_dict,
    } inst {
        "initWithObjects:forKeys:" => d_init_objs, "initWithObjectsAndKeys:" => asm::t_init_pairs, "initWithDictionary:" => d_init_dict,
        "initWithDictionary:copyItems:" => d_init_dict_copy,
    });
    cls!("NSMutableDictionary": "NSDictionary", class {} inst { "removeObjectsForKeys:" => d_remove_keys });
    cls!("NSSet": "NSObject", class { "setWithObjects:" => asm::t_set_objects, "setWithSet:" => set_with_set } inst {
        "isSubsetOfSet:" => s_subset, "intersectsSet:" => s_intersects, "setByAddingObjectsFromSet:" | "setByAddingObjectsFromArray:" => s_adding,
        "objectsPassingTest_:" => e_filter,
    });
    cls!("NSMutableSet": "NSSet", class { "setWithCapacity:" => fresh } inst {
        "initWithCapacity:" => init_same, "unionSet:" | "addObjectsFromArray:" => s_union, "minusSet:" => s_minus, "intersectSet:" => s_intersect,
        "removeAllObjects" => s_clear,
    });
    cls!("NSHashTable": "NSMutableSet", class { "weakObjectsHashTable" | "hashTableWithOptions:" => fresh } inst {
        "initWithOptions:capacity:" => init_same,
    });
    cls!("NSCountedSet": "NSMutableSet", class {} inst {});
    cls!("NSArray": "NSObject", class {} inst {
        "reverseObjectEnumerator" => a_reverse, "sortedArrayUsingComparator:" => a_sorted_cmp, "sortedArrayWithOptions:usingComparator:" => a_sorted_opt,
        "objectsAtIndexes:" => a_at, "enumerateObjectsWithOptions:usingBlock:" => a_enum_opt, "indexOfObjectPassingTest:" => a_index_passing,
        "indexesOfObjectsPassingTest:" => a_indexes_passing,
    });
    cls!("NSMutableArray": "NSArray", class {} inst {
        "sortUsingComparator:" => m_sort_cmp, "sortUsingDescriptors:" => m_sort_desc, "filterUsingPredicate:" => m_filter, "setArray:" => m_set_array,
        "removeObjectsInArray:" => m_remove_objs, "removeObjectsInRange:" => m_remove_range, "removeObjectsAtIndexes:" => m_remove_at,
        "insertObjects:atIndexes:" => m_insert_at,
    });
    cls!("NSIndexSet": "NSObject", class { "indexSet" => x_set, "indexSetWithIndex:" => x_with, "indexSetWithIndexesInRange:" => x_with_range } inst {
        "initWithIndex:" => x_init, "initWithIndexesInRange:" => x_init_range, "initWithIndexSet:" => x_init_set, "count" => x_count,
        "firstIndex" => x_first, "lastIndex" => x_last, "indexGreaterThanIndex:" => x_greater, "indexGreaterThanOrEqualToIndex:" => x_at_least,
        "indexLessThanIndex:" => x_less, "indexLessThanOrEqualToIndex:" => x_at_most, "containsIndex:" => x_contains, "containsIndexesInRange:" => x_contains_range,
        "containsIndexes:" => x_contains_all, "isEqual:" | "isEqualToIndexSet:" => x_equal, "hash" => x_count, "copyWithZone:" => x_copy,
        "mutableCopyWithZone:" => x_mcopy, "getIndexes:maxCount:inIndexRange:" => x_get, "rangeCount" => x_range_count, "rangeAtIndex:" => x_range_at,
        "enumerateIndexesUsingBlock:" => x_enum, "enumerateRangesUsingBlock:" => x_enum_ranges,
    });
    cls!("NSMutableIndexSet": "NSIndexSet", class {} inst {
        "addIndex:" => x_add, "removeIndex:" => x_remove, "addIndexesInRange:" => x_add_range, "removeIndexesInRange:" => x_remove_range,
        "addIndexes:" => x_add_all, "removeIndexes:" => x_remove_some, "removeAllIndexes" => x_clear,
    });
    cls!("NSCharacterSet": "NSObject", class { "characterSetWithRange:" => c_range } inst {
        // Swift changes sets it made with CFCharacterSetCreateMutable through these
        "invert" => c_invert, "addCharactersInRange:" => c_add_range, "removeCharactersInRange:" => c_del_range, "addCharactersInString:" => c_add_string,
        "removeCharactersInString:" => c_del_string, "formUnionWithCharacterSet:" => c_union, "formIntersectionWithCharacterSet:" => c_intersect,
        "mutableCopyWithZone:" => c_mcopy, "longCharacterIsMember:" => c_long_member,
    });
    cls!("NSMutableCharacterSet": "NSCharacterSet", class { "characterSet" => c_mutable } inst {
        "init" => c_init, "copyWithZone:" => c_mcopy, "invert" => c_invert, "addCharactersInRange:" => c_add_range,
        "removeCharactersInRange:" => c_del_range, "addCharactersInString:" => c_add_string, "removeCharactersInString:" => c_del_string,
        "formUnionWithCharacterSet:" => c_union, "formIntersectionWithCharacterSet:" => c_intersect,
    });
    sysfw::props(defs, "NSCalendar", "NSObject", &[("locale timeZone", 'o'), ("firstWeekday minimumDaysInFirstWeek", 'i')]);
    cls!("NSCalendar": "NSObject", class {
        "currentCalendar" | "autoupdatingCurrentCalendar" => cal_current, "calendarWithIdentifier:" => cal_with,
    } inst {
        "initWithCalendarIdentifier:" => cal_init, "calendarIdentifier" => cal_id, "firstWeekday" => cal_first, "timeZone" => cal_tz,
        "copyWithZone:" => cal_copy, "component:fromDate:" => cal_part, "components:fromDate:" => cal_parts,
        "componentsInTimeZone:fromDate:" => cal_parts_in, "dateFromComponents:" => cal_date,
        "dateByAddingUnit:value:toDate:options:" => cal_add_unit, "dateByAddingComponents:toDate:options:" => cal_add,
        "components:fromDate:toDate:options:" => cal_between, "startOfDayForDate:" => cal_start, "isDate:inSameDayAsDate:" => cal_same_day,
        "isDateInToday:" => cal_today, "isDateInYesterday:" => cal_yesterday, "isDateInTomorrow:" => cal_tomorrow, "isDateInWeekend:" => cal_weekend,
        "isDate:equalToDate:toUnitGranularity:" => cal_same_unit, "rangeOfUnit:inUnit:forDate:" => cal_range,
        "monthSymbols" | "shortMonthSymbols" | "standaloneMonthSymbols" | "shortStandaloneMonthSymbols" | "veryShortMonthSymbols"
            | "weekdaySymbols" | "shortWeekdaySymbols" | "standaloneWeekdaySymbols" | "shortStandaloneWeekdaySymbols" | "veryShortWeekdaySymbols"
            | "veryShortStandaloneWeekdaySymbols" => cal_names,
    });
    sysfw::props(defs, "NSDateComponents", "NSObject", &[("calendar timeZone", 'o'), ("leapMonth", 'b')]);
    let mut parts: Vec<(&'static str, usize)> = Vec::new();
    for (n, _) in PARTS {
        parts.push((n, crate::macrt::arm::sig::note(file!(), stringify!(dc_get), dc_get as *const () as usize)));
        parts.push((sysfw::leak(format!("set{}{}:", n[..1].to_uppercase(), &n[1..])), crate::macrt::arm::sig::note(file!(), stringify!(dc_set), dc_set as *const () as usize)));
    }
    appkit::more::add(defs, "NSDateComponents", "NSObject", &[], &parts);
    cls!("NSDateComponents": "NSObject", class {} inst {
        "valueForComponent:" => dc_value, "setValue:forComponent:" => dc_set_value, "date" => dc_date, "isEqual:" => dc_equal, "hash" => dc_hash, "copyWithZone:" => dc_copy,
    });
    cls!("NSUserDefaults": "NSMutableDictionary", class {} inst {
        "floatForKey:" => u_float, "setFloat:forKey:" => u_set_float, "initWithSuiteName:" => u_init_suite, "dictionaryRepresentation" => u_all,
        "persistentDomainForName:" => u_domain, "isEqual:" => u_same, "hash" => u_identity, "setPersistentDomain:forName:" => u_set_domain, "removePersistentDomainForName:" => u_drop_domain,
        "URLForKey:" => u_url, "setURL:forKey:" => u_set_url, "addSuiteNamed:" => zero, "volatileDomainForName:" => appkit::more::ud_volatile,
    });
    cls!("NSString": "NSObject", class { "stringWithCharacters:length:" => s_chars } inst {});
    cls!("NSTimer": "NSObject", class {} inst { "initWithFireDate:interval:target:selector:userInfo:repeats:" => t_init_fire });
    cls!("NSProcessInfo": "NSObject", class {} inst { "physicalMemory" => p_memory, "isLowPowerModeEnabled" | "thermalState" => zero });
    cls!("NSObject": "", class {} inst {
        "performSelector:withObject:afterDelay:inModes:" => o_after_modes, "className" => o_class_name, "dictionaryWithValuesForKeys:" => o_values_for,
    });
    cls!("NSThread": "NSObject", class {} inst { "threadDictionary" => th_dict });
    cls!("NSKeyedArchiver": "NSCoder", class {
        "archivedDataWithRootObject:" => ka_archive, "archivedDataWithRootObject:requiringSecureCoding:error:" => ka_archive_err,
        "archiveRootObject:toFile:" => ka_archive_file,
    } inst {
        "initRequiringSecureCoding:" | "init" => ka_init, "initForWritingWithMutableData:" => ka_init_data, "encodedData" => ka_data,
        "finishEncoding" => ka_finish, "encodeObject:forKey:" | "encodeConditionalObject:forKey:" => ka_obj, "encodeInteger:forKey:" | "encodeInt64:forKey:" => ka_int,
        "encodeInt:forKey:" | "encodeInt32:forKey:" => ka_int32, "encodeBool:forKey:" => ka_bool, "encodeDouble:forKey:" => ka_double,
        "encodeFloat:forKey:" => ka_float, "setOutputFormat:" | "setRequiresSecureCoding:" => zero, "allowsKeyedCoding" => one,
    });
    cls!("NSKeyedUnarchiver": "NSCoder", class {
        "unarchiveObjectWithData:" => ku_data, "unarchiveObjectWithFile:" => ku_file, "unarchiveTopLevelObjectWithData:error:" => ku_data_err,
        "unarchivedObjectOfClass:fromData:error:" | "unarchivedObjectOfClasses:fromData:error:" | "unarchivedArrayOfObjectsOfClass:fromData:error:" => ku_class,
    } inst {
        "initForReadingWithData:" => ku_init, "initForReadingFromData:error:" => ku_init_err, "finishDecoding" | "setRequiresSecureCoding:" => zero,
        "decodeObjectForKey:" => ku_obj, "decodeObjectOfClass:forKey:" | "decodeObjectOfClasses:forKey:" => ku_obj_class, "containsValueForKey:" => ku_has,
        "decodeDoubleForKey:" => ku_double, "decodeFloatForKey:" => ku_float,
        "decodeIntegerForKey:" | "decodeInt64ForKey:" | "decodeIntForKey:" | "decodeInt32ForKey:" => ku_int, "decodeBoolForKey:" => ku_bool,
        "allowsKeyedCoding" => one,
    });
}
extern "sysv64" fn init_same(o: Id, _s: Sel) -> Id {
    send0(o, sel!("init"))
}
extern "sysv64" fn d_with_dict(c: usize, s: Sel, d: Id) -> Id {
    ar(d_init_dict(send0(c, sel!("alloc")), s, d))
}
extern "sysv64" fn set_with_set(c: usize, _s: Sel, p: Id) -> Id {
    send1(c, sel!("setWithArray:"), p)
}
