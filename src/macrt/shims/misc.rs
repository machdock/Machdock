//! malloc, process control, environment, time, random, sorting, math, getopt, misc.

use super::{GuestCell, cstr, cstring_lossy, set_errno, with};
use std::ffi::CString;
use std::hash::{BuildHasher, Hasher};
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use windows_sys::Win32::System::Memory::{GetProcessHeap, HeapAlloc, HeapFree};
use windows_sys::Win32::System::Threading::ExitThread;

const ENOMEM: i32 = 12;
const EINVAL: i32 = 22;

// ---------------- malloc ----------------
// Header (16 bytes) before every block: [size, raw pointer]. Keeps free()/realloc()
// independent of alignment and lets malloc_size() work.

/// Debugging aid (MACHDOCK_MACRT_GUARD=1): every block ends at an unmapped page, and freed
/// blocks are unmapped for good, so a stray access faults where it happens.
fn guard() -> bool {
    static G: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *G.get_or_init(|| std::env::var_os("MACHDOCK_MACRT_GUARD").is_some())
}
fn alloc_guarded(size: usize, align: usize) -> *mut u8 {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
    let room = (size + align + 16).next_multiple_of(4096);
    // SAFETY: fresh pages; the last one stays reserved only.
    unsafe {
        let raw = VirtualAlloc(ptr::null(), room + 4096, MEM_RESERVE, PAGE_READWRITE) as usize;
        if raw == 0 || VirtualAlloc(raw as *const _, room, MEM_COMMIT, PAGE_READWRITE).is_null() {
            return ptr::null_mut();
        }
        let p = (raw + room - size) & !(align - 1);
        ((p - 16) as *mut usize).write(size);
        ((p - 8) as *mut usize).write(raw);
        p as *mut u8
    }
}

fn alloc_aligned(size: usize, align: usize, zero: bool) -> *mut u8 {
    let align = align.max(16);
    if guard() {
        return alloc_guarded(size, align);
    }
    let Some(total) = size.checked_add(align + 16) else {
        set_errno(ENOMEM);
        return ptr::null_mut();
    };
    // SAFETY: process heap allocation; result checked.
    let raw = if crate::macrt::arm::mode() {
        // arm64 programs need their memory below 64 GB
        crate::macrt::arm::lowheap::alloc(total, zero) as usize
    } else {
        unsafe { HeapAlloc(GetProcessHeap(), if zero { 0x8 } else { 0 }, total) as usize }
    };
    if raw == 0 {
        set_errno(ENOMEM);
        return ptr::null_mut();
    }
    let p = (raw + 16 + align - 1) & !(align - 1);
    // SAFETY: p-16 >= raw and p+size <= raw+total.
    unsafe {
        ((p - 16) as *mut usize).write(size);
        ((p - 8) as *mut usize).write(raw);
    }
    p as *mut u8
}

fn block_size(p: *const u8) -> usize {
    // SAFETY: p came from alloc_aligned (guest contract).
    unsafe { ((p as usize - 16) as *const usize).read() }
}

pub extern "sysv64" fn s_malloc(n: usize) -> *mut u8 {
    alloc_aligned(n, 16, false)
}
pub extern "sysv64" fn s_calloc(n: usize, m: usize) -> *mut u8 {
    match n.checked_mul(m) {
        Some(t) => alloc_aligned(t, 16, true),
        None => {
            set_errno(ENOMEM);
            ptr::null_mut()
        }
    }
}
pub extern "sysv64" fn s_free(p: *mut u8) {
    if p.is_null() {
        return;
    }
    // SAFETY: p came from alloc_aligned.
    unsafe {
        let raw = ((p as usize - 8) as *const usize).read();
        if guard() {
            use windows_sys::Win32::System::Memory::{MEM_DECOMMIT, VirtualFree};
            let size = block_size(p);
            VirtualFree(raw as *mut _, (p as usize - raw + size).next_multiple_of(4096), MEM_DECOMMIT);
            return;
        }
        if crate::macrt::arm::lowheap::contains(raw) {
            crate::macrt::arm::lowheap::free(raw as *mut u8);
            return;
        }
        HeapFree(GetProcessHeap(), 0, raw as *const _);
    }
}
pub extern "sysv64" fn s_realloc(p: *mut u8, n: usize) -> *mut u8 {
    if p.is_null() {
        return s_malloc(n);
    }
    let q = s_malloc(n);
    if q.is_null() {
        return q;
    }
    let old = block_size(p);
    // SAFETY: both blocks valid for min(old, n) bytes.
    unsafe { ptr::copy_nonoverlapping(p, q, old.min(n)) };
    s_free(p);
    q
}
pub extern "sysv64" fn s_reallocf(p: *mut u8, n: usize) -> *mut u8 {
    let q = s_realloc(p, n);
    if q.is_null() {
        s_free(p);
    }
    q
}
pub extern "sysv64" fn s_posix_memalign(out: *mut *mut u8, align: usize, n: usize) -> i32 {
    if !align.is_power_of_two() || align < 8 {
        return EINVAL;
    }
    let p = alloc_aligned(n, align, false);
    if p.is_null() {
        return ENOMEM;
    }
    // SAFETY: guest out-pointer.
    unsafe { *out = p };
    0
}
pub extern "sysv64" fn s_aligned_alloc(align: usize, n: usize) -> *mut u8 {
    if !align.is_power_of_two() {
        set_errno(EINVAL);
        return ptr::null_mut();
    }
    alloc_aligned(n, align, false)
}
pub extern "sysv64" fn s_valloc(n: usize) -> *mut u8 {
    alloc_aligned(n, 4096, false)
}
pub extern "sysv64" fn s_malloc_size(p: *const u8) -> usize {
    if p.is_null() { 0 } else { block_size(p) }
}

// ---------------- process control ----------------

pub static NX_ARGC: GuestCell<i32> = GuestCell::new(0);
pub static NX_ARGV: GuestCell<usize> = GuestCell::new(0);
pub static ENVIRON: GuestCell<usize> = GuestCell::new(0);
pub static PROGNAME: GuestCell<usize> = GuestCell::new(0);
pub static OPTARG: GuestCell<usize> = GuestCell::new(0);
pub static OPTIND: GuestCell<i32> = GuestCell::new(1);
pub static OPTERR: GuestCell<i32> = GuestCell::new(1);
pub static OPTOPT: GuestCell<i32> = GuestCell::new(0);
pub static OPTRESET: GuestCell<i32> = GuestCell::new(0);

pub fn reset_globals() {
    OPTARG.set(0);
    OPTIND.set(1);
    OPTERR.set(1);
    OPTOPT.set(0);
    OPTRESET.set(0);
}

/// Publish argc/argv/environ for _NSGetArgv & co (host thread, before start).
pub fn set_args(argc: i32, argv: usize) {
    NX_ARGC.set(argc);
    NX_ARGV.set(argv);
    with(|s| {
        s.argc = argc;
        s.argv = argv;
        ENVIRON.set(s.env_ptrs.as_ptr() as usize);
        PROGNAME.set(s.progname.as_ptr() as usize);
    });
}

/// Terminate the guest thread. Never returns.
pub fn guest_exit(code: i32) -> ! {
    if !crate::macrt::rt::is_main_thread() {
        crate::macrt::rt::exit_from_worker(code);
    }
    // SAFETY: only ever called on a guest thread; the frames being abandoned are guest
    // frames and our shim frames, none of which own resources needing drop.
    unsafe { ExitThread((code & 0xFF) as u32) }
}

/// Last fatal runtime error of the current/most recent guest (for the GUI error dialog).
static FATAL: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Print a fatal runtime diagnostic and remember it for `take_fatal_error`.
pub fn report_fatal(msg: &str) {
    *FATAL.lock().unwrap_or_else(|e| e.into_inner()) = Some(msg.to_string());
    runtime_message(msg);
}

/// Take (and clear) the remembered fatal runtime error.
pub fn take_fatal_error() -> Option<String> {
    FATAL.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Print a runtime diagnostic to stderr (after flushing stdout).
pub fn runtime_message(msg: &str) {
    let line = format!("{msg}\n");
    let done = super::try_with(|s| {
        let o = super::STDOUTP.get();
        s.flush_file(o);
        let _ = s.fd_write(2, line.as_bytes());
    });
    if done.is_none() {
        eprint!("{line}");
    }
}

fn call_exit_handlers() {
    while let Some(Some((f, arg, cxa))) = with(|s| s.atexit.pop()) {
        // SAFETY: guest-registered function pointer.
        unsafe {
            if cxa {
                let f: extern "sysv64" fn(usize) = std::mem::transmute(f);
                f(arg);
            } else {
                let f: extern "sysv64" fn() = std::mem::transmute(f);
                f();
            }
        }
    }
    while let Some(Some(f)) = with(|s| s.terminators.pop()) {
        // SAFETY: __mod_term_func entry of the guest image.
        unsafe {
            let f: extern "sysv64" fn() = std::mem::transmute(f);
            f();
        }
    }
}

pub extern "sysv64" fn s_exit(code: i32) -> ! {
    call_exit_handlers();
    super::stdio::flush_all();
    guest_exit(code)
}
pub extern "sysv64" fn s_exit_now(code: i32) -> ! {
    super::stdio::flush_all();
    guest_exit(code)
}
pub extern "sysv64" fn s_abort() -> ! {
    report_fatal("Machdock-Runtime: Das Programm hat abort() aufgerufen (Abort trap: 6).");
    super::stdio::try_flush_all();
    guest_exit(134)
}
pub extern "sysv64" fn s_atexit(f: usize) -> i32 {
    with(|s| s.atexit.push((f, 0, false))).map(|_| 0).unwrap_or(-1)
}
pub extern "sysv64" fn s_cxa_atexit(f: usize, arg: usize, _dso: usize) -> i32 {
    with(|s| s.atexit.push((f, arg, true))).map(|_| 0).unwrap_or(-1)
}
pub fn chk_fail() -> ! {
    runtime_message("Machdock-Runtime: Pufferüberlauf erkannt (buffer overflow detected) – Programm abgebrochen.");
    guest_exit(134)
}
pub extern "sysv64" fn s_chk_fail() -> ! {
    chk_fail()
}
pub extern "sysv64" fn s_stack_chk_fail() -> ! {
    runtime_message("Machdock-Runtime: Stapelschutz verletzt (stack smashing detected) – Programm abgebrochen.");
    super::stdio::try_flush_all();
    guest_exit(134)
}
/// Zero in both return registers (integers, pointers and floating point).
#[repr(C)]
pub struct Nothing(i64, f64);

/// Target of the per-symbol trap stubs (rdi = symbol name).
pub extern "sysv64" fn s_unsupported(name: *const u8) -> Nothing {
    // SAFETY: name is a CString owned by the loader's trap page.
    let n = unsafe { cstring_lossy(name) };
    // A windowed program goes on: most system functions may answer "nothing" or fail.
    if crate::macrt::objc::skip_function(&n) {
        let failed = ["AE", "FS", "LS", "Audio", "AX", "CM", "VT"].iter().any(|p| n.starts_with(p));
        return Nothing(if failed { -50 } else { 0 }, 0.0);
    }
    report_fatal(&format!("Machdock-Runtime: nicht unterstützte macOS-Funktion: {n}"));
    super::stdio::try_flush_all();
    guest_exit(134)
}
pub extern "sysv64" fn s_dyld_stub_binder() -> ! {
    runtime_message("Machdock-Runtime: interner Fehler – dyld_stub_binder wurde aufgerufen (Lazy-Binding sollte bereits aufgelöst sein).");
    guest_exit(134)
}
pub extern "sysv64" fn s_error() -> *mut i32 {
    super::ERRNO.0.get()
}
pub extern "sysv64" fn s_raise(sig: i32) -> i32 {
    match sig {
        6 => s_abort(),
        2 | 9 | 15 => {
            super::stdio::flush_all();
            guest_exit(128 + sig)
        }
        _ => 0,
    }
}
pub extern "sysv64" fn s_signal(_sig: i32, _handler: usize) -> usize {
    0 // SIG_DFL; signals are not delivered
}
pub extern "sysv64" fn s_zero() -> i32 {
    0
}
pub extern "sysv64" fn s_setlocale(_cat: i32, _loc: *const u8) -> *const u8 {
    c"C".as_ptr() as *const u8
}
pub extern "sysv64" fn s_getpid() -> i32 {
    std::process::id() as i32
}
pub extern "sysv64" fn s_getppid() -> i32 {
    1
}
pub extern "sysv64" fn s_getuid() -> u32 {
    501
}
pub extern "sysv64" fn s_sysconf(name: i32) -> i64 {
    match name {
        3 => 100,                                                                          // _SC_CLK_TCK
        29 => s_getpagesize() as i64,                                                                        // _SC_PAGESIZE
        57 | 58 => std::thread::available_parallelism().map(|n| n.get() as i64).unwrap_or(1), // NPROCESSORS
        _ => {
            set_errno(EINVAL);
            -1
        }
    }
}
pub extern "sysv64" fn s_getpagesize() -> i32 {
    // Macs with Apple's chips have pages of 16 KiB
    if crate::macrt::arm::mode() { 16384 } else { 4096 }
}
pub extern "sysv64" fn s_system(_cmd: *const u8) -> i32 {
    set_errno(78);
    -1
}

// ---------------- environment ----------------

pub extern "sysv64" fn s_getenv(name: *const u8) -> *const u8 {
    // SAFETY: guest C string.
    let key = unsafe { cstr(name) }.to_vec();
    with(|s| {
        for e in &s.env {
            let b = e.as_bytes();
            if b.len() > key.len() && b[key.len()] == b'=' && b[..key.len()] == key[..] {
                return e.as_ptr().wrapping_add(key.len() + 1) as *const u8;
            }
        }
        ptr::null()
    })
    .unwrap_or(ptr::null())
}
fn set_env(key: &[u8], val: Option<&[u8]>, overwrite: bool) -> i32 {
    if key.is_empty() || key.contains(&b'=') {
        set_errno(EINVAL);
        return -1;
    }
    with(|s| {
        let pos = s.env.iter().position(|e| {
            let b = e.as_bytes();
            b.len() > key.len() && b[key.len()] == b'=' && &b[..key.len()] == key
        });
        if pos.is_some() && !overwrite && val.is_some() {
            return 0;
        }
        if let Some(p) = pos {
            let old = s.env.remove(p);
            s.keep.push(old); // the guest may still hold a pointer into it
        }
        if let Some(v) = val {
            let mut b = key.to_vec();
            b.push(b'=');
            b.extend_from_slice(v);
            s.env.push(CString::new(b).unwrap_or_default());
        }
        let old_ptrs = std::mem::take(&mut s.env_ptrs);
        s.rebuild_env();
        // Keep the previous pointer array alive (the guest may have captured `environ`).
        std::mem::forget(old_ptrs);
        ENVIRON.set(s.env_ptrs.as_ptr() as usize);
        0
    })
    .unwrap_or(-1)
}
pub extern "sysv64" fn s_setenv(name: *const u8, val: *const u8, overwrite: i32) -> i32 {
    // SAFETY: guest C strings.
    unsafe { set_env(cstr(name), Some(cstr(val)), overwrite != 0) }
}
pub extern "sysv64" fn s_unsetenv(name: *const u8) -> i32 {
    // SAFETY: guest C string.
    unsafe { set_env(cstr(name), None, true) }
}
pub extern "sysv64" fn s_putenv(s: *const u8) -> i32 {
    // SAFETY: guest C string.
    let b = unsafe { cstr(s) };
    match b.iter().position(|&c| c == b'=') {
        Some(i) => set_env(&b[..i], Some(&b[i + 1..]), true),
        None => set_env(b, None, true),
    }
}
pub extern "sysv64" fn s_ns_get_argc() -> *mut i32 {
    NX_ARGC.0.get()
}
pub extern "sysv64" fn s_ns_get_argv() -> *mut usize {
    NX_ARGV.0.get()
}
pub extern "sysv64" fn s_ns_get_environ() -> *mut usize {
    ENVIRON.0.get()
}
pub extern "sysv64" fn s_ns_get_progname() -> *mut usize {
    PROGNAME.0.get()
}
pub extern "sysv64" fn s_getprogname() -> *const u8 {
    PROGNAME.get() as *const u8
}
pub extern "sysv64" fn s_ns_get_executable_path(buf: *mut u8, size: *mut u32) -> i32 {
    let p = with(|s| s.exec_path.as_bytes().to_vec()).unwrap_or_default();
    // SAFETY: guest buffer of *size bytes.
    unsafe {
        if (*size as usize) < p.len() + 1 {
            *size = p.len() as u32 + 1;
            return -1;
        }
        ptr::copy_nonoverlapping(p.as_ptr(), buf, p.len());
        *buf.add(p.len()) = 0;
    }
    0
}

// ---------------- time ----------------

fn now_unix() -> (i64, u32) {
    let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    (d.as_secs() as i64, d.subsec_nanos())
}

pub extern "sysv64" fn s_time(t: *mut i64) -> i64 {
    let s = now_unix().0;
    if !t.is_null() {
        // SAFETY: guest out-pointer.
        unsafe { *t = s };
    }
    s
}
/// CLOCKS_PER_SEC is 1_000_000 on macOS.
pub extern "sysv64" fn s_clock() -> u64 {
    with(|s| s.start.elapsed().as_micros() as u64).unwrap_or(0)
}
pub extern "sysv64" fn s_gettimeofday(tv: *mut u8, _tz: *mut u8) -> i32 {
    let (s, ns) = now_unix();
    if !tv.is_null() {
        // SAFETY: struct timeval { time_t tv_sec; suseconds_t (i32) tv_usec; }
        unsafe {
            (tv as *mut i64).write_unaligned(s);
            (tv.add(8) as *mut i32).write_unaligned((ns / 1000) as i32);
        }
    }
    0
}
fn mono_ns() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_nanos() as u64 + 1_000_000_000
}
pub extern "sysv64" fn s_clock_gettime(clk: i32, ts: *mut i64) -> i32 {
    let (s, ns) = match clk {
        0 => {
            let (s, ns) = now_unix();
            (s, ns as i64)
        }
        12 | 16 => {
            // process/thread CPU time: approximate with wall time since start
            let n = with(|s| s.start.elapsed().as_nanos() as u64).unwrap_or(0);
            ((n / 1_000_000_000) as i64, (n % 1_000_000_000) as i64)
        }
        _ => {
            let n = mono_ns();
            ((n / 1_000_000_000) as i64, (n % 1_000_000_000) as i64)
        }
    };
    if !ts.is_null() {
        // SAFETY: struct timespec { time_t; long }.
        unsafe {
            ts.write_unaligned(s);
            ts.add(1).write_unaligned(ns);
        }
    }
    0
}
pub extern "sysv64" fn s_clock_gettime_nsec_np(clk: i32) -> u64 {
    let mut ts = [0i64; 2];
    s_clock_gettime(clk, ts.as_mut_ptr());
    ts[0] as u64 * 1_000_000_000 + ts[1] as u64
}
pub extern "sysv64" fn s_mach_absolute_time() -> u64 {
    mono_ns()
}
pub extern "sysv64" fn s_mach_timebase_info(info: *mut u32) -> i32 {
    if !info.is_null() {
        // SAFETY: struct { u32 numer; u32 denom; }
        unsafe {
            *info = 1;
            *info.add(1) = 1;
        }
    }
    0
}
pub extern "sysv64" fn s_sleep(secs: u32) -> u32 {
    super::stdio::flush_all();
    std::thread::sleep(std::time::Duration::from_secs(secs as u64));
    0
}
pub extern "sysv64" fn s_usleep(us: u32) -> i32 {
    std::thread::sleep(std::time::Duration::from_micros(us as u64));
    0
}
pub extern "sysv64" fn s_nanosleep(req: *const i64, rem: *mut i64) -> i32 {
    if req.is_null() {
        set_errno(EINVAL);
        return -1;
    }
    // SAFETY: guest timespec pointers.
    unsafe {
        let s = req.read_unaligned().max(0) as u64;
        let ns = req.add(1).read_unaligned().clamp(0, 999_999_999) as u32;
        std::thread::sleep(std::time::Duration::new(s, ns));
        if !rem.is_null() {
            rem.write_unaligned(0);
            rem.add(1).write_unaligned(0);
        }
    }
    0
}
pub extern "sysv64" fn s_difftime(a: i64, b: i64) -> f64 {
    (a - b) as f64
}

fn local_offset_secs() -> i64 {
    use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    // SAFETY: plain query into a zeroed struct.
    unsafe {
        let mut tz: TIME_ZONE_INFORMATION = std::mem::zeroed();
        let r = GetTimeZoneInformation(&mut tz);
        let mut bias = tz.Bias;
        if r == 2 {
            bias += tz.DaylightBias;
        } else if r == 1 {
            bias += tz.StandardBias;
        }
        -(bias as i64) * 60
    }
}

fn days_to_civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}
fn civil_to_days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}
fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

/// Fill a Darwin `struct tm` (56 bytes).
/// SAFETY: `tm` must point to 56 writable bytes.
unsafe fn fill_tm(tm: *mut u8, t: i64, off: i64, zone: *const u8) {
    let lt = t + off;
    let days = lt.div_euclid(86_400);
    let secs = lt.rem_euclid(86_400);
    let (y, m, d) = days_to_civil(days);
    let yday = days - civil_to_days(y, 1, 1);
    let wday = (days + 4).rem_euclid(7);
    let f = [
        (secs % 60) as i32,
        ((secs / 60) % 60) as i32,
        (secs / 3600) as i32,
        d as i32,
        m as i32 - 1,
        (y - 1900) as i32,
        wday as i32,
        yday as i32,
        0,
    ];
    for (i, v) in f.iter().enumerate() {
        (tm.add(i * 4) as *mut i32).write_unaligned(*v);
    }
    (tm.add(36) as *mut i32).write_unaligned(0);
    (tm.add(40) as *mut i64).write_unaligned(off);
    (tm.add(48) as *mut usize).write_unaligned(zone as usize);
}

/// SAFETY: `tm` points to a Darwin struct tm.
unsafe fn read_tm(tm: *const u8) -> [i32; 9] {
    let mut f = [0i32; 9];
    for (i, v) in f.iter_mut().enumerate() {
        *v = (tm.add(i * 4) as *const i32).read_unaligned();
    }
    f
}

fn tm_to_unix(f: &[i32; 9]) -> i64 {
    let mut y = f[5] as i64 + 1900;
    let mut mon = f[4] as i64;
    y += mon.div_euclid(12);
    mon = mon.rem_euclid(12);
    let days = civil_to_days(y, mon + 1, 1) + f[3] as i64 - 1;
    days * 86_400 + f[2] as i64 * 3600 + f[1] as i64 * 60 + f[0] as i64
}

pub extern "sysv64" fn s_gmtime_r(t: *const i64, tm: *mut u8) -> *mut u8 {
    // SAFETY: guest pointers.
    unsafe { fill_tm(tm, t.read_unaligned(), 0, c"UTC".as_ptr() as *const u8) };
    tm
}
pub extern "sysv64" fn s_localtime_r(t: *const i64, tm: *mut u8) -> *mut u8 {
    // SAFETY: guest pointers.
    unsafe { fill_tm(tm, t.read_unaligned(), local_offset_secs(), c"".as_ptr() as *const u8) };
    tm
}
pub extern "sysv64" fn s_gmtime(t: *const i64) -> *mut u8 {
    let buf = with(|s| s.tm_buf.as_mut_ptr()).unwrap_or(ptr::null_mut());
    if buf.is_null() { buf } else { s_gmtime_r(t, buf) }
}
pub extern "sysv64" fn s_localtime(t: *const i64) -> *mut u8 {
    let buf = with(|s| s.tm_buf.as_mut_ptr()).unwrap_or(ptr::null_mut());
    if buf.is_null() { buf } else { s_localtime_r(t, buf) }
}
pub extern "sysv64" fn s_timegm(tm: *mut u8) -> i64 {
    // SAFETY: guest struct tm.
    unsafe {
        let t = tm_to_unix(&read_tm(tm));
        fill_tm(tm, t, 0, c"UTC".as_ptr() as *const u8);
        t
    }
}
pub extern "sysv64" fn s_mktime(tm: *mut u8) -> i64 {
    // SAFETY: guest struct tm.
    unsafe {
        let off = local_offset_secs();
        let t = tm_to_unix(&read_tm(tm)) - off;
        fill_tm(tm, t, off, c"".as_ptr() as *const u8);
        t
    }
}

const WDAY: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MON: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December",
];

fn strftime_into(out: &mut String, fmt: &[u8], f: &[i32; 9], gmtoff: i64) {
    let mut i = 0;
    let wd = f[6].rem_euclid(7) as usize;
    let mo = f[4].rem_euclid(12) as usize;
    let year = f[5] as i64 + 1900;
    while i < fmt.len() {
        let c = fmt[i];
        i += 1;
        if c != b'%' || i >= fmt.len() {
            out.push(c as char);
            continue;
        }
        let mut k = fmt[i];
        i += 1;
        if (k == b'E' || k == b'O') && i < fmt.len() {
            k = fmt[i];
            i += 1;
        }
        use std::fmt::Write;
        let _ = match k {
            b'a' => write!(out, "{}", &WDAY[wd][..3]),
            b'A' => write!(out, "{}", WDAY[wd]),
            b'b' | b'h' => write!(out, "{}", &MON[mo][..3]),
            b'B' => write!(out, "{}", MON[mo]),
            b'c' => write!(out, "{} {} {:2} {:02}:{:02}:{:02} {}", &WDAY[wd][..3], &MON[mo][..3], f[3], f[2], f[1], f[0], year),
            b'C' => write!(out, "{:02}", year / 100),
            b'd' => write!(out, "{:02}", f[3]),
            b'D' => write!(out, "{:02}/{:02}/{:02}", mo + 1, f[3], year % 100),
            b'e' => write!(out, "{:2}", f[3]),
            b'F' => write!(out, "{}-{:02}-{:02}", year, mo + 1, f[3]),
            b'H' => write!(out, "{:02}", f[2]),
            b'I' => write!(out, "{:02}", if f[2] % 12 == 0 { 12 } else { f[2] % 12 }),
            b'j' => write!(out, "{:03}", f[7] + 1),
            b'k' => write!(out, "{:2}", f[2]),
            b'l' => write!(out, "{:2}", if f[2] % 12 == 0 { 12 } else { f[2] % 12 }),
            b'm' => write!(out, "{:02}", mo + 1),
            b'M' => write!(out, "{:02}", f[1]),
            b'n' => writeln!(out),
            b'p' => write!(out, "{}", if f[2] < 12 { "AM" } else { "PM" }),
            b'r' => write!(out, "{:02}:{:02}:{:02} {}", if f[2] % 12 == 0 { 12 } else { f[2] % 12 }, f[1], f[0], if f[2] < 12 { "AM" } else { "PM" }),
            b'R' => write!(out, "{:02}:{:02}", f[2], f[1]),
            b's' => write!(out, "{}", tm_to_unix(f) - gmtoff),
            b'S' => write!(out, "{:02}", f[0]),
            b't' => write!(out, "\t"),
            b'T' | b'X' => write!(out, "{:02}:{:02}:{:02}", f[2], f[1], f[0]),
            b'u' => write!(out, "{}", if wd == 0 { 7 } else { wd }),
            b'w' => write!(out, "{}", wd),
            b'x' => write!(out, "{:02}/{:02}/{:02}", mo + 1, f[3], year % 100),
            b'y' => write!(out, "{:02}", year.rem_euclid(100)),
            b'Y' => write!(out, "{}", year),
            b'z' => {
                let m = gmtoff / 60;
                write!(out, "{}{:02}{:02}", if m < 0 { '-' } else { '+' }, m.abs() / 60, m.abs() % 60)
            }
            b'Z' => write!(out, "{}", if gmtoff == 0 { "UTC" } else { "" }),
            b'U' => write!(out, "{:02}", (f[7] + 7 - wd as i32) / 7),
            b'W' => write!(out, "{:02}", (f[7] + 7 - ((wd as i32 + 6) % 7)) / 7),
            b'G' => write!(out, "{}", year),
            b'g' => write!(out, "{:02}", year.rem_euclid(100)),
            b'V' => write!(out, "{:02}", ((f[7] - ((wd as i32 + 6) % 7) + 10) / 7).clamp(1, 53)),
            b'%' => write!(out, "%"),
            other => write!(out, "%{}", other as char),
        };
    }
}

pub extern "sysv64" fn s_strftime(buf: *mut u8, max: usize, fmt: *const u8, tm: *const u8) -> usize {
    // SAFETY: guest pointers (struct tm of 56 bytes).
    unsafe {
        let f = read_tm(tm);
        let off = (tm.add(40) as *const i64).read_unaligned();
        let mut s = String::new();
        strftime_into(&mut s, cstr(fmt), &f, off);
        let b = s.as_bytes();
        if b.len() + 1 > max {
            return 0;
        }
        ptr::copy_nonoverlapping(b.as_ptr(), buf, b.len());
        *buf.add(b.len()) = 0;
        b.len()
    }
}
pub extern "sysv64" fn s_asctime_r(tm: *const u8, buf: *mut u8) -> *mut u8 {
    // SAFETY: guest pointers; asctime buffers are >= 26 bytes.
    unsafe {
        let f = read_tm(tm);
        let mut s = String::new();
        strftime_into(&mut s, b"%a %b %e %H:%M:%S %Y\n", &f, 0);
        let b = s.as_bytes();
        let n = b.len().min(25);
        ptr::copy_nonoverlapping(b.as_ptr(), buf, n);
        *buf.add(n) = 0;
    }
    buf
}
pub extern "sysv64" fn s_asctime(tm: *const u8) -> *mut u8 {
    let buf = with(|s| s.str_buf.as_mut_ptr()).unwrap_or(ptr::null_mut());
    if buf.is_null() { buf } else { s_asctime_r(tm, buf) }
}
pub extern "sysv64" fn s_ctime(t: *const i64) -> *mut u8 {
    let mut tm = [0u8; 56];
    s_localtime_r(t, tm.as_mut_ptr());
    s_asctime(tm.as_ptr())
}

// ---------------- random ----------------

static RNG: AtomicU64 = AtomicU64::new(1);

pub fn random_u64() -> u64 {
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(now_unix().1 as u64);
    h.finish()
}
fn next_rand() -> u64 {
    // xorshift64*
    let mut x = RNG.load(Ordering::Relaxed);
    if x == 0 {
        x = 0x9E37_79B9_7F4A_7C15;
    }
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    RNG.store(x, Ordering::Relaxed);
    x.wrapping_mul(0x2545_F491_4F6C_DD1D)
}
pub extern "sysv64" fn s_rand() -> i32 {
    (next_rand() >> 33) as i32 & 0x7FFF_FFFF
}
pub extern "sysv64" fn s_srand(seed: u32) {
    RNG.store((seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1, Ordering::Relaxed);
}
pub extern "sysv64" fn s_arc4random() -> u32 {
    (random_u64() ^ next_rand()) as u32
}
pub extern "sysv64" fn s_arc4random_uniform(n: u32) -> u32 {
    if n < 2 {
        return 0;
    }
    let lim = u32::MAX - (u32::MAX % n);
    loop {
        let r = s_arc4random();
        if r < lim {
            return r % n;
        }
    }
}
pub extern "sysv64" fn s_arc4random_buf(p: *mut u8, n: usize) {
    for i in 0..n {
        // SAFETY: guest buffer of n bytes.
        unsafe { *p.add(i) = s_arc4random() as u8 };
    }
}

// ---------------- sorting ----------------

type Cmp = extern "sysv64" fn(*const u8, *const u8) -> i32;

/// SAFETY: base points to n elements of `size` bytes; `cmp` is a guest comparator.
unsafe fn swap(base: *mut u8, size: usize, a: usize, b: usize) {
    if a != b {
        ptr::swap_nonoverlapping(base.add(a * size), base.add(b * size), size);
    }
}

pub extern "sysv64" fn s_qsort(base: *mut u8, n: usize, size: usize, cmp: Cmp) {
    if n < 2 || size == 0 {
        return;
    }
    // Heapsort: in place, O(n log n), and robust against inconsistent comparators.
    // SAFETY: guest array contract.
    unsafe {
        let at = |i: usize| base.add(i * size) as *const u8;
        let sift = |mut root: usize, end: usize| {
            loop {
                let mut child = 2 * root + 1;
                if child >= end {
                    break;
                }
                if child + 1 < end && cmp(at(child), at(child + 1)) < 0 {
                    child += 1;
                }
                if cmp(at(root), at(child)) < 0 {
                    swap(base, size, root, child);
                    root = child;
                } else {
                    break;
                }
            }
        };
        for start in (0..n / 2).rev() {
            sift(start, n);
        }
        for end in (1..n).rev() {
            swap(base, size, 0, end);
            sift(0, end);
        }
    }
}
pub extern "sysv64" fn s_bsearch(key: *const u8, base: *const u8, n: usize, size: usize, cmp: Cmp) -> *const u8 {
    let (mut lo, mut hi) = (0usize, n);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let p = base.wrapping_add(mid * size);
        let c = cmp(key, p);
        if c == 0 {
            return p;
        }
        if c < 0 {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    ptr::null()
}

// ---------------- integer helpers ----------------

pub extern "sysv64" fn s_abs(v: i32) -> i32 {
    v.wrapping_abs()
}
pub extern "sysv64" fn s_labs(v: i64) -> i64 {
    v.wrapping_abs()
}
#[repr(C)]
pub struct DivT {
    q: i32,
    r: i32,
}
pub extern "sysv64" fn s_div(a: i32, b: i32) -> DivT {
    if b == 0 {
        return DivT { q: 0, r: 0 };
    }
    DivT { q: a.wrapping_div(b), r: a.wrapping_rem(b) }
}
#[repr(C)]
pub struct LDivT {
    q: i64,
    r: i64,
}
pub extern "sysv64" fn s_ldiv(a: i64, b: i64) -> LDivT {
    if b == 0 {
        return LDivT { q: 0, r: 0 };
    }
    LDivT { q: a.wrapping_div(b), r: a.wrapping_rem(b) }
}

// ---------------- math ----------------

macro_rules! m1 {
    ($($name:ident => $e:expr),* $(,)?) => {$(
        pub extern "sysv64" fn $name(x: f64) -> f64 { let f: fn(f64) -> f64 = $e; f(x) }
    )*};
}
macro_rules! m1f {
    ($($name:ident => $e:expr),* $(,)?) => {$(
        pub extern "sysv64" fn $name(x: f32) -> f32 { let f: fn(f32) -> f32 = $e; f(x) }
    )*};
}
macro_rules! m2 {
    ($($name:ident => $e:expr),* $(,)?) => {$(
        pub extern "sysv64" fn $name(x: f64, y: f64) -> f64 { let f: fn(f64, f64) -> f64 = $e; f(x, y) }
    )*};
}
macro_rules! m2f {
    ($($name:ident => $e:expr),* $(,)?) => {$(
        pub extern "sysv64" fn $name(x: f32, y: f32) -> f32 { let f: fn(f32, f32) -> f32 = $e; f(x, y) }
    )*};
}

/// C round(): half away from zero (Rust's f64::round does the same).
fn rint_even(x: f64) -> f64 {
    x.round_ties_even()
}

m1! {
    s_sqrt => f64::sqrt, s_sin => f64::sin, s_cos => f64::cos, s_tan => f64::tan,
    s_asin => f64::asin, s_acos => f64::acos, s_atan => f64::atan,
    s_sinh => f64::sinh, s_cosh => f64::cosh, s_tanh => f64::tanh,
    s_asinh => f64::asinh, s_acosh => f64::acosh, s_atanh => f64::atanh,
    s_exp => f64::exp, s_exp2 => f64::exp2, s_expm1 => f64::exp_m1, s_exp10 => |x| 10f64.powf(x),
    s_log => f64::ln, s_log2 => f64::log2, s_log10 => f64::log10, s_log1p => f64::ln_1p,
    s_floor => f64::floor, s_ceil => f64::ceil, s_round => f64::round, s_trunc => f64::trunc,
    s_fabs => f64::abs, s_cbrt => f64::cbrt, s_rint => rint_even,
}
m1f! {
    s_sqrtf => f32::sqrt, s_sinf => f32::sin, s_cosf => f32::cos, s_tanf => f32::tan,
    s_atanf => f32::atan, s_expf => f32::exp, s_logf => f32::ln, s_log10f => f32::log10, s_log2f => f32::log2,
    s_floorf => f32::floor, s_ceilf => f32::ceil, s_roundf => f32::round, s_truncf => f32::trunc,
    s_fabsf => f32::abs, s_asinf => f32::asin, s_acosf => f32::acos, s_cbrtf => f32::cbrt,
}
m2! {
    s_pow => f64::powf, s_atan2 => f64::atan2, s_fmod => |a, b| a % b, s_hypot => f64::hypot,
    s_fmin => f64::min, s_fmax => f64::max, s_copysign => f64::copysign, s_fdim => |a, b| if a > b { a - b } else { 0.0 },
    s_remainder => |a, b| a - (a / b).round_ties_even() * b,
}
m2f! {
    s_powf => f32::powf, s_atan2f => f32::atan2, s_fmodf => |a, b| a % b, s_hypotf => f32::hypot,
    s_fminf => f32::min, s_fmaxf => f32::max,
}
pub extern "sysv64" fn s_lround(x: f64) -> i64 {
    x.round() as i64
}
pub extern "sysv64" fn s_lrint(x: f64) -> i64 {
    x.round_ties_even() as i64
}
pub extern "sysv64" fn s_ldexp(x: f64, e: i32) -> f64 {
    let mut v = x;
    let mut e = e;
    while e > 0 {
        let s = e.min(1000);
        v *= 2f64.powi(s);
        e -= s;
    }
    while e < 0 {
        let s = (-e).min(1000);
        v /= 2f64.powi(s);
        e += s;
    }
    v
}
pub extern "sysv64" fn s_frexp(x: f64, e: *mut i32) -> f64 {
    let mut ex = 0;
    let m = if x == 0.0 || !x.is_finite() {
        x
    } else {
        let bits = x.to_bits();
        let raw = ((bits >> 52) & 0x7FF) as i32;
        if raw == 0 {
            // subnormal
            let y = x * 2f64.powi(64);
            let r = ((y.to_bits() >> 52) & 0x7FF) as i32;
            ex = r - 1022 - 64;
            f64::from_bits((y.to_bits() & !(0x7FFu64 << 52)) | (1022u64 << 52))
        } else {
            ex = raw - 1022;
            f64::from_bits((bits & !(0x7FFu64 << 52)) | (1022u64 << 52))
        }
    };
    if !e.is_null() {
        // SAFETY: guest out-pointer.
        unsafe { *e = ex };
    }
    m
}
pub extern "sysv64" fn s_modf(x: f64, ip: *mut f64) -> f64 {
    let i = x.trunc();
    if !ip.is_null() {
        // SAFETY: guest out-pointer.
        unsafe { *ip = i };
    }
    if x.is_infinite() { 0.0f64.copysign(x) } else { x - i }
}
#[repr(C)]
pub struct SinCos {
    s: f64,
    c: f64,
}
/// `__sincos_stret`: clang folds sin(x)+cos(x) into this; returns {sin, cos} in xmm0/xmm1.
pub extern "sysv64" fn s_sincos_stret(x: f64) -> SinCos {
    let (s, c) = x.sin_cos();
    SinCos { s, c }
}
#[repr(C)]
pub struct SinCosF {
    s: f32,
    c: f32,
}
pub extern "sysv64" fn s_sincosf_stret(x: f32) -> SinCosF {
    let (s, c) = x.sin_cos();
    SinCosF { s, c }
}
pub extern "sysv64" fn s_nan(_tag: *const u8) -> f64 {
    f64::NAN
}

// ---------------- getopt ----------------

pub extern "sysv64" fn s_getopt(argc: i32, argv: *const *const u8, opts: *const u8) -> i32 {
    // SAFETY: guest argv/optstring per C contract.
    unsafe {
        let mut optstr = cstr(opts);
        if optstr.first().is_some_and(|&c| c == b'+' || c == b'-') {
            optstr = &optstr[1..];
        }
        let colon = optstr.first() == Some(&b':');
        let mut next = with(|s| s.getopt_next).unwrap_or(0);
        if OPTRESET.get() != 0 || OPTIND.get() == 0 {
            OPTRESET.set(0);
            if OPTIND.get() == 0 {
                OPTIND.set(1);
            }
            next = 0;
        }
        let save = |n: usize| {
            with(|s| s.getopt_next = n);
        };
        OPTARG.set(0);
        let ind = OPTIND.get();
        if ind >= argc || ind < 0 {
            save(0);
            return -1;
        }
        let arg = cstr(*argv.add(ind as usize));
        if next >= arg.len() {
            next = 0;
        }
        if next == 0 {
            if arg.len() < 2 || arg[0] != b'-' {
                return -1;
            }
            if arg == b"--" {
                OPTIND.set(ind + 1);
                return -1;
            }
            next = 1;
        }
        let c = arg[next];
        next += 1;
        let prog = PROGNAME.get() as *const u8;
        let pos = if c == b':' { None } else { optstr.iter().position(|&o| o == c) };
        let advance = |next: &mut usize| {
            if *next >= arg.len() {
                OPTIND.set(OPTIND.get() + 1);
                *next = 0;
            }
        };
        let Some(pos) = pos else {
            OPTOPT.set(c as i32);
            if OPTERR.get() != 0 && !colon {
                runtime_message_raw(&format!("{}: illegal option -- {}", cstring_lossy(prog), c as char));
            }
            advance(&mut next);
            save(next);
            return b'?' as i32;
        };
        if optstr.get(pos + 1) == Some(&b':') {
            if next < arg.len() {
                OPTARG.set((*argv.add(ind as usize)).add(next) as usize);
                OPTIND.set(ind + 1);
            } else if ind + 1 < argc {
                OPTARG.set(*argv.add(ind as usize + 1) as usize);
                OPTIND.set(ind + 2);
            } else {
                OPTOPT.set(c as i32);
                OPTIND.set(ind + 1);
                save(0);
                if colon {
                    return b':' as i32;
                }
                if OPTERR.get() != 0 {
                    runtime_message_raw(&format!(
                        "{}: option requires an argument -- {}",
                        cstring_lossy(prog),
                        c as char
                    ));
                }
                return b'?' as i32;
            }
            save(0);
            return c as i32;
        }
        advance(&mut next);
        save(next);
        c as i32
    }
}

/// stderr message without the Machdock prefix (program diagnostics).
fn runtime_message_raw(msg: &str) {
    super::stdio::file_write(super::STDERRP.get(), format!("{msg}\n").as_bytes());
}
