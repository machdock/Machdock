//! Function signatures, and moving arguments between the AArch64 (Apple) and System V calling conventions
//! when registers alone do not tell: structures such as rectangles travel in vector registers on one
//! side and in memory on the other.
//!
//! The signature of a function of the runtime is taken from its Rust type when it is registered
//! ([`note`]); that of a method of the program from its Objective-C type string ([`parse`]).

use super::cpu::Cpu;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// How one value is passed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum K {
    Void,
    /// Integer or pointer of this many bytes.
    I(u8),
    F,
    D,
    /// Structure of 1 to 4 doubles.
    Hfa(u8),
    /// Structure of integers, at most 16 bytes.
    Ints(u8),
    /// Any other structure, of this many bytes.
    Mem(u32),
    /// A `va_list` of the runtime's function: a structure on x86-64, a pointer to the arguments on arm64.
    Va,
}

#[derive(Debug, PartialEq)]
pub struct Sig {
    pub ret: K,
    pub args: Vec<K>,
}

impl Sig {
    /// Registers alone carry this signature correctly.
    fn plain(&self) -> bool {
        let simple = |k: &K| matches!(k, K::Void | K::I(_) | K::F | K::D);
        let ints = self.args.iter().filter(|k| matches!(k, K::I(_))).count();
        let floats = self.args.len() - ints;
        self.args.iter().all(simple) && (simple(&self.ret) || matches!(self.ret, K::Ints(_) | K::Hfa(1 | 2))) && ints <= 6 && floats <= 8
    }
}

include!(concat!(env!("OUT_DIR"), "/sigtab.rs"));

static HOST: OnceLock<Mutex<HashMap<usize, Option<Arc<Sig>>>>> = OnceLock::new();

fn table() -> &'static HashMap<&'static str, Vec<usize>> {
    static T: OnceLock<HashMap<&'static str, Vec<usize>>> = OnceLock::new();
    T.get_or_init(|| {
        let mut m: HashMap<&'static str, Vec<usize>> = HashMap::new();
        for (i, e) in TAB.iter().enumerate() {
            m.entry(e.1).or_default().push(i);
        }
        m
    })
}

/// Remembers the signature of the runtime's function `name` (as written at a registration in `file`);
/// returns its address. The signatures come from the sources, see `build_sigs.rs`.
pub fn note(file: &str, name: &str, addr: usize) -> usize {
    let name = name.rsplit("::").next().unwrap_or(name).trim();
    let Some(list) = table().get(name) else { return addr };
    let file = file.replace('\\', "/");
    let at = list.iter().find(|i| file.ends_with(TAB[**i].0)).or(list.first());
    if let Some(i) = at {
        let e = &TAB[*i];
        SEEN.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner()).insert(e.1);
        HOST.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner()).entry(addr).or_insert_with(|| Some(Arc::new(Sig { ret: e.2, args: e.3.to_vec() })));
    }
    addr
}

/// For tests: the functions of the table that no registration has named so far.
pub fn unseen() -> Vec<String> {
    let names = SEEN.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    TAB.iter().filter(|e| !names.contains(e.1)).map(|e| format!("{} {}", e.0, e.1)).collect()
}
static SEEN: OnceLock<Mutex<std::collections::HashSet<&'static str>>> = OnceLock::new();

/// The signature of a function of the runtime, if it needs more than the registers.
pub fn host_sig(addr: usize) -> Option<Arc<Sig>> {
    HOST.get()?.lock().unwrap_or_else(|e| e.into_inner()).get(&addr)?.clone()
}

// --- Objective-C type strings ---------------------------------------------------------------------

/// One type at the start of `s`: its flattened scalar fields (size, is floating point) and the rest.
fn one(s: &[u8], out: &mut Vec<(u8, bool)>) -> Option<usize> {
    let mut i = 0;
    while i < s.len() && b"rnNoORVA".contains(&s[i]) {
        i += 1;
    }
    let c = *s.get(i)?;
    i += 1;
    match c {
        b'c' | b'C' | b'B' => out.push((1, false)),
        b's' | b'S' => out.push((2, false)),
        b'i' | b'I' | b'l' | b'L' => out.push((4, false)),
        b'q' | b'Q' | b'#' | b':' | b'*' => out.push((8, false)),
        b'f' => out.push((4, true)),
        b'd' | b'D' => out.push((8, true)),
        b'v' => {}
        b'@' => {
            out.push((8, false));
            if s.get(i) == Some(&b'?') {
                i += 1;
                if s.get(i) == Some(&b'<') {
                    let mut depth = 0;
                    while i < s.len() {
                        match s[i] {
                            b'<' => depth += 1,
                            b'>' => depth -= 1,
                            _ => {}
                        }
                        i += 1;
                        if depth == 0 {
                            break;
                        }
                    }
                }
            } else if s.get(i) == Some(&b'"') {
                i += 1 + s[i + 1..].iter().position(|b| *b == b'"')? + 1;
            }
        }
        b'^' => {
            let mut skip = Vec::new();
            i += one(&s[i..], &mut skip).unwrap_or(0);
            out.push((8, false));
        }
        b'?' => out.push((8, false)),
        b'b' => {
            while s.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
            out.push((8, false));
        }
        b'[' => {
            let start = i;
            while s.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
            let n: usize = std::str::from_utf8(&s[start..i]).ok()?.parse().ok()?;
            let mut el = Vec::new();
            i += one(&s[i..], &mut el)?;
            for _ in 0..n.min(64) {
                out.extend(el.iter().copied());
            }
            if s.get(i) != Some(&b']') {
                return None;
            }
            i += 1;
        }
        b'{' | b'(' => {
            let close = if c == b'{' { b'}' } else { b')' };
            // name, then '=' and the fields; an opaque structure has no '='
            while i < s.len() && s[i] != b'=' && s[i] != close {
                i += 1;
            }
            if s.get(i) == Some(&b'=') {
                i += 1;
                let first = out.len();
                while i < s.len() && s[i] != close {
                    if s[i] == b'"' {
                        i += 1 + s[i + 1..].iter().position(|b| *b == b'"')? + 1;
                        continue;
                    }
                    let before = out.len();
                    i += one(&s[i..], out)?;
                    // a union is as large as its largest member: keep only that one
                    if c == b'(' && before > first {
                        let size = |f: &[(u8, bool)]| f.iter().map(|x| x.0 as usize).sum::<usize>();
                        if size(&out[before..]) > size(&out[first..before]) {
                            out.drain(first..before);
                        } else {
                            out.truncate(before);
                        }
                    }
                }
            }
            if s.get(i) != Some(&close) {
                return None;
            }
            i += 1;
        }
        _ => return None,
    }
    Some(i)
}

fn kind_from(fields: &[(u8, bool)], aggregate: bool) -> K {
    if fields.is_empty() {
        return K::Void;
    }
    let mut size = 0usize;
    let mut align = 1usize;
    for (s, _) in fields {
        let s = *s as usize;
        size = size.div_ceil(s) * s + s;
        align = align.max(s);
    }
    let size = size.div_ceil(align) * align;
    if !aggregate {
        return match fields[0] {
            (4, true) => K::F,
            (8, true) => K::D,
            (s, _) => K::I(s),
        };
    }
    if fields.len() <= 4 && fields.iter().all(|f| *f == (8, true)) {
        K::Hfa(fields.len() as u8)
    } else if size <= 16 && fields.iter().all(|f| !f.1) {
        K::Ints(size as u8)
    } else {
        K::Mem(size as u32)
    }
}

/// Parses a method type string such as `v48@0:8{CGRect={CGPoint=dd}{CGSize=dd}}16`.
pub fn parse(enc: &str) -> Option<Sig> {
    let s = enc.as_bytes();
    let mut i = 0;
    let mut kinds = Vec::new();
    while i < s.len() {
        let mut f = Vec::new();
        let start = i;
        i += one(&s[i..], &mut f)?;
        let head = s[start..i].iter().find(|b| !b"rnNoORVA".contains(b)).copied();
        kinds.push(kind_from(&f, matches!(head, Some(b'{' | b'(' | b'['))));
        while s.get(i).is_some_and(|b| b.is_ascii_digit() || *b == b'-' || *b == b'+') {
            i += 1;
        }
    }
    let ret = *kinds.first()?;
    Some(Sig { ret, args: kinds[1..].to_vec() })
}

static GUEST: OnceLock<Mutex<HashMap<usize, Option<Arc<Sig>>>>> = OnceLock::new();

/// The signature of a method of the program, if it needs more than the registers.
pub fn guest_sig(imp: usize) -> Option<Arc<Sig>> {
    let m = GUEST.get_or_init(Default::default);
    if let Some(s) = m.lock().unwrap_or_else(|e| e.into_inner()).get(&imp) {
        return s.clone();
    }
    let s = crate::macrt::objc::types_of_imp(imp).and_then(|t| parse(&t)).filter(|s| !s.plain()).map(Arc::new);
    m.lock().unwrap_or_else(|e| e.into_inner()).insert(imp, s.clone());
    s
}

pub fn clear() {
    if let Some(m) = GUEST.get() {
        m.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

// --- moving arguments -----------------------------------------------------------------------------

/// Arguments as plain words, one entry per argument.
type Values = Vec<Vec<u64>>;

fn words(k: K) -> usize {
    match k {
        K::Void => 0,
        K::I(_) | K::F | K::D | K::Va => 1,
        K::Hfa(n) => n as usize,
        K::Ints(s) => (s as usize).div_ceil(8),
        K::Mem(s) => (s as usize).div_ceil(8),
    }
}

unsafe fn read_words(p: u64, n: usize) -> Vec<u64> {
    (0..n).map(|k| ((p + 8 * k as u64) as *const u64).read_unaligned()).collect()
}

/// Reads the arguments of `sig` from an arm64 call that is about to happen.
pub fn read_arm(cpu: &Cpu, sig: &Sig) -> Values {
    let (mut gr, mut vr, mut sp) = (0usize, 0usize, cpu.sp);
    let mut out = Vec::with_capacity(sig.args.len());
    // SAFETY: the stack of the guest, which holds the arguments its registers have no room for.
    unsafe {
        for k in &sig.args {
            let k = &if *k == K::Va { K::I(8) } else { *k };
            out.push(match *k {
                K::Void | K::Va => vec![],
                K::I(size) => {
                    if gr < 8 {
                        gr += 1;
                        vec![cpu.x[gr - 1]]
                    } else {
                        // Apple packs stack arguments at their own size
                        let s = (size as u64).clamp(1, 8).next_power_of_two();
                        sp = sp.div_ceil(s) * s;
                        let v = match s {
                            1 => *(sp as *const u8) as u64,
                            2 => (sp as *const u16).read_unaligned() as u64,
                            4 => (sp as *const u32).read_unaligned() as u64,
                            _ => (sp as *const u64).read_unaligned(),
                        };
                        sp += s;
                        vec![v]
                    }
                }
                K::F | K::D => {
                    if vr < 8 {
                        vr += 1;
                        vec![cpu.q[vr - 1] as u64]
                    } else {
                        let s = if *k == K::F { 4 } else { 8 };
                        sp = sp.div_ceil(s) * s;
                        let v = if s == 4 { (sp as *const u32).read_unaligned() as u64 } else { (sp as *const u64).read_unaligned() };
                        sp += s;
                        vec![v]
                    }
                }
                K::Hfa(n) => {
                    let n = n as usize;
                    if vr + n <= 8 {
                        vr += n;
                        (vr - n..vr).map(|r| cpu.q[r] as u64).collect()
                    } else {
                        vr = 8;
                        sp = sp.div_ceil(8) * 8;
                        let v = read_words(sp, n);
                        sp += 8 * n as u64;
                        v
                    }
                }
                K::Ints(_) => {
                    let n = words(*k);
                    if gr + n <= 8 {
                        gr += n;
                        cpu.x[gr - n..gr].to_vec()
                    } else {
                        gr = 8;
                        sp = sp.div_ceil(8) * 8;
                        let v = read_words(sp, n);
                        sp += 8 * n as u64;
                        v
                    }
                }
                K::Mem(_) => {
                    // a pointer to a copy the caller made
                    let p = if gr < 8 {
                        gr += 1;
                        cpu.x[gr - 1]
                    } else {
                        sp = sp.div_ceil(8) * 8;
                        sp += 8;
                        ((sp - 8) as *const u64).read_unaligned()
                    };
                    read_words(p, words(*k))
                }
            });
        }
    }
    out
}

/// What a System V call needs.
#[derive(Default)]
pub struct SysV {
    pub gp: Vec<u64>,
    pub fp: Vec<u64>,
    pub stack: Vec<u64>,
    /// Buffer for a returned structure of three or four doubles.
    pub ret_buf: Option<Box<[u64; 4]>>,
}

/// Lays `vals` out for a System V call. `x8` is where arm64 wants a large result.
pub fn write_sysv(sig: &Sig, vals: &Values, x8: u64) -> SysV {
    let mut c = SysV::default();
    match sig.ret {
        K::Mem(_) => c.gp.push(x8),
        K::Hfa(n) if n > 2 => {
            let b = Box::new([0u64; 4]);
            c.gp.push(b.as_ptr() as u64);
            c.ret_buf = Some(b);
        }
        _ => {}
    }
    for (k, v) in sig.args.iter().zip(vals) {
        match *k {
            K::Void => {}
            K::I(_) | K::Va => {
                if c.gp.len() < 6 { c.gp.push(v[0]) } else { c.stack.push(v[0]) }
            }
            K::F | K::D => {
                if c.fp.len() < 8 { c.fp.push(v[0]) } else { c.stack.push(v[0]) }
            }
            K::Hfa(n) if n <= 2 && c.fp.len() + n as usize <= 8 => c.fp.extend(v),
            K::Ints(_) if c.gp.len() + v.len() <= 6 => c.gp.extend(v),
            _ => c.stack.extend(v),
        }
    }
    c
}

/// Puts the result of a System V call where arm64 code expects it.
pub fn ret_to_arm(cpu: &mut Cpu, sig: &Sig, c: &SysV, rax: u64, rdx: u64, xmm0: u128, xmm1: u128) {
    match sig.ret {
        K::Void | K::Mem(_) => {}
        K::I(_) | K::Va => cpu.x[0] = rax,
        K::Ints(_) => (cpu.x[0], cpu.x[1]) = (rax, rdx),
        K::F | K::D => cpu.q[0] = xmm0,
        K::Hfa(n) if n <= 2 => {
            cpu.q[0] = xmm0 as u64 as u128;
            cpu.q[1] = xmm1 as u64 as u128;
        }
        K::Hfa(n) => {
            if let Some(b) = &c.ret_buf {
                for k in 0..n as usize {
                    cpu.q[k] = b[k] as u128;
                }
            }
        }
    }
}

/// Reads the arguments of `sig` from a System V call: integer registers, vector registers, stack.
/// Returns them and the address the caller wants a large result at.
///
/// # Safety
/// `stack` must point at the caller's stack arguments.
pub unsafe fn read_sysv(sig: &Sig, gp: &[u64; 6], fp: &[[u64; 2]; 8], stack: *const u64) -> (Values, u64) {
    let (mut g, mut x, mut s) = (0usize, 0usize, 0usize);
    let mut sret = 0;
    if matches!(sig.ret, K::Mem(_)) || matches!(sig.ret, K::Hfa(n) if n > 2) {
        sret = gp[0];
        g = 1;
    }
    let mut pop = |n: usize| -> Vec<u64> {
        let v = (0..n).map(|k| *stack.add(s + k)).collect();
        s += n;
        v
    };
    let mut out = Vec::with_capacity(sig.args.len());
    for k in &sig.args {
        out.push(match *k {
            K::Void => vec![],
            K::I(_) | K::Va => {
                if g < 6 {
                    g += 1;
                    vec![gp[g - 1]]
                } else {
                    pop(1)
                }
            }
            K::F | K::D => {
                if x < 8 {
                    x += 1;
                    vec![fp[x - 1][0]]
                } else {
                    pop(1)
                }
            }
            K::Hfa(n) if n <= 2 && x + n as usize <= 8 => {
                x += n as usize;
                (x - n as usize..x).map(|r| fp[r][0]).collect()
            }
            K::Ints(_) if g + words(*k) <= 6 => {
                g += words(*k);
                gp[g - words(*k)..g].to_vec()
            }
            _ => pop(words(*k)),
        });
    }
    (out, sret)
}

/// Sets up an arm64 call with `vals`. Stack arguments and copies of large structures are written
/// below `sp`; returns the new stack pointer.
pub fn write_arm(cpu: &mut Cpu, sig: &Sig, vals: &Values, sp: u64) -> u64 {
    // copies of structures passed by reference
    let mut area = sp;
    let mut refs = Vec::new();
    for (k, v) in sig.args.iter().zip(vals) {
        if let K::Mem(_) = k {
            area -= 8 * v.len() as u64;
            area &= !15;
            // SAFETY: free space of the guest stack below `sp`.
            unsafe { std::ptr::copy_nonoverlapping(v.as_ptr(), area as *mut u64, v.len()) };
            refs.push(area);
        }
    }
    let (mut gr, mut vr) = (0usize, 0usize);
    let mut stack: Vec<u8> = Vec::new();
    let mut refs = refs.into_iter();
    let push = |stack: &mut Vec<u8>, v: u64, size: usize| {
        while stack.len() % size != 0 {
            stack.push(0);
        }
        stack.extend(&v.to_le_bytes()[..size]);
    };
    for (k, v) in sig.args.iter().zip(vals) {
        match *k {
            K::Void => {}
            K::Va => {
                if gr < 8 {
                    cpu.x[gr] = v[0];
                    gr += 1;
                } else {
                    push(&mut stack, v[0], 8);
                }
            }
            K::I(size) => {
                if gr < 8 {
                    cpu.x[gr] = v[0];
                    gr += 1;
                } else {
                    push(&mut stack, v[0], (size as usize).clamp(1, 8).next_power_of_two());
                }
            }
            K::F | K::D => {
                if vr < 8 {
                    cpu.q[vr] = v[0] as u128;
                    vr += 1;
                } else {
                    push(&mut stack, v[0], if *k == K::F { 4 } else { 8 });
                }
            }
            K::Hfa(n) => {
                if vr + n as usize <= 8 {
                    for w in v {
                        cpu.q[vr] = *w as u128;
                        vr += 1;
                    }
                } else {
                    vr = 8;
                    v.iter().for_each(|w| push(&mut stack, *w, 8));
                }
            }
            K::Ints(_) => {
                if gr + v.len() <= 8 {
                    for w in v {
                        cpu.x[gr] = *w;
                        gr += 1;
                    }
                } else {
                    gr = 8;
                    v.iter().for_each(|w| push(&mut stack, *w, 8));
                }
            }
            K::Mem(_) => {
                let p = refs.next().unwrap_or(0);
                if gr < 8 {
                    cpu.x[gr] = p;
                    gr += 1;
                } else {
                    push(&mut stack, p, 8);
                }
            }
        }
    }
    let new_sp = (area - stack.len() as u64 - 64) & !15;
    // SAFETY: as above.
    unsafe { std::ptr::copy_nonoverlapping(stack.as_ptr(), new_sp as *mut u8, stack.len()) };
    new_sp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arm_signatures_from_type_strings() {
        let s = parse("v48@0:8{CGRect={CGPoint=dd}{CGSize=dd}}16").unwrap();
        assert_eq!(s, Sig { ret: K::Void, args: vec![K::I(8), K::I(8), K::Hfa(4)] });
        let s = parse("{CGPoint=dd}32@0:8{_NSRange=QQ}16").unwrap();
        assert_eq!(s, Sig { ret: K::Hfa(2), args: vec![K::I(8), K::I(8), K::Ints(16)] });
        let s = parse("@\"NSString\"24@0:8d16").unwrap();
        assert_eq!(s.args, vec![K::I(8), K::I(8), K::D]);
        let s = parse("{CGAffineTransform=dddddd}16@0:8").unwrap();
        assert_eq!(s.ret, K::Mem(48));
        let s = parse("v32@0:8@?<v@?@\"NSError\">16^{__CFString=}24").unwrap();
        assert_eq!(s.args.len(), 4);
        assert!(s.plain());
    }

    #[test]
    fn arm_signatures_from_the_sources() {
        let find = |n: &str| TAB.iter().find(|e| e.1 == n).map(|e| (e.2, e.3.to_vec()));
        assert_eq!(find("v_set_frame"), Some((K::Void, vec![K::I(8), K::I(8), K::Hfa(4)])));
        assert_eq!(find("v_frame"), Some((K::Hfa(4), vec![K::I(8), K::I(8)])));
        assert_eq!(find("w_set_frame_display"), Some((K::Void, vec![K::I(8), K::I(8), K::Hfa(4), K::I(8)])));
    }
}
