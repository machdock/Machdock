//! Read-only HFS+ / HFSX reader (TN1150).
//!
//! * Volume header at byte 1024 ('H+' v4 / 'HX' v5); classic HFS wrapper ('BD' MDB with an
//!   embedded HFS+ volume) is unwrapped transparently.
//! * Forks (data, resource, special files, attribute forks) are `ReadAt` views assembled from the
//!   8 inline extents plus extents-overflow B-tree records.
//! * The catalog is read by walking the leaf chain; extents/attributes lookups descend the B-tree
//!   with numeric key comparison.
//! * Names: HFS+ stores Finder names on disk, where POSIX ':' is kept as '/'. We return POSIX names,
//!   i.e. on-disk '/' becomes ':' (what `ls` on macOS shows). Names are thus always '/'-free; the
//!   writer must sanitize ':' (and other Windows-invalid characters). Names stay in the on-disk
//!   Unicode form (NFD).
//! * Journals are not replayed (DMG volumes are unmounted cleanly).

use super::{FileMeta, ProgressFn, ReadAt, Sink, Stats, SubDev};
use anyhow::{Context, Result, anyhow, bail};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::io::Read;
use std::rc::Rc;
use std::sync::Arc;

const HFS_EPOCH_TO_UNIX: i64 = 2_082_844_800;
const CNID_ROOT: u32 = 2;
const CNID_CATALOG: u32 = 4;
const CNID_ATTRIBUTES: u32 = 8;
const FORK_DATA: u8 = 0x00;
const FORK_RSRC: u8 = 0xFF;
const UF_COMPRESSED: u8 = 0x20;
const S_IFMT: u16 = 0o170000;
const S_IFLNK: u16 = 0o120000;
const MAX_DEPTH: usize = 512;
const MAX_BTREE_DEPTH: usize = 16;
const MAX_SYMLINK: u64 = 64 * 1024;
const MAX_ATTR: u64 = 256 * 1024 * 1024;
const MAX_WARNINGS: usize = 1000;
const NODE_CACHE: usize = 64;

const PRIV_FILES: &str = "\0\0\0\0HFS+ Private Data";
const PRIV_DIRS: &str = ".HFS+ Private Directory Data\r";
const SKIP_AT_ROOT: &[&str] = &[
    PRIV_FILES,
    PRIV_DIRS,
    ".journal",
    ".journal_info_block",
    ".fseventsd",
    ".Trashes",
    ".Spotlight-V100",
    ".DocumentRevisions-V100",
    ".TemporaryItems",
];

// ---------------------------------------------------------------- helpers

fn short() -> anyhow::Error {
    anyhow!("HFS+: Datensatz zu kurz (Abbild beschädigt?)")
}
fn be16(b: &[u8], o: usize) -> Result<u16> {
    b.get(o..o + 2).map(|s| u16::from_be_bytes([s[0], s[1]])).ok_or_else(short)
}
fn be32(b: &[u8], o: usize) -> Result<u32> {
    b.get(o..o + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]])).ok_or_else(short)
}
fn be64(b: &[u8], o: usize) -> Result<u64> {
    Ok(((be32(b, o)? as u64) << 32) | be32(b, o + 4)? as u64)
}
fn utf16be(b: &[u8], o: usize, units: usize) -> Result<Vec<u16>> {
    let s = b.get(o..o + units * 2).ok_or_else(short)?;
    Ok(s.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect())
}
fn hfs_time(t: u32) -> Option<i64> {
    (t != 0).then(|| t as i64 - HFS_EPOCH_TO_UNIX)
}
fn io_err(msg: String) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, msg)
}

/// On-disk (Finder) name → POSIX name. `None` for names that cannot be a path component.
fn posix_name(disk: &str) -> Option<String> {
    if disk.is_empty() || disk.contains('\0') {
        return None;
    }
    let n = disk.replace('/', ":");
    (n != "." && n != "..").then_some(n)
}

// ---------------------------------------------------------------- forks

#[derive(Clone, Copy, Default, Debug)]
struct Extent {
    start: u32,
    count: u32,
}

#[derive(Clone, Default, Debug)]
struct ForkData {
    logical_size: u64,
    extents: [Extent; 8],
}

fn parse_extents(b: &[u8]) -> Result<[Extent; 8]> {
    let mut e = [Extent::default(); 8];
    for (i, x) in e.iter_mut().enumerate() {
        x.start = be32(b, i * 8)?;
        x.count = be32(b, i * 8 + 4)?;
    }
    Ok(e)
}

impl ForkData {
    fn parse(b: &[u8]) -> Result<Self> {
        Ok(Self {
            logical_size: be64(b, 0)?,
            extents: parse_extents(b.get(16..80).ok_or_else(short)?)?,
        })
    }
}

#[derive(Clone, Copy, Debug)]
struct Run {
    file_block: u64,
    disk_block: u64,
    count: u64,
}

/// A fork (byte stream of a file) as a random-access device.
pub struct Fork {
    dev: Arc<dyn ReadAt>,
    bs: u64,
    size: u64,
    runs: Vec<Run>,
}

impl ReadAt for Fork {
    fn read_at(&self, off: u64, buf: &mut [u8]) -> std::io::Result<()> {
        let end = off.checked_add(buf.len() as u64).ok_or_else(|| io_err("HFS+: Offset-Überlauf".into()))?;
        if end > self.size {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "read past end of fork"));
        }
        let mut done = 0usize;
        while done < buf.len() {
            let pos = off + done as u64;
            let fb = pos / self.bs;
            let i = self.runs.partition_point(|r| r.file_block + r.count <= fb);
            let r = self
                .runs
                .get(i)
                .filter(|r| r.file_block <= fb)
                .ok_or_else(|| io_err(format!("HFS+: Fork-Block {fb} nicht zugeordnet")))?;
            let run_end = (r.file_block + r.count) * self.bs;
            let n = ((run_end - pos).min((buf.len() - done) as u64)) as usize;
            let disk = r.disk_block * self.bs + (pos - r.file_block * self.bs);
            self.dev.read_at(disk, &mut buf[done..done + n])?;
            done += n;
        }
        Ok(())
    }
    fn size(&self) -> u64 {
        self.size
    }
}

impl Fork {
    fn read_all(&self, max: u64) -> Result<Vec<u8>> {
        if self.size > max {
            bail!("HFS+: Daten zu groß ({} Bytes)", self.size);
        }
        let mut v = vec![0u8; self.size as usize];
        self.read_at(0, &mut v)?;
        Ok(v)
    }
}

/// Builds runs from inline extents plus extra (file_block, extents) records, validated so that
/// the logical size is fully mapped.
fn assemble_fork(
    dev: &Arc<dyn ReadAt>,
    bs: u64,
    fd: &ForkData,
    overflow: &mut dyn FnMut(u32) -> Result<Vec<(u32, [Extent; 8])>>,
    what: &str,
) -> Result<Fork> {
    let need = fd.logical_size.div_ceil(bs);
    let mut runs = Vec::new();
    let mut fb: u64 = 0;
    let push = |runs: &mut Vec<Run>, fb: &mut u64, ex: &[Extent; 8]| -> bool {
        for e in ex {
            if e.count == 0 {
                return false;
            }
            if *fb >= need {
                return false;
            }
            runs.push(Run { file_block: *fb, disk_block: e.start as u64, count: e.count as u64 });
            *fb += e.count as u64;
        }
        true
    };
    push(&mut runs, &mut fb, &fd.extents);
    if fb < need {
        let recs = overflow(fb as u32)?;
        for (start, ex) in recs {
            if fb >= need {
                break;
            }
            match (start as u64).cmp(&fb) {
                Ordering::Less => continue, // duplicate/stale record
                Ordering::Greater => break, // gap
                Ordering::Equal => {
                    if !push(&mut runs, &mut fb, &ex) {
                        break;
                    }
                }
            }
        }
    }
    if fb < need {
        bail!("HFS+: {what} ist unvollständig ({fb} von {need} Blöcken zugeordnet)");
    }
    Ok(Fork { dev: dev.clone(), bs, size: fd.logical_size, runs })
}

// ---------------------------------------------------------------- B-trees

const NODE_INDEX: i8 = 0;
const NODE_HEADER: i8 = 1;
const NODE_LEAF: i8 = -1;

struct BTree {
    fork: Fork,
    node_size: u32,
    root: u32,
    first_leaf: u32,
    total_nodes: u32,
    max_key_len: u16,
    var_index_keys: bool,
    cache: RefCell<HashMap<u32, Rc<Vec<u8>>>>,
    name: &'static str,
}

struct Node {
    buf: Rc<Vec<u8>>,
    kind: i8,
    flink: u32,
    recs: Vec<(usize, usize)>,
}

impl Node {
    fn rec(&self, i: usize) -> &[u8] {
        let (a, b) = self.recs[i];
        &self.buf[a..b]
    }
}

impl BTree {
    fn open(fork: Fork, name: &'static str) -> Result<Self> {
        let mut h = [0u8; 14 + 106];
        fork.read_at(0, &mut h).with_context(|| format!("HFS+: Kopf des {name}-B-Baums nicht lesbar"))?;
        if h[8] as i8 != NODE_HEADER {
            bail!("HFS+: {name}-B-Baum hat keinen gültigen Kopfknoten");
        }
        let r = &h[14..];
        let root = be32(r, 2)?;
        let first_leaf = be32(r, 10)?;
        let node_size = be16(r, 18)? as u32;
        let max_key_len = be16(r, 20)?;
        let mut total_nodes = be32(r, 22)?;
        let attrs = be32(r, 38)?;
        if !node_size.is_power_of_two() || !(512..=32768).contains(&node_size) {
            bail!("HFS+: ungültige Knotengröße {node_size} im {name}-B-Baum");
        }
        total_nodes = total_nodes.min((fork.size / node_size as u64).min(u32::MAX as u64) as u32);
        Ok(Self {
            fork,
            node_size,
            root,
            first_leaf,
            total_nodes,
            max_key_len,
            var_index_keys: attrs & 4 != 0,
            cache: RefCell::new(HashMap::new()),
            name,
        })
    }

    fn node(&self, n: u32) -> Result<Node> {
        if n >= self.total_nodes {
            bail!("HFS+: Knoten {n} außerhalb des {}-B-Baums", self.name);
        }
        let cached = self.cache.borrow().get(&n).cloned();
        let buf = match cached {
            Some(b) => b,
            None => {
                let mut v = vec![0u8; self.node_size as usize];
                self.fork
                    .read_at(n as u64 * self.node_size as u64, &mut v)
                    .with_context(|| format!("HFS+: Knoten {n} des {}-B-Baums nicht lesbar", self.name))?;
                let b = Rc::new(v);
                let mut c = self.cache.borrow_mut();
                if c.len() >= NODE_CACHE {
                    c.clear();
                }
                c.insert(n, b.clone());
                b
            }
        };
        let ns = buf.len();
        let flink = be32(&buf, 0)?;
        let kind = buf[8] as i8;
        let nrec = be16(&buf, 10)? as usize;
        let table = 2 * (nrec + 1);
        if 14 + table > ns {
            bail!("HFS+: Knoten {n} im {}-B-Baum beschädigt", self.name);
        }
        let limit = ns - table;
        let off = |i: usize| be16(&buf, ns - 2 * (i + 1)).map(|v| v as usize);
        let mut recs = Vec::with_capacity(nrec);
        for i in 0..nrec {
            let a = off(i)?;
            let mut b = off(i + 1)?;
            if i + 1 == nrec && (b < a || b > limit) {
                b = limit; // tolerate a bogus free-space offset
            }
            if a < 14 || b < a || b > limit {
                bail!("HFS+: Datensatz-Offsets in Knoten {n} ({}-B-Baum) beschädigt", self.name);
            }
            recs.push((a, b));
        }
        Ok(Node { buf, kind, flink, recs })
    }

    /// Splits a record into (key without length prefix, payload).
    fn split<'r>(&self, rec: &'r [u8], index: bool) -> Result<(&'r [u8], &'r [u8])> {
        let kl = be16(rec, 0)? as usize;
        let kspace = if index && !self.var_index_keys { self.max_key_len as usize } else { kl };
        let key = rec.get(2..2 + kl).ok_or_else(short)?;
        let data = rec.get(2 + kspace.max(kl)..).ok_or_else(short)?;
        Ok((key, data))
    }

    /// Position of the first leaf record whose key is >= the target (`cmp(key)` = key vs target).
    fn seek(&self, cmp: &dyn Fn(&[u8]) -> Ordering) -> Result<Option<(u32, usize)>> {
        let mut n = self.root;
        if n == 0 {
            return Ok(None);
        }
        for _ in 0..MAX_BTREE_DEPTH {
            let node = self.node(n)?;
            match node.kind {
                NODE_INDEX => {
                    let mut child = None;
                    for i in 0..node.recs.len() {
                        let (key, data) = self.split(node.rec(i), true)?;
                        if child.is_some() && cmp(key) == Ordering::Greater {
                            break;
                        }
                        child = Some(be32(data, 0)?);
                    }
                    n = child.ok_or_else(|| anyhow!("HFS+: leerer Indexknoten im {}-B-Baum", self.name))?;
                }
                NODE_LEAF => {
                    for i in 0..node.recs.len() {
                        let (key, _) = self.split(node.rec(i), false)?;
                        if cmp(key) != Ordering::Less {
                            return Ok(Some((n, i)));
                        }
                    }
                    return Ok((node.flink != 0).then_some((node.flink, 0)));
                }
                _ => bail!("HFS+: unerwarteter Knotentyp im {}-B-Baum", self.name),
            }
        }
        bail!("HFS+: {}-B-Baum zu tief (Zyklus?)", self.name)
    }

    /// Calls `f(key, data)` for leaf records from `start` on, following fLink, until it returns false.
    fn scan(&self, start: (u32, usize), f: &mut dyn FnMut(&[u8], &[u8]) -> Result<bool>) -> Result<()> {
        let (mut n, mut i) = start;
        let mut visited = 0u32;
        while n != 0 {
            visited += 1;
            if visited > self.total_nodes {
                bail!("HFS+: Zyklus in der Blattkette des {}-B-Baums", self.name);
            }
            let node = self.node(n)?;
            if node.kind != NODE_LEAF {
                bail!("HFS+: Blattkette des {}-B-Baums zeigt auf Nicht-Blatt {n}", self.name);
            }
            for r in i..node.recs.len() {
                let (k, d) = self.split(node.rec(r), false)?;
                if !f(k, d)? {
                    return Ok(());
                }
            }
            n = node.flink;
            i = 0;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- volume

struct Volume {
    dev: Arc<dyn ReadAt>,
    bs: u64,
    extents: Option<BTree>,
    catalog: BTree,
    attributes: Option<BTree>,
}

/// True if the device holds HFS+/HFSX, directly or inside an HFS wrapper.
pub fn probe(dev: &dyn ReadAt) -> bool {
    let mut b = [0u8; 162];
    if dev.size() < 1024 + 162 || dev.read_at(1024, &mut b).is_err() {
        return false;
    }
    &b[0..2] == b"H+" || &b[0..2] == b"HX" || (&b[0..2] == b"BD" && &b[0x7C..0x7E] == b"H+")
}

fn unwrap_hfs_wrapper(dev: Arc<dyn ReadAt>) -> Result<Arc<dyn ReadAt>> {
    let mut m = [0u8; 162];
    dev.read_at(1024, &mut m).context("HFS+: Volume-Header nicht lesbar")?;
    if &m[0..2] != b"BD" {
        return Ok(dev);
    }
    if &m[0x7C..0x7E] != b"H+" {
        bail!("Klassisches HFS-Volume (Mac OS Standard) wird nicht unterstützt");
    }
    let blk = be32(&m, 0x14)? as u64;
    let first = be16(&m, 0x1C)? as u64;
    let start = be16(&m, 0x7E)? as u64;
    let count = be16(&m, 0x80)? as u64;
    if blk == 0 || blk % 512 != 0 {
        bail!("HFS-Wrapper: ungültige Blockgröße {blk}");
    }
    let off = first * 512 + start * blk;
    let size = dev.size();
    if off >= size {
        bail!("HFS-Wrapper: eingebettetes HFS+-Volume liegt außerhalb des Abbilds");
    }
    let len = (count * blk).min(size - off);
    Ok(Arc::new(SubDev { inner: dev, off, len }))
}

impl Volume {
    fn open(dev: Arc<dyn ReadAt>) -> Result<Self> {
        let dev = unwrap_hfs_wrapper(dev)?;
        let mut vh = [0u8; 512];
        dev.read_at(1024, &mut vh).context("HFS+: Volume-Header nicht lesbar")?;
        let sig = &vh[0..2];
        let ver = be16(&vh, 2)?;
        if !((sig == b"H+" && ver == 4) || (sig == b"HX" && ver == 5)) {
            bail!("Kein HFS+-Volume (Signatur/Version ungültig)");
        }
        let bs = be32(&vh, 40)? as u64;
        if !bs.is_power_of_two() || !(512..=(1 << 26)).contains(&bs) {
            bail!("HFS+: ungültige Blockgröße {bs}");
        }
        let ext_fd = ForkData::parse(&vh[192..272])?;
        let cat_fd = ForkData::parse(&vh[272..352])?;
        let att_fd = ForkData::parse(&vh[352..432])?;

        let extents = if ext_fd.logical_size > 0 {
            let f = assemble_fork(&dev, bs, &ext_fd, &mut |_| Ok(Vec::new()), "Extents-Datei")?;
            Some(BTree::open(f, "Extents")?)
        } else {
            None
        };
        let mk = |fd: &ForkData, fid: u32, what: &str| -> Result<Fork> {
            assemble_fork(&dev, bs, fd, &mut |fb| overflow_extents(extents.as_ref(), fid, FORK_DATA, fb), what)
        };
        if cat_fd.logical_size == 0 {
            bail!("HFS+: Volume hat keinen Katalog");
        }
        let catalog = BTree::open(mk(&cat_fd, CNID_CATALOG, "Katalog")?, "Katalog")?;
        let attributes = if att_fd.logical_size > 0 {
            Some(BTree::open(mk(&att_fd, CNID_ATTRIBUTES, "Attribut-Datei")?, "Attribut")?)
        } else {
            None
        };
        Ok(Self { dev, bs, extents, catalog, attributes })
    }

    fn fork(&self, fd: &ForkData, fid: u32, ft: u8) -> Result<Fork> {
        let what = if ft == FORK_RSRC { "Resource-Fork" } else { "Daten-Fork" };
        assemble_fork(&self.dev, self.bs, fd, &mut |fb| overflow_extents(self.extents.as_ref(), fid, ft, fb), what)
    }

    /// Reads an extended attribute (inline or fork-based) of a catalog node.
    fn xattr(&self, fid: u32, name: &str) -> Result<Option<Vec<u8>>> {
        let Some(t) = &self.attributes else { return Ok(None) };
        let want: Vec<u16> = name.encode_utf16().collect();
        // key: pad u16 | fileID u32 | startBlock u32 | nameLen u16 | name
        let cmp = |k: &[u8]| -> Ordering {
            let kf = be32(k, 2).unwrap_or(0);
            match kf.cmp(&fid) {
                Ordering::Equal => {
                    let empty = be16(k, 10).unwrap_or(0) == 0 && be32(k, 6).unwrap_or(0) == 0;
                    if empty { Ordering::Equal } else { Ordering::Greater }
                }
                o => o,
            }
        };
        let Some(pos) = t.seek(&cmp)? else { return Ok(None) };
        let mut recs: Vec<(u32, Vec<u8>)> = Vec::new();
        t.scan(pos, &mut |k, d| {
            if be32(k, 2)? != fid {
                return Ok(false);
            }
            let nl = be16(k, 10)? as usize;
            if utf16be(k, 12, nl)? == want {
                recs.push((be32(k, 6)?, d.to_vec()));
            }
            Ok(true)
        })?;
        let Some((_, first)) = recs.iter().find(|(sb, _)| *sb == 0) else { return Ok(None) };
        match be32(first, 0)? {
            0x10 => {
                let size = be32(first, 12)? as usize;
                Ok(Some(first.get(16..16 + size).ok_or_else(short)?.to_vec()))
            }
            0x20 => {
                let fd = ForkData::parse(first.get(8..).ok_or_else(short)?)?;
                let mut extra: Vec<(u32, [Extent; 8])> = Vec::new();
                for (sb, d) in &recs {
                    if *sb > 0 && be32(d, 0)? == 0x30 {
                        extra.push((*sb, parse_extents(d.get(8..72).ok_or_else(short)?)?));
                    }
                }
                extra.sort_by_key(|e| e.0);
                let fork = assemble_fork(&self.dev, self.bs, &fd, &mut |_| Ok(std::mem::take(&mut extra)), "Attribut-Fork")?;
                Ok(Some(fork.read_all(MAX_ATTR)?))
            }
            t => bail!("HFS+: unbekannter Attribut-Datensatztyp {t:#x}"),
        }
    }
}

/// Extents-overflow records of (fileID, forkType) starting at file block `from`.
fn overflow_extents(t: Option<&BTree>, fid: u32, ft: u8, from: u32) -> Result<Vec<(u32, [Extent; 8])>> {
    let Some(t) = t else { return Ok(Vec::new()) };
    // key: forkType u8 | pad u8 | fileID u32 | startBlock u32 ; ordered by (fileID, forkType, startBlock)
    let parse = |k: &[u8]| -> Result<(u32, u8, u32)> { Ok((be32(k, 2)?, *k.first().ok_or_else(short)?, be32(k, 6)?)) };
    let target = (fid, ft, from);
    let cmp = |k: &[u8]| parse(k).map(|p| p.cmp(&target)).unwrap_or(Ordering::Less);
    let Some(pos) = t.seek(&cmp)? else { return Ok(Vec::new()) };
    let mut out = Vec::new();
    t.scan(pos, &mut |k, d| {
        let (kf, kt, sb) = parse(k)?;
        if kf != fid || kt != ft {
            return Ok(false);
        }
        out.push((sb, parse_extents(d)?));
        Ok(true)
    })?;
    Ok(out)
}

// ---------------------------------------------------------------- catalog

#[derive(Debug)]
struct FileRec {
    id: u32,
    mtime: Option<i64>,
    mode: u16,
    owner_flags: u8,
    special: u32,
    ftype: [u8; 4],
    creator: [u8; 4],
    data: ForkData,
    rsrc: ForkData,
}

impl FileRec {
    fn is_file_link(&self) -> bool {
        &self.ftype == b"hlnk" && &self.creator == b"hfs+"
    }
    fn is_dir_link(&self) -> bool {
        &self.ftype == b"fdrp" && &self.creator == b"MACS"
    }
}

#[derive(Debug)]
enum Kind {
    Folder { id: u32 },
    File(FileRec),
}

#[derive(Debug)]
struct Entry {
    /// on-disk name
    name: String,
    kind: Kind,
}

struct Catalog {
    entries: Vec<Entry>,
    children: HashMap<u32, Vec<usize>>,
    by_id: HashMap<u32, usize>,
    warnings: Vec<String>,
}

fn parse_catalog_key(k: &[u8]) -> Result<(u32, String)> {
    let parent = be32(k, 0)?;
    let n = be16(k, 4)? as usize;
    if n > 255 {
        bail!("HFS+: Namenslänge {n} ungültig");
    }
    Ok((parent, String::from_utf16_lossy(&utf16be(k, 6, n)?)))
}

fn parse_catalog_record(name: String, d: &[u8]) -> Result<Option<Entry>> {
    let kind = match be16(d, 0)? {
        1 => Kind::Folder { id: be32(d, 8)? },
        2 => {
            if d.len() < 248 {
                return Err(short());
            }
            let mut ftype = [0u8; 4];
            let mut creator = [0u8; 4];
            ftype.copy_from_slice(&d[48..52]);
            creator.copy_from_slice(&d[52..56]);
            Kind::File(FileRec {
                id: be32(d, 8)?,
                mtime: hfs_time(be32(d, 16)?),
                owner_flags: d[41],
                mode: be16(d, 42)?,
                special: be32(d, 44)?,
                ftype,
                creator,
                data: ForkData::parse(&d[88..168])?,
                rsrc: ForkData::parse(&d[168..248])?,
            })
        }
        3 | 4 => return Ok(None), // thread records: parent comes from the keys already
        t => bail!("HFS+: unbekannter Katalog-Datensatztyp {t}"),
    };
    Ok(Some(Entry { name, kind }))
}

impl Catalog {
    fn load(vol: &Volume) -> Result<Self> {
        let mut c = Catalog { entries: Vec::new(), children: HashMap::new(), by_id: HashMap::new(), warnings: Vec::new() };
        let t = &vol.catalog;
        if t.first_leaf == 0 {
            return Ok(c);
        }
        let mut rec_errors = 0usize;
        let res = t.scan((t.first_leaf, 0), &mut |k, d| {
            let parsed = parse_catalog_key(k).and_then(|(p, name)| Ok((p, parse_catalog_record(name, d)?)));
            match parsed {
                Ok((parent, Some(e))) => {
                    let idx = c.entries.len();
                    let id = match &e.kind {
                        Kind::Folder { id } => *id,
                        Kind::File(f) => f.id,
                    };
                    c.by_id.entry(id).or_insert(idx);
                    c.children.entry(parent).or_default().push(idx);
                    c.entries.push(e);
                }
                Ok((_, None)) => {}
                Err(e) => {
                    rec_errors += 1;
                    if rec_errors <= 20 {
                        c.warnings.push(format!("Katalog: Eintrag übersprungen: {e}"));
                    }
                }
            }
            Ok(true)
        });
        if let Err(e) = res {
            if c.entries.is_empty() {
                return Err(e.context("HFS+: Katalog nicht lesbar"));
            }
            c.warnings.push(format!("Katalog nur teilweise lesbar: {e:#}"));
        }
        Ok(c)
    }

    fn child_named(&self, parent: u32, name: &str) -> Option<u32> {
        self.children.get(&parent)?.iter().find_map(|&i| match &self.entries[i].kind {
            Kind::Folder { id } if self.entries[i].name == name => Some(*id),
            _ => None,
        })
    }
}

// ---------------------------------------------------------------- public API

/// Volume name of an HFS+/HFSX volume (POSIX form: '/' in the Finder name appears as ':').
pub fn volume_name(dev: Arc<dyn ReadAt>) -> Result<String> {
    let vol = Volume::open(dev)?;
    let t = &vol.catalog;
    // root folder thread: key (parentID 2, empty name) → nodeName is the volume name
    let cmp = |k: &[u8]| -> Ordering {
        match be32(k, 0).unwrap_or(0).cmp(&CNID_ROOT) {
            Ordering::Equal if be16(k, 4).unwrap_or(1) == 0 => Ordering::Equal,
            Ordering::Equal => Ordering::Greater,
            o => o,
        }
    };
    if let Some(pos) = t.seek(&cmp)? {
        let mut name = None;
        t.scan(pos, &mut |k, d| {
            if be32(k, 0)? == CNID_ROOT && be16(k, 4)? == 0 && be16(d, 0)? == 3 {
                let n = (be16(d, 8)? as usize).min(255);
                name = Some(String::from_utf16_lossy(&utf16be(d, 10, n)?));
            }
            Ok(false)
        })?;
        if let Some(n) = name {
            return Ok(n.replace('/', ":"));
        }
    }
    // fallback: the root folder record lives under parent 1
    let mut name = None;
    if t.first_leaf != 0 {
        t.scan((t.first_leaf, 0), &mut |k, d| {
            let (p, n) = parse_catalog_key(k)?;
            if p == 1 && be16(d, 0)? == 1 {
                name = Some(n);
                return Ok(false);
            }
            Ok(p <= 1)
        })?;
    }
    name.map(|n| n.replace('/', ":")).ok_or_else(|| anyhow!("HFS+: Volume-Name nicht gefunden"))
}

/// Extracts every file, folder and symlink of the volume into `sink`.
pub fn extract(dev: Arc<dyn ReadAt>, sink: &mut dyn Sink, progress: ProgressFn) -> Result<Stats> {
    let vol = Volume::open(dev)?;
    let cat = Catalog::load(&vol)?;
    if !cat.children.contains_key(&CNID_ROOT) && cat.entries.is_empty() {
        bail!("HFS+: Katalog ist leer");
    }
    let priv_files = cat.child_named(CNID_ROOT, PRIV_FILES);
    let priv_dirs = cat.child_named(CNID_ROOT, PRIV_DIRS);
    let mut inodes = HashMap::new();
    if let Some(p) = priv_files {
        for &i in cat.children.get(&p).into_iter().flatten() {
            if let (Some(n), Kind::File(_)) = (cat.entries[i].name.strip_prefix("iNode"), &cat.entries[i].kind) {
                if let Ok(n) = n.parse::<u32>() {
                    inodes.insert(n, i);
                }
            }
        }
    }
    let mut dir_inodes = HashMap::new();
    if let Some(p) = priv_dirs {
        for &i in cat.children.get(&p).into_iter().flatten() {
            if let (Some(n), Kind::Folder { id }) = (cat.entries[i].name.strip_prefix("dir_"), &cat.entries[i].kind) {
                if let Ok(n) = n.parse::<u32>() {
                    dir_inodes.insert(n, *id);
                }
            }
        }
    }

    let mut ex = Extractor {
        vol: &vol,
        cat: &cat,
        sink,
        prog: Progress { f: progress, done: 0, total: 0, last: 0 },
        stats: Stats::default(),
        inodes,
        dir_inodes,
        headers: HashMap::new(),
        budget: (cat.entries.len() as u64).saturating_mul(4).saturating_add(1_000_000),
    };
    for w in &cat.warnings {
        ex.stats.warnings.push(w.clone());
    }
    // total = data sizes of all real files (hard links counted once, via their inode)
    let mut total = 0u64;
    for e in &cat.entries {
        if let Kind::File(f) = &e.kind {
            if f.is_file_link() || f.is_dir_link() {
                continue;
            }
            let mut sz = f.data.logical_size;
            if f.owner_flags & UF_COMPRESSED != 0 {
                if let Some(h) = ex.header(f.id) {
                    sz = super::decmpfs::uncompressed_size(&h).unwrap_or(0);
                }
            }
            total = total.saturating_add(sz);
        }
    }
    ex.prog.total = total;
    (ex.prog.f)(0, total);
    let mut path = Vec::new();
    let mut anc = vec![CNID_ROOT];
    ex.walk(CNID_ROOT, &mut path, &mut anc)?;
    (ex.prog.f)(total, total);
    Ok(ex.stats)
}

// ---------------------------------------------------------------- extraction

struct Progress<'p> {
    f: ProgressFn<'p>,
    done: u64,
    total: u64,
    last: u64,
}
impl Progress<'_> {
    fn add(&mut self, n: u64) {
        self.done += n;
        if self.done - self.last >= 1 << 20 {
            self.last = self.done;
            (self.f)(self.done.min(self.total), self.total);
        }
    }
}

/// Sequential reader over a fork.
struct ForkStream<'f> {
    fork: &'f Fork,
    pos: u64,
}
impl Read for ForkStream<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let left = self.fork.size - self.pos;
        let n = (buf.len() as u64).min(left).min(1 << 20) as usize;
        if n == 0 {
            return Ok(0);
        }
        self.fork.read_at(self.pos, &mut buf[..n])?;
        self.pos += n as u64;
        Ok(n)
    }
}

/// Counts bytes for progress and remembers read failures (to tell them apart from sink errors).
struct Counting<'p, 'q, R: Read> {
    inner: R,
    prog: &'q mut Progress<'p>,
    failed: Option<String>,
    bytes: u64,
}
impl<R: Read> Read for Counting<'_, '_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self.inner.read(buf) {
            Ok(n) => {
                self.bytes += n as u64;
                self.prog.add(n as u64);
                Ok(n)
            }
            Err(e) => {
                self.failed = Some(e.to_string());
                Err(e)
            }
        }
    }
}

struct Extractor<'a, 's, 'p> {
    vol: &'a Volume,
    cat: &'a Catalog,
    sink: &'s mut dyn Sink,
    prog: Progress<'p>,
    stats: Stats,
    inodes: HashMap<u32, usize>,
    dir_inodes: HashMap<u32, u32>,
    headers: HashMap<u32, Option<Vec<u8>>>,
    budget: u64,
}

impl<'a> Extractor<'a, '_, '_> {
    fn warn(&mut self, path: &[String], msg: impl std::fmt::Display) {
        let n = self.stats.warnings.len();
        if n < MAX_WARNINGS {
            self.stats.warnings.push(format!("{}: {msg}", path.join("/")));
        } else if n == MAX_WARNINGS {
            self.stats.warnings.push("Weitere Warnungen unterdrückt.".into());
        }
    }

    /// Cached decmpfs xattr of a file id.
    fn header(&mut self, id: u32) -> Option<Vec<u8>> {
        if let Some(h) = self.headers.get(&id) {
            return h.clone();
        }
        let h = match self.vol.xattr(id, super::decmpfs::XATTR_NAME) {
            Ok(h) => h,
            Err(e) => {
                self.warn(&[], format!("Kompressions-Attribut von Datei-ID {id} nicht lesbar: {e:#}"));
                None
            }
        };
        self.headers.insert(id, h.clone());
        h
    }

    fn walk(&mut self, folder: u32, path: &mut Vec<String>, anc: &mut Vec<u32>) -> Result<()> {
        let cat = self.cat;
        if anc.len() > MAX_DEPTH {
            self.warn(path, "Ordner zu tief verschachtelt – übersprungen");
            return Ok(());
        }
        let Some(kids) = cat.children.get(&folder) else { return Ok(()) };
        for &i in kids {
            let e = &cat.entries[i];
            if folder == CNID_ROOT && SKIP_AT_ROOT.contains(&e.name.as_str()) {
                continue;
            }
            let Some(name) = posix_name(&e.name) else {
                self.warn(path, format!("ungültiger Name {:?} übersprungen", e.name));
                continue;
            };
            if self.budget == 0 {
                bail!("HFS+: zu viele Einträge (beschädigter Katalog oder Verzeichnis-Hardlink-Schleife)");
            }
            self.budget -= 1;
            path.push(name);
            let r = self.entry(e, path, anc);
            path.pop();
            r?;
        }
        Ok(())
    }

    fn enter_dir(&mut self, id: u32, path: &mut Vec<String>, anc: &mut Vec<u32>) -> Result<()> {
        if anc.contains(&id) {
            self.warn(path, "Ordner-Zyklus erkannt – übersprungen");
            return Ok(());
        }
        self.sink.dir(path)?;
        self.stats.dirs += 1;
        anc.push(id);
        let r = self.walk(id, path, anc);
        anc.pop();
        r
    }

    fn entry(&mut self, e: &'a Entry, path: &mut Vec<String>, anc: &mut Vec<u32>) -> Result<()> {
        match &e.kind {
            Kind::Folder { id } => self.enter_dir(*id, path, anc),
            Kind::File(f) if f.is_dir_link() => {
                let target = self.dir_inodes.get(&f.special).copied().or_else(|| {
                    let i = *self.cat.by_id.get(&f.special)?;
                    matches!(self.cat.entries[i].kind, Kind::Folder { .. }).then_some(f.special)
                });
                match target {
                    Some(t) => self.enter_dir(t, path, anc),
                    None => {
                        self.warn(path, format!("Ziel des Verzeichnis-Hardlinks (dir_{}) fehlt", f.special));
                        Ok(())
                    }
                }
            }
            Kind::File(f) if f.is_file_link() => {
                let cat = self.cat;
                let target = self.inodes.get(&f.special).copied().or_else(|| cat.by_id.get(&f.special).copied());
                match target.map(|i| &cat.entries[i].kind) {
                    Some(Kind::File(inode)) if !inode.is_file_link() => self.emit_file(path, inode),
                    _ => {
                        self.warn(path, format!("Ziel des Hardlinks (iNode{}) fehlt", f.special));
                        Ok(())
                    }
                }
            }
            Kind::File(f) => self.emit_file(path, f),
        }
    }

    /// Whole (decompressed) contents of a small file, e.g. a symlink target.
    fn small_contents(&mut self, f: &FileRec) -> Result<Vec<u8>> {
        if f.owner_flags & UF_COMPRESSED != 0 {
            if let Some(h) = self.header(f.id) {
                let rsrc = if f.rsrc.logical_size > 0 { Some(self.vol.fork(&f.rsrc, f.id, FORK_RSRC)?) } else { None };
                let v = super::decmpfs::decompress(&h, rsrc.as_ref().map(|r| r as &dyn ReadAt))?;
                if v.len() as u64 > MAX_SYMLINK {
                    bail!("Symlink-Ziel zu lang");
                }
                return Ok(v);
            }
        }
        self.vol.fork(&f.data, f.id, FORK_DATA)?.read_all(MAX_SYMLINK)
    }

    fn emit_file(&mut self, path: &mut Vec<String>, f: &FileRec) -> Result<()> {
        let meta = FileMeta { mtime: f.mtime, mode: f.mode };
        if f.mode & S_IFMT == S_IFLNK {
            match self.small_contents(f) {
                Ok(v) => {
                    self.prog.add(v.len() as u64);
                    let target = String::from_utf8_lossy(&v).trim_end_matches('\0').to_string();
                    self.sink.symlink(path, &target)?;
                    self.stats.symlinks += 1;
                }
                Err(e) => self.warn(path, format!("Symlink nicht lesbar: {e:#}")),
            }
            return Ok(());
        }

        if f.owner_flags & UF_COMPRESSED != 0 {
            if let Some(h) = self.header(f.id) {
                let rsrc = if f.rsrc.logical_size > 0 {
                    match self.vol.fork(&f.rsrc, f.id, FORK_RSRC) {
                        Ok(r) => Some(r),
                        Err(e) => {
                            self.warn(path, format!("Resource-Fork nicht lesbar: {e:#}"));
                            return Ok(());
                        }
                    }
                } else {
                    None
                };
                let data = match super::decmpfs::decompress(&h, rsrc.as_ref().map(|r| r as &dyn ReadAt)) {
                    Ok(d) => d,
                    Err(e) => {
                        self.warn(path, format!("Entpacken (decmpfs) fehlgeschlagen: {e:#}"));
                        return Ok(());
                    }
                };
                let size = data.len() as u64;
                let mut rd = Counting { inner: std::io::Cursor::new(data), prog: &mut self.prog, failed: None, bytes: 0 };
                self.sink.file(path, size, &mut rd, &meta)?;
                self.stats.files += 1;
                self.stats.bytes += size;
                return Ok(());
            }
        }

        let fork = match self.vol.fork(&f.data, f.id, FORK_DATA) {
            Ok(k) => k,
            Err(e) => {
                self.warn(path, format!("{e:#}"));
                return Ok(());
            }
        };
        let size = fork.size;
        let mut rd = Counting { inner: ForkStream { fork: &fork, pos: 0 }, prog: &mut self.prog, failed: None, bytes: 0 };
        let r = self.sink.file(path, size, &mut rd, &meta);
        let (failed, bytes) = (rd.failed.take(), rd.bytes);
        match (r, failed) {
            (Ok(()), _) => {
                self.stats.files += 1;
                self.stats.bytes += bytes;
            }
            (Err(_), Some(why)) => self.warn(path, format!("Lesefehler, Datei unvollständig: {why}")),
            (Err(e), None) => return Err(e),
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::io::Write;

    struct Mem(Vec<u8>);
    impl ReadAt for Mem {
        fn read_at(&self, off: u64, buf: &mut [u8]) -> std::io::Result<()> {
            let s = self.0.get(off as usize..off as usize + buf.len()).ok_or(std::io::ErrorKind::UnexpectedEof)?;
            buf.copy_from_slice(s);
            Ok(())
        }
        fn size(&self) -> u64 {
            self.0.len() as u64
        }
    }

    #[derive(Debug, PartialEq)]
    enum Item {
        Dir,
        File(Vec<u8>, u16),
        Link(String),
    }
    #[derive(Default)]
    struct Collect(BTreeMap<String, Item>);
    impl Sink for Collect {
        fn dir(&mut self, p: &[String]) -> Result<()> {
            assert!(!p.is_empty());
            self.0.insert(p.join("/"), Item::Dir);
            Ok(())
        }
        fn file(&mut self, p: &[String], size: u64, data: &mut dyn Read, meta: &FileMeta) -> Result<()> {
            let mut v = Vec::new();
            data.read_to_end(&mut v)?;
            assert_eq!(v.len() as u64, size);
            self.0.insert(p.join("/"), Item::File(v, meta.mode));
            Ok(())
        }
        fn symlink(&mut self, p: &[String], t: &str) -> Result<()> {
            self.0.insert(p.join("/"), Item::Link(t.into()));
            Ok(())
        }
    }

    const BS: usize = 512;

    struct Img {
        buf: Vec<u8>,
    }
    impl Img {
        fn alloc(&mut self, data: &[u8]) -> (u32, u32) {
            let n = data.len().div_ceil(BS).max(1);
            let start = self.buf.len() / BS;
            self.buf.extend_from_slice(data);
            self.buf.resize((start + n) * BS, 0);
            (start as u32, n as u32)
        }
    }

    fn fork_data(size: u64, ex: &[(u32, u32)], total: u32) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&size.to_be_bytes());
        v.extend_from_slice(&0u32.to_be_bytes());
        v.extend_from_slice(&total.to_be_bytes());
        for i in 0..8 {
            let (s, c) = ex.get(i).copied().unwrap_or((0, 0));
            v.extend_from_slice(&s.to_be_bytes());
            v.extend_from_slice(&c.to_be_bytes());
        }
        v
    }

    fn u16s(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn node(kind: i8, height: u8, flink: u32, blink: u32, recs: &[Vec<u8>], ns: usize) -> Vec<u8> {
        let mut n = vec![0u8; ns];
        n[0..4].copy_from_slice(&flink.to_be_bytes());
        n[4..8].copy_from_slice(&blink.to_be_bytes());
        n[8] = kind as u8;
        n[9] = height;
        n[10..12].copy_from_slice(&(recs.len() as u16).to_be_bytes());
        let mut off = 14;
        for (i, r) in recs.iter().enumerate() {
            n[off..off + r.len()].copy_from_slice(r);
            n[ns - 2 * (i + 1)..ns - 2 * i].copy_from_slice(&(off as u16).to_be_bytes());
            off += r.len();
        }
        let i = recs.len();
        n[ns - 2 * (i + 1)..ns - 2 * i].copy_from_slice(&(off as u16).to_be_bytes());
        n
    }

    /// recs: sorted (key without length, data)
    fn btree(recs: &[(Vec<u8>, Vec<u8>)], ns: usize, max_key: u16, var_idx: bool) -> Vec<u8> {
        let mut leaves: Vec<Vec<Vec<u8>>> = vec![vec![]];
        let mut used = 14 + 2;
        for (k, d) in recs {
            let mut r = (k.len() as u16).to_be_bytes().to_vec();
            r.extend_from_slice(k);
            r.extend_from_slice(d);
            if used + r.len() + 2 > ns {
                leaves.push(vec![]);
                used = 14 + 2;
            }
            used += r.len() + 2;
            leaves.last_mut().unwrap().push(r);
        }
        let nl = leaves.len() as u32;
        let mut out = Vec::new();
        let (root, depth) = if recs.is_empty() { (0, 0) } else if nl == 1 { (1, 1) } else { (nl + 1, 2) };
        let total = if nl > 1 { nl + 2 } else { nl + 1 };
        let mut h = vec![0u8; 106];
        h[0..2].copy_from_slice(&(depth as u16).to_be_bytes());
        h[2..6].copy_from_slice(&(root as u32).to_be_bytes());
        h[6..10].copy_from_slice(&(recs.len() as u32).to_be_bytes());
        h[10..14].copy_from_slice(&(if recs.is_empty() { 0u32 } else { 1 }).to_be_bytes());
        h[14..18].copy_from_slice(&nl.to_be_bytes());
        h[18..20].copy_from_slice(&(ns as u16).to_be_bytes());
        h[20..22].copy_from_slice(&max_key.to_be_bytes());
        h[22..26].copy_from_slice(&total.to_be_bytes());
        h[38..42].copy_from_slice(&(2u32 | if var_idx { 4 } else { 0 }).to_be_bytes());
        out.extend(node(1, 0, 0, 0, &[h, vec![0; 128], vec![0; 8]], ns));
        for (i, l) in leaves.iter().enumerate() {
            let i = i as u32 + 1;
            let fl = if i < nl { i + 1 } else { 0 };
            out.extend(node(-1, 1, fl, i - 1, l, ns));
        }
        if nl > 1 {
            let mut idx = Vec::new();
            for (i, l) in leaves.iter().enumerate() {
                let kl = u16::from_be_bytes([l[0][0], l[0][1]]) as usize;
                let mut key = l[0][2..2 + kl].to_vec();
                let mut klen = kl as u16;
                if !var_idx {
                    key.resize(max_key as usize, 0);
                    klen = max_key;
                }
                let mut r = klen.to_be_bytes().to_vec();
                r.extend(key);
                r.extend((i as u32 + 1).to_be_bytes());
                idx.push(r);
            }
            out.extend(node(0, 2, 0, 0, &idx, ns));
        }
        out
    }

    fn cat_key(parent: u32, name: &str) -> Vec<u8> {
        let u = u16s(name);
        let mut k = parent.to_be_bytes().to_vec();
        k.extend((u.len() as u16).to_be_bytes());
        for c in u {
            k.extend(c.to_be_bytes());
        }
        k
    }
    fn folder_rec(id: u32) -> Vec<u8> {
        let mut d = vec![0u8; 88];
        d[0..2].copy_from_slice(&1u16.to_be_bytes());
        d[8..12].copy_from_slice(&id.to_be_bytes());
        d[42..44].copy_from_slice(&0o040755u16.to_be_bytes());
        d
    }
    struct F<'x> {
        id: u32,
        mode: u16,
        flags: u8,
        special: u32,
        ft: &'x [u8; 4],
        cr: &'x [u8; 4],
        data: Vec<u8>,
        rsrc: Vec<u8>,
    }
    fn file_rec(f: F) -> Vec<u8> {
        let mut d = vec![0u8; 248];
        d[0..2].copy_from_slice(&2u16.to_be_bytes());
        d[8..12].copy_from_slice(&f.id.to_be_bytes());
        d[16..20].copy_from_slice(&(HFS_EPOCH_TO_UNIX as u32 + 1_000_000_000).to_be_bytes());
        d[41] = f.flags;
        d[42..44].copy_from_slice(&f.mode.to_be_bytes());
        d[44..48].copy_from_slice(&f.special.to_be_bytes());
        d[48..52].copy_from_slice(f.ft);
        d[52..56].copy_from_slice(f.cr);
        d[88..168].copy_from_slice(&f.data);
        d[168..248].copy_from_slice(&f.rsrc);
        d
    }
    fn thread(kind: u16, parent: u32, name: &str) -> Vec<u8> {
        let mut d = kind.to_be_bytes().to_vec();
        d.extend([0, 0]);
        d.extend(cat_key(parent, name));
        d
    }
    fn attr_key(fid: u32, sb: u32, name: &str) -> Vec<u8> {
        let u = u16s(name);
        let mut k = vec![0, 0];
        k.extend(fid.to_be_bytes());
        k.extend(sb.to_be_bytes());
        k.extend((u.len() as u16).to_be_bytes());
        for c in u {
            k.extend(c.to_be_bytes());
        }
        k
    }
    fn decmpfs3(data: &[u8]) -> Vec<u8> {
        let mut h = b"fpmc".to_vec();
        h.extend(3u32.to_le_bytes());
        h.extend((data.len() as u64).to_le_bytes());
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(data).unwrap();
        h.extend(z.finish().unwrap());
        h
    }
    fn none() -> Vec<u8> {
        fork_data(0, &[], 0)
    }
    fn reg(id: u32, img: &mut Img, data: &[u8]) -> Vec<u8> {
        let (s, c) = img.alloc(data);
        file_rec(F { id, mode: 0o100644, flags: 0, special: 0, ft: b"\0\0\0\0", cr: b"\0\0\0\0", data: fork_data(data.len() as u64, &[(s, c)], c), rsrc: none() })
    }
    fn special(id: u32, ft: &[u8; 4], cr: &[u8; 4], sp: u32) -> Vec<u8> {
        file_rec(F { id, mode: 0o100444, flags: 0, special: sp, ft, cr, data: none(), rsrc: none() })
    }
    pub(super) fn big_data() -> Vec<u8> {
        (0..5000u32).map(|i| (i * 7 % 251) as u8).collect()
    }
    pub(super) fn noise(n: usize) -> Vec<u8> {
        let mut x = 0x1234_5678u32;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                x as u8
            })
            .collect()
    }

    /// Builds a small HFS+ image exercising most features.
    fn build() -> Vec<u8> {
        let mut img = Img { buf: vec![0u8; 4 * BS] }; // blocks 0..3: boot + header
        let mut cat: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
        let add = |cat: &mut Vec<(Vec<u8>, Vec<u8>)>, parent: u32, name: &str, rec: Vec<u8>| {
            let id = u32::from_be_bytes(rec[8..12].try_into().unwrap());
            let folder = rec[1] == 1;
            cat.push((cat_key(parent, name), rec));
            cat.push((cat_key(id, ""), thread(if folder { 3 } else { 4 }, parent, name)));
        };
        cat.push((cat_key(1, "TestVol"), folder_rec(2)));
        cat.push((cat_key(2, ""), thread(3, 1, "TestVol")));
        add(&mut cat, 2, "Apps", folder_rec(16));
        add(&mut cat, 16, "hello.txt", reg(17, &mut img, b"Hello World\n"));
        let (s, c) = img.alloc(b"hello.txt");
        add(&mut cat, 16, "link", file_rec(F { id: 18, mode: 0o120755, flags: 0, special: 0, ft: b"slnk", cr: b"rhap", data: fork_data(9, &[(s, c)], c), rsrc: none() }));
        // fragmented big.bin: 10 blocks, each block separated by a gap; 8 inline + 2 in overflow
        let big = big_data();
        let mut ex = Vec::new();
        for ch in big.chunks(BS) {
            ex.push(img.alloc(ch));
            img.alloc(&[0xEE; 1]); // gap
        }
        add(&mut cat, 2, "big.bin", file_rec(F { id: 19, mode: 0o100600, flags: 0, special: 0, ft: b"\0\0\0\0", cr: b"\0\0\0\0", data: fork_data(5000, &ex[..8], 10), rsrc: none() }));
        add(&mut cat, 2, PRIV_FILES, folder_rec(20));
        add(&mut cat, 20, "iNode21", reg(21, &mut img, b"linked data"));
        add(&mut cat, 2, "hl1", special(22, b"hlnk", b"hfs+", 21));
        add(&mut cat, 16, "hl2", special(23, b"hlnk", b"hfs+", 21));
        add(&mut cat, 2, "comp.txt", file_rec(F { id: 24, mode: 0o100644, flags: UF_COMPRESSED, special: 0, ft: b"\0\0\0\0", cr: b"\0\0\0\0", data: none(), rsrc: none() }));
        add(&mut cat, 2, PRIV_DIRS, folder_rec(25));
        add(&mut cat, 25, "dir_26", folder_rec(26));
        add(&mut cat, 26, "inner.txt", reg(27, &mut img, b"inner"));
        add(&mut cat, 26, "loop", special(28, b"fdrp", b"MACS", 26));
        add(&mut cat, 2, "dl", special(29, b"fdrp", b"MACS", 26));
        add(&mut cat, 2, ".fseventsd", folder_rec(30));
        add(&mut cat, 30, "x", reg(31, &mut img, b"x"));
        add(&mut cat, 2, "a/b.txt", reg(32, &mut img, b"slash"));
        add(&mut cat, 2, "comp2.bin", file_rec(F { id: 34, mode: 0o100644, flags: UF_COMPRESSED, special: 0, ft: b"\0\0\0\0", cr: b"\0\0\0\0", data: none(), rsrc: none() }));
        add(&mut cat, 2, ".journal", reg(35, &mut img, b"j"));
        for i in 0..20 {
            add(&mut cat, 16, &format!("filler{i:02}"), reg(100 + i, &mut img, format!("f{i}").as_bytes()));
        }
        cat.sort_by(|a, b| {
            let pa = u32::from_be_bytes(a.0[0..4].try_into().unwrap());
            let pb = u32::from_be_bytes(b.0[0..4].try_into().unwrap());
            pa.cmp(&pb).then(a.0[6..].cmp(&b.0[6..]))
        });

        // extents overflow: big.bin data fork blocks 8..10
        let mut ek = vec![FORK_DATA, 0];
        ek.extend(19u32.to_be_bytes());
        ek.extend(8u32.to_be_bytes());
        let mut ed = Vec::new();
        for i in 0..8 {
            let (s, c) = ex.get(8 + i).copied().unwrap_or((0, 0));
            ed.extend(s.to_be_bytes());
            ed.extend(c.to_be_bytes());
        }
        let ext_tree = btree(&[(ek, ed)], 512, 10, false);

        // attributes
        let mut attrs: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
        let inline = |payload: &[u8]| {
            let mut d = 0x10u32.to_be_bytes().to_vec();
            d.extend([0; 8]);
            d.extend((payload.len() as u32).to_be_bytes());
            d.extend(payload);
            if d.len() % 2 == 1 {
                d.push(0);
            }
            d
        };
        attrs.push((attr_key(17, 0, "com.apple.quarantine"), inline(b"0081;x")));
        attrs.push((attr_key(24, 0, "com.apple.FinderInfo"), inline(&[0; 32])));
        attrs.push((attr_key(24, 0, "com.apple.decmpfs"), inline(&decmpfs3(&b"compressed ".repeat(100)))));
        // comp2: large attribute in a fork, fragmented across a 0x30 extents record
        let payload = decmpfs3(&noise(2000));
        assert!(payload.len() > 4 * BS / 2);
        let half = 2 * BS;
        let a1 = img.alloc(&payload[..half]);
        img.alloc(&[0xEE]);
        let a2 = img.alloc(&payload[half..]);
        let mut fdrec = 0x20u32.to_be_bytes().to_vec();
        fdrec.extend([0; 4]);
        fdrec.extend(fork_data(payload.len() as u64, &[a1], a1.1 + a2.1));
        attrs.push((attr_key(34, 0, "com.apple.decmpfs"), fdrec));
        let mut x30 = 0x30u32.to_be_bytes().to_vec();
        x30.extend([0; 4]);
        x30.extend(&fork_data(0, &[a2], 0)[16..80]);
        attrs.push((attr_key(34, a1.1, "com.apple.decmpfs"), x30));
        for i in 0..15 {
            attrs.push((attr_key(100 + i, 0, "com.example.pad"), inline(&[i as u8; 40])));
        }
        attrs.sort_by(|a, b| a.0[2..6].cmp(&b.0[2..6]).then(a.0[12..].cmp(&b.0[12..])).then(a.0[6..10].cmp(&b.0[6..10])));
        let att_tree = btree(&attrs, 512, 266, true);

        let cat_tree = btree(&cat, 1024, 516, true);
        // catalog split in two fragments, the second one via extents overflow? keep it contiguous
        let (cs, cc) = img.alloc(&cat_tree);
        let (es, ec) = img.alloc(&ext_tree);
        let (as_, ac) = img.alloc(&att_tree);
        let total_blocks = img.buf.len() / BS + 2;
        img.buf.resize(total_blocks * BS, 0);
        let mut vh = vec![0u8; 512];
        vh[0..2].copy_from_slice(b"H+");
        vh[2..4].copy_from_slice(&4u16.to_be_bytes());
        vh[40..44].copy_from_slice(&(BS as u32).to_be_bytes());
        vh[44..48].copy_from_slice(&(total_blocks as u32).to_be_bytes());
        vh[192..272].copy_from_slice(&fork_data(ext_tree.len() as u64, &[(es, ec)], ec));
        vh[272..352].copy_from_slice(&fork_data(cat_tree.len() as u64, &[(cs, cc)], cc));
        vh[352..432].copy_from_slice(&fork_data(att_tree.len() as u64, &[(as_, ac)], ac));
        img.buf[1024..1536].copy_from_slice(&vh);
        img.buf
    }

    fn run(img: Vec<u8>) -> Result<(Collect, Stats)> {
        let mut c = Collect::default();
        let s = extract(Arc::new(Mem(img)), &mut c, &|_, _| {})?;
        Ok((c, s))
    }

    #[test]
    fn extracts_everything() {
        let (c, s) = run(build()).unwrap();
        let m = &c.0;
        let file = |p: &str| match m.get(p) {
            Some(Item::File(v, _)) => v.clone(),
            other => panic!("{p}: {other:?}"),
        };
        assert_eq!(m.get("Apps"), Some(&Item::Dir));
        assert_eq!(file("Apps/hello.txt"), b"Hello World\n");
        assert_eq!(m.get("Apps/link"), Some(&Item::Link("hello.txt".into())));
        assert_eq!(file("big.bin"), big_data());
        assert_eq!(file("hl1"), b"linked data");
        assert_eq!(file("Apps/hl2"), b"linked data");
        assert_eq!(file("comp.txt"), b"compressed ".repeat(100));
        assert_eq!(file("comp2.bin"), noise(2000));
        assert_eq!(m.get("dl"), Some(&Item::Dir));
        assert_eq!(file("dl/inner.txt"), b"inner");
        assert!(!m.contains_key("dl/loop"));
        assert_eq!(file("a:b.txt"), b"slash");
        assert_eq!(file("Apps/filler07"), b"f7");
        assert!(matches!(m.get("big.bin"), Some(Item::File(_, 0o100600))));
        assert!(m.keys().all(|k| !k.contains("Private") && !k.contains(".fseventsd") && !k.contains("journal")), "{:?}", m.keys());
        assert_eq!(s.symlinks, 1);
        assert_eq!(s.dirs, 2);
        assert_eq!(s.files, 28);
        assert!(s.warnings.iter().any(|w| w.contains("dl/loop")), "{:?}", s.warnings);
        assert_eq!(s.warnings.len(), 1, "{:?}", s.warnings);
    }

    #[test]
    fn name_and_wrapper() {
        let img = build();
        assert_eq!(volume_name(Arc::new(Mem(img.clone()))).unwrap(), "TestVol");
        // classic HFS wrapper: embedded volume at alloc start 4*512 + 2*1024
        let mut w = vec![0u8; 4 * 512 + 2 * 1024];
        let mut mdb = vec![0u8; 162];
        mdb[0..2].copy_from_slice(b"BD");
        mdb[0x14..0x18].copy_from_slice(&1024u32.to_be_bytes());
        mdb[0x1C..0x1E].copy_from_slice(&4u16.to_be_bytes());
        mdb[0x7C..0x7E].copy_from_slice(b"H+");
        mdb[0x7E..0x80].copy_from_slice(&2u16.to_be_bytes());
        mdb[0x80..0x82].copy_from_slice(&(img.len().div_ceil(1024) as u16).to_be_bytes());
        w[1024..1024 + 162].copy_from_slice(&mdb);
        w.extend(&img);
        let dev: Arc<dyn ReadAt> = Arc::new(Mem(w.clone()));
        assert!(probe(&*dev));
        assert_eq!(volume_name(dev).unwrap(), "TestVol");
        let (c, _) = run(w).unwrap();
        assert!(c.0.contains_key("big.bin"));
    }

    #[test]
    fn corrupt_images_do_not_panic() {
        let img = build();
        assert!(run(vec![0u8; 4096]).is_err());
        assert!(run(img[..3000].to_vec()).is_err());
        let mut x = 0x9E37_79B9u32;
        for _ in 0..3000 {
            let mut m = img.clone();
            for _ in 0..4 {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                let pos = x as usize % m.len();
                m[pos] = (x >> 8) as u8;
            }
            let _ = run(m);
        }
        // truncated at every 1 KiB
        for cut in (0..img.len()).step_by(1024) {
            let _ = run(img[..cut].to_vec());
        }
    }
}
