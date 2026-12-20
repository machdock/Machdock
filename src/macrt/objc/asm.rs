//! objc_msgSend family and variadic method entry points (naked trampolines).
//!
//! Every send trampoline spills all argument registers (rdi..r9, rax = vector-register
//! count for variadic callees, xmm0-7), asks Rust for the implementation, restores the
//! registers (with the possibly forwarded receiver) and tail-jumps to the method.
#![allow(non_snake_case)]

use super::{lookup_normal, lookup_super, lookup_super2};
use crate::macrt::shims::fmt::VaList;

macro_rules! save_regs {
    () => {
        concat!(
            "push rbp\n",
            "mov rbp, rsp\n",
            "sub rsp, 192\n",
            "mov [rsp], rdi\n",
            "mov [rsp+8], rsi\n",
            "mov [rsp+16], rdx\n",
            "mov [rsp+24], rcx\n",
            "mov [rsp+32], r8\n",
            "mov [rsp+40], r9\n",
            "mov [rsp+48], rax\n",
            "movaps [rsp+64], xmm0\n",
            "movaps [rsp+80], xmm1\n",
            "movaps [rsp+96], xmm2\n",
            "movaps [rsp+112], xmm3\n",
            "movaps [rsp+128], xmm4\n",
            "movaps [rsp+144], xmm5\n",
            "movaps [rsp+160], xmm6\n",
            "movaps [rsp+176], xmm7\n",
        )
    };
}

macro_rules! restore_tail {
    () => {
        concat!(
            "mov rcx, [rsp+24]\n",
            "mov r8, [rsp+32]\n",
            "mov r9, [rsp+40]\n",
            "movaps xmm0, [rsp+64]\n",
            "movaps xmm1, [rsp+80]\n",
            "movaps xmm2, [rsp+96]\n",
            "movaps xmm3, [rsp+112]\n",
            "movaps xmm4, [rsp+128]\n",
            "movaps xmm5, [rsp+144]\n",
            "movaps xmm6, [rsp+160]\n",
            "movaps xmm7, [rsp+176]\n",
            "mov rax, [rsp+48]\n",
            "leave\n",
            "jmp r11\n",
        )
    };
}

/// `id objc_msgSend(id self, SEL op, ...)`
#[unsafe(naked)]
pub unsafe extern "sysv64" fn objc_msgSend() {
    core::arch::naked_asm!(
        "test rdi, rdi",
        "jz 2f",
        save_regs!(),
        "call {lookup}",
        "mov r11, rax",
        "mov rdi, rdx",
        "mov rsi, [rsp+8]",
        "mov rdx, [rsp+16]",
        restore_tail!(),
        "2:",
        "xor eax, eax",
        "xor edx, edx",
        "xorps xmm0, xmm0",
        "xorps xmm1, xmm1",
        "ret",
        lookup = sym lookup_normal,
    );
}

/// x87 return (`long double`); nil returns 0.0 in st0.
#[unsafe(naked)]
pub unsafe extern "sysv64" fn objc_msgSend_fpret() {
    core::arch::naked_asm!(
        "test rdi, rdi",
        "jz 2f",
        save_regs!(),
        "call {lookup}",
        "mov r11, rax",
        "mov rdi, rdx",
        "mov rsi, [rsp+8]",
        "mov rdx, [rsp+16]",
        restore_tail!(),
        "2:",
        "xor eax, eax",
        "xor edx, edx",
        "fldz",
        "ret",
        lookup = sym lookup_normal,
    );
}

#[unsafe(naked)]
pub unsafe extern "sysv64" fn objc_msgSend_fp2ret() {
    core::arch::naked_asm!(
        "test rdi, rdi",
        "jz 2f",
        save_regs!(),
        "call {lookup}",
        "mov r11, rax",
        "mov rdi, rdx",
        "mov rsi, [rsp+8]",
        "mov rdx, [rsp+16]",
        restore_tail!(),
        "2:",
        "xor eax, eax",
        "xor edx, edx",
        "fldz",
        "fldz",
        "ret",
        lookup = sym lookup_normal,
    );
}

/// `void objc_msgSend_stret(void *ret, id self, SEL op, ...)`
#[unsafe(naked)]
pub unsafe extern "sysv64" fn objc_msgSend_stret() {
    core::arch::naked_asm!(
        "test rsi, rsi",
        "jz 2f",
        save_regs!(),
        "mov rdi, rsi",
        "mov rsi, rdx",
        "call {lookup}",
        "mov r11, rax",
        "mov rsi, rdx",
        "mov rdi, [rsp]",
        "mov rdx, [rsp+16]",
        restore_tail!(),
        "2:",
        "mov rax, rdi",
        "ret",
        lookup = sym lookup_normal,
    );
}

macro_rules! super_send {
    ($name:ident, $lookup:path) => {
        /// `objc_msgSendSuper[2](struct objc_super *sup, SEL op, ...)`
        #[unsafe(naked)]
        pub unsafe extern "sysv64" fn $name() {
            core::arch::naked_asm!(
                save_regs!(),
                "call {lookup}",
                "mov r11, rax",
                "mov rdi, rdx",
                "mov rsi, [rsp+8]",
                "mov rdx, [rsp+16]",
                restore_tail!(),
                lookup = sym $lookup,
            );
        }
    };
}
super_send!(objc_msgSendSuper, lookup_super);
super_send!(objc_msgSendSuper2, lookup_super2);

macro_rules! super_send_stret {
    ($name:ident, $lookup:path) => {
        /// `objc_msgSendSuper[2]_stret(void *ret, struct objc_super *sup, SEL op, ...)`
        #[unsafe(naked)]
        pub unsafe extern "sysv64" fn $name() {
            core::arch::naked_asm!(
                save_regs!(),
                "mov rdi, rsi",
                "mov rsi, rdx",
                "call {lookup}",
                "mov r11, rax",
                "mov rsi, rdx",
                "mov rdi, [rsp]",
                "mov rdx, [rsp+16]",
                restore_tail!(),
                lookup = sym $lookup,
            );
        }
    };
}
super_send_stret!(objc_msgSendSuper_stret, lookup_super);
super_send_stret!(objc_msgSendSuper2_stret, lookup_super2);

// ---------------------------------------------------------------- variadic methods

/// Entered from the variadic trampolines: `fixed` = spilled rdi..r9, `va` positioned
/// after the fixed arguments.
extern "sysv64" fn va_dispatch(kind: u32, fixed: *const u64, va: *mut VaList) -> u64 {
    // SAFETY: built by the trampoline on its own frame (6 slots + va_list).
    unsafe {
        let fixed = std::slice::from_raw_parts(fixed, 6);
        super::foundation::va_call(kind, fixed, &mut *va)
    }
}

macro_rules! va_entry {
    ($name:ident, $kind:expr, $nfixed:expr) => {
        /// Variadic Objective-C entry point (see `va_dispatch`).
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

use super::foundation::{
    VK_APPEND_FORMAT, VK_ARRAY_WITH_OBJECTS, VK_DICT_WITH_OBJECTS_KEYS, VK_EXC_RAISE, VK_INIT_WITH_FORMAT, VK_NSLOG,
    VK_STR_APPENDING_FORMAT, VK_STR_WITH_FORMAT, VK_INIT_ARRAY_OBJECTS, VK_INIT_PAIRS, VK_PREDICATE, VK_SET_OBJECTS,
};
va_entry!(t_nslog, VK_NSLOG, 1);
va_entry!(t_str_with_format, VK_STR_WITH_FORMAT, 3);
va_entry!(t_init_with_format, VK_INIT_WITH_FORMAT, 3);
va_entry!(t_str_appending_format, VK_STR_APPENDING_FORMAT, 3);
va_entry!(t_append_format, VK_APPEND_FORMAT, 3);
va_entry!(t_array_with_objects, VK_ARRAY_WITH_OBJECTS, 3);
va_entry!(t_init_array_objects, VK_INIT_ARRAY_OBJECTS, 3);
va_entry!(t_dict_with_objects_keys, VK_DICT_WITH_OBJECTS_KEYS, 3);
va_entry!(t_exc_make, VK_EXC_RAISE, 4);
/// `+raise:format:`: makes the exception, then throws it in place of this call.
#[unsafe(naked)]
pub unsafe extern "sysv64" fn t_exc_raise() {
    core::arch::naked_asm!(
        // the arguments on the stack have to be right above the return address again
        "sub rsp, 136",
        "xor r10d, r10d",
        "2:",
        "mov r11, [rsp + r10 * 8 + 144]",
        "mov [rsp + r10 * 8], r11",
        "inc r10",
        "cmp r10, 16",
        "jb 2b",
        "call {make}",
        "add rsp, 136",
        "mov rdi, rax",
        "jmp {throw}",
        make = sym t_exc_make,
        throw = sym t_ex_raise,
    )
}
/// `-raise`.
#[unsafe(naked)]
pub unsafe extern "sysv64" fn t_ex_raise() {
    core::arch::naked_asm!(
        "mov r11, [rip + {t}]",
        "test r11, r11",
        "jz {none}",
        "jmp r11",
        t = sym super::THROWER,
        none = sym super::foundation::ex_raise,
    )
}
va_entry!(t_predicate, VK_PREDICATE, 3);
va_entry!(t_init_pairs, VK_INIT_PAIRS, 3);
va_entry!(t_set_objects, VK_SET_OBJECTS, 3);

/// The kind of a variadic entry point, for callers that pass all variable arguments on the stack.
pub fn arm_variadic(addr: usize) -> Option<u32> {
    let table: [(usize, u32); 12] = [
        (t_nslog as *const () as usize, VK_NSLOG),
        (t_str_with_format as *const () as usize, VK_STR_WITH_FORMAT),
        (t_init_with_format as *const () as usize, VK_INIT_WITH_FORMAT),
        (t_str_appending_format as *const () as usize, VK_STR_APPENDING_FORMAT),
        (t_append_format as *const () as usize, VK_APPEND_FORMAT),
        (t_array_with_objects as *const () as usize, VK_ARRAY_WITH_OBJECTS),
        (t_init_array_objects as *const () as usize, VK_INIT_ARRAY_OBJECTS),
        (t_dict_with_objects_keys as *const () as usize, VK_DICT_WITH_OBJECTS_KEYS),
        (t_exc_make as *const () as usize, VK_EXC_RAISE),
        (t_predicate as *const () as usize, VK_PREDICATE),
        (t_init_pairs as *const () as usize, VK_INIT_PAIRS),
        (t_set_objects as *const () as usize, VK_SET_OBJECTS),
    ];
    table.iter().find(|t| t.0 == addr).map(|t| t.1)
}
