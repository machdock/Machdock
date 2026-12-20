//! Read-only APFS reader.
//!
//! Container superblock → newest valid checkpoint superblock → container object map →
//! volume superblocks → per volume: object map + filesystem tree (+ fext tree on sealed volumes).
//! The filesystem tree is scanned once into an in-memory index (inodes, directory entries,
//! file extents and the few xattrs we need); then the directory hierarchy is walked from the
//! root and every entry is handed to the `Sink`. File data is streamed straight from the device;
//! only decmpfs-compressed files are decompressed into memory.
//!
//! Everything read from the image is treated as untrusted: all offsets are bounds-checked,
//! B-tree walks are limited in depth and node count and detect cycles, and the directory walk
//! detects cycles as well.

use super::{FileMeta, ProgressFn, ReadAt, Sink, Stats, decmpfs};
use anyhow::{Result, anyhow, bail};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::sync::Arc;

// --- on-disk constants -------------------------------------------------------------------------

const NX_MAGIC: &[u8; 4] = b"NXSB";
const APSB_MAGIC: &[u8; 4] = b"APSB";

const OBJECT_TYPE_MASK: u32 = 0xFFFF;
const OBJECT_TYPE_NX_SUPERBLOCK: u32 = 0x01;
const OBJECT_TYPE_BTREE: u32 = 0x02;
const OBJECT_TYPE_BTREE_NODE: u32 = 0x03;
const OBJECT_TYPE_OMAP: u32 = 0x0B;
const OBJECT_TYPE_FS: u32 = 0x0D;

const BTNODE_ROOT: u16 = 0x1;
const BTNODE_LEAF: u16 = 0x2;
const BTNODE_FIXED_KV_SIZE: u16 = 0x4;
const BTREE_PHYSICAL: u32 = 0x10;
const BTREE_NODE_HDR: usize = 56;
const BTREE_INFO_SIZE: usize = 40;

const OMAP_VAL_DELETED: u32 = 0x1;
const OMAP_VAL_ENCRYPTED: u32 = 0x4;

const APFS_FS_UNENCRYPTED: u64 = 0x1;
const APFS_INCOMPAT_CASE_INSENSITIVE: u64 = 0x1;
const APFS_INCOMPAT_NORMALIZATION_INSENSITIVE: u64 = 0x8;
const APFS_INCOMPAT_SEALED_VOLUME: u64 = 0x20;

const J_TYPE_INODE: u64 = 3;
const J_TYPE_XATTR: u64 = 4;
const J_TYPE_FILE_EXTENT: u64 = 8;
const J_TYPE_DIR_REC: u64 = 9;
const OBJ_ID_MASK: u64 = 0x0FFF_FFFF_FFFF_FFFF;

const ROOT_DIR_INO: u64 = 2;
const INO_EXT_TYPE_DSTREAM: u8 = 8;
const XATTR_DATA_STREAM: u16 = 0x1;
const UF_COMPRESSED: u32 = 0x20;
const XATTR_SYMLINK: &str = "com.apple.fs.symlink";

const S_IFMT: u16 = 0o170000;
const S_IFDIR: u16 = 0o040000;
const S_IFREG: u16 = 0o100000;
const S_IFLNK: u16 = 0o120000;
const DT_DIR: u16 = 4;
const DT_REG: u16 = 8;
const DT_LNK: u16 = 10;

/// Volume roles that hold no user data (recovery, VM, preboot, update, xART, hardware, baseband).
const SKIP_ROLES: &[u16] = &[0x04, 0x08, 0x10, 0x80, 0xC0, 0x100, 0x140];
/// Bookkeeping entries in the volume root that are not part of the content.
const SKIP_ROOT_NAMES: &[&str] = &[".fseventsd", ".Trashes", ".HFS+ Private Directory Data\r", "private-dir"];

const MAX_TREE_DEPTH: usize = 64;
const MAX_DIR_DEPTH: usize = 1024;
/// Upper bound for xattr payloads we load into memory (decmpfs header, symlink target).
const MAX_XATTR_LOAD: u64 = 256 << 20;

// --- little helpers ----------------------------------------------------------------------------

fn le16(b: &[u8], o: usize) -> u16 {
    b.get(o..o + 2).map_or(0, |s| u16::from_le_bytes([s[0], s[1]]))
}
fn le32(b: &[u8], o: usize) -> u32 {
    b.get(o..o + 4).map_or(0, |s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}
fn le64(b: &[u8], o: usize) -> u64 {
    let mut a = [0u8; 8];
    if let Some(s) = b.get(o..o + 8) {
        a.copy_from_slice(s);
    }
    u64::from_le_bytes(a)
}

/// APFS object checksum (Fletcher-64 over 32-bit LE words, starting after the checksum field).
fn fletcher64(data: &[u8]) -> u64 {
    const M: u64 = 0xFFFF_FFFF;
    let (mut s1, mut s2) = (0u64, 0u64);
    for (i, w) in data.chunks_exact(4).enumerate() {
        s1 += u32::from_le_bytes([w[0], w[1], w[2], w[3]]) as u64;
        s2 += s1;
        // Reduce regularly; s1 < 2^32 * 1024 and s2 stays far below 2^64 between reductions.
        if i % 1024 == 1023 {
            s1 %= M;
            s2 %= M;
        }
    }
    s1 %= M;
    s2 %= M;
    let c1 = M - ((s1 + s2) % M);
    let c2 = M - ((s1 + c1) % M);
    (c2 << 32) | c1
}

fn checksum_ok(block: &[u8]) -> bool {
    block.len() >= 32 && le64(block, 0) == fletcher64(&block[8..])
}
fn obj_type(block: &[u8]) -> u32 {
    le32(block, 24) & OBJECT_TYPE_MASK
}
fn obj_xid(block: &[u8]) -> u64 {
    le64(block, 16)
}

fn corrupt(what: &str) -> anyhow::Error {
    anyhow!("APFS-Struktur beschädigt: {what}")
}

// --- container -------------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct OmapEntry {
    xid: u64,
    flags: u32,
    paddr: u64,
}

/// An object map flattened into memory: virtual oid → newest mapping not newer than the checkpoint.
#[derive(Default)]
struct Omap {
    map: HashMap<u64, OmapEntry>,
}
impl Omap {
    fn lookup(&self, oid: u64) -> Option<OmapEntry> {
        self.map.get(&oid).copied().filter(|e| e.flags & OMAP_VAL_DELETED == 0)
    }
}

struct Nx {
    dev: Arc<dyn ReadAt>,
    bs: u64,
    nblocks: u64,
    xid: u64,
    omap: Omap,
    fs_oids: Vec<u64>,
}

impl Nx {
    fn read_block(&self, addr: u64) -> Result<Vec<u8>> {
        read_block(&*self.dev, self.bs, self.nblocks, addr)
    }

    /// Read a physical object and verify its checksum.
    fn read_obj(&self, addr: u64) -> Result<Vec<u8>> {
        let b = self.read_block(addr)?;
        if !checksum_ok(&b) {
            return Err(corrupt(&format!("Prüfsumme von Block {addr} stimmt nicht")));
        }
        Ok(b)
    }

    fn open(dev: Arc<dyn ReadAt>) -> Result<Nx> {
        let mut b0 = vec![0u8; 4096.min(dev.size()) as usize];
        if b0.len() < 4096 {
            bail!("APFS: Partition zu klein");
        }
        dev.read_at(0, &mut b0).map_err(|e| anyhow!("APFS: Lesefehler: {e}"))?;
        if &b0[32..36] != NX_MAGIC {
            bail!("APFS: kein APFS-Container (NXSB fehlt)");
        }
        let bs = le32(&b0, 36) as u64;
        if !(4096..=65536).contains(&bs) || !bs.is_power_of_two() {
            bail!("APFS: ungültige Blockgröße {bs}");
        }
        let nblocks = le64(&b0, 40).min(dev.size() / bs);
        let b0 = read_block(&*dev, bs, nblocks, 0)?;

        // Candidates: every valid superblock in the checkpoint descriptor area plus block 0.
        let mut cands: Vec<Vec<u8>> = Vec::new();
        let desc_blocks = le32(&b0, 104);
        let desc_base = le64(&b0, 112);
        if desc_blocks & 0x8000_0000 == 0 && desc_blocks <= 1 << 20 {
            for i in 0..desc_blocks as u64 {
                let Some(addr) = desc_base.checked_add(i) else { break };
                let Ok(b) = read_block(&*dev, bs, nblocks, addr) else { continue };
                if &b[32..36] == NX_MAGIC && obj_type(&b) == OBJECT_TYPE_NX_SUPERBLOCK && checksum_ok(&b) {
                    cands.push(b);
                }
            }
        }
        if checksum_ok(&b0) {
            cands.push(b0.clone());
        }
        if cands.is_empty() {
            // Last resort: block 0 even with a bad checksum.
            cands.push(b0);
        }
        cands.sort_by_key(|b| std::cmp::Reverse(obj_xid(b)));

        let mut first_err = None;
        for sb in cands {
            match Self::from_superblock(dev.clone(), bs, nblocks, &sb) {
                Ok(nx) => return Ok(nx),
                Err(e) => {
                    first_err.get_or_insert(e);
                }
            }
        }
        Err(first_err.unwrap_or_else(|| anyhow!("APFS: kein gültiger Container-Superblock gefunden")))
    }

    fn from_superblock(dev: Arc<dyn ReadAt>, bs: u64, nblocks: u64, sb: &[u8]) -> Result<Nx> {
        let xid = obj_xid(sb);
        let max_fs = (le32(sb, 180) as usize).min(100);
        let fs_oids: Vec<u64> = (0..max_fs).map(|i| le64(sb, 184 + i * 8)).filter(|&o| o != 0).collect();
        let mut nx = Nx { dev, bs, nblocks, xid, omap: Omap::default(), fs_oids };
        let mut warnings = Vec::new();
        nx.omap = nx.load_omap(le64(sb, 160), xid, &mut warnings)?;
        Ok(nx)
    }

    /// Load an object map (omap_phys_t at physical `addr`) with mappings up to `max_xid`.
    fn load_omap(&self, addr: u64, max_xid: u64, warnings: &mut Vec<String>) -> Result<Omap> {
        let b = self.read_obj(addr)?;
        if obj_type(&b) != OBJECT_TYPE_OMAP {
            return Err(corrupt("Objekt-Map erwartet"));
        }
        let tree = le64(&b, 48);
        let mut omap = Omap::default();
        self.walk_tree(tree, None, warnings, &mut |k, v| {
            if k.len() < 16 || v.len() < 16 {
                return;
            }
            let (oid, xid) = (le64(k, 0), le64(k, 8));
            if xid > max_xid {
                return;
            }
            let e = OmapEntry { xid, flags: le32(v, 0), paddr: le64(v, 8) };
            match omap.map.get(&oid) {
                Some(old) if old.xid >= xid => {}
                _ => {
                    omap.map.insert(oid, e);
                }
            }
        })?;
        Ok(omap)
    }

    /// Visit every leaf record of the B-tree whose root node is at physical `root`.
    /// Child pointers are physical, or virtual (resolved through `omap`) if the tree says so.
    fn walk_tree(&self, root: u64, omap: Option<&Omap>, warnings: &mut Vec<String>, f: &mut dyn FnMut(&[u8], &[u8])) -> Result<()> {
        let rb = self.read_obj(root)?;
        let t = obj_type(&rb);
        if t != OBJECT_TYPE_BTREE && t != OBJECT_TYPE_BTREE_NODE {
            return Err(corrupt("B-Baum-Wurzel erwartet"));
        }
        if le16(&rb, 32) & BTNODE_ROOT == 0 || rb.len() < BTREE_NODE_HDR + BTREE_INFO_SIZE {
            return Err(corrupt("B-Baum-Wurzel ohne Wurzel-Kennung"));
        }
        let info = &rb[rb.len() - BTREE_INFO_SIZE..];
        let bt_flags = le32(info, 0);
        let fixed = (le32(info, 8) as usize, le32(info, 12) as usize);
        let physical = bt_flags & BTREE_PHYSICAL != 0 || omap.is_none();

        let mut visited: HashSet<u64> = HashSet::new();
        let max_nodes = self.nblocks.max(1);
        // (address, block if already read, expected level, depth)
        let mut stack: Vec<(u64, Option<Vec<u8>>, Option<u16>, usize)> = vec![(root, Some(rb), None, 0)];
        while let Some((addr, blk, want_level, depth)) = stack.pop() {
            if !visited.insert(addr) || visited.len() as u64 > max_nodes {
                warnings.push(format!("APFS: B-Baum-Knoten {addr} mehrfach referenziert – übersprungen"));
                continue;
            }
            let b = match blk {
                Some(b) => b,
                None => match self.read_obj(addr) {
                    Ok(b) if matches!(obj_type(&b), OBJECT_TYPE_BTREE | OBJECT_TYPE_BTREE_NODE) => b,
                    Ok(_) => {
                        warnings.push(format!("APFS: Block {addr} ist kein B-Baum-Knoten – übersprungen"));
                        continue;
                    }
                    Err(e) => {
                        warnings.push(format!("{e} – Teilbaum übersprungen"));
                        continue;
                    }
                },
            };
            let node = match Node::parse(&b, fixed) {
                Ok(n) => n,
                Err(e) => {
                    warnings.push(format!("{e} (Block {addr}) – übersprungen"));
                    continue;
                }
            };
            if want_level.is_some_and(|l| l != node.level) {
                warnings.push(format!("APFS: B-Baum-Knoten {addr} hat falsche Ebene – übersprungen"));
                continue;
            }
            if node.is_leaf() {
                for i in 0..node.nkeys {
                    if let Some((k, v)) = node.entry(i) {
                        f(k, v);
                    }
                }
                continue;
            }
            if node.level == 0 || depth >= MAX_TREE_DEPTH {
                warnings.push(format!("APFS: B-Baum zu tief oder inkonsistent (Block {addr})"));
                continue;
            }
            let mut kids = Vec::new();
            for i in 0..node.nkeys {
                let Some((_, v)) = node.entry(i) else { continue };
                if v.len() < 8 {
                    continue;
                }
                let child = le64(v, 0);
                let paddr = if physical {
                    Some(child)
                } else {
                    omap.and_then(|m| m.lookup(child)).map(|e| e.paddr)
                };
                match paddr {
                    Some(p) => kids.push((p, None, Some(node.level - 1), depth + 1)),
                    None => warnings.push(format!("APFS: B-Baum-Kindknoten {child} nicht in der Objekt-Map")),
                }
            }
            kids.reverse();
            stack.extend(kids);
        }
        Ok(())
    }
}

fn read_block(dev: &dyn ReadAt, bs: u64, nblocks: u64, addr: u64) -> Result<Vec<u8>> {
    if addr >= nblocks {
        return Err(corrupt(&format!("Blockadresse {addr} außerhalb des Containers")));
    }
    let mut b = vec![0u8; bs as usize];
    dev.read_at(addr * bs, &mut b).map_err(|e| anyhow!("APFS: Lesefehler bei Block {addr}: {e}"))?;
    Ok(b)
}

/// A parsed B-tree node (btree_node_phys_t) with validated table-of-contents geometry.
struct Node<'a> {
    b: &'a [u8],
    flags: u16,
    level: u16,
    nkeys: u32,
    toc_start: usize,
    toc_len: usize,
    key_start: usize,
    val_end: usize,
    /// (key size, value size) for fixed-size nodes
    fixed: Option<(usize, usize)>,
}

impl<'a> Node<'a> {
    fn parse(b: &'a [u8], tree_fixed: (usize, usize)) -> Result<Node<'a>> {
        let flags = le16(b, 32);
        let level = le16(b, 34);
        let nkeys = le32(b, 36);
        let toc_start = BTREE_NODE_HDR + le16(b, 40) as usize;
        let toc_len = le16(b, 42) as usize;
        let key_start = toc_start + toc_len;
        let val_end = if flags & BTNODE_ROOT != 0 { b.len().saturating_sub(BTREE_INFO_SIZE) } else { b.len() };
        if key_start > val_end {
            return Err(corrupt("B-Baum-Knoten mit ungültigem Inhaltsverzeichnis"));
        }
        let leaf = flags & BTNODE_LEAF != 0;
        let fixed = if flags & BTNODE_FIXED_KV_SIZE != 0 {
            let (k, v) = tree_fixed;
            let v = if leaf { v } else { 8 };
            if k == 0 || k > b.len() || v > b.len() {
                return Err(corrupt("B-Baum mit ungültiger fester Schlüsselgröße"));
            }
            Some((k, v))
        } else {
            None
        };
        let entry_size = if fixed.is_some() { 4 } else { 8 };
        if nkeys as usize > toc_len / entry_size {
            return Err(corrupt("B-Baum-Knoten mit zu vielen Einträgen"));
        }
        Ok(Node { b, flags, level, nkeys, toc_start, toc_len, key_start, val_end, fixed })
    }

    fn is_leaf(&self) -> bool {
        self.flags & BTNODE_LEAF != 0
    }

    fn entry(&self, i: u32) -> Option<(&'a [u8], &'a [u8])> {
        let i = i as usize;
        let (koff, klen, voff, vlen) = match self.fixed {
            Some((ks, vs)) => {
                let t = self.toc_start + i * 4;
                if t + 4 > self.toc_start + self.toc_len {
                    return None;
                }
                (le16(self.b, t) as usize, ks, le16(self.b, t + 2) as usize, vs)
            }
            None => {
                let t = self.toc_start + i * 8;
                if t + 8 > self.toc_start + self.toc_len {
                    return None;
                }
                (
                    le16(self.b, t) as usize,
                    le16(self.b, t + 2) as usize,
                    le16(self.b, t + 4) as usize,
                    le16(self.b, t + 6) as usize,
                )
            }
        };
        let ks = self.key_start + koff;
        let key = self.b.get(ks..ks + klen)?;
        if ks + klen > self.val_end {
            return None;
        }
        let val: &[u8] = if voff == 0xFFFF {
            &[]
        } else {
            let vs = self.val_end.checked_sub(voff)?;
            let ve = vs.checked_add(vlen)?;
            if vs < self.key_start || ve > self.val_end {
                return None;
            }
            &self.b[vs..ve]
        };
        Some((key, val))
    }
}

// --- volume -------------------------------------------------------------------------------------

struct Volume {
    name: String,
    role: u16,
    fs_flags: u64,
    incompat: u64,
    omap_oid: u64,
    root_tree_oid: u64,
    fext_tree_oid: u64,
}

impl Volume {
    fn encrypted(&self) -> bool {
        self.fs_flags & APFS_FS_UNENCRYPTED == 0
    }
}

fn open_volume(nx: &Nx, oid: u64) -> Result<Volume> {
    let e = nx.omap.lookup(oid).ok_or_else(|| corrupt(&format!("Volume {oid} nicht in der Container-Objekt-Map")))?;
    let b = nx.read_obj(e.paddr)?;
    if &b[32..36] != APSB_MAGIC || obj_type(&b) != OBJECT_TYPE_FS {
        return Err(corrupt("Volume-Superblock (APSB) erwartet"));
    }
    let raw = &b[704..960];
    let end = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
    let name = String::from_utf8_lossy(&raw[..end]).trim().to_string();
    Ok(Volume {
        name,
        role: le16(&b, 964),
        fs_flags: le64(&b, 264),
        incompat: le64(&b, 56),
        omap_oid: le64(&b, 128),
        root_tree_oid: le64(&b, 136),
        fext_tree_oid: le64(&b, 1032),
    })
}

#[derive(Clone, Copy, Default)]
struct Extent {
    logical: u64,
    len: u64,
    /// physical block number, 0 = sparse
    phys: u64,
}

#[derive(Default)]
struct Inode {
    private_id: u64,
    mtime_ns: u64,
    bsd_flags: u32,
    mode: u16,
    dstream_size: u64,
}

struct Child {
    name: String,
    id: u64,
    dtype: u16,
}

enum Xattr {
    Embedded(Vec<u8>),
    Stream { oid: u64, size: u64 },
}

/// Everything we need from a volume's filesystem tree.
#[derive(Default)]
struct FsIndex {
    inodes: HashMap<u64, Inode>,
    children: HashMap<u64, Vec<Child>>,
    /// only decmpfs, resource fork and symlink xattrs are kept
    xattrs: HashMap<u64, Vec<(String, Xattr)>>,
    extents: HashMap<u64, Vec<Extent>>,
}

impl FsIndex {
    fn xattr(&self, oid: u64, name: &str) -> Option<&Xattr> {
        self.xattrs.get(&oid)?.iter().find(|(n, _)| n == name).map(|(_, x)| x)
    }
}

fn trim_name(raw: &[u8]) -> String {
    let end = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
    String::from_utf8_lossy(&raw[..end]).into_owned()
}

fn parse_inode(v: &[u8]) -> Option<Inode> {
    if v.len() < 92 {
        return None;
    }
    let mut ino = Inode {
        private_id: le64(v, 8),
        mtime_ns: le64(v, 24),
        bsd_flags: le32(v, 68),
        mode: le16(v, 80),
        dstream_size: 0,
    };
    // Extended fields: xf_blob_t { num_exts u16, used_data u16, x_field_t[num] { type u8, flags u8, size u16 }, data }
    let n = le16(v, 92) as usize;
    let mut data = 96 + n * 4;
    for i in 0..n {
        let t = 96 + i * 4;
        if t + 4 > v.len() {
            break;
        }
        let (typ, size) = (v[t], le16(v, t + 2) as usize);
        if typ == INO_EXT_TYPE_DSTREAM && size >= 8 && data + 8 <= v.len() {
            ino.dstream_size = le64(v, data);
        }
        data += size.div_ceil(8) * 8;
    }
    Some(ino)
}

fn parse_drec_name(k: &[u8], hashed_first: bool) -> Option<String> {
    let hashed = || {
        let len = (le32(k, 8) & 0x3FF) as usize;
        (len > 0 && k.len() == 12 + len).then(|| trim_name(&k[12..]))
    };
    let plain = || {
        let len = le16(k, 8) as usize;
        (len > 0 && k.len() == 10 + len).then(|| trim_name(&k[10..]))
    };
    if hashed_first { hashed().or_else(plain) } else { plain().or_else(hashed) }
}

fn scan_volume(nx: &Nx, vol: &Volume, omap: &Omap, warnings: &mut Vec<String>) -> Result<FsIndex> {
    let root = omap
        .lookup(vol.root_tree_oid)
        .ok_or_else(|| corrupt("Wurzel des Dateisystembaums nicht in der Volume-Objekt-Map"))?;
    if root.flags & OMAP_VAL_ENCRYPTED != 0 {
        bail!("APFS-Volume „{}“ ist verschlüsselt – Entpacken nicht möglich", vol.name);
    }
    let hashed = vol.incompat & (APFS_INCOMPAT_CASE_INSENSITIVE | APFS_INCOMPAT_NORMALIZATION_INSENSITIVE) != 0;
    let mut idx = FsIndex::default();
    let mut bad = 0u64;
    nx.walk_tree(root.paddr, Some(omap), warnings, &mut |k, v| {
        if k.len() < 8 {
            bad += 1;
            return;
        }
        let hdr = le64(k, 0);
        let (oid, typ) = (hdr & OBJ_ID_MASK, hdr >> 60);
        match typ {
            J_TYPE_INODE => match parse_inode(v) {
                Some(ino) => {
                    idx.inodes.insert(oid, ino);
                }
                None => bad += 1,
            },
            J_TYPE_DIR_REC => match parse_drec_name(k, hashed) {
                Some(name) if v.len() >= 18 => {
                    idx.children.entry(oid).or_default().push(Child { name, id: le64(v, 0), dtype: le16(v, 16) & 0xF });
                }
                _ => bad += 1,
            },
            J_TYPE_XATTR => {
                let nlen = le16(k, 8) as usize;
                let Some(raw) = k.get(10..10 + nlen) else {
                    bad += 1;
                    return;
                };
                let name = trim_name(raw);
                if name != decmpfs::XATTR_NAME && name != decmpfs::RSRC_XATTR_NAME && name != XATTR_SYMLINK {
                    return;
                }
                let (flags, dlen) = (le16(v, 0), le16(v, 2) as usize);
                let Some(data) = v.get(4..4 + dlen) else {
                    bad += 1;
                    return;
                };
                let x = if flags & XATTR_DATA_STREAM != 0 {
                    if data.len() < 16 {
                        bad += 1;
                        return;
                    }
                    Xattr::Stream { oid: le64(data, 0), size: le64(data, 8) }
                } else {
                    Xattr::Embedded(data.to_vec())
                };
                idx.xattrs.entry(oid).or_default().push((name, x));
            }
            J_TYPE_FILE_EXTENT => {
                if k.len() < 16 || v.len() < 16 {
                    bad += 1;
                    return;
                }
                let e = Extent { logical: le64(k, 8), len: le64(v, 0) & 0x00FF_FFFF_FFFF_FFFF, phys: le64(v, 8) };
                idx.extents.entry(oid).or_default().push(e);
            }
            _ => {}
        }
    })?;
    // Sealed volumes keep file extents in a separate, physical "fext" tree.
    if vol.incompat & APFS_INCOMPAT_SEALED_VOLUME != 0 && vol.fext_tree_oid != 0 {
        nx.walk_tree(vol.fext_tree_oid, None, warnings, &mut |k, v| {
            if k.len() < 16 || v.len() < 16 {
                bad += 1;
                return;
            }
            let e = Extent { logical: le64(k, 8), len: le64(v, 0) & 0x00FF_FFFF_FFFF_FFFF, phys: le64(v, 8) };
            idx.extents.entry(le64(k, 0)).or_default().push(e);
        })?;
    }
    if bad > 0 {
        warnings.push(format!("APFS: {bad} beschädigte Einträge im Dateisystembaum ignoriert"));
    }
    for v in idx.extents.values_mut() {
        v.sort_by_key(|e| e.logical);
    }
    for v in idx.children.values_mut() {
        v.sort_by(|a, b| a.name.cmp(&b.name));
    }
    Ok(idx)
}

// --- data streams -------------------------------------------------------------------------------

/// A dstream (file data fork or xattr stream) as a random-access device; holes read as zeros.
struct StreamDev {
    dev: Arc<dyn ReadAt>,
    bs: u64,
    ext: Vec<Extent>,
    size: u64,
}

impl ReadAt for StreamDev {
    fn read_at(&self, off: u64, buf: &mut [u8]) -> std::io::Result<()> {
        let bad = |m: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, format!("APFS: {m}"));
        if off.checked_add(buf.len() as u64).is_none_or(|e| e > self.size) {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "APFS: Lesen hinter Dateiende"));
        }
        let mut pos = off;
        let mut done = 0usize;
        while done < buf.len() {
            let want = (buf.len() - done) as u64;
            // Last extent starting at or before pos.
            let i = self.ext.partition_point(|e| e.logical <= pos);
            let hit = i.checked_sub(1).map(|j| self.ext[j]).filter(|e| pos < e.logical.saturating_add(e.len));
            let n = match hit {
                Some(e) => {
                    let n = want.min(e.logical + e.len - pos);
                    let dst = &mut buf[done..done + n as usize];
                    if e.phys == 0 {
                        dst.fill(0);
                    } else {
                        let addr = e
                            .phys
                            .checked_mul(self.bs)
                            .and_then(|a| a.checked_add(pos - e.logical))
                            .ok_or_else(|| bad("ungültige Extent-Adresse"))?;
                        self.dev.read_at(addr, dst)?;
                    }
                    n
                }
                None => {
                    // Hole up to the next extent (or the end).
                    let next = self.ext.get(i).map_or(u64::MAX, |e| e.logical);
                    let n = want.min(next.saturating_sub(pos)).max(1).min(want);
                    buf[done..done + n as usize].fill(0);
                    n
                }
            };
            done += n as usize;
            pos += n;
        }
        Ok(())
    }
    fn size(&self) -> u64 {
        self.size
    }
}

struct MemDev(Vec<u8>);
impl ReadAt for MemDev {
    fn read_at(&self, off: u64, buf: &mut [u8]) -> std::io::Result<()> {
        let s = usize::try_from(off).ok().and_then(|o| self.0.get(o..o.checked_add(buf.len())?));
        let s = s.ok_or(std::io::ErrorKind::UnexpectedEof)?;
        buf.copy_from_slice(s);
        Ok(())
    }
    fn size(&self) -> u64 {
        self.0.len() as u64
    }
}

struct Progress<'a> {
    f: ProgressFn<'a>,
    done: u64,
    total: u64,
    last: u64,
}
impl Progress<'_> {
    fn add(&mut self, n: u64) {
        self.done += n;
        if self.done > self.total {
            self.total = self.done;
        }
        if self.done - self.last >= 1 << 20 || self.done == self.total {
            self.last = self.done;
            (self.f)(self.done, self.total);
        }
    }
}

/// Sequential reader over a `ReadAt`, reporting progress.
struct DevReader<'a, 'p> {
    dev: &'a dyn ReadAt,
    pos: u64,
    progress: &'a mut Progress<'p>,
}
impl Read for DevReader<'_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let left = self.dev.size().saturating_sub(self.pos);
        let n = (buf.len() as u64).min(left).min(4 << 20) as usize;
        if n == 0 {
            return Ok(0);
        }
        self.dev.read_at(self.pos, &mut buf[..n])?;
        self.pos += n as u64;
        self.progress.add(n as u64);
        Ok(n)
    }
}

// --- extraction ---------------------------------------------------------------------------------

struct VolCtx<'a> {
    nx: &'a Nx,
    idx: FsIndex,
}

impl VolCtx<'_> {
    fn stream(&self, oid: u64, size: u64) -> StreamDev {
        StreamDev { dev: self.nx.dev.clone(), bs: self.nx.bs, ext: self.idx.extents.get(&oid).cloned().unwrap_or_default(), size }
    }

    fn xattr_bytes(&self, x: &Xattr) -> Result<Vec<u8>> {
        match x {
            Xattr::Embedded(v) => Ok(v.clone()),
            Xattr::Stream { oid, size } => {
                if *size > MAX_XATTR_LOAD {
                    bail!("APFS: erweitertes Attribut zu groß");
                }
                let s = self.stream(*oid, *size);
                let mut v = vec![0u8; *size as usize];
                s.read_at(0, &mut v)?;
                Ok(v)
            }
        }
    }

    fn compressed(&self, ino: &Inode, oid: u64) -> bool {
        ino.bsd_flags & UF_COMPRESSED != 0 && self.idx.xattr(oid, decmpfs::XATTR_NAME).is_some()
    }

    /// Approximate total of file data in the volume (for progress).
    fn total_bytes(&self) -> u64 {
        let mut t = 0u64;
        for (oid, ino) in &self.idx.inodes {
            if ino.mode & S_IFMT != S_IFREG {
                continue;
            }
            let sz = if self.compressed(ino, *oid) {
                match self.idx.xattr(*oid, decmpfs::XATTR_NAME) {
                    Some(Xattr::Embedded(h)) => decmpfs::uncompressed_size(h).unwrap_or(0),
                    _ => 0,
                }
            } else {
                ino.dstream_size
            };
            t = t.saturating_add(sz);
        }
        t
    }

    fn extract_file(&self, path: &[String], oid: u64, ino: &Inode, sink: &mut dyn Sink, stats: &mut Stats, p: &mut Progress) -> Result<()> {
        let meta = FileMeta { mtime: Some((ino.mtime_ns / 1_000_000_000) as i64), mode: ino.mode };
        if self.compressed(ino, oid) {
            let data = (|| -> Result<Vec<u8>> {
                let hx = self.idx.xattr(oid, decmpfs::XATTR_NAME).ok_or_else(|| anyhow!("decmpfs fehlt"))?;
                let hdr = self.xattr_bytes(hx)?;
                let rsrc: Option<Box<dyn ReadAt>> = match self.idx.xattr(oid, decmpfs::RSRC_XATTR_NAME) {
                    Some(Xattr::Embedded(v)) => Some(Box::new(MemDev(v.clone()))),
                    Some(Xattr::Stream { oid, size }) => Some(Box::new(self.stream(*oid, *size))),
                    None => None,
                };
                decmpfs::decompress(&hdr, rsrc.as_deref())
            })();
            match data {
                Ok(v) => {
                    let m = MemDev(v);
                    let size = m.size();
                    sink.file(path, size, &mut DevReader { dev: &m, pos: 0, progress: p }, &meta)?;
                    stats.files += 1;
                    stats.bytes += size;
                }
                Err(e) => stats.warnings.push(format!("{}: {e}", path.join("/"))),
            }
            return Ok(());
        }
        let s = self.stream(ino.private_id, ino.dstream_size);
        // A size far beyond both the mapped extents and the whole container can only come from a
        // corrupt inode; refuse it instead of producing (nearly) endless zeros.
        let mapped_end = s.ext.iter().filter(|e| e.phys != 0).map(|e| e.logical.saturating_add(e.len)).max().unwrap_or(0);
        let container = self.nx.nblocks.saturating_mul(self.nx.bs);
        if s.size > mapped_end.max(container) {
            stats.warnings.push(format!("{}: unplausible Dateigröße {} Bytes – übersprungen", path.join("/"), s.size));
            return Ok(());
        }
        sink.file(path, s.size, &mut DevReader { dev: &s, pos: 0, progress: p }, &meta)?;
        stats.files += 1;
        stats.bytes += s.size;
        Ok(())
    }

    fn walk(&self, prefix: Vec<String>, sink: &mut dyn Sink, stats: &mut Stats, p: &mut Progress) -> Result<()> {
        if !self.idx.inodes.contains_key(&ROOT_DIR_INO) && !self.idx.children.contains_key(&ROOT_DIR_INO) {
            return Err(corrupt("Wurzelverzeichnis fehlt"));
        }
        let mut visited: HashSet<u64> = HashSet::new();
        let mut stack: Vec<(u64, Vec<String>)> = vec![(ROOT_DIR_INO, prefix.clone())];
        while let Some((dir, path)) = stack.pop() {
            if !visited.insert(dir) {
                stats.warnings.push(format!("{}: Verzeichnis-Zyklus – übersprungen", path.join("/")));
                continue;
            }
            if dir != ROOT_DIR_INO {
                sink.dir(&path)?;
                stats.dirs += 1;
            }
            let Some(kids) = self.idx.children.get(&dir) else { continue };
            let mut subdirs = Vec::new();
            for c in kids {
                if dir == ROOT_DIR_INO && SKIP_ROOT_NAMES.contains(&c.name.as_str()) {
                    continue;
                }
                let mut cpath = path.clone();
                cpath.push(c.name.clone());
                if c.name.is_empty() || c.name == "." || c.name == ".." || c.name.contains(['/', '\0']) {
                    stats.warnings.push(format!("{}: ungültiger Name – übersprungen", cpath.join("/")));
                    continue;
                }
                let Some(ino) = self.idx.inodes.get(&c.id) else {
                    stats.warnings.push(format!("{}: Inode {} fehlt – übersprungen", cpath.join("/"), c.id));
                    continue;
                };
                let kind = match ino.mode & S_IFMT {
                    0 => match c.dtype {
                        DT_DIR => S_IFDIR,
                        DT_REG => S_IFREG,
                        DT_LNK => S_IFLNK,
                        _ => 0,
                    },
                    k => k,
                };
                match kind {
                    S_IFDIR => subdirs.push((c.id, cpath)),
                    S_IFREG => self.extract_file(&cpath, c.id, ino, sink, stats, p)?,
                    S_IFLNK => {
                        let target = self
                            .idx
                            .xattr(c.id, XATTR_SYMLINK)
                            .ok_or_else(|| anyhow!("Ziel fehlt"))
                            .and_then(|x| self.xattr_bytes(x));
                        match target {
                            Ok(t) => {
                                sink.symlink(&cpath, &trim_name(&t))?;
                                stats.symlinks += 1;
                            }
                            Err(e) => stats.warnings.push(format!("{}: symbolischer Link unlesbar: {e}", cpath.join("/"))),
                        }
                    }
                    _ => stats.warnings.push(format!("{}: Sonderdatei übersprungen", cpath.join("/"))),
                }
            }
            if path.len().saturating_sub(prefix.len()) >= MAX_DIR_DEPTH {
                if !subdirs.is_empty() {
                    stats.warnings.push(format!("{}: Verzeichnisse zu tief verschachtelt – übersprungen", path.join("/")));
                }
                continue;
            }
            subdirs.reverse();
            stack.extend(subdirs);
        }
        Ok(())
    }
}

/// Load all volume superblocks of the container (errors per volume are kept).
fn volumes(nx: &Nx) -> Vec<Result<Volume>> {
    nx.fs_oids.iter().map(|&oid| open_volume(nx, oid)).collect()
}

/// Names of the volumes in an APFS container.
pub fn volume_names(dev: Arc<dyn ReadAt>) -> Result<Vec<String>> {
    let nx = Nx::open(dev)?;
    Ok(volumes(&nx)
        .into_iter()
        .filter_map(|v| v.ok())
        .map(|v| if v.name.is_empty() { "Unbenannt".to_string() } else { v.name })
        .collect())
}

/// Extract every data volume of the APFS container on `dev` into `sink`.
/// With more than one extractable volume, each one goes into a folder named after the volume.
pub fn extract(dev: Arc<dyn ReadAt>, sink: &mut dyn Sink, progress: ProgressFn) -> Result<Stats> {
    let nx = Nx::open(dev)?;
    let mut stats = Stats::default();
    let mut vols = Vec::new();
    for v in volumes(&nx) {
        match v {
            Ok(v) => vols.push(v),
            Err(e) => stats.warnings.push(format!("APFS: Volume nicht lesbar: {e}")),
        }
    }
    if vols.is_empty() {
        bail!("APFS: kein lesbares Volume im Container gefunden");
    }
    let encrypted: Vec<String> = vols.iter().filter(|v| v.encrypted()).map(|v| v.name.clone()).collect();
    vols.retain(|v| !v.encrypted());
    if vols.is_empty() {
        bail!("APFS-Volume „{}“ ist verschlüsselt – Entpacken ohne Passwort nicht möglich", encrypted.join("“, „"));
    }
    for n in &encrypted {
        stats.warnings.push(format!("APFS-Volume „{n}“ ist verschlüsselt – übersprungen"));
    }
    if vols.iter().any(|v| !SKIP_ROLES.contains(&v.role)) {
        vols.retain(|v| {
            let keep = !SKIP_ROLES.contains(&v.role);
            if !keep {
                stats.warnings.push(format!("APFS-Systemvolume „{}“ übersprungen", v.name));
            }
            keep
        });
    }
    let multi = vols.len() > 1;
    let mut used_names: HashSet<String> = HashSet::new();
    let mut p = Progress { f: progress, done: 0, total: 0, last: 0 };
    for (i, vol) in vols.iter().enumerate() {
        let omap = nx.load_omap(vol.omap_oid, nx.xid, &mut stats.warnings)?;
        let idx = scan_volume(&nx, vol, &omap, &mut stats.warnings)?;
        drop(omap);
        let ctx = VolCtx { nx: &nx, idx };
        p.total = p.done + ctx.total_bytes();
        (p.f)(p.done, p.total);
        let mut prefix = Vec::new();
        if multi {
            let base = if vol.name.is_empty() { format!("Volume {}", i + 1) } else { vol.name.replace(['/', '\0'], "_") };
            let mut name = base.clone();
            let mut n = 2;
            while !used_names.insert(name.clone()) {
                name = format!("{base} {n}");
                n += 1;
            }
            prefix.push(name);
            sink.dir(&prefix)?;
            stats.dirs += 1;
        }
        ctx.walk(prefix, sink, &mut stats, &mut p)?;
    }
    (p.f)(p.done, p.total.max(p.done));
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fletcher_roundtrip() {
        let mut b = vec![0u8; 4096];
        for (i, x) in b.iter_mut().enumerate().skip(8) {
            *x = (i * 31 % 253) as u8;
        }
        let c = fletcher64(&b[8..]);
        b[..8].copy_from_slice(&c.to_le_bytes());
        assert!(checksum_ok(&b));
        b[100] ^= 1;
        assert!(!checksum_ok(&b));
    }

    #[test]
    fn garbage_is_rejected_without_panic() {
        let mut v = vec![0u8; 64 * 1024];
        v[32..36].copy_from_slice(b"NXSB");
        v[36..40].copy_from_slice(&4096u32.to_le_bytes());
        v[40..48].copy_from_slice(&16u64.to_le_bytes());
        for (i, x) in v.iter_mut().enumerate().skip(48) {
            *x = (i.wrapping_mul(2654435761) >> 7) as u8;
        }
        let dev: Arc<dyn ReadAt> = Arc::new(MemDev(v));
        assert!(volume_names(dev.clone()).is_err());
        struct Null;
        impl Sink for Null {
            fn dir(&mut self, _: &[String]) -> Result<()> { Ok(()) }
            fn file(&mut self, _: &[String], _: u64, d: &mut dyn Read, _: &FileMeta) -> Result<()> {
                std::io::copy(d, &mut std::io::sink())?;
                Ok(())
            }
            fn symlink(&mut self, _: &[String], _: &str) -> Result<()> { Ok(()) }
        }
        assert!(extract(dev, &mut Null, &|_, _| {}).is_err());
    }

    #[test]
    fn stream_dev_holes() {
        let dev: Arc<dyn ReadAt> = Arc::new(MemDev((0..=255u8).cycle().take(4096 * 4).collect()));
        let s = StreamDev { dev, bs: 4096, ext: vec![Extent { logical: 4096, len: 4096, phys: 2 }], size: 3 * 4096 };
        let mut b = vec![1u8; 3 * 4096];
        s.read_at(0, &mut b).unwrap();
        assert!(b[..4096].iter().all(|&x| x == 0));
        assert_eq!(b[4096], 0);
        assert_eq!(b[4097], 1);
        assert!(b[8192..].iter().all(|&x| x == 0));
        assert!(s.read_at(3 * 4096 - 1, &mut [0u8; 2]).is_err());
    }
}
