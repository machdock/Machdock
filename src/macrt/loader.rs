//! Maps a parsed x86_64 Mach-O image into this process and applies fixups.

use super::macho::{self, Fixups, Import, MachO, Target};
use anyhow::{Result, anyhow, bail};
use std::ffi::CString;
use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_NOACCESS, PAGE_PROTECTION_FLAGS,
    PAGE_READONLY, PAGE_READWRITE, VirtualAlloc, VirtualFree, VirtualProtect,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const PAGE: u64 = 0x1000;
const SG_READ_ONLY: u32 = 0x10;

/// A mapped guest image. Memory is released on drop.
pub struct Loaded {
    pub base: usize,
    pub size: usize,
    /// load address - unslid address
    pub slide: u64,
    pub entry: usize,
    pub initializers: Vec<usize>,
    pub terminators: Vec<usize>,
    traps: Option<TrapPage>,
}



impl Loaded {
    pub fn contains(&self, addr: usize) -> bool {
        addr >= self.base && addr < self.base + self.size
    }
}

impl Drop for Loaded {
    fn drop(&mut self) {
        // SAFETY: `base` was returned by VirtualAlloc and is released exactly once; the
        // guest thread has terminated before a Loaded is dropped.
        unsafe {
            VirtualFree(self.base as *mut _, 0, MEM_RELEASE);
        }
    }
}

/// Page with one small entry per unresolved import. Read as data an entry is an Objective-C
/// string constant with the symbol's name (most missing constants are such keys). Calling it
/// faults, since the page is not executable, and `trap_target` finds out what was called.
struct TrapPage {
    base: usize,
    _names: Vec<CString>,
}

impl Drop for TrapPage {
    fn drop(&mut self) {
        PAGES.lock().unwrap_or_else(|e| e.into_inner()).retain(|p| p.0 != self.base);
        // SAFETY: allocated with VirtualAlloc below, released once.
        unsafe {
            VirtualFree(self.base as *mut _, 0, MEM_RELEASE);
        }
    }
}

const STUB: usize = 64;
/// Pages of all images: base, size, handler.
static PAGES: std::sync::Mutex<Vec<(usize, usize, usize)>> = std::sync::Mutex::new(Vec::new());

/// For a call to a missing function: the handler and the name to give it.
pub fn trap_target(addr: usize) -> Option<(usize, usize)> {
    let g = PAGES.lock().unwrap_or_else(|e| e.into_inner());
    let &(base, _, handler) = g.iter().find(|p| addr >= p.0 && addr < p.0 + p.1)?;
    // SAFETY: entry of a live page, see `build_traps`.
    Some((handler, unsafe { *((base + (addr - base) / STUB * STUB + 48) as *const usize) }))
}

fn build_traps(names: &[String], handler: usize) -> Result<TrapPage> {
    let size = (names.len() * STUB).max(1).div_ceil(PAGE as usize) * PAGE as usize;
    // SAFETY: plain allocation call; result checked for null.
    let base = unsafe { VirtualAlloc(std::ptr::null(), size, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) } as usize;
    if base == 0 {
        bail!("Speicher für Import-Stubs konnte nicht reserviert werden");
    }
    let page = TrapPage {
        base,
        _names: names.iter().map(|n| CString::new(n.replace('\0', "")).unwrap_or_default()).collect(),
    };
    for (i, name) in page._names.iter().enumerate() {
        let at = base + i * STUB;
        let t = name.to_string_lossy();
        let constant = ["NS", "k", "CK", "AV", "CA", "CI", "UT", "UN", "WK", "MK", "PK"].iter().any(|p| t.strip_prefix(p).is_some_and(|r| r.starts_with(|c: char| c.is_ascii_uppercase())));
        let isa = if constant { super::objc::resolve_symbol("___CFConstantStringClassReference").unwrap_or(0) } else { 0 };
        // pointer to the string record {isa, flags, characters, length} behind it
        let words = [if isa != 0 { at + 32 } else { 0 }, 0, 0, 0, isa, 0x7C8, name.as_ptr() as usize, name.as_bytes().len()];
        // SAFETY: base..base+size is our RW allocation and i*STUB+STUB <= size.
        unsafe { std::ptr::copy_nonoverlapping(words.as_ptr(), at as *mut usize, 8) };
    }
    PAGES.lock().unwrap_or_else(|e| e.into_inner()).push((base, size, handler));
    Ok(page)
}

pub fn trap_stub_addr(page_base: usize, index: usize) -> usize {
    page_base + index * STUB
}

/// How an import is satisfied.
pub enum Resolution {
    Addr(usize),
    /// Weak import we cannot provide: binds to NULL (like dyld).
    Null,
    /// Unknown: bind to a trap stub that reports the name.
    Trap,
}

fn is_mapped(seg: &macho::Segment) -> bool {
    seg.vmsize > 0 && !(seg.name == "__PAGEZERO" || (seg.initprot == 0 && seg.filesize == 0))
}

/// Thread-local variables: descriptors {thunk, key, offset} and their initial values.
fn register_thread_locals(m: &MachO, slide: u64, in_image: &dyn Fn(u64) -> bool) {
    let kind = |k: u32| m.sections.iter().filter(move |s| s.flags & 0xFF == k && s.size > 0);
    let Some(start) = kind(0x11).chain(kind(0x12)).map(|s| s.addr).min() else { return };
    let end = |k: u32| kind(k).map(|s| s.addr + s.size).max().unwrap_or(start);
    let (init, all) = (end(0x11) - start, end(0x12).max(end(0x11)) - start);
    for s in kind(0x13) {
        if !in_image(s.addr) || !in_image(s.addr + s.size - 8) || !in_image(start) || !in_image(start + all.saturating_sub(8)) || all > 1 << 24 {
            continue;
        }
        let at = |vm: u64| vm.wrapping_add(slide) as usize;
        // SAFETY: the descriptors lie in the image (checked), which is still writable.
        unsafe { super::shims::sysext::register_tlv(at(s.addr), s.size as usize, (at(start), init as usize, all as usize)) };
    }
}

pub fn load(
    m: &MachO,
    fx: &Fixups,
    resolve: &dyn Fn(&Import, u64) -> Resolution,
    trap_handler: usize,
    before_protect: &dyn Fn(usize, usize, u64) -> Result<()>,
) -> Result<Loaded> {
    let segs: Vec<&macho::Segment> = m.segments.iter().filter(|s| is_mapped(s)).collect();
    if segs.is_empty() {
        bail!("Das Programm enthält keine ladbaren Segmente");
    }
    let min_vm = segs.iter().map(|s| s.vmaddr).min().unwrap_or(0) & !(PAGE - 1);
    let max_vm = segs
        .iter()
        .map(|s| s.vmaddr.saturating_add(s.vmsize))
        .max()
        .unwrap_or(0)
        .checked_add(PAGE - 1)
        .ok_or_else(|| anyhow!("Ungültige Segmentadressen"))?
        & !(PAGE - 1);
    let size = max_vm - min_vm;
    if size == 0 || size > (2u64 << 30) {
        bail!("Unplausible Programmgröße ({size} Bytes)");
    }
    let size = size as usize;
    let arm = super::arm::mode();
    let extra = super::swiftrefs::room(m);

    // Try the preferred address first, otherwise let Windows choose (= slide).
    let force_slide = std::env::var_os("MACHDOCK_MACRT_FORCE_SLIDE").is_some();
    let mut base = 0usize;
    if !force_slide && min_vm != 0 {
        // SAFETY: requesting a fresh RW region at a hint address; null on failure.
        base = unsafe { VirtualAlloc(min_vm as usize as *const _, size + extra, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) } as usize;
    }
    if base == 0 && arm {
        // arm64 Swift code keeps only 36 bits of a class pointer: the classes of an image must lie below 64 GB
        base = super::arm::lowheap::pages(size + extra);
    }
    if base == 0 {
        // SAFETY: as above, any address.
        base = unsafe { VirtualAlloc(std::ptr::null(), size + extra, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) } as usize;
    }
    if base == 0 {
        bail!("Nicht genug Adressraum für das Programm ({} MiB)", size >> 20);
    }
    let slide = (base as u64).wrapping_sub(min_vm);
    let mut loaded = Loaded {
        base,
        size,
        slide,
        entry: 0,
        initializers: Vec::new(),
        terminators: Vec::new(),
        traps: None,
    };

    if arm {
        super::arm::add_image(base, size + extra);
    }

    // Copy segment contents.
    for s in &segs {
        let n = s.filesize.min(s.vmsize);
        if n == 0 {
            continue;
        }
        let src = macho::Rd(m.data).bytes(s.fileoff, n)?;
        let dst = base + (s.vmaddr - min_vm) as usize;
        // SAFETY: s.vmaddr..+vmsize lies inside [min_vm, max_vm) which is our allocation of
        // `size` bytes; n <= vmsize; source slice bounds were checked by Rd::bytes.
        unsafe { std::ptr::copy_nonoverlapping(src.as_ptr(), dst as *mut u8, n as usize) };
    }

    // Resolve imports.
    let mut values = Vec::with_capacity(fx.imports.len());
    let mut trap_names = Vec::new();
    let mut trap_idx = Vec::new();
    for imp in &fx.imports {
        match resolve(imp, slide) {
            Resolution::Addr(a) => values.push(a as u64),
            Resolution::Null => values.push(0),
            Resolution::Trap => {
                trap_idx.push(values.len());
                trap_names.push(super::display_name(&imp.name));
                values.push(0);
            }
        }
    }
    if !trap_names.is_empty() {
        let page = build_traps(&trap_names, trap_handler)?;
        for (k, &vi) in trap_idx.iter().enumerate() {
            values[vi] = trap_stub_addr(page.base, k) as u64;
        }
        loaded.traps = Some(page);
    }

    // Apply fixups.
    let in_image = |vm: u64| vm >= min_vm && vm.checked_add(8).is_some_and(|e| e <= max_vm);
    for &(vm, t) in &fx.fixups {
        if !in_image(vm) {
            bail!("Fixup-Adresse 0x{vm:x} liegt außerhalb des Programms");
        }
        let p = (base + (vm - min_vm) as usize) as *mut u64;
        // SAFETY: p points into our RW allocation with 8 bytes available (checked above);
        // unaligned access is used because Mach-O does not guarantee alignment.
        unsafe {
            let v = match t {
                Target::Rebase { target, high8 } => target.wrapping_add(slide) | ((high8 as u64) << 56),
                Target::RebaseAdd => p.read_unaligned().wrapping_add(slide),
                Target::Bind { import, addend } => {
                    let b = *values.get(import).ok_or_else(|| anyhow!("Ungültiger Import-Index"))?;
                    if b == 0 { 0 } else { b.wrapping_add(addend as u64) }
                }
            };
            p.write_unaligned(v);
        }
    }

    // Initializers / terminators (read after fixups, before protections change).
    let image_base = m.image_base();
    for sec in &m.sections {
        let ty = sec.flags & 0xFF;
        if ty != macho::S_MOD_INIT_FUNC_POINTERS && ty != macho::S_MOD_TERM_FUNC_POINTERS && ty != macho::S_INIT_FUNC_OFFSETS {
            continue;
        }
        if sec.size > 1 << 20 || !in_image(sec.addr) || sec.addr.saturating_add(sec.size) > max_vm {
            bail!("Ungültige Initialisierer-Section {}", sec.sectname);
        }
        let start = base + (sec.addr - min_vm) as usize;
        if ty == macho::S_INIT_FUNC_OFFSETS {
            for i in 0..(sec.size / 4) as usize {
                // SAFETY: inside the section, which lies inside our allocation (checked).
                let off = unsafe { ((start + i * 4) as *const u32).read_unaligned() } as u64;
                let vm = image_base.wrapping_add(off);
                if !in_image(vm) {
                    bail!("Initialisierer außerhalb des Programms");
                }
                loaded.initializers.push(base + (vm - min_vm) as usize);
            }
        } else {
            for i in 0..(sec.size / 8) as usize {
                // SAFETY: as above.
                let f = unsafe { ((start + i * 8) as *const u64).read_unaligned() } as usize;
                if f == 0 {
                    continue;
                }
                if !loaded.contains(f) {
                    bail!("Initialisierer zeigt außerhalb des Programms");
                }
                if ty == macho::S_MOD_TERM_FUNC_POINTERS {
                    loaded.terminators.push(f);
                } else {
                    loaded.initializers.push(f);
                }
            }
        }
    }

    // Entry point.
    if m.filetype == macho::MH_EXECUTE {
        let entry_vm = m.entry_vmaddr().ok_or_else(|| anyhow!("Einsprungpunkt (LC_MAIN) liegt in keinem ausführbaren Segment"))?;
        if !in_image(entry_vm) {
            bail!("Einsprungpunkt liegt außerhalb des Programms");
        }
        loaded.entry = base + (entry_vm - min_vm) as usize;
    }

    register_thread_locals(m, slide, &in_image);

    if extra != 0 {
        // SAFETY: our own allocation of size + extra bytes, still writable and not yet in use.
        super::swiftrefs::patch(m, unsafe { std::slice::from_raw_parts_mut(base as *mut u8, size + extra) }, min_vm, size);
        let mut old: PAGE_PROTECTION_FLAGS = 0;
        // SAFETY: the page-aligned room behind the image.
        unsafe { VirtualProtect((base + size) as *const _, extra, if arm { PAGE_READONLY } else { PAGE_EXECUTE_READ }, &mut old) };
    }

    // Runtime registration (Objective-C metadata) while the image is still writable.
    before_protect(base, size, slide)?;

    // Final protections.
    for s in &segs {
        let mut prot = s.initprot;
        if s.flags & SG_READ_ONLY != 0 {
            prot &= !2;
        }
        // arm64 code is read by the interpreter and must never run on this processor
        if arm {
            prot &= !4;
        }
        let flags = match (prot & 1 != 0, prot & 2 != 0, prot & 4 != 0) {
            (_, true, true) => PAGE_EXECUTE_READWRITE,
            (_, false, true) => PAGE_EXECUTE_READ,
            (_, true, false) => PAGE_READWRITE,
            (true, false, false) => PAGE_READONLY,
            (false, false, false) => PAGE_NOACCESS,
        };
        let start = (s.vmaddr - min_vm) & !(PAGE - 1);
        let end = (s.vmaddr - min_vm + s.vmsize).div_ceil(PAGE) * PAGE;
        let mut old: PAGE_PROTECTION_FLAGS = 0;
        // SAFETY: range is page-aligned and within our allocation.
        let ok = unsafe { VirtualProtect((base + start as usize) as *const _, (end - start) as usize, flags, &mut old) };
        if ok == 0 {
            bail!("Speicherschutz für Segment {} konnte nicht gesetzt werden", s.name);
        }
    }
    // SAFETY: flushing our own freshly written code range.
    unsafe { FlushInstructionCache(GetCurrentProcess(), base as *const _, size + extra) };
    Ok(loaded)
}
