//! Grand Central Dispatch: queues, groups, semaphores, timers.
//!
//! Queue objects are ordinary runtime objects; their state lives here. Work runs on a
//! small pool of guest threads. The main queue is drained by the AppKit event loop or
//! by `dispatch_main`.

use super::*;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
enum Work {
    Block(usize),
    Func(usize, usize),
}

enum Item {
    Async(Work, Option<Id>),
    /// The waiting thread runs the work itself once the ticket is started.
    Sync(u64),
}

struct Queue {
    max: usize,
    fifo: VecDeque<(Item, bool)>,
    running: usize,
    barrier: bool,
    label: usize,
    specific: HashMap<usize, usize>,
}
#[derive(Default)]
struct Group {
    count: i64,
    notify: Vec<(Id, Work)>,
}
struct Timer {
    queue: Id,
    handler: Option<Work>,
    next: Option<Instant>,
    interval: Duration,
    cancelled: bool,
    cancel_handler: Option<Work>,
    suspended: bool,
    fired: u64,
    /// Merged data that was not delivered yet.
    pending: u64,
    kind: Kind,
    /// Descriptor and mask.
    watch: (usize, usize),
}
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Timer,
    Add,
    Or,
    Replace,
    Other,
}
#[derive(Default)]
struct Gcd {
    queues: HashMap<Id, Queue>,
    groups: HashMap<Id, Group>,
    sems: HashMap<Id, i64>,
    timers: HashMap<Id, Timer>,
    started: HashSet<u64>,
    ticket: u64,
    main: Id,
    global: Id,
    tasks: VecDeque<(Id, Work, Option<Id>)>,
    idle: usize,
    threads: usize,
}

static GCD: Mutex<Option<Gcd>> = Mutex::new(None);
static CHANGED: Condvar = Condvar::new();

fn lock() -> MutexGuard<'static, Option<Gcd>> {
    GCD.lock().unwrap_or_else(|e| e.into_inner())
}
fn gcd<R>(f: impl FnOnce(&mut Gcd) -> R) -> R {
    f(lock().get_or_insert_with(Gcd::default))
}
fn wait(g: MutexGuard<'static, Option<Gcd>>, until: Option<Instant>) -> (MutexGuard<'static, Option<Gcd>>, bool) {
    match until {
        None => (CHANGED.wait(g).unwrap_or_else(|e| e.into_inner()), true),
        Some(t) => {
            let now = Instant::now();
            if now >= t {
                return (g, false);
            }
            (CHANGED.wait_timeout(g, t - now).unwrap_or_else(|e| e.into_inner()).0, true)
        }
    }
}

thread_local! {
    static CURRENT: std::cell::Cell<Id> = const { std::cell::Cell::new(0) };
}

pub fn reset() {
    *lock() = None;
    CHANGED.notify_all();
}

fn new_queue(label: usize, max: usize) -> Queue {
    Queue { max, fifo: VecDeque::new(), running: 0, barrier: false, label, specific: HashMap::new() }
}
fn immortal(cls: &str) -> Id {
    let o = create_instance(host_class(cls), 0);
    rt(|r| r.rc.remove(&o));
    o
}
pub fn main_queue() -> Id {
    let m = gcd(|g| g.main);
    if m != 0 {
        return m;
    }
    let o = immortal("OS_dispatch_queue_main");
    gcd(|g| {
        g.queues.insert(o, new_queue(c"com.apple.main-thread".as_ptr() as usize, 1));
        g.main = o;
    });
    o
}
fn global_queue() -> Id {
    let m = gcd(|g| g.global);
    if m != 0 {
        return m;
    }
    let o = immortal("OS_dispatch_queue_global");
    gcd(|g| {
        g.queues.insert(o, new_queue(c"com.apple.root.default-qos".as_ptr() as usize, usize::MAX));
        g.global = o;
    });
    o
}

fn run_work(q: Id, w: Work) {
    let old = CURRENT.replace(q);
    let p = pool_push();
    // SAFETY: block literal (invoke pointer at offset 16) or function pointer from the guest.
    unsafe {
        match w {
            Work::Block(b) => {
                let f: extern "sysv64" fn(usize) = std::mem::transmute(*((b + 16) as *const usize));
                f(b);
            }
            Work::Func(f, c) => {
                let f: extern "sysv64" fn(usize) = std::mem::transmute(f);
                f(c);
            }
        }
    }
    pool_pop(p);
    CURRENT.set(old);
}
fn keep(w: Work) -> Work {
    match w {
        Work::Block(b) => Work::Block(shims::darwin::s_block_copy(b)),
        w => w,
    }
}
fn drop_work(w: Work) {
    if let Work::Block(b) = w {
        shims::darwin::s_block_release(b);
    }
}

extern "sysv64" fn worker(_: usize) -> usize {
    let mut g = lock();
    loop {
        let Some(gc) = g.as_mut() else { return 0 };
        if let Some((q, w, grp)) = gc.tasks.pop_front() {
            drop(g);
            execute(q, w, grp);
            g = lock();
            continue;
        }
        gc.idle += 1;
        let (g2, more) = wait(g, Some(Instant::now() + Duration::from_secs(5)));
        g = g2;
        let Some(gc) = g.as_mut() else { return 0 };
        gc.idle -= 1;
        if !more && gc.tasks.is_empty() {
            gc.threads -= 1;
            return 0;
        }
    }
}
fn execute(q: Id, w: Work, grp: Option<Id>) {
    run_work(q, w);
    drop_work(w);
    if let Some(gr) = grp {
        s_group_leave(gr);
    }
    finish(q);
}
/// A work item of `q` has ended.
fn finish(q: Id) {
    gcd(|g| {
        if let Some(x) = g.queues.get_mut(&q) {
            x.running = x.running.saturating_sub(1);
            x.barrier = false;
        }
    });
    pump(q);
}

/// Starts everything that may run on `q` now.
fn pump(q: Id) {
    let mut spawn = 0;
    let mut wake_main = false;
    gcd(|g| {
        let is_main = g.main == q;
        let Some(x) = g.queues.get_mut(&q) else { return };
        if is_main {
            wake_main = !x.fifo.is_empty();
            return;
        }
        while let Some(&(_, b)) = x.fifo.front() {
            if x.barrier || x.running >= x.max || (b && x.running > 0) {
                break;
            }
            x.running += 1;
            x.barrier = b;
            match x.fifo.pop_front() {
                Some((Item::Async(w, gr), _)) => g.tasks.push_back((q, w, gr)),
                Some((Item::Sync(t), _)) => {
                    g.started.insert(t);
                }
                None => break,
            }
        }
        while g.tasks.len() > g.idle + spawn && g.threads < 64 {
            g.threads += 1;
            spawn += 1;
        }
    });
    CHANGED.notify_all();
    for _ in 0..spawn {
        shims::darwin::spawn(crate::macrt::arm::sig::note(file!(), stringify!(worker), worker as *const () as usize), 0);
    }
    if wake_main {
        win::wake_main();
    }
}

fn push_async(q: Id, w: Work, barrier: bool, grp: Option<Id>) {
    let w = keep(w);
    let known = gcd(|g| match g.queues.get_mut(&q) {
        Some(x) => {
            x.fifo.push_back((Item::Async(w, grp), barrier));
            true
        }
        None => false,
    });
    if !known {
        let who = crate::macrt::rt::guest_callers();
        // SAFETY: only read when the address is mapped.
        let cls = if shims::sysext::readable(q, 8) { class_name(unsafe { *(q as *const usize) }) } else { String::new() };
        fatal(&format!("dispatch_async: ungültige Warteschlange 0x{q:x} {cls} {who}"));
    }
    pump(q);
}
fn run_sync(q: Id, w: Work, barrier: bool) {
    let main = gcd(|g| g.main) == q;
    if CURRENT.get() == q || (main && crate::macrt::rt::is_main_thread()) {
        return run_work(q, w);
    }
    let t = gcd(|g| {
        g.ticket += 1;
        let t = g.ticket;
        let x = g.queues.get_mut(&q)?;
        x.fifo.push_back((Item::Sync(t), barrier));
        Some(t)
    });
    let Some(t) = t else { fatal("dispatch_sync: ungültige Warteschlange") };
    pump(q);
    let mut g = lock();
    while !g.as_mut().is_none_or(|g| g.started.remove(&t)) {
        g = wait(g, None).0;
    }
    drop(g);
    run_work(q, w);
    finish(q);
}

/// Runs everything queued on the main queue (main thread only).
pub fn drain_main() {
    let q = gcd(|g| g.main);
    if q == 0 {
        return;
    }
    let n = gcd(|g| g.queues.get(&q).map_or(0, |x| x.fifo.len()));
    for _ in 0..n {
        let it = gcd(|g| g.queues.get_mut(&q).and_then(|x| x.fifo.pop_front()));
        match it {
            Some((Item::Async(w, gr), _)) => {
                run_work(q, w);
                drop_work(w);
                if let Some(gr) = gr {
                    s_group_leave(gr);
                }
            }
            Some((Item::Sync(t), _)) => {
                // Let the waiting thread run its block while the main thread stands still.
                let mut g = lock();
                if let Some(gc) = g.as_mut() {
                    gc.started.insert(t);
                    if let Some(x) = gc.queues.get_mut(&q) {
                        x.running = 1;
                    }
                }
                CHANGED.notify_all();
                while g.as_ref().is_some_and(|g| g.queues.get(&q).is_some_and(|x| x.running > 0)) {
                    g = wait(g, None).0;
                }
            }
            None => break,
        }
    }
}

// ---------------------------------------------------------------- API

extern "sysv64" fn s_queue_create(label: *const u8, attr: usize) -> Id {
    // SAFETY: C string or null.
    let l = std::ffi::CString::new(unsafe { shims::cstring_lossy(label) }).unwrap_or_default();
    let conc = attr == ATTR_CONCURRENT.addr();
    let o = create_instance(host_class(if conc { "OS_dispatch_queue_concurrent" } else { "OS_dispatch_queue_serial" }), 0);
    let label = Box::leak(l.into_boxed_c_str()).as_ptr() as usize;
    gcd(|g| g.queues.insert(o, new_queue(label, if conc { usize::MAX } else { 1 })));
    o
}
extern "sysv64" fn s_queue_create_target(label: *const u8, attr: usize, _t: Id) -> Id {
    s_queue_create(label, attr)
}
extern "sysv64" fn s_attr_same(attr: usize, _a: usize, _b: usize) -> usize {
    attr
}
extern "sysv64" fn s_get_global(_id: i64, _f: u64) -> Id {
    global_queue()
}
extern "sysv64" fn s_queue_label(q: Id) -> usize {
    let q = if q == 0 { current() } else { q };
    gcd(|g| g.queues.get(&q).map(|x| x.label)).unwrap_or(c"".as_ptr() as usize)
}
fn current() -> Id {
    match CURRENT.get() {
        0 if crate::macrt::rt::is_main_thread() => main_queue(),
        q => q,
    }
}
extern "sysv64" fn s_async(q: Id, b: usize) {
    push_async(q, Work::Block(b), false, None)
}
extern "sysv64" fn s_async_f(q: Id, c: usize, f: usize) {
    push_async(q, Work::Func(f, c), false, None)
}
/// Runs `f(arg)` later on the main thread.
/// `f(arg)` on a queue, or on any worker thread for 0.
pub fn queue_async(q: Id, f: usize, arg: usize) {
    push_async(if q == 0 { global_queue() } else { q }, Work::Func(f, arg), false, None)
}
pub fn main_async(f: usize, arg: usize) {
    push_async(main_queue(), Work::Func(f, arg), false, None)
}
extern "sysv64" fn s_barrier_async(q: Id, b: usize) {
    push_async(q, Work::Block(b), true, None)
}
extern "sysv64" fn s_sync(q: Id, b: usize) {
    run_sync(q, Work::Block(b), false)
}
extern "sysv64" fn s_sync_f(q: Id, c: usize, f: usize) {
    run_sync(q, Work::Func(f, c), false)
}
extern "sysv64" fn s_barrier_sync(q: Id, b: usize) {
    run_sync(q, Work::Block(b), true)
}
extern "sysv64" fn s_apply(n: usize, _q: Id, b: usize) {
    // SAFETY: block `void (^)(size_t)`.
    let f: extern "sysv64" fn(usize, usize) = unsafe { std::mem::transmute(*((b + 16) as *const usize)) };
    for i in 0..n {
        f(b, i);
    }
}

fn uptime() -> u64 {
    use windows_sys::Win32::System::SystemInformation::GetTickCount64;
    // SAFETY: plain query.
    unsafe { GetTickCount64() * 1_000_000 + 1 }
}
fn unix_ns() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos() as i64
}
extern "sysv64" fn s_time(base: u64, delta: i64) -> u64 {
    match base {
        u64::MAX => u64::MAX,
        0 => uptime().saturating_add_signed(delta),
        b if (b as i64) < 0 => b.wrapping_sub(delta as u64),
        b => b.saturating_add_signed(delta),
    }
}
extern "sysv64" fn s_walltime(ts: *const i64, delta: i64) -> u64 {
    // SAFETY: optional timespec.
    let ns = if ts.is_null() { unix_ns() } else { unsafe { *ts * 1_000_000_000 + *ts.add(1) } };
    (ns + delta).wrapping_neg() as u64
}
/// None = forever.
fn deadline(t: u64) -> Option<Instant> {
    if t == u64::MAX {
        return None;
    }
    let ns = if (t as i64) < 0 { (t as i64).wrapping_neg() - unix_ns() } else { t as i64 - uptime() as i64 };
    Some(Instant::now() + Duration::from_nanos(if t == 0 { 0 } else { ns.max(0) as u64 }))
}

extern "sysv64" fn s_group_create() -> Id {
    let o = create_instance(host_class("OS_dispatch_group"), 0);
    gcd(|g| g.groups.insert(o, Group::default()));
    o
}
extern "sysv64" fn s_group_enter(g: Id) {
    gcd(|x| x.groups.entry(g).or_default().count += 1)
}
extern "sysv64" fn s_group_leave(gr: Id) {
    let n = gcd(|g| {
        let x = g.groups.entry(gr).or_default();
        x.count -= 1;
        if x.count <= 0 { std::mem::take(&mut x.notify) } else { Vec::new() }
    });
    CHANGED.notify_all();
    for (q, w) in n {
        push_async(q, w, false, None);
        drop_work(w);
    }
}
extern "sysv64" fn s_group_async(gr: Id, q: Id, b: usize) {
    s_group_enter(gr);
    push_async(q, Work::Block(b), false, Some(gr));
}
extern "sysv64" fn s_group_notify(gr: Id, q: Id, b: usize) {
    let w = keep(Work::Block(b));
    let now = gcd(|g| {
        let x = g.groups.entry(gr).or_default();
        if x.count > 0 {
            x.notify.push((q, w));
        }
        x.count <= 0
    });
    if now {
        push_async(q, w, false, None);
        drop_work(w);
    }
}
/// Waits until `ready` holds; keeps the main queue running while the main thread waits.
fn wait_for(t: u64, mut ready: impl FnMut(&mut Gcd) -> bool) -> i64 {
    let until = deadline(t);
    let mut g = lock();
    loop {
        let Some(gc) = g.as_mut() else { return 0 };
        if ready(gc) {
            return 0;
        }
        let (g2, more) = wait(g, until);
        g = g2;
        if !more {
            return 49;
        }
    }
}
extern "sysv64" fn s_group_wait(gr: Id, t: u64) -> i64 {
    wait_for(t, |g| g.groups.get(&gr).is_none_or(|x| x.count <= 0))
}
extern "sysv64" fn s_sem_create(v: i64) -> Id {
    let o = create_instance(host_class("OS_dispatch_semaphore"), 0);
    gcd(|g| g.sems.insert(o, v));
    o
}
extern "sysv64" fn s_sem_signal(s: Id) -> i64 {
    gcd(|g| *g.sems.entry(s).or_default() += 1);
    CHANGED.notify_all();
    1
}
extern "sysv64" fn s_sem_wait(s: Id, t: u64) -> i64 {
    wait_for(t, |g| {
        let v = g.sems.entry(s).or_default();
        if *v > 0 {
            *v -= 1;
            return true;
        }
        false
    })
}

extern "sysv64" fn after_thread(arg: usize) -> usize {
    // SAFETY: Box created in s_after.
    let (until, q, w) = *unsafe { Box::from_raw(arg as *mut (Option<Instant>, Id, Work)) };
    match until {
        None => return 0,
        Some(u) => std::thread::sleep(u.saturating_duration_since(Instant::now())),
    }
    // the program may have ended while this thread slept
    if gcd(|g| g.queues.contains_key(&q)) {
        push_async(q, w, false, None);
        drop_work(w);
        release(q);
    }
    0
}
extern "sysv64" fn s_after(t: u64, q: Id, b: usize) {
    retain(q);
    let arg = Box::into_raw(Box::new((deadline(t), q, keep(Work::Block(b))))) as usize;
    shims::darwin::spawn(crate::macrt::arm::sig::note(file!(), stringify!(after_thread), after_thread as *const () as usize), arg);
}

extern "sysv64" fn s_set_specific(q: Id, key: usize, v: usize, _d: usize) {
    gcd(|g| g.queues.get_mut(&q).map(|x| x.specific.insert(key, v)));
}
extern "sysv64" fn s_queue_specific(q: Id, key: usize) -> usize {
    gcd(|g| g.queues.get(&q).and_then(|x| x.specific.get(&key).copied())).unwrap_or(0)
}
extern "sysv64" fn s_get_specific(key: usize) -> usize {
    s_queue_specific(current(), key)
}

// ---- timer sources ----

static ATTR_CONCURRENT: GuestCell<[usize; 8]> = GuestCell::new([0; 8]);
static TYPE_TIMER: GuestCell<[usize; 8]> = GuestCell::new([0; 8]);
static TYPE_ADD: GuestCell<[usize; 8]> = GuestCell::new([0; 8]);
static TYPE_OR: GuestCell<[usize; 8]> = GuestCell::new([0; 8]);
static TYPE_REPLACE: GuestCell<[usize; 8]> = GuestCell::new([0; 8]);
static DATA_EMPTY: GuestCell<[usize; 8]> = GuestCell::new([0; 8]);
static TYPE_OTHER: GuestCell<[usize; 8]> = GuestCell::new([0; 8]);

extern "sysv64" fn s_source_create(ty: usize, h: usize, m: usize, q: Id) -> Id {
    let o = create_instance(host_class("OS_dispatch_source"), 0);
    let queue = if q == 0 { global_queue() } else { q };
    let t = Timer {
        queue,
        handler: None,
        next: None,
        interval: Duration::ZERO,
        cancelled: false,
        cancel_handler: None,
        suspended: true,
        fired: 0,
        pending: 0,
        kind: match ty {
            t if t == TYPE_TIMER.addr() => Kind::Timer,
            t if t == TYPE_ADD.addr() => Kind::Add,
            t if t == TYPE_OR.addr() => Kind::Or,
            t if t == TYPE_REPLACE.addr() => Kind::Replace,
            _ => Kind::Other,
        },
        watch: (h, m),
    };
    gcd(|g| g.timers.insert(o, t));
    o
}
extern "sysv64" fn s_source_timer(s: Id, start: u64, interval: u64, _leeway: u64) {
    let n = deadline(start);
    let iv = if interval >= i64::MAX as u64 { Duration::ZERO } else { Duration::from_nanos(interval) };
    gcd(|g| {
        if let Some(t) = g.timers.get_mut(&s) {
            t.next = n;
            t.interval = iv;
        }
    });
    CHANGED.notify_all();
}
extern "sysv64" fn s_source_handler(s: Id, b: usize) {
    let w = (b != 0).then(|| keep(Work::Block(b)));
    gcd(|g| g.timers.get_mut(&s).map(|t| t.handler = w));
}
extern "sysv64" fn s_source_cancel_handler(s: Id, b: usize) {
    let w = (b != 0).then(|| keep(Work::Block(b)));
    gcd(|g| g.timers.get_mut(&s).map(|t| t.cancel_handler = w));
}
extern "sysv64" fn s_source_cancel(s: Id) {
    let c = gcd(|g| {
        let t = g.timers.get_mut(&s)?;
        t.cancelled = true;
        Some((t.queue, t.cancel_handler.take()?))
    });
    CHANGED.notify_all();
    if let Some((q, w)) = c {
        push_async(q, w, false, None);
        drop_work(w);
    }
}
extern "sysv64" fn s_source_testcancel(s: Id) -> i64 {
    gcd(|g| g.timers.get(&s).is_none_or(|t| t.cancelled)) as i64
}
extern "sysv64" fn s_source_data(s: Id) -> u64 {
    gcd(|g| g.timers.get(&s).map_or(0, |t| t.fired))
}
extern "sysv64" fn timer_thread(s: usize) -> usize {
    let mut g = lock();
    loop {
        let Some(t) = g.as_mut().and_then(|g| g.timers.get_mut(&s)) else { return 0 };
        if t.cancelled {
            return 0;
        }
        match t.next {
            Some(n) if !t.suspended && Instant::now() >= n => {
                t.next = (!t.interval.is_zero()).then(|| n + t.interval);
                t.fired = 1;
                let q = t.queue;
                if let Some(w) = t.handler {
                    drop(g);
                    push_async(q, w, false, None);
                    g = lock();
                }
            }
            n => {
                let until = n.filter(|_| !t.suspended);
                g = wait(g, until).0;
            }
        }
    }
}
extern "sysv64" fn s_resume(o: Id) {
    let start = gcd(|g| g.timers.get_mut(&o).is_some_and(|t| std::mem::replace(&mut t.suspended, false)));
    CHANGED.notify_all();
    if start && gcd(|g| g.timers.get(&o).is_some_and(|t| t.kind != Kind::Timer)) {
        schedule_data(o);
    } else if start {
        shims::darwin::spawn(crate::macrt::arm::sig::note(file!(), stringify!(timer_thread), timer_thread as *const () as usize), o);
    }
}
extern "sysv64" fn s_suspend(o: Id) {
    gcd(|g| g.timers.get_mut(&o).map(|t| t.suspended = true));
}
/// Runs on the queue of the source: hands over what was merged since the last time.
extern "sysv64" fn fire_data(s: usize) {
    let w = gcd(|g| {
        let t = g.timers.get_mut(&s)?;
        if t.cancelled || t.suspended || t.pending == 0 {
            return None;
        }
        t.fired = std::mem::take(&mut t.pending);
        t.handler
    });
    if let Some(w) = w {
        run_work(current(), w);
    }
    release(s);
}
fn schedule_data(s: Id) {
    let q = gcd(|g| g.timers.get(&s).filter(|t| !t.suspended && !t.cancelled && t.pending != 0).map(|t| t.queue));
    if let Some(q) = q {
        retain(s);
        push_async(q, Work::Func(crate::macrt::arm::sig::note(file!(), stringify!(fire_data), fire_data as *const () as usize), s), false, None);
    }
}
extern "sysv64" fn s_source_merge(s: Id, v: u64) {
    gcd(|g| {
        if let Some(t) = g.timers.get_mut(&s) {
            t.pending = match t.kind {
                Kind::Or => t.pending | v,
                Kind::Replace => v,
                _ => t.pending.wrapping_add(v),
            };
        }
    });
    schedule_data(s);
}
extern "sysv64" fn s_source_handle(s: Id) -> usize {
    gcd(|g| g.timers.get(&s).map_or(0, |t| t.watch.0))
}
extern "sysv64" fn s_source_mask(s: Id) -> usize {
    gcd(|g| g.timers.get(&s).map_or(0, |t| t.watch.1))
}
extern "sysv64" fn s_source_registered(s: Id, b: usize) {
    if let Some(q) = gcd(|g| g.timers.get(&s).map(|t| t.queue)).filter(|_| b != 0) {
        push_async(q, Work::Block(b), false, None);
    }
}
extern "sysv64" fn s_source_handler_f(s: Id, f: usize) {
    let w = (f != 0).then(|| Work::Func(f, s_get_context(s)));
    gcd(|g| g.timers.get_mut(&s).map(|t| t.handler = w));
}
/// Key of the context among the values of a queue; other objects use the table below.
static CONTEXTS: Mutex<Option<HashMap<Id, usize>>> = Mutex::new(None);
extern "sysv64" fn s_set_context(o: Id, c: usize) {
    CONTEXTS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert(o, c);
    gcd(|g| {
        if let Some(Work::Func(_, x)) = g.timers.get_mut(&o).and_then(|t| t.handler.as_mut()) {
            *x = c;
        }
    });
}
extern "sysv64" fn s_get_context(o: Id) -> usize {
    CONTEXTS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|c| c.get(&o).copied()).unwrap_or(0)
}
extern "sysv64" fn s_after_f(t: u64, q: Id, c: usize, f: usize) {
    retain(q);
    let arg = Box::into_raw(Box::new((deadline(t), q, Work::Func(f, c)))) as usize;
    shims::darwin::spawn(crate::macrt::arm::sig::note(file!(), stringify!(after_thread), after_thread as *const () as usize), arg);
}
extern "sysv64" fn s_barrier_async_f(q: Id, c: usize, f: usize) {
    push_async(q, Work::Func(f, c), true, None);
}
extern "sysv64" fn s_group_async_f(gr: Id, q: Id, c: usize, f: usize) {
    s_group_enter(gr);
    push_async(q, Work::Func(f, c), false, Some(gr));
}
extern "sysv64" fn s_apply_f(n: usize, _q: Id, c: usize, f: usize) {
    // SAFETY: function of the guest.
    let f: extern "sysv64" fn(usize, usize) = unsafe { std::mem::transmute(f) };
    (0..n).for_each(|i| f(c, i));
}

// ---- dispatch_data: one piece of memory ----

struct Bytes(Vec<u8>);
fn data_obj(v: Vec<u8>) -> Id {
    let o = create_instance(host_class("OS_dispatch_data"), 0);
    found2::set_any(o, Bytes(v));
    o
}
/// Address and length; the memory stays in place as long as the object lives.
fn data_of(d: Id) -> (usize, usize) {
    found2::any(d, |b: &mut Bytes| (b.0.as_ptr() as usize, b.0.len())).unwrap_or((0, 0))
}
fn data_vec(d: Id) -> Vec<u8> {
    found2::any(d, |b: &mut Bytes| b.0.clone()).unwrap_or_default()
}
extern "sysv64" fn d_create(p: *const u8, n: usize, q: Id, destroy: usize) -> Id {
    // SAFETY: buffer of the guest.
    let v = if n == 0 { Vec::new() } else { unsafe { std::slice::from_raw_parts(p, n) }.to_vec() };
    let o = data_obj(v);
    // 0: default, the memory is copied; the two constants free the memory, a block is called.
    if destroy > 0x1_0000 && !(TYPE_OTHER.addr()..TYPE_OTHER.addr() + 64).contains(&destroy) {
        push_async(if q == 0 { global_queue() } else { q }, Work::Block(destroy), false, None);
    }
    o
}
extern "sysv64" fn d_size(d: Id) -> usize {
    data_of(d).1
}
extern "sysv64" fn d_map(d: Id, p: *mut usize, n: *mut usize) -> Id {
    let (a, len) = data_of(d);
    // SAFETY: out-pointers of the guest.
    unsafe {
        if !p.is_null() {
            *p = a;
        }
        if !n.is_null() {
            *n = len;
        }
    }
    retain(d)
}
extern "sysv64" fn d_concat(a: Id, b: Id) -> Id {
    let mut v = data_vec(a);
    v.extend(data_vec(b));
    data_obj(v)
}
extern "sysv64" fn d_sub(d: Id, at: usize, n: usize) -> Id {
    let v = data_vec(d);
    let at = at.min(v.len());
    data_obj(v[at..at.saturating_add(n).min(v.len())].to_vec())
}
extern "sysv64" fn d_region(d: Id, _at: usize, out: *mut usize) -> Id {
    if !out.is_null() {
        // SAFETY: out-pointer of the guest.
        unsafe { *out = 0 };
    }
    retain(d)
}
extern "sysv64" fn d_apply(d: Id, b: usize) -> u8 {
    let (p, n) = data_of(d);
    if n == 0 {
        return 1;
    }
    // SAFETY: block (data, offset, buffer, size) -> bool of the guest.
    unsafe {
        let f: extern "sysv64" fn(usize, Id, usize, usize, usize) -> u8 = std::mem::transmute(*((b + 16) as *const usize));
        f(b, d, 0, p, n)
    }
}
/// `dispatch_read`/`dispatch_write`: done at once on a worker, then the handler (data, error) runs on the queue.
fn io_done(q: Id, handler: usize, data: Id, error: i32) {
    let h = shims::darwin::s_block_copy(handler);
    let arg = Box::into_raw(Box::new((h, data, error))) as usize;
    extern "sysv64" fn call(a: usize) {
        // SAFETY: Box from above; handler block (dispatch_data_t, int).
        unsafe {
            let (h, data, error) = *Box::from_raw(a as *mut (usize, Id, i32));
            let f: extern "sysv64" fn(usize, Id, i32) = std::mem::transmute(*((h + 16) as *const usize));
            f(h, data, error);
            shims::darwin::s_block_release(h);
            release(data);
        }
    }
    push_async(q, Work::Func(crate::macrt::arm::sig::note(file!(), stringify!(call), call as *const () as usize), arg), false, None);
}
extern "sysv64" fn io_read_once(fd: i32, n: usize, q: Id, handler: usize) {
    let mut v = vec![0u8; n.min(1 << 20)];
    let r = shims::stdio::s_read(fd, v.as_mut_ptr(), v.len());
    v.truncate(r.max(0) as usize);
    io_done(q, handler, data_obj(v), if r < 0 { shims::ERRNO.get() } else { 0 });
}
extern "sysv64" fn io_write_once(fd: i32, d: Id, q: Id, handler: usize) {
    let v = data_vec(d);
    let r = shims::stdio::s_write(fd, v.as_ptr(), v.len());
    io_done(q, handler, 0, if r < 0 { shims::ERRNO.get() } else { 0 });
}
extern "sysv64" fn s_nop() -> usize {
    0
}
extern "sysv64" fn s_main() -> ! {
    main_queue();
    loop {
        drain_main();
        let g = lock();
        let _ = wait(g, Some(Instant::now() + Duration::from_millis(50)));
    }
}

pub fn symbol(name: &str) -> Option<usize> {
    macro_rules! t {
        ($($($n:literal)|+ => $f:expr),* $(,)?) => {
            match name { $($($n)|+ => Some(crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize)),)* _ => None }
        };
    }
    match name {
        "_dispatch_main_q" => return Some(main_queue()),
        "_dispatch_queue_attr_concurrent" => return Some(ATTR_CONCURRENT.addr()),
        "_dispatch_source_type_timer" => return Some(TYPE_TIMER.addr()),
        "_dispatch_source_type_data_add" => return Some(TYPE_ADD.addr()),
        "_dispatch_source_type_data_or" => return Some(TYPE_OR.addr()),
        "_dispatch_source_type_data_replace" => return Some(TYPE_REPLACE.addr()),
        "_dispatch_data_empty" => return Some(DATA_EMPTY.addr()),
        n if n.starts_with("_dispatch_source_type_") || n.starts_with("_dispatch_data_") => return Some(TYPE_OTHER.addr()),
        _ => {}
    }
    t! {
        "dispatch_queue_create" => s_queue_create,
        "dispatch_queue_create_with_target" | "dispatch_queue_create_with_target$V2" => s_queue_create_target,
        "dispatch_queue_attr_make_with_qos_class" | "dispatch_queue_attr_make_with_autorelease_frequency"
            | "dispatch_queue_attr_make_initially_inactive" => s_attr_same,
        "dispatch_get_global_queue" => s_get_global,
        "dispatch_get_main_queue" => main_queue_c,
        "dispatch_queue_get_label" => s_queue_label,
        "dispatch_async" => s_async,
        "dispatch_async_f" => s_async_f,
        "dispatch_barrier_async" => s_barrier_async,
        "dispatch_sync" | "dispatch_async_and_wait" => s_sync,
        "dispatch_sync_f" => s_sync_f,
        "dispatch_barrier_sync" => s_barrier_sync,
        "dispatch_apply" => s_apply,
        "dispatch_time" => s_time,
        "dispatch_walltime" => s_walltime,
        "dispatch_group_create" => s_group_create,
        "dispatch_group_enter" => s_group_enter,
        "dispatch_group_leave" => s_group_leave,
        "dispatch_group_async" => s_group_async,
        "dispatch_group_notify" => s_group_notify,
        "dispatch_group_wait" => s_group_wait,
        "dispatch_semaphore_create" => s_sem_create,
        "dispatch_semaphore_signal" => s_sem_signal,
        "dispatch_semaphore_wait" => s_sem_wait,
        "dispatch_after" => s_after,
        "dispatch_block_create" => s_block_create, "dispatch_block_create_with_qos_class" => s_block_create_qos,
        "dispatch_block_cancel" => s_block_cancel, "dispatch_block_testcancel" => s_block_testcancel,
        "dispatch_block_notify" => s_block_notify, "dispatch_block_wait" => s_block_wait,
        "$s8Dispatch0A8WorkItemC5flags5blockAcA0abC5FlagsV_yyXBtcfc" => work_item_entry,
        "dispatch_queue_set_specific" => s_set_specific,
        "dispatch_queue_get_specific" => s_queue_specific,
        "dispatch_get_specific" => s_get_specific,
        "dispatch_source_create" => s_source_create,
        "dispatch_source_set_timer" => s_source_timer,
        "dispatch_source_set_event_handler" => s_source_handler,
        "dispatch_source_set_cancel_handler" => s_source_cancel_handler,
        "dispatch_source_cancel" => s_source_cancel,
        "dispatch_source_testcancel" => s_source_testcancel,
        "dispatch_source_get_data" => s_source_data,
        "dispatch_resume" | "dispatch_activate" => s_resume,
        "dispatch_suspend" => s_suspend,
        "dispatch_set_target_queue" => s_nop,
        "dispatch_retain" => super::o_retain,
        "dispatch_release" | "os_release" => super::o_release,
        "os_retain" => super::o_retain,
        "dispatch_main" => s_main,
        "dispatch_after_f" => s_after_f, "dispatch_source_set_event_handler_f" => s_source_handler_f,
        "dispatch_set_context" => s_set_context, "dispatch_get_context" => s_get_context, "dispatch_set_finalizer_f" => s_nop,
        "dispatch_source_merge_data" => s_source_merge, "dispatch_source_get_handle" => s_source_handle, "dispatch_source_get_mask" => s_source_mask,
        "dispatch_source_set_registration_handler" => s_source_registered, "dispatch_queue_get_qos_class" => s_nop,
        "dispatch_barrier_async_f" => s_barrier_async_f, "dispatch_group_async_f" => s_group_async_f, "dispatch_apply_f" => s_apply_f,
        "dispatch_assert_queue" | "dispatch_assert_queue$V2" | "dispatch_assert_queue_not" | "dispatch_assert_queue_not$V2" | "dispatch_assert_queue_barrier" => s_nop,
        "dispatch_data_create" => d_create, "dispatch_data_get_size" => d_size, "dispatch_data_create_map" => d_map, "dispatch_data_create_concat" => d_concat,
        "dispatch_data_create_subrange" => d_sub, "dispatch_data_apply" => d_apply, "dispatch_data_copy_region" => d_region,
        "dispatch_read" => io_read_once, "dispatch_write" => io_write_once, "dispatch_io_create" | "dispatch_io_create_with_path" | "dispatch_io_create_with_io" => s_nop,
        "dispatch_io_read" | "dispatch_io_write" | "dispatch_io_close" | "dispatch_io_set_interval" | "dispatch_io_set_low_water" | "dispatch_io_set_high_water" => s_nop,
    }
}
// ---- work items: a block that remembers whether it ran or was cancelled

#[repr(C)]
struct WorkBlock {
    isa: usize,
    flags: i32,
    reserved: i32,
    invoke: usize,
    desc: usize,
    inner: usize,
    cancelled: AtomicUsize,
    ran: AtomicUsize,
    group: Id,
}
extern "sysv64" fn work_run(b: *const WorkBlock) {
    // SAFETY: the block system passes the block itself; `inner` is a copied block we own.
    unsafe {
        if (*b).cancelled.load(Ordering::SeqCst) == 0 {
            let f: extern "sysv64" fn(usize) = std::mem::transmute(*(((*b).inner + 16) as *const usize));
            f((*b).inner);
        }
        if (*b).ran.swap(1, Ordering::SeqCst) == 0 {
            s_group_leave((*b).group);
        }
    }
}
extern "sysv64" fn work_copy(_n: usize, _b: usize) {}
extern "sysv64" fn work_dispose(b: *const WorkBlock) {
    // SAFETY: last reference to the block, see `s_block_release`.
    unsafe {
        if (*b).ran.swap(1, Ordering::SeqCst) == 0 {
            s_group_leave((*b).group);
        }
        shims::darwin::s_block_release((*b).inner);
        release((*b).group);
    }
}
extern "sysv64" fn s_block_create(_flags: usize, block: usize) -> usize {
    static DESC: OnceLock<[usize; 4]> = OnceLock::new();
    let desc = DESC.get_or_init(|| [0, size_of::<WorkBlock>(), crate::macrt::arm::sig::note(file!(), stringify!(work_copy), work_copy as *const () as usize), crate::macrt::arm::sig::note(file!(), stringify!(work_dispose), work_dispose as *const () as usize)]);
    let group = s_group_create();
    s_group_enter(group);
    let b = shims::misc::s_malloc(size_of::<WorkBlock>()) as *mut WorkBlock;
    let w = WorkBlock {
        isa: host_class("__NSMallocBlock__"),
        // counted, with copy and dispose functions, one reference
        flags: (1 << 24) | (1 << 25) | 2,
        reserved: 0,
        invoke: crate::macrt::arm::sig::note(file!(), stringify!(work_run), work_run as *const () as usize),
        desc: desc.as_ptr() as usize,
        inner: shims::darwin::s_block_copy(block),
        cancelled: AtomicUsize::new(0),
        ran: AtomicUsize::new(0),
        group,
    };
    // SAFETY: fresh memory of the right size.
    unsafe { b.write(w) };
    b as usize
}
extern "sysv64" fn s_block_create_qos(flags: usize, _class: u32, _relative: i32, block: usize) -> usize {
    s_block_create(flags, block)
}
fn work(b: usize) -> Option<&'static WorkBlock> {
    // SAFETY: block pointers of the program; only blocks with our own function are read further.
    unsafe { (b != 0 && *((b + 16) as *const usize) == crate::macrt::arm::sig::note(file!(), stringify!(work_run), work_run as *const () as usize)).then(|| &*(b as *const WorkBlock)) }
}
extern "sysv64" fn s_block_cancel(b: usize) {
    if let Some(w) = work(b) {
        w.cancelled.store(1, Ordering::SeqCst);
    }
}
extern "sysv64" fn s_block_testcancel(b: usize) -> isize {
    work(b).map_or(0, |w| w.cancelled.load(Ordering::SeqCst) as isize)
}
extern "sysv64" fn s_block_notify(b: usize, q: Id, then: usize) {
    if let Some(w) = work(b) {
        s_group_notify(w.group, q, then);
    }
}
extern "sysv64" fn s_block_wait(b: usize, t: u64) -> isize {
    work(b).map_or(0, |w| s_group_wait(w.group, t) as isize)
}
/// `DispatchWorkItem.init(flags:block:)` of newer Swift versions: self in r13, returns it.
extern "sysv64" fn work_item_init(flags: *const usize, block: usize, item: usize) -> usize {
    // SAFETY: option set behind a pointer; the only field of the Swift object follows its header.
    unsafe {
        *((item + 16) as *mut usize) = s_block_create(*flags, block);
    }
    shims::darwin::s_block_release(block);
    item
}
#[unsafe(naked)]
extern "sysv64" fn work_item_entry() {
    core::arch::naked_asm!("mov rdx, r13", "jmp {f}", f = sym work_item_init)
}

extern "sysv64" fn main_queue_c() -> Id {
    main_queue()
}

pub fn defs() -> Vec<ClassDef> {
    vec![
        ClassDef::new("OS_object", Some("NSObject")),
        ClassDef::new("OS_dispatch_object", Some("OS_object")),
        ClassDef::new("OS_dispatch_queue", Some("OS_dispatch_object")),
        ClassDef::new("OS_dispatch_queue_main", Some("OS_dispatch_queue")),
        ClassDef::new("OS_dispatch_queue_global", Some("OS_dispatch_queue")),
        ClassDef::new("OS_dispatch_queue_serial", Some("OS_dispatch_queue")),
        ClassDef::new("OS_dispatch_queue_concurrent", Some("OS_dispatch_queue")),
        ClassDef::new("OS_dispatch_queue_attr", Some("OS_dispatch_object")),
        ClassDef::new("OS_dispatch_group", Some("OS_dispatch_object")),
        ClassDef::new("OS_dispatch_semaphore", Some("OS_dispatch_object")),
        ClassDef::new("OS_dispatch_source", Some("OS_dispatch_object")),
        ClassDef::new("OS_dispatch_io", Some("OS_dispatch_object")),
        ClassDef::new("OS_dispatch_data", Some("OS_dispatch_object")),
    ]
}
