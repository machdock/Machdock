//! Tests: a tiny Mach-O builder emits real x86_64 executables from hand-assembled
//! machine code. Programs are run in a child process (this test binary re-invoked
//! with `child_entry`), so exit codes and raw stdout/stderr can be checked.

use super::*;
use std::io::Write as _;
use std::process::{Command, Stdio};
use std::path::PathBuf;

const BASE: u64 = 0x1_0000_0000;
const CODE: u64 = BASE + 0x800;
const CONST: u64 = BASE + 0xC00;
const DATA: u64 = BASE + 0x1000;

#[derive(Clone)]
enum Fix {
    Bind(&'static str),
    LazyBind(&'static str),
    WeakBind(&'static str),
    Rebase(u64),
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    ChainedOffset, // DYLD_CHAINED_PTR_64_OFFSET
    Chained64,     // DYLD_CHAINED_PTR_64
    Classic,       // LC_DYLD_INFO_ONLY opcodes
}

struct Prog {
    code: Vec<u8>,
    consts: Vec<u8>,
    slots: Vec<Fix>,
    /// slot index range forming __mod_init_func
    init: Option<(usize, usize)>,
    entry: u64,
    mode: Mode,
    dylibs: Vec<&'static str>,
    cpu: u32,
}

impl Prog {
    fn new(mode: Mode) -> Self {
        Prog {
            code: Vec::new(),
            consts: Vec::new(),
            slots: Vec::new(),
            init: None,
            entry: CODE,
            mode,
            dylibs: vec!["/usr/lib/libSystem.B.dylib"],
            cpu: macho::CPU_X86_64,
        }
    }
    fn pc(&self) -> u64 {
        CODE + self.code.len() as u64
    }
    fn slot(&mut self, f: Fix) -> u64 {
        self.slots.push(f);
        DATA + 8 * (self.slots.len() as u64 - 1)
    }
    fn s(&mut self, text: &str) -> u64 {
        let a = CONST + self.consts.len() as u64;
        self.consts.extend_from_slice(text.as_bytes());
        self.consts.push(0);
        a
    }
    fn f64c(&mut self, v: f64) -> u64 {
        while !self.consts.len().is_multiple_of(8) {
            self.consts.push(0);
        }
        let a = CONST + self.consts.len() as u64;
        self.consts.extend_from_slice(&v.to_le_bytes());
        a
    }
    fn raw(&mut self, b: &[u8]) -> &mut Self {
        self.code.extend_from_slice(b);
        self
    }
    fn rip32(&mut self, prefix: &[u8], target: u64, tail: usize) {
        let end = self.pc() + prefix.len() as u64 + 4 + tail as u64;
        let d = (target as i64 - end as i64) as i32;
        self.code.extend_from_slice(prefix);
        self.code.extend_from_slice(&d.to_le_bytes());
    }
    fn prologue(&mut self) {
        self.raw(&[0x55, 0x48, 0x89, 0xE5]);
    }
    fn epilogue(&mut self) {
        self.raw(&[0x5D, 0xC3]);
    }
    /// lea r64, [rip+target]   (reg: 0=rax 1=rcx 2=rdx 6=rsi 7=rdi)
    fn lea(&mut self, reg: u8, target: u64) {
        self.rip32(&[0x48, 0x8D, 0x05 | (reg << 3)], target, 0);
    }
    /// mov r64, [rip+target]
    fn load(&mut self, reg: u8, target: u64) {
        self.rip32(&[0x48, 0x8B, 0x05 | (reg << 3)], target, 0);
    }
    fn call_mem(&mut self, target: u64) {
        self.rip32(&[0xFF, 0x15], target, 0);
    }
    fn movsd(&mut self, xmm: u8, target: u64) {
        self.rip32(&[0xF2, 0x0F, 0x10, 0x05 | (xmm << 3)], target, 0);
    }
    fn mov32(&mut self, reg: u8, imm: u32) {
        // reg: 0 eax 1 ecx 2 edx 6 esi 7 edi 8 r8d 9 r9d
        if reg >= 8 {
            self.raw(&[0x41, 0xB8 + reg - 8]);
        } else {
            self.raw(&[0xB8 + reg]);
        }
        self.raw(&imm.to_le_bytes());
    }

    fn build(&self) -> Vec<u8> {
        assert!(self.code.len() <= 0x400 && self.consts.len() <= 0x400 && self.slots.len() <= 0x200);
        let mut data = vec![0u8; 0x1000];
        let mut link = Vec::new();
        let mut cmds: Vec<Vec<u8>> = Vec::new();

        let seg = |name: &str, vm: u64, vms: u64, fo: u64, fs: u64, prot: u32, sects: &[Vec<u8>]| {
            let mut c = Vec::new();
            c.extend_from_slice(&0x19u32.to_le_bytes());
            c.extend_from_slice(&((72 + 80 * sects.len()) as u32).to_le_bytes());
            let mut n = [0u8; 16];
            n[..name.len()].copy_from_slice(name.as_bytes());
            c.extend_from_slice(&n);
            for v in [vm, vms, fo, fs] {
                c.extend_from_slice(&v.to_le_bytes());
            }
            for v in [prot, prot, sects.len() as u32, 0] {
                c.extend_from_slice(&v.to_le_bytes());
            }
            for s in sects {
                c.extend_from_slice(s);
            }
            c
        };
        let sect = |sn: &str, segn: &str, addr: u64, size: u64, off: u32, flags: u32| {
            let mut c = Vec::new();
            let mut n = [0u8; 16];
            n[..sn.len()].copy_from_slice(sn.as_bytes());
            c.extend_from_slice(&n);
            let mut n = [0u8; 16];
            n[..segn.len()].copy_from_slice(segn.as_bytes());
            c.extend_from_slice(&n);
            c.extend_from_slice(&addr.to_le_bytes());
            c.extend_from_slice(&size.to_le_bytes());
            for v in [off, 3, 0, 0, flags, 0, 0, 0] {
                c.extend_from_slice(&v.to_le_bytes());
            }
            c
        };

        // symbol/import tables
        let mut names: Vec<&'static str> = Vec::new();
        for f in &self.slots {
            if let Fix::Bind(n) | Fix::LazyBind(n) | Fix::WeakBind(n) = f
                && !names.contains(n)
            {
                names.push(n);
            }
        }

        match self.mode {
            Mode::ChainedOffset | Mode::Chained64 => {
                let fmt: u16 = if self.mode == Mode::ChainedOffset { 6 } else { 2 };
                for (i, f) in self.slots.iter().enumerate() {
                    let next: u64 = if i + 1 < self.slots.len() { 2 } else { 0 };
                    let v = match f {
                        Fix::Bind(n) | Fix::LazyBind(n) | Fix::WeakBind(n) => {
                            let ord = names.iter().position(|x| x == n).unwrap() as u64;
                            (1u64 << 63) | (next << 51) | ord
                        }
                        Fix::Rebase(t) => (next << 51) | if fmt == 6 { t - BASE } else { *t },
                    };
                    data[i * 8..i * 8 + 8].copy_from_slice(&v.to_le_bytes());
                }
                // header
                let starts_off = 32u32;
                let mut starts = Vec::new();
                starts.extend_from_slice(&4u32.to_le_bytes());
                for i in 0..4u32 {
                    starts.extend_from_slice(&(if i == 2 && !self.slots.is_empty() { 24u32 } else { 0 }).to_le_bytes());
                }
                starts.extend_from_slice(&[0; 4]); // pad to 24
                // starts_in_segment
                starts.extend_from_slice(&24u32.to_le_bytes());
                starts.extend_from_slice(&0x1000u16.to_le_bytes());
                starts.extend_from_slice(&fmt.to_le_bytes());
                starts.extend_from_slice(&0x1000u64.to_le_bytes());
                starts.extend_from_slice(&0u32.to_le_bytes());
                starts.extend_from_slice(&1u16.to_le_bytes());
                starts.extend_from_slice(&0u16.to_le_bytes());
                while starts.len() % 4 != 0 {
                    starts.push(0);
                }
                let imports_off = starts_off + starts.len() as u32;
                let mut imports = Vec::new();
                let mut symbols = Vec::new();
                for n in &names {
                    let weak = self.slots.iter().any(|f| matches!(f, Fix::WeakBind(x) if x == n));
                    let v: u32 = 1 | ((weak as u32) << 8) | ((symbols.len() as u32) << 9);
                    imports.extend_from_slice(&v.to_le_bytes());
                    symbols.extend_from_slice(n.as_bytes());
                    symbols.push(0);
                }
                let symbols_off = imports_off + imports.len() as u32;
                for v in [0u32, starts_off, imports_off, symbols_off, names.len() as u32, 1, 0] {
                    link.extend_from_slice(&v.to_le_bytes());
                }
                link.extend_from_slice(&[0; 4]);
                link.extend_from_slice(&starts);
                link.extend_from_slice(&imports);
                link.extend_from_slice(&symbols);
            }
            Mode::Classic => {
                let mut rebase = vec![0x11u8];
                let mut bind = Vec::new();
                let mut lazy = Vec::new();
                let mut weak = Vec::new();
                for (i, f) in self.slots.iter().enumerate() {
                    let off = (i * 8) as u8; // < 0x80 in tests → single-byte ULEB
                    assert!(off < 0x80);
                    match f {
                        Fix::Rebase(t) => {
                            data[i * 8..i * 8 + 8].copy_from_slice(&t.to_le_bytes());
                            rebase.extend_from_slice(&[0x22, off, 0x51]);
                        }
                        Fix::Bind(n) | Fix::WeakBind(n) => {
                            bind.push(0x11);
                            bind.push(if matches!(f, Fix::WeakBind(_)) { 0x41 } else { 0x40 });
                            bind.extend_from_slice(n.as_bytes());
                            bind.extend_from_slice(&[0, 0x51, 0x72, off, 0x90]);
                        }
                        Fix::LazyBind(n) => {
                            lazy.extend_from_slice(&[0x72, off, 0x11, 0x40]);
                            lazy.extend_from_slice(n.as_bytes());
                            lazy.extend_from_slice(&[0, 0x90, 0x00]);
                            // a weak-bind record for the same location exercises that parser
                            weak.extend_from_slice(&[0x40]);
                            weak.extend_from_slice(n.as_bytes());
                            weak.extend_from_slice(&[0, 0x51, 0x72, off, 0x90]);
                        }
                    }
                }
                rebase.push(0);
                bind.push(0);
                weak.push(0);
                link.extend_from_slice(&rebase);
                let b_off = link.len();
                link.extend_from_slice(&bind);
                let l_off = link.len();
                link.extend_from_slice(&lazy);
                let w_off = link.len();
                link.extend_from_slice(&weak);
                let mut c = Vec::new();
                c.extend_from_slice(&0x8000_0022u32.to_le_bytes());
                c.extend_from_slice(&48u32.to_le_bytes());
                for v in [
                    0x2000u32,
                    rebase.len() as u32,
                    0x2000 + b_off as u32,
                    bind.len() as u32,
                    0x2000 + w_off as u32,
                    weak.len() as u32,
                    0x2000 + l_off as u32,
                    lazy.len() as u32,
                    0,
                    0,
                ] {
                    c.extend_from_slice(&v.to_le_bytes());
                }
                cmds.push(c);
            }
        }
        if link.is_empty() {
            link.push(0);
        }

        let mut data_sects = Vec::new();
        let got_n = self.init.map(|r| r.0).unwrap_or(self.slots.len());
        data_sects.push(sect("__got", "__DATA", DATA, 8 * got_n as u64, 0x1000, 0x6));
        if let Some((a, b)) = self.init {
            data_sects.push(sect("__mod_init_func", "__DATA", DATA + 8 * a as u64, 8 * (b - a) as u64, 0x1000 + 8 * a as u32, 0x9));
        }
        let mut all = vec![
            seg("__PAGEZERO", 0, BASE, 0, 0, 0, &[]),
            seg(
                "__TEXT",
                BASE,
                0x1000,
                0,
                0x1000,
                5,
                &[sect("__text", "__TEXT", CODE, self.code.len() as u64, 0x800, 0x8000_0400)],
            ),
            seg("__DATA", DATA, 0x1000, 0x1000, 0x1000, 3, &data_sects),
            seg("__LINKEDIT", BASE + 0x2000, 0x1000, 0x2000, link.len() as u64, 1, &[]),
        ];
        // LC_MAIN
        let mut c = Vec::new();
        c.extend_from_slice(&0x8000_0028u32.to_le_bytes());
        c.extend_from_slice(&24u32.to_le_bytes());
        c.extend_from_slice(&(self.entry - BASE).to_le_bytes());
        c.extend_from_slice(&0u64.to_le_bytes());
        all.push(c);
        for d in &self.dylibs {
            let mut c = Vec::new();
            let size = (24 + d.len() + 1).div_ceil(8) * 8;
            c.extend_from_slice(&0xCu32.to_le_bytes());
            c.extend_from_slice(&(size as u32).to_le_bytes());
            for v in [24u32, 2, 0x0001_0000, 0x0001_0000] {
                c.extend_from_slice(&v.to_le_bytes());
            }
            c.extend_from_slice(d.as_bytes());
            c.resize(size, 0);
            all.push(c);
        }
        if self.mode != Mode::Classic {
            let mut c = Vec::new();
            for v in [0x8000_0034u32, 16, 0x2000, link.len() as u32] {
                c.extend_from_slice(&v.to_le_bytes());
            }
            all.push(c);
        }
        all.extend(cmds);

        let sizeofcmds: usize = all.iter().map(|c| c.len()).sum();
        assert!(32 + sizeofcmds <= 0x800);
        let mut out = Vec::new();
        for v in [0xFEED_FACFu32, self.cpu, 3, 2, all.len() as u32, sizeofcmds as u32, 0x0020_0085, 0] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for c in &all {
            out.extend_from_slice(c);
        }
        out.resize(0x800, 0);
        out.extend_from_slice(&self.code);
        out.resize(0xC00, 0xCC);
        out.extend_from_slice(&self.consts);
        out.resize(0x1000, 0);
        out.extend_from_slice(&data);
        out.extend_from_slice(&link);
        out
    }
}

fn fat(slices: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&0xCAFE_BABEu32.to_be_bytes());
    out.extend_from_slice(&(slices.len() as u32).to_be_bytes());
    let mut off = 0x1000u32;
    let mut body = Vec::new();
    for (cpu, d) in slices {
        for v in [*cpu, 3, off, d.len() as u32, 12] {
            out.extend_from_slice(&v.to_be_bytes());
        }
        body.push((off, d));
        off += (d.len() as u32).div_ceil(0x1000) * 0x1000;
    }
    for (o, d) in body {
        out.resize(o as usize, 0);
        out.extend_from_slice(d);
    }
    out
}

// ------------------------------------------------------------------ child runner

#[test]
fn child_entry() {
    let Ok(p) = std::env::var("MACHDOCK_MACRT_CHILD") else { return };
    let args: Vec<String> = std::env::var("MACHDOCK_MACRT_ARGS")
        .unwrap_or_default()
        .split('\x1f')
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    let code = match run(Path::new(&p), &args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("RUN-ERROR: {e:#}");
            250
        }
    };
    std::process::exit(code);
}

struct Out {
    code: i32,
    stdout: String,
    stderr: String,
}

fn run_child(name: &str, bin: &[u8], args: &[&str], stdin: &[u8], slide: bool) -> Out {
    let dir = std::env::temp_dir().join("machdock_macrt_tests");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}-{}", std::process::id()));
    std::fs::write(&path, bin).unwrap();
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args(["--exact", "macrt::tests::child_entry", "--nocapture", "--test-threads=1", "-q"])
        .env("MACHDOCK_MACRT_CHILD", &path)
        .env("MACHDOCK_MACRT_ARGS", args.join("\x1f"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if slide {
        cmd.env("MACHDOCK_MACRT_FORCE_SLIDE", "1");
    } else {
        cmd.env_remove("MACHDOCK_MACRT_FORCE_SLIDE");
    }
    let mut child = cmd.spawn().unwrap();
    child.stdin.take().unwrap().write_all(stdin).unwrap();
    let o = child.wait_with_output().unwrap();
    let _ = std::fs::remove_file(&path);
    let out = Out {
        code: o.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&o.stdout).replace("\r\n", "\n"),
        stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
    };
    eprintln!("[{name}] code={} stdout={:?} stderr={:?}", out.code, out.stdout, out.stderr);
    out
}

// ------------------------------------------------------------------ programs

fn prog_ret42() -> Vec<u8> {
    let mut p = Prog::new(Mode::ChainedOffset);
    p.prologue();
    p.mov32(0, 42);
    p.epilogue();
    p.build()
}

fn prog_puts(mode: Mode) -> Vec<u8> {
    let mut p = Prog::new(mode);
    let s1 = p.s("Hallo von macOS");
    let s2 = p.s("zweite Zeile über Rebase");
    let puts = p.slot(if mode == Mode::Classic { Fix::LazyBind("_puts") } else { Fix::Bind("_puts") });
    let ptr = p.slot(Fix::Rebase(s2));
    p.prologue();
    p.lea(7, s1);
    p.call_mem(puts);
    p.load(7, ptr);
    p.call_mem(puts);
    p.raw(&[0x31, 0xC0]);
    p.epilogue();
    p.build()
}

fn prog_printf(mode: Mode) -> Vec<u8> {
    let mut p = Prog::new(mode);
    let f1 = p.s("%d %s %.2f\n");
    let x = p.s("x");
    let f2 = p.s("%d %d %d %d %d %d %d|%.1f %.1f %.1f %.1f %.1f %.1f %.1f %.1f %.1f\n");
    let d25 = p.f64c(2.5);
    let ds: Vec<u64> = (0..8).map(|i| p.f64c(1.5 + i as f64)).collect();
    let printf = p.slot(if mode == Mode::Classic { Fix::LazyBind("_printf") } else { Fix::Bind("_printf") });
    p.prologue();
    // printf("%d %s %.2f\n", 7, "x", 2.5)
    p.lea(7, f1);
    p.mov32(6, 7);
    p.lea(2, x);
    p.movsd(0, d25);
    p.raw(&[0xB0, 0x01]); // mov al, 1
    p.call_mem(printf);
    // printf(f2, 1..7, 1.5..9.5): ints 6,7 and double 9.5 go on the stack
    p.raw(&[0x6A, 0x00]); // pad
    p.raw(&[0x48, 0xB8]);
    p.raw(&9.5f64.to_bits().to_le_bytes()); // mov rax, imm64
    p.raw(&[0x50, 0x6A, 0x07, 0x6A, 0x06]); // push rax; push 7; push 6
    p.lea(7, f2);
    p.mov32(6, 1);
    p.mov32(2, 2);
    p.mov32(1, 3);
    p.mov32(8, 4);
    p.mov32(9, 5);
    for (i, a) in ds.iter().enumerate() {
        p.movsd(i as u8, *a);
    }
    p.raw(&[0xB0, 0x08]);
    p.call_mem(printf);
    p.raw(&[0x48, 0x83, 0xC4, 0x20]); // add rsp, 32
    p.raw(&[0x31, 0xC0]);
    p.epilogue();
    p.build()
}

#[test]
fn exit_code_from_main() {
    let o = run_child("ret42", &prog_ret42(), &[], b"", false);
    assert_eq!(o.code, 42);
}

#[test]
fn puts_via_chained_fixups() {
    for slide in [false, true] {
        let o = run_child("puts", &prog_puts(Mode::ChainedOffset), &[], b"", slide);
        assert_eq!(o.code, 0);
        assert!(o.stdout.contains("Hallo von macOS\nzweite Zeile über Rebase\n"), "{}", o.stdout);
    }
}

#[test]
fn printf_varargs_with_xmm_and_stack() {
    let o = run_child("printf", &prog_printf(Mode::ChainedOffset), &[], b"", false);
    assert_eq!(o.code, 0);
    assert!(o.stdout.contains("7 x 2.50\n"), "{}", o.stdout);
    assert!(o.stdout.contains("1 2 3 4 5 6 7|1.5 2.5 3.5 4.5 5.5 6.5 7.5 8.5 9.5\n"), "{}", o.stdout);
}

#[test]
fn classic_dyld_info_binds_rebases_and_lazy() {
    for slide in [false, true] {
        let o = run_child("classic_puts", &prog_puts(Mode::Classic), &[], b"", slide);
        assert_eq!(o.code, 0);
        assert!(o.stdout.contains("Hallo von macOS\nzweite Zeile über Rebase\n"), "{}", o.stdout);
        let o = run_child("classic_printf", &prog_printf(Mode::Classic), &[], b"", slide);
        assert_eq!(o.code, 0);
        assert!(o.stdout.contains("7 x 2.50\n"), "{}", o.stdout);
    }
}

#[test]
fn data_imports_stack_guard_and_stdoutp() {
    let mut p = Prog::new(Mode::ChainedOffset);
    let s = p.s("über __stdoutp\n");
    let guard = p.slot(Fix::Bind("___stack_chk_guard"));
    let outp = p.slot(Fix::Bind("___stdoutp"));
    let fputs = p.slot(Fix::Bind("_fputs"));
    p.prologue();
    p.lea(7, s);
    p.load(0, outp);
    p.raw(&[0x48, 0x8B, 0x30]); // mov rsi, [rax]
    p.call_mem(fputs);
    p.load(0, guard);
    p.raw(&[0x48, 0x8B, 0x00]); // mov rax, [rax]
    p.raw(&[0x48, 0x85, 0xC0]); // test rax, rax
    p.mov32(0, 7);
    p.raw(&[0x75, 0x05]); // jnz +5
    p.mov32(0, 1);
    p.epilogue();
    let o = run_child("data", &p.build(), &[], b"", true);
    assert_eq!(o.code, 7, "stack guard must be non-zero");
    assert!(o.stdout.contains("über __stdoutp\n"));
}

#[test]
fn stack_chk_fail_aborts() {
    let mut p = Prog::new(Mode::ChainedOffset);
    let f = p.slot(Fix::Bind("___stack_chk_fail"));
    p.prologue();
    p.call_mem(f);
    p.epilogue();
    let o = run_child("chkfail", &p.build(), &[], b"", false);
    assert_eq!(o.code, 134);
    assert!(o.stderr.contains("stack smashing"));
}

#[test]
fn unknown_import_traps() {
    let mut p = Prog::new(Mode::ChainedOffset);
    let s = p.s("vorher");
    let puts = p.slot(Fix::Bind("_puts"));
    let f = p.slot(Fix::Bind("_frobnicate"));
    let w = p.slot(Fix::WeakBind("_weak_missing"));
    p.prologue();
    p.lea(7, s);
    p.call_mem(puts);
    p.load(0, w); // weak missing import must be NULL
    p.raw(&[0x48, 0x85, 0xC0, 0x74, 0x03, 0x5D, 0xC3, 0x90]); // test rax,rax; jz +3; pop rbp; ret; nop
    p.call_mem(f);
    p.epilogue();
    let bin = p.build();
    let o = run_child("trap", &bin, &[], b"", false);
    assert_eq!(o.code, 134);
    assert!(o.stdout.contains("vorher\n"), "output before the trap must be flushed");
    assert!(o.stderr.contains("Machdock-Runtime: nicht unterstützte macOS-Funktion: frobnicate"), "{}", o.stderr);

    let path = std::env::temp_dir().join(format!("machdock_macrt_trap_{}", std::process::id()));
    std::fs::write(&path, &bin).unwrap();
    let i = inspect(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(i.missing_symbols, vec!["frobnicate".to_string()]);
    assert!(!i.runnable);
    assert!(i.reason.unwrap().contains("Ein Start ist möglich"));
}

#[test]
fn initializers_atexit_and_exit() {
    let mut p = Prog::new(Mode::Chained64);
    let s_init = p.s("init");
    let s_main = p.s("main");
    let s_bye = p.s("bye");
    let puts = p.slot(Fix::Bind("_puts"));
    let atexit = p.slot(Fix::Bind("_atexit"));
    let exit = p.slot(Fix::Bind("_exit"));
    // init function
    let init_fn = p.pc();
    p.prologue();
    p.lea(7, s_init);
    p.call_mem(puts);
    p.epilogue();
    let bye_fn = p.pc();
    p.prologue();
    p.lea(7, s_bye);
    p.call_mem(puts);
    p.epilogue();
    p.slot(Fix::Rebase(init_fn));
    p.init = Some((3, 4));
    p.entry = p.pc();
    p.prologue();
    p.lea(7, bye_fn);
    p.call_mem(atexit);
    p.lea(7, s_main);
    p.call_mem(puts);
    p.mov32(7, 3);
    p.call_mem(exit);
    p.raw(&[0x0F, 0x0B]); // ud2 (unreachable)
    let o = run_child("init", &p.build(), &[], b"", true);
    assert_eq!(o.code, 3);
    assert!(o.stdout.contains("init\nmain\nbye\n"), "{}", o.stdout);
}

#[test]
fn crashes_are_reported() {
    let mut p = Prog::new(Mode::ChainedOffset);
    p.prologue();
    p.raw(&[0x48, 0x8B, 0x04, 0x25, 0x10, 0, 0, 0]); // mov rax, [0x10]
    p.epilogue();
    let o = run_child("segv", &p.build(), &[], b"", false);
    assert_eq!(o.code, 139);
    assert!(o.stderr.contains("Speicherzugriffsfehler") && o.stderr.contains("+0x804"), "{}", o.stderr);
    assert!(o.stderr.contains("Lesen an Adresse 0x10"), "{}", o.stderr);

    let mut p = Prog::new(Mode::ChainedOffset);
    p.prologue();
    p.raw(&[0x0F, 0x0B]);
    let o = run_child("ud2", &p.build(), &[], b"", true);
    assert_eq!(o.code, 132);
    assert!(o.stderr.contains("Illegal instruction"));
}

#[test]
fn chkstk_darwin_probes_large_frames() {
    let mut p = Prog::new(Mode::ChainedOffset);
    let chk = p.slot(Fix::Bind("____chkstk_darwin"));
    p.prologue();
    p.mov32(0, 0x40000); // 256 KiB frame
    p.call_mem(chk);
    p.raw(&[0x48, 0x29, 0xC4]); // sub rsp, rax
    p.raw(&[0xC6, 0x04, 0x24, 0x01]); // mov byte [rsp], 1
    p.raw(&[0x48, 0x89, 0xEC]); // mov rsp, rbp
    p.mov32(0, 5);
    p.epilogue();
    let o = run_child("chkstk", &p.build(), &[], b"", false);
    assert_eq!(o.code, 5);
}

#[test]
fn argv_and_stdin() {
    let mut p = Prog::new(Mode::ChainedOffset);
    let puts = p.slot(Fix::Bind("_puts"));
    let fgets = p.slot(Fix::Bind("_fgets"));
    let stdinp = p.slot(Fix::Bind("___stdinp"));
    p.prologue();
    p.raw(&[0x57, 0x56]); // push rdi; push rsi
    p.raw(&[0x48, 0x8B, 0x7E, 0x08]); // mov rdi, [rsi+8]
    p.call_mem(puts);
    p.raw(&[0x48, 0x83, 0xEC, 0x40]); // sub rsp, 64
    p.raw(&[0x48, 0x89, 0xE7]); // mov rdi, rsp
    p.mov32(6, 64);
    p.load(0, stdinp);
    p.raw(&[0x48, 0x8B, 0x10]); // mov rdx, [rax]
    p.call_mem(fgets);
    p.raw(&[0x48, 0x89, 0xE7]); // mov rdi, rsp
    p.call_mem(puts);
    p.raw(&[0x48, 0x83, 0xC4, 0x40]); // add rsp, 64
    p.raw(&[0x5E, 0x5F]); // pop rsi; pop rdi
    p.raw(&[0x89, 0xF8]); // mov eax, edi
    p.epilogue();
    let o = run_child("argv", &p.build(), &["erstes", "zwei"], b"eingabe\n", false);
    assert_eq!(o.code, 3);
    assert!(o.stdout.contains("erstes\neingabe\n\n"), "{}", o.stdout);
}

// ------------------------------------------------------------------ inspect

fn inspect_bytes(name: &str, b: &[u8]) -> Inspection {
    let path = std::env::temp_dir().join(format!("machdock_macrt_{name}_{}", std::process::id()));
    std::fs::write(&path, b).unwrap();
    let r = inspect(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    r
}

#[test]
fn inspect_arm64_only() {
    let mut p = Prog::new(Mode::ChainedOffset);
    p.cpu = macho::CPU_ARM64;
    p.raw(&[0xC0, 0x03, 0x5F, 0xD6]);
    let thin = p.build();
    let i = inspect_bytes("arm", &thin);
    assert_eq!(i.archs, vec!["arm64"]);
    // runs with the ARM64 emulator
    assert!(i.has_x86_64 && i.runnable, "{:?}", i.reason);
    let f = fat(&[(macho::CPU_ARM64, thin)]);
    assert!(inspect_bytes("armfat", &f).runnable);
}

#[test]
fn inspect_universal_and_appkit() {
    // AppKit/Foundation are emulated (implemented subset); Metal is not.
    let mut p = Prog::new(Mode::ChainedOffset);
    p.dylibs.push("/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit");
    p.dylibs.push("/System/Library/Frameworks/Metal.framework/Versions/A/Metal");
    p.slot(Fix::Bind("_puts"));
    p.prologue();
    p.epilogue();
    let x = p.build();
    let mut a = Prog::new(Mode::ChainedOffset);
    a.cpu = macho::CPU_ARM64;
    let f = fat(&[(macho::CPU_X86_64, x), (macho::CPU_ARM64, a.build())]);
    let i = inspect_bytes("appkit", &f);
    assert_eq!(i.archs, vec!["x86_64", "arm64"]);
    assert!(i.has_x86_64 && !i.runnable);
    assert_eq!(i.missing_dylibs, vec!["/System/Library/Frameworks/Metal.framework/Versions/A/Metal".to_string()]);
    let r = i.reason.unwrap();
    assert!(r.contains("Metal (Grafik)") && !r.contains("AppKit ("), "{r}");
    assert!(i.missing_symbols.is_empty());

    // Implemented classes/functions count as covered, unimplemented ones are listed.
    let mut p = Prog::new(Mode::ChainedOffset);
    p.dylibs.push("/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit");
    p.dylibs.push("/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation");
    p.dylibs.push("/usr/lib/libobjc.A.dylib");
    p.slot(Fix::Bind("_OBJC_CLASS_$_NSWindow"));
    p.slot(Fix::Bind("_objc_msgSend"));
    p.slot(Fix::Bind("_NSApplicationMain"));
    p.slot(Fix::Bind("_NSLog"));
    p.prologue();
    p.epilogue();
    let i = inspect_bytes("gui", &p.build());
    assert!(i.runnable && i.missing_dylibs.is_empty(), "{:?}", i.reason);
    let mut p = Prog::new(Mode::ChainedOffset);
    p.dylibs.push("/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit");
    p.slot(Fix::Bind("_OBJC_CLASS_$_NSCollectionView"));
    p.prologue();
    p.epilogue();
    let i = inspect_bytes("gui2", &p.build());
    assert!(!i.runnable);
    assert_eq!(i.missing_symbols, vec!["NSCollectionView (Klasse)".to_string()]);

    let ok = inspect_bytes("ok", &prog_printf(Mode::Classic));
    assert!(ok.runnable && ok.reason.is_none(), "{:?}", ok.reason);
}

#[test]
fn malformed_input_never_panics() {
    let samples = [prog_puts(Mode::ChainedOffset), prog_printf(Mode::Classic), fat(&[(macho::CPU_X86_64, prog_ret42())])];
    for s in &samples {
        for len in (0..s.len()).step_by(7) {
            let _ = analyze(&s[..len], None);
        }
        // byte flips in the header / load commands / linkedit
        let mut rng = 0x1234_5678_9abc_def0u64;
        for _ in 0..3000 {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let mut m = s.clone();
            let pos = (rng as usize) % m.len();
            m[pos] = (rng >> 32) as u8;
            let _ = analyze(&m, None);
        }
    }
    assert!(analyze(b"", None).is_err());
    assert!(analyze(b"#!/bin/sh\n", None).is_err());
}

// ------------------------------------------------------------------ formatter

fn fmt_test(fmt: &str, gp: &[u64], fp: &[f64], stack: &[u64]) -> String {
    let mut save = [0u8; 176];
    for (i, v) in gp.iter().enumerate() {
        save[8 + i * 8..16 + i * 8].copy_from_slice(&v.to_le_bytes()); // slot 0 = fmt
    }
    for (i, v) in fp.iter().enumerate() {
        save[48 + i * 16..56 + i * 16].copy_from_slice(&v.to_le_bytes());
    }
    // 16-byte aligned overflow area (long double arguments rely on it)
    let mut st: Vec<u128> = vec![0; stack.len() / 2 + 2];
    // SAFETY: st has room for stack.len() u64 values.
    unsafe { std::ptr::copy_nonoverlapping(stack.as_ptr(), st.as_mut_ptr() as *mut u64, stack.len()) };
    let mut va = shims::fmt::VaList {
        gp_offset: 8,
        fp_offset: 48,
        overflow: st.as_mut_ptr() as *mut u8,
        reg_save: save.as_mut_ptr(),
    };
    let f = std::ffi::CString::new(fmt).unwrap();
    let mut out = Vec::new();
    // SAFETY: the va_list describes the arrays above.
    unsafe { shims::fmt::format(f.as_ptr() as *const u8, &mut va, &mut out) };
    String::from_utf8(out).unwrap()
}

#[test]
fn formatter_conversions() {
    let s = std::ffi::CString::new("abc").unwrap();
    let sp = s.as_ptr() as u64;
    assert_eq!(fmt_test("[%5d|%-5d|%05d|%+d|% d]", &[42, 42, (-42i64) as u64, 7, 7], &[], &[]), "[   42|42   |-0042|+7| 7]");
    assert_eq!(fmt_test("%x %X %#x %o %#o %u", &[255, 255, 255, 8, 8], &[], &[u32::MAX as u64]), "ff FF 0xff 10 010 4294967295");
    assert_eq!(fmt_test("%ld %lld %hhd %hd", &[u64::MAX, 1 << 40, 0x1FF, 0x18000], &[], &[]), "-1 1099511627776 -1 -32768");
    assert_eq!(fmt_test("%s|%.2s|%5s|%-5s|", &[sp, sp, sp, sp], &[], &[]), "abc|ab|  abc|abc  |");
    assert_eq!(fmt_test("%s", &[0], &[], &[]), "(null)");
    assert_eq!(fmt_test("%c%c%%", &[b'h' as u64, b'i' as u64], &[], &[]), "hi%");
    assert_eq!(fmt_test("%p", &[0x1234], &[], &[]), "0x1234");
    assert_eq!(fmt_test("%.3d|%.0d|%*d|%-*d|", &[5, 0, 4, 1, 3], &[], &[2]), "005||   1|2  |");
    assert_eq!(fmt_test("%f %.0f %.3f %10.2f %-8.1f|", &[], &[1.23456, 2.5, -0.0005, 1234.567, 1.25], &[]), "1.234560 2 -0.001    1234.57 1.2     |");
    assert_eq!(fmt_test("%e %.2E %g %g %g %g", &[], &[12345.678, 0.000123, 0.0001, 100000.0, 1e6, 1.5e-5], &[]), "1.234568e+04 1.23E-04 0.0001 100000 1e+06 1.5e-05");
    assert_eq!(fmt_test("%g %G %#g %.3g", &[], &[0.0, 1e-10, 1.0, 1.23456], &[]), "0 1E-10 1.00000 1.23");
    assert_eq!(fmt_test("%f %f %5.1f", &[], &[f64::INFINITY, f64::NAN, f64::NEG_INFINITY], &[]), "inf nan  -inf");
    assert_eq!(fmt_test("%a %a", &[], &[1.0, 0.5], &[]), "0x1p+0 0x1p-1");
    assert_eq!(fmt_test("%08.3f|%+.1e", &[], &[-1.23456, 12.0], &[]), "-001.235|+1.2e+01");
    // registers exhausted → overflow area
    assert_eq!(
        fmt_test("%d %d %d %d %d %d %d", &[1, 2, 3, 4, 5], &[], &[6, 7]),
        "1 2 3 4 5 6 7"
    );
    assert_eq!(
        fmt_test("%.0f %.0f %.0f %.0f %.0f %.0f %.0f %.0f %.0f %d", &[1], &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0], &[9f64.to_bits()]),
        "1 2 3 4 5 6 7 8 9 1"
    );
    // long double (80-bit) from memory
    let ld_one: [u64; 2] = [0x8000_0000_0000_0000, 0x3FFF];
    assert_eq!(fmt_test("%.2Lf|%d", &[9], &[], &ld_one), "1.00|9");
}

#[test]
fn table_names() {
    use shims::table::{lookup, normalize};
    assert_eq!(normalize("_fopen$DARWIN_EXTSN"), "fopen");
    assert_eq!(normalize("___stack_chk_guard"), "__stack_chk_guard");
    for n in ["_printf", "___stdoutp", "___error", "__DefaultRuneLocale", "____chkstk_darwin", "dyld_stub_binder", "_fputs$UNIX2003"] {
        assert!(lookup(n).is_some(), "{n}");
    }
    assert!(lookup("_NSApplicationMain").is_none());
}

/// Writes a demo `Hallo.app` (x86_64 Mach-O that prints a greeting) to `MACHDOCK_EMIT_DEMO`.
#[test]
fn emit_demo_app() {
    let Some(dir) = std::env::var_os("MACHDOCK_EMIT_DEMO") else { return };
    let mut p = Prog::new(Mode::ChainedOffset);
    let msg = p.s("Hallo aus macOS! Dieses Intel-Mac-Programm laeuft gerade nativ unter Windows - dank Machdock-Runtime.");
    let fmt = p.s("2 + 3 = %d, Pi ~ %.4f\n");
    let pi = p.f64c(std::f64::consts::PI);
    let puts = p.slot(Fix::Bind("_puts"));
    let printf = p.slot(Fix::Bind("_printf"));
    p.prologue();
    p.lea(7, msg);
    p.call_mem(puts);
    p.lea(7, fmt);
    p.mov32(6, 5);
    p.movsd(0, pi);
    p.raw(&[0xB0, 0x01]);
    p.call_mem(printf);
    p.raw(&[0x31, 0xC0]);
    p.epilogue();
    let app = std::path::PathBuf::from(dir).join("Hallo.app").join("Contents");
    std::fs::create_dir_all(app.join("MacOS")).unwrap();
    std::fs::write(app.join("MacOS").join("Hallo"), p.build()).unwrap();
    std::fs::write(app.join("Info.plist"), r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>Hallo</string>
<key>CFBundleIdentifier</key><string>de.machdock.hallo</string>
<key>CFBundleName</key><string>Hallo</string>
<key>CFBundleShortVersionString</key><string>1.0</string>
</dict></plist>"#).unwrap();
}

// ------------------------------------------------------------------ Objective-C test apps
//
// Built from src/macrt/testapps with `zig cc` when a zig binary is available
// (env MACHDOCK_ZIG or `zig` on PATH); skipped otherwise.

fn zig() -> Option<PathBuf> {
    let z = std::env::var_os("MACHDOCK_ZIG").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("zig"));
    let ok = Command::new(&z).arg("version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    if ok {
        Some(z)
    } else {
        eprintln!("zig nicht gefunden (MACHDOCK_ZIG setzen) – Objective-C-Testprogramme übersprungen");
        None
    }
}

fn build_objc(name: &str, src: &str, arc: bool, gui: bool) -> Option<PathBuf> {
    let z = zig()?;
    let apps = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/macrt/testapps");
    let dir = std::env::temp_dir().join("machdock_macrt_objc");
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join(name);
    let mut cmd = Command::new(z);
    cmd.args(["cc", "-target", "x86_64-macos", "-O2", "-Wno-objc-root-class", "-isystem"])
        .arg(apps.join("include"))
        .arg(if arc { "-fobjc-arc" } else { "-fno-objc-arc" })
        .arg(apps.join(src));
    let mut stubs = vec!["libobjc.tbd", "Foundation.tbd", "CoreFoundation.tbd"];
    if gui {
        stubs.push("AppKit.tbd");
    }
    for s in stubs {
        cmd.arg(apps.join("stubs").join(s));
    }
    let o = cmd.arg("-o").arg(&out).output().unwrap();
    assert!(o.status.success(), "zig cc {src}: {}", String::from_utf8_lossy(&o.stderr));
    Some(out)
}

fn run_path(path: &Path, envs: &[(&str, &str)]) -> Out {
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args(["--exact", "macrt::tests::child_entry", "--nocapture", "--test-threads=1", "-q"])
        .env("MACHDOCK_MACRT_CHILD", path)
        .env_remove("MACHDOCK_MACRT_ARGS")
        .env_remove("MACHDOCK_GUI_SCRIPT")
        .env_remove("MACHDOCK_GUI_HIDDEN")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let o = cmd.output().unwrap();
    let out = Out {
        code: o.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&o.stdout).replace("\r\n", "\n"),
        stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
    };
    eprintln!("[{}] code={} stdout={:?} stderr={:?}", path.display(), out.code, out.stdout, out.stderr);
    out
}

#[test]
fn objc_foundation_app_arc_and_mrc() {
    for arc in [true, false] {
        let name = if arc { "a_arc" } else { "a_mrc" };
        let Some(p) = build_objc(name, "a_foundation.m", arc, false) else { return };
        let i = inspect(&p).unwrap();
        assert!(i.runnable, "{:?}", i.reason);
        let o = run_path(&p, &[]);
        assert_eq!(o.code, 0);
        let mode = if arc { "Modus: ARC" } else { "Modus: MRC" };
        for want in [
            mode,
            "Hallo Welt 42 3.14 c",
            "Summe 30, Anzahl 6, lit[1]=zwei",
            "Array: 0,1,4,9,16,text",
            "dict: 3 Einträge, drei=3, fehlt=nein",
            "Rex (4 Beine, 5 Jahre) macht Wuff, braver Hund",
            "Kategorie: WUFF, Klasse: Dog, isKind: 1, responds: 1",
            "+load: 1",
            "Zahl: 2.5, int 123",
            "dealloc: 2",
        ] {
            assert!(o.stdout.contains(want), "{want:?} fehlt in {:?}", o.stdout);
        }
        assert!(o.stderr.contains("Hallo Welt – Länge 10") && o.stderr.contains("\"b c\""), "{}", o.stderr);
    }
}

#[test]
fn objc_unrecognized_selector_is_reported() {
    let dir = std::env::temp_dir().join("machdock_macrt_objc");
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("unrec.m");
    std::fs::write(
        &src,
        "#import <Foundation/Foundation.h>\n@interface NSArray (X) - (void)frobnicate:(int)x; @end\n\
         int main(void) { @autoreleasepool { NSArray *a = [NSMutableArray array]; [a frobnicate:1]; } return 0; }\n",
    )
    .unwrap();
    let Some(p) = build_objc("unrec", src.to_str().unwrap(), true, false) else { return };
    let o = run_path(&p, &[]);
    assert_eq!(o.code, 134);
    assert!(o.stderr.contains("-[NSMutableArray frobnicate:]") && o.stderr.contains("nicht nachgebaut"), "{}", o.stderr);
}

#[test]
fn objc_gui_hallo_fenster() {
    let Some(p) = build_objc("b_hallo", "b_hallo.m", true, true) else { return };
    let i = inspect(&p).unwrap();
    assert!(i.runnable, "{:?}", i.reason);
    let o = run_path(&p, &[("MACHDOCK_GUI_SCRIPT", "dump;click:Klick mich;click:Klick mich;dump;menu:Hallo Fenster beenden")]);
    assert_eq!(o.code, 0, "{}", o.stderr);
    assert!(o.stdout.contains("window \"Hallo von macOS\" 360x160 sichtbar"), "{}", o.stdout);
    assert!(o.stdout.contains("NSTextField label \"Noch nicht geklickt\" (20, 100, 320, 24)"));
    assert!(o.stdout.contains("NSButton button \"Klick mich\" (20, 40, 140, 32)"));
    assert!(o.stdout.contains("NSTextField label \"Geklickt: 2\""));
    assert!(o.stdout.contains("\"Hallo Fenster beenden\" key=q action=terminate:"));
    assert!(o.stderr.contains("Knopf Klick mich gedrückt (2)"));
}

#[test]
fn objc_gui_rechner_last_window_close() {
    let Some(p) = build_objc("c_rechner", "c_rechner.m", false, true) else { return };
    let o = run_path(
        &p,
        &[("MACHDOCK_GUI_SCRIPT", "type:0=12;click:+;type:0=30;click:=;click:Ganzzahlig;dump;menu:Info …;close")],
    );
    assert_eq!(o.code, 0, "{}", o.stderr);
    for want in [
        "Ergebnis: 42",
        "NSButton checkbox \"Ganzzahlig\" state=1",
        "[alert] Rechner | Aktueller Wert: 42 | [OK]",
        "Fenster wird geschlossen",
        "Programmende",
    ] {
        assert!(o.stdout.contains(want), "{want:?} fehlt in {:?}", o.stdout);
    }
}
