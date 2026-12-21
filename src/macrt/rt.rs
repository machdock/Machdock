//! Guest execution: dedicated thread, argv/envp/apple setup, crash reporting.

use super::objc;
use super::images;
use super::macho::{Entry, Fixups, MachO};
use super::shims::{self, misc};
use anyhow::{Result, bail};
use std::ffi::{CString, c_void};
use std::path::Path;
use std::sync::Mutex;
use std::cell::Cell;
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::System::Diagnostics::Debug::{
    AddVectoredExceptionHandler, EXCEPTION_POINTERS, RemoveVectoredExceptionHandler,
};
use windows_sys::Win32::System::Threading::{
    CreateThread, GetCurrentThreadId, GetExitCodeThread, STACK_SIZE_PARAM_IS_A_RESERVATION,
    SetThreadStackGuarantee, WaitForSingleObject,
};

/// Only one guest at a time: the shim state and data symbols are process-global.
static RUN_LOCK: Mutex<()> = Mutex::new(());
static GUEST_TID: AtomicU32 = AtomicU32::new(0);
thread_local! {
    /// Set on threads that run guest code (main thread and pthread_create).
    static IS_GUEST: Cell<bool> = const { Cell::new(false) };
}

pub fn is_main_thread() -> bool {
    // SAFETY: plain query.
    GUEST_TID.load(Ordering::SeqCst) == unsafe { GetCurrentThreadId() }
}

/// Prepares the current thread for guest code (crash reporting).
pub fn enter_guest_thread() {
    IS_GUEST.with(|g| g.set(true));
    // Leave room for the crash handler when the guest overflows its stack.
    let mut guarantee: u32 = 64 * 1024;
    // SAFETY: valid in/out pointer.
    unsafe { SetThreadStackGuarantee(&mut guarantee) };
}

/// Exit code set by `exit()` on a secondary guest thread (bit 32 = set).
static EXIT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// `exit()` or a fatal error on a secondary thread ends the whole program.
pub fn exit_from_worker(code: i32) {
    EXIT.store(1 << 32 | (code & 0xFF) as u64, Ordering::SeqCst);
}

const DEFAULT_STACK: usize = 8 << 20;

struct Start {
    entry: usize,
    inits: Vec<usize>,
    argc: i32,
    argv: usize,
    envp: usize,
    apple: usize,
}

type GuestMain = extern "sysv64" fn(i32, usize, usize, usize) -> i32;
type GuestInit = extern "sysv64" fn(i32, usize, usize, usize);

unsafe extern "system" fn guest_thread(p: *mut c_void) -> u32 {
    // SAFETY: `p` is the `Start` owned by `run_image`, which waits for this thread.
    let st = &*(p as *const Start);
    GUEST_TID.store(GetCurrentThreadId(), Ordering::SeqCst);
    enter_guest_thread();
    objc::run_load_methods();
    for &f in &st.inits {
        // SAFETY: initializer address inside the mapped image (validated by the loader).
        let f: GuestInit = std::mem::transmute(f);
        f(st.argc, st.argv, st.envp, st.apple);
    }
    // SAFETY: LC_MAIN entry inside the mapped image.
    let main: GuestMain = std::mem::transmute(st.entry);
    let r = main(st.argc, st.argv, st.envp, st.apple);
    misc::s_exit(r)
}

unsafe extern "system" fn veh(info: *mut EXCEPTION_POINTERS) -> i32 {
    const CONTINUE_SEARCH: i32 = 0;
    if info.is_null() {
        return CONTINUE_SEARCH;
    }
    // A call into arm64 code: continue in the interpreter, with the arguments still in place.
    {
        let rec = &*(*info).ExceptionRecord;
        if rec.ExceptionCode as u32 == 0xC000_0005 && rec.NumberParameters >= 2 && rec.ExceptionInformation[0] == 8 && super::arm::active() && super::arm::image_of(rec.ExceptionInformation[1] as u64).is_some() {
            let ctx = &mut *(*info).ContextRecord;
            ctx.R11 = rec.ExceptionInformation[1] as u64;
            ctx.Rip = super::arm::arm_entry as *const () as u64;
            return -1;
        }
    }
    // The first touch of a very large mapping: the memory is committed now.
    {
        let rec = &*(*info).ExceptionRecord;
        if rec.ExceptionCode as u32 == 0xC000_0005 && rec.NumberParameters >= 2 && rec.ExceptionInformation[0] <= 1 && super::shims::vm_touch(rec.ExceptionInformation[1]) {
            return -1;
        }
    }
    if !IS_GUEST.try_with(|g| g.get()).unwrap_or(false) {
        return CONTINUE_SEARCH;
    }
    // SAFETY: the OS passes valid exception/context records.
    let rec = &*(*info).ExceptionRecord;
    let ctx = &*(*info).ContextRecord;
    let code = rec.ExceptionCode as u32;
    if code == 0xC000_0005 && rec.NumberParameters >= 2 && rec.ExceptionInformation[0] == 8 {
        if let Some((handler, name)) = crate::macrt::loader::trap_target(rec.ExceptionInformation[1]) {
            let ctx = &mut *(*info).ContextRecord;
            ctx.Rip = handler as u64;
            ctx.Rdi = name as u64;
            return -1; // go on there
        }
    }
    let (what, exit) = match code {
        0xC000_0005 => ("Speicherzugriffsfehler (Segmentation fault)", 139),
        0xC000_001D | 0xC000_0096 => ("Ungültiger Maschinenbefehl (Illegal instruction)", 132),
        0xC000_0094 | 0xC000_0095 => ("Division durch null (Floating point exception)", 136),
        0xC000_008E | 0xC000_0090 | 0xC000_0091 | 0xC000_0093 => ("Gleitkommafehler (Floating point exception)", 136),
        0x8000_0003 => ("Haltepunkt/Abbruch (Trace/BPT trap)", 133),
        0xC000_00FD => ("Stapelüberlauf (Stack overflow)", 139),
        0xC000_0006 => ("Seitenfehler beim Einlesen (Bus error)", 138),
        _ => return CONTINUE_SEARCH,
    };
    let rip = ctx.Rip as usize;
    if std::env::var_os("MACHDOCK_MACRT_BT").is_some() {
        eprintln!("{}", std::backtrace::Backtrace::force_capture());
    }
    let place = if let Some((file, sym, off)) = images::describe_addr(rip) {
        format!("im macOS-Programm bei {file}: {sym}+0x{off:x}")
    } else if let Some(at) = super::arm::stepping() {
        format!("im macOS-Programm bei {at}")
    } else {
        format!(
            "außerhalb des Programms bei 0x{rip:x} (vermutlich in einer Machdock-Laufzeitfunktion, z. B. durch einen ungültigen Zeiger)"
        )
    };
    let detail = if code == 0xC000_0005 && rec.NumberParameters >= 2 {
        let kind = match rec.ExceptionInformation[0] {
            0 => "Lesen",
            1 => "Schreiben",
            8 => "Ausführen",
            _ => "Zugriff",
        };
        format!(", {kind} an Adresse 0x{:x}", rec.ExceptionInformation[1])
    } else {
        String::new()
    };
    misc::report_fatal(&format!("Machdock-Runtime: {what} {place}{detail} – Programm beendet."));
    if std::env::var_os("MACHDOCK_MACRT_TRACE").is_some() {
        // SAFETY: handle of our own program file.
        let own = unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null()) } as usize;
        eprintln!("[macrt] stelle {} machdock+0x{:x}", offset(rip), rip.wrapping_sub(own));
        eprintln!("[macrt] rax={:x} rbx={:x} rcx={:x} rdx={:x} rsi={:x} rdi={:x}", ctx.Rax, ctx.Rbx, ctx.Rcx, ctx.Rdx, ctx.Rsi, ctx.Rdi);
        for (n, v) in [("rax", ctx.Rax), ("rbx", ctx.Rbx), ("rdi", ctx.Rdi), ("rsi", ctx.Rsi), ("r12", ctx.R12), ("r13", ctx.R13), ("r14", ctx.R14), ("r15", ctx.R15)] {
            describe_word(n, v as usize);
        }
        if let Some(at) = std::env::var("MACHDOCK_MACRT_FRAME").ok() {
            locals_of(ctx.Rbp as usize, ctx.Rsp as usize, &at);
        }
        stack_trace(ctx.Rsp as usize);
    }
    shims::stdio::try_flush_all();
    misc::guest_exit(exit)
}

/// Debugging aid: offset inside its image.
fn offset(a: usize) -> String {
    images::images(|l| l.iter().find(|i| a >= i.base && a < i.base + i.size).map_or(String::new(), |i| format!("@{:x}", a - i.base)))
}

/// Debugging aid: where a register points to and the words there.
fn describe_word(name: &str, v: usize) {
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    let mut w = [0usize; 12];
    if v < 0x10000 {
        return;
    }
    // SAFETY: reads through the kernel, which reports unreadable addresses.
    let ok = unsafe { ReadProcessMemory(usize::MAX as *mut _, (v - 32) as *const _, w.as_mut_ptr().cast(), 96, std::ptr::null_mut()) } != 0;
    if ok {
        let at = |x: usize| super::images::describe_addr(x).map(|(f, s, o)| format!("{x:x}={f}:{s}+{o:x}")).unwrap_or(format!("{x:x}"));
        eprintln!("[macrt] {name} {}: -32: {}", at(v), w.iter().map(|x| at(*x)).collect::<Vec<_>>().join(" "));
    }
}

/// Debugging aid (MACHDOCK_MACRT_FRAME=offset): what the locals of the function at that return address point to.
fn locals_of(mut bp: usize, sp: usize, want: &str) {
    let (mut lo, mut hi) = (0usize, 0usize);
    // SAFETY: reports the bounds of the calling thread's stack.
    unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadStackLimits(&mut lo, &mut hi) };
    for _ in 0..60 {
        if bp < sp || bp + 16 > hi || bp % 8 != 0 {
            return;
        }
        // SAFETY: inside this thread's live stack.
        let (up, ret) = unsafe { (*(bp as *const usize), *((bp + 8) as *const usize)) };
        if offset(ret) == format!("@{want}") && up > bp && up < hi {
            for i in 1..=24 {
                // SAFETY: as above.
                let v = unsafe { *((up - i * 8) as *const usize) };
                describe_word(&format!("-{}(rbp)", i * 8), v);
            }
            return;
        }
        bp = up;
    }
}

/// Debugging aid (MACHDOCK_MACRT_TRACE): return addresses into guest images on the stack.
pub fn stack_trace(rsp: usize) {
    let mut shown = 0;
    let (mut lo, mut hi) = (0usize, 0usize);
    // SAFETY: reports the bounds of the calling thread's stack.
    unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadStackLimits(&mut lo, &mut hi) };
    if !(lo..hi).contains(&rsp) {
        return;
    }
    // MACHDOCK_MACRT_STACK: number of entries to print, for long recursions
    let most: usize = std::env::var("MACHDOCK_MACRT_STACK").ok().and_then(|v| v.parse().ok()).unwrap_or(80);
    eprintln!("[macrt] Stapel: {} KB belegt", (hi - rsp) / 1024);
    for i in 0..((hi - rsp) / 8).min(most * 19) {
        // SAFETY: between the live stack pointer and the top of this thread's stack.
        let v = unsafe { *((rsp + i * 8) as *const usize) };
        if let Some((f, s, o)) = images::describe_addr(v) {
            eprintln!("[macrt]   {} {f}: {s}+0x{o:x} [{i}]", offset(v));
            shown += 1;
            if shown >= most {
                break;
            }
        }
    }
}

fn guest_env() -> Vec<CString> {
    let mut env: Vec<(String, String)> = std::env::vars_os()
        .map(|(k, v)| (k.to_string_lossy().into_owned(), v.to_string_lossy().into_owned()))
        .filter(|(k, _)| !k.is_empty() && !k.starts_with('='))
        .collect();
    let has = |env: &Vec<(String, String)>, k: &str| env.iter().any(|(a, _)| a.eq_ignore_ascii_case(k));
    if !has(&env, "HOME")
        && let Ok(h) = std::env::var("USERPROFILE") {
            env.push(("HOME".into(), h));
        }
    if !has(&env, "USER")
        && let Ok(u) = std::env::var("USERNAME") {
            env.push(("USER".into(), u));
        }
    if !has(&env, "TMPDIR") {
        env.push(("TMPDIR".into(), std::env::temp_dir().to_string_lossy().into_owned()));
    }
    env.into_iter().filter_map(|(k, v)| CString::new(format!("{k}={v}")).ok()).collect()
}

fn misc_threads() -> usize {
    shims::darwin::LIVE.load(Ordering::SeqCst)
}

pub fn run_image(m: &MachO, fx: &Fixups, binary: &Path, args: &[String]) -> Result<i32> {
    let _g = RUN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let exec_path = binary.to_string_lossy().into_owned();
    shims::init(&exec_path, guest_env());
    objc::init_runtime();

    let loaded = match images::load_process(m, fx, binary, crate::macrt::arm::sig::note(file!(), stringify!(misc::s_unsupported), misc::s_unsupported as *const () as usize)) {
        Ok(l) => l,
        Err(e) => {
            images::clear();
            objc::teardown();
            shims::teardown();
            return Err(e);
        }
    };
    let Some(entry) = loaded.last().map(|l| l.entry) else { bail!("Das Programm wurde nicht geladen") };
    shims::with(|s| s.terminators = loaded.iter().flat_map(|l| l.terminators.iter().rev().copied()).collect());

    // argv / envp / apple
    let mut argv_c: Vec<CString> = Vec::with_capacity(args.len() + 1);
    argv_c.push(CString::new(exec_path.replace('\0', "")).unwrap_or_default());
    for a in args {
        argv_c.push(CString::new(a.replace('\0', "")).unwrap_or_default());
    }
    let mut argv: Vec<usize> = argv_c.iter().map(|c| c.as_ptr() as usize).collect();
    argv.push(0);
    let apple_c = [CString::new(format!("executable_path={}", exec_path.replace('\0', ""))).unwrap_or_default()];
    let apple: Vec<usize> = vec![apple_c[0].as_ptr() as usize, 0];
    misc::set_args(argv_c.len() as i32, argv.as_ptr() as usize);
    let envp = misc::ENVIRON.get();

    GUEST_TID.store(0, Ordering::SeqCst);

    let start = Box::new(Start {
        entry,
        inits: loaded.iter().flat_map(|l| l.initializers.iter().copied()).collect(),
        argc: argv_c.len() as i32,
        argv: argv.as_ptr() as usize,
        envp,
        apple: apple.as_ptr() as usize,
    });
    let stack = match m.entry {
        Entry::Main { stacksize, .. } if stacksize as usize > DEFAULT_STACK => (stacksize as usize).min(1 << 30),
        _ => DEFAULT_STACK,
    };

    // SAFETY: registering a process-wide handler that only acts on the guest thread.
    let handler = unsafe { AddVectoredExceptionHandler(1, Some(veh)) };
    let mut tid = 0u32;
    // SAFETY: `start` outlives the thread (we wait for it below).
    let h = unsafe {
        CreateThread(
            std::ptr::null(),
            stack,
            Some(guest_thread),
            &*start as *const Start as *const c_void,
            STACK_SIZE_PARAM_IS_A_RESERVATION,
            &mut tid,
        )
    };
    #[cfg(debug_assertions)]
    super::sampler::start(tid);
    let result = if h.is_null() {
        Err(anyhow::anyhow!("Programm-Thread konnte nicht gestartet werden"))
    } else {
        let mut code = 0u32;
        // SAFETY: valid thread handle owned by us.
        unsafe {
            let mut w = WaitForSingleObject(h, 50);
            while w == WAIT_TIMEOUT && EXIT.load(Ordering::SeqCst) == 0 {
                w = WaitForSingleObject(h, 50);
            }
            let ok = GetExitCodeThread(h, &mut code);
            let worker = EXIT.load(Ordering::SeqCst);
            if worker != 0 {
                code = worker as u32;
                w = WAIT_OBJECT_0;
            }
            CloseHandle(h);
            if w != WAIT_OBJECT_0 || ok == 0 {
                Err(anyhow::anyhow!("Warten auf das Programm ist fehlgeschlagen"))
            } else {
                Ok(code as i32)
            }
        }
    };
    objc::dispatch::reset();
    let until = std::time::Instant::now() + std::time::Duration::from_millis(200);
    while misc_threads() > 0 && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    if EXIT.swap(0, Ordering::SeqCst) != 0 || misc_threads() > 0 {
        // Guest threads are still running: their code and data must stay mapped.
        std::mem::forget(loaded);
        std::mem::forget(start);
        std::mem::forget(argv_c);
        return result;
    }
    if !handler.is_null() {
        // SAFETY: handle returned by AddVectoredExceptionHandler.
        unsafe { RemoveVectoredExceptionHandler(handler) };
    }
    GUEST_TID.store(0, Ordering::SeqCst);
    objc::teardown();
    shims::teardown();
    images::clear();
    drop(loaded);
    drop(start);
    drop(argv_c);
    if let Err(e) = &result {
        bail!("{e}");
    }
    result
}

/// Places of the program that are on the stack right now, newest first (for messages).
pub fn guest_callers() -> String {
    let x = 0usize;
    let from = &x as *const usize as usize;
    let mut hi = 0usize;
    // SAFETY: reads the stack base from the thread block and then only this thread's stack.
    unsafe {
        std::arch::asm!("mov {}, gs:[8]", out(reg) hi);
        (from..hi.saturating_sub(8).min(from + 16384)).step_by(8).filter_map(|p| images::describe_addr((p as *const usize).read_volatile())).take(12).map(|(f, s, o)| format!("{f}:{s}+{o:x}")).collect::<Vec<_>>().join(" < ")
    }
}
