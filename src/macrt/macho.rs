//! Bounds-checked Mach-O parser (fat/universal + 64-bit thin images).
//!
//! Everything here works on untrusted bytes and never panics: every read goes
//! through `Rd`, which returns an error instead of indexing out of bounds.

use anyhow::{Result, anyhow, bail};

pub const CPU_X86_64: u32 = 0x0100_0007;
pub const CPU_ARM64: u32 = 0x0100_000C;

const MH_MAGIC: u32 = 0xFEED_FACE;
const MH_CIGAM: u32 = 0xCEFA_EDFE;
const MH_MAGIC_64: u32 = 0xFEED_FACF;
const MH_CIGAM_64: u32 = 0xCFFA_EDFE;
const FAT_MAGIC: u32 = 0xCAFE_BABE;
const FAT_MAGIC_64: u32 = 0xCAFE_BABF;

pub const MH_EXECUTE: u32 = 2;

const LC_SEGMENT_64: u32 = 0x19;
const LC_UNIXTHREAD: u32 = 0x5;
const LC_LOAD_DYLIB: u32 = 0xC;
const LC_LOAD_WEAK_DYLIB: u32 = 0x8000_0018;
const LC_REEXPORT_DYLIB: u32 = 0x8000_001F;
const LC_LAZY_LOAD_DYLIB: u32 = 0x20;
const LC_LOAD_UPWARD_DYLIB: u32 = 0x8000_0023;
const LC_MAIN: u32 = 0x8000_0028;
const LC_DYLD_INFO: u32 = 0x22;
const LC_DYLD_INFO_ONLY: u32 = 0x8000_0022;
const LC_DYLD_CHAINED_FIXUPS: u32 = 0x8000_0034;
const LC_ENCRYPTION_INFO_64: u32 = 0x2C;
const LC_SYMTAB: u32 = 0x2;
const LC_RPATH: u32 = 0x8000_001C;
const LC_DYLD_EXPORTS_TRIE: u32 = 0x8000_0033;

pub const S_MOD_INIT_FUNC_POINTERS: u32 = 0x9;
pub const S_MOD_TERM_FUNC_POINTERS: u32 = 0xA;
pub const S_INIT_FUNC_OFFSETS: u32 = 0x16;

/// Little bounds-checked reader.
#[derive(Clone, Copy)]
pub struct Rd<'a>(pub &'a [u8]);

impl<'a> Rd<'a> {
    pub fn bytes(&self, off: u64, len: u64) -> Result<&'a [u8]> {
        let end = off.checked_add(len).ok_or_else(|| anyhow!("Offset-Überlauf"))?;
        if end > self.0.len() as u64 {
            bail!("Datei abgeschnitten (Offset 0x{off:x}+{len} hinter Dateiende)");
        }
        Ok(&self.0[off as usize..end as usize])
    }
    pub fn u8(&self, off: u64) -> Result<u8> {
        Ok(self.bytes(off, 1)?[0])
    }
    pub fn u16(&self, off: u64) -> Result<u16> {
        let b = self.bytes(off, 2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    pub fn u32(&self, off: u64) -> Result<u32> {
        let b = self.bytes(off, 4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    pub fn u32be(&self, off: u64) -> Result<u32> {
        let b = self.bytes(off, 4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    pub fn u64(&self, off: u64) -> Result<u64> {
        let b = self.bytes(off, 8)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(b);
        Ok(u64::from_le_bytes(a))
    }
    pub fn u64be(&self, off: u64) -> Result<u64> {
        let b = self.bytes(off, 8)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(b);
        Ok(u64::from_be_bytes(a))
    }
    /// NUL-terminated string starting at `off` (terminator required within the buffer).
    pub fn cstr(&self, off: u64) -> Result<String> {
        if off >= self.0.len() as u64 {
            bail!("String-Offset außerhalb der Daten");
        }
        let rest = &self.0[off as usize..];
        let n = rest.iter().position(|&c| c == 0).ok_or_else(|| anyhow!("String ohne Abschluss"))?;
        Ok(String::from_utf8_lossy(&rest[..n]).into_owned())
    }
    /// Fixed-size, NUL-padded name (segment/section names).
    pub fn fixed_name(&self, off: u64, len: u64) -> Result<String> {
        let b = self.bytes(off, len)?;
        let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
        Ok(String::from_utf8_lossy(&b[..n]).into_owned())
    }
}

pub fn cpu_name(cpu: u32, sub: u32) -> String {
    match cpu {
        CPU_X86_64 if sub & 0xFF == 8 => "x86_64h".into(),
        CPU_X86_64 => "x86_64".into(),
        CPU_ARM64 if sub & 0xFF == 2 => "arm64e".into(),
        CPU_ARM64 => "arm64".into(),
        7 => "i386".into(),
        12 => "arm".into(),
        18 => "ppc".into(),
        0x0100_0012 => "ppc64".into(),
        0x0200_000C => "arm64_32".into(),
        other => format!("cpu-0x{other:x}"),
    }
}

pub struct ArchSlice<'a> {
    pub cpu: u32,
    pub sub: u32,
    pub data: &'a [u8],
}

/// The slice the running program's kind of processor needs.
pub fn pick<'a, 'b>(slices: &'b [ArchSlice<'a>]) -> Option<&'b ArchSlice<'a>> {
    if super::arm::mode() {
        slices.iter().find(|s| s.cpu == CPU_ARM64 && s.sub & 0xFF != 2)
    } else {
        slices.iter().find(|s| s.cpu == CPU_X86_64)
    }
}

/// Split a (possibly fat) Mach-O file into its architecture slices.
pub fn slices(data: &[u8]) -> Result<Vec<ArchSlice<'_>>> {
    let r = Rd(data);
    let magic_be = r.u32be(0).map_err(|_| anyhow!("Datei ist zu klein für eine Mach-O-Datei"))?;
    let magic_le = r.u32(0)?;
    if magic_be == FAT_MAGIC || magic_be == FAT_MAGIC_64 {
        let is64 = magic_be == FAT_MAGIC_64;
        let n = r.u32be(4)?;
        // Java class files share 0xCAFEBABE; they have a large "count" (minor/major version).
        if n == 0 || n > 64 {
            bail!("Keine Mach-O-Datei (unbekanntes Fat-Format)");
        }
        let mut out = Vec::new();
        for i in 0..n as u64 {
            let (cpu, sub, off, size) = if is64 {
                let b = 8 + i * 32;
                (r.u32be(b)?, r.u32be(b + 4)?, r.u64be(b + 8)?, r.u64be(b + 16)?)
            } else {
                let b = 8 + i * 20;
                (r.u32be(b)?, r.u32be(b + 4)?, r.u32be(b + 8)? as u64, r.u32be(b + 12)? as u64)
            };
            let data = r.bytes(off, size)?;
            out.push(ArchSlice { cpu, sub, data });
        }
        return Ok(out);
    }
    match magic_le {
        MH_MAGIC_64 | MH_MAGIC => {
            let cpu = r.u32(4)?;
            let sub = r.u32(8)?;
            Ok(vec![ArchSlice { cpu, sub, data }])
        }
        MH_CIGAM_64 | MH_CIGAM => {
            // Big-endian Mach-O: only PowerPC ever used this.
            let cpu = r.u32be(4)?;
            let sub = r.u32be(8)?;
            Ok(vec![ArchSlice { cpu, sub, data }])
        }
        _ => bail!("Keine Mach-O-Datei (unbekannte Signatur 0x{magic_be:08x})"),
    }
}

#[derive(Clone, Debug)]
pub struct Segment {
    pub name: String,
    pub vmaddr: u64,
    pub vmsize: u64,
    pub fileoff: u64,
    pub filesize: u64,
    pub initprot: u32,
    pub flags: u32,
}

#[derive(Clone, Debug)]
pub struct Section {
    pub segname: String,
    pub sectname: String,
    pub addr: u64,
    pub size: u64,
    pub flags: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DylibKind {
    Normal,
    Weak,
    Reexport,
    Lazy,
    Upward,
}

#[derive(Clone, Debug)]
pub struct Dylib {
    pub path: String,
    pub kind: DylibKind,
}

#[derive(Clone, Copy, Debug)]
pub enum Entry {
    Main { entryoff: u64, stacksize: u64 },
    UnixThread,
    None,
}

#[derive(Clone, Copy, Debug)]
pub struct DyldInfo {
    pub rebase: (u32, u32),
    pub bind: (u32, u32),
    pub weak_bind: (u32, u32),
    pub lazy_bind: (u32, u32),
}

pub struct MachO<'a> {
    pub data: &'a [u8],
    pub filetype: u32,
    pub segments: Vec<Segment>,
    pub sections: Vec<Section>,
    pub dylibs: Vec<Dylib>,
    pub entry: Entry,
    pub chained: Option<(u32, u32)>,
    pub dyld_info: Option<DyldInfo>,
    pub encrypted: bool,
    pub rpaths: Vec<String>,
    /// Export trie (file offset, size).
    pub exports: (u32, u32),
    /// Symbol table (symoff, nsyms, stroff, strsize).
    pub symtab: (u32, u32, u32, u32),
}

/// An exported symbol: unslid address, or a re-export (library ordinal, name there).
#[derive(Clone, Debug, PartialEq)]
pub enum Export {
    Addr(u64),
    /// A number, not a place in the image.
    Abs(u64),
    Reexport(u32, String),
}

#[derive(Clone, Debug)]
pub struct Import {
    pub name: String,
    /// 1-based index into `dylibs`; 0 = self, -1 = main executable, -2 = flat lookup, -3 = weak lookup.
    pub lib_ordinal: i32,
    pub weak: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum Target {
    /// Chained rebase: final value = target + slide, with `high8` in the top byte.
    Rebase { target: u64, high8: u8 },
    /// Classic rebase: add slide to the pointer already stored at the location.
    RebaseAdd,
    /// Bind to an import (+ addend).
    Bind { import: usize, addend: i64 },
}

pub struct Fixups {
    pub imports: Vec<Import>,
    pub fixups: Vec<(u64, Target)>,
}

impl<'a> MachO<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Self> {
        let r = Rd(data);
        let magic = r.u32(0)?;
        if magic != MH_MAGIC_64 {
            bail!("Nur 64-Bit-Mach-O-Dateien werden unterstützt");
        }
        let filetype = r.u32(12)?;
        let ncmds = r.u32(16)?;
        let sizeofcmds = r.u32(20)? as u64;
        if ncmds > 10_000 || 32 + sizeofcmds > data.len() as u64 {
            bail!("Beschädigter Mach-O-Header");
        }
        let mut m = MachO {
            data,
            filetype,
            segments: Vec::new(),
            sections: Vec::new(),
            dylibs: Vec::new(),
            entry: Entry::None,
            chained: None,
            dyld_info: None,
            encrypted: false,
            rpaths: Vec::new(),
            exports: (0, 0),
            symtab: (0, 0, 0, 0),
        };
        let mut off = 32u64;
        let end = 32 + sizeofcmds;
        for _ in 0..ncmds {
            if off + 8 > end {
                bail!("Load-Commands abgeschnitten");
            }
            let cmd = r.u32(off)?;
            let size = r.u32(off + 4)? as u64;
            if size < 8 || off + size > end {
                bail!("Ungültige Load-Command-Größe");
            }
            match cmd {
                LC_SEGMENT_64 => {
                    let seg = Segment {
                        name: r.fixed_name(off + 8, 16)?,
                        vmaddr: r.u64(off + 24)?,
                        vmsize: r.u64(off + 32)?,
                        fileoff: r.u64(off + 40)?,
                        filesize: r.u64(off + 48)?,
                        initprot: r.u32(off + 60)?,
                        flags: r.u32(off + 68)?,
                    };
                    let nsects = r.u32(off + 64)? as u64;
                    if 72 + nsects * 80 > size {
                        bail!("Segment {} hat zu viele Sections", seg.name);
                    }
                    for i in 0..nsects {
                        let s = off + 72 + i * 80;
                        m.sections.push(Section {
                            sectname: r.fixed_name(s, 16)?,
                            segname: r.fixed_name(s + 16, 16)?,
                            addr: r.u64(s + 32)?,
                            size: r.u64(s + 40)?,
                            flags: r.u32(s + 64)?,
                        });
                    }
                    m.segments.push(seg);
                }
                LC_LOAD_DYLIB | LC_LOAD_WEAK_DYLIB | LC_REEXPORT_DYLIB | LC_LAZY_LOAD_DYLIB | LC_LOAD_UPWARD_DYLIB => {
                    let name_off = r.u32(off + 8)? as u64;
                    let cmd_bytes = Rd(r.bytes(off, size)?);
                    let path = cmd_bytes.cstr(name_off).unwrap_or_else(|_| "<ungültig>".into());
                    let kind = match cmd {
                        LC_LOAD_WEAK_DYLIB => DylibKind::Weak,
                        LC_REEXPORT_DYLIB => DylibKind::Reexport,
                        LC_LAZY_LOAD_DYLIB => DylibKind::Lazy,
                        LC_LOAD_UPWARD_DYLIB => DylibKind::Upward,
                        _ => DylibKind::Normal,
                    };
                    m.dylibs.push(Dylib { path, kind });
                }
                LC_MAIN => {
                    m.entry = Entry::Main { entryoff: r.u64(off + 8)?, stacksize: r.u64(off + 16)? };
                }
                LC_UNIXTHREAD => {
                    if !matches!(m.entry, Entry::Main { .. }) {
                        m.entry = Entry::UnixThread;
                    }
                }
                LC_DYLD_INFO | LC_DYLD_INFO_ONLY => {
                    let p = |i: u64| -> Result<(u32, u32)> { Ok((r.u32(off + 8 + i * 8)?, r.u32(off + 12 + i * 8)?)) };
                    m.dyld_info = Some(DyldInfo { rebase: p(0)?, bind: p(1)?, weak_bind: p(2)?, lazy_bind: p(3)? });
                    m.exports = p(4)?;
                }
                LC_DYLD_CHAINED_FIXUPS => {
                    m.chained = Some((r.u32(off + 8)?, r.u32(off + 12)?));
                }
                LC_DYLD_EXPORTS_TRIE => m.exports = (r.u32(off + 8)?, r.u32(off + 12)?),
                LC_SYMTAB => m.symtab = (r.u32(off + 8)?, r.u32(off + 12)?, r.u32(off + 16)?, r.u32(off + 20)?),
                LC_RPATH => {
                    let cmd_bytes = Rd(r.bytes(off, size)?);
                    if let Ok(p) = cmd_bytes.cstr(r.u32(off + 8)? as u64) {
                        m.rpaths.push(p);
                    }
                }
                LC_ENCRYPTION_INFO_64
                    if r.u32(off + 16)? != 0 => {
                        m.encrypted = true;
                    }
                _ => {}
            }
            off += size;
        }
        Ok(m)
    }

    /// All exported symbols (export trie, else the external symbols of the symbol table).
    pub fn export_table(&self) -> Result<std::collections::HashMap<String, Export>> {
        let mut out = std::collections::HashMap::new();
        let r = Rd(self.data);
        let base = self.image_base();
        if self.exports.1 > 0 {
            let t = r.bytes(self.exports.0 as u64, self.exports.1 as u64)?;
            let mut stack: Vec<(usize, Vec<u8>)> = vec![(0, Vec::new())];
            let mut visited = std::collections::HashSet::new();
            while let Some((node, prefix)) = stack.pop() {
                if !visited.insert(node) {
                    bail!("Ungültige Exporttabelle (Schleife)");
                }
                let mut p = node;
                let term = uleb(t, &mut p)? as usize;
                let children = p.checked_add(term).filter(|&c| c < t.len()).ok_or_else(|| anyhow!("Exporttabelle abgeschnitten"))?;
                if term > 0 {
                    let flags = uleb(t, &mut p)?;
                    let name = String::from_utf8_lossy(&prefix).into_owned();
                    if flags & 8 != 0 {
                        let ord = uleb(t, &mut p)? as u32;
                        let other = Rd(t).cstr(p as u64)?;
                        let other = if other.is_empty() { name.clone() } else { other };
                        out.insert(name, Export::Reexport(ord, other));
                    } else {
                        let a = uleb(t, &mut p)?;
                        // kind 2 = absolute symbol
                        out.insert(name, if flags & 3 == 2 { Export::Abs(a) } else { Export::Addr(base.wrapping_add(a)) });
                    }
                }
                let mut c = children + 1;
                for _ in 0..t[children] {
                    let rest = t.get(c..).unwrap_or(&[]);
                    let n = rest.iter().position(|&b| b == 0).ok_or_else(|| anyhow!("Exporttabelle abgeschnitten"))?;
                    let mut name = prefix.clone();
                    name.extend_from_slice(&rest[..n]);
                    c += n + 1;
                    let child = uleb(t, &mut c)? as usize;
                    stack.push((child, name));
                }
            }
        }
        if out.is_empty() {
            let (so, n, sto, _) = self.symtab;
            for i in 0..n as u64 {
                let e = so as u64 + i * 16;
                let ty = r.u8(e + 4)?;
                // external, not a debug entry, defined in a section
                if ty & 0xE0 == 0 && ty & 0x0E == 0x0E && ty & 1 != 0 {
                    let name = r.cstr(sto as u64 + r.u32(e)? as u64)?;
                    out.insert(name, Export::Addr(r.u64(e + 8)?));
                }
            }
        }
        Ok(out)
    }

    /// Base address of the image (= vmaddr of the segment that maps the Mach-O header).
    pub fn image_base(&self) -> u64 {
        self.segments
            .iter()
            .find(|s| s.fileoff == 0 && s.filesize > 0)
            .map(|s| s.vmaddr)
            .unwrap_or(0)
    }

    /// File offset (within this slice) for an unslid vm address, if file-backed.
    fn vm_to_file(&self, vm: u64, len: u64) -> Option<u64> {
        self.segments.iter().find_map(|s| {
            let end = s.vmaddr.checked_add(s.filesize)?;
            if vm >= s.vmaddr && vm.checked_add(len)? <= end {
                Some(s.fileoff + (vm - s.vmaddr))
            } else {
                None
            }
        })
    }

    /// Unslid vm address of `main` (LC_MAIN entryoff is a file offset).
    pub fn entry_vmaddr(&self) -> Option<u64> {
        let Entry::Main { entryoff, .. } = self.entry else { return None };
        self.segments.iter().find_map(|s| {
            if entryoff >= s.fileoff && entryoff < s.fileoff.saturating_add(s.filesize) && s.initprot & 4 != 0 {
                Some(s.vmaddr + (entryoff - s.fileoff))
            } else {
                None
            }
        })
    }

    pub fn fixups(&self) -> Result<Fixups> {
        if let Some((off, size)) = self.chained {
            return self.chained_fixups(off as u64, size as u64);
        }
        if let Some(info) = self.dyld_info {
            return self.dyld_info_fixups(&info);
        }
        // No dynamic-linking info at all (static or fully prebound image).
        Ok(Fixups { imports: Vec::new(), fixups: Vec::new() })
    }

    fn chained_fixups(&self, off: u64, size: u64) -> Result<Fixups> {
        let blob = Rd(Rd(self.data).bytes(off, size)?);
        let starts_offset = blob.u32(4)? as u64;
        let imports_offset = blob.u32(8)? as u64;
        let symbols_offset = blob.u32(12)? as u64;
        let imports_count = blob.u32(16)? as u64;
        let imports_format = blob.u32(20)?;
        let symbols_format = blob.u32(24)?;
        if symbols_format != 0 {
            bail!("Komprimierte Symboltabelle (chained fixups) wird nicht unterstützt");
        }
        if imports_count > 1_000_000 {
            bail!("Unplausible Anzahl an Importen");
        }
        let mut imports = Vec::with_capacity(imports_count as usize);
        for i in 0..imports_count {
            let (ord, weak, name_off) = match imports_format {
                1 | 2 => {
                    let stride = if imports_format == 1 { 4 } else { 8 };
                    let v = blob.u32(imports_offset + i * stride)?;
                    let ord = (v & 0xFF) as u8;
                    let ord = if ord >= 0xF0 { ord as i8 as i32 } else { ord as i32 };
                    (ord, v & 0x100 != 0, (v >> 9) as u64)
                }
                3 => {
                    let v = blob.u64(imports_offset + i * 16)?;
                    let ord = (v & 0xFFFF) as u16;
                    let ord = if ord >= 0xFFF0 { ord as i16 as i32 } else { ord as i32 };
                    (ord, v & 0x1_0000 != 0, v >> 32)
                }
                f => bail!("Unbekanntes Import-Format {f} (chained fixups)"),
            };
            let name = blob.cstr(symbols_offset + name_off)?;
            imports.push(Import { name, lib_ordinal: ord, weak });
        }
        // Addends of formats 2/3 are applied at bind time; keep them in a side table.
        let import_addend = |i: usize| -> Result<i64> {
            Ok(match imports_format {
                2 => blob.u32(imports_offset + i as u64 * 8 + 4)? as i32 as i64,
                3 => blob.u64(imports_offset + i as u64 * 16 + 8)? as i64,
                _ => 0,
            })
        };

        let image_base = self.image_base();
        let seg_count = blob.u32(starts_offset)? as u64;
        let mut fixups = Vec::new();
        for si in 0..seg_count {
            let info_off = blob.u32(starts_offset + 4 + si * 4)? as u64;
            if info_off == 0 {
                continue;
            }
            let s = starts_offset + info_off;
            let page_size = blob.u16(s + 4)? as u64;
            let fmt = blob.u16(s + 6)?;
            let seg_offset = blob.u64(s + 8)?;
            let page_count = blob.u16(s + 20)? as u64;
            if fmt != 2 && fmt != 6 {
                bail!("{}", ptr_format_msg(fmt));
            }
            if page_size == 0 {
                bail!("Ungültige Seitengröße in chained fixups");
            }
            for p in 0..page_count {
                let start = blob.u16(s + 22 + p * 2)?;
                if start == 0xFFFF {
                    continue;
                }
                if start & 0x8000 != 0 {
                    bail!("Mehrfach-Startpunkte (chained fixups) werden nicht unterstützt");
                }
                let mut off_in_seg = p * page_size + start as u64;
                let mut guard = 0u64;
                loop {
                    guard += 1;
                    if guard > page_size {
                        bail!("Endlose Fixup-Kette");
                    }
                    let vm = image_base.wrapping_add(seg_offset).wrapping_add(off_in_seg);
                    let fo = self
                        .vm_to_file(vm, 8)
                        .ok_or_else(|| anyhow!("Fixup bei 0x{vm:x} liegt außerhalb der Datei"))?;
                    let raw = Rd(self.data).u64(fo)?;
                    let next = (raw >> 51) & 0xFFF;
                    if raw >> 63 != 0 {
                        let ord = (raw & 0xFF_FFFF) as usize;
                        let addend = ((raw >> 24) & 0xFF) as i64;
                        if ord >= imports.len() {
                            bail!("Fixup verweist auf unbekannten Import #{ord}");
                        }
                        fixups.push((vm, Target::Bind { import: ord, addend: addend + import_addend(ord)? }));
                    } else {
                        let target = raw & 0xF_FFFF_FFFF;
                        let high8 = ((raw >> 36) & 0xFF) as u8;
                        let target = if fmt == 6 { image_base.wrapping_add(target) } else { target };
                        fixups.push((vm, Target::Rebase { target, high8 }));
                    }
                    if next == 0 {
                        break;
                    }
                    off_in_seg += next * 4;
                }
            }
        }
        Ok(Fixups { imports, fixups })
    }

    fn dyld_info_fixups(&self, info: &DyldInfo) -> Result<Fixups> {
        let r = Rd(self.data);
        let mut fx = Fixups { imports: Vec::new(), fixups: Vec::new() };
        if info.rebase.1 > 0 {
            let ops = r.bytes(info.rebase.0 as u64, info.rebase.1 as u64)?;
            self.run_rebase(ops, &mut fx.fixups)?;
        }
        let mut cache = std::collections::HashMap::new();
        if info.bind.1 > 0 {
            let ops = r.bytes(info.bind.0 as u64, info.bind.1 as u64)?;
            self.run_bind(ops, BindKind::Normal, &mut fx, &mut cache)?;
        }
        if info.lazy_bind.1 > 0 {
            let ops = r.bytes(info.lazy_bind.0 as u64, info.lazy_bind.1 as u64)?;
            self.run_bind(ops, BindKind::Lazy, &mut fx, &mut cache)?;
        }
        if info.weak_bind.1 > 0 {
            // Weak binds coalesce definitions across images. With a single image the
            // executable's own definition wins, so they are validated but not applied.
            let ops = r.bytes(info.weak_bind.0 as u64, info.weak_bind.1 as u64)?;
            let mut scratch = Fixups { imports: Vec::new(), fixups: Vec::new() };
            self.run_bind(ops, BindKind::Weak, &mut scratch, &mut std::collections::HashMap::new())?;
        }
        Ok(fx)
    }

    fn seg_addr(&self, seg: u64, off: u64) -> Result<u64> {
        let s = self
            .segments
            .get(seg as usize)
            .ok_or_else(|| anyhow!("Bind/Rebase verweist auf unbekanntes Segment {seg}"))?;
        Ok(s.vmaddr.wrapping_add(off))
    }

    fn run_rebase(&self, ops: &[u8], out: &mut Vec<(u64, Target)>) -> Result<()> {
        let mut p = 0usize;
        let mut addr = 0u64;
        let mut seg_set = false;
        let mut budget: u64 = 50_000_000;
        let mut emit = |addr: u64, seg_set: bool, out: &mut Vec<(u64, Target)>| -> Result<()> {
            if !seg_set {
                bail!("Rebase ohne Segment");
            }
            budget = budget.checked_sub(1).ok_or_else(|| anyhow!("Zu viele Rebase-Einträge"))?;
            out.push((addr, Target::RebaseAdd));
            Ok(())
        };
        while p < ops.len() {
            let b = ops[p];
            p += 1;
            let imm = (b & 0x0F) as u64;
            match b & 0xF0 {
                0x00 => break,
                0x10 => {
                    if imm != 1 {
                        bail!("Rebase-Typ {imm} wird nicht unterstützt");
                    }
                }
                0x20 => {
                    let o = uleb(ops, &mut p)?;
                    addr = self.seg_addr(imm, o)?;
                    seg_set = true;
                }
                0x30 => addr = addr.wrapping_add(uleb(ops, &mut p)?),
                0x40 => addr = addr.wrapping_add(imm * 8),
                0x50 => {
                    for _ in 0..imm {
                        emit(addr, seg_set, out)?;
                        addr = addr.wrapping_add(8);
                    }
                }
                0x60 => {
                    let n = uleb(ops, &mut p)?;
                    for _ in 0..n {
                        emit(addr, seg_set, out)?;
                        addr = addr.wrapping_add(8);
                    }
                }
                0x70 => {
                    emit(addr, seg_set, out)?;
                    addr = addr.wrapping_add(uleb(ops, &mut p)?).wrapping_add(8);
                }
                0x80 => {
                    let n = uleb(ops, &mut p)?;
                    let skip = uleb(ops, &mut p)?;
                    for _ in 0..n {
                        emit(addr, seg_set, out)?;
                        addr = addr.wrapping_add(skip).wrapping_add(8);
                    }
                }
                _ => bail!("Unbekannter Rebase-Opcode 0x{b:02x}"),
            }
        }
        Ok(())
    }

    fn run_bind(
        &self,
        ops: &[u8],
        kind: BindKind,
        fx: &mut Fixups,
        cache: &mut std::collections::HashMap<(String, i32, bool), usize>,
    ) -> Result<()> {
        let mut p = 0usize;
        let mut addr = 0u64;
        let mut seg_set = false;
        let mut ordinal = 0i32;
        let mut name: Option<String> = None;
        let mut weak = false;
        let mut addend = 0i64;
        let mut budget: u64 = 50_000_000;
        while p < ops.len() {
            let b = ops[p];
            p += 1;
            let imm = (b & 0x0F) as u64;
            let mut binds: u64 = 0;
            let mut step_after = 0u64;
            let mut repeat_skip: Option<(u64, u64)> = None;
            match b & 0xF0 {
                0x00 => {
                    if kind == BindKind::Lazy {
                        continue; // lazy-bind stream: DONE separates entries
                    }
                    break;
                }
                0x10 => ordinal = imm as i32,
                0x20 => ordinal = uleb(ops, &mut p)? as i32,
                0x30 => ordinal = if imm == 0 { 0 } else { (0xF0 | imm as u8) as i8 as i32 },
                0x40 => {
                    let start = p;
                    let n = ops[p..].iter().position(|&c| c == 0).ok_or_else(|| anyhow!("Symbolname ohne Abschluss"))?;
                    name = Some(String::from_utf8_lossy(&ops[start..start + n]).into_owned());
                    p += n + 1;
                    weak = imm & 0x1 != 0;
                }
                0x50 => {
                    if imm != 1 {
                        bail!("Bind-Typ {imm} wird nicht unterstützt");
                    }
                }
                0x60 => addend = sleb(ops, &mut p)?,
                0x70 => {
                    let o = uleb(ops, &mut p)?;
                    addr = self.seg_addr(imm, o)?;
                    seg_set = true;
                }
                0x80 => addr = addr.wrapping_add(uleb(ops, &mut p)?),
                0x90 => {
                    binds = 1;
                    step_after = 8;
                }
                0xA0 => {
                    binds = 1;
                    step_after = uleb(ops, &mut p)?.wrapping_add(8);
                }
                0xB0 => {
                    binds = 1;
                    step_after = imm * 8 + 8;
                }
                0xC0 => {
                    let n = uleb(ops, &mut p)?;
                    let skip = uleb(ops, &mut p)?;
                    repeat_skip = Some((n, skip));
                }
                0xD0 => bail!("Threaded-Binds (arm64e) werden nicht unterstützt"),
                _ => bail!("Unbekannter Bind-Opcode 0x{b:02x}"),
            }
            let count = repeat_skip.map(|r| r.0).unwrap_or(binds);
            if count == 0 {
                continue;
            }
            let sym = name.clone().ok_or_else(|| anyhow!("Bind ohne Symbolname"))?;
            if !seg_set {
                bail!("Bind ohne Segment");
            }
            let idx = *cache.entry((sym.clone(), ordinal, weak)).or_insert_with(|| {
                fx.imports.push(Import { name: sym.clone(), lib_ordinal: ordinal, weak });
                fx.imports.len() - 1
            });
            for _ in 0..count {
                budget = budget.checked_sub(1).ok_or_else(|| anyhow!("Zu viele Bind-Einträge"))?;
                fx.fixups.push((addr, Target::Bind { import: idx, addend }));
                addr = match repeat_skip {
                    Some((_, skip)) => addr.wrapping_add(skip).wrapping_add(8),
                    None => addr.wrapping_add(step_after),
                };
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BindKind {
    Normal,
    Lazy,
    Weak,
}

fn ptr_format_msg(fmt: u16) -> String {
    let name = match fmt {
        1 | 9 | 12 => "arm64e (Apple Silicon mit Pointer-Authentifizierung)",
        3 => "32-Bit",
        _ => "unbekannt",
    };
    format!("Zeigerformat {fmt} ({name}) der chained fixups wird nicht unterstützt")
}

fn uleb(b: &[u8], p: &mut usize) -> Result<u64> {
    let mut v = 0u64;
    let mut shift = 0u32;
    loop {
        let byte = *b.get(*p).ok_or_else(|| anyhow!("ULEB abgeschnitten"))?;
        *p += 1;
        if shift < 64 {
            v |= ((byte & 0x7F) as u64) << shift;
        }
        shift += 7;
        if byte & 0x80 == 0 {
            return Ok(v);
        }
        if shift > 70 {
            bail!("ULEB zu lang");
        }
    }
}

fn sleb(b: &[u8], p: &mut usize) -> Result<i64> {
    let mut v = 0i64;
    let mut shift = 0u32;
    loop {
        let byte = *b.get(*p).ok_or_else(|| anyhow!("SLEB abgeschnitten"))?;
        *p += 1;
        if shift < 64 {
            v |= ((byte & 0x7F) as i64) << shift;
        }
        shift += 7;
        if byte & 0x80 == 0 {
            if shift < 64 && byte & 0x40 != 0 {
                v |= -1i64 << shift;
            }
            return Ok(v);
        }
        if shift > 70 {
            bail!("SLEB zu lang");
        }
    }
}
