//! NSOperationQueue and NSOperation: dependencies, limits and operations that finish on their own later.

use super::appkit::more::add;
use super::foundation::{array_items, new_array, nsstr, num_ar, num_of, str_ar, Num};
use super::sysfw::{call0, copy_block, prop, props, set_prop};
use super::*;
use std::cell::Cell;

#[derive(Default)]
struct Queue {
    waiting: Vec<Id>,
    running: Vec<Id>,
    max: i64,
    suspended: bool,
}
static QUEUES: Mutex<Option<HashMap<Id, Queue>>> = Mutex::new(None);
thread_local!(static CURRENT: Cell<Id> = const { Cell::new(0) });

fn with<R>(q: Id, f: impl FnOnce(&mut Queue) -> R) -> R {
    let mut g = QUEUES.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_default().entry(q).or_insert_with(|| Queue { max: -1, ..Default::default() }))
}
fn all() -> Vec<Id> {
    QUEUES.lock().unwrap_or_else(|e| e.into_inner()).iter().flatten().filter(|q| !q.1.waiting.is_empty()).map(|q| *q.0).collect()
}
fn flag(o: Id, k: &str) -> bool {
    num_of(prop(o, k)).is_some_and(|n| n.i() != 0)
}
fn yes(o: Id, s: Sel) -> bool {
    send0(o, s) & 0xFF != 0
}

/// Starts what may start now.
fn kick(q: Id) {
    let waiting = with(q, |q| if q.suspended { Vec::new() } else { q.waiting.clone() });
    for op in waiting {
        if !yes(op, sel!("isReady")) {
            continue;
        }
        let go = with(q, |q| {
            if q.max > 0 && q.running.len() as i64 >= q.max {
                return false;
            }
            let Some(i) = q.waiting.iter().position(|x| *x == op) else { return false };
            q.waiting.remove(i);
            q.running.push(op);
            true
        });
        if go {
            let arg = Box::into_raw(Box::new((q, op))) as usize;
            let under = prop(q, "underlyingQueue");
            if q == main_queue() {
                dispatch::main_async(crate::macrt::arm::sig::note(file!(), stringify!(run), run as *const () as usize), arg);
            } else {
                dispatch::queue_async(under, crate::macrt::arm::sig::note(file!(), stringify!(run), run as *const () as usize), arg);
            }
        }
    }
}
extern "sysv64" fn run(p: usize) {
    // SAFETY: box made in `kick`, consumed exactly once.
    let (q, op) = *unsafe { Box::from_raw(p as *mut (Id, Id)) };
    let old = CURRENT.replace(q);
    send0(op, sel!("start"));
    CURRENT.set(old);
    if yes(op, sel!("isFinished")) {
        finished(op);
    }
}
/// The operation is done: completion block, then whatever waited for it.
fn finished(op: Id) {
    static DONE: Mutex<()> = Mutex::new(());
    let first = {
        let _g = DONE.lock().unwrap_or_else(|e| e.into_inner());
        let f = !flag(op, "wmDone");
        if f {
            set_prop(op, "wmDone", num_ar(Num::I(1)));
        }
        f
    };
    if !first {
        return;
    }
    let done = prop(op, "completionBlock");
    if done != 0 {
        retain(done);
        set_prop(op, "completionBlock", 0);
        call0(done);
        ar(done);
    }
    let home = {
        let mut g = QUEUES.lock().unwrap_or_else(|e| e.into_inner());
        g.iter_mut().flatten().find_map(|(q, d)| d.running.iter().position(|x| *x == op).map(|i| {
            d.running.remove(i);
            *q
        }))
    };
    if let Some(q) = home {
        kick(q);
        // the operation may still be at work further up
        ar(op);
        ar(q);
    }
    all().into_iter().for_each(kick);
}

// ---- NSOperationQueue

fn main_queue() -> Id {
    found2::shared("NSOperationQueue.main", || create_instance(host_class("NSOperationQueue"), 0))
}
extern "sysv64" fn q_main(_c: usize, _s: Sel) -> Id {
    main_queue()
}
extern "sysv64" fn q_current(_c: usize, _s: Sel) -> Id {
    match CURRENT.get() {
        0 if crate::macrt::rt::is_main_thread() => main_queue(),
        q => q,
    }
}
extern "sysv64" fn q_add(o: Id, _s: Sel, op: Id) {
    if op == 0 {
        return;
    }
    retain(op);
    retain(o);
    with(o, |q| q.waiting.push(op));
    kick(o);
}
extern "sysv64" fn q_block(o: Id, s: Sel, b: usize) {
    q_add(o, s, b_with(host_class("NSBlockOperation"), 0, b));
}
extern "sysv64" fn q_add_all(o: Id, s: Sel, ops: Id, wait: u64) {
    let l = array_items(ops);
    l.iter().for_each(|x| q_add(o, s, *x));
    if wait & 0xFF != 0 {
        l.iter().for_each(|x| o_wait(*x, 0));
    }
}
extern "sysv64" fn q_wait(o: Id, _s: Sel) {
    while with(o, |q| !q.waiting.is_empty() || !q.running.is_empty()) {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}
extern "sysv64" fn q_cancel(o: Id, _s: Sel) {
    for op in ops(o) {
        send0(op, sel!("cancel"));
    }
}
fn ops(o: Id) -> Vec<Id> {
    with(o, |q| q.running.iter().chain(&q.waiting).copied().collect())
}
extern "sysv64" fn q_ops(o: Id, _s: Sel) -> Id {
    ar(new_array(&ops(o)))
}
extern "sysv64" fn q_count(o: Id, _s: Sel) -> usize {
    ops(o).len()
}
extern "sysv64" fn q_max(o: Id, _s: Sel) -> i64 {
    if o == main_queue() { 1 } else { with(o, |q| q.max) }
}
extern "sysv64" fn q_set_max(o: Id, _s: Sel, n: i64) {
    with(o, |q| q.max = n);
    kick(o);
}
extern "sysv64" fn q_suspended(o: Id, _s: Sel) -> i8 {
    with(o, |q| q.suspended) as i8
}
extern "sysv64" fn q_suspend(o: Id, _s: Sel, v: u64) {
    with(o, |q| q.suspended = v & 0xFF != 0);
    kick(o);
}
extern "sysv64" fn q_barrier(o: Id, s: Sel, b: usize) {
    let op = b_with(host_class("NSBlockOperation"), 0, b);
    set_prop(op, "deps", ar(new_array(&ops(o))));
    q_add(o, s, op);
}

// ---- NSOperation

fn tell(o: Id, key: &str, f: impl FnOnce()) {
    let k = str_ar(key);
    send1(o, sel!("willChangeValueForKey:"), k);
    f();
    send1(o, sel!("didChangeValueForKey:"), k);
}
extern "sysv64" fn o_start(o: Id, _s: Sel) {
    if !yes(o, sel!("isCancelled")) {
        set_prop(o, "executing_", num_ar(Num::I(1)));
        send0(o, sel!("main"));
        set_prop(o, "executing_", 0);
    }
    tell(o, "isFinished", || set_prop(o, "finished_", num_ar(Num::I(1))));
}
extern "sysv64" fn o_cancel(o: Id, _s: Sel) {
    if !flag(o, "cancelled_") {
        tell(o, "isCancelled", || set_prop(o, "cancelled_", num_ar(Num::I(1))));
    }
}
extern "sysv64" fn o_did(o: Id, s: Sel, key: Id) {
    kvo::kv_did(o, s, key);
    match nsstr(key).as_str() {
        "isFinished" | "finished" if yes(o, sel!("isFinished")) => finished(o),
        "isReady" | "ready" => all().into_iter().for_each(kick),
        _ => {}
    }
}
extern "sysv64" fn o_finished(o: Id, _s: Sel) -> i8 {
    flag(o, "finished_") as i8
}
extern "sysv64" fn o_executing(o: Id, _s: Sel) -> i8 {
    flag(o, "executing_") as i8
}
extern "sysv64" fn o_cancelled(o: Id, _s: Sel) -> i8 {
    flag(o, "cancelled_") as i8
}
extern "sysv64" fn o_ready(o: Id, _s: Sel) -> i8 {
    (flag(o, "cancelled_") || array_items(prop(o, "deps")).into_iter().all(|d| yes(d, sel!("isFinished")))) as i8
}
extern "sysv64" fn o_set_done(o: Id, _s: Sel, b: usize) {
    set_prop(o, "completionBlock", if b == 0 { 0 } else { copy_block(b) });
}
extern "sysv64" fn o_no(_o: Id, _s: Sel) -> i8 {
    0
}
extern "sysv64" fn o_nothing(_o: Id, _s: Sel) {}
extern "sysv64" fn o_deps(o: Id, _s: Sel) -> Id {
    ar(new_array(&array_items(prop(o, "deps"))))
}
extern "sysv64" fn o_add_dep(o: Id, _s: Sel, d: Id) {
    let mut l = array_items(prop(o, "deps"));
    l.push(d);
    set_prop(o, "deps", ar(new_array(&l)));
}
extern "sysv64" fn o_del_dep(o: Id, _s: Sel, d: Id) {
    let l: Vec<Id> = array_items(prop(o, "deps")).into_iter().filter(|x| *x != d).collect();
    set_prop(o, "deps", ar(new_array(&l)));
    all().into_iter().for_each(kick);
}
extern "sysv64" fn o_wait(o: Id, _s: Sel) {
    while !yes(o, sel!("isFinished")) {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

// ---- NSBlockOperation

extern "sysv64" fn b_with(c: usize, _s: Sel, b: usize) -> Id {
    let o = ar(create_instance(c, 0));
    set_prop(o, "block", copy_block(b));
    o
}
extern "sysv64" fn b_add(o: Id, _s: Sel, b: usize) {
    let mut l = array_items(prop(o, "blocks"));
    l.push(copy_block(b));
    set_prop(o, "blocks", ar(new_array(&l)));
}
extern "sysv64" fn b_main(o: Id, _s: Sel) {
    call0(prop(o, "block"));
    array_items(prop(o, "blocks")).into_iter().for_each(call0);
}

pub fn extend(d: &mut Vec<ClassDef>) {
    macro_rules! l {
        ($($n:literal => $f:expr),* $(,)?) => { &[$(($n, crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize))),*] };
    }
    props(d, "NSOperationQueue", "NSObject", &[("underlyingQueue name progress", 'o'), ("qualityOfService", 'i')]);
    add(d, "NSOperationQueue", "NSObject", l! { "mainQueue" => q_main, "currentQueue" => q_current }, l! {
        "addOperation:" => q_add, "addOperationWithBlock:" => q_block, "addOperations:waitUntilFinished:" => q_add_all, "addBarrierBlock:" => q_barrier,
        "waitUntilAllOperationsAreFinished" => q_wait, "cancelAllOperations" => q_cancel, "operations" => q_ops, "operationCount" => q_count,
        "maxConcurrentOperationCount" => q_max, "setMaxConcurrentOperationCount:" => q_set_max, "isSuspended" => q_suspended, "setSuspended:" => q_suspend,
    });
    props(d, "NSOperation", "NSObject", &[("completionBlock name", 'o'), ("queuePriority qualityOfService", 'i'), ("threadPriority", 'f')]);
    add(d, "NSOperation", "NSObject", &[], l! {
        "setCompletionBlock:" => o_set_done, "start" => o_start, "main" => o_nothing, "cancel" => o_cancel, "isCancelled" => o_cancelled, "isFinished" => o_finished, "isExecuting" => o_executing,
        "isReady" => o_ready, "isAsynchronous" => o_no, "isConcurrent" => o_no, "dependencies" => o_deps, "addDependency:" => o_add_dep,
        "removeDependency:" => o_del_dep, "waitUntilFinished" => o_wait, "didChangeValueForKey:" => o_did,
    });
    add(d, "NSBlockOperation", "NSOperation", l! { "blockOperationWithBlock:" => b_with }, l! { "addExecutionBlock:" => b_add, "main" => b_main });
}
