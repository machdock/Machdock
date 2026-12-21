//! More of libSystem: directories and file metadata, thread-local variables, memory maps,
//! sysctl and Mach statistics (answered with the figures of this PC), unwind tables.

use super::misc::{s_free, s_malloc};
use super::stdio::Fd;
use super::{State, cstring_lossy, errno_from_io, map_path, set_errno, with};
use crate::macrt::images;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const ENOENT: i32 = 2;
const EBADF: i32 = 9;
const EINVAL: i32 = 22;
const ENOTSUP: i32 = 45;

pub(super) fn fail(e: i32) -> i32 {
    set_errno(e);
    -1
}
fn io(r: std::io::Result<()>) -> i32 {
    match r {
        Ok(()) => 0,
        Err(e) => fail(errno_from_io(&e)),
    }
}
fn path_at(p: *const u8) -> String {
    // SAFETY: C string of the guest.
    map_path(&unsafe { cstring_lossy(p) })
}

// ---------------------------------------------------------------- directories

struct Dir {
    names: Vec<(String, bool)>,
    at: usize,
    entry: Box<[u8; 1048]>,
}
extern "sysv64" fn opendir(p: *const u8) -> usize {
    let p = path_at(p);
    let rd = match std::fs::read_dir(&p) {
        Ok(r) => r,
        Err(e) => {
            set_errno(errno_from_io(&e));
            return 0;
        }
    };
    let mut names = vec![(".".to_string(), true), ("..".to_string(), true)];
    names.extend(rd.flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), e.path().is_dir())));
    Box::into_raw(Box::new(Dir { names, at: 0, entry: Box::new([0; 1048]) })) as usize
}
extern "sysv64" fn readdir(d: usize) -> usize {
    if d == 0 {
        return 0;
    }
    // SAFETY: a pointer handed out by opendir and not closed yet.
    let d = unsafe { &mut *(d as *mut Dir) };
    let Some((n, dir)) = d.names.get(d.at) else { return 0 };
    d.at += 1;
    let b = &mut d.entry;
    b.fill(0);
    let name = &n.as_bytes()[..n.len().min(1023)];
    b[0..8].copy_from_slice(&(d.at as u64 + 1).to_le_bytes());
    b[16..18].copy_from_slice(&1048u16.to_le_bytes());
    b[18..20].copy_from_slice(&(name.len() as u16).to_le_bytes());
    b[20] = if *dir { 4 } else { 8 };
    b[21..21 + name.len()].copy_from_slice(name);
    b.as_ptr() as usize
}
extern "sysv64" fn rewinddir(d: usize) {
    if d != 0 {
        // SAFETY: as in readdir.
        unsafe { (*(d as *mut Dir)).at = 0 };
    }
}
extern "sysv64" fn closedir(d: usize) -> i32 {
    if d == 0 {
        return fail(EBADF);
    }
    // SAFETY: allocated by opendir.
    drop(unsafe { Box::from_raw(d as *mut Dir) });
    0
}
extern "sysv64" fn fdopendir(_fd: i32) -> usize {
    set_errno(ENOTSUP);
    0
}

// ---------------------------------------------------------------- files

fn file<R>(fd: i32, f: impl FnOnce(&mut std::fs::File) -> std::io::Result<R>) -> Result<R, i32> {
    with(|s: &mut State| match s.fds.get_mut(&fd) {
        Some(Fd::File(x)) => f(x).map_err(|e| errno_from_io(&e)),
        _ => Err(EBADF),
    })
    .unwrap_or(Err(EBADF))
}
fn done(r: Result<(), i32>) -> i32 {
    r.map_or_else(fail, |_| 0)
}
extern "sysv64" fn fstat(fd: i32, out: *mut u8) -> i32 {
    if (0..=2).contains(&fd) {
        // SAFETY: `struct stat` of the guest: a character device.
        unsafe {
            std::ptr::write_bytes(out, 0, 144);
            *(out.add(4) as *mut u16) = 0o020620;
        }
        return 0;
    }
    match file(fd, |f| f.metadata()) {
        Ok(m) => {
            super::stdio::write_stat(&m, out);
            0
        }
        Err(e) => fail(e),
    }
}
extern "sysv64" fn ftruncate(fd: i32, n: i64) -> i32 {
    done(file(fd, |f| f.set_len(n as u64)))
}
extern "sysv64" fn truncate(p: *const u8, n: i64) -> i32 {
    io(std::fs::OpenOptions::new().write(true).open(path_at(p)).and_then(|f| f.set_len(n as u64)))
}
extern "sysv64" fn fsync(fd: i32) -> i32 {
    let _ = file(fd, |f| f.sync_all());
    0
}
pub(super) extern "sysv64" fn pread(fd: i32, p: *mut u8, n: usize, at: i64) -> isize {
    use std::os::windows::fs::FileExt;
    use std::io::{Seek, SeekFrom};
    // SAFETY: the guest's buffer holds `n` bytes.
    let b = unsafe { std::slice::from_raw_parts_mut(p, n) };
    file(fd, |f| {
        let old = f.stream_position()?;
        let r = f.seek_read(b, at as u64);
        f.seek(SeekFrom::Start(old))?;
        r
    })
    .map_or_else(|e| fail(e) as isize, |n| n as isize)
}
extern "sysv64" fn pwrite(fd: i32, p: *const u8, n: usize, at: i64) -> isize {
    use std::os::windows::fs::FileExt;
    use std::io::{Seek, SeekFrom};
    // SAFETY: the guest's buffer holds `n` bytes.
    let b = unsafe { std::slice::from_raw_parts(p, n) };
    file(fd, |f| {
        let old = f.stream_position()?;
        let r = f.seek_write(b, at as u64);
        f.seek(SeekFrom::Start(old))?;
        r
    })
    .map_or_else(|e| fail(e) as isize, |n| n as isize)
}
pub extern "sysv64" fn fcntl(fd: i32, cmd: i32, arg: usize) -> i32 {
    if super::net::is(fd) {
        return super::net::fcntl(fd, cmd, arg);
    }
    match cmd {
        3 => 2, // F_GETFL: read and write
        51 => fsync(fd),
        50 => fail(ENOTSUP),
        0 | 67 => match file(fd, |f| f.try_clone()) {
            Ok(f) => with(|s| {
                let n = (3..).find(|n| !s.fds.contains_key(n)).unwrap_or(-1);
                s.fds.insert(n, Fd::File(f));
                n
            })
            .unwrap_or(-1),
            Err(e) => fail(e),
        },
        _ => 0,
    }
}
extern "sysv64" fn readlink(p: *const u8, out: *mut u8, n: usize) -> isize {
    match std::fs::read_link(path_at(p)) {
        Ok(t) => {
            let t = t.to_string_lossy().replace('\\', "/");
            let n = n.min(t.len());
            // SAFETY: the buffer holds `n` bytes.
            unsafe { std::ptr::copy_nonoverlapping(t.as_ptr(), out, n) };
            n as isize
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => fail(ENOENT) as isize,
        Err(_) => fail(EINVAL) as isize, // not a link
    }
}
extern "sysv64" fn symlink(_a: *const u8, _b: *const u8) -> i32 {
    fail(1) // needs special rights on Windows
}
extern "sysv64" fn link(a: *const u8, b: *const u8) -> i32 {
    io(std::fs::hard_link(path_at(a), path_at(b)))
}
extern "sysv64" fn realpath(p: *const u8, out: *mut u8) -> *mut u8 {
    let full = match std::fs::canonicalize(path_at(p)) {
        Ok(f) => f.to_string_lossy().trim_start_matches(r"\\?\").replace('\\', "/"),
        Err(e) => {
            set_errno(errno_from_io(&e));
            return std::ptr::null_mut();
        }
    };
    let full = format!("/{full}\0");
    let out = if out.is_null() { s_malloc(full.len().max(1024)) } else { out };
    if !out.is_null() && full.len() <= 1024 {
        // SAFETY: PATH_MAX (1024) bytes.
        unsafe { std::ptr::copy_nonoverlapping(full.as_ptr(), out, full.len()) };
    }
    out
}
extern "sysv64" fn rmdir(p: *const u8) -> i32 {
    io(std::fs::remove_dir(path_at(p)))
}
extern "sysv64" fn unsupported() -> i32 {
    fail(ENOTSUP)
}
extern "sysv64" fn zero() -> usize {
    0
}
fn random_name(t: *mut u8, make: impl Fn(&str) -> std::io::Result<()>) -> bool {
    // SAFETY: writable template of the guest that ends with "XXXXXX".
    let mut s = unsafe { cstring_lossy(t) };
    let n = s.len() - s.trim_end_matches('X').len();
    let start = s.len() - n;
    for _ in 0..100 {
        let mut r = [0u8; 32];
        if n == 0 || getrandom::fill(&mut r).is_err() {
            break;
        }
        let part: String = (0..n).map(|i| (b'a' + r[i % 32] % 26) as char).collect();
        s.replace_range(start.., &part);
        if make(&map_path(&s)).is_ok() {
            // SAFETY: same length as the template.
            unsafe { std::ptr::copy_nonoverlapping(s.as_ptr(), t, s.len()) };
            return true;
        }
    }
    set_errno(EINVAL);
    false
}
extern "sysv64" fn mkdtemp(t: *mut u8) -> *mut u8 {
    if random_name(t, |p| std::fs::create_dir(p)) { t } else { std::ptr::null_mut() }
}
extern "sysv64" fn mkstemp(t: *mut u8) -> i32 {
    if !random_name(t, |p| std::fs::OpenOptions::new().write(true).create_new(true).open(p).map(|_| ())) {
        return -1;
    }
    super::stdio::s_open(t, 2, 0o600)
}
/// (total, free) bytes of the drive a path is on.
fn disk(p: &str) -> Option<(u64, u64)> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let full = std::path::absolute(p).ok()?;
    let root = full.ancestors().last()?.to_string_lossy().encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: zero-terminated path and two live out-pointers.
    (unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut free, &mut total, std::ptr::null_mut()) } != 0).then_some((total, free))
}
extern "sysv64" fn statfs(p: *const u8, out: *mut u8) -> i32 {
    let Some((t, f)) = disk(&path_at(p)) else { return fail(ENOENT) };
    // SAFETY: `struct statfs` (2168 bytes) of the guest.
    unsafe {
        std::ptr::write_bytes(out, 0, 2168);
        *(out as *mut [u32; 2]) = [4096, 1 << 20];
        *(out.add(8) as *mut [u64; 3]) = [t / 4096, f / 4096, f / 4096];
        std::ptr::copy_nonoverlapping(b"apfs".as_ptr(), out.add(72), 4);
        *out.add(88) = b'/';
        std::ptr::copy_nonoverlapping(b"/dev/disk1s1".as_ptr(), out.add(1112), 12);
    }
    0
}
extern "sysv64" fn statvfs(p: *const u8, out: *mut u8) -> i32 {
    let Some((t, f)) = disk(&path_at(p)) else { return fail(ENOENT) };
    // SAFETY: `struct statvfs` (64 bytes) of the guest.
    unsafe {
        std::ptr::write_bytes(out, 0, 64);
        *(out as *mut [u64; 2]) = [4096, 65536];
        *(out.add(16) as *mut [u32; 3]) = [(t / 65536) as u32, (f / 65536) as u32, (f / 65536) as u32];
    }
    0
}

// ---------------------------------------------------------------- memory maps

use super::vm::{getentropy, mmap, mprotect, munmap, vm_allocate, vm_deallocate, vm_protect, vm_region};

// ---------------------------------------------------------------- thread-local variables

/// Start and size of the initial values, and size with the zeroed part, per image.
static TEMPLATES: Mutex<Vec<(usize, usize, usize)>> = Mutex::new(Vec::new());
pub fn reset() {
    super::net::reset();
    super::vm::reset();
    TEMPLATES.lock().unwrap_or_else(|e| e.into_inner()).clear();
}
/// Prepares the variable descriptors `[start, start+size)` of an image. SAFETY: writable, in the image.
pub unsafe fn register_tlv(start: usize, size: usize, template: (usize, usize, usize)) {
    let mut t = TEMPLATES.lock().unwrap_or_else(|e| e.into_inner());
    t.push(template);
    for d in 0..size / 24 {
        let p = (start + d * 24) as *mut usize;
        *p = crate::macrt::arm::sig::note(file!(), stringify!(tlv_get), tlv_get as *const () as usize);
        *p.add(1) = t.len();
    }
}
#[derive(Default)]
struct Locals {
    blocks: HashMap<usize, Vec<u128>>,
    atexit: Vec<(usize, usize)>,
}
impl Drop for Locals {
    fn drop(&mut self) {
        while let Some((f, o)) = self.atexit.pop() {
            // SAFETY: destructor registered by the guest with `_tlv_atexit`.
            unsafe { std::mem::transmute::<usize, extern "sysv64" fn(usize)>(f)(o) };
        }
    }
}
thread_local! {
    static LOCALS: RefCell<Locals> = RefCell::new(Locals::default());
}
extern "sysv64" fn tlv_addr(d: *const usize) -> usize {
    // SAFETY: descriptor {thunk, key, offset} prepared by `register_tlv`.
    let (key, off) = unsafe { (*d.add(1), *d.add(2)) };
    LOCALS.with_borrow_mut(|l| {
        let b = l.blocks.entry(key).or_insert_with(|| {
            let (src, n, total) = TEMPLATES.lock().unwrap_or_else(|e| e.into_inner()).get(key.wrapping_sub(1)).copied().unwrap_or_default();
            let mut v = vec![0u128; total.div_ceil(16) + 1];
            // SAFETY: the template lies in the mapped image; the block is at least as large.
            unsafe { std::ptr::copy_nonoverlapping(src as *const u8, v.as_mut_ptr() as *mut u8, n) };
            v
        });
        b.as_ptr() as usize + off
    })
}
/// Thunk of the descriptors: only rax (and rdi) may change.
#[unsafe(naked)]
pub unsafe extern "sysv64" fn tlv_get() {
    core::arch::naked_asm!(
        "push rbp",
        "mov rbp, rsp",
        "and rsp, -16",
        "sub rsp, 336",
        "mov [rsp], rsi",
        "mov [rsp+8], rdx",
        "mov [rsp+16], rcx",
        "mov [rsp+24], r8",
        "mov [rsp+32], r9",
        "mov [rsp+40], r10",
        "mov [rsp+48], r11",
        "mov [rsp+56], rdi",
        "movaps [rsp+64], xmm0",
        "movaps [rsp+80], xmm1",
        "movaps [rsp+96], xmm2",
        "movaps [rsp+112], xmm3",
        "movaps [rsp+128], xmm4",
        "movaps [rsp+144], xmm5",
        "movaps [rsp+160], xmm6",
        "movaps [rsp+176], xmm7",
        "movaps [rsp+192], xmm8",
        "movaps [rsp+208], xmm9",
        "movaps [rsp+224], xmm10",
        "movaps [rsp+240], xmm11",
        "movaps [rsp+256], xmm12",
        "movaps [rsp+272], xmm13",
        "movaps [rsp+288], xmm14",
        "movaps [rsp+304], xmm15",
        "call {f}",
        "mov rsi, [rsp]",
        "mov rdx, [rsp+8]",
        "mov rcx, [rsp+16]",
        "mov r8, [rsp+24]",
        "mov r9, [rsp+32]",
        "mov r10, [rsp+40]",
        "mov r11, [rsp+48]",
        "mov rdi, [rsp+56]",
        "movaps xmm0, [rsp+64]",
        "movaps xmm1, [rsp+80]",
        "movaps xmm2, [rsp+96]",
        "movaps xmm3, [rsp+112]",
        "movaps xmm4, [rsp+128]",
        "movaps xmm5, [rsp+144]",
        "movaps xmm6, [rsp+160]",
        "movaps xmm7, [rsp+176]",
        "movaps xmm8, [rsp+192]",
        "movaps xmm9, [rsp+208]",
        "movaps xmm10, [rsp+224]",
        "movaps xmm11, [rsp+240]",
        "movaps xmm12, [rsp+256]",
        "movaps xmm13, [rsp+272]",
        "movaps xmm14, [rsp+288]",
        "movaps xmm15, [rsp+304]",
        "leave",
        "ret",
        f = sym tlv_addr,
    )
}
extern "sysv64" fn tlv_atexit(f: usize, o: usize) {
    LOCALS.with_borrow_mut(|l| l.atexit.push((f, o)));
}

// ---------------------------------------------------------------- __ulock

static WAITERS: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());
/// Waits while `*addr` is `value`; spurious returns are allowed.
extern "sysv64" fn ulock_wait(op: u32, addr: usize, value: u64, us: u32) -> i32 {
    let same = || {
        // SAFETY: lock word of the guest, 4 or 8 bytes (UL_COMPARE_AND_WAIT64).
        unsafe {
            if op & 0xFF == 5 { (*(addr as *const std::sync::atomic::AtomicU64)).load(std::sync::atomic::Ordering::SeqCst) == value }
            else { (*(addr as *const std::sync::atomic::AtomicU32)).load(std::sync::atomic::Ordering::SeqCst) == value as u32 }
        }
    };
    let g = WAITERS.0.lock().unwrap_or_else(|e| e.into_inner());
    if same() {
        let t = if us == 0 { Duration::from_millis(50) } else { Duration::from_micros(us as u64).min(Duration::from_millis(50)) };
        let _ = WAITERS.1.wait_timeout(g, t);
    }
    0
}
extern "sysv64" fn ulock_wake(_op: u32, _addr: usize, _v: u64) -> i32 {
    *WAITERS.0.lock().unwrap_or_else(|e| e.into_inner()) += 1;
    WAITERS.1.notify_all();
    0
}

// ---------------------------------------------------------------- dyld

/// `_dyld_find_unwind_sections`: where the unwinder finds the tables for a code address.
extern "sysv64" fn find_unwind(addr: usize, out: *mut usize) -> u32 {
    let r = images::images(|l| {
        let i = l.iter().find(|i| addr >= i.base && addr < i.base + i.size)?;
        let sec = |n: &str| i.sections.iter().find(|s| s.segname == "__TEXT" && s.sectname == n).map_or((0, 0), |s| (s.addr.wrapping_add(i.slide) as usize, s.size as usize));
        let (d, dn) = sec("__eh_frame");
        let (c, cn) = sec("__unwind_info");
        Some([i.base, d, dn, c, cn])
    });
    let Some(v) = r else { return 0 };
    // SAFETY: `struct dyld_unwind_sections` of the unwinder.
    unsafe { *(out as *mut [usize; 5]) = v };
    1
}
extern "sysv64" fn dlopen(p: *const u8, _mode: i32) -> usize {
    if p.is_null() {
        return usize::MAX - 1;
    }
    // SAFETY: C string.
    let p = unsafe { cstring_lossy(p) };
    let file = p.rsplit('/').next().unwrap_or(&p).to_string();
    let loaded = images::images(|l| l.iter().any(|i| i.path.to_string_lossy().ends_with(&file)));
    if loaded || p.starts_with("/usr/lib/") || p.starts_with("/System/") { usize::MAX - 1 } else { 0 }
}
extern "sysv64" fn dlerror() -> usize {
    c"not available in Machdock".as_ptr() as usize
}

// ---------------------------------------------------------------- sysctl

fn cpu_name() -> String {
    use std::arch::x86_64::__cpuid;
    let mut b = Vec::new();
    for i in 0..3 {
        let r = __cpuid(0x8000_0002 + i);
        for x in [r.eax, r.ebx, r.ecx, r.edx] {
            b.extend_from_slice(&x.to_le_bytes());
        }
    }
    String::from_utf8_lossy(&b).trim_matches(['\0', ' ']).to_string()
}
fn memory() -> (u64, u64) {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: fills the structure whose size is set.
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        GlobalMemoryStatusEx(&mut m);
        (m.ullTotalPhys, m.ullAvailPhys)
    }
}
fn cpus() -> u32 {
    std::thread::available_parallelism().map_or(1, |n| n.get() as u32)
}
fn value(name: &str) -> Option<Vec<u8>> {
    let s = |t: &str| Some([t.as_bytes(), &[0]].concat());
    let i = |v: u32| Some(v.to_le_bytes().to_vec());
    let l = |v: u64| Some(v.to_le_bytes().to_vec());
    let (a, b, c) = crate::macrt::objc::found2::os_version();
    match name {
        "hw.model" => s("iMac20,1"),
        "hw.machine" => s("x86_64"),
        "hw.ncpu" | "hw.logicalcpu" | "hw.logicalcpu_max" | "hw.activecpu" | "hw.availcpu" | "machdep.cpu.thread_count" => i(cpus()),
        "hw.physicalcpu" | "hw.physicalcpu_max" | "machdep.cpu.core_count" => i((cpus() / 2).max(1)),
        "hw.packages" | "hw.nperflevels" | "hw.optional.x86_64" | "hw.optional.avx1_0" | "hw.optional.sse4_2" => i(1),
        "hw.memsize" => l(memory().0),
        "hw.physmem" | "hw.usermem" => i(memory().0.min(u32::MAX as u64) as u32),
        "hw.pagesize" | "vm.pagesize" => l(super::misc::s_getpagesize() as _),
        "hw.cachelinesize" => l(64),
        "hw.cputype" => i(7),
        "hw.cpufrequency" | "hw.cpufrequency_max" => l(3_000_000_000),
        "sysctl.proc_translated" | "kern.hv_vmm_present" | "kern.safeboot" => i(0),
        "machdep.cpu.brand_string" => s(&cpu_name()),
        "kern.ostype" => s("Darwin"),
        "kern.osrelease" => s(&format!("{}.0.0", if a == 10 { b + 4 } else { a + 9 })),
        "kern.osproductversion" => s(&format!("{a}.{b}.{c}")),
        "kern.osversion" => s("23A344"),
        "kern.version" => s("Darwin Kernel Version (Machdock)"),
        "kern.hostname" => s(&std::env::var("COMPUTERNAME").unwrap_or_else(|_| "PC".into())),
        "kern.boottime" => {
            // SAFETY: plain call.
            let up = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() };
            let t = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().saturating_sub(Duration::from_millis(up));
            Some([t.as_secs().to_le_bytes(), (t.subsec_micros() as u64).to_le_bytes()].concat())
        }
        "vm.swapusage" => Some([0u64.to_le_bytes(), 0u64.to_le_bytes(), 0u64.to_le_bytes(), 4096u64.to_le_bytes()].concat()),
        "kern.argmax" => i(1 << 20),
        "kern.maxfiles" | "kern.maxfilesperproc" => i(10240),
        "vm.loadavg" => Some(vec![0; 24]),
        _ => None,
    }
}
/// SAFETY: sysctl's buffer rules: `out` holds `*len` bytes, or is null to ask for the size.
unsafe fn give(v: &[u8], out: *mut u8, len: *mut usize) -> i32 {
    if len.is_null() {
        return 0;
    }
    if !out.is_null() {
        let n = v.len().min(*len);
        std::ptr::copy_nonoverlapping(v.as_ptr(), out, n);
        if n < v.len() {
            *len = n;
            return fail(12);
        }
    }
    *len = v.len();
    0
}
extern "sysv64" fn sysctlbyname(name: *const u8, out: *mut u8, len: *mut usize, _new: usize, _n: usize) -> i32 {
    // SAFETY: C string and sysctl buffers of the guest.
    unsafe {
        match value(&cstring_lossy(name)) {
            Some(v) => give(&v, out, len),
            None => fail(ENOENT),
        }
    }
}
/// Numbers for names without a fixed one (`sysctlnametomib`).
static MIBS: Mutex<Vec<String>> = Mutex::new(Vec::new());
extern "sysv64" fn sysctl(mib: *const i32, n: u32, out: *mut u8, len: *mut usize, _new: usize, _newlen: usize) -> i32 {
    // SAFETY: `n` numbers and the buffers of the guest.
    unsafe {
        let m = std::slice::from_raw_parts(mib, n as usize);
        let name = match *m {
            [6, 1, ..] => "hw.machine".into(),
            [6, 2, ..] => "hw.model".into(),
            [6, 3, ..] => "hw.ncpu".into(),
            [6, 5, ..] => "hw.physmem".into(),
            [6, 6, ..] => "hw.usermem".into(),
            [6, 24, ..] => "hw.memsize".into(),
            [6, 25, ..] => "hw.availcpu".into(),
            [6, 7, ..] => return give(&4096u32.to_le_bytes(), out, len),
            [1, 1, ..] => "kern.ostype".into(),
            [1, 2, ..] => "kern.osrelease".into(),
            [1, 4, ..] => "kern.version".into(),
            [1, 10, ..] => "kern.hostname".into(),
            [1, 21, ..] => "kern.boottime".into(),
            [1, 65, ..] => "kern.osversion".into(),
            [2, 2, ..] => "vm.loadavg".into(),
            [2, 5, ..] => "vm.swapusage".into(),
            // one process, without details (asked for by crash reporters)
            [1, 14, 1, ..] => return give(&[0; 648], out, len),
            [1, 14, ..] | [4, ..] => return give(&[], out, len),
            [99, i, ..] => MIBS.lock().unwrap_or_else(|e| e.into_inner()).get(i as usize).cloned().unwrap_or_default(),
            _ => String::new(),
        };
        match value(&name) {
            Some(v) => give(&v, out, len),
            None => fail(ENOENT),
        }
    }
}
extern "sysv64" fn sysctlnametomib(name: *const u8, mib: *mut i32, n: *mut usize) -> i32 {
    // SAFETY: C string; at least two numbers fit.
    unsafe {
        let name = cstring_lossy(name);
        if value(&name).is_none() {
            return fail(ENOENT);
        }
        let mut l = MIBS.lock().unwrap_or_else(|e| e.into_inner());
        let i = l.iter().position(|x| *x == name).unwrap_or_else(|| {
            l.push(name);
            l.len() - 1
        });
        *mib = 99;
        *mib.add(1) = i as i32;
        *n = 2;
    }
    0
}

// ---------------------------------------------------------------- Mach statistics

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQuerySystemInformation(class: u32, out: *mut u8, len: u32, ret: *mut u32) -> i32;
}
/// (user, system, idle) time of every processor in hundredths of a second.
fn loads() -> Vec<[u32; 4]> {
    let mut b = vec![[0i64; 6]; 256];
    let mut n = 0;
    // SAFETY: buffer of SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION (48 bytes each).
    if unsafe { NtQuerySystemInformation(8, b.as_mut_ptr() as *mut u8, (b.len() * 48) as u32, &mut n) } < 0 {
        return vec![[0, 0, 100, 0]];
    }
    b.truncate(n as usize / 48);
    b.iter().map(|[idle, kernel, user, ..]| [(user / 100_000) as u32, ((kernel - idle) / 100_000) as u32, (idle / 100_000) as u32, 0]).collect()
}
/// SAFETY: `out` holds `*n` integers of 4 bytes.
unsafe fn ints(v: &[u32], out: *mut u32, n: *mut u32) -> i32 {
    let k = v.len().min(*n as usize);
    std::ptr::copy_nonoverlapping(v.as_ptr(), out, k);
    *n = k as u32;
    0
}
extern "sysv64" fn host_statistics(_h: u32, flavor: i32, out: *mut u32, n: *mut u32) -> i32 {
    // SAFETY: out-buffers of the guest.
    unsafe {
        match flavor {
            3 => {
                let sum = loads().iter().fold([0u32; 4], |a, b| std::array::from_fn(|i| a[i].wrapping_add(b[i])));
                ints(&sum, out, n)
            }
            2 | 4 => {
                let (total, free) = memory();
                let (total, free) = ((total / 4096) as u32, (free / 4096) as u32);
                let used = total - free.min(total);
                let mut v = [0u32; 38];
                v[0] = free / 4;
                v[1] = used / 4 * 3;
                v[2] = free - free / 4;
                v[3] = used / 4;
                v[34] = free / 2; // external pages: cached files
                v[35] = used / 4 * 3; // internal pages: memory of programs
                ints(&v, out, n)
            }
            _ => 4, // KERN_INVALID_ARGUMENT
        }
    }
}
extern "sysv64" fn host_processor_info(_h: u32, flavor: i32, cpus: *mut u32, info: *mut usize, n: *mut u32) -> i32 {
    if flavor != 2 {
        return 4;
    }
    let l = loads();
    let mut p = 0usize;
    vm_allocate(0, &mut p, l.len() * 16, 1);
    // SAFETY: fresh memory; out-pointers of the guest, who frees it with vm_deallocate.
    unsafe {
        std::ptr::copy_nonoverlapping(l.as_ptr() as *const u8, p as *mut u8, l.len() * 16);
        *cpus = l.len() as u32;
        *info = p;
        *n = l.len() as u32 * 4;
    }
    0
}
extern "sysv64" fn host_info(_h: u32, _flavor: i32, out: *mut u32, n: *mut u32) -> i32 {
    let m = memory().0;
    let c = cpus();
    // SAFETY: out-buffers of the guest (`struct host_basic_info`).
    unsafe { ints(&[c, c, m.min(u32::MAX as u64) as u32, 7, 8, 1, (c / 2).max(1), (c / 2).max(1), c, c, m as u32, (m >> 32) as u32], out, n) }
}
extern "sysv64" fn host_page_size(_h: u32, out: *mut usize) -> i32 {
    // SAFETY: out-pointer of the guest.
    unsafe { *out = 4096 };
    0
}
extern "sysv64" fn task_info(_t: u32, _flavor: i32, out: *mut u32, n: *mut u32) -> i32 {
    // SAFETY: the guest's buffer holds `*n` integers.
    unsafe { std::ptr::write_bytes(out, 0, *n as usize) };
    0
}
extern "sysv64" fn host_self() -> u32 {
    0x1003
}
extern "sysv64" fn getloadavg(out: *mut f64, n: i32) -> i32 {
    // SAFETY: the guest's array of `n` numbers.
    unsafe { std::ptr::write_bytes(out, 0, n.clamp(0, 3) as usize) };
    n.clamp(0, 3)
}
extern "sysv64" fn getrlimit(_r: i32, out: *mut [u64; 2]) -> i32 {
    // SAFETY: `struct rlimit` of the guest.
    unsafe { *out = [10240, i64::MAX as u64] };
    0
}
extern "sysv64" fn kill(pid: i32, sig: i32) -> i32 {
    if pid == std::process::id() as i32 {
        return if sig == 0 { 0 } else { super::misc::s_raise(sig) };
    }
    fail(if sig == 0 { 3 } else { 1 })
}
/// Receiving waits (nobody sends), sending succeeds.
extern "sysv64" fn mach_msg(_m: usize, option: i32, _ss: u32, _rs: u32, _port: u32, timeout: u32, _n: u32) -> i32 {
    if option & 2 == 0 {
        return 0;
    }
    if option & 0x100 != 0 {
        std::thread::sleep(Duration::from_millis(timeout as u64));
        return 0x1000_4003; // MACH_RCV_TIMED_OUT
    }
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}
extern "sysv64" fn mach_port_allocate(_t: u32, _r: u32, out: *mut u32) -> i32 {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x2003);
    // SAFETY: out-pointer of the guest.
    unsafe { *out = NEXT.fetch_add(0x100, std::sync::atomic::Ordering::SeqCst) };
    0
}
extern "sysv64" fn spin_lock(l: *const std::sync::atomic::AtomicI32) {
    // SAFETY: lock word of the guest.
    while unsafe { &*l }.compare_exchange(0, 1, std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst).is_err() {
        std::thread::yield_now();
    }
}
extern "sysv64" fn spin_try(l: *const std::sync::atomic::AtomicI32) -> bool {
    // SAFETY: lock word of the guest.
    unsafe { &*l }.compare_exchange(0, 1, std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst).is_ok()
}
extern "sysv64" fn spin_unlock(l: *const std::sync::atomic::AtomicI32) {
    // SAFETY: lock word of the guest.
    unsafe { &*l }.store(0, std::sync::atomic::Ordering::SeqCst);
}
extern "sysv64" fn barrier() {
    std::sync::atomic::fence(std::sync::atomic::Ordering::SeqCst);
}
extern "sysv64" fn vm_read(_t: u32, from: usize, n: usize, to: usize, out: *mut usize) -> i32 {
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut got = 0;
    // SAFETY: checked copy within this process.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), from as *const _, to as *mut _, n, &mut got) };
    if !out.is_null() {
        // SAFETY: out-pointer of the guest.
        unsafe { *out = got };
    }
    if ok != 0 { 0 } else { 1 }
}
pub fn readable(at: usize, n: usize) -> bool {
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    let mut b = vec![0u8; n];
    let mut got = 0;
    // SAFETY: reads through the kernel, which reports unreadable addresses.
    unsafe { ReadProcessMemory(usize::MAX as *mut _, at as *const _, b.as_mut_ptr().cast(), n, &mut got) != 0 && got == n }
}
/// No handlers were set before.
extern "sysv64" fn swap_exception_ports(_t: u32, _mask: u32, _port: u32, _behavior: i32, _flavor: i32, _masks: usize, count: *mut u32) -> i32 {
    // SAFETY: out-pointer of the guest.
    unsafe { *count = 0 };
    0
}
extern "sysv64" fn get_exception_ports(_t: u32, _mask: u32, _masks: usize, count: *mut u32) -> i32 {
    // SAFETY: out-pointer of the guest.
    unsafe { *count = 0 };
    0
}
extern "sysv64" fn thread_self() -> u32 {
    // SAFETY: no arguments.
    unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }
}
extern "sysv64" fn task_threads(_t: u32, list: *mut usize, count: *mut u32) -> i32 {
    let p = s_malloc(4) as *mut u32;
    // SAFETY: fresh memory for one entry; out-pointers of the guest.
    unsafe {
        *p = thread_self();
        *list = p as usize;
        *count = 1;
    }
    0
}
extern "sysv64" fn frame_alloc(n: usize, _kind: usize) -> *mut u8 {
    s_malloc(n)
}
/// Apps run their actors' clean-up where the last reference goes away.
extern "sysv64" fn deinit_on_executor(o: usize, work: extern "sysv64" fn(usize)) {
    work(o)
}
/// Memory objects stand for an address; mapping one makes a copy.
static MEMORY_OBJECTS: Mutex<Vec<usize>> = Mutex::new(Vec::new());
extern "sysv64" fn memory_entry(_t: u32, size: *mut u64, at: usize, _prot: i32, out: *mut u32, _parent: u32) -> i32 {
    // SAFETY: in/out size of the guest. Nothing readable there: KERN_INVALID_ADDRESS.
    if !unsafe { size.as_ref() }.is_none_or(|n| readable(at, *n as usize)) {
        return 1;
    }
    let mut l = MEMORY_OBJECTS.lock().unwrap_or_else(|e| e.into_inner());
    l.push(at);
    // SAFETY: out-pointer of the guest.
    unsafe { *out = 0x80_0000 + l.len() as u32 };
    0
}
extern "sysv64" fn vm_map(t: u32, out: *mut usize, n: usize, _mask: usize, flags: i32, object: u32, off: usize) -> i32 {
    let src = MEMORY_OBJECTS.lock().unwrap_or_else(|e| e.into_inner()).get((object as usize).wrapping_sub(0x80_0001)).copied();
    // without VM_FLAGS_ANYWHERE the memory at `*out` is there already
    let r = if flags & 1 == 0 { 0 } else { vm_allocate(t, out, n, 1) };
    if let (0, Some(s)) = (r, src) {
        // SAFETY: freshly allocated; the source is read with checks.
        unsafe { vm_read(t, s + off, n, *out, std::ptr::null_mut()) };
    }
    r
}
extern "sysv64" fn error_string(_e: i32) -> usize {
    c"(os/kern) failure".as_ptr() as usize
}
extern "sysv64" fn state_alloc() -> *mut u8 {
    s_malloc(16)
}
extern "sysv64" fn state_free(p: *mut u8) -> i32 {
    s_free(p);
    0
}

// ---------------------------------------------------------------- SQLite (winsqlite3.dll of Windows)

/// Calls a Windows function (address in rax) with System V arguments.
#[unsafe(naked)]
unsafe extern "sysv64" fn to_win64() {
    core::arch::naked_asm!(
        "push rbp",
        "mov rbp, rsp",
        "sub rsp, 96",
        "mov [rsp+32], r8",
        "mov [rsp+40], r9",
        "mov r10, [rbp+16]",
        "mov [rsp+48], r10",
        "mov r10, [rbp+24]",
        "mov [rsp+56], r10",
        "mov r10, [rbp+32]",
        "mov [rsp+64], r10",
        "mov r10, [rbp+40]",
        "mov [rsp+72], r10",
        "mov r9, rcx",
        "mov r8, rdx",
        "mov rdx, rsi",
        "mov rcx, rdi",
        // a floating point argument counts by position there
        "movaps xmm1, xmm0",
        "movaps xmm2, xmm0",
        "call rax",
        "leave",
        "ret",
    )
}
/// Calls a guest function (address in rax) with Windows arguments.
#[unsafe(naked)]
unsafe extern "C" fn to_sysv() {
    core::arch::naked_asm!(
        "push rbp",
        "mov rbp, rsp",
        "push rdi",
        "push rsi",
        "sub rsp, 160",
        "movaps [rsp], xmm6",
        "movaps [rsp+16], xmm7",
        "movaps [rsp+32], xmm8",
        "movaps [rsp+48], xmm9",
        "movaps [rsp+64], xmm10",
        "movaps [rsp+80], xmm11",
        "movaps [rsp+96], xmm12",
        "movaps [rsp+112], xmm13",
        "movaps [rsp+128], xmm14",
        "movaps [rsp+144], xmm15",
        "mov rdi, rcx",
        "mov rsi, rdx",
        "mov rdx, r8",
        "mov rcx, r9",
        "mov r8, [rbp+48]",
        "mov r9, [rbp+56]",
        "call rax",
        "movaps xmm6, [rsp]",
        "movaps xmm7, [rsp+16]",
        "movaps xmm8, [rsp+32]",
        "movaps xmm9, [rsp+48]",
        "movaps xmm10, [rsp+64]",
        "movaps xmm11, [rsp+80]",
        "movaps xmm12, [rsp+96]",
        "movaps xmm13, [rsp+112]",
        "movaps xmm14, [rsp+128]",
        "movaps xmm15, [rsp+144]",
        "add rsp, 160",
        "pop rsi",
        "pop rdi",
        "pop rbp",
        "ret",
    )
}
/// `mov rax, f; mov r11, via; jmp r11` in executable memory, one per (f, via).
fn bridge(f: usize, via: usize) -> usize {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_READWRITE, VirtualAlloc, VirtualProtect};
    static MADE: Mutex<Option<HashMap<(usize, usize), usize>>> = Mutex::new(None);
    let mut m = MADE.lock().unwrap_or_else(|e| e.into_inner());
    let m = m.get_or_insert_default();
    if let Some(a) = m.get(&(f, via)) {
        return *a;
    }
    let mut c = vec![0x48, 0xB8];
    c.extend_from_slice(&f.to_le_bytes());
    c.extend_from_slice(&[0x49, 0xBB]);
    c.extend_from_slice(&via.to_le_bytes());
    c.extend_from_slice(&[0x41, 0xFF, 0xE3]);
    // SAFETY: fresh page, written before it becomes executable.
    unsafe {
        let p = VirtualAlloc(std::ptr::null(), 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) as *mut u8;
        if p.is_null() {
            return 0;
        }
        std::ptr::copy_nonoverlapping(c.as_ptr(), p, c.len());
        let mut old = 0;
        VirtualProtect(p as *const _, 4096, PAGE_EXECUTE_READ, &mut old);
        m.insert((f, via), p as usize);
        p as usize
    }
}
fn sqlite_fn(name: &str) -> usize {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    static DLL: OnceLock<usize> = OnceLock::new();
    let dll = *DLL.get_or_init(|| {
        let n: Vec<u16> = "winsqlite3.dll\0".encode_utf16().collect();
        // SAFETY: system library by name.
        unsafe { LoadLibraryW(n.as_ptr()) as usize }
    });
    if dll == 0 {
        return 0;
    }
    let c = std::ffi::CString::new(name).unwrap_or_default();
    // SAFETY: valid module and name.
    unsafe { GetProcAddress(dll as _, c.as_ptr() as *const u8) }.map_or(0, |f| f as usize)
}
fn back(f: usize) -> usize {
    // null, SQLITE_TRANSIENT (-1) stay as they are
    if f == 0 || f == usize::MAX { f } else { bridge(f, crate::macrt::arm::sig::note(file!(), stringify!(to_sysv), to_sysv as *const () as usize)) }
}
type S9 = extern "C" fn(usize, usize, usize, usize, usize, usize, usize, usize, usize) -> usize;
/// Functions that take callbacks at the positions in `at`.
fn with_callbacks(name: &str, mut a: [usize; 9], at: &[usize]) -> usize {
    for &i in at {
        a[i] = back(a[i]);
    }
    let f = sqlite_fn(name);
    if f == 0 {
        return 1;
    }
    // SAFETY: function of winsqlite3.dll; surplus arguments are ignored.
    unsafe { std::mem::transmute::<usize, S9>(f)(a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8]) }
}
macro_rules! callbacks {
    ($($f:ident = $name:literal at $at:expr;)*) => {
        $(extern "sysv64" fn $f(a: usize, b: usize, c: usize, d: usize, e: usize, f: usize, g: usize, h: usize, i: usize) -> usize {
            with_callbacks($name, [a, b, c, d, e, f, g, h, i], &$at)
        })*
        fn callback_fn(n: &str) -> Option<usize> {
            match n { $($name => Some(crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize)),)* _ => None }
        }
    };
}
callbacks! {
    q_exec = "sqlite3_exec" at [2];
    q_func = "sqlite3_create_function" at [5, 6, 7];
    q_func2 = "sqlite3_create_function_v2" at [5, 6, 7, 8];
    q_coll = "sqlite3_create_collation" at [4];
    q_coll2 = "sqlite3_create_collation_v2" at [4, 5];
    q_busy = "sqlite3_busy_handler" at [1];
    q_update = "sqlite3_update_hook" at [1];
    q_commit = "sqlite3_commit_hook" at [1];
    q_rollback = "sqlite3_rollback_hook" at [1];
    q_wal = "sqlite3_wal_hook" at [1];
    q_trace = "sqlite3_trace_v2" at [2];
    q_auth = "sqlite3_set_authorizer" at [1];
    q_progress = "sqlite3_progress_handler" at [2];
    q_bind_text = "sqlite3_bind_text" at [4];
    q_bind_blob = "sqlite3_bind_blob" at [4];
    q_bind_text64 = "sqlite3_bind_text64" at [4];
    q_bind_blob64 = "sqlite3_bind_blob64" at [4];
    q_result_text = "sqlite3_result_text" at [3];
    q_result_blob = "sqlite3_result_blob" at [3];
    q_result_pointer = "sqlite3_result_pointer" at [3];
}
fn c_path(p: *const u8) -> std::ffi::CString {
    // SAFETY: C string or null.
    let s = if p.is_null() { String::new() } else { unsafe { cstring_lossy(p) } };
    if std::env::var_os("MACHDOCK_MACRT_TRACE").is_some() {
        eprintln!("[macrt] sqlite öffnet {s}");
    }
    // Apple's library takes file URLs too
    if let Some(u) = s.strip_prefix("file:").filter(|u| !u.contains('?')) {
        let u = u.strip_prefix("//").map_or(u, |h| h.strip_prefix("localhost").unwrap_or(h));
        let (b, mut v, mut i) = (u.as_bytes(), Vec::new(), 0);
        while i < b.len() {
            let hex = (b[i] == b'%').then(|| u.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
            v.push(hex.unwrap_or(b[i]));
            i += if hex.is_some() { 3 } else { 1 };
        }
        return std::ffi::CString::new(map_path(&String::from_utf8_lossy(&v))).unwrap_or_default();
    }
    let plain = s.is_empty() || s.starts_with(':') || s.starts_with("file:");
    std::ffi::CString::new(if plain { s } else { map_path(&s) }).unwrap_or_default()
}
extern "sysv64" fn q_open(p: *const u8, db: usize) -> usize {
    with_callbacks("sqlite3_open", [c_path(p).as_ptr() as usize, db, 0, 0, 0, 0, 0, 0, 0], &[])
}
extern "sysv64" fn q_open2(p: *const u8, db: usize, flags: usize, vfs: usize) -> usize {
    with_callbacks("sqlite3_open_v2", [c_path(p).as_ptr() as usize, db, flags, vfs, 0, 0, 0, 0, 0], &[])
}
fn sqlite(n: &str) -> Option<usize> {
    if !n.starts_with("sqlite3_") {
        return None;
    }
    match n {
        "sqlite3_open" => Some(crate::macrt::arm::sig::note(file!(), stringify!(q_open), q_open as *const () as usize)),
        "sqlite3_open_v2" => Some(crate::macrt::arm::sig::note(file!(), stringify!(q_open2), q_open2 as *const () as usize)),
        // takes a logging callback; the library of Windows is set up already
        "sqlite3_config" => Some(crate::macrt::arm::sig::note(file!(), stringify!(zero), zero as *const () as usize)),
        _ => callback_fn(n).or_else(|| match sqlite_fn(n) {
            0 => None,
            f => Some(bridge(f, crate::macrt::arm::sig::note(file!(), stringify!(to_win64), to_win64 as *const () as usize))).filter(|a| *a != 0),
        }),
    }
}

// ---------------------------------------------------------------- Apple events (there is nobody to talk to)

extern "sysv64" fn ae_create(_ty: u32, _data: usize, _size: usize, out: *mut u8) -> i32 {
    if !out.is_null() {
        // SAFETY: `AEDesc` of the guest (12 bytes, packed).
        unsafe { std::ptr::write_bytes(out, 0, 12) };
    }
    0
}
extern "sysv64" fn ae_not_running() -> i32 {
    -600
}
extern "sysv64" fn assert_failed(func: *const u8, file: *const u8, line: i32, what: *const u8) -> ! {
    // SAFETY: C strings or null.
    let s = |p: *const u8| if p.is_null() { String::new() } else { unsafe { cstring_lossy(p) } };
    crate::macrt::objc::fatal(&format!("Das Programm hat sich beendet (assert): {} in {}, {}:{line}", s(what), s(func), s(file)))
}

// ---------------------------------------------------------------- table

static TASK_SELF: u32 = 0x103;
static PAGE_SIZE: usize = 4096;
/// Macs with Apple's chips have pages of 16 KiB.
static PAGE_SIZE_ARM: usize = 16384;

pub fn lookup(n: &str) -> Option<usize> {
    macro_rules! t {
        ($($($n:literal)|+ => $f:expr),* $(,)?) => {
            match n { $($($n)|+ => Some(crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize)),)* _ => sqlite(n) }
        };
    }
    t! {
        "AECreateDesc" | "AECreateAppleEvent" | "AECreateList" => ae_create,
        "AEDisposeDesc" | "AEPutParamPtr" | "AEPutParamDesc" | "AEPutAttributePtr" | "AEPutAttributeDesc" | "AEPutPtr" | "AEPutDesc" => zero,
        "AESend" | "AESendMessage" => ae_not_running, "__assert_rtn" => assert_failed,
        "opendir" => opendir, "readdir" => readdir, "closedir" => closedir, "rewinddir" => rewinddir, "fdopendir" => fdopendir,
        "fstat" => fstat, "ftruncate" => ftruncate, "truncate" => truncate, "fsync" => fsync, "pread" => pread, "pwrite" => pwrite,
        "fcntl" => fcntl, "readlink" => readlink, "symlink" => symlink, "realpath" => realpath, "link" => link, "rmdir" => rmdir, "mkdtemp" => mkdtemp, "mkstemp" => mkstemp,
        "fchmod" | "fchmodat" | "fchown" | "utimensat" | "futimens" | "flock" | "chmod" | "chown" | "utimes" | "futimes" | "sync" => zero,
        "openat" | "unlinkat" | "fcopyfile" | "copyfile" | "getifaddrs" | "getxattr" | "setxattr" | "listxattr" | "removexattr" => unsupported,
        "copyfile_state_alloc" => state_alloc, "copyfile_state_free" => state_free,
        "statfs" => statfs, "statvfs" => statvfs,
        "mmap" => mmap, "munmap" => munmap, "mprotect" => mprotect, "madvise" | "msync" | "mlock" | "munlock" => zero,
        "vm_protect" | "mach_vm_protect" => vm_protect, "mach_vm_region" | "vm_region_64" => vm_region, "getentropy" => getentropy,
        "vm_allocate" | "mach_vm_allocate" => vm_allocate, "vm_deallocate" | "mach_vm_deallocate" => vm_deallocate,
        "_tlv_bootstrap" => tlv_get, "_tlv_atexit" => tlv_atexit,
        "__ulock_wait" => ulock_wait, "__ulock_wake" => ulock_wake,
        "_dyld_find_unwind_sections" => find_unwind, "_dyld_register_func_for_remove_image" => zero,
        "dlopen" => dlopen, "dlclose" => zero, "dlerror" => dlerror,
        "sysctl" => sysctl, "sysctlbyname" => sysctlbyname, "sysctlnametomib" => sysctlnametomib,
        "mach_host_self" => host_self, "host_statistics" | "host_statistics64" => host_statistics, "host_processor_info" => host_processor_info,
        "host_info" => host_info, "host_page_size" => host_page_size, "task_info" => task_info, "getloadavg" => getloadavg, "getrlimit" => getrlimit,
        "task_swap_exception_ports" => swap_exception_ports, "task_get_exception_ports" => get_exception_ports, "task_set_exception_ports" => zero,
        "mach_msg_destroy" => zero, "mach_thread_self" => thread_self, "task_threads" => task_threads,
        "swift_coroFrameAlloc" => frame_alloc, "swift_willThrowTypedImpl" => zero, "swift_task_deinitOnExecutor" => deinit_on_executor,
        "swift_stdlib_isStackAllocationSafe" => zero,
        "mach_msg" => mach_msg, "mach_port_allocate" => mach_port_allocate, "mach_port_insert_right" | "mach_port_request_notification" | "mach_port_move_member"
        | "sigaltstack" | "mach_port_destroy" | "mach_port_set_attributes" => zero,
        "mach_make_memory_entry_64" | "mach_make_memory_entry" => memory_entry, "vm_map" | "mach_vm_map" => vm_map,
        "OSSpinLockLock" => spin_lock, "OSSpinLockTry" => spin_try, "OSSpinLockUnlock" => spin_unlock, "OSMemoryBarrier" => barrier,
        "vm_read_overwrite" | "mach_vm_read_overwrite" => vm_read,
        "setrlimit" | "mach_port_deallocate" | "mach_port_mod_refs" => zero, "kill" => kill, "mach_error_string" => error_string,
        "mach_task_self_" => &raw const TASK_SELF, "vm_page_size" | "vm_kernel_page_size" => if crate::macrt::arm::mode() { &raw const PAGE_SIZE_ARM } else { &raw const PAGE_SIZE },
    }
}
