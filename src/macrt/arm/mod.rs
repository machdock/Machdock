//! Programs built for Apple's own chips (arm64): their code is interpreted by [`cpu::Cpu`], everything
//! else is shared with the Intel path. The images are mapped without execute permission.
//!
//! * Guest calls host: the interpreter reaches an address outside the arm64 images, moves the arguments
//!   from the AArch64 registers into the System V ones and calls the function ([`host_call`]).
//! * Host calls guest: jumping into an arm64 image faults, the exception handler redirects to
//!   [`arm_entry`], which starts an interpreter with the System V arguments ([`enter`]).
//!
//! Both directions carry integer, pointer and floating-point arguments. What differs between the two
//! calling conventions and cannot be seen from the registers (variable arguments, `va_list`) is handled
//! per function in [`Special`].

pub mod cpu;
pub mod lowheap;
pub mod sig;

use cpu::{Cpu, Fault};
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::{Mutex, RwLock};

/// Return address that ends a run of the interpreter.
const RET_MAGIC: u64 = 0xFFFF_A64A_0000_0010;
/// Addresses handed out for functions the bridge implements itself.
const SPECIAL_BASE: u64 = 0xFFFF_A64B_0000_0000;
const GUEST_STACK: usize = 16 << 20;

/// Set while an arm64 program is loaded: libraries are taken in their arm64 form.
static MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn mode() -> bool {
    MODE.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_mode(on: bool) {
    MODE.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Images with arm64 code: start, end.
static RANGES: RwLock<Vec<(u64, u64)>> = RwLock::new(Vec::new());
static SPECIALS: RwLock<Vec<Special>> = RwLock::new(Vec::new());
static PAIR: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Clone, Copy)]
enum Special {
    /// printf family: `kind` of `shims::asm::vcall`.
    Format(u32),
    /// A function taking a `va_list` as argument number `arg`.
    VaList { target: usize, arg: usize },
    /// Variable arguments that are all integers or pointers, after `fixed` named ones.
    VarInts { target: usize, fixed: usize },
    /// `objc_retain_x19` and friends: one argument in the named register, nothing else changes.
    RegArg { target: usize, reg: usize },
    SetJmp,
    LongJmp,
    Nop,
}

pub fn pair_lock() -> std::sync::MutexGuard<'static, ()> {
    PAIR.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn ticks() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    (START.get_or_init(std::time::Instant::now).elapsed().as_nanos() * 24 / 1000) as u64
}

pub fn add_image(base: usize, size: usize) {
    RANGES.write().unwrap_or_else(|e| e.into_inner()).push((base as u64, (base + size) as u64));
}

pub fn clear() {
    RANGES.write().unwrap_or_else(|e| e.into_inner()).clear();
    SPECIALS.write().unwrap_or_else(|e| e.into_inner()).clear();
    sig::clear();
}

/// The arm64 image that holds `addr`.
pub fn image_of(addr: u64) -> Option<(u64, u64)> {
    RANGES.read().unwrap_or_else(|e| e.into_inner()).iter().copied().find(|r| addr >= r.0 && addr < r.1)
}

pub fn active() -> bool {
    !RANGES.read().unwrap_or_else(|e| e.into_inner()).is_empty()
}

fn special(s: Special) -> usize {
    let mut t = SPECIALS.write().unwrap_or_else(|e| e.into_inner());
    t.push(s);
    (SPECIAL_BASE + (t.len() as u64 - 1) * 16) as usize
}

/// For an import of an arm64 image: the address to bind when the function needs its own handling.
/// `host` finds the Intel-side implementation of a name.
pub fn import(name: &str, host: &dyn Fn(&str) -> Option<usize>) -> Option<usize> {
    use super::shims::asm::*;
    let n = super::shims::table::normalize(name);
    let format = |k: u32| Some(special(Special::Format(k)));
    let va = |arg: usize| host(name).map(|target| special(Special::VaList { target, arg }));
    let ints = |fixed: usize| host(name).map(|target| special(Special::VarInts { target, fixed }));
    match n {
        "printf" => format(K_PRINTF),
        "fprintf" => format(K_FPRINTF),
        "sprintf" => format(K_SPRINTF),
        "snprintf" => format(K_SNPRINTF),
        "dprintf" => format(K_DPRINTF),
        "asprintf" => format(K_ASPRINTF),
        "__sprintf_chk" => format(K_SPRINTF_CHK),
        "__snprintf_chk" => format(K_SNPRINTF_CHK),
        "warn" => format(K_WARN),
        "warnx" => format(K_WARNX),
        "err" => format(K_ERR),
        "errx" => format(K_ERRX),
        "sscanf" => format(K_SSCANF),
        "vprintf" | "NSLogv" => va(1),
        "vfprintf" | "vsprintf" | "vdprintf" | "vasprintf" | "vsscanf" => va(2),
        "vsnprintf" => va(3),
        "__vsprintf_chk" => va(4),
        "__vsnprintf_chk" => va(5),
        "open" | "fcntl" | "ioctl" | "sem_open" | "curl_easy_setopt" | "curl_easy_getinfo" | "curl_multi_setopt" | "curl_share_setopt" => ints(2),
        "sqlite3_config" | "sqlite3_mprintf" => ints(1),
        "sqlite3_db_config" | "sqlite3_vtab_config" | "sqlite3_log" | "sqlite3_str_appendf" => ints(2),
        "sqlite3_snprintf" => ints(3),
        "asl_log" => ints(4),
        "openat" => ints(3),
        "setjmp" | "_setjmp" | "sigsetjmp" => Some(special(Special::SetJmp)),
        "longjmp" | "_longjmp" | "siglongjmp" => Some(special(Special::LongJmp)),
        "__chkstk_darwin" | "___chkstk_darwin" => Some(special(Special::Nop)),
        _ => {
            // objc_retain_x8 … objc_release_x28: the object is in that register
            for (prefix, plain) in [("objc_retain_x", "_objc_retain"), ("objc_release_x", "_objc_release")] {
                if let Some(reg) = n.strip_prefix(prefix).and_then(|r| r.parse::<usize>().ok()).filter(|r| *r < 31) {
                    return host(plain).map(|target| special(Special::RegArg { target, reg }));
                }
            }
            None
        }
    }
}

// --- per thread ---------------------------------------------------------------------------------

struct Stack(usize);

impl Drop for Stack {
    fn drop(&mut self) {
        // SAFETY: allocated in `guest_stack`, released once when the thread ends.
        unsafe { windows_sys::Win32::System::Memory::VirtualFree(self.0 as *mut _, 0, windows_sys::Win32::System::Memory::MEM_RELEASE) };
    }
}

thread_local! {
    static STACK: std::cell::OnceCell<Stack> = const { std::cell::OnceCell::new() };
    /// Guest stack pointer of the innermost interpreter that is waiting in a host call (0 = none).
    static CUR_SP: Cell<u64> = const { Cell::new(0) };
    /// x8 (address for a returned structure) of the last call that left the interpreter.
    static X8: Cell<u64> = const { Cell::new(0) };
    /// Thread slots that guest code reads through TPIDRRO_EL0.
    static SLOTS: std::cell::UnsafeCell<[u64; 1024]> = const { std::cell::UnsafeCell::new([0; 1024]) };
    /// Where the innermost interpreter is, for crash reports.
    /// Where the program continues after the current call into the runtime, if not behind the call.
    static JUMP: Cell<u64> = const { Cell::new(0) };
    /// The processor state while `run` executes instructions.
    static STEPPING: Cell<*const Cpu> = const { Cell::new(std::ptr::null()) };
    static NOW: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
}

fn stack_top() -> u64 {
    STACK.with(|s| {
        let st = s.get_or_init(|| {
            use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
            // SAFETY: plain allocation.
            Stack(unsafe { VirtualAlloc(std::ptr::null(), GUEST_STACK, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) } as usize)
        });
        if st.0 == 0 { 0 } else { (st.0 + GUEST_STACK - 4096) as u64 }
    })
}

/// Guest place of the calling thread's interpreter: pc and link register.
pub fn where_now() -> Option<(u64, u64)> {
    let w = NOW.with(|n| n.get());
    (w.0 != 0).then_some(w)
}

// --- host calls guest -----------------------------------------------------------------------------

/// What `arm_entry` saved: the System V argument registers, and room for the results.
#[repr(C)]
pub struct Frame {
    gp: [u64; 6],
    pc: u64,
    stack: *const u64,
    fp: [[u64; 2]; 8],
    ret_gp: [u64; 2],
    ret_fp: [[u64; 2]; 2],
    /// Swift's registers for `self` and the async context (r13, r14).
    swift: [u64; 2],
}

/// Entered through the exception handler with r11 = address of the arm64 function; everything else is as
/// the System V caller left it.
#[unsafe(naked)]
pub unsafe extern "C" fn arm_entry() {
    core::arch::naked_asm!(
        "push rbp",
        "mov rbp, rsp",
        "sub rsp, 288",
        "mov [rsp+32], rdi",
        "mov [rsp+40], rsi",
        "mov [rsp+48], rdx",
        "mov [rsp+56], rcx",
        "mov [rsp+64], r8",
        "mov [rsp+72], r9",
        "mov [rsp+80], r11",
        "lea rax, [rbp+16]",
        "mov [rsp+88], rax",
        "movups [rsp+96], xmm0",
        "movups [rsp+112], xmm1",
        "movups [rsp+128], xmm2",
        "movups [rsp+144], xmm3",
        "movups [rsp+160], xmm4",
        "movups [rsp+176], xmm5",
        "movups [rsp+192], xmm6",
        "movups [rsp+208], xmm7",
        "mov [rsp+272], r13",
        "mov [rsp+280], r14",
        "lea rcx, [rsp+32]",
        "call {enter}",
        "mov rax, [rsp+224]",
        "mov rdx, [rsp+232]",
        "movups xmm0, [rsp+240]",
        "movups xmm1, [rsp+256]",
        "mov rsp, rbp",
        "pop rbp",
        "ret",
        enter = sym enter,
    )
}

extern "win64" fn enter(f: *mut Frame) {
    // SAFETY: built by `arm_entry` on its own stack frame.
    let f = unsafe { &mut *f };
    let top = match CUR_SP.with(|c| c.get()) {
        0 => stack_top(),
        sp => sp,
    };
    if top == 0 {
        super::shims::misc::report_fatal("Machdock-Runtime: kein Speicher für den Stapel des ARM-Programms.");
        super::shims::misc::guest_exit(134);
    }
    let mut cpu = Cpu::new();
    let typed = sig::guest_sig(f.pc as usize);
    let mut sret = 0;
    let sp = (top - 512) & !15;
    cpu.x[8] = X8.with(|c| c.get());
    let sp = if let Some(s) = &typed {
        // SAFETY: the caller's argument area on the host stack.
        let (vals, to) = unsafe { sig::read_sysv(s, &f.gp, &f.fp, f.stack) };
        sret = to;
        if matches!(s.ret, sig::K::Mem(_)) {
            cpu.x[8] = to;
        }
        sig::write_arm(&mut cpu, s, &vals, sp)
    } else {
        cpu.x[..6].copy_from_slice(&f.gp);
        // arguments seven and eight are in registers on arm64, the rest stays on the stack
        // SAFETY: the caller's argument area on the host stack; the copy lies in our guest stack.
        unsafe {
            cpu.x[6] = *f.stack;
            cpu.x[7] = *f.stack.add(1);
            std::ptr::copy_nonoverlapping(f.stack.add(2), sp as *mut u64, 14);
        }
        for k in 0..8 {
            cpu.q[k] = f.fp[k][0] as u128 | (f.fp[k][1] as u128) << 64;
        }
        sp
    };
    cpu.x[20] = f.swift[0];
    cpu.x[22] = f.swift[1];
    cpu.sp = sp;
    cpu.x[30] = RET_MAGIC;
    cpu.pc = f.pc;
    cpu.tls = SLOTS.with(|s| s.get() as u64);
    let (old_sp, old_now) = (CUR_SP.with(|c| c.get()), NOW.with(|n| n.get()));
    run(&mut cpu);
    CUR_SP.with(|c| c.set(old_sp));
    NOW.with(|n| n.set(old_now));
    f.ret_gp = [cpu.x[0], cpu.x[1]];
    f.ret_fp = [[cpu.q[0] as u64, (cpu.q[0] >> 64) as u64], [cpu.q[1] as u64, (cpu.q[1] >> 64) as u64]];
    if let Some(s) = &typed {
        match s.ret {
            sig::K::Mem(_) => f.ret_gp[0] = sret,
            sig::K::Hfa(n) if n > 2 => {
                // System V returns three or four doubles through memory
                for k in 0..n as usize {
                    // SAFETY: the buffer the caller passed for the result.
                    unsafe { *(sret as *mut u64).add(k) = cpu.q[k] as u64 };
                }
                f.ret_gp[0] = sret;
            }
            _ => {}
        }
    }
}

/// Runs an arm64 function with integer arguments from Rust (tests, start of the program).
pub fn call(pc: usize, args: &[u64]) -> u64 {
    let mut f = Frame { gp: [0; 6], pc: pc as u64, stack: std::ptr::null(), fp: [[0; 2]; 8], ret_gp: [0; 2], ret_fp: [[0; 2]; 2], swift: [0; 2] };
    let mut rest = [0u64; 16];
    for (k, a) in args.iter().enumerate() {
        if k < 6 { f.gp[k] = *a } else if k - 6 < 16 { rest[k - 6] = *a }
    }
    f.stack = rest.as_ptr();
    enter(&mut f);
    f.ret_gp[0]
}

// --- the interpreter loop -------------------------------------------------------------------------

fn run(cpu: &mut Cpu) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if std::env::var_os("MACHDOCK_SIG_UNSEEN").is_some() {
            sig::unseen().iter().for_each(|n| eprintln!("[sig] {n}"));
        }
    });
    let outer = STEPPING.with(|s| s.get());
    loop {
        let Some((lo, hi)) = image_of(cpu.pc) else {
            STEPPING.with(|s| s.set(outer));
            if cpu.pc == RET_MAGIC {
                return;
            }
            leave(cpu);
            continue;
        };
        STEPPING.with(|s| s.set(cpu as *const Cpu));
        while cpu.pc >= lo && cpu.pc < hi {
            // SAFETY: inside a mapped arm64 image.
            let insn = unsafe { (cpu.pc as *const u32).read() };
            if let Err(f) = cpu.step(insn) {
                fault(cpu, f);
            }
        }
    }
}

/// For the crash report: where the program is, if this thread's interpreter is in the middle of an
/// instruction (a fault then comes from what the instruction did, not from the runtime).
pub fn stepping() -> Option<String> {
    let cpu = STEPPING.with(|s| s.get());
    if cpu.is_null() {
        return None;
    }
    // SAFETY: set by `run` for as long as it steps; the fault interrupted exactly that.
    let cpu = unsafe { &*cpu };
    if std::env::var_os("MACHDOCK_MACRT_TRACE").is_some() {
        dump(cpu);
    }
    Some(super::images::describe_addr(cpu.pc as usize).map_or(format!("0x{:x}", cpu.pc), |(file, sym, off)| format!("{file}: {sym}+0x{off:x}")))
}

fn fault(cpu: &Cpu, f: Fault) -> ! {
    use super::shims::misc;
    let place = super::images::describe_addr(cpu.pc as usize).map_or(format!("0x{:x}", cpu.pc), |(file, sym, off)| format!("{file}: {sym}+0x{off:x}"));
    let (what, code) = match f {
        Fault::Undefined(i) => (format!("ARM-Befehl 0x{i:08x} kennt der Emulator noch nicht"), 132),
        Fault::Brk(1) => ("Das Programm hat sich selbst abgebrochen (Trap)".to_string(), 133),
        Fault::Brk(n) => (format!("Haltepunkt/Abbruch (brk {n})"), 133),
        Fault::Svc(n) => (format!("Direkter Systemaufruf (svc {n:#x}, x16={}) wird nicht unterstützt", cpu.x[16] as i64), 132),
    };
    misc::report_fatal(&format!("Machdock-Runtime: {what}, im macOS-Programm bei {place} – Programm beendet."));
    if std::env::var_os("MACHDOCK_MACRT_TRACE").is_some() {
        dump(cpu);
    }
    super::shims::stdio::try_flush_all();
    misc::guest_exit(code)
}

pub fn dump(cpu: &Cpu) {
    for r in 0..31 {
        let v = cpu.x[r];
        let at = super::images::describe_addr(v as usize).map(|(f, s, o)| format!(" {f}:{s}+{o:x}")).unwrap_or_default();
        eprintln!("[macrt] x{r}={v:x}{at}");
    }
    eprintln!("[macrt] sp={:x} pc={:x} nzcv={:04b}", cpu.sp, cpu.pc, cpu.nzcv());
}

// --- guest calls host -----------------------------------------------------------------------------

#[repr(C)]
struct HostCall {
    gp: [u64; 6],
    fp: [[u64; 2]; 8],
    stack: *const u64,
    nstack: u64,
    ret_gp: [u64; 2],
    ret_fp: [[u64; 2]; 2],
    /// Swift's registers for `self` and the async context (x20, x22 on arm64; r13, r14 here).
    swift: [u64; 2],
}

/// Calls the System V function `f` with the registers and stack words of `c` (rcx = f, rdx = c).
#[unsafe(naked)]
unsafe extern "win64" fn sysv_call(f: usize, c: *mut HostCall) {
    core::arch::naked_asm!(
        "push rbp",
        "mov rbp, rsp",
        "push rbx",
        "push rsi",
        "push rdi",
        "push r12",
        "push r13",
        "push r14",
        "sub rsp, 160",
        "movups [rsp], xmm6",
        "movups [rsp+16], xmm7",
        "movups [rsp+32], xmm8",
        "movups [rsp+48], xmm9",
        "movups [rsp+64], xmm10",
        "movups [rsp+80], xmm11",
        "movups [rsp+96], xmm12",
        "movups [rsp+112], xmm13",
        "movups [rsp+128], xmm14",
        "movups [rsp+144], xmm15",
        "mov r12, rcx",
        "mov rbx, rdx",
        // stack arguments, an even number of words keeps rsp aligned
        "mov rcx, [rbx+184]",
        "mov rax, rcx",
        "inc rax",
        "and rax, -2",
        "shl rax, 3",
        "sub rsp, rax",
        "mov rsi, [rbx+176]",
        "mov rdi, rsp",
        "cld",
        "rep movsq",
        "mov rdi, [rbx]",
        "mov rsi, [rbx+8]",
        "mov rdx, [rbx+16]",
        "mov rcx, [rbx+24]",
        "mov r8, [rbx+32]",
        "mov r9, [rbx+40]",
        "movups xmm0, [rbx+48]",
        "movups xmm1, [rbx+64]",
        "movups xmm2, [rbx+80]",
        "movups xmm3, [rbx+96]",
        "movups xmm4, [rbx+112]",
        "movups xmm5, [rbx+128]",
        "movups xmm6, [rbx+144]",
        "movups xmm7, [rbx+160]",
        "mov r13, [rbx+240]",
        "mov r14, [rbx+248]",
        "mov eax, 8",
        "call r12",
        "mov [rbx+192], rax",
        "mov [rbx+200], rdx",
        "movups [rbx+208], xmm0",
        "movups [rbx+224], xmm1",
        "lea rsp, [rbp-208]",
        "movups xmm6, [rsp]",
        "movups xmm7, [rsp+16]",
        "movups xmm8, [rsp+32]",
        "movups xmm9, [rsp+48]",
        "movups xmm10, [rsp+64]",
        "movups xmm11, [rsp+80]",
        "movups xmm12, [rsp+96]",
        "movups xmm13, [rsp+112]",
        "movups xmm14, [rsp+128]",
        "movups xmm15, [rsp+144]",
        "add rsp, 160",
        "pop r14",
        "pop r13",
        "pop r12",
        "pop rdi",
        "pop rsi",
        "pop rbx",
        "pop rbp",
        "ret",
    )
}

/// Calls `target` with integer registers `gp`, the vector registers of `cpu` and `stack`.
fn host(cpu: &mut Cpu, target: usize, gp: [u64; 6], stack: &[u64]) -> (u64, u64) {
    let mut fp = [[0; 2]; 8];
    for k in 0..8 {
        fp[k] = [cpu.q[k] as u64, (cpu.q[k] >> 64) as u64];
    }
    let c = raw(cpu, target, gp, fp, stack);
    cpu.q[0] = c.ret_fp[0][0] as u128 | (c.ret_fp[0][1] as u128) << 64;
    cpu.q[1] = c.ret_fp[1][0] as u128 | (c.ret_fp[1][1] as u128) << 64;
    (c.ret_gp[0], c.ret_gp[1])
}

fn raw(cpu: &Cpu, target: usize, gp: [u64; 6], fp: [[u64; 2]; 8], stack: &[u64]) -> HostCall {
    let mut c = HostCall { gp, fp, stack: stack.as_ptr(), nstack: stack.len() as u64, ret_gp: [0; 2], ret_fp: [[0; 2]; 2], swift: [cpu.x[20], cpu.x[22]] };
    CUR_SP.with(|s| s.set(cpu.sp));
    X8.with(|s| s.set(cpu.x[8]));
    NOW.with(|n| n.set((cpu.pc, cpu.x[30])));
    // SAFETY: `target` is a function of the runtime (or a trap page, which the exception handler resolves).
    unsafe { sysv_call(target, &mut c) };
    c
}

/// Calls a function of the runtime whose signature is known.
fn host_typed(cpu: &mut Cpu, target: usize, s: &sig::Sig, first: Option<u64>) {
    let mut vals = sig::read_arm(cpu, s);
    if let (Some(recv), Some(v)) = (first, vals.first_mut()) {
        *v = vec![recv];
    }
    // a `va_list` is a pointer to the arguments on arm64; the runtime's functions read the x86-64 structure
    let mut lists = Vec::new();
    for (k, v) in s.args.iter().zip(vals.iter_mut()) {
        if *k == sig::K::Va && v[0] != 0 {
            let l = Box::new(super::shims::fmt::VaList { gp_offset: 48, fp_offset: 304, overflow: v[0] as *mut u8, reg_save: std::ptr::null_mut() });
            v[0] = &*l as *const _ as u64;
            lists.push(l);
        }
    }
    let c = sig::write_sysv(s, &vals, cpu.x[8]);
    let mut gp = [0u64; 6];
    gp[..c.gp.len()].copy_from_slice(&c.gp);
    let mut fp = [[0u64; 2]; 8];
    for (k, v) in c.fp.iter().enumerate() {
        fp[k][0] = *v;
    }
    let r = raw(cpu, target, gp, fp, &c.stack);
    let x = |k: usize| r.ret_fp[k][0] as u128 | (r.ret_fp[k][1] as u128) << 64;
    sig::ret_to_arm(cpu, s, &c, r.ret_gp[0], r.ret_gp[1], x(0), x(1));
}

/// Calls the function of the runtime at `target` the way its kind needs. `recv` replaces the first argument.
fn host_any(cpu: &mut Cpu, target: usize, recv: Option<u64>) {
    use super::shims::fmt::VaList;
    if let Some((kind, thrower)) = super::objc::arm_raise(target) {
        if kind == 1 {
            host_any(cpu, super::objc::asm_exc_make(), recv);
        } else if let Some(r) = recv {
            cpu.x[0] = r;
        }
        // the program's own function throws, as if the method had called it last
        JUMP.with(|j| j.set(thrower as u64));
        return;
    }
    if let Some(kind) = super::objc::arm_variadic(target) {
        let mut gp = gp6(cpu);
        if let Some(r) = recv {
            gp[0] = r;
        }
        let mut va = VaList { gp_offset: 48, fp_offset: 304, overflow: cpu.sp as *mut u8, reg_save: std::ptr::null_mut() };
        CUR_SP.with(|c| c.set(cpu.sp));
        NOW.with(|n| n.set((cpu.pc, cpu.x[30])));
        // SAFETY: the named arguments are the guest's; the list describes its stack.
        cpu.x[0] = unsafe { super::objc::arm_va_call(kind, &gp, &mut va) };
        return;
    }
    if let Some(s) = sig::host_sig(target) {
        return host_typed(cpu, target, &s, recv);
    }
    // integer arguments seven and eight travel on the System V stack, followed by what arm64 had there
    let mut stack = [0u64; 16];
    stack[0] = cpu.x[6];
    stack[1] = cpu.x[7];
    // SAFETY: the guest's stack; it ends 4096 bytes below its allocation's end.
    unsafe { std::ptr::copy_nonoverlapping(cpu.sp as *const u64, stack.as_mut_ptr().add(2), 14) };
    let mut gp = gp6(cpu);
    if let Some(r) = recv {
        gp[0] = r;
    }
    let r = host(cpu, target, gp, &stack);
    cpu.x[0] = r.0;
    cpu.x[1] = r.1;
}

fn gp6(cpu: &Cpu) -> [u64; 6] {
    [cpu.x[0], cpu.x[1], cpu.x[2], cpu.x[3], cpu.x[4], cpu.x[5]]
}

/// The interpreter reached an address that is not arm64 code: a function of the runtime.
/// With `MACHDOCK_ARM_CALLS`: the names of the functions of the runtime, to list the calls a program makes.
static CALLS: std::sync::OnceLock<Mutex<HashMap<usize, String>>> = std::sync::OnceLock::new();
fn calls() -> Option<&'static Mutex<HashMap<usize, String>>> {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    ON.get_or_init(|| std::env::var_os("MACHDOCK_ARM_CALLS").is_some()).then(|| CALLS.get_or_init(Default::default))
}
pub fn calls_name(addr: usize, name: &str) {
    if let Some(c) = calls() {
        c.lock().unwrap_or_else(|e| e.into_inner()).entry(addr).or_insert_with(|| name.to_string());
    }
}

fn leave(cpu: &mut Cpu) {
    let Some(c) = calls() else { return leave_now(cpu) };
    let (target, ret, a) = (cpu.pc as usize, cpu.x[30], [cpu.x[0], cpu.x[1], cpu.x[2], cpu.x[3], cpu.x[4], cpu.x[5]]);
    let name = c.lock().unwrap_or_else(|e| e.into_inner()).get(&target).cloned().unwrap_or_else(|| format!("0x{target:x}"));
    leave_now(cpu);
    if cpu.pc == ret {
        eprintln!("[call] {name}({:x}, {:x}, {:x}, {:x}, {:x}, {:x}) = {:x}", a[0], a[1], a[2], a[3], a[4], a[5], cpu.x[0]);
    }
}

fn leave_now(cpu: &mut Cpu) {
    let target = cpu.pc;
    let ret = cpu.x[30];
    if target >= SPECIAL_BASE && target < SPECIAL_BASE + (1 << 24) {
        let s = SPECIALS.read().unwrap_or_else(|e| e.into_inner()).get(((target - SPECIAL_BASE) / 16) as usize).copied();
        if let Some(s) = s {
            do_special(cpu, s);
            if !matches!(s, Special::LongJmp) {
                cpu.pc = ret;
            }
            return;
        }
    }
    if target < 0x10000 {
        let place = super::images::describe_addr(ret as usize).map_or(format!("0x{ret:x}"), |(file, sym, off)| format!("{file}: {sym}+0x{off:x}"));
        super::shims::misc::report_fatal(&format!("Machdock-Runtime: Sprung an die ungültige Adresse 0x{target:x}, aufgerufen im macOS-Programm bei {place} – Programm beendet."));
        if std::env::var_os("MACHDOCK_MACRT_TRACE").is_some() {
            dump(cpu);
        }
        super::shims::stdio::try_flush_all();
        super::shims::misc::guest_exit(139);
    }
    if target as usize == super::shims::sysext::tlv_get as *const () as usize {
        // thread-local variable: only x0 changes
        let (x1, q0, q1) = (cpu.x[1], cpu.q[0], cpu.q[1]);
        let r = host(cpu, target as usize, gp6(cpu), &[]);
        cpu.x[0] = r.0;
        (cpu.x[1], cpu.q[0], cpu.q[1]) = (x1, q0, q1);
        cpu.pc = ret;
        return;
    }
    // a message: find the method here, so that one of the program is entered without leaving the interpreter
    if let Some(kind) = super::objc::arm_send_kind(target as usize) {
        if cpu.x[0] == 0 {
            cpu.x[1] = 0;
            cpu.q[..4].fill(0);
            cpu.pc = ret;
            return;
        }
        CUR_SP.with(|s| s.set(cpu.sp));
        X8.with(|s| s.set(cpu.x[8]));
        NOW.with(|n| n.set((cpu.pc, cpu.x[30])));
        let (imp, recv) = super::objc::arm_lookup(kind, cpu.x[0] as usize, cpu.x[1] as usize);
        if image_of(imp as u64).is_some() {
            cpu.x[0] = recv as u64;
            cpu.pc = imp as u64;
            return;
        }
        host_any(cpu, imp, Some(recv as u64));
        cpu.pc = JUMP.with(|j| j.replace(0)).max(0);
        if cpu.pc == 0 {
            cpu.pc = ret;
        }
        return;
    }
    host_any(cpu, target as usize, None);
    cpu.pc = JUMP.with(|j| j.replace(0));
    if cpu.pc == 0 {
        cpu.pc = ret;
    }
}

fn do_special(cpu: &mut Cpu, s: Special) {
    use super::shims::fmt::VaList;
    match s {
        Special::Format(kind) => {
            // on arm64 all variable arguments are on the stack, eight bytes each
            let mut va = VaList { gp_offset: 48, fp_offset: 304, overflow: cpu.sp as *mut u8, reg_save: std::ptr::null_mut() };
            CUR_SP.with(|c| c.set(cpu.sp));
            NOW.with(|n| n.set((cpu.pc, cpu.x[30])));
            // SAFETY: the fixed arguments are the guest's; the list describes its stack.
            cpu.x[0] = unsafe { super::shims::asm::vcall(kind, &gp6(cpu), &mut va) } as u64;
        }
        Special::VaList { target, arg } => {
            let mut gp = [cpu.x[0], cpu.x[1], cpu.x[2], cpu.x[3], cpu.x[4], cpu.x[5]];
            let mut va = VaList { gp_offset: 48, fp_offset: 304, overflow: gp[arg] as *mut u8, reg_save: std::ptr::null_mut() };
            gp[arg] = &mut va as *mut VaList as u64;
            cpu.x[0] = host(cpu, target, gp, &[]).0;
        }
        Special::VarInts { target, fixed } => {
            let mut gp = gp6(cpu);
            for k in fixed..6 {
                // SAFETY: the guest's stack.
                gp[k] = unsafe { *((cpu.sp + 8 * (k - fixed) as u64) as *const u64) };
            }
            cpu.x[0] = host(cpu, target, gp, &[]).0;
        }
        Special::RegArg { target, reg } => {
            let saved = (cpu.x, cpu.q);
            let mut gp = [0u64; 6];
            gp[0] = cpu.x[reg];
            host(cpu, target, gp, &[]);
            (cpu.x, cpu.q) = saved;
        }
        Special::SetJmp => {
            // x19..x30, sp, d8..d15 into the buffer; a later longjmp continues after this call
            let buf = cpu.x[0] as *mut u64;
            // SAFETY: the guest's jmp_buf (at least 192 bytes on arm64).
            unsafe {
                for k in 0..12 {
                    *buf.add(k) = cpu.x[19 + k];
                }
                *buf.add(12) = cpu.sp;
                for k in 0..8 {
                    *buf.add(13 + k) = cpu.q[8 + k] as u64;
                }
            }
            cpu.x[0] = 0;
        }
        Special::LongJmp => {
            let buf = cpu.x[0] as *const u64;
            let val = cpu.x[1] as u32;
            // SAFETY: a buffer filled by SetJmp above.
            unsafe {
                for k in 0..12 {
                    cpu.x[19 + k] = *buf.add(k);
                }
                cpu.sp = *buf.add(12);
                for k in 0..8 {
                    cpu.q[8 + k] = *buf.add(13 + k) as u128;
                }
            }
            cpu.x[0] = if val == 0 { 1 } else { val as u64 };
            cpu.pc = cpu.x[30];
        }
        Special::Nop => {}
    }
}

#[cfg(test)]
mod tests;
