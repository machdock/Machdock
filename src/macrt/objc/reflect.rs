//! Looking into classes at run time: instance variables, properties, methods and
//! protocols of the program's own classes, blocks as method implementations.

use super::*;
use std::sync::Mutex;

/// `class_ro_t` of a class that came with the program.
fn class_ro(cls: usize) -> Option<usize> {
    if cls == 0 || rt(|r| r.classes.get(&cls).is_none_or(|c| c.host)) {
        return None;
    }
    // SAFETY: registered class of a loaded image.
    let ro = unsafe { *((cls + 32) as *const usize) } & 0x0000_7FFF_FFFF_FFF8;
    (ro != 0).then_some(ro)
}
/// Entries of an `ivar_list_t` / `property_list_t` at `ro + at`.
fn entries(cls: usize, at: usize, least: usize) -> Vec<usize> {
    let Some(ro) = class_ro(cls) else { return Vec::new() };
    // SAFETY: lists of a registered class; the counts are limited.
    unsafe {
        let list = *((ro + at) as *const usize);
        if list == 0 {
            return Vec::new();
        }
        let (size, n) = ((*(list as *const u32) & 0xFFFC) as usize, *((list + 4) as *const u32) as usize);
        if size < least { Vec::new() } else { (0..n.min(100_000)).map(|i| list + 8 + i * size).collect() }
    }
}
fn ivars(cls: usize) -> Vec<usize> {
    entries(cls, 48, 32)
}
fn properties(cls: usize) -> Vec<usize> {
    entries(cls, 64, 16)
}
/// Null-terminated array in memory the program frees.
fn list(v: &[usize], n: *mut u32) -> usize {
    if !n.is_null() {
        // SAFETY: out parameter of the program.
        unsafe { *n = v.len() as u32 };
    }
    if v.is_empty() {
        return 0;
    }
    let p = shims::misc::s_malloc((v.len() + 1) * 8) as *mut usize;
    if p.is_null() {
        return 0;
    }
    // SAFETY: fresh block of that size.
    unsafe {
        std::ptr::copy_nonoverlapping(v.as_ptr(), p, v.len());
        *p.add(v.len()) = 0;
    }
    p as usize
}
fn word(p: usize, at: usize) -> usize {
    if p == 0 {
        return 0;
    }
    // SAFETY: entry of one of the lists above.
    unsafe { *((p + at) as *const usize) }
}
fn named(v: Vec<usize>, at: usize, name: *const u8) -> usize {
    // SAFETY: C strings of the program.
    let want = unsafe { shims::cstring_lossy(name) };
    v.into_iter().find(|e| unsafe { shims::cstring_lossy(word(*e, at) as *const u8) } == want).unwrap_or(0)
}
fn up(cls: usize) -> usize {
    rt(|r| r.classes.get(&cls).map_or(0, |c| c.sup))
}

extern "sysv64" fn copy_ivars(cls: usize, n: *mut u32) -> usize {
    list(&ivars(cls), n)
}
extern "sysv64" fn get_ivar(mut cls: usize, name: *const u8) -> usize {
    while cls != 0 && !name.is_null() {
        let e = named(ivars(cls), 8, name);
        if e != 0 {
            return e;
        }
        cls = up(cls);
    }
    0
}
extern "sysv64" fn ivar_offset(i: usize) -> isize {
    match word(i, 0) {
        0 => 0,
        // SAFETY: offset cell of the instance variable (32 bits are meaningful).
        p => unsafe { *(p as *const i32) as isize },
    }
}
extern "sysv64" fn ivar_name(i: usize) -> usize {
    word(i, 8)
}
extern "sysv64" fn ivar_types(i: usize) -> usize {
    word(i, 16)
}
extern "sysv64" fn get_ivar_value(o: Id, i: usize) -> Id {
    if o == 0 || i == 0 {
        return 0;
    }
    word(o, ivar_offset(i) as usize)
}
extern "sysv64" fn set_ivar_value(o: Id, i: usize, v: Id) {
    if o != 0 && i != 0 {
        // SAFETY: object-typed instance variable of this object.
        unsafe { *((o + ivar_offset(i) as usize) as *mut usize) = v };
    }
}
extern "sysv64" fn copy_properties(cls: usize, n: *mut u32) -> usize {
    list(&properties(cls), n)
}
extern "sysv64" fn get_property(mut cls: usize, name: *const u8) -> usize {
    while cls != 0 && !name.is_null() {
        let e = named(properties(cls), 0, name);
        if e != 0 {
            return e;
        }
        cls = up(cls);
    }
    0
}
extern "sysv64" fn property_name(p: usize) -> usize {
    word(p, 0)
}
extern "sysv64" fn property_attributes(p: usize) -> usize {
    word(p, 8)
}
extern "sysv64" fn copy_methods(cls: usize, n: *mut u32) -> usize {
    let mut sels: Vec<usize> = rt(|r| r.classes.get(&cls).map(|c| c.methods.keys().copied().collect()).unwrap_or_default());
    sels.sort_by_key(|s| sel_name(*s));
    list(&sels.iter().map(|s| cf::o_get_method(cls, *s)).collect::<Vec<_>>(), n)
}
extern "sysv64" fn copy_protocols(cls: usize, n: *mut u32) -> usize {
    let v: Vec<usize> = rt(|r| r.classes.get(&cls).map(|c| c.protocols.iter().filter_map(|p| r.protocols.get(p).copied()).collect()).unwrap_or_default());
    list(&v, n)
}
extern "sysv64" fn copy_classes(n: *mut u32) -> usize {
    let mut v: Vec<usize> = rt(|r| r.classes.iter().filter(|(_, c)| !c.meta && !c.missing).map(|(k, _)| *k).collect());
    v.sort_unstable();
    list(&v, n)
}
extern "sysv64" fn class_list(buf: *mut usize, max: i32) -> i32 {
    let v: Vec<usize> = rt(|r| r.classes.iter().filter(|(_, c)| !c.meta && !c.missing).map(|(k, _)| *k).collect());
    if !buf.is_null() {
        for (i, c) in v.iter().take(max.max(0) as usize).enumerate() {
            // SAFETY: the program's buffer holds `max` entries.
            unsafe { *buf.add(i) = *c };
        }
    }
    v.len() as i32
}
extern "sysv64" fn argument_count(m: usize) -> u32 {
    2 + sel_name(cf::o_method_name(m)).bytes().filter(|b| *b == b':').count() as u32
}

/// `block(self, args…)` as a method: one small piece of code per block.
extern "sysv64" fn imp_with_block(b: usize) -> usize {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_READWRITE, VirtualAlloc, VirtualProtect};
    if b == 0 {
        return 0;
    }
    let b = shims::darwin::s_block_copy(b);
    // mov rsi, rdi; mov rdi, block; mov r11, [rdi + 16]; jmp r11
    let mut c = vec![0x48, 0x89, 0xFE, 0x48, 0xBF];
    c.extend_from_slice(&b.to_le_bytes());
    c.extend_from_slice(&[0x4C, 0x8B, 0x5F, 0x10, 0x41, 0xFF, 0xE3]);
    // SAFETY: fresh page, written before it becomes executable.
    let p = unsafe {
        let p = VirtualAlloc(std::ptr::null(), 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) as *mut u8;
        if p.is_null() {
            return 0;
        }
        std::ptr::copy_nonoverlapping(c.as_ptr(), p, c.len());
        let mut old = 0;
        VirtualProtect(p as *const _, 4096, PAGE_EXECUTE_READ, &mut old);
        p as usize
    };
    BLOCKS.lock().unwrap_or_else(|e| e.into_inner()).push((p, b));
    p
}
static BLOCKS: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());
extern "sysv64" fn imp_block(p: usize) -> usize {
    BLOCKS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|b| b.0 == p).map_or(0, |b| b.1)
}
extern "sysv64" fn imp_remove(p: usize) -> i8 {
    // the few bytes of code stay, somebody may still hold them
    (imp_block(p) != 0) as i8
}

pub fn symbol(name: &str) -> Option<usize> {
    macro_rules! t {
        ($($($n:literal)|+ => $f:expr),* $(,)?) => {
            match name { $($($n)|+ => Some(crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize)),)* _ => None }
        };
    }
    t! {
        "class_copyIvarList" => copy_ivars, "class_getInstanceVariable" => get_ivar, "ivar_getOffset" => ivar_offset, "ivar_getName" => ivar_name,
        "ivar_getTypeEncoding" => ivar_types, "object_getIvar" => get_ivar_value, "object_setIvar" | "object_setIvarWithStrongDefault" => set_ivar_value,
        "class_copyPropertyList" => copy_properties, "class_getProperty" => get_property, "property_getName" => property_name,
        "property_getAttributes" => property_attributes, "class_copyMethodList" => copy_methods, "class_copyProtocolList" => copy_protocols,
        "objc_copyClassList" => copy_classes, "objc_getClassList" => class_list, "method_getNumberOfArguments" => argument_count,
        "imp_implementationWithBlock" => imp_with_block, "imp_getBlock" => imp_block, "imp_removeBlock" => imp_remove,
    }
}
