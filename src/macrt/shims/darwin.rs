//! libSystem parts needed by the Swift runtime: pthread, once/locks, blocks, dyld
//! queries and `long double` rounding. (libc++ and ICU: see `cxx.rs`.)

use super::misc::{s_free, s_malloc, s_remainder};
use super::string::s_strtod;
use super::{GuestCell, cstr, set_errno};
use crate::macrt::images;
use std::cell::RefCell;
use std::ffi::{CString, c_void};
use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use windows_sys::Win32::System::Threading::{
    CreateThread, GetCurrentThreadId, INFINITE, STACK_SIZE_PARAM_IS_A_RESERVATION, WaitForSingleObject, WaitOnAddress,
    WakeByAddressAll, WakeByAddressSingle,
};

const EBUSY: i32 = 16;
const EINVAL: i32 = 22;
const ETIMEDOUT: i32 = 60;

// ---------------------------------------------------------------- waiting

fn wait_u32(a: &AtomicU32, seen: u32, ms: u32) -> bool {
    // SAFETY: `a` is a live 4-byte location in guest or host memory.
    unsafe { WaitOnAddress(a.as_ptr() as *const c_void, &seen as *const u32 as *const c_void, 4, ms) != 0 }
}
fn wake_one(a: &AtomicU32) {
    // SAFETY: only the address is used.
    unsafe { WakeByAddressSingle(a.as_ptr() as *const c_void) }
}
fn wake_all(a: &AtomicU32) {
    // SAFETY: only the address is used.
    unsafe { WakeByAddressAll(a.as_ptr() as *const c_void) }
}
/// SAFETY: `p + off` must be a 4-byte aligned word of a guest object.
unsafe fn word<'a>(p: usize, off: usize) -> &'a AtomicU32 {
    &*((p + off) as *const AtomicU32)
}
fn tid() -> u32 {
    // SAFETY: plain query.
    unsafe { GetCurrentThreadId() }
}

// ---------------------------------------------------------------- pthread
// pthread_mutex_t: [8] owner thread id, [12] recursion count. Zeroed opaque storage (as
// in static initialisers) is an unlocked mutex. Every mutex may be locked recursively.

pub extern "sysv64" fn s_mutex_init(m: usize, _attr: usize) -> i32 {
    // SAFETY: guest pthread_mutex_t (64 bytes).
    unsafe {
        std::ptr::write_bytes(m as *mut u8, 0, 64);
        *(m as *mut u64) = 0x4D55_545A;
    }
    0
}
fn mutex_lock(m: usize, block: bool) -> i32 {
    // SAFETY: guest pthread_mutex_t.
    let (own, cnt) = unsafe { (word(m, 8), word(m, 12)) };
    let me = tid();
    if own.load(Ordering::Relaxed) == me {
        cnt.fetch_add(1, Ordering::Relaxed);
        return 0;
    }
    loop {
        match own.compare_exchange(0, me, Ordering::Acquire, Ordering::Relaxed) {
            Ok(_) => return 0,
            Err(_) if !block => return EBUSY,
            Err(o) => {
                wait_u32(own, o, INFINITE);
            }
        }
    }
}
pub extern "sysv64" fn s_mutex_lock(m: usize) -> i32 {
    mutex_lock(m, true)
}
pub extern "sysv64" fn s_mutex_trylock(m: usize) -> i32 {
    mutex_lock(m, false)
}
pub extern "sysv64" fn s_mutex_unlock(m: usize) -> i32 {
    // SAFETY: guest pthread_mutex_t.
    let (own, cnt) = unsafe { (word(m, 8), word(m, 12)) };
    if cnt.load(Ordering::Relaxed) > 0 {
        cnt.fetch_sub(1, Ordering::Relaxed);
        return 0;
    }
    own.store(0, Ordering::Release);
    wake_one(own);
    0
}

/// pthread_rwlock_t: [8] state: 0 free, n readers, u32::MAX writer.
pub extern "sysv64" fn s_rwlock_init(l: usize, _attr: usize) -> i32 {
    // SAFETY: guest pthread_rwlock_t (200 bytes).
    unsafe { std::ptr::write_bytes(l as *mut u8, 0, 200) };
    0
}
fn rw_read(l: usize, block: bool) -> i32 {
    // SAFETY: guest pthread_rwlock_t.
    let st = unsafe { word(l, 8) };
    loop {
        let v = st.load(Ordering::Relaxed);
        if v < u32::MAX - 1 {
            if st.compare_exchange(v, v + 1, Ordering::Acquire, Ordering::Relaxed).is_ok() {
                return 0;
            }
        } else if !block {
            return EBUSY;
        } else {
            wait_u32(st, v, INFINITE);
        }
    }
}
fn rw_write(l: usize, block: bool) -> i32 {
    // SAFETY: guest pthread_rwlock_t.
    let st = unsafe { word(l, 8) };
    loop {
        match st.compare_exchange(0, u32::MAX, Ordering::Acquire, Ordering::Relaxed) {
            Ok(_) => return 0,
            Err(_) if !block => return EBUSY,
            Err(v) => {
                wait_u32(st, v, INFINITE);
            }
        }
    }
}
pub extern "sysv64" fn s_rwlock_rdlock(l: usize) -> i32 {
    rw_read(l, true)
}
pub extern "sysv64" fn s_rwlock_tryrdlock(l: usize) -> i32 {
    rw_read(l, false)
}
pub extern "sysv64" fn s_rwlock_wrlock(l: usize) -> i32 {
    rw_write(l, true)
}
pub extern "sysv64" fn s_rwlock_trywrlock(l: usize) -> i32 {
    rw_write(l, false)
}
pub extern "sysv64" fn s_rwlock_unlock(l: usize) -> i32 {
    // SAFETY: guest pthread_rwlock_t.
    let st = unsafe { word(l, 8) };
    if st.load(Ordering::Relaxed) == u32::MAX {
        st.store(0, Ordering::Release);
    } else {
        st.fetch_sub(1, Ordering::Release);
    }
    wake_all(st);
    0
}

/// pthread_cond_t: [8] sequence number.
pub extern "sysv64" fn s_cond_init(c: usize, _attr: usize) -> i32 {
    // SAFETY: guest pthread_cond_t (48 bytes).
    unsafe { std::ptr::write_bytes(c as *mut u8, 0, 48) };
    0
}
pub extern "sysv64" fn s_cond_signal(c: usize) -> i32 {
    // SAFETY: guest pthread_cond_t.
    let q = unsafe { word(c, 8) };
    q.fetch_add(1, Ordering::Release);
    wake_one(q);
    0
}
pub extern "sysv64" fn s_cond_broadcast(c: usize) -> i32 {
    // SAFETY: guest pthread_cond_t.
    let q = unsafe { word(c, 8) };
    q.fetch_add(1, Ordering::Release);
    wake_all(q);
    0
}
fn cond_wait(c: usize, m: usize, ms: u32) -> i32 {
    // SAFETY: guest pthread_cond_t.
    let q = unsafe { word(c, 8) };
    let seen = q.load(Ordering::Acquire);
    s_mutex_unlock(m);
    let ok = wait_u32(q, seen, ms);
    s_mutex_lock(m);
    if ok { 0 } else { ETIMEDOUT }
}
pub extern "sysv64" fn s_cond_wait(c: usize, m: usize) -> i32 {
    cond_wait(c, m, INFINITE)
}
pub extern "sysv64" fn s_cond_timedwait(c: usize, m: usize, abs: *const i64) -> i32 {
    if abs.is_null() {
        return EINVAL;
    }
    // SAFETY: guest timespec.
    let (s, ns) = unsafe { (*abs, *abs.add(1)) };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let ms = (s as i128 * 1000 + ns as i128 / 1_000_000) - now.as_millis() as i128;
    cond_wait(c, m, ms.clamp(0, 0x7FFF_FFFF) as u32)
}

thread_local! {
    static TLS: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    static SELF: usize = Box::leak(Box::new([0u64; 1024])).as_ptr() as usize;
}
/// Number of created keys; keys below `FIRST_KEY` are Darwin's reserved ones.
static KEYS: AtomicUsize = AtomicUsize::new(0);
const FIRST_KEY: usize = 512;

pub extern "sysv64" fn s_key_create(key: *mut usize, _dtor: usize) -> i32 {
    // SAFETY: guest out-pointer (pthread_key_t is unsigned long).
    unsafe { *key = FIRST_KEY + KEYS.fetch_add(1, Ordering::Relaxed) };
    0
}
pub extern "sysv64" fn s_getspecific(key: usize) -> usize {
    TLS.try_with(|t| t.borrow().get(key).copied().unwrap_or(0)).unwrap_or(0)
}
pub extern "sysv64" fn s_setspecific(key: usize, v: usize) -> i32 {
    if key > 1 << 16 {
        return EINVAL;
    }
    let _ = TLS.try_with(|t| {
        let mut t = t.borrow_mut();
        if t.len() <= key {
            t.resize(key + 1, 0);
        }
        t[key] = v;
    });
    0
}
pub extern "sysv64" fn s_pthread_self() -> usize {
    SELF.try_with(|s| *s).unwrap_or(1)
}
pub extern "sysv64" fn s_pthread_equal(a: usize, b: usize) -> i32 {
    (a == b) as i32
}
pub extern "sysv64" fn s_pthread_main_np() -> i32 {
    crate::macrt::rt::is_main_thread() as i32
}

pub struct GuestThread {
    f: usize,
    arg: usize,
    ret: AtomicUsize,
    handle: AtomicUsize,
}
/// Guest threads (besides the main one) that have not returned yet.
pub static LIVE: AtomicUsize = AtomicUsize::new(0);
static THREADS: Mutex<Vec<&'static GuestThread>> = Mutex::new(Vec::new());

unsafe extern "system" fn thread_main(p: *mut c_void) -> u32 {
    // SAFETY: leaked GuestThread from `spawn`.
    let st: &'static GuestThread = &*(p as *const GuestThread);
    let f: extern "sysv64" fn(usize) -> usize = std::mem::transmute(st.f);
    crate::macrt::rt::enter_guest_thread();
    st.ret.store(f(st.arg), Ordering::Release);
    LIVE.fetch_sub(1, Ordering::SeqCst);
    0
}
/// Runs the guest function `f(arg)` on a new thread.
pub fn spawn(f: usize, arg: usize) -> Option<&'static GuestThread> {
    let st: &'static GuestThread =
        Box::leak(Box::new(GuestThread { f, arg, ret: AtomicUsize::new(0), handle: AtomicUsize::new(0) }));
    LIVE.fetch_add(1, Ordering::SeqCst);
    // SAFETY: `st` is leaked and therefore outlives the thread.
    let h = unsafe {
        CreateThread(
            std::ptr::null(),
            8 << 20,
            Some(thread_main),
            st as *const GuestThread as *const c_void,
            STACK_SIZE_PARAM_IS_A_RESERVATION,
            std::ptr::null_mut(),
        )
    };
    if h.is_null() {
        LIVE.fetch_sub(1, Ordering::SeqCst);
        return None;
    }
    st.handle.store(h as usize, Ordering::Release);
    Some(st)
}

pub extern "sysv64" fn s_pthread_create(out: *mut usize, _attr: usize, f: usize, arg: usize) -> i32 {
    let Some(st) = spawn(f, arg) else { return 35 };
    THREADS.lock().unwrap_or_else(|e| e.into_inner()).push(st);
    if !out.is_null() {
        // SAFETY: guest out-pointer.
        unsafe { *out = st as *const GuestThread as usize };
    }
    0
}
pub extern "sysv64" fn s_pthread_join(t: usize, ret: *mut usize) -> i32 {
    let st = THREADS.lock().unwrap_or_else(|e| e.into_inner()).iter().copied().find(|e| *e as *const GuestThread as usize == t);
    let Some(st) = st else { return 3 };
    // SAFETY: handle owned by the leaked record.
    unsafe { WaitForSingleObject(st.handle.load(Ordering::Acquire) as *mut c_void, INFINITE) };
    if !ret.is_null() {
        // SAFETY: guest out-pointer.
        unsafe { *ret = st.ret.load(Ordering::Acquire) };
    }
    0
}

// ---------------------------------------------------------------- once, spin locks

extern "sysv64" fn s_mach_thread(_t: usize) -> u32 {
    // SAFETY: plain query.
    unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }
}
/// KERN_FAILURE: per-thread Mach statistics are not available.
extern "sysv64" fn s_thread_info(_t: u32, _flavor: u32, _out: usize, _count: usize) -> i32 {
    5
}
pub extern "sysv64" fn s_dispatch_once_f(pred: *const AtomicU64, ctx: usize, f: extern "sysv64" fn(usize)) {
    // SAFETY: dispatch_once_t is a zero-initialised long; -1 = done (the compiler inlines that check).
    let p = unsafe { &*pred };
    if p.load(Ordering::Acquire) == u64::MAX {
        return;
    }
    let me = tid() as u64;
    match p.compare_exchange(0, me, Ordering::Acquire, Ordering::Acquire) {
        Ok(_) => {
            f(ctx);
            p.store(u64::MAX, Ordering::Release);
        }
        Err(o) => {
            if o == me {
                crate::macrt::objc::fatal("dispatch_once: rekursiver Aufruf (Deadlock im Programm)");
            }
            while p.load(Ordering::Acquire) != u64::MAX {
                std::thread::sleep(std::time::Duration::from_micros(50));
            }
        }
    }
}
pub extern "sysv64" fn s_dispatch_once(pred: *const AtomicU64, block: usize) {
    // SAFETY: block literal, invoke pointer at offset 16; it takes the block as first argument.
    let f = unsafe { std::mem::transmute::<usize, extern "sysv64" fn(usize)>(*((block + 16) as *const usize)) };
    s_dispatch_once_f(pred, block, f);
}
pub extern "sysv64" fn s_unfair_lock(l: usize) {
    // SAFETY: os_unfair_lock is one 32-bit word.
    let w = unsafe { word(l, 0) };
    while let Err(o) = w.compare_exchange(0, 1, Ordering::Acquire, Ordering::Relaxed) {
        wait_u32(w, o, INFINITE);
    }
}
pub extern "sysv64" fn s_unfair_trylock(l: usize) -> i32 {
    // SAFETY: as above.
    unsafe { word(l, 0) }.compare_exchange(0, 1, Ordering::Acquire, Ordering::Relaxed).is_ok() as i32
}
pub extern "sysv64" fn s_unfair_unlock(l: usize) {
    // SAFETY: as above.
    let w = unsafe { word(l, 0) };
    w.store(0, Ordering::Release);
    wake_one(w);
}
/// `__cxa_guard_acquire`: byte 0 = initialised, word 4 = owner thread.
pub extern "sysv64" fn s_guard_acquire(g: usize) -> i32 {
    // SAFETY: 8-byte guard variable.
    let (done, own) = unsafe { (word(g, 0), word(g, 4)) };
    loop {
        if done.load(Ordering::Acquire) & 0xFF != 0 {
            return 0;
        }
        match own.compare_exchange(0, tid(), Ordering::Acquire, Ordering::Relaxed) {
            Ok(_) => return 1,
            Err(o) => {
                wait_u32(own, o, 10);
            }
        }
    }
}
pub extern "sysv64" fn s_guard_release(g: usize) {
    // SAFETY: as above.
    let (done, own) = unsafe { (word(g, 0), word(g, 4)) };
    done.store(1, Ordering::Release);
    own.store(0, Ordering::Release);
    wake_all(own);
}

// ---------------------------------------------------------------- blocks

const BLOCK_NEEDS_FREE: i32 = 1 << 24;
const BLOCK_HAS_COPY_DISPOSE: i32 = 1 << 25;
const BLOCK_IS_GLOBAL: i32 = 1 << 28;

/// SAFETY: `b` is a block literal.
unsafe fn block_flags<'a>(b: usize) -> &'a AtomicI32 {
    &*((b + 8) as *const AtomicI32)
}
pub extern "sysv64" fn s_block_copy(b: usize) -> usize {
    if b == 0 {
        return 0;
    }
    // SAFETY: block ABI: isa, flags, reserved, invoke, descriptor {reserved, size, copy, dispose}.
    unsafe {
        let fl = block_flags(b);
        let f = fl.load(Ordering::Relaxed);
        if f & BLOCK_NEEDS_FREE != 0 {
            fl.fetch_add(2, Ordering::Relaxed);
            return b;
        }
        if f & BLOCK_IS_GLOBAL != 0 {
            return b;
        }
        let desc = *((b + 24) as *const usize);
        let size = *((desc + 8) as *const usize);
        let n = s_malloc(size) as usize;
        std::ptr::copy_nonoverlapping(b as *const u8, n as *mut u8, size);
        *(n as *mut usize) = crate::macrt::objc::host_class("__NSMallocBlock__");
        block_flags(n).store((f & !0xFFFF) | BLOCK_NEEDS_FREE | 2, Ordering::Relaxed);
        if f & BLOCK_HAS_COPY_DISPOSE != 0 {
            let copy: extern "sysv64" fn(usize, usize) = std::mem::transmute(*((desc + 16) as *const usize));
            copy(n, b);
        }
        n
    }
}
pub extern "sysv64" fn s_block_release(b: usize) {
    if b == 0 {
        return;
    }
    // SAFETY: as in s_block_copy.
    unsafe {
        let fl = block_flags(b);
        let f = fl.load(Ordering::Relaxed);
        if f & BLOCK_IS_GLOBAL != 0 || f & BLOCK_NEEDS_FREE == 0 {
            return;
        }
        if (fl.fetch_sub(2, Ordering::AcqRel) & 0xFFFE) == 2 {
            if f & BLOCK_HAS_COPY_DISPOSE != 0 {
                let desc = *((b + 24) as *const usize);
                let dispose: extern "sysv64" fn(usize) = std::mem::transmute(*((desc + 24) as *const usize));
                dispose(b);
            }
            s_free(b as *mut u8);
        }
    }
}
/// `__block` variable header: isa, forwarding, flags, size, [keep, destroy].
pub extern "sysv64" fn s_block_object_assign(dst: *mut usize, obj: usize, flags: i32) {
    // SAFETY: called by compiler-generated copy helpers.
    unsafe {
        match flags & 0x9F {
            3 => *dst = crate::macrt::objc::retain(obj),
            7 => *dst = s_block_copy(obj),
            8 | 24 => {
                let fwd = *((obj + 8) as *const usize);
                let f = *((fwd + 16) as *const i32);
                if f & BLOCK_NEEDS_FREE != 0 {
                    (*((fwd + 16) as *const AtomicI32)).fetch_add(2, Ordering::Relaxed);
                    *dst = fwd;
                    return;
                }
                let size = *((obj + 20) as *const u32) as usize;
                let n = s_malloc(size) as usize;
                std::ptr::copy_nonoverlapping(obj as *const u8, n as *mut u8, size);
                *((n + 16) as *mut i32) = (f & !0xFFFF) | BLOCK_NEEDS_FREE | 4;
                *((n + 8) as *mut usize) = n;
                *((obj + 8) as *mut usize) = n;
                if f & BLOCK_HAS_COPY_DISPOSE != 0 {
                    let keep: extern "sysv64" fn(usize, usize) = std::mem::transmute(*((obj + 24) as *const usize));
                    keep(n, obj);
                }
                *dst = n;
            }
            _ => *dst = obj,
        }
    }
}
pub extern "sysv64" fn s_block_object_dispose(obj: usize, flags: i32) {
    match flags & 0x9F {
        3 => crate::macrt::objc::release(obj),
        7 => s_block_release(obj),
        8 | 24 => {
            // SAFETY: `__block` header as above.
            unsafe {
                let fwd = *((obj + 8) as *const usize);
                let fl = &*((fwd + 16) as *const AtomicI32);
                let f = fl.load(Ordering::Relaxed);
                if f & BLOCK_NEEDS_FREE != 0 && (fl.fetch_sub(2, Ordering::AcqRel) & 0xFFFE) == 2 {
                    if f & BLOCK_HAS_COPY_DISPOSE != 0 {
                        let destroy: extern "sysv64" fn(usize) = std::mem::transmute(*((fwd + 32) as *const usize));
                        destroy(fwd);
                    }
                    s_free(fwd as *mut u8);
                }
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- dyld

pub extern "sysv64" fn s_register_add_image(f: extern "sysv64" fn(usize, u64)) {
    for (h, slide) in images::images(|l| l.iter().map(|i| (i.base, i.slide)).collect::<Vec<_>>()) {
        f(h, slide);
    }
}
pub extern "sysv64" fn s_getsectiondata(hdr: usize, seg: *const u8, sect: *const u8, size: *mut usize) -> usize {
    // SAFETY: C strings from the guest (at most 16 characters are compared).
    let (seg, sect) = unsafe { (super::cstr_n(seg, 16), super::cstr_n(sect, 16)) };
    let r = images::images(|l| {
        let i = l.iter().find(|i| i.base == hdr)?;
        let s = i.sections.iter().find(|s| s.segname.as_bytes() == seg && s.sectname.as_bytes() == sect)?;
        Some((s.addr.wrapping_add(i.slide) as usize, s.size as usize))
    });
    if !size.is_null() {
        // SAFETY: guest out-pointer.
        unsafe { *size = r.map_or(0, |x| x.1) };
    }
    r.map_or(0, |x| x.0)
}
/// Keeps symbol names returned by dladdr alive.
static NAMES: Mutex<Vec<CString>> = Mutex::new(Vec::new());

pub extern "sysv64" fn s_dladdr(addr: usize, info: *mut usize) -> i32 {
    let r = images::images(|l| {
        let i = l.iter().find(|i| addr >= i.base && addr < i.base + i.size)?;
        Some((i.path.as_ptr() as usize, i.base, images::nearest(i, addr)))
    });
    let Some((path, base, n)) = r else { return 0 };
    let (name, at) = match n {
        Some((n, a)) => {
            let c = CString::new(n.strip_prefix('_').unwrap_or(&n)).unwrap_or_default();
            let p = c.as_ptr() as usize;
            NAMES.lock().unwrap_or_else(|e| e.into_inner()).push(c);
            (p, a)
        }
        None => (0, 0),
    };
    // SAFETY: Dl_info: fname, fbase, sname, saddr.
    unsafe {
        *info = path;
        *info.add(1) = base;
        *info.add(2) = name;
        *info.add(3) = at;
    }
    1
}
pub extern "sysv64" fn s_dlsym(_h: usize, name: *const u8) -> usize {
    // SAFETY: C string from the guest.
    let raw = format!("_{}", unsafe { super::cstring_lossy(name) });
    images::find_symbol(&raw).or_else(|| images::host_symbol(&raw)).unwrap_or(0)
}
/// `_mh_execute_header`: the program is the last image loaded.
pub extern "sysv64" fn s_get_mh_execute_header() -> usize {
    images::images(|l| l.last().map_or(0, |i| i.base))
}

// ---------------------------------------------------------------- integers and long double

pub extern "sysv64" fn s_divti3(a: i128, b: i128) -> i128 {
    a.wrapping_div(b)
}
pub extern "sysv64" fn s_udivti3(a: u128, b: u128) -> u128 {
    a / b
}
pub extern "sysv64" fn s_modti3(a: i128, b: i128) -> i128 {
    a.wrapping_rem(b)
}
pub extern "sysv64" fn s_umodti3(a: u128, b: u128) -> u128 {
    a % b
}

macro_rules! round_ld {
    ($name:ident, $mode:expr) => {
        /// Rounds the x87 argument with rounding mode `$mode` (control word bits 10-11).
        #[unsafe(naked)]
        pub unsafe extern "sysv64" fn $name() {
            core::arch::naked_asm!(
                "sub rsp, 8",
                "fld tbyte ptr [rsp+16]",
                "fnstcw word ptr [rsp]",
                "movzx eax, word ptr [rsp]",
                "and eax, 0xF3FF",
                "or eax, {m}",
                "mov word ptr [rsp+2], ax",
                "fldcw word ptr [rsp+2]",
                "frndint",
                "fldcw word ptr [rsp]",
                "add rsp, 8",
                "ret",
                m = const $mode,
            );
        }
    };
}
round_ld!(t_rintl, 0x000);
round_ld!(t_floorl, 0x400);
round_ld!(t_ceill, 0x800);
round_ld!(t_truncl, 0xC00);

/// `strtold_l`: parsed as double, returned in st0.
#[unsafe(naked)]
pub unsafe extern "sysv64" fn t_strtold() {
    core::arch::naked_asm!(
        "sub rsp, 8",
        "call {f}",
        "movsd qword ptr [rsp], xmm0",
        "fld qword ptr [rsp]",
        "add rsp, 8",
        "ret",
        f = sym s_strtod,
    );
}
/// `int os_system_version_get_current_version(struct { uint32_t major, minor, patch; } *)`
pub extern "sysv64" fn s_os_version(out: *mut u32) -> i32 {
    let (a, b, c) = crate::macrt::objc::found2::os_version();
    for (i, v) in [a, b, c].into_iter().enumerate() {
        // SAFETY: guest out-structure of three numbers.
        unsafe { *out.add(i) = v as u32 };
    }
    0
}
pub extern "sysv64" fn s_fma(a: f64, b: f64, c: f64) -> f64 {
    a.mul_add(b, c)
}
pub extern "sysv64" fn s_fmaf(a: f32, b: f32, c: f32) -> f32 {
    a.mul_add(b, c)
}
pub extern "sysv64" fn s_exp2f(a: f32) -> f32 {
    a.exp2()
}
pub extern "sysv64" fn s_rintf(a: f32) -> f32 {
    a.round_ties_even()
}
pub extern "sysv64" fn s_remainderf(a: f32, b: f32) -> f32 {
    s_remainder(a as f64, b as f64) as f32
}

// ---------------------------------------------------------------- misc

pub extern "sysv64" fn s_noop() -> i32 {
    0
}
pub extern "sysv64" fn s_good_size(n: usize) -> usize {
    n.max(16).next_multiple_of(16)
}
static ZONE: GuestCell<[usize; 64]> = GuestCell::new([0; 64]);
pub extern "sysv64" fn s_default_zone() -> usize {
    ZONE.addr()
}
pub extern "sysv64" fn s_zone_malloc(_z: usize, n: usize) -> *mut u8 {
    s_malloc(n)
}
pub extern "sysv64" fn s_zone_free(_z: usize, p: *mut u8) {
    s_free(p)
}
pub extern "sysv64" fn s_uuid_generate(out: *mut u8) {
    super::misc::s_arc4random_buf(out, 16);
    // SAFETY: 16-byte uuid_t.
    unsafe {
        *out.add(6) = (*out.add(6) & 0x0F) | 0x40;
        *out.add(8) = (*out.add(8) & 0x3F) | 0x80;
    }
}
pub extern "sysv64" fn s_uuid_unparse(u: *const u8, out: *mut u8) {
    // SAFETY: 16-byte uuid_t in, 37-byte string out.
    unsafe {
        let mut s = String::new();
        for (i, x) in std::slice::from_raw_parts(u, 16).iter().enumerate() {
            if [4, 6, 8, 10].contains(&i) {
                s.push('-');
            }
            s += &format!("{x:02X}");
        }
        std::ptr::copy_nonoverlapping(s.as_ptr(), out, 36);
        *out.add(36) = 0;
    }
}
pub extern "sysv64" fn s_uuid_parse(s: *const u8, out: *mut u8) -> i32 {
    // SAFETY: C string in, 16-byte uuid_t out.
    unsafe {
        let hex: Vec<u8> = cstr(s).iter().copied().filter(|b| *b != b'-').collect();
        if hex.len() != 32 {
            return -1;
        }
        for i in 0..16 {
            let Some(v) = std::str::from_utf8(&hex[i * 2..i * 2 + 2]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) else {
                return -1;
            };
            *out.add(i) = v;
        }
    }
    0
}
pub extern "sysv64" fn s_enosys() -> i32 {
    set_errno(78);
    -1
}
pub extern "sysv64" fn s_unwind_resume() -> ! {
    crate::macrt::objc::fatal("Das Programm hat eine C++-Ausnahme ausgelöst; das unterstützt Machdock noch nicht.")
}

// ---------------------------------------------------------------- table

pub fn lookup(name: &str) -> Option<usize> {
    macro_rules! t {
        ($($($n:literal)|+ => $f:expr),* $(,)?) => {
            match name { $($($n)|+ => Some(crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize)),)* _ => None }
        };
    }
    t! {
        "pthread_mutex_init" => s_mutex_init,
        "pthread_mutex_lock" => s_mutex_lock,
        "pthread_mutex_trylock" => s_mutex_trylock,
        "pthread_mutex_unlock" => s_mutex_unlock,
        "pthread_mutex_destroy" | "pthread_mutexattr_init" | "pthread_mutexattr_settype" | "pthread_mutexattr_destroy"
            | "pthread_rwlock_destroy" | "pthread_cond_destroy" | "pthread_attr_init" | "pthread_attr_destroy"
            | "pthread_attr_setdetachstate" | "pthread_attr_setstacksize" | "pthread_detach" | "pthread_setname_np"
            | "pthread_key_init_np" | "pthread_key_delete" | "pthread_set_qos_class_self_np" | "pthread_attr_set_qos_class_np"
            | "flockfile" | "funlockfile" | "asl_log" | "backtrace" | "sched_yield" | "fsync" => s_noop,
        "pthread_rwlock_init" => s_rwlock_init,
        "pthread_rwlock_rdlock" => s_rwlock_rdlock,
        "pthread_rwlock_tryrdlock" => s_rwlock_tryrdlock,
        "pthread_rwlock_wrlock" => s_rwlock_wrlock,
        "pthread_rwlock_trywrlock" => s_rwlock_trywrlock,
        "pthread_rwlock_unlock" => s_rwlock_unlock,
        "pthread_cond_init" => s_cond_init,
        "pthread_cond_signal" => s_cond_signal,
        "pthread_cond_broadcast" => s_cond_broadcast,
        "pthread_cond_wait" => s_cond_wait,
        "pthread_cond_timedwait" => s_cond_timedwait,
        "pthread_key_create" => s_key_create,
        "pthread_getspecific" => s_getspecific,
        "pthread_setspecific" => s_setspecific,
        "pthread_self" => s_pthread_self,
        "pthread_equal" => s_pthread_equal,
        "pthread_main_np" => s_pthread_main_np,
        "pthread_create" => s_pthread_create,
        "pthread_join" => s_pthread_join,
        "dispatch_once" => s_dispatch_once,
        "pthread_mach_thread_np" => s_mach_thread,
        "thread_info" => s_thread_info,
        "dispatch_once_f" => s_dispatch_once_f,
        "os_system_version_get_current_version" => s_os_version,
        "os_unfair_lock_lock" => s_unfair_lock,
        "os_unfair_lock_trylock" => s_unfair_trylock,
        "os_unfair_lock_unlock" => s_unfair_unlock,
        "__cxa_guard_acquire" => s_guard_acquire,
        "__cxa_guard_release" => s_guard_release,
        "_Block_copy" | "objc_retainBlock" => s_block_copy,
        "_Block_release" => s_block_release,
        "_Block_object_assign" => s_block_object_assign,
        "_Block_object_dispose" => s_block_object_dispose,
        "_dyld_register_func_for_add_image" => s_register_add_image,
        "getsectiondata" => s_getsectiondata,
        "dladdr" => s_dladdr,
        "dlsym" => s_dlsym,
        "_NSGetMachExecuteHeader" => s_get_mh_execute_header,
        "__divti3" => s_divti3,
        "__udivti3" => s_udivti3,
        "__modti3" => s_modti3,
        "__umodti3" => s_umodti3,
        "rintl" | "nearbyintl" => t_rintl,
        "floorl" => t_floorl,
        "ceill" => t_ceill,
        "truncl" => t_truncl,
        "strtold_l" | "strtold" => t_strtold,
        "fma" => s_fma,
        "fmaf" => s_fmaf,
        "exp2f" => s_exp2f,
        "rintf" | "nearbyintf" => s_rintf,
        "remainderf" => s_remainderf,
        "malloc_good_size" => s_good_size,
        "malloc_default_zone" | "malloc_zone_from_ptr" => s_default_zone,
        "malloc_zone_malloc" => s_zone_malloc,
        "malloc_zone_free" => s_zone_free,
        "uuid_generate_random" | "uuid_generate" => s_uuid_generate,
        "uuid_unparse" | "uuid_unparse_upper" => s_uuid_unparse,
        "uuid_parse" => s_uuid_parse,
        "_Unwind_Resume" | "__cxa_throw" | "__cxa_begin_catch" | "__gxx_personality_v0" | "__objc_personality_v0" => s_unwind_resume,
        "sem_open" => s_enosys,
    }
}
