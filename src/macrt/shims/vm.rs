//! Memory maps of the Mac program (`mmap`, `mprotect`, `munmap`, `vm_allocate` …) on `VirtualAlloc`.
//!
//! A Mac program reserves address space without using it (`PROT_NONE`), opens parts of it later, maps
//! over a part at a fixed address and gives back pieces of a mapping. Windows knows reserving and
//! committing; a reservation can only be released as a whole. So every mapping made here is a
//! reservation that is remembered: pieces given back are decommitted (the address space stays taken),
//! the whole is released when it is given back in one piece. Very large readable mappings are committed
//! page by page when they are first touched, as Windows charges committed memory at once.

use super::set_errno;
use super::sysext::fail;
use std::collections::BTreeMap;
use std::sync::Mutex;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_DECOMMIT, MEM_RELEASE, MEM_RESERVE, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_NOACCESS, PAGE_READONLY,
    PAGE_READWRITE, VirtualAlloc, VirtualFree, VirtualProtect, VirtualQuery,
};

const ENOMEM: i32 = 12;
const EINVAL: i32 = 22;
const MAP_FIXED: i32 = 0x10;
const MAP_ANON: i32 = 0x1000;
/// From this size on a mapping is committed when touched.
const LAZY_FROM: usize = 256 << 20;
const LAZY_STEP: usize = 2 << 20;

/// Reservations made here: start → size.
static MAPS: Mutex<BTreeMap<usize, usize>> = Mutex::new(BTreeMap::new());
/// Parts that are committed on first touch: start → (end, protection).
static LAZY: Mutex<BTreeMap<usize, (usize, u32)>> = Mutex::new(BTreeMap::new());

pub fn reset() {
    let maps = std::mem::take(&mut *MAPS.lock().unwrap_or_else(|e| e.into_inner()));
    LAZY.lock().unwrap_or_else(|e| e.into_inner()).clear();
    for (p, _) in maps {
        // SAFETY: a reservation of ours; the program that used it has ended.
        unsafe { VirtualFree(p as *mut _, 0, MEM_RELEASE) };
    }
}

fn protection(prot: i32) -> u32 {
    // arm64 code is interpreted, not run: its memory must not be executable for the processor
    let exec = prot & 4 != 0 && !crate::macrt::arm::mode();
    match (prot & 3, exec) {
        (0, false) => PAGE_NOACCESS,
        (0 | 1, true) => PAGE_EXECUTE_READ,
        (_, true) => PAGE_EXECUTE_READWRITE,
        (1, false) => PAGE_READONLY,
        _ => PAGE_READWRITE,
    }
}

/// The reservation `[p, p+len)` lies in, if it is one of ours.
fn owner(p: usize, len: usize) -> Option<(usize, usize)> {
    let m = MAPS.lock().unwrap_or_else(|e| e.into_inner());
    let (&b, &s) = m.range(..=p).next_back()?;
    (p.checked_add(len)? <= b + s).then_some((b, s))
}

fn lazy_remove(p: usize, end: usize) {
    let mut l = LAZY.lock().unwrap_or_else(|e| e.into_inner());
    let hit: Vec<(usize, (usize, u32))> = l.range(..end).filter(|(_, v)| v.0 > p).map(|(k, v)| (*k, *v)).collect();
    for (s, (e, prot)) in hit {
        l.remove(&s);
        if s < p {
            l.insert(s, (p, prot));
        }
        if e > end {
            l.insert(end, (e, prot));
        }
    }
}

/// Commits `[p, p+len)` with `prot`; large parts only when they are touched.
fn commit(p: usize, len: usize, prot: u32) -> bool {
    if prot == PAGE_NOACCESS {
        return true;
    }
    if len >= LAZY_FROM && prot == PAGE_READWRITE {
        lazy_remove(p, p + len);
        LAZY.lock().unwrap_or_else(|e| e.into_inner()).insert(p, (p + len, prot));
        return true;
    }
    // SAFETY: inside a reservation of ours.
    unsafe { !VirtualAlloc(p as *const _, len, MEM_COMMIT, prot).is_null() }
}

/// A touch of memory that is not there yet: commits it if it belongs to a large mapping. For the crash handler.
pub fn touch(addr: usize) -> bool {
    let Ok(l) = LAZY.try_lock() else { return false };
    let Some((&s, &(e, prot))) = l.range(..=addr).next_back() else { return false };
    if addr >= e {
        return false;
    }
    let from = (addr & !(LAZY_STEP - 1)).max(s);
    let to = ((addr & !(LAZY_STEP - 1)) + LAZY_STEP).min(e);
    // SAFETY: inside a reservation of ours. Pages already there keep their contents.
    unsafe {
        let mut at = from;
        let mut any = false;
        while at < to {
            let mut info: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
            if VirtualQuery(at as *const _, &mut info, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) == 0 {
                break;
            }
            let end = (info.BaseAddress as usize + info.RegionSize).min(to);
            if info.State == MEM_RESERVE {
                any |= !VirtualAlloc(at as *const _, end - at, MEM_COMMIT, prot).is_null();
            }
            at = end.max(at + 4096);
        }
        any
    }
}

/// Like a Mac: if the wished address is taken, the next free place above it.
fn reserve_above(hint: usize, len: usize) -> usize {
    let mut at = hint.next_multiple_of(0x1_0000);
    for _ in 0..4096 {
        if at.checked_add(len).is_none_or(|e| e > 0x7FFF_0000_0000) {
            break;
        }
        // SAFETY: plain query and reservation of address space; results are checked.
        unsafe {
            let mut m: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
            if VirtualQuery(at as *const _, &mut m, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) == 0 {
                break;
            }
            let end = m.BaseAddress as usize + m.RegionSize;
            if m.State == windows_sys::Win32::System::Memory::MEM_FREE && end >= at + len {
                let p = VirtualAlloc(at as *const _, len, MEM_RESERVE, PAGE_NOACCESS) as usize;
                if p != 0 {
                    return p;
                }
            }
            at = end.next_multiple_of(0x1_0000).max(at + 0x1_0000);
        }
    }
    0
}

pub extern "sysv64" fn mmap(addr: usize, len: usize, prot: i32, flags: i32, fd: i32, off: i64) -> usize {
    let len = len.max(1).next_multiple_of(4096);
    let anon = flags & MAP_ANON != 0;
    let want = protection(prot);
    let failed = |e: i32| {
        set_errno(e);
        usize::MAX
    };
    let base = if flags & MAP_FIXED != 0 && owner(addr, len).is_some() {
        if addr % 4096 != 0 {
            return failed(EINVAL);
        }
        // mapping over a part: what was there is gone
        lazy_remove(addr, addr + len);
        // SAFETY: inside a reservation of ours.
        unsafe { VirtualFree(addr as *mut _, len, MEM_DECOMMIT) };
        addr
    } else {
        let fixed = flags & MAP_FIXED != 0;
        if fixed && addr % 0x1_0000 != 0 {
            return failed(EINVAL);
        }
        // SAFETY: reserving address space; the result is checked.
        let mut p = if addr != 0 { unsafe { VirtualAlloc(addr.next_multiple_of(0x1_0000) as *const _, len, MEM_RESERVE, PAGE_NOACCESS) as usize } } else { 0 };
        if p == 0 && !fixed && addr != 0 {
            p = reserve_above(addr, len);
        }
        if p == 0 && !fixed {
            // SAFETY: as above, anywhere.
            p = unsafe { VirtualAlloc(std::ptr::null(), len, MEM_RESERVE, PAGE_NOACCESS) as usize };
        }
        if p == 0 {
            return failed(ENOMEM);
        }
        MAPS.lock().unwrap_or_else(|e| e.into_inner()).insert(p, len);
        p
    };
    let ok = if anon {
        commit(base, len, want)
    } else {
        // Files are read instead of mapped; changes do not reach them.
        // SAFETY: committed just before; inside a reservation of ours.
        unsafe {
            let mut old = 0;
            !VirtualAlloc(base as *const _, len, MEM_COMMIT, PAGE_READWRITE).is_null()
                && super::sysext::pread(fd, base as *mut u8, len, off) >= 0
                && (want == PAGE_READWRITE || VirtualProtect(base as *const _, len, want, &mut old) != 0)
        }
    };
    if !ok {
        munmap(base, len);
        return failed(ENOMEM);
    }
    base
}

pub extern "sysv64" fn munmap(p: usize, len: usize) -> i32 {
    let len = len.next_multiple_of(4096);
    match owner(p, len) {
        Some((b, s)) if b == p && s == len => {
            MAPS.lock().unwrap_or_else(|e| e.into_inner()).remove(&b);
            lazy_remove(p, p + len);
            // SAFETY: a whole reservation of ours.
            unsafe { VirtualFree(p as *mut _, 0, MEM_RELEASE) };
            0
        }
        Some(_) => {
            lazy_remove(p, p + len);
            // SAFETY: part of a reservation of ours; the address space stays taken.
            unsafe { VirtualFree(p as *mut _, len, MEM_DECOMMIT) };
            0
        }
        None => fail(EINVAL),
    }
}

pub extern "sysv64" fn mprotect(p: usize, len: usize, prot: i32) -> i32 {
    let len = len.next_multiple_of(4096);
    // Memory of the images and of malloc stays as it is.
    if len == 0 || owner(p, len).is_none() {
        return 0;
    }
    let want = protection(prot);
    if want != PAGE_NOACCESS && len >= LAZY_FROM {
        commit(p, len, want);
        return 0;
    }
    lazy_remove(p, p + len);
    // SAFETY: inside a reservation of ours.
    unsafe {
        if want != PAGE_NOACCESS {
            // also opens what was only reserved; pages already there keep their contents
            return if VirtualAlloc(p as *const _, len, MEM_COMMIT, want).is_null() { fail(ENOMEM) } else { 0 };
        }
        let (mut at, end) = (p, p + len);
        while at < end {
            let mut info: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
            if VirtualQuery(at as *const _, &mut info, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) == 0 {
                break;
            }
            let stop = (info.BaseAddress as usize + info.RegionSize).min(end);
            if info.State == MEM_COMMIT {
                let mut old = 0;
                VirtualProtect(at as *const _, stop - at, PAGE_NOACCESS, &mut old);
            }
            at = stop.max(at + 4096);
        }
    }
    0
}

/// `vm_allocate`: without `VM_FLAGS_ANYWHERE` (1) the caller names the address.
pub extern "sysv64" fn vm_allocate(_task: u32, out: *mut usize, n: usize, flags: i32) -> i32 {
    // SAFETY: in/out-pointer of the guest.
    let at = unsafe { *out };
    let mut p = usize::MAX;
    if flags & 1 == 0 && at != 0 && at % 4096 == 0 {
        p = mmap(at, n, 3, MAP_ANON | MAP_FIXED, -1, 0);
    }
    if p == usize::MAX {
        p = mmap(0, n, 3, MAP_ANON, -1, 0);
    }
    if p == usize::MAX {
        return 3; // KERN_NO_SPACE
    }
    // SAFETY: as above.
    unsafe { *out = p };
    0
}
pub extern "sysv64" fn vm_deallocate(_task: u32, p: usize, n: usize) -> i32 {
    munmap(p, n);
    0
}
pub extern "sysv64" fn vm_protect(_task: u32, p: usize, n: usize, _set_max: i32, prot: i32) -> i32 {
    if mprotect(p, n, prot) == 0 { 0 } else { 2 } // KERN_PROTECTION_FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_maps_reserve_open_and_give_back() {
        // reserve without access, open a part, map over another part
        let base = mmap(0, 8 << 20, 0, MAP_ANON | 2, -1, 0);
        assert!(base != usize::MAX && base % 0x1_0000 == 0);
        assert_eq!(mprotect(base + 0x4000, 0x8000, 3), 0);
        // SAFETY: opened just before.
        unsafe {
            *((base + 0x4000) as *mut u64) = 7;
            assert_eq!(mprotect(base + 0x4000, 0x4000, 1), 0);
            assert_eq!(mprotect(base + 0x4000, 0x4000, 3), 0);
            assert_eq!(*((base + 0x4000) as *const u64), 7);
            let fixed = mmap(base + 0x10_0000, 0x4000, 3, MAP_ANON | MAP_FIXED | 2, -1, 0);
            assert_eq!(fixed, base + 0x10_0000);
            *(fixed as *mut u64) = 9;
            // mapping over it again gives fresh, empty memory
            assert_eq!(mmap(fixed, 0x4000, 3, MAP_ANON | MAP_FIXED | 2, -1, 0), fixed);
            assert_eq!(*(fixed as *const u64), 0);
        }
        // giving back a piece keeps the rest
        assert_eq!(munmap(base, 0x4000), 0);
        assert!(owner(base + 0x4000, 0x4000).is_some());
        assert_eq!(munmap(base, 8 << 20), 0);
        assert!(owner(base, 1).is_none());
        // a very large mapping costs nothing until it is touched
        let big = mmap(0, 64 << 30, 3, MAP_ANON | 2, -1, 0);
        assert!(big != usize::MAX);
        assert!(touch(big + (5 << 30)));
        // SAFETY: committed by `touch`.
        unsafe { *((big + (5 << 30)) as *mut u64) = 1 };
        assert!(!touch(big + (64 << 30)));
        assert_eq!(munmap(big, 64 << 30), 0);
        // an address of the caller's choice
        let mut at = 0usize;
        assert_eq!(vm_allocate(0, &mut at, 0x4000, 1), 0);
        assert_eq!(vm_protect(0, at, 0x4000, 0, 1), 0);
        assert_eq!(vm_deallocate(0, at, 0x4000), 0);
    }
}

/// `mach_vm_region`: the mapping at or after `*addr`, with `VM_REGION_BASIC_INFO_64` (or less, as the caller has room).
pub extern "sysv64" fn vm_region(_task: u32, addr: *mut usize, size: *mut usize, _flavor: i32, info: *mut u32, count: *mut u32, object: *mut u32) -> i32 {
    // SAFETY: in/out-pointers of the guest; the queries only read the layout of the address space.
    unsafe {
        let mut at = *addr;
        loop {
            let mut m: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
            if VirtualQuery(at as *const _, &mut m, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) == 0 {
                return 1; // KERN_INVALID_ADDRESS
            }
            let (base, end) = (m.BaseAddress as usize, m.BaseAddress as usize + m.RegionSize);
            if m.State == windows_sys::Win32::System::Memory::MEM_FREE {
                at = end;
                continue;
            }
            let prot: u32 = if m.State != MEM_COMMIT {
                0
            } else {
                match m.Protect & 0xFF {
                    PAGE_READONLY => 1,
                    PAGE_READWRITE | 0x08 => 3,
                    PAGE_EXECUTE_READ | 0x10 => 5,
                    PAGE_EXECUTE_READWRITE | 0x80 => 7,
                    _ => 0,
                }
            };
            *addr = base;
            *size = end - base;
            if !object.is_null() {
                *object = 0;
            }
            if !info.is_null() && !count.is_null() {
                // protection, max_protection, inheritance (copy), shared, reserved, offset (2), behavior, wired
                let words = [prot, 7, 1, 0, 0, 0, 0, 0, 0];
                let n = (*count as usize).min(words.len());
                std::ptr::copy_nonoverlapping(words.as_ptr(), info, n);
                *count = n as u32;
            }
            return 0;
        }
    }
}
/// `getentropy`: up to 256 random bytes.
pub extern "sysv64" fn getentropy(p: *mut u8, n: usize) -> i32 {
    if n > 256 {
        return fail(5); // EIO
    }
    super::misc::s_arc4random_buf(p, n);
    0
}
