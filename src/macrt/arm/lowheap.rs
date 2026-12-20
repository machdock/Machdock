//! Memory below 64 GB for arm64 programs.
//!
//! Swift code for Apple's chips cuts the class pointer of an object down to 36 bits (the upper bits of
//! that word carry flags on a real Mac). Everything such a pointer can name — the images, the classes
//! of the runtime, and what the program allocates, since Swift builds classes there — therefore has to
//! lie below 64 GB. Addresses below 4 GB are avoided: Swift takes those for "no pointer".

use std::sync::Mutex;
use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_FREE, MEM_RELEASE, MEM_RESERVE, MEMORY_BASIC_INFORMATION, PAGE_READWRITE, VirtualAlloc, VirtualFree, VirtualQuery};

const LO: usize = 0x2_0000_0000;
const HI: usize = 0xF_0000_0000;
const CHUNK: usize = 4 << 20;
/// Blocks of 16, 32 … 1024 bytes, then 2 KiB, 4 KiB … 1 MiB (sizes include the 16 bytes in front).
const SMALL: usize = 64;
const CLASSES: usize = SMALL + 10;
const LARGE: usize = 1 << 63;

struct Heap {
    cursor: usize,
    bump: usize,
    end: usize,
    free: [usize; CLASSES],
}

static HEAP: Mutex<Heap> = Mutex::new(Heap { cursor: LO, bump: 0, end: 0, free: [0; CLASSES] });

pub fn contains(p: usize) -> bool {
    (LO..HI).contains(&p)
}

fn pages_at(h: &mut Heap, size: usize) -> usize {
    let size = size.next_multiple_of(0x1_0000);
    let mut wrapped = false;
    loop {
        if h.cursor + size > HI {
            if wrapped {
                return 0;
            }
            wrapped = true;
            h.cursor = LO;
        }
        // SAFETY: plain query and reservation of address space; results are checked.
        unsafe {
            let mut info: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
            let at = h.cursor;
            if VirtualQuery(at as *const _, &mut info, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) == 0 {
                return 0;
            }
            let region_end = info.BaseAddress as usize + info.RegionSize;
            if info.State != MEM_FREE || region_end < at + size {
                h.cursor = region_end.next_multiple_of(0x1_0000).max(at + 0x1_0000);
                continue;
            }
            let p = VirtualAlloc(at as *const _, size, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) as usize;
            h.cursor = at + size;
            if p != 0 {
                return p;
            }
        }
    }
}

/// Fresh zeroed pages below 64 GB (a multiple of 64 KiB), for an image. 0 if there is no room.
pub fn pages(size: usize) -> usize {
    pages_at(&mut HEAP.lock().unwrap_or_else(|e| e.into_inner()), size)
}

fn class_of(total: usize) -> (usize, usize) {
    if total <= 1024 {
        let c = total.div_ceil(16).max(1);
        (c - 1, c * 16)
    } else {
        let size = total.next_power_of_two();
        (SMALL + size.trailing_zeros() as usize - 11, size)
    }
}

/// `n` bytes, aligned to 16. Null if memory ran out.
pub fn alloc(n: usize, zero: bool) -> *mut u8 {
    let Some(total) = n.checked_add(16) else { return std::ptr::null_mut() };
    let mut h = HEAP.lock().unwrap_or_else(|e| e.into_inner());
    if total > 1 << 20 {
        let p = pages_at(&mut h, total);
        if p == 0 {
            return std::ptr::null_mut();
        }
        // SAFETY: fresh pages of at least `total` bytes.
        unsafe { (p as *mut usize).write(LARGE | total) };
        return (p + 16) as *mut u8;
    }
    let (class, size) = class_of(total);
    let mut p = h.free[class];
    let fresh = p == 0;
    if fresh {
        if h.bump + size > h.end {
            let c = pages_at(&mut h, CHUNK);
            if c == 0 {
                return std::ptr::null_mut();
            }
            h.bump = c;
            h.end = c + CHUNK;
        }
        p = h.bump;
        h.bump += size;
    } else {
        // SAFETY: a freed block holds the next free block of its class in its second word.
        h.free[class] = unsafe { ((p + 8) as *const usize).read() };
    }
    drop(h);
    // SAFETY: a block of `size` >= n + 16 bytes that belongs to nobody else.
    unsafe {
        (p as *mut usize).write(class);
        if zero && !fresh {
            std::ptr::write_bytes((p + 16) as *mut u8, 0, n);
        }
    }
    (p + 16) as *mut u8
}

/// Gives back what `alloc` returned.
///
/// # Safety
/// `p` must come from `alloc` and not be used afterwards.
pub unsafe fn free(p: *mut u8) {
    let block = p as usize - 16;
    let head = (block as *const usize).read();
    if head & LARGE != 0 {
        VirtualFree(block as *mut _, 0, MEM_RELEASE);
        return;
    }
    if head >= CLASSES {
        // not ours, or freed twice: leave it alone rather than corrupt the lists
        return;
    }
    let mut h = HEAP.lock().unwrap_or_else(|e| e.into_inner());
    (block as *mut usize).write(usize::MAX);
    ((block + 8) as *mut usize).write(h.free[head]);
    h.free[head] = block;
}

#[cfg(test)]
mod tests {
    #[test]
    fn arm_low_memory_stays_below_64_gb() {
        let mut all = Vec::new();
        for n in [1usize, 16, 17, 1000, 1024, 1025, 5000, 70_000, 1 << 20, 3 << 20] {
            let p = super::alloc(n, true);
            assert!(!p.is_null() && super::contains(p as usize) && p as usize % 16 == 0, "{n}");
            // SAFETY: n bytes of ours.
            unsafe {
                assert!(std::slice::from_raw_parts(p, n).iter().all(|b| *b == 0));
                std::ptr::write_bytes(p, 0xAB, n);
            }
            all.push((p, n));
        }
        for (p, _) in &all {
            // SAFETY: from `alloc`, not used again.
            unsafe { super::free(*p) };
        }
        let again = super::alloc(1000, true);
        assert_eq!(again, all[3].0);
        // SAFETY: 1000 bytes of ours.
        assert!(unsafe { std::slice::from_raw_parts(again, 1000) }.iter().all(|b| *b == 0));
        let img = super::pages(300_000);
        assert!(super::contains(img) && img % 0x1_0000 == 0);
    }
}
