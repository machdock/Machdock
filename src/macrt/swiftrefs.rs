//! Newer Swift compilers point at Objective-C protocols inside mangled type names with the
//! marker 0x0C. The Swift libraries we ship do not know it, so such a name is replaced by a
//! reference (marker 0x09) to a small function that looks up the spelled-out name.

use super::macho::MachO;
use std::sync::OnceLock;

/// The spelled-out name a function stands for, and the type once it was found.
struct Entry {
    name: usize,
    len: usize,
    found: OnceLock<usize>,
}

extern "sysv64" fn metadata(_args: *const usize, e: &'static Entry) -> usize {
    *e.found.get_or_init(|| {
        let Some(f) = super::images::find_symbol("_swift_getTypeByMangledNameInContext") else { return 0 };
        // SAFETY: the Swift runtime's function of that name; the name lives as long as the image.
        unsafe {
            let f: extern "sysv64" fn(usize, usize, usize, usize) -> usize = std::mem::transmute(f);
            f(e.name, e.len, 0, 0)
        }
    })
}

const THUNK: usize = 32;

fn rel(bytes: &[u8], at: usize) -> Option<usize> {
    let v = i32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?);
    at.checked_add_signed(v as isize)
}

/// Length of the reference that starts with this marker, or 1 for ordinary text.
fn step(b: u8) -> usize {
    match b {
        1..=0x17 => 5,
        0x18..=0x1F => 9,
        _ => 1,
    }
}

/// Names with a 0x0C reference: (offset, length, spelled-out bytes, places of references kept in them).
type Found = (usize, usize, Vec<u8>, Vec<(usize, usize)>);

fn spell(img: &[u8], start: usize, len: usize) -> Option<Found> {
    let (mut out, mut refs, mut p) = (Vec::new(), Vec::new(), start);
    while p < start + len {
        let n = step(img[p]);
        if img[p] == 0x0C {
            let rec = rel(img, p + 1)?;
            let name = rel(img, rec + 4)?;
            let text = &img[name..name + img.get(name..)?.iter().take(512).position(|&b| b == 0)?];
            out.extend_from_slice(text.strip_suffix(b"_p")?);
        } else {
            if n == 5 {
                refs.push((out.len() + 1, rel(img, p + 1)?));
            }
            out.extend_from_slice(img.get(p..p + n)?);
        }
        p += n;
    }
    Some((start, len, out, refs))
}

/// (start, length) of the names in this part of the image that have a 0x0C reference.
fn names(img: &[u8], (from, to): (usize, usize)) -> Vec<(usize, usize)> {
    let (mut all, mut p) = (Vec::new(), from);
    while p < to {
        let (start, mut hit) = (p, false);
        while p < to && img[p] != 0 {
            hit |= img[p] == 0x0C;
            p += step(img[p]);
        }
        if hit && p <= to {
            all.push((start, p - start));
        }
        p += 1;
    }
    all
}

fn sections(m: &MachO, min_vm: u64, size: usize) -> Vec<(usize, usize)> {
    let s = m.sections.iter().filter(|s| s.sectname == "__swift5_typeref" && s.addr >= min_vm);
    s.map(|s| ((s.addr - min_vm) as usize, (s.addr - min_vm).saturating_add(s.size) as usize)).filter(|r| r.1 <= size).collect()
}

/// Room needed behind the image.
pub fn room(m: &MachO) -> usize {
    let Some(s) = m.sections.iter().find(|s| s.sectname == "__swift5_typeref") else { return 0 };
    let Some(g) = m.segments.iter().find(|g| s.addr >= g.vmaddr && s.addr < g.vmaddr + g.vmsize) else { return 0 };
    let Ok(b) = super::macho::Rd(m.data).bytes(s.addr - g.vmaddr + g.fileoff, s.size) else { return 0 };
    // Every reference makes a name at most a few hundred bytes longer.
    let n: usize = names(b, (0, b.len())).iter().map(|n| n.1 * 100 + THUNK).sum();
    n.div_ceil(0x1000) * 0x1000
}

/// Rewrites the names. `img` is the image (writable) followed by the spare room.
pub fn patch(m: &MachO, img: &mut [u8], min_vm: u64, size: usize) {
    let base = img.as_ptr() as usize;
    let mut at = size;
    let all: Vec<Found> = sections(m, min_vm, size).into_iter().flat_map(|s| names(&img[..size], s)).filter_map(|(a, n)| spell(&img[..size], a, n)).collect();
    for (start, len, text, refs) in all {
        let need = THUNK + (text.len() + 16) / 16 * 16;
        if len < 5 || at + need > img.len() {
            continue;
        }
        let name = at + THUNK;
        img[name..name + text.len()].copy_from_slice(&text);
        for (p, target) in refs {
            let d = (target as i64 - (name + p) as i64) as i32;
            img[name + p..name + p + 4].copy_from_slice(&d.to_le_bytes());
        }
        let e = Box::leak(Box::new(Entry { name: base + name, len: text.len(), found: OnceLock::new() }));
        let mut code;
        if super::arm::mode() {
            // ldr x1, entry; ldr x16, metadata; br x16; the two addresses
            code = Vec::new();
            for insn in [0x5800_0061u32, 0x5800_0090, 0xD61F_0200] {
                code.extend_from_slice(&insn.to_le_bytes());
            }
            code.extend_from_slice(&(e as *const Entry as usize).to_le_bytes());
            code.extend_from_slice(&(metadata as *const () as usize).to_le_bytes());
        } else {
            // mov rsi, entry; mov rax, metadata; jmp rax
            code = vec![0x48, 0xBE];
            code.extend_from_slice(&(e as *const Entry as usize).to_le_bytes());
            code.extend_from_slice(&[0x48, 0xB8]);
            code.extend_from_slice(&(metadata as *const () as usize).to_le_bytes());
            code.extend_from_slice(&[0xFF, 0xE0]);
        }
        img[at..at + code.len()].copy_from_slice(&code);
        let r = start + len - 5;
        img[start..r].fill(0xFF);
        img[r] = 9;
        let d = (at as i64 - (r + 1) as i64) as i32;
        img[r + 1..r + 5].copy_from_slice(&d.to_le_bytes());
        at += need;
    }
}
