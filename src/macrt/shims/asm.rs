//! Hand-written entry points that cannot be expressed as ordinary sysv64 functions:
//! variadic printf-family trampolines and `___chkstk_darwin`.

use super::fmt::{VaList, format};
use super::{set_errno, with};

// Variadic kinds (index into `vcall`).
pub const K_PRINTF: u32 = 0;
pub const K_FPRINTF: u32 = 1;
pub const K_SPRINTF: u32 = 2;
pub const K_SNPRINTF: u32 = 3;
pub const K_DPRINTF: u32 = 4;
pub const K_ASPRINTF: u32 = 5;
pub const K_SPRINTF_CHK: u32 = 6;
pub const K_SNPRINTF_CHK: u32 = 7;
pub const K_WARN: u32 = 8;
pub const K_WARNX: u32 = 9;
pub const K_ERR: u32 = 10;
pub const K_ERRX: u32 = 11;
pub const K_SSCANF: u32 = 12;

/// Entered from the trampolines: `fixed` points at the spilled rdi..r9, `va` at a
/// va_list positioned after the fixed arguments.
extern "sysv64" fn va_dispatch(kind: u32, fixed: *const u64, va: *mut VaList) -> i64 {
    // SAFETY: the trampoline built `fixed` (6 slots) and `va` on its own stack frame.
    unsafe {
        let fixed = std::slice::from_raw_parts(fixed, 6);
        vcall(kind, fixed, &mut *va)
    }
}

/// Common implementation for both the variadic and the `v*` entry points.
/// SAFETY: `fixed` holds the fixed arguments for `kind`; `va` describes the rest.
pub unsafe fn vcall(kind: u32, fixed: &[u64], va: &mut VaList) -> i64 {
    if kind == K_SSCANF {
        return crate::macrt::objc::scan(fixed[0] as *const u8, fixed[1] as *const u8, va);
    }
    let mut out = Vec::new();
    let fmt_arg = match kind {
        K_PRINTF | K_WARN | K_WARNX => fixed[0],
        K_FPRINTF | K_SPRINTF | K_DPRINTF | K_ASPRINTF | K_ERR | K_ERRX => fixed[1],
        K_SNPRINTF => fixed[2],
        K_SPRINTF_CHK => fixed[3],
        K_SNPRINTF_CHK => fixed[4],
        _ => return -1,
    };
    let saved_errno = super::ERRNO.get();
    format(fmt_arg as usize as *const u8, va, &mut out);
    let n = out.len() as i64;
    match kind {
        K_PRINTF => super::stdio::file_write(super::STDOUTP.get(), &out).min(n).max(-1),
        K_FPRINTF => super::stdio::file_write(fixed[0] as usize, &out).min(n).max(-1),
        K_DPRINTF => match with(|s| s.fd_write(fixed[0] as i32, &out)) {
            Some(Ok(_)) => n,
            Some(Err(e)) => {
                set_errno(e);
                -1
            }
            None => -1,
        },
        K_SPRINTF | K_SPRINTF_CHK => {
            let buf = fixed[0] as usize as *mut u8;
            if kind == K_SPRINTF_CHK {
                let slen = fixed[2] as usize;
                if out.len() >= slen {
                    super::misc::chk_fail();
                }
            }
            std::ptr::copy_nonoverlapping(out.as_ptr(), buf, out.len());
            *buf.add(out.len()) = 0;
            n
        }
        K_SNPRINTF | K_SNPRINTF_CHK => {
            let buf = fixed[0] as usize as *mut u8;
            let cap = fixed[1] as usize;
            if kind == K_SNPRINTF_CHK && cap > fixed[3] as usize {
                super::misc::chk_fail();
            }
            if cap > 0 && !buf.is_null() {
                let k = out.len().min(cap - 1);
                std::ptr::copy_nonoverlapping(out.as_ptr(), buf, k);
                *buf.add(k) = 0;
            }
            n
        }
        K_ASPRINTF => {
            let ret = fixed[0] as usize as *mut *mut u8;
            let p = super::misc::s_malloc(out.len() + 1);
            if p.is_null() {
                if !ret.is_null() {
                    *ret = std::ptr::null_mut();
                }
                return -1;
            }
            std::ptr::copy_nonoverlapping(out.as_ptr(), p, out.len());
            *p.add(out.len()) = 0;
            *ret = p;
            n
        }
        K_WARN | K_WARNX | K_ERR | K_ERRX => {
            let prog = with(|s| s.progname.as_bytes().to_vec()).unwrap_or_default();
            let mut line = prog;
            line.extend_from_slice(b": ");
            line.extend_from_slice(&out);
            if kind == K_WARN || kind == K_ERR {
                line.extend_from_slice(b": ");
                line.extend_from_slice(super::string::strerror_text(saved_errno).as_bytes());
            }
            line.push(b'\n');
            super::stdio::file_write(super::STDERRP.get(), &line);
            if kind == K_ERR || kind == K_ERRX {
                super::misc::s_exit(fixed[0] as i32);
            }
            0
        }
        _ => -1,
    }
}

macro_rules! va_trampoline {
    ($name:ident, $kind:expr, $nfixed:expr) => {
        /// Variadic entry point: spills the SysV argument registers into a register
        /// save area, builds a `va_list` and calls `va_dispatch`.
        #[unsafe(naked)]
        pub unsafe extern "sysv64" fn $name() {
            core::arch::naked_asm!(
                "push rbp",
                "mov rbp, rsp",
                "sub rsp, 208",
                "mov [rsp], rdi",
                "mov [rsp+8], rsi",
                "mov [rsp+16], rdx",
                "mov [rsp+24], rcx",
                "mov [rsp+32], r8",
                "mov [rsp+40], r9",
                "movups [rsp+48], xmm0",
                "movups [rsp+64], xmm1",
                "movups [rsp+80], xmm2",
                "movups [rsp+96], xmm3",
                "movups [rsp+112], xmm4",
                "movups [rsp+128], xmm5",
                "movups [rsp+144], xmm6",
                "movups [rsp+160], xmm7",
                "mov dword ptr [rsp+176], {gp}",
                "mov dword ptr [rsp+180], 48",
                "lea rax, [rbp+16]",
                "mov [rsp+184], rax",
                "mov [rsp+192], rsp",
                "mov edi, {kind}",
                "mov rsi, rsp",
                "lea rdx, [rsp+176]",
                "call {disp}",
                "leave",
                "ret",
                gp = const ($nfixed * 8),
                kind = const $kind,
                disp = sym va_dispatch,
            );
        }
    };
}

va_trampoline!(t_printf, K_PRINTF, 1);
va_trampoline!(t_fprintf, K_FPRINTF, 2);
va_trampoline!(t_sprintf, K_SPRINTF, 2);
va_trampoline!(t_snprintf, K_SNPRINTF, 3);
va_trampoline!(t_dprintf, K_DPRINTF, 2);
va_trampoline!(t_asprintf, K_ASPRINTF, 2);
va_trampoline!(t_sprintf_chk, K_SPRINTF_CHK, 4);
va_trampoline!(t_snprintf_chk, K_SNPRINTF_CHK, 5);
va_trampoline!(t_warn, K_WARN, 1);
va_trampoline!(t_warnx, K_WARNX, 1);
va_trampoline!(t_err, K_ERR, 2);
va_trampoline!(t_errx, K_ERRX, 2);
va_trampoline!(t_sscanf, K_SSCANF, 2);

// ---- v* variants: receive a pointer to the caller's va_list ----

macro_rules! v_fn {
    ($name:ident, $kind:expr, ($($a:ident),*)) => {
        pub extern "sysv64" fn $name($($a: u64,)* va: *mut VaList) -> i64 {
            if va.is_null() {
                return -1;
            }
            // SAFETY: SysV `va_list` arguments are passed as a pointer to the tag struct.
            unsafe { vcall($kind, &[$($a,)* 0, 0, 0, 0, 0, 0], &mut *va) }
        }
    };
}

v_fn!(s_vprintf, K_PRINTF, (fmt));
v_fn!(s_vfprintf, K_FPRINTF, (f, fmt));
v_fn!(s_vsprintf, K_SPRINTF, (buf, fmt));
v_fn!(s_vsnprintf, K_SNPRINTF, (buf, n, fmt));
v_fn!(s_vdprintf, K_DPRINTF, (fd, fmt));
v_fn!(s_vasprintf, K_ASPRINTF, (ret, fmt));
v_fn!(s_vsprintf_chk, K_SPRINTF_CHK, (buf, flag, slen, fmt));
v_fn!(s_vsnprintf_chk, K_SNPRINTF_CHK, (buf, n, flag, slen, fmt));
v_fn!(s_vwarn, K_WARN, (fmt));
v_fn!(s_vwarnx, K_WARNX, (fmt));
v_fn!(s_verr, K_ERR, (code, fmt));
v_fn!(s_verrx, K_ERRX, (code, fmt));

/// `___chkstk_darwin`: probe every page between rsp and rsp-rax (rax = frame size),
/// preserving all registers. Windows grows the stack one guard page at a time, so
/// pages must be touched in order.
#[unsafe(naked)]
pub unsafe extern "sysv64" fn chkstk_darwin() {
    core::arch::naked_asm!(
        "push rcx",
        "push rax",
        "lea rcx, [rsp+24]",
        "cmp rax, 0x1000",
        "jb 3f",
        "2:",
        "sub rcx, 0x1000",
        "test qword ptr [rcx], rcx",
        "sub rax, 0x1000",
        "cmp rax, 0x1000",
        "ja 2b",
        "3:",
        "sub rcx, rax",
        "test qword ptr [rcx], rcx",
        "pop rax",
        "pop rcx",
        "ret",
    );
}
