//! libSystem replacement: shims are `extern "sysv64"` functions called directly by
//! guest code. Global state lives in a per-run `State` behind a mutex; the guest is
//! single-threaded, so the lock is never contended (it only guards against
//! accidental re-entrancy turning into aliasing).

pub mod asm;
pub mod cxx;
pub mod sysext;
mod math;
mod crypt;
mod net;
mod vm;
pub use vm::touch as vm_touch;
pub mod darwin;
pub mod fmt;
pub mod misc;
pub mod stdio;
pub mod string;
pub mod table;

use std::cell::UnsafeCell;
use std::collections::HashMap;
use std::ffi::CString;
use std::sync::Mutex;
use std::sync::atomic::{AtomicPtr, Ordering};

/// A word of memory the guest may read/write directly (data symbols like errno,
/// `__stdoutp`, `optind`).
#[repr(transparent)]
pub struct GuestCell<T>(pub UnsafeCell<T>);
// SAFETY: only the (single) guest thread and the host thread *between* runs touch these.
unsafe impl<T> Sync for GuestCell<T> {}
impl<T: Copy> GuestCell<T> {
    pub const fn new(v: T) -> Self {
        Self(UnsafeCell::new(v))
    }
    pub fn get(&self) -> T {
        // SAFETY: plain load of a Copy value; see Sync impl.
        unsafe { std::ptr::read_volatile(self.0.get()) }
    }
    pub fn set(&self, v: T) {
        // SAFETY: see Sync impl.
        unsafe { std::ptr::write_volatile(self.0.get(), v) }
    }
    pub fn addr(&self) -> usize {
        self.0.get() as usize
    }
}

pub static ERRNO: GuestCell<i32> = GuestCell::new(0);
pub static STDINP: GuestCell<usize> = GuestCell::new(0);
pub static STDOUTP: GuestCell<usize> = GuestCell::new(0);
pub static STDERRP: GuestCell<usize> = GuestCell::new(0);
pub static STACK_CHK_GUARD: GuestCell<u64> = GuestCell::new(0);

pub fn set_errno(e: i32) {
    ERRNO.set(e);
}

pub struct State {
    pub fds: HashMap<i32, stdio::Fd>,
    pub files: HashMap<usize, Box<stdio::FileObj>>,
    pub atexit: Vec<(usize, usize, bool)>,
    pub terminators: Vec<usize>,
    pub env: Vec<CString>,
    pub env_ptrs: Vec<usize>,
    /// Strings that must stay alive for the guest (old env entries, strerror, ...).
    pub keep: Vec<CString>,
    pub strtok_save: usize,
    pub start: std::time::Instant,
    pub progname: CString,
    pub exec_path: CString,
    pub argc: i32,
    pub argv: usize,
    pub tm_buf: Box<[u8; 64]>,
    pub str_buf: Box<[u8; 256]>,
    pub getopt_next: usize,
}

static STATE: AtomicPtr<Mutex<State>> = AtomicPtr::new(std::ptr::null_mut());

/// Run `f` with the current run's state (None if no guest is running).
pub fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    let p = STATE.load(Ordering::Acquire);
    if p.is_null() {
        return None;
    }
    // SAFETY: the pointer is a leaked Box that is only freed in `teardown` after the
    // guest thread has exited.
    let m = unsafe { &*p };
    let mut g = m.lock().unwrap_or_else(|e| e.into_inner());
    Some(f(&mut g))
}

/// Like `with`, but never blocks (used from the crash handler).
pub fn try_with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    let p = STATE.load(Ordering::Acquire);
    if p.is_null() {
        return None;
    }
    // SAFETY: as in `with`.
    let m = unsafe { &*p };
    match m.try_lock() {
        Ok(mut g) => Some(f(&mut g)),
        Err(std::sync::TryLockError::Poisoned(e)) => Some(f(&mut e.into_inner())),
        Err(_) => None,
    }
}

/// Initialise per-run state. `argv`/`argc` point at the arrays the guest receives.
pub fn init(exec_path: &str, env: Vec<CString>) {
    let progname = exec_path.rsplit(['/', '\\']).next().unwrap_or("a.out").to_string();
    let mut st = State {
        fds: HashMap::new(),
        files: HashMap::new(),
        atexit: Vec::new(),
        terminators: Vec::new(),
        env,
        env_ptrs: Vec::new(),
        keep: Vec::new(),
        strtok_save: 0,
        start: std::time::Instant::now(),
        progname: CString::new(progname).unwrap_or_default(),
        exec_path: CString::new(exec_path.replace('\0', "")).unwrap_or_default(),
        argc: 0,
        argv: 0,
        tm_buf: Box::new([0; 64]),
        str_buf: Box::new([0; 256]),
        getopt_next: 0,
    };
    st.rebuild_env();
    stdio::init_std(&mut st);
    ERRNO.set(0);
    misc::reset_globals();
    string::init_rune_locale();
    STACK_CHK_GUARD.set(misc::random_u64() & !0xFF); // low byte 0 like Darwin (stops string overreads)
    let old = STATE.swap(Box::into_raw(Box::new(Mutex::new(st))), Ordering::AcqRel);
    if !old.is_null() {
        // SAFETY: a previous run's state that was never torn down; no guest is running.
        drop(unsafe { Box::from_raw(old) });
    }
}

/// Flush everything and drop the state (host side, after the guest thread exited).
pub fn teardown() {
    stdio::flush_all();
    let p = STATE.swap(std::ptr::null_mut(), Ordering::AcqRel);
    if p.is_null() {
        return;
    }
    // SAFETY: we own the leaked box again. If the guest died while holding the lock the
    // mutex can't be dropped safely (an SRW lock owned by a dead thread); leak it then.
    let m = unsafe { &*p };
    if m.try_lock().is_ok() {
        drop(unsafe { Box::from_raw(p) });
    }
    STDINP.set(0);
    STDOUTP.set(0);
    STDERRP.set(0);
}

impl State {
    pub fn rebuild_env(&mut self) {
        self.env_ptrs = self.env.iter().map(|c| c.as_ptr() as usize).collect();
        self.env_ptrs.push(0);
    }
}

// ---- small raw-pointer helpers (guest memory) ----

/// SAFETY: `p` must be a valid NUL-terminated string (guest contract).
pub unsafe fn cstr<'a>(p: *const u8) -> &'a [u8] {
    if p.is_null() {
        return &[];
    }
    let mut n = 0usize;
    while *p.add(n) != 0 {
        n += 1;
    }
    std::slice::from_raw_parts(p, n)
}

/// strnlen-style bounded string read.
/// SAFETY: `p` must be readable up to the first NUL or `max` bytes.
pub unsafe fn cstr_n<'a>(p: *const u8, max: usize) -> &'a [u8] {
    if p.is_null() {
        return &[];
    }
    let mut n = 0usize;
    while n < max && *p.add(n) != 0 {
        n += 1;
    }
    std::slice::from_raw_parts(p, n)
}

/// SAFETY: see `cstr`.
pub unsafe fn cstring_lossy(p: *const u8) -> String {
    String::from_utf8_lossy(cstr(p)).into_owned()
}

/// Translate a macOS path to something meaningful on Windows.
pub fn map_path(p: &str) -> String {
    if p == "/dev/null" {
        return "NUL".into();
    }
    if let Some(rest) = p.strip_prefix("/tmp/").or_else(|| p.strip_prefix("/private/tmp/")) {
        return std::env::temp_dir().join(rest).to_string_lossy().into_owned();
    }
    if p == "/tmp" || p == "/private/tmp" {
        return std::env::temp_dir().to_string_lossy().into_owned();
    }
    // `/C:/…` is a Windows path seen by Foundation; an absolute path glued onto another
    // directory (`/C:/work/D:/file`) means the last drive.
    let b = p.as_bytes();
    let drive = |i: usize| {
        b[i] == b'/' && b.get(i + 1).is_some_and(u8::is_ascii_alphabetic) && b.get(i + 2) == Some(&b':') && matches!(b.get(i + 3), None | Some(b'/' | b'\\'))
    };
    if let Some(i) = (0..b.len()).rev().find(|&i| drive(i)) {
        let q = &p[i + 1..];
        return if q.len() == 2 { format!("{q}/") } else { q.to_string() };
    }
    p.to_string()
}

pub fn errno_from_io(e: &std::io::Error) -> i32 {
    use std::io::ErrorKind::*;
    match e.kind() {
        NotFound => 2,
        PermissionDenied => 13,
        AlreadyExists => 17,
        InvalidInput => 22,
        IsADirectory => 21,
        NotADirectory => 20,
        DirectoryNotEmpty => 66,
        OutOfMemory => 12,
        StorageFull => 28,
        BrokenPipe => 32,
        Interrupted => 4,
        _ => 5,
    }
}
