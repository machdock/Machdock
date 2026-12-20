//! An AArch64 interpreter: integer, memory, branch, scalar floating point and the vector instructions
//! compilers emit for ordinary application code. Guest memory is this process's memory.
//!
//! Written from the Arm Architecture Reference Manual (A64 instruction set). One call of [`Cpu::step`]
//! runs one instruction; anything not implemented is reported as [`Fault::Undefined`] with its place.

use std::sync::atomic::{AtomicU8, AtomicU16, AtomicU32, AtomicU64, Ordering::SeqCst};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fault {
    /// Instruction word the interpreter does not know.
    Undefined(u32),
    Svc(u32),
    Brk(u32),
}

pub struct Cpu {
    /// x0..x30; index 31 is not used.
    pub x: [u64; 32],
    pub sp: u64,
    pub pc: u64,
    pub n: bool,
    pub z: bool,
    pub c: bool,
    pub v: bool,
    pub q: [u128; 32],
    pub fpcr: u64,
    pub fpsr: u64,
    /// TPIDRRO_EL0: base of the thread's slots.
    pub tls: u64,
    pub tpidr: u64,
    /// Exclusive monitor: address, value read, size in bytes (0 = none).
    excl: (u64, u128, u8),
}

type R = Result<(), Fault>;

fn sext(v: u64, bits: u32) -> u64 {
    let s = 64 - bits;
    (((v << s) as i64) >> s) as u64
}

fn ones(n: u32) -> u64 {
    if n >= 64 { u64::MAX } else { (1u64 << n) - 1 }
}

fn ror(v: u64, r: u32, size: u32) -> u64 {
    let v = v & ones(size);
    if r == 0 { v } else { ((v >> r) | (v << (size - r))) & ones(size) }
}

fn replicate(v: u64, esize: u32) -> u64 {
    let mut r = 0u64;
    let mut i = 0;
    while i < 64 {
        r |= (v & ones(esize)) << i;
        i += esize;
    }
    r
}

/// DecodeBitMasks: (wmask, tmask).
fn bitmasks(n: u32, imms: u32, immr: u32) -> Option<(u64, u64)> {
    let v = (n << 6) | (!imms & 0x3F);
    if v == 0 {
        return None;
    }
    let len = 31 - v.leading_zeros();
    if len < 1 {
        return None;
    }
    let levels = (1u32 << len) - 1;
    let (s, r) = (imms & levels, immr & levels);
    let d = s.wrapping_sub(r) & levels;
    let esize = 1u32 << len;
    Some((replicate(ror(ones(s + 1), r, esize), esize), replicate(ones(d + 1), esize)))
}

fn awc(x: u64, y: u64, carry: bool, sf: bool) -> (u64, bool, bool, bool, bool) {
    if sf {
        let (r1, c1) = x.overflowing_add(y);
        let (r, c2) = r1.overflowing_add(carry as u64);
        (r, r >> 63 == 1, r == 0, c1 | c2, (!(x ^ y) & (x ^ r)) >> 63 == 1)
    } else {
        let (x, y) = (x as u32, y as u32);
        let (r1, c1) = x.overflowing_add(y);
        let (r, c2) = r1.overflowing_add(carry as u32);
        (r as u64, r >> 31 == 1, r == 0, c1 | c2, (!(x ^ y) & (x ^ r)) >> 31 == 1)
    }
}

// --- memory -------------------------------------------------------------------------------------

#[inline(always)]
unsafe fn rd<T: Copy>(a: u64) -> T {
    (a as *const T).read_unaligned()
}
#[inline(always)]
unsafe fn wr<T>(a: u64, v: T) {
    (a as *mut T).write_unaligned(v)
}

fn load(a: u64, size: u32) -> u64 {
    // SAFETY: guest memory access; a wild address faults like on the real machine and is reported.
    unsafe {
        match size {
            0 => rd::<u8>(a) as u64,
            1 => rd::<u16>(a) as u64,
            2 => rd::<u32>(a) as u64,
            _ => rd::<u64>(a),
        }
    }
}

fn store(a: u64, size: u32, v: u64) {
    // SAFETY: as in `load`.
    unsafe {
        match size {
            0 => wr(a, v as u8),
            1 => wr(a, v as u16),
            2 => wr(a, v as u32),
            _ => wr(a, v),
        }
    }
}

fn load_v(a: u64, bytes: u32) -> u128 {
    // SAFETY: as in `load`.
    unsafe {
        match bytes {
            1 => rd::<u8>(a) as u128,
            2 => rd::<u16>(a) as u128,
            4 => rd::<u32>(a) as u128,
            8 => rd::<u64>(a) as u128,
            _ => rd::<u128>(a),
        }
    }
}

fn store_v(a: u64, bytes: u32, v: u128) {
    // SAFETY: as in `load`.
    unsafe {
        match bytes {
            1 => wr(a, v as u8),
            2 => wr(a, v as u16),
            4 => wr(a, v as u32),
            8 => wr(a, v as u64),
            _ => wr(a, v),
        }
    }
}

/// Atomic compare-and-swap on guest memory; returns the value found.
fn cas(a: u64, size: u32, old: u64, new: u64) -> u64 {
    // SAFETY: guest memory; atomics of these sizes need no alignment on x86_64.
    unsafe {
        match size {
            0 => (*(a as *const AtomicU8)).compare_exchange(old as u8, new as u8, SeqCst, SeqCst).unwrap_or_else(|v| v) as u64,
            1 => (*(a as *const AtomicU16)).compare_exchange(old as u16, new as u16, SeqCst, SeqCst).unwrap_or_else(|v| v) as u64,
            2 => (*(a as *const AtomicU32)).compare_exchange(old as u32, new as u32, SeqCst, SeqCst).unwrap_or_else(|v| v) as u64,
            _ => (*(a as *const AtomicU64)).compare_exchange(old, new, SeqCst, SeqCst).unwrap_or_else(|v| v),
        }
    }
}

/// Atomic read-modify-write; returns the old value.
fn rmw(a: u64, size: u32, f: impl Fn(u64) -> u64) -> u64 {
    let mask = ones(8 << size);
    let mut old = load(a, size);
    loop {
        let found = cas(a, size, old, f(old) & mask);
        if found == old {
            return old;
        }
        old = found;
    }
}

// --- vector lanes -------------------------------------------------------------------------------

#[inline(always)]
fn lane(v: u128, esize: u32, i: u32) -> u64 {
    ((v >> (i * esize)) as u64) & ones(esize)
}

#[inline(always)]
fn set_lane(v: &mut u128, esize: u32, i: u32, x: u64) {
    let m = (ones(esize) as u128) << (i * esize);
    *v = (*v & !m) | (((x & ones(esize)) as u128) << (i * esize));
}

fn map1(a: u128, esize: u32, lanes: u32, f: impl Fn(u64) -> u64) -> u128 {
    let mut r = 0u128;
    for i in 0..lanes {
        set_lane(&mut r, esize, i, f(lane(a, esize, i)));
    }
    r
}

fn map2(a: u128, b: u128, esize: u32, lanes: u32, f: impl Fn(u64, u64) -> u64) -> u128 {
    let mut r = 0u128;
    for i in 0..lanes {
        set_lane(&mut r, esize, i, f(lane(a, esize, i), lane(b, esize, i)));
    }
    r
}

fn fmap1(a: u128, dbl: bool, lanes: u32, f: impl Fn(f64) -> f64) -> u128 {
    if dbl {
        map1(a, 64, lanes, |x| f(f64::from_bits(x)).to_bits())
    } else {
        map1(a, 32, lanes, |x| (f(f32::from_bits(x as u32) as f64) as f32).to_bits() as u64)
    }
}

/// Lane-wise float operation. Single precision is computed in single precision.
fn fmap2(a: u128, b: u128, dbl: bool, lanes: u32, fd: impl Fn(f64, f64) -> f64, fs: impl Fn(f32, f32) -> f32) -> u128 {
    if dbl {
        map2(a, b, 64, lanes, |x, y| fd(f64::from_bits(x), f64::from_bits(y)).to_bits())
    } else {
        map2(a, b, 32, lanes, |x, y| fs(f32::from_bits(x as u32), f32::from_bits(y as u32)).to_bits() as u64)
    }
}

fn fcmp(a: u128, b: u128, dbl: bool, lanes: u32, f: impl Fn(f64, f64) -> bool) -> u128 {
    if dbl {
        map2(a, b, 64, lanes, |x, y| if f(f64::from_bits(x), f64::from_bits(y)) { u64::MAX } else { 0 })
    } else {
        map2(a, b, 32, lanes, |x, y| if f(f32::from_bits(x as u32) as f64, f32::from_bits(y as u32) as f64) { u64::MAX } else { 0 })
    }
}

fn sx(v: u64, esize: u32) -> i64 {
    sext(v, esize) as i64
}

fn fmin(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if a == 0.0 && b == 0.0 { if a.is_sign_negative() { a } else { b } } else { a.min(b) }
}
fn fmax(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if a == 0.0 && b == 0.0 { if a.is_sign_positive() { a } else { b } } else { a.max(b) }
}
fn fminnm(a: f64, b: f64) -> f64 {
    if a.is_nan() { b } else if b.is_nan() { a } else { fmin(a, b) }
}
fn fmaxnm(a: f64, b: f64) -> f64 {
    if a.is_nan() { b } else if b.is_nan() { a } else { fmax(a, b) }
}

fn round_mode(v: f64, mode: u32) -> f64 {
    match mode {
        0 => v.round_ties_even(), // N
        1 => v.ceil(),            // P
        2 => v.floor(),           // M
        3 => v.trunc(),           // Z
        _ => v.round(),           // A: ties away
    }
}

fn f2i(v: f64, signed: bool, bits64: bool) -> u64 {
    match (signed, bits64) {
        (true, true) => v as i64 as u64,
        (true, false) => v as i32 as u32 as u64,
        (false, true) => v as u64,
        (false, false) => v as u32 as u64,
    }
}

fn sat_s(v: i128, esize: u32) -> u64 {
    let (lo, hi) = (-(1i128 << (esize - 1)), (1i128 << (esize - 1)) - 1);
    (v.clamp(lo, hi) as u64) & ones(esize)
}
fn sat_u(v: i128, esize: u32) -> u64 {
    v.clamp(0, ones(esize) as i128) as u64
}

impl Default for Cpu {
    fn default() -> Self {
        Self::new()
    }
}

impl Cpu {
    pub fn new() -> Self {
        Cpu { x: [0; 32], sp: 0, pc: 0, n: false, z: false, c: false, v: false, q: [0; 32], fpcr: 0, fpsr: 0, tls: 0, tpidr: 0, excl: (0, 0, 0) }
    }

    #[inline(always)]
    fn xr(&self, r: u32) -> u64 {
        if r == 31 { 0 } else { self.x[r as usize] }
    }
    #[inline(always)]
    fn set_x(&mut self, r: u32, v: u64) {
        if r != 31 {
            self.x[r as usize] = v;
        }
    }
    #[inline(always)]
    fn xsp(&self, r: u32) -> u64 {
        if r == 31 { self.sp } else { self.x[r as usize] }
    }
    #[inline(always)]
    fn set_xsp(&mut self, r: u32, v: u64) {
        if r == 31 { self.sp = v } else { self.x[r as usize] = v }
    }
    /// Writes a result of the operation's width.
    #[inline(always)]
    fn set_r(&mut self, r: u32, v: u64, sf: bool) {
        self.set_x(r, if sf { v } else { v as u32 as u64 });
    }
    fn set_flags(&mut self, f: (u64, bool, bool, bool, bool)) {
        (self.n, self.z, self.c, self.v) = (f.1, f.2, f.3, f.4);
    }
    pub fn nzcv(&self) -> u32 {
        (self.n as u32) << 3 | (self.z as u32) << 2 | (self.c as u32) << 1 | self.v as u32
    }
    pub fn set_nzcv(&mut self, f: u32) {
        (self.n, self.z, self.c, self.v) = (f & 8 != 0, f & 4 != 0, f & 2 != 0, f & 1 != 0);
    }

    fn cond(&self, c: u32) -> bool {
        let r = match c >> 1 {
            0 => self.z,
            1 => self.c,
            2 => self.n,
            3 => self.v,
            4 => self.c && !self.z,
            5 => self.n == self.v,
            6 => self.n == self.v && !self.z,
            _ => true,
        };
        if c & 1 == 1 && c != 15 { !r } else { r }
    }

    pub fn d(&self, r: u32) -> f64 {
        f64::from_bits(self.q[r as usize] as u64)
    }
    pub fn s(&self, r: u32) -> f32 {
        f32::from_bits(self.q[r as usize] as u32)
    }
    pub fn set_d(&mut self, r: u32, v: f64) {
        self.q[r as usize] = v.to_bits() as u128;
    }
    pub fn set_s(&mut self, r: u32, v: f32) {
        self.q[r as usize] = v.to_bits() as u128;
    }

    /// Runs the instruction `i`, which was read at `self.pc`.
    #[inline]
    pub fn step(&mut self, i: u32) -> R {
        let pc = self.pc;
        self.pc = pc.wrapping_add(4);
        match (i >> 25) & 0xF {
            0b1000 | 0b1001 => self.dp_imm(i, pc),
            0b1010 | 0b1011 => self.branch(i, pc),
            0b0100 | 0b0110 | 0b1100 | 0b1110 => self.load_store(i, pc),
            0b0101 | 0b1101 => self.dp_reg(i),
            0b0111 | 0b1111 => self.simd(i),
            _ => Err(Fault::Undefined(i)),
        }
    }

    // --- data processing, immediate --------------------------------------------------------------

    fn dp_imm(&mut self, i: u32, pc: u64) -> R {
        let sf = i >> 31 == 1;
        let (rd, rn) = (i & 31, (i >> 5) & 31);
        match (i >> 23) & 7 {
            0 | 1 => {
                let imm = sext((((i >> 5) & 0x7FFFF) << 2 | ((i >> 29) & 3)) as u64, 21);
                let v = if i >> 31 == 0 { pc.wrapping_add(imm) } else { (pc & !0xFFF).wrapping_add(imm << 12) };
                self.set_x(rd, v);
            }
            2 => {
                let mut imm = ((i >> 10) & 0xFFF) as u64;
                if (i >> 22) & 1 == 1 {
                    imm <<= 12;
                }
                let a = self.xsp(rn);
                let f = if (i >> 30) & 1 == 1 { awc(a, !imm, true, sf) } else { awc(a, imm, false, sf) };
                if (i >> 29) & 1 == 1 {
                    self.set_flags(f);
                    self.set_r(rd, f.0, sf);
                } else {
                    self.set_xsp(rd, if sf { f.0 } else { f.0 as u32 as u64 });
                }
            }
            4 => {
                let (wmask, _) = bitmasks((i >> 22) & 1, (i >> 10) & 0x3F, (i >> 16) & 0x3F).ok_or(Fault::Undefined(i))?;
                let a = self.xr(rn);
                let opc = (i >> 29) & 3;
                let mut r = match opc {
                    0 | 3 => a & wmask,
                    1 => a | wmask,
                    _ => a ^ wmask,
                };
                if !sf {
                    r &= 0xFFFF_FFFF;
                }
                if opc == 3 {
                    self.n = r >> (if sf { 63 } else { 31 }) & 1 == 1;
                    self.z = r == 0;
                    self.c = false;
                    self.v = false;
                    self.set_x(rd, r);
                } else if opc == 1 {
                    self.set_xsp(rd, r);
                } else if opc == 0 || opc == 2 {
                    self.set_xsp(rd, r);
                }
            }
            5 => {
                let sh = ((i >> 21) & 3) * 16;
                let imm = (((i >> 5) & 0xFFFF) as u64) << sh;
                let r = match (i >> 29) & 3 {
                    0 => !imm,
                    2 => imm,
                    3 => (self.xr(rd) & !(0xFFFFu64 << sh)) | imm,
                    _ => return Err(Fault::Undefined(i)),
                };
                self.set_r(rd, r, sf);
            }
            6 => {
                let (immr, imms) = ((i >> 16) & 0x3F, (i >> 10) & 0x3F);
                let (wmask, tmask) = bitmasks((i >> 22) & 1, imms, immr).ok_or(Fault::Undefined(i))?;
                let size = if sf { 64 } else { 32 };
                let opc = (i >> 29) & 3;
                let src = self.xr(rn) & ones(size);
                let dst = if opc == 1 { self.xr(rd) } else { 0 };
                let bot = (dst & !wmask) | (ror(src, immr, size) & wmask);
                let top = match opc {
                    0 => if (src >> imms) & 1 == 1 { u64::MAX } else { 0 },
                    1 => dst,
                    2 => 0,
                    _ => return Err(Fault::Undefined(i)),
                };
                self.set_r(rd, (top & !tmask) | (bot & tmask), sf);
            }
            7 => {
                let (rm, lsb) = ((i >> 16) & 31, (i >> 10) & 0x3F);
                let (hi, lo) = (self.xr(rn), self.xr(rm));
                let r = if sf {
                    if lsb == 0 { lo } else { (lo >> lsb) | (hi << (64 - lsb)) }
                } else {
                    let (hi, lo) = (hi as u32, lo as u32);
                    (if lsb == 0 { lo } else { (lo >> lsb) | (hi << (32 - lsb)) }) as u64
                };
                self.set_r(rd, r, sf);
            }
            _ => return Err(Fault::Undefined(i)),
        }
        Ok(())
    }

    // --- branches and system ---------------------------------------------------------------------

    fn branch(&mut self, i: u32, pc: u64) -> R {
        if (i >> 26) & 0x1F == 0b00101 {
            if i >> 31 == 1 {
                self.x[30] = pc.wrapping_add(4);
            }
            self.pc = pc.wrapping_add(sext((i & 0x3FF_FFFF) as u64, 26) << 2);
            return Ok(());
        }
        if (i >> 25) & 0x3F == 0b011010 {
            let v = if i >> 31 == 1 { self.xr(i & 31) } else { self.xr(i & 31) as u32 as u64 };
            if (v == 0) != ((i >> 24) & 1 == 1) {
                self.pc = pc.wrapping_add(sext(((i >> 5) & 0x7FFFF) as u64, 19) << 2);
            }
            return Ok(());
        }
        if (i >> 25) & 0x3F == 0b011011 {
            let bit = ((i >> 31) << 5) | ((i >> 19) & 31);
            let set = (self.xr(i & 31) >> bit) & 1 == 1;
            if set == ((i >> 24) & 1 == 1) {
                self.pc = pc.wrapping_add(sext(((i >> 5) & 0x3FFF) as u64, 14) << 2);
            }
            return Ok(());
        }
        if i >> 24 == 0b0101_0100 {
            if self.cond(i & 15) {
                self.pc = pc.wrapping_add(sext(((i >> 5) & 0x7FFFF) as u64, 19) << 2);
            }
            return Ok(());
        }
        if i >> 24 == 0b1101_0100 {
            let imm = (i >> 5) & 0xFFFF;
            self.pc = pc;
            return Err(match ((i >> 21) & 7, i & 3) {
                (0, 1) => Fault::Svc(imm),
                (1, 0) => Fault::Brk(imm),
                _ => Fault::Undefined(i),
            });
        }
        if i >> 25 == 0b110_1011 {
            let target = self.xr((i >> 5) & 31);
            match (i >> 21) & 0xF {
                // BR, BLR, RET and their pointer-authentication forms (the signature is ignored)
                0 | 8 => {}
                1 | 9 => self.x[30] = pc.wrapping_add(4),
                2 => {}
                _ => return Err(Fault::Undefined(i)),
            }
            // RETAA/RETAB name no register
            let target = if (i >> 21) & 0xF == 2 && (i >> 11) & 1 == 1 { self.x[30] } else { target };
            self.pc = target;
            return Ok(());
        }
        if i >> 22 == 0b11_0101_0100 {
            return self.system(i);
        }
        Err(Fault::Undefined(i))
    }

    fn system(&mut self, i: u32) -> R {
        let l = (i >> 21) & 1;
        let (op0, op1, crn, crm, op2, rt) = ((i >> 19) & 3, (i >> 16) & 7, (i >> 12) & 15, (i >> 8) & 15, (i >> 5) & 7, i & 31);
        if op0 == 0 {
            // hints (NOP, PAC*, BTI, YIELD), barriers, CLREX, MSR to PSTATE fields
            if crn == 3 && op2 == 2 {
                self.excl.2 = 0;
            }
            return Ok(());
        }
        if op0 == 1 {
            // SYS: DC ZVA zeroes one 64-byte block; cache maintenance does nothing here
            if l == 0 && op1 == 3 && crn == 7 && crm == 4 && op2 == 1 {
                let a = self.xr(rt) & !63;
                // SAFETY: guest memory.
                unsafe { std::ptr::write_bytes(a as *mut u8, 0, 64) };
            }
            return Ok(());
        }
        let key = (op0, op1, crn, crm, op2);
        if l == 1 {
            let v = match key {
                (3, 3, 13, 0, 3) => self.tls,
                (3, 3, 13, 0, 2) => self.tpidr,
                (3, 3, 4, 4, 0) => self.fpcr,
                (3, 3, 4, 4, 1) => self.fpsr,
                (3, 3, 4, 2, 0) => (self.nzcv() as u64) << 28,
                (3, 3, 0, 0, 7) => 4,           // DCZID_EL0: 64-byte blocks
                (3, 3, 0, 0, 1) => 0x8444_C004, // CTR_EL0
                (3, 3, 14, 0, 0) => 24_000_000, // CNTFRQ_EL0
                (3, 3, 14, 0, 1) | (3, 3, 14, 0, 2) => super::ticks(),
                (3, 0, 0, 0..=7, _) => 0, // ID registers read as "nothing optional"
                _ => return Err(Fault::Undefined(i)),
            };
            self.set_x(rt, v);
        } else {
            let v = self.xr(rt);
            match key {
                (3, 3, 13, 0, 2) => self.tpidr = v,
                (3, 3, 4, 4, 0) => self.fpcr = v,
                (3, 3, 4, 4, 1) => self.fpsr = v,
                (3, 3, 4, 2, 0) => self.set_nzcv((v >> 28) as u32 & 15),
                _ => return Err(Fault::Undefined(i)),
            }
        }
        Ok(())
    }

    // --- loads and stores ------------------------------------------------------------------------

    fn load_store(&mut self, i: u32, pc: u64) -> R {
        let (rt, rn) = (i & 31, (i >> 5) & 31);
        let v = (i >> 26) & 1 == 1;
        let size = i >> 30;
        // Advanced SIMD load/store of whole registers (LD1/ST1 and friends)
        if (i >> 24) & 0xBF == 0x0C {
            return self.simd_ldst_multi(i);
        }
        if (i >> 24) & 0xBF == 0x0D {
            return self.simd_ldst_single(i);
        }
        // LDAPR: a load that waits for earlier stores, which every load here does
        if i & 0x3FFF_FC00 == 0x38BF_C000 {
            let a = self.xsp(rn);
            self.set_x(rt, load(a, size));
            return Ok(());
        }
        // LDAPUR/STLUR: the same with a distance (-256..255) from the base register
        if i & 0x3F20_0C00 == 0x1900_0000 {
            let a = self.xsp(rn).wrapping_add(sext(((i >> 12) & 0x1FF) as u64, 9));
            let bits = 8u32 << size;
            match (i >> 22) & 3 {
                0 => store(a, size, self.xr(rt)),
                1 => self.set_x(rt, load(a, size)),
                2 => self.set_x(rt, sext(load(a, size), bits)),
                _ => self.set_x(rt, sext(load(a, size), bits) & 0xFFFF_FFFF),
            }
            return Ok(());
        }
        match (i >> 27) & 7 {
            0b001 if (i >> 24) & 3 == 0 && !v => return self.exclusive(i),
            0b011 if (i >> 24) & 3 == 0 => {
                let a = pc.wrapping_add(sext(((i >> 5) & 0x7FFFF) as u64, 19) << 2);
                if v {
                    self.q[rt as usize] = load_v(a, 4 << size);
                } else {
                    match size {
                        0 => self.set_x(rt, load(a, 2)),
                        1 => self.set_x(rt, load(a, 3)),
                        2 => self.set_x(rt, sext(load(a, 2), 32)),
                        _ => {}
                    }
                }
                return Ok(());
            }
            0b101 => {
                let (rt2, l) = ((i >> 10) & 31, (i >> 22) & 1 == 1);
                let scale = if v { 2 + size } else { 2 + (size >> 1) };
                let off = sext(((i >> 15) & 0x7F) as u64, 7) << scale;
                let mode = (i >> 23) & 3;
                let base = self.xsp(rn);
                let a = if mode == 1 { base } else { base.wrapping_add(off) };
                let n = 1u64 << scale;
                if v {
                    if l {
                        self.q[rt as usize] = load_v(a, n as u32);
                        self.q[rt2 as usize] = load_v(a + n, n as u32);
                    } else {
                        store_v(a, n as u32, self.q[rt as usize]);
                        store_v(a + n, n as u32, self.q[rt2 as usize]);
                    }
                } else if l {
                    let (a1, a2) = (load(a, scale), load(a + n, scale));
                    let signed = size == 1;
                    self.set_x(rt, if signed { sext(a1, 32) } else { a1 });
                    self.set_x(rt2, if signed { sext(a2, 32) } else { a2 });
                } else {
                    store(a, scale, self.xr(rt));
                    store(a + n, scale, self.xr(rt2));
                }
                if mode == 1 || mode == 3 {
                    self.set_xsp(rn, base.wrapping_add(off));
                }
                return Ok(());
            }
            0b111 => {}
            _ => return Err(Fault::Undefined(i)),
        }
        let opc = (i >> 22) & 3;
        let base = self.xsp(rn);
        let mut wback = None;
        let a = if (i >> 24) & 3 == 1 {
            let scale = if v && opc >= 2 { 4 } else { size };
            base.wrapping_add((((i >> 10) & 0xFFF) as u64) << scale)
        } else if (i >> 21) & 1 == 0 {
            let off = sext(((i >> 12) & 0x1FF) as u64, 9);
            match (i >> 10) & 3 {
                0 | 2 => base.wrapping_add(off),
                1 => {
                    wback = Some(base.wrapping_add(off));
                    base
                }
                _ => {
                    wback = Some(base.wrapping_add(off));
                    base.wrapping_add(off)
                }
            }
        } else if (i >> 10) & 3 == 2 {
            let scale = if v && opc >= 2 { 4 } else { size };
            let sh = if (i >> 12) & 1 == 1 { scale } else { 0 };
            base.wrapping_add(self.extend((i >> 16) & 31, (i >> 13) & 7, sh))
        } else if (i >> 10) & 3 == 0 && !v {
            return self.atomic(i);
        } else {
            return Err(Fault::Undefined(i));
        };
        if v {
            let bytes = if opc >= 2 { 16 } else { 1 << size };
            if opc & 1 == 1 {
                self.q[rt as usize] = load_v(a, bytes);
            } else {
                store_v(a, bytes, self.q[rt as usize]);
            }
        } else {
            match opc {
                0 => store(a, size, self.xr(rt)),
                1 => self.set_x(rt, load(a, size)),
                2 if size == 3 => {} // PRFM
                2 => self.set_x(rt, sext(load(a, size), 8 << size)),
                _ => self.set_x(rt, sext(load(a, size), 8 << size) as u32 as u64),
            }
        }
        if let Some(w) = wback {
            self.set_xsp(rn, w);
        }
        Ok(())
    }

    fn extend(&self, rm: u32, option: u32, shift: u32) -> u64 {
        let v = self.xr(rm);
        (match option {
            0 => v & 0xFF,
            1 => v & 0xFFFF,
            2 => v & 0xFFFF_FFFF,
            4 => sext(v, 8),
            5 => sext(v, 16),
            6 => sext(v, 32),
            _ => v,
        }) << shift
    }

    fn exclusive(&mut self, i: u32) -> R {
        let (size, o2, l, o1, rs, o0, rt2, rn, rt) = (i >> 30, (i >> 23) & 1, (i >> 22) & 1, (i >> 21) & 1, (i >> 16) & 31, (i >> 15) & 1, (i >> 10) & 31, (i >> 5) & 31, i & 31);
        let _ = o0;
        let a = self.xsp(rn);
        if o2 == 1 && o1 == 1 {
            // CAS family
            let old = self.xr(rs) & ones(8 << size);
            let found = cas(a, size, old, self.xr(rt));
            self.set_x(rs, found);
            return Ok(());
        }
        if o2 == 0 && o1 == 1 && size < 2 {
            // CASP: pair of 32 or 64 bit
            let sz = if size == 1 { 3 } else { 2 };
            let n = 1u64 << sz;
            let (o_lo, o_hi) = (self.xr(rs) & ones(8 << sz), self.xr(rs + 1) & ones(8 << sz));
            let lock = super::pair_lock();
            let (f_lo, f_hi) = (load(a, sz), load(a + n, sz));
            if f_lo == o_lo && f_hi == o_hi {
                store(a, sz, self.xr(rt));
                store(a + n, sz, self.xr(rt + 1));
            }
            drop(lock);
            self.set_x(rs, f_lo);
            self.set_x(rs + 1, f_hi);
            return Ok(());
        }
        if o2 == 1 {
            // LDAR / STLR (and the LO forms)
            if l == 1 { self.set_x(rt, load(a, size)) } else { store(a, size, self.xr(rt)) }
            return Ok(());
        }
        let pair = o1 == 1;
        if l == 1 {
            if pair {
                let n = 1u64 << size;
                let (lo, hi) = (load(a, size), load(a + n, size));
                self.excl = (a, lo as u128 | (hi as u128) << 64, 16);
                self.set_x(rt, lo);
                self.set_x(rt2, hi);
            } else {
                let v = load(a, size);
                self.excl = (a, v as u128, 1 << size);
                self.set_x(rt, v);
            }
        } else {
            let ok = if self.excl.2 == 0 || self.excl.0 != a {
                false
            } else if pair {
                let n = 1u64 << size;
                let lock = super::pair_lock();
                let same = load(a, size) == self.excl.1 as u64 && load(a + n, size) == (self.excl.1 >> 64) as u64;
                if same {
                    store(a, size, self.xr(rt));
                    store(a + n, size, self.xr(rt2));
                }
                drop(lock);
                same
            } else {
                let old = self.excl.1 as u64;
                cas(a, size, old, self.xr(rt)) == old
            };
            self.excl.2 = 0;
            self.set_x(rs, !ok as u64);
        }
        Ok(())
    }

    fn atomic(&mut self, i: u32) -> R {
        let (size, rs, o3, opc, rn, rt) = (i >> 30, (i >> 16) & 31, (i >> 15) & 1, (i >> 12) & 7, (i >> 5) & 31, i & 31);
        let a = self.xsp(rn);
        let v = self.xr(rs) & ones(8 << size);
        let bits = 8 << size;
        let old = if o3 == 1 {
            if opc != 0 {
                return Err(Fault::Undefined(i));
            }
            rmw(a, size, |_| v)
        } else {
            match opc {
                0 => rmw(a, size, |o| o.wrapping_add(v)),
                1 => rmw(a, size, |o| o & !v),
                2 => rmw(a, size, |o| o ^ v),
                3 => rmw(a, size, |o| o | v),
                4 => rmw(a, size, |o| if sx(o, bits) > sx(v, bits) { o } else { v }),
                5 => rmw(a, size, |o| if sx(o, bits) < sx(v, bits) { o } else { v }),
                6 => rmw(a, size, |o| o.max(v)),
                _ => rmw(a, size, |o| o.min(v)),
            }
        };
        self.set_x(rt, old);
        Ok(())
    }

    // --- data processing, register ---------------------------------------------------------------

    fn dp_reg(&mut self, i: u32) -> R {
        let sf = i >> 31 == 1;
        let (rd, rn, rm) = (i & 31, (i >> 5) & 31, (i >> 16) & 31);
        let size = if sf { 64 } else { 32 };
        if (i >> 28) & 1 == 0 {
            if (i >> 24) & 1 == 0 {
                // logical, shifted register
                let b = self.shifted(rm, (i >> 22) & 3, (i >> 10) & 0x3F, sf);
                let b = if (i >> 21) & 1 == 1 { !b } else { b };
                let a = self.xr(rn);
                let opc = (i >> 29) & 3;
                let mut r = match opc {
                    0 | 3 => a & b,
                    1 => a | b,
                    _ => a ^ b,
                };
                if !sf {
                    r &= 0xFFFF_FFFF;
                }
                if opc == 3 {
                    self.n = (r >> (size - 1)) & 1 == 1;
                    self.z = r == 0;
                    self.c = false;
                    self.v = false;
                }
                self.set_x(rd, r);
                return Ok(());
            }
            let sub = (i >> 30) & 1 == 1;
            let setf = (i >> 29) & 1 == 1;
            if (i >> 21) & 1 == 0 {
                let b = self.shifted(rm, (i >> 22) & 3, (i >> 10) & 0x3F, sf);
                let a = self.xr(rn);
                let f = if sub { awc(a, !b, true, sf) } else { awc(a, b, false, sf) };
                if setf {
                    self.set_flags(f);
                }
                self.set_r(rd, f.0, sf);
            } else {
                let b = self.extend(rm, (i >> 13) & 7, (i >> 10) & 7);
                let a = self.xsp(rn);
                let f = if sub { awc(a, !b, true, sf) } else { awc(a, b, false, sf) };
                if setf {
                    self.set_flags(f);
                    self.set_r(rd, f.0, sf);
                } else {
                    self.set_xsp(rd, if sf { f.0 } else { f.0 as u32 as u64 });
                }
            }
            return Ok(());
        }
        if (i >> 24) & 1 == 1 {
            // three sources
            let (ra, o0) = ((i >> 10) & 31, (i >> 15) & 1);
            let (a, n, m) = (self.xr(ra), self.xr(rn), self.xr(rm));
            let r = match ((i >> 21) & 7, o0) {
                (0, 0) => a.wrapping_add(n.wrapping_mul(m)),
                (0, 1) => a.wrapping_sub(n.wrapping_mul(m)),
                (1, 0) => a.wrapping_add((n as i32 as i64).wrapping_mul(m as i32 as i64) as u64),
                (1, 1) => a.wrapping_sub((n as i32 as i64).wrapping_mul(m as i32 as i64) as u64),
                (2, 0) => ((n as i64 as i128 * m as i64 as i128) >> 64) as u64,
                (5, 0) => a.wrapping_add((n as u32 as u64).wrapping_mul(m as u32 as u64)),
                (5, 1) => a.wrapping_sub((n as u32 as u64).wrapping_mul(m as u32 as u64)),
                (6, 0) => ((n as u128 * m as u128) >> 64) as u64,
                _ => return Err(Fault::Undefined(i)),
            };
            self.set_r(rd, r, sf);
            return Ok(());
        }
        match (i >> 21) & 0xF {
            0 => {
                let (a, b) = (self.xr(rn), self.xr(rm));
                let f = if (i >> 30) & 1 == 1 { awc(a, !b, self.c, sf) } else { awc(a, b, self.c, sf) };
                if (i >> 29) & 1 == 1 {
                    self.set_flags(f);
                }
                self.set_r(rd, f.0, sf);
            }
            2 => {
                if self.cond((i >> 12) & 15) {
                    let b = if (i >> 11) & 1 == 1 { rm as u64 } else { self.xr(rm) };
                    let a = self.xr(rn);
                    let f = if (i >> 30) & 1 == 1 { awc(a, !b, true, sf) } else { awc(a, b, false, sf) };
                    self.set_flags(f);
                } else {
                    self.set_nzcv(i & 15);
                }
            }
            4 => {
                let r = if self.cond((i >> 12) & 15) {
                    self.xr(rn)
                } else {
                    let m = self.xr(rm);
                    match ((i >> 30) & 1, (i >> 10) & 3) {
                        (0, 0) => m,
                        (0, 1) => m.wrapping_add(1),
                        (1, 0) => !m,
                        _ => (!m).wrapping_add(1),
                    }
                };
                self.set_r(rd, r, sf);
            }
            6 => {
                let n = self.xr(rn);
                let op = (i >> 10) & 0x3F;
                if (i >> 30) & 1 == 1 {
                    if rm != 0 {
                        // pointer authentication: signatures are not kept, so signing and stripping do nothing
                        if rm == 1 {
                            self.set_x(rd, if op >= 8 && op != 16 && op != 17 { self.xr(rd) } else { n });
                            return Ok(());
                        }
                        return Err(Fault::Undefined(i));
                    }
                    let r = match (op, sf) {
                        (0, true) => n.reverse_bits(),
                        (0, false) => (n as u32).reverse_bits() as u64,
                        (1, true) => ((n & 0xFF00_FF00_FF00_FF00) >> 8) | ((n & 0x00FF_00FF_00FF_00FF) << 8),
                        (1, false) => (((n as u32 & 0xFF00_FF00) >> 8) | ((n as u32 & 0x00FF_00FF) << 8)) as u64,
                        (2, true) => ((n as u32).swap_bytes() as u64) | (((n >> 32) as u32).swap_bytes() as u64) << 32,
                        (2, false) => (n as u32).swap_bytes() as u64,
                        (3, true) => n.swap_bytes(),
                        (4, true) => n.leading_zeros() as u64,
                        (4, false) => (n as u32).leading_zeros() as u64,
                        (5, true) => ((n ^ ((n as i64) >> 1) as u64) << 1 | 1).leading_zeros() as u64,
                        (5, false) => {
                            let n = n as u32;
                            ((n ^ ((n as i32) >> 1) as u32) << 1 | 1).leading_zeros() as u64
                        }
                        (6, true) => n.trailing_zeros() as u64,
                        (6, false) => (n as u32).trailing_zeros().min(32) as u64,
                        (7, true) => n.count_ones() as u64,
                        (7, false) => (n as u32).count_ones() as u64,
                        _ => return Err(Fault::Undefined(i)),
                    };
                    self.set_r(rd, r, sf);
                } else {
                    let m = self.xr(rm);
                    let r = match (op, sf) {
                        (2, true) => if m == 0 { 0 } else { n / m },
                        (2, false) => if m as u32 == 0 { 0 } else { (n as u32 / m as u32) as u64 },
                        (3, true) => if m == 0 { 0 } else { (n as i64).wrapping_div(m as i64) as u64 },
                        (3, false) => if m as u32 == 0 { 0 } else { (n as i32).wrapping_div(m as i32) as u32 as u64 },
                        (8, true) => n << (m & 63),
                        (8, false) => ((n as u32) << (m & 31)) as u64,
                        (9, true) => n >> (m & 63),
                        (9, false) => ((n as u32) >> (m & 31)) as u64,
                        (10, true) => ((n as i64) >> (m & 63)) as u64,
                        (10, false) => ((n as i32) >> (m & 31)) as u32 as u64,
                        (11, true) => n.rotate_right((m & 63) as u32),
                        (11, false) => (n as u32).rotate_right((m & 31) as u32) as u64,
                        (16..=23, _) => crc32(n as u32, m, 1 << (op & 3), op & 4 != 0) as u64,
                        _ => return Err(Fault::Undefined(i)),
                    };
                    self.set_r(rd, r, sf);
                }
            }
            _ => return Err(Fault::Undefined(i)),
        }
        Ok(())
    }

    fn shifted(&self, rm: u32, ty: u32, amount: u32, sf: bool) -> u64 {
        let v = self.xr(rm);
        if sf {
            match ty {
                0 => v << amount,
                1 => v >> amount,
                2 => ((v as i64) >> amount) as u64,
                _ => v.rotate_right(amount),
            }
        } else {
            let v = v as u32;
            let amount = amount & 31;
            (match ty {
                0 => v << amount,
                1 => v >> amount,
                2 => ((v as i32) >> amount) as u32,
                _ => v.rotate_right(amount),
            }) as u64
        }
    }

    // --- floating point and vectors --------------------------------------------------------------

    fn simd(&mut self, i: u32) -> R {
        let top = (i >> 24) & 0x1F;
        if (i >> 30) & 1 == 0 && top == 0x1E {
            return self.fp_scalar(i);
        }
        if (i >> 30) & 1 == 0 && top == 0x1F && i >> 31 == 0 {
            // FMADD, FMSUB, FNMADD, FNMSUB
            let (rd, rn, rm, ra) = (i & 31, (i >> 5) & 31, (i >> 16) & 31, (i >> 10) & 31);
            let (o1, o0) = ((i >> 21) & 1, (i >> 15) & 1);
            match (i >> 22) & 3 {
                0 => {
                    let (a, n, m) = (self.s(ra), self.s(rn), self.s(rm));
                    let (a, n) = (if o1 == 1 { -a } else { a }, if o0 != o1 { -n } else { n });
                    self.set_s(rd, n.mul_add(m, a));
                }
                1 => {
                    let (a, n, m) = (self.d(ra), self.d(rn), self.d(rm));
                    let (a, n) = (if o1 == 1 { -a } else { a }, if o0 != o1 { -n } else { n });
                    self.set_d(rd, n.mul_add(m, a));
                }
                _ => return Err(Fault::Undefined(i)),
            }
            return Ok(());
        }
        self.adv_simd(i)
    }

    fn fp_scalar(&mut self, i: u32) -> R {
        let sf = i >> 31 == 1;
        let (rd, rn, rm) = (i & 31, (i >> 5) & 31, (i >> 16) & 31);
        let ty = (i >> 22) & 3;
        let dbl = ty == 1;
        if (i >> 21) & 1 == 0 {
            // conversions between fixed point and floating point
            let fbits = 64 - ((i >> 10) & 0x3F);
            let scale = (2.0f64).powi(fbits as i32);
            match ((i >> 19) & 3, (i >> 16) & 7) {
                (0, 2) | (0, 3) => {
                    let n = self.xr(rn);
                    let v = match ((i >> 16) & 1 == 0, sf) {
                        (true, true) => n as i64 as f64,
                        (true, false) => n as i32 as f64,
                        (false, true) => n as f64,
                        (false, false) => n as u32 as f64,
                    } / scale;
                    if dbl { self.set_d(rd, v) } else { self.set_s(rd, v as f32) }
                }
                (3, 0) | (3, 1) => {
                    let v = (if dbl { self.d(rn) } else { self.s(rn) as f64 }) * scale;
                    self.set_x(rd, f2i(v.trunc(), (i >> 16) & 1 == 0, sf));
                }
                _ => return Err(Fault::Undefined(i)),
            }
            return Ok(());
        }
        if (i >> 10) & 0x3F == 0 {
            let (rmode, opc) = ((i >> 19) & 3, (i >> 16) & 7);
            match (rmode, opc) {
                (0, 6) => {
                    let v = self.q[rn as usize];
                    self.set_x(rd, if sf { v as u64 } else { v as u32 as u64 });
                }
                (0, 7) => {
                    let v = self.xr(rn);
                    self.q[rd as usize] = if sf { v as u128 } else { v as u32 as u128 };
                }
                (1, 6) => self.set_x(rd, (self.q[rn as usize] >> 64) as u64),
                (1, 7) => {
                    let lo = self.q[rd as usize] as u64;
                    self.q[rd as usize] = lo as u128 | (self.xr(rn) as u128) << 64;
                }
                (0, 2) | (0, 3) => {
                    let n = self.xr(rn);
                    let v = match (opc == 2, sf) {
                        (true, true) => {
                            if dbl { self.set_d(rd, n as i64 as f64) } else { self.set_s(rd, n as i64 as f32) }
                            return Ok(());
                        }
                        (true, false) => n as i32 as f64,
                        (false, true) => {
                            if dbl { self.set_d(rd, n as f64) } else { self.set_s(rd, n as f32) }
                            return Ok(());
                        }
                        (false, false) => n as u32 as f64,
                    };
                    if dbl { self.set_d(rd, v) } else { self.set_s(rd, v as f32) }
                }
                (_, 0) | (_, 1) | (0, 4) | (0, 5) => {
                    let v = if dbl { self.d(rn) } else { self.s(rn) as f64 };
                    let mode = if opc >= 4 { 4 } else { rmode };
                    self.set_x(rd, f2i(round_mode(v, mode), opc & 1 == 0, sf));
                }
                _ => return Err(Fault::Undefined(i)),
            }
            return Ok(());
        }
        if (i >> 10) & 0x1F == 0b10000 {
            let op = (i >> 15) & 0x3F;
            match op {
                4 | 5 | 7 => {
                    // FCVT between precisions
                    let v = match ty {
                        0 => self.s(rn) as f64,
                        1 => self.d(rn),
                        _ => half_to_f64(self.q[rn as usize] as u16),
                    };
                    match op {
                        4 => self.set_s(rd, v as f32),
                        5 => self.set_d(rd, v),
                        _ => self.q[rd as usize] = f64_to_half(v) as u128,
                    }
                }
                _ => {
                    let f = |v: f64| -> Option<f64> {
                        Some(match op {
                            0 => v,
                            1 => v.abs(),
                            2 => -v,
                            3 => v.sqrt(),
                            8 => round_mode(v, 0),
                            9 => round_mode(v, 1),
                            10 => round_mode(v, 2),
                            11 => round_mode(v, 3),
                            12 => round_mode(v, 4),
                            14 | 15 => round_mode(v, 0),
                            _ => return None,
                        })
                    };
                    if dbl {
                        let r = f(self.d(rn)).ok_or(Fault::Undefined(i))?;
                        self.set_d(rd, r);
                    } else if op == 3 {
                        let r = self.s(rn).sqrt();
                        self.set_s(rd, r);
                    } else {
                        let r = f(self.s(rn) as f64).ok_or(Fault::Undefined(i))?;
                        self.set_s(rd, r as f32);
                    }
                }
            }
            return Ok(());
        }
        if (i >> 10) & 0xF == 0b1000 {
            let a = if dbl { self.d(rn) } else { self.s(rn) as f64 };
            let b = if (i >> 3) & 1 == 1 { 0.0 } else if dbl { self.d(rm) } else { self.s(rm) as f64 };
            self.set_nzcv(fp_flags(a, b));
            return Ok(());
        }
        if (i >> 10) & 7 == 0b100 {
            let imm8 = (i >> 13) & 0xFF;
            let v = fp_imm(imm8);
            if dbl { self.set_d(rd, v) } else { self.set_s(rd, v as f32) }
            return Ok(());
        }
        match (i >> 10) & 3 {
            1 => {
                if self.cond((i >> 12) & 15) {
                    let (a, b) = if dbl { (self.d(rn), self.d(rm)) } else { (self.s(rn) as f64, self.s(rm) as f64) };
                    self.set_nzcv(fp_flags(a, b));
                } else {
                    self.set_nzcv(i & 15);
                }
            }
            2 => {
                let op = (i >> 12) & 15;
                if dbl {
                    let (a, b) = (self.d(rn), self.d(rm));
                    let r = match op {
                        0 => a * b,
                        1 => a / b,
                        2 => a + b,
                        3 => a - b,
                        4 => fmax(a, b),
                        5 => fmin(a, b),
                        6 => fmaxnm(a, b),
                        7 => fminnm(a, b),
                        8 => -(a * b),
                        _ => return Err(Fault::Undefined(i)),
                    };
                    self.set_d(rd, r);
                } else {
                    let (a, b) = (self.s(rn), self.s(rm));
                    let r = match op {
                        0 => a * b,
                        1 => a / b,
                        2 => a + b,
                        3 => a - b,
                        4 => fmax(a as f64, b as f64) as f32,
                        5 => fmin(a as f64, b as f64) as f32,
                        6 => fmaxnm(a as f64, b as f64) as f32,
                        7 => fminnm(a as f64, b as f64) as f32,
                        8 => -(a * b),
                        _ => return Err(Fault::Undefined(i)),
                    };
                    self.set_s(rd, r);
                }
            }
            3 => {
                let src = if self.cond((i >> 12) & 15) { rn } else { rm };
                let v = self.q[src as usize];
                self.q[rd as usize] = if dbl { v as u64 as u128 } else { v as u32 as u128 };
            }
            _ => return Err(Fault::Undefined(i)),
        }
        Ok(())
    }

    fn simd_ldst_multi(&mut self, i: u32) -> R {
        let (q, post, l) = ((i >> 30) & 1, (i >> 23) & 1 == 1, (i >> 22) & 1 == 1);
        let (rm, opcode, size, rn, rt) = ((i >> 16) & 31, (i >> 12) & 15, (i >> 10) & 3, (i >> 5) & 31, i & 31);
        // registers, elements per structure
        let (rpt, selem) = match opcode {
            0b0000 => (1, 4),
            0b0010 => (4, 1),
            0b0100 => (1, 3),
            0b0110 => (3, 1),
            0b0111 => (1, 1),
            0b1000 => (1, 2),
            0b1010 => (2, 1),
            _ => return Err(Fault::Undefined(i)),
        };
        let ebytes = 1u32 << size;
        let elements = (if q == 1 { 16 } else { 8 }) / ebytes;
        let base = self.xsp(rn);
        let mut a = base;
        for r in 0..rpt {
            for e in 0..elements {
                for s in 0..selem {
                    let reg = ((rt + r + s) & 31) as usize;
                    if l {
                        if e == 0 {
                            self.q[reg] = 0;
                        }
                        let v = load_v(a, ebytes) as u64;
                        set_lane(&mut self.q[reg], ebytes * 8, e, v);
                    } else {
                        store_v(a, ebytes, lane(self.q[reg], ebytes * 8, e) as u128);
                    }
                    a += ebytes as u64;
                }
            }
        }
        if post {
            let off = if rm == 31 { a - base } else { self.xr(rm) };
            self.set_xsp(rn, base.wrapping_add(off));
        }
        Ok(())
    }

    fn simd_ldst_single(&mut self, i: u32) -> R {
        let (q, post, l, r) = ((i >> 30) & 1, (i >> 23) & 1 == 1, (i >> 22) & 1 == 1, (i >> 21) & 1);
        let (rm, opcode, s, size, rn, rt) = ((i >> 16) & 31, (i >> 13) & 7, (i >> 12) & 1, (i >> 10) & 3, (i >> 5) & 31, i & 31);
        let selem = (((opcode & 1) << 1) | r) + 1;
        let mut replicate_all = false;
        let (scale, index) = match opcode >> 1 {
            3 => {
                replicate_all = true;
                (size, 0)
            }
            0 => (0, (q << 3) | (s << 2) | size),
            1 => (1, (q << 2) | (s << 1) | (size >> 1)),
            _ if size & 1 == 0 => (2, (q << 1) | s),
            _ => (3, q),
        };
        let ebytes = 1u32 << scale;
        let base = self.xsp(rn);
        let mut a = base;
        for k in 0..selem {
            let reg = ((rt + k) & 31) as usize;
            if replicate_all {
                let v = load_v(a, ebytes) as u64;
                let lanes = (if q == 1 { 16 } else { 8 }) / ebytes;
                self.q[reg] = map1(0, ebytes * 8, lanes, |_| v);
            } else if l {
                let v = load_v(a, ebytes) as u64;
                set_lane(&mut self.q[reg], ebytes * 8, index, v);
            } else {
                store_v(a, ebytes, lane(self.q[reg], ebytes * 8, index) as u128);
            }
            a += ebytes as u64;
        }
        if post {
            let off = if rm == 31 { a - base } else { self.xr(rm) };
            self.set_xsp(rn, base.wrapping_add(off));
        }
        Ok(())
    }

    fn adv_simd(&mut self, i: u32) -> R {
        let (rd, rn, rm) = ((i & 31) as usize, ((i >> 5) & 31) as usize, ((i >> 16) & 31) as usize);
        let q = (i >> 30) & 1;
        let u = (i >> 29) & 1 == 1;
        let size = (i >> 22) & 3;
        let scalar = (i >> 28) & 1 == 1;
        let bits = if scalar { 0 } else if q == 1 { 128 } else { 64 };
        let keep = |v: u128| if q == 1 || scalar { v } else { v as u64 as u128 };
        let (a, b) = (self.q[rn], self.q[rm]);

        if !scalar {
            // AES rounds are not provided
            if i & 0xBFE0_8400 == 0x0E00_0000 {
                // TBL / TBX
                let len = ((i >> 13) & 3) + 1;
                let tbx = (i >> 12) & 1 == 1;
                let mut table = [0u8; 64];
                for k in 0..len {
                    table[(k * 16) as usize..(k * 16 + 16) as usize].copy_from_slice(&self.q[(rn + k as usize) & 31].to_le_bytes());
                }
                let idx = b.to_le_bytes();
                let mut out = if tbx { self.q[rd].to_le_bytes() } else { [0u8; 16] };
                for k in 0..(bits / 8) as usize {
                    if (idx[k] as u32) < len * 16 {
                        out[k] = table[idx[k] as usize];
                    } else if !tbx {
                        out[k] = 0;
                    }
                }
                self.q[rd] = keep(u128::from_le_bytes(out));
                return Ok(());
            }
            if i & 0xBF20_8C00 == 0x0E00_0800 {
                // UZP1/2, TRN1/2, ZIP1/2
                let esize = 8 << size;
                let lanes = bits / esize;
                let (op, part) = ((i >> 12) & 3, (i >> 14) & 1);
                let mut r = 0u128;
                for k in 0..lanes {
                    let v = match op {
                        1 => {
                            let j = 2 * k + part;
                            if j < lanes { lane(a, esize, j) } else { lane(b, esize, j - lanes) }
                        }
                        2 => {
                            if k % 2 == 0 { lane(a, esize, k + part) } else { lane(b, esize, k - 1 + part) }
                        }
                        3 => {
                            let j = k / 2 + part * lanes / 2;
                            if k % 2 == 0 { lane(a, esize, j) } else { lane(b, esize, j) }
                        }
                        _ => return Err(Fault::Undefined(i)),
                    };
                    set_lane(&mut r, esize, k, v);
                }
                self.q[rd] = r;
                return Ok(());
            }
            if i & 0xBFE0_8400 == 0x2E00_0000 {
                // EXT
                let pos = (i >> 11) & 15;
                let n = bits / 8;
                let (ab, bb) = (a.to_le_bytes(), b.to_le_bytes());
                let mut out = [0u8; 16];
                for k in 0..n {
                    let j = k + pos;
                    out[k as usize] = if j < n { ab[j as usize] } else { bb[(j - n) as usize] };
                }
                self.q[rd] = u128::from_le_bytes(out);
                return Ok(());
            }
            if i & 0x9FF8_0400 == 0x0F00_0400 {
                return self.simd_imm(i);
            }
        }
        if i & 0x8FE0_8400 == 0x0E00_0400 {
            // copies: DUP, INS, UMOV, SMOV
            let imm5 = (i >> 16) & 31;
            let imm4 = (i >> 11) & 15;
            let sz = imm5.trailing_zeros();
            if sz > 3 {
                return Err(Fault::Undefined(i));
            }
            let esize = 8 << sz;
            let index = imm5 >> (sz + 1);
            if scalar {
                self.q[rd] = lane(a, esize, index) as u128;
                return Ok(());
            }
            if u {
                let src = (imm4 >> sz) & (15 >> sz);
                let v = lane(a, esize, src);
                set_lane(&mut self.q[rd], esize, index, v);
                return Ok(());
            }
            match imm4 {
                0 => {
                    let v = lane(a, esize, index);
                    self.q[rd] = map1(0, esize, bits / esize, |_| v);
                }
                1 => {
                    let v = self.xr(rn as u32);
                    self.q[rd] = map1(0, esize, bits / esize, |_| v);
                }
                3 => {
                    let v = self.xr(rn as u32);
                    set_lane(&mut self.q[rd], esize, index, v);
                }
                5 => {
                    let v = sext(lane(a, esize, index), esize);
                    self.set_x(rd as u32, if q == 1 { v } else { v as u32 as u64 });
                }
                7 => self.set_x(rd as u32, lane(a, esize, index)),
                _ => return Err(Fault::Undefined(i)),
            }
            return Ok(());
        }
        let lanes_of = |esize: u32| if scalar { 1 } else { bits / esize };

        if i & 0x8F20_0400 == 0x0E20_0400 {
            // three registers of the same type
            let opcode = (i >> 11) & 31;
            let esize = 8 << size;
            let lanes = lanes_of(esize);
            if opcode >= 0b11000 {
                let dbl = size & 1 == 1;
                let fl = if scalar { 1 } else { bits / if dbl { 64 } else { 32 } };
                let hi = size >> 1 == 1;
                let acc = self.q[rd];
                let pair = |a: u128, b: u128, fd: fn(f64, f64) -> f64| -> u128 {
                    let es = if dbl { 64 } else { 32 };
                    let get = |v: u128, k: u32| if dbl { f64::from_bits(lane(v, 64, k)) } else { f32::from_bits(lane(v, 32, k) as u32) as f64 };
                    let mut r = 0u128;
                    for k in 0..fl {
                        let (src, j) = if k < fl / 2 { (a, k) } else { (b, k - fl / 2) };
                        let v = fd(get(src, 2 * j), get(src, 2 * j + 1));
                        set_lane(&mut r, es, k, if dbl { v.to_bits() } else { (v as f32).to_bits() as u64 });
                    }
                    r
                };
                let r = match (u, hi, opcode) {
                    (false, false, 0b11000) => fmap2(a, b, dbl, fl, fmaxnm, |x, y| fmaxnm(x as f64, y as f64) as f32),
                    (false, true, 0b11000) => fmap2(a, b, dbl, fl, fminnm, |x, y| fminnm(x as f64, y as f64) as f32),
                    (false, false, 0b11001) => fmap2(acc, fmap2(a, b, dbl, fl, |x, y| x * y, |x, y| x * y), dbl, fl, |x, y| x + y, |x, y| x + y),
                    (false, true, 0b11001) => fmap2(acc, fmap2(a, b, dbl, fl, |x, y| x * y, |x, y| x * y), dbl, fl, |x, y| x - y, |x, y| x - y),
                    (false, false, 0b11010) => fmap2(a, b, dbl, fl, |x, y| x + y, |x, y| x + y),
                    (false, true, 0b11010) => fmap2(a, b, dbl, fl, |x, y| x - y, |x, y| x - y),
                    (false, false, 0b11011) | (true, false, 0b11011) => fmap2(a, b, dbl, fl, |x, y| x * y, |x, y| x * y),
                    (false, false, 0b11100) => fcmp(a, b, dbl, fl, |x, y| x == y),
                    (false, false, 0b11110) => fmap2(a, b, dbl, fl, fmax, |x, y| fmax(x as f64, y as f64) as f32),
                    (false, true, 0b11110) => fmap2(a, b, dbl, fl, fmin, |x, y| fmin(x as f64, y as f64) as f32),
                    (true, false, 0b11010) => pair(a, b, |x, y| x + y),
                    (true, true, 0b11010) => fmap2(a, b, dbl, fl, |x, y| (x - y).abs(), |x, y| (x - y).abs()),
                    (true, false, 0b11100) => fcmp(a, b, dbl, fl, |x, y| x >= y),
                    (true, true, 0b11100) => fcmp(a, b, dbl, fl, |x, y| x > y),
                    (true, false, 0b11101) => fcmp(a, b, dbl, fl, |x, y| x.abs() >= y.abs()),
                    (true, true, 0b11101) => fcmp(a, b, dbl, fl, |x, y| x.abs() > y.abs()),
                    (true, false, 0b11110) => pair(a, b, fmax),
                    (true, true, 0b11110) => pair(a, b, fmin),
                    (true, false, 0b11111) => fmap2(a, b, dbl, fl, |x, y| x / y, |x, y| x / y),
                    _ => return Err(Fault::Undefined(i)),
                };
                self.q[rd] = r;
                return Ok(());
            }
            let all = u64::MAX;
            let pairwise = |f: &dyn Fn(u64, u64) -> u64| -> u128 {
                let mut r = 0u128;
                for k in 0..lanes {
                    let (src, j) = if k < lanes / 2 { (a, k) } else { (b, k - lanes / 2) };
                    set_lane(&mut r, esize, k, f(lane(src, esize, 2 * j), lane(src, esize, 2 * j + 1)));
                }
                r
            };
            let r = match opcode {
                0b00011 => keep(match (u, size) {
                    (false, 0) => a & b,
                    (false, 1) => a & !b,
                    (false, 2) => a | b,
                    (false, _) => a | !b,
                    (true, 0) => a ^ b,
                    (true, 1) => {
                        let d = self.q[rd];
                        (d & a) | (!d & b)
                    }
                    (true, 2) => {
                        let d = self.q[rd];
                        (d & !b) | (a & b)
                    }
                    (true, _) => {
                        let d = self.q[rd];
                        (d & b) | (a & !b)
                    }
                }),
                0b00000 => map2(a, b, esize, lanes, |x, y| if u { ((x as u128 + y as u128) >> 1) as u64 } else { ((sx(x, esize) as i128 + sx(y, esize) as i128) >> 1) as u64 }),
                0b00010 => map2(a, b, esize, lanes, |x, y| if u { ((x as u128 + y as u128 + 1) >> 1) as u64 } else { ((sx(x, esize) as i128 + sx(y, esize) as i128 + 1) >> 1) as u64 }),
                0b00100 => map2(a, b, esize, lanes, |x, y| if u { ((x as i128 - y as i128) >> 1) as u64 } else { ((sx(x, esize) as i128 - sx(y, esize) as i128) >> 1) as u64 }),
                0b00001 => map2(a, b, esize, lanes, |x, y| if u { sat_u(x as i128 + y as i128, esize) } else { sat_s(sx(x, esize) as i128 + sx(y, esize) as i128, esize) }),
                0b00101 => map2(a, b, esize, lanes, |x, y| if u { sat_u(x as i128 - y as i128, esize) } else { sat_s(sx(x, esize) as i128 - sx(y, esize) as i128, esize) }),
                0b00110 => map2(a, b, esize, lanes, |x, y| if if u { x > y } else { sx(x, esize) > sx(y, esize) } { all } else { 0 }),
                0b00111 => map2(a, b, esize, lanes, |x, y| if if u { x >= y } else { sx(x, esize) >= sx(y, esize) } { all } else { 0 }),
                0b01000 | 0b01010 => map2(a, b, esize, lanes, |x, y| {
                    let sh = y as i8 as i32;
                    let round = opcode == 0b01010;
                    if sh >= 0 {
                        if sh as u32 >= esize { 0 } else { x << sh }
                    } else {
                        let n = (-sh) as u32;
                        let add = if round && n <= 64 { 1i128 << (n - 1) } else { 0 };
                        if u {
                            if n > esize { 0 } else { ((x as i128 + add) >> n) as u64 }
                        } else {
                            ((sx(x, esize) as i128 + add) >> n.min(127)) as u64
                        }
                    }
                }),
                0b01100 => map2(a, b, esize, lanes, |x, y| if u { x.max(y) } else if sx(x, esize) > sx(y, esize) { x } else { y }),
                0b01101 => map2(a, b, esize, lanes, |x, y| if u { x.min(y) } else if sx(x, esize) < sx(y, esize) { x } else { y }),
                0b01110 => map2(a, b, esize, lanes, |x, y| if u { x.abs_diff(y) } else { sx(x, esize).abs_diff(sx(y, esize)) }),
                0b01111 => {
                    let d = map2(a, b, esize, lanes, |x, y| if u { x.abs_diff(y) } else { sx(x, esize).abs_diff(sx(y, esize)) });
                    map2(self.q[rd], d, esize, lanes, |x, y| x.wrapping_add(y))
                }
                0b10000 => map2(a, b, esize, lanes, |x, y| if u { x.wrapping_sub(y) } else { x.wrapping_add(y) }),
                0b10001 => map2(a, b, esize, lanes, |x, y| if if u { x == y } else { x & y != 0 } { all } else { 0 }),
                0b10010 => {
                    let p = map2(a, b, esize, lanes, |x, y| x.wrapping_mul(y));
                    map2(self.q[rd], p, esize, lanes, |x, y| if u { x.wrapping_sub(y) } else { x.wrapping_add(y) })
                }
                0b10011 if !u => map2(a, b, esize, lanes, |x, y| x.wrapping_mul(y)),
                0b10011 => map2(a, b, 8, lanes, |x, y| pmul(x, y) & 0xFF),
                0b10100 => pairwise(&|x, y| if u { x.max(y) } else if sx(x, esize) > sx(y, esize) { x } else { y }),
                0b10101 => pairwise(&|x, y| if u { x.min(y) } else if sx(x, esize) < sx(y, esize) { x } else { y }),
                0b10111 if !u => pairwise(&|x, y| x.wrapping_add(y)),
                _ => return Err(Fault::Undefined(i)),
            };
            self.q[rd] = r;
            return Ok(());
        }
        if i & 0x8F20_0C00 == 0x0E20_0000 {
            // three registers, different sizes (long, wide, narrow)
            let opcode = (i >> 12) & 15;
            let esize = 8 << size;
            let half = 64 / esize;
            let part = if q == 1 && !scalar { half } else { 0 };
            let ext = |v: u64| -> i128 { if u { v as i128 } else { sx(v, esize) as i128 } };
            let wide = esize * 2;
            let mut r = 0u128;
            match opcode {
                0 | 2 | 5 | 7 | 8 | 10 | 12 => {
                    for k in 0..half {
                        let (x, y) = (ext(lane(a, esize, part + k)), ext(lane(b, esize, part + k)));
                        let acc = lane(self.q[rd], wide, k) as i128;
                        let v = match opcode {
                            0 => x + y,
                            2 => x - y,
                            5 => acc + (x - y).abs(),
                            7 => (x - y).abs(),
                            8 => acc + x * y,
                            10 => acc - x * y,
                            _ => x * y,
                        };
                        set_lane(&mut r, wide, k, v as u64);
                    }
                }
                1 | 3 => {
                    for k in 0..half {
                        let (x, y) = (lane(a, wide, k), ext(lane(b, esize, part + k)) as u64);
                        set_lane(&mut r, wide, k, if opcode == 1 { x.wrapping_add(y) } else { x.wrapping_sub(y) });
                    }
                }
                4 | 6 => {
                    // ADDHN / SUBHN (and rounding forms): high half of the wide result
                    r = if q == 1 { self.q[rd] as u64 as u128 } else { 0 };
                    for k in 0..half {
                        let (x, y) = (lane(a, wide, k), lane(b, wide, k));
                        let mut v = if opcode == 4 { x.wrapping_add(y) } else { x.wrapping_sub(y) };
                        if u {
                            v = v.wrapping_add(1 << (esize - 1));
                        }
                        set_lane(&mut r, esize, part + k, (v & ones(wide)) >> esize);
                    }
                }
                14 if !u => {
                    if size == 3 {
                        let (x, y) = (lane(a, 64, part.min(1)), lane(b, 64, part.min(1)));
                        r = pmul128(x, y);
                    } else {
                        for k in 0..half {
                            set_lane(&mut r, wide, k, pmul(lane(a, esize, part + k), lane(b, esize, part + k)));
                        }
                    }
                }
                _ => return Err(Fault::Undefined(i)),
            }
            self.q[rd] = r;
            return Ok(());
        }
        if i & 0x8F3E_0C00 == 0x0E20_0800 {
            return self.simd_misc(i);
        }
        if i & 0x8F3E_0C00 == 0x0E30_0800 {
            // reductions across lanes; the scalar encoding is the pairwise form
            let opcode = (i >> 12) & 31;
            let esize = 8 << size;
            if scalar {
                let r = match (u, opcode) {
                    (false, 0b11011) => lane(a, 64, 0).wrapping_add(lane(a, 64, 1)) as u128,
                    (true, 0b01101) | (true, 0b01100) | (true, 0b01111) => {
                        let dbl = size & 1 == 1;
                        let (x, y) = if dbl { (f64::from_bits(a as u64), f64::from_bits((a >> 64) as u64)) } else { (f32::from_bits(a as u32) as f64, f32::from_bits((a >> 32) as u32) as f64) };
                        let v = match (opcode, size >> 1) {
                            (0b01101, _) => x + y,
                            (0b01100, 0) => fmaxnm(x, y),
                            (0b01100, _) => fminnm(x, y),
                            (_, 0) => fmax(x, y),
                            _ => fmin(x, y),
                        };
                        if dbl { v.to_bits() as u128 } else { (v as f32).to_bits() as u128 }
                    }
                    _ => return Err(Fault::Undefined(i)),
                };
                self.q[rd] = r;
                return Ok(());
            }
            let lanes = bits / esize;
            let vals = (0..lanes).map(|k| lane(a, esize, k));
            let r: u128 = match (u, opcode) {
                (false, 0b11011) => (vals.fold(0u64, |s, v| s.wrapping_add(v)) & ones(esize)) as u128,
                (_, 0b00011) => {
                    let s: i128 = vals.map(|v| if u { v as i128 } else { sx(v, esize) as i128 }).sum();
                    (s as u64 & ones(esize * 2)) as u128
                }
                (true, 0b01010) => vals.max().unwrap_or(0) as u128,
                (true, 0b11010) => vals.min().unwrap_or(0) as u128,
                (false, 0b01010) => (vals.map(|v| sx(v, esize)).max().unwrap_or(0) as u64 & ones(esize)) as u128,
                (false, 0b11010) => (vals.map(|v| sx(v, esize)).min().unwrap_or(0) as u64 & ones(esize)) as u128,
                (true, 0b01100) | (true, 0b01111) => {
                    // FMAXNMV/FMINNMV/FMAXV/FMINV on four singles
                    let f = (0..4).map(|k| f32::from_bits(lane(a, 32, k) as u32) as f64);
                    let v = match (opcode, size >> 1) {
                        (0b01100, 0) => f.reduce(fmaxnm),
                        (0b01100, _) => f.reduce(fminnm),
                        (_, 0) => f.reduce(fmax),
                        _ => f.reduce(fmin),
                    };
                    (v.unwrap_or(0.0) as f32).to_bits() as u128
                }
                _ => return Err(Fault::Undefined(i)),
            };
            self.q[rd] = r;
            return Ok(());
        }
        if i & 0x8F80_0400 == 0x0F00_0400 && (i >> 19) & 15 != 0 {
            return self.simd_shift(i);
        }
        if i & 0x8F00_0400 == 0x0F00_0000 {
            return self.simd_indexed(i);
        }
        Err(Fault::Undefined(i))
    }

    fn simd_imm(&mut self, i: u32) -> R {
        let rd = (i & 31) as usize;
        let (q, op, cmode) = ((i >> 30) & 1, (i >> 29) & 1, (i >> 12) & 15);
        let imm8 = (((i >> 16) & 7) << 5 | ((i >> 5) & 31)) as u64;
        let imm64 = match cmode >> 1 {
            0..=3 => replicate(imm8 << (8 * (cmode >> 1)), 32),
            4 | 5 => replicate(imm8 << (8 * ((cmode >> 1) & 1)), 16),
            6 => replicate(if cmode & 1 == 0 { imm8 << 8 | 0xFF } else { imm8 << 16 | 0xFFFF }, 32),
            _ => match (cmode & 1, op) {
                (0, 0) => replicate(imm8, 8),
                (0, _) => (0..8).fold(0u64, |v, k| if (imm8 >> k) & 1 == 1 { v | 0xFF << (8 * k) } else { v }),
                (_, 0) => replicate((fp_imm(imm8 as u32) as f32).to_bits() as u64, 32),
                _ => fp_imm(imm8 as u32).to_bits(),
            },
        };
        let full = |v: u64| if q == 1 { v as u128 | (v as u128) << 64 } else { v as u128 };
        let v = full(imm64);
        let orr_bic = cmode & 1 == 1 && cmode < 12;
        self.q[rd] = match (op, orr_bic) {
            (0, false) => v,
            (0, true) => self.q[rd] | v,
            (_, true) => self.q[rd] & !v,
            (_, false) if cmode >> 1 == 7 => v,
            _ => full(!imm64),
        };
        if q == 0 {
            self.q[rd] &= u64::MAX as u128;
        }
        Ok(())
    }

    fn simd_misc(&mut self, i: u32) -> R {
        let (rd, rn) = ((i & 31) as usize, ((i >> 5) & 31) as usize);
        let q = (i >> 30) & 1;
        let u = (i >> 29) & 1 == 1;
        let size = (i >> 22) & 3;
        let scalar = (i >> 28) & 1 == 1;
        let opcode = (i >> 12) & 31;
        let bits = if q == 1 { 128 } else { 64 };
        let esize = 8 << size;
        let lanes = if scalar { 1 } else { bits / esize };
        let a = self.q[rn];
        let all = u64::MAX;
        let dbl = size & 1 == 1;
        let fl = if scalar { 1 } else { bits / if dbl { 64 } else { 32 } };
        let fes = if dbl { 64 } else { 32 };
        let r = match opcode {
            0b00000 => {
                let group = if u { 32 } else { 64 };
                let per = group / esize;
                let mut r = 0u128;
                for k in 0..lanes {
                    set_lane(&mut r, esize, k, lane(a, esize, k / per * per + (per - 1 - k % per)));
                }
                r
            }
            0b00001 => map1(a, 16, bits / 16, |x| (x as u16).swap_bytes() as u64),
            0b00010 | 0b00110 => {
                let mut r = 0u128;
                for k in 0..lanes / 2 {
                    let (x, y) = (lane(a, esize, 2 * k), lane(a, esize, 2 * k + 1));
                    let s = if u { x.wrapping_add(y) } else { (sx(x, esize) + sx(y, esize)) as u64 };
                    let acc = if opcode == 0b00110 { lane(self.q[rd], esize * 2, k) } else { 0 };
                    set_lane(&mut r, esize * 2, k, s.wrapping_add(acc));
                }
                r
            }
            0b00100 => map1(a, esize, lanes, |x| if u { (x << (64 - esize) | ones(64 - esize)).leading_zeros() as u64 } else { ((x ^ (sx(x, esize) >> 1) as u64 & ones(esize)) << (64 - esize) | ones(64 - esize)).leading_zeros() as u64 - 1 }),
            0b00101 if !u => map1(a, 8, bits / 8, |x| x.count_ones() as u64),
            0b00101 if size == 0 => !a & if q == 1 { u128::MAX } else { u64::MAX as u128 },
            0b00101 => map1(a, 8, bits / 8, |x| (x as u8).reverse_bits() as u64),
            0b01000 => map1(a, esize, lanes, |x| if if u { sx(x, esize) >= 0 } else { sx(x, esize) > 0 } { all } else { 0 }),
            0b01001 => map1(a, esize, lanes, |x| if if u { sx(x, esize) <= 0 } else { x == 0 } { all } else { 0 }),
            0b01010 => map1(a, esize, lanes, |x| if sx(x, esize) < 0 { all } else { 0 }),
            0b01011 => map1(a, esize, lanes, |x| if u { (sx(x, esize)).wrapping_neg() as u64 } else { sx(x, esize).unsigned_abs() }),
            0b10010 | 0b10100 => {
                // XTN, SQXTUN, SQXTN, UQXTN (narrow into the lower or upper half)
                let half = esize;
                let wide = esize * 2;
                let n = 64 / half;
                let n = if scalar { 1 } else { n };
                let mut part = 0u128;
                for k in 0..n {
                    let x = lane(a, wide, k);
                    let v = match (opcode, u) {
                        (0b10010, false) => x,
                        (0b10010, true) => sat_u(sx(x, wide) as i128, half),
                        (_, false) => sat_s(sx(x, wide) as i128, half),
                        _ => sat_u(x as i128, half),
                    };
                    set_lane(&mut part, half, k, v);
                }
                if q == 1 && !scalar { (self.q[rd] as u64 as u128) | part << 64 } else { part }
            }
            0b10011 if u => {
                let part = if q == 1 { 64 / esize } else { 0 };
                let mut r = 0u128;
                for k in 0..64 / esize {
                    set_lane(&mut r, esize * 2, k, lane(a, esize, part + k) << esize);
                }
                r
            }
            0b10110 if !u => {
                // FCVTN: double to single (single to half is not provided)
                if !dbl {
                    return Err(Fault::Undefined(i));
                }
                let lo = (f64::from_bits(a as u64) as f32).to_bits() as u128 | ((f64::from_bits((a >> 64) as u64) as f32).to_bits() as u128) << 32;
                if q == 1 { (self.q[rd] as u64 as u128) | lo << 64 } else { lo }
            }
            0b10111 if !u => {
                if !dbl {
                    return Err(Fault::Undefined(i));
                }
                let src = if q == 1 { (a >> 64) as u64 } else { a as u64 };
                (f32::from_bits(src as u32) as f64).to_bits() as u128 | ((f32::from_bits((src >> 32) as u32) as f64).to_bits() as u128) << 64
            }
            0b11000 | 0b11001 if size >> 1 == 0 || opcode == 0b11000 || !u => {
                let mode = match (opcode, size >> 1, u) {
                    (0b11000, 0, false) => 0,
                    (0b11000, 0, true) => 4,
                    (0b11000, _, false) => 1,
                    (0b11000, _, true) => 0,
                    (_, 0, false) => 2,
                    (_, 0, true) => 0,
                    _ => 3,
                };
                fmap1(a, dbl, fl, |x| round_mode(x, mode))
            }
            0b11010 | 0b11011 | 0b11100 => {
                let mode = match (opcode, size >> 1) {
                    (0b11010, 0) => 0,
                    (0b11010, _) => 1,
                    (0b11011, 0) => 2,
                    (0b11011, _) => 3,
                    _ => 4,
                };
                if dbl {
                    map1(a, 64, fl, |x| f2i(round_mode(f64::from_bits(x), mode), !u, true))
                } else {
                    map1(a, 32, fl, |x| f2i(round_mode(f32::from_bits(x as u32) as f64, mode), !u, false))
                }
            }
            0b11101 if size >> 1 == 0 => {
                if dbl {
                    map1(a, 64, fl, |x| (if u { x as f64 } else { x as i64 as f64 }).to_bits())
                } else {
                    map1(a, 32, fl, |x| (if u { x as u32 as f32 } else { x as i32 as f32 }).to_bits() as u64)
                }
            }
            0b01100 => fcmp(a, 0, dbl, fl, |x, _| if u { x >= 0.0 } else { x > 0.0 }),
            0b01101 => fcmp(a, 0, dbl, fl, |x, _| if u { x <= 0.0 } else { x == 0.0 }),
            0b01110 => fcmp(a, 0, dbl, fl, |x, _| x < 0.0),
            0b01111 => map1(a, fes, fl, |x| if u { x ^ 1 << (fes - 1) } else { x & !(1 << (fes - 1)) }),
            0b11111 if u => {
                if dbl { fmap1(a, true, fl, f64::sqrt) } else { map1(a, 32, fl, |x| f32::from_bits(x as u32).sqrt().to_bits() as u64) }
            }
            _ => return Err(Fault::Undefined(i)),
        };
        self.q[rd] = r;
        Ok(())
    }

    fn simd_shift(&mut self, i: u32) -> R {
        let (rd, rn) = ((i & 31) as usize, ((i >> 5) & 31) as usize);
        let q = (i >> 30) & 1;
        let u = (i >> 29) & 1 == 1;
        let scalar = (i >> 28) & 1 == 1;
        let immh = (i >> 19) & 15;
        let immhb = (i >> 16) & 0x7F;
        let opcode = (i >> 11) & 31;
        let esize = 8u32 << (31 - immh.leading_zeros());
        let bits = if q == 1 { 128 } else { 64 };
        let lanes = if scalar { 1 } else { bits / esize };
        let right = 2 * esize - immhb;
        let left = immhb.wrapping_sub(esize);
        let a = self.q[rn];
        let shr = |x: u64, round: bool| -> u64 {
            let add = if round { 1i128 << (right - 1) } else { 0 };
            if u { ((x as i128 + add) >> right) as u64 } else { ((sx(x, esize) as i128 + add) >> right) as u64 }
        };
        let r = match opcode {
            0b00000 => map1(a, esize, lanes, |x| shr(x, false)),
            0b00100 => map1(a, esize, lanes, |x| shr(x, true)),
            0b00010 => map2(self.q[rd], a, esize, lanes, |d, x| d.wrapping_add(shr(x, false))),
            0b00110 => map2(self.q[rd], a, esize, lanes, |d, x| d.wrapping_add(shr(x, true))),
            0b01000 if u => {
                let mask = if right >= 64 { 0 } else { ones(esize) >> right };
                map2(self.q[rd], a, esize, lanes, |d, x| (d & !mask) | ((x >> right.min(63)) & mask))
            }
            0b01010 if !u => map1(a, esize, lanes, |x| x << left),
            0b01010 => {
                let mask = ones(esize) << left;
                map2(self.q[rd], a, esize, lanes, |d, x| (d & !mask) | (x << left))
            }
            0b10000 | 0b10001 | 0b10010 | 0b10011 => {
                // narrowing right shifts
                let half = esize;
                let wide = esize * 2;
                let n = if scalar { 1 } else { 64 / half };
                let rsh = 2 * half - immhb;
                let round = opcode & 1 == 1;
                let mut part = 0u128;
                for k in 0..n {
                    let x = lane(a, wide, k);
                    let add = if round { 1i128 << (rsh - 1) } else { 0 };
                    let v = match (opcode >> 1, u) {
                        (0b1000, false) => (((x as i128) + add) >> rsh) as u64,
                        (0b1000, true) => sat_u((sx(x, wide) as i128 + add) >> rsh, half),
                        (_, false) => sat_s((sx(x, wide) as i128 + add) >> rsh, half),
                        _ => sat_u((x as i128 + add) >> rsh, half),
                    };
                    set_lane(&mut part, half, k, v);
                }
                if q == 1 && !scalar { (self.q[rd] as u64 as u128) | part << 64 } else { part }
            }
            0b10100 => {
                let part = if q == 1 { 64 / esize } else { 0 };
                let mut r = 0u128;
                for k in 0..64 / esize {
                    let x = lane(a, esize, part + k);
                    set_lane(&mut r, esize * 2, k, (if u { x } else { sx(x, esize) as u64 }) << left);
                }
                r
            }
            0b11100 => {
                let scale = (2.0f64).powi(right as i32);
                if esize == 64 {
                    map1(a, 64, lanes, |x| ((if u { x as f64 } else { x as i64 as f64 }) / scale).to_bits())
                } else {
                    map1(a, 32, lanes, |x| (((if u { x as u32 as f64 } else { x as i32 as f64 }) / scale) as f32).to_bits() as u64)
                }
            }
            0b11111 => {
                let scale = (2.0f64).powi(right as i32);
                if esize == 64 {
                    map1(a, 64, lanes, |x| f2i((f64::from_bits(x) * scale).trunc(), !u, true))
                } else {
                    map1(a, 32, lanes, |x| f2i((f32::from_bits(x as u32) as f64 * scale).trunc(), !u, false))
                }
            }
            _ => return Err(Fault::Undefined(i)),
        };
        self.q[rd] = r;
        Ok(())
    }

    /// Operations with one element of a vector as the second operand.
    fn simd_indexed(&mut self, i: u32) -> R {
        let (rd, rn) = ((i & 31) as usize, ((i >> 5) & 31) as usize);
        let q = (i >> 30) & 1;
        let u = (i >> 29) & 1 == 1;
        let scalar = (i >> 28) & 1 == 1;
        let size = (i >> 22) & 3;
        let (l, m, h) = ((i >> 21) & 1, (i >> 20) & 1, (i >> 11) & 1);
        let opcode = (i >> 12) & 15;
        let bits = if q == 1 { 128 } else { 64 };
        let a = self.q[rn];
        let fp = matches!(opcode, 0b0001 | 0b0101 | 0b1001);
        if fp {
            let dbl = size & 1 == 1;
            let (index, rm) = if dbl { (h, (m << 4) | ((i >> 16) & 15)) } else { ((h << 1) | l, (m << 4) | ((i >> 16) & 15)) };
            let es = if dbl { 64 } else { 32 };
            let e = lane(self.q[rm as usize], es, index);
            let lanes = if scalar { 1 } else { bits / es };
            let b = map1(0, es, lanes, |_| e);
            let acc = self.q[rd];
            let prod = fmap2(a, b, dbl, lanes, |x, y| x * y, |x, y| x * y);
            self.q[rd] = match opcode {
                0b1001 => prod,
                0b0001 => fmap2(acc, prod, dbl, lanes, |x, y| x + y, |x, y| x + y),
                _ => fmap2(acc, prod, dbl, lanes, |x, y| x - y, |x, y| x - y),
            };
            return Ok(());
        }
        let esize = 8 << size;
        let (index, rm) = match size {
            1 => ((h << 2) | (l << 1) | m, (i >> 16) & 15),
            2 => ((h << 1) | l, (m << 4) | ((i >> 16) & 15)),
            _ => return Err(Fault::Undefined(i)),
        };
        let e = lane(self.q[rm as usize], esize, index);
        let lanes = if scalar { 1 } else { bits / esize };
        let acc = self.q[rd];
        self.q[rd] = match (u, opcode) {
            (false, 0b1000) => map1(a, esize, lanes, |x| x.wrapping_mul(e)),
            (true, 0b0000) => map2(acc, a, esize, lanes, |d, x| d.wrapping_add(x.wrapping_mul(e))),
            (true, 0b0100) => map2(acc, a, esize, lanes, |d, x| d.wrapping_sub(x.wrapping_mul(e))),
            (_, 0b1010) | (_, 0b0010) | (_, 0b0110) => {
                let part = if q == 1 { 64 / esize } else { 0 };
                let ext = |v: u64| if u { v as i128 } else { sx(v, esize) as i128 };
                let mut r = 0u128;
                for k in 0..64 / esize {
                    let p = ext(lane(a, esize, part + k)) * ext(e);
                    let d = lane(acc, esize * 2, k) as i128;
                    let v = match opcode {
                        0b1010 => p,
                        0b0010 => d + p,
                        _ => d - p,
                    };
                    set_lane(&mut r, esize * 2, k, v as u64);
                }
                r
            }
            _ => return Err(Fault::Undefined(i)),
        };
        Ok(())
    }
}

fn pmul(a: u64, b: u64) -> u64 {
    let mut r = 0u64;
    for k in 0..32 {
        if (b >> k) & 1 == 1 {
            r ^= a << k;
        }
    }
    r
}

fn pmul128(a: u64, b: u64) -> u128 {
    let mut r = 0u128;
    for k in 0..64 {
        if (b >> k) & 1 == 1 {
            r ^= (a as u128) << k;
        }
    }
    r
}

fn crc32(mut crc: u32, data: u64, bytes: u32, castagnoli: bool) -> u32 {
    let poly: u32 = if castagnoli { 0x82F6_3B78 } else { 0xEDB8_8320 };
    for k in 0..bytes {
        crc ^= ((data >> (8 * k)) & 0xFF) as u32;
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ poly } else { crc >> 1 };
        }
    }
    crc
}

fn fp_flags(a: f64, b: f64) -> u32 {
    if a.is_nan() || b.is_nan() {
        0b0011
    } else if a == b {
        0b0110
    } else if a < b {
        0b1000
    } else {
        0b0010
    }
}

/// VFPExpandImm for double precision.
fn fp_imm(imm8: u32) -> f64 {
    let sign = (imm8 >> 7) & 1;
    let b6 = (imm8 >> 6) & 1;
    let exp = ((b6 ^ 1) << 10) | (if b6 == 1 { 0xFF } else { 0 } << 2) | ((imm8 >> 4) & 3);
    let frac = ((imm8 & 15) as u64) << 48;
    f64::from_bits((sign as u64) << 63 | (exp as u64) << 52 | frac)
}

fn half_to_f64(h: u16) -> f64 {
    let (s, e, f) = ((h >> 15) as u64, ((h >> 10) & 31) as i32, (h & 0x3FF) as f64);
    let v = match e {
        0 => f * (2.0f64).powi(-24),
        31 => if f == 0.0 { f64::INFINITY } else { f64::NAN },
        _ => (1.0 + f / 1024.0) * (2.0f64).powi(e - 15),
    };
    if s == 1 { -v } else { v }
}

fn f64_to_half(v: f64) -> u16 {
    let s = if v.is_sign_negative() { 0x8000u16 } else { 0 };
    let a = v.abs();
    if a.is_nan() {
        return s | 0x7E00;
    }
    if a >= 65520.0 {
        return s | 0x7C00;
    }
    if a < (2.0f64).powi(-24) / 2.0 {
        return s;
    }
    let e = a.log2().floor() as i32;
    if e < -14 {
        return s | (a / (2.0f64).powi(-24)).round_ties_even() as u16;
    }
    let m = ((a / (2.0f64).powi(e) - 1.0) * 1024.0).round_ties_even() as u32;
    s | ((((e + 15) as u32) << 10) + m) as u16
}
