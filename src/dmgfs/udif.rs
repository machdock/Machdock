//! UDIF container reader ("koly" trailer, blkx/mish block tables, chunk codecs) plus
//! partition-map helpers (GPT, Apple Partition Map) for raw disk images.
//!
//! All decompression is lazy: a partition device decompresses only the chunks a read touches
//! and keeps a small, thread-safe cache of recently used chunks.

use super::{detect_fs, ReadAt, SubDev};
use anyhow::{anyhow, bail, Context, Result};
use std::io::Read;
use std::sync::{Arc, Mutex};

const SECTOR: u64 = 512;
/// Upper bound for one decompressed chunk; protects against absurd sizes in malformed tables.
const MAX_CHUNK_BYTES: u64 = 512 << 20;
/// Upper bound for the compressed size of one chunk.
const MAX_COMPRESSED_BYTES: u64 = 512 << 20;
/// Upper bound for XML plist / resource fork / single blkx blob sizes.
const MAX_META_BYTES: u64 = 256 << 20;
/// Cache limits: number of chunks and total decompressed bytes.
const CACHE_ENTRIES: usize = 16;
const CACHE_BYTES: usize = 64 << 20;

// Chunk types of a mish block table.
const CT_ZERO: u32 = 0x0000_0000;
const CT_RAW: u32 = 0x0000_0001;
const CT_IGNORE: u32 = 0x0000_0002;
const CT_ADC: u32 = 0x8000_0004;
const CT_ZLIB: u32 = 0x8000_0005;
const CT_BZIP2: u32 = 0x8000_0006;
const CT_LZFSE: u32 = 0x8000_0007;
const CT_LZMA: u32 = 0x8000_0008;
const CT_COMMENT: u32 = 0x7fff_fffe;
const CT_END: u32 = 0xffff_ffff;

// ---------------------------------------------------------------------------------------------
// Small byte helpers (all bounds-checked)

fn be16(b: &[u8], o: usize) -> Result<u16> {
    b.get(o..o + 2).map(|s| u16::from_be_bytes([s[0], s[1]])).ok_or_else(|| anyhow!("Daten abgeschnitten (Offset {o})"))
}
fn be32(b: &[u8], o: usize) -> Result<u32> {
    b.get(o..o + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]])).ok_or_else(|| anyhow!("Daten abgeschnitten (Offset {o})"))
}
fn be64(b: &[u8], o: usize) -> Result<u64> {
    b.get(o..o + 8)
        .map(|s| u64::from_be_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
        .ok_or_else(|| anyhow!("Daten abgeschnitten (Offset {o})"))
}
fn le32(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}
fn le64(b: &[u8], o: usize) -> Option<u64> {
    b.get(o..o + 8).map(|s| u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
}

/// Read `len` bytes at `off`, with an explicit range check against the device size.
fn read_vec(dev: &dyn ReadAt, off: u64, len: u64, limit: u64) -> Result<Vec<u8>> {
    if len > limit { bail!("Datenblock zu groß ({len} Bytes)"); }
    let end = off.checked_add(len).ok_or_else(|| anyhow!("ungültiger Offset"))?;
    if end > dev.size() { bail!("Verweis hinter das Dateiende (Offset {off}, Länge {len})"); }
    let mut v = vec![0u8; len as usize];
    dev.read_at(off, &mut v)?;
    Ok(v)
}

// ---------------------------------------------------------------------------------------------
// Detection

/// True if the file ends with a UDIF "koly" trailer.
pub fn is_udif(file: &dyn ReadAt) -> bool {
    let n = file.size();
    if n < 512 { return false; }
    let mut sig = [0u8; 4];
    file.read_at(n - 512, &mut sig).is_ok() && &sig == b"koly"
}

/// True if the image is an encrypted DMG ("encrcdsa" v2 header at the start or "cdsaencr" v1 trailer at the end).
pub fn is_encrypted(file: &dyn ReadAt) -> bool {
    let n = file.size();
    let mut b = [0u8; 8];
    if n >= 8 && file.read_at(0, &mut b).is_ok() && &b == b"encrcdsa" { return true; }
    n >= 8 && file.read_at(n - 8, &mut b).is_ok() && &b == b"cdsaencr"
}

// ---------------------------------------------------------------------------------------------
// koly trailer

#[derive(Debug, Clone)]
struct Koly {
    data_fork_offset: u64,
    data_fork_length: u64,
    rsrc_fork_offset: u64,
    rsrc_fork_length: u64,
    segment_count: u32,
    data_checksum_type: u32,
    data_checksum: u32,
    xml_offset: u64,
    xml_length: u64,
    sector_count: u64,
}

fn parse_koly(b: &[u8]) -> Result<Koly> {
    if b.len() < 512 || &b[..4] != b"koly" { bail!("Keine gültige DMG-Datei (UDIF-Trailer „koly“ fehlt)."); }
    Ok(Koly {
        data_fork_offset: be64(b, 24)?,
        data_fork_length: be64(b, 32)?,
        rsrc_fork_offset: be64(b, 40)?,
        rsrc_fork_length: be64(b, 48)?,
        segment_count: be32(b, 60)?,
        data_checksum_type: be32(b, 80)?,
        data_checksum: be32(b, 88)?,
        xml_offset: be64(b, 216)?,
        xml_length: be64(b, 224)?,
        sector_count: be64(b, 492)?,
    })
}

// ---------------------------------------------------------------------------------------------
// mish block table

#[derive(Debug, Clone, Copy)]
struct Chunk {
    kind: u32,
    /// first sector, relative to the partition start
    sector: u64,
    sectors: u64,
    /// absolute file offset of the (compressed) data
    comp_off: u64,
    comp_len: u64,
}

struct Mish {
    sector_number: u64,
    sector_count: u64,
    chunks: Vec<Chunk>,
}

fn parse_mish(b: &[u8], data_fork_offset: u64, file_size: u64) -> Result<Mish> {
    if b.len() < 204 || &b[..4] != b"mish" { bail!("Ungültige Blocktabelle (Signatur „mish“ fehlt)"); }
    let sector_number = be64(b, 8)?;
    let sector_count = be64(b, 16)?;
    let data_offset = be64(b, 24)?;
    let count = be32(b, 200)? as usize;
    if 204 + count.saturating_mul(40) > b.len() { bail!("Blocktabelle abgeschnitten ({count} Einträge angegeben)"); }
    let base = data_fork_offset.checked_add(data_offset).ok_or_else(|| anyhow!("ungültiger Datenoffset"))?;
    let mut chunks = Vec::with_capacity(count);
    for i in 0..count {
        let o = 204 + i * 40;
        let kind = be32(b, o)?;
        let sector = be64(b, o + 8)?;
        let sectors = be64(b, o + 16)?;
        let comp_off = be64(b, o + 24)?;
        let comp_len = be64(b, o + 32)?;
        match kind {
            CT_END => break,
            CT_COMMENT => continue,
            CT_ZERO | CT_RAW | CT_IGNORE | CT_ADC | CT_ZLIB | CT_BZIP2 | CT_LZFSE | CT_LZMA => {}
            other => bail!("Nicht unterstützter Chunk-Typ 0x{other:08x} in der DMG"),
        }
        if sectors == 0 { continue; }
        let bytes = sectors.checked_mul(SECTOR).ok_or_else(|| anyhow!("ungültige Sektoranzahl"))?;
        if sector.checked_add(sectors).is_none_or(|e| e > sector_count) {
            bail!("Chunk liegt außerhalb der Partition (Sektor {sector}+{sectors} > {sector_count})");
        }
        let abs_off = base.checked_add(comp_off).ok_or_else(|| anyhow!("ungültiger Chunk-Offset"))?;
        if matches!(kind, CT_RAW | CT_ADC | CT_ZLIB | CT_BZIP2 | CT_LZFSE | CT_LZMA) {
            if bytes > MAX_CHUNK_BYTES { bail!("Chunk zu groß ({bytes} Bytes)"); }
            if comp_len > MAX_COMPRESSED_BYTES { bail!("Komprimierter Chunk zu groß ({comp_len} Bytes)"); }
            if abs_off.checked_add(comp_len).is_none_or(|e| e > file_size) {
                bail!("Die DMG ist unvollständig oder beschädigt (Chunk-Daten hinter dem Dateiende).");
            }
        }
        chunks.push(Chunk { kind, sector, sectors, comp_off: abs_off, comp_len });
    }
    chunks.sort_by_key(|c| c.sector);
    for w in chunks.windows(2) {
        if w[0].sector + w[0].sectors > w[1].sector { bail!("Überlappende Chunks in der Blocktabelle"); }
    }
    Ok(Mish { sector_number, sector_count, chunks })
}

// ---------------------------------------------------------------------------------------------
// Classic Mac resource fork (old images without XML plist): extract all 'blkx' resources.

fn parse_rsrc_blkx(r: &[u8]) -> Result<Vec<(String, i32, Vec<u8>)>> {
    let data_off = be32(r, 0)? as usize;
    let map_off = be32(r, 4)? as usize;
    let type_list = map_off + be16(r, map_off + 24)? as usize;
    let name_list = map_off + be16(r, map_off + 26)? as usize;
    let ntypes = be16(r, type_list)?.wrapping_add(1) as usize;
    let mut out = Vec::new();
    for t in 0..ntypes {
        let e = type_list + 2 + t * 8;
        let ty = r.get(e..e + 4).ok_or_else(|| anyhow!("Ressourcen-Typliste abgeschnitten"))?;
        if ty != b"blkx" { continue; }
        let nrefs = be16(r, e + 4)? as usize + 1;
        let refs = type_list + be16(r, e + 6)? as usize;
        for k in 0..nrefs {
            let re = refs + k * 12;
            let id = be16(r, re)? as i16 as i32;
            let name_rel = be16(r, re + 2)?;
            let doff = (be32(r, re + 4)? & 0x00ff_ffff) as usize;
            let p = data_off + doff;
            let len = be32(r, p)? as usize;
            let blob = r.get(p + 4..p + 4 + len).ok_or_else(|| anyhow!("Ressourcendaten abgeschnitten"))?.to_vec();
            let name = if name_rel == 0xffff {
                String::new()
            } else {
                let np = name_list + name_rel as usize;
                let nl = *r.get(np).ok_or_else(|| anyhow!("Ressourcenname abgeschnitten"))? as usize;
                let raw = r.get(np + 1..np + 1 + nl).ok_or_else(|| anyhow!("Ressourcenname abgeschnitten"))?;
                // Mac Roman; ASCII subset is good enough for partition names.
                raw.iter().map(|&c| if c.is_ascii() { c as char } else { '?' }).collect()
            };
            out.push((name, id, blob));
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Public types

#[derive(Debug, Clone)]
pub struct Partition {
    pub index: usize,
    pub name: String,
    pub start_sector: u64,
    pub sectors: u64,
}

struct PartData {
    start_sector: u64,
    sectors: u64,
    chunks: Vec<Chunk>,
}

#[derive(Default)]
struct Cache {
    /// most recently used at the end
    entries: Vec<(u64, Arc<Vec<u8>>)>,
    bytes: usize,
}

struct Shared {
    file: Arc<dyn ReadAt>,
    parts: Vec<PartData>,
    cache: Mutex<Cache>,
}

pub struct Udif {
    shared: Arc<Shared>,
    partitions: Vec<Partition>,
    koly: Koly,
    total_sectors: u64,
}

impl Udif {
    /// Parse the UDIF trailer and all block tables. Nothing is decompressed yet.
    pub fn open(file: Arc<dyn ReadAt>) -> Result<Udif> {
        if is_encrypted(&*file) {
            bail!("Diese DMG ist verschlüsselt (passwortgeschützt) und kann nicht geöffnet werden. Bitte entschlüsselt erneut speichern.");
        }
        let size = file.size();
        if size < 512 { bail!("Keine gültige DMG-Datei (Datei zu klein)."); }
        let mut tail = [0u8; 512];
        file.read_at(size - 512, &mut tail)?;
        if &tail[..4] != b"koly" {
            bail!("Keine gültige DMG-Datei (UDIF-Trailer „koly“ fehlt; evtl. ein unkomprimiertes Roh-Image).");
        }
        let koly = parse_koly(&tail)?;
        if koly.segment_count > 1 {
            bail!("Mehrteilige (segmentierte) DMGs werden nicht unterstützt.");
        }

        // (name, raw mish blob) per blkx entry
        let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
        if koly.xml_offset != 0 && koly.xml_length != 0 {
            let xml = read_vec(&*file, koly.xml_offset, koly.xml_length, MAX_META_BYTES)
                .context("Die DMG ist beschädigt (XML-Plist nicht lesbar)")?;
            let v = plist::Value::from_reader_xml(std::io::Cursor::new(&xml))
                .context("Die DMG ist beschädigt (XML-Plist ungültig)")?;
            let blkx = v
                .as_dictionary()
                .and_then(|d| d.get("resource-fork"))
                .and_then(|r| r.as_dictionary())
                .and_then(|r| r.get("blkx"))
                .and_then(|b| b.as_array())
                .ok_or_else(|| anyhow!("Die DMG ist beschädigt (keine Blocktabellen „blkx“ in der Plist)."))?;
            for e in blkx {
                let Some(d) = e.as_dictionary() else { continue };
                let Some(data) = d.get("Data").and_then(|x| x.as_data()) else { continue };
                let name = d
                    .get("CFName")
                    .and_then(|x| x.as_string())
                    .or_else(|| d.get("Name").and_then(|x| x.as_string()))
                    .unwrap_or("")
                    .to_string();
                entries.push((name, data.to_vec()));
            }
        } else if koly.rsrc_fork_length != 0 {
            let r = read_vec(&*file, koly.rsrc_fork_offset, koly.rsrc_fork_length, MAX_META_BYTES)
                .context("Die DMG ist beschädigt (Resource-Fork nicht lesbar)")?;
            let mut res = parse_rsrc_blkx(&r).context("Die DMG ist beschädigt (Resource-Fork ungültig)")?;
            res.sort_by_key(|(_, id, _)| *id);
            entries = res.into_iter().map(|(n, _, b)| (n, b)).collect();
        } else {
            bail!("Die DMG enthält keine Blocktabellen (weder XML-Plist noch Resource-Fork).");
        }

        let mut parts = Vec::new();
        let mut partitions = Vec::new();
        for (name, blob) in entries {
            let m = parse_mish(&blob, koly.data_fork_offset, size)
                .with_context(|| format!("Die DMG ist beschädigt (Blocktabelle „{name}“)"))?;
            if m.sector_count == 0 { continue; }
            if m.sector_number.checked_add(m.sector_count).and_then(|e| e.checked_mul(SECTOR)).is_none() {
                bail!("Die DMG ist beschädigt (ungültige Partitionsgröße).");
            }
            partitions.push(Partition { index: parts.len(), name, start_sector: m.sector_number, sectors: m.sector_count });
            parts.push(PartData { start_sector: m.sector_number, sectors: m.sector_count, chunks: m.chunks });
        }
        if parts.is_empty() { bail!("Die DMG enthält keine Partitionen."); }
        let end = parts.iter().map(|p| p.start_sector + p.sectors).max().unwrap_or(0);
        // the disk is at least as large as its partitions; a larger koly sector count adds trailing zeros
        let total_sectors = if koly.sector_count.checked_mul(SECTOR).is_some() { end.max(koly.sector_count) } else { end };
        Ok(Udif {
            shared: Arc::new(Shared { file, parts, cache: Mutex::new(Cache::default()) }),
            partitions,
            koly,
            total_sectors,
        })
    }

    pub fn partitions(&self) -> &[Partition] { &self.partitions }

    /// Random-access device of one decompressed partition. Panics never; an invalid index yields an empty device.
    pub fn partition_dev(&self, index: usize) -> Arc<dyn ReadAt> {
        if index >= self.shared.parts.len() {
            return Arc::new(SubDev { inner: Arc::new(PartDev { shared: self.shared.clone(), part: 0 }), off: 0, len: 0 });
        }
        Arc::new(PartDev { shared: self.shared.clone(), part: index })
    }

    /// All partitions concatenated by sector number (gaps read as zeros).
    pub fn whole_disk(&self) -> Arc<dyn ReadAt> {
        let mut order: Vec<usize> = (0..self.shared.parts.len()).collect();
        order.sort_by_key(|&i| self.shared.parts[i].start_sector);
        Arc::new(DiskDev { shared: self.shared.clone(), order, size: self.total_sectors * SECTOR })
    }

    /// Filesystems found in this image: partitions whose content is HFS+/APFS; if none, the
    /// partition maps of the whole disk are searched (GPT / APM).
    pub fn fs_volumes(&self) -> Vec<(String, Arc<dyn ReadAt>)> {
        let mut v = Vec::new();
        for p in &self.partitions {
            let dev = self.partition_dev(p.index);
            if detect_fs(&*dev).is_some() { v.push((p.name.clone(), dev)); }
        }
        if v.is_empty() { v = find_fs_partitions(self.whole_disk()); }
        v
    }

    /// Decompress a whole partition into `path` using all CPU cores and return it as a device.
    /// Much faster than lazy access for full extraction (chunks are independent).
    /// `progress(done_bytes, total_bytes)` is called on the calling thread.
    pub fn unpack_partition(&self, index: usize, path: &std::path::Path, progress: &dyn Fn(u64, u64)) -> Result<Arc<dyn ReadAt>> {
        use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
        let part = self.shared.parts.get(index).ok_or_else(|| anyhow!("Partition {index} existiert nicht"))?;
        let total = part.sectors * SECTOR;
        let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(path)
            .with_context(|| format!("Temporäre Datei {} konnte nicht angelegt werden", path.display()))?;
        file.set_len(total)?; // zero-filled: zero/ignore chunks need no writes
        let next = AtomicUsize::new(0);
        let done = AtomicU64::new(0);
        let failed = AtomicBool::new(false);
        let first_err: Mutex<Option<anyhow::Error>> = Mutex::new(None);
        let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(16);
        let active = AtomicUsize::new(workers);
        std::thread::scope(|sc| {
            for _ in 0..workers {
                sc.spawn(|| { let _g = ActiveGuard(&active); loop {
                    if failed.load(Ordering::Relaxed) { break; }
                    let j = next.fetch_add(1, Ordering::Relaxed);
                    let Some(c) = part.chunks.get(j).copied() else { break };
                    let res: Result<()> = (|| {
                        let start = c.sector * SECTOR;
                        let len = c.sectors * SECTOR;
                        if start + len > total { bail!("Chunk außerhalb der Partition"); }
                        match c.kind {
                            CT_ZERO | CT_IGNORE => {}
                            CT_RAW => {
                                let n = c.comp_len.min(len);
                                let data = read_vec(&*self.shared.file, c.comp_off, n, MAX_COMPRESSED_BYTES)?;
                                write_all_at(&file, &data, start)?;
                            }
                            _ => {
                                let input = read_vec(&*self.shared.file, c.comp_off, c.comp_len, MAX_COMPRESSED_BYTES)?;
                                let data = decompress_chunk(c.kind, &input, len as usize)?;
                                write_all_at(&file, &data, start)?;
                            }
                        }
                        done.fetch_add(len, Ordering::Relaxed);
                        Ok(())
                    })();
                    if let Err(e) = res {
                        failed.store(true, Ordering::Relaxed);
                        let mut g = first_err.lock().unwrap_or_else(|e| e.into_inner());
                        if g.is_none() { *g = Some(e); }
                        break;
                    }
                } });
            }
            while active.load(Ordering::Relaxed) > 0 {
                progress(done.load(Ordering::Relaxed).min(total), total);
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        });
        if let Some(e) = first_err.into_inner().unwrap_or_else(|e| e.into_inner()) { return Err(e); }
        drop(file);
        Ok(Arc::new(super::FileDev::open(path)?))
    }

    /// Verify the data-fork CRC32 from the koly trailer. `Ok(None)` if the image carries no CRC32.
    pub fn verify_data_crc(&self, progress: &dyn Fn(u64, u64)) -> Result<Option<bool>> {
        // checksum type 2 = CRC32
        if self.koly.data_checksum_type != 2 { return Ok(None); }
        let file = &self.shared.file;
        let (off, len) = (self.koly.data_fork_offset, self.koly.data_fork_length);
        if off.checked_add(len).is_none_or(|e| e > file.size()) { bail!("Die DMG ist unvollständig (Datenbereich hinter dem Dateiende)."); }
        let mut h = crc32fast::Hasher::new();
        let mut buf = vec![0u8; 4 << 20];
        let mut done = 0u64;
        while done < len {
            let n = (len - done).min(buf.len() as u64) as usize;
            file.read_at(off + done, &mut buf[..n])?;
            h.update(&buf[..n]);
            done += n as u64;
            progress(done, len);
        }
        Ok(Some(h.finalize() == self.koly.data_checksum))
    }
}

// ---------------------------------------------------------------------------------------------
// Devices

struct PartDev {
    shared: Arc<Shared>,
    part: usize,
}

impl ReadAt for PartDev {
    fn read_at(&self, off: u64, buf: &mut [u8]) -> std::io::Result<()> {
        let p = &self.shared.parts[self.part];
        let size = p.sectors * SECTOR;
        if off.checked_add(buf.len() as u64).is_none_or(|e| e > size) {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "read past end of partition"));
        }
        self.shared.read_part(self.part, off, buf).map_err(std::io::Error::other)
    }
    fn size(&self) -> u64 { self.shared.parts[self.part].sectors * SECTOR }
}

struct DiskDev {
    shared: Arc<Shared>,
    /// partition indices sorted by start sector
    order: Vec<usize>,
    size: u64,
}

impl ReadAt for DiskDev {
    fn read_at(&self, mut off: u64, mut buf: &mut [u8]) -> std::io::Result<()> {
        if off.checked_add(buf.len() as u64).is_none_or(|e| e > self.size) {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "read past end of disk"));
        }
        let parts = &self.shared.parts;
        while !buf.is_empty() {
            // last partition starting at or before `off`
            let k = self.order.partition_point(|&i| parts[i].start_sector * SECTOR <= off);
            let hit = k.checked_sub(1).map(|k| self.order[k]).filter(|&i| {
                let p = &parts[i];
                off < (p.start_sector + p.sectors) * SECTOR
            });
            let n = match hit {
                Some(i) => {
                    let p = &parts[i];
                    let rel = off - p.start_sector * SECTOR;
                    let n = (buf.len() as u64).min(p.sectors * SECTOR - rel) as usize;
                    self.shared.read_part(i, rel, &mut buf[..n]).map_err(std::io::Error::other)?;
                    n
                }
                None => {
                    let next = self.order.get(k).map(|&i| parts[i].start_sector * SECTOR).unwrap_or(self.size);
                    let n = (buf.len() as u64).min(next.saturating_sub(off).max(1)) as usize;
                    buf[..n].fill(0);
                    n
                }
            };
            off += n as u64;
            buf = &mut buf[n..];
        }
        Ok(())
    }
    fn size(&self) -> u64 { self.size }
}

impl Shared {
    /// Read from partition `part` at byte offset `off` (caller has range-checked).
    fn read_part(&self, part: usize, mut off: u64, mut buf: &mut [u8]) -> Result<()> {
        let chunks = &self.parts[part].chunks;
        while !buf.is_empty() {
            let sector = off / SECTOR;
            let k = chunks.partition_point(|c| c.sector <= sector);
            let hit = k.checked_sub(1).filter(|&j| sector < chunks[j].sector + chunks[j].sectors);
            let n = match hit {
                None => {
                    // gap not described by any chunk: zeros up to the next chunk
                    let next = chunks.get(k).map(|c| c.sector * SECTOR).unwrap_or(u64::MAX);
                    let n = (buf.len() as u64).min(next - off) as usize;
                    buf[..n].fill(0);
                    n
                }
                Some(j) => {
                    let c = chunks[j];
                    let start = c.sector * SECTOR;
                    let rel = off - start;
                    let n = (buf.len() as u64).min(c.sectors * SECTOR - rel) as usize;
                    let dst = &mut buf[..n];
                    match c.kind {
                        CT_ZERO | CT_IGNORE => dst.fill(0),
                        CT_RAW => {
                            // raw data is read straight from the file; a short raw chunk is zero-padded
                            let avail = c.comp_len.saturating_sub(rel).min(n as u64) as usize;
                            self.file.read_at(c.comp_off + rel, &mut dst[..avail])?;
                            dst[avail..].fill(0);
                        }
                        _ => {
                            let data = self.chunk_data(part, j, &c)?;
                            dst.copy_from_slice(&data[rel as usize..rel as usize + n]);
                        }
                    }
                    n
                }
            };
            off += n as u64;
            buf = &mut buf[n..];
        }
        Ok(())
    }

    /// Decompressed bytes of a compressed chunk, via the LRU cache.
    fn chunk_data(&self, part: usize, idx: usize, c: &Chunk) -> Result<Arc<Vec<u8>>> {
        let key = ((part as u64) << 40) | idx as u64;
        {
            let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(pos) = cache.entries.iter().position(|(k, _)| *k == key) {
                let e = cache.entries.remove(pos);
                let d = e.1.clone();
                cache.entries.push(e);
                return Ok(d);
            }
        }
        // Decompress outside the lock so other threads can proceed.
        let input = read_vec(&*self.file, c.comp_off, c.comp_len, MAX_COMPRESSED_BYTES)?;
        let out_len = (c.sectors * SECTOR) as usize;
        let data = Arc::new(decompress_chunk(c.kind, &input, out_len)?);
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if !cache.entries.iter().any(|(k, _)| *k == key) {
            cache.bytes += data.len();
            cache.entries.push((key, data.clone()));
            while cache.entries.len() > 1 && (cache.entries.len() > CACHE_ENTRIES || cache.bytes > CACHE_BYTES) {
                let (_, old) = cache.entries.remove(0);
                cache.bytes -= old.len();
            }
        }
        Ok(data)
    }
}

/// Decrements the live-worker count even if a worker panics.
struct ActiveGuard<'a>(&'a std::sync::atomic::AtomicUsize);
impl Drop for ActiveGuard<'_> {
    fn drop(&mut self) { self.0.fetch_sub(1, std::sync::atomic::Ordering::Relaxed); }
}

fn write_all_at(file: &std::fs::File, mut data: &[u8], mut off: u64) -> std::io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !data.is_empty() {
        let n = file.seek_write(data, off)?;
        if n == 0 { return Err(std::io::ErrorKind::WriteZero.into()); }
        data = &data[n..];
        off += n as u64;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Codecs

/// `Write` sink that refuses to grow past a limit (guards against decompression bombs).
struct LimitedVec { v: Vec<u8>, limit: usize }
impl std::io::Write for LimitedVec {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        if self.v.len() + b.len() > self.limit {
            return Err(std::io::Error::other("decompressed chunk larger than declared"));
        }
        self.v.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
}

fn read_limited(mut r: impl Read, out_len: usize) -> std::io::Result<Vec<u8>> {
    let mut v = Vec::with_capacity(out_len);
    (&mut r).take(out_len as u64).read_to_end(&mut v)?;
    Ok(v)
}

/// Decompress one chunk to exactly `out_len` bytes.
fn decompress_chunk(kind: u32, input: &[u8], out_len: usize) -> Result<Vec<u8>> {
    let out = match kind {
        CT_ADC => super::adc::decompress(input, out_len)?,
        CT_ZLIB => read_limited(flate2::read::ZlibDecoder::new(input), out_len).context("zlib-Daten beschädigt")?,
        CT_BZIP2 => read_limited(bzip2::read::BzDecoder::new(input), out_len).context("bzip2-Daten beschädigt")?,
        CT_LZFSE => {
            // through a writer that stops at the declared size: a chunk cannot blow up in memory
            let mut out = LimitedVec { v: Vec::with_capacity(out_len), limit: out_len };
            lzfse_rust::LzfseRingDecoder::default().decode(&mut &input[..], &mut out).map_err(|e| anyhow!("LZFSE-Daten beschädigt: {e}"))?;
            out.v
        }
        CT_LZMA => {
            let limit = out_len + 1;
            let mut w = LimitedVec { v: Vec::with_capacity(out_len), limit };
            if input.starts_with(&[0xfd, b'7', b'z', b'X', b'Z', 0]) {
                lzma_rs::xz_decompress(&mut &input[..], &mut w).map_err(|e| anyhow!("XZ-Daten beschädigt: {e}"))?;
            } else {
                lzma_rs::lzma_decompress(&mut &input[..], &mut w).map_err(|e| anyhow!("LZMA-Daten beschädigt: {e}"))?;
            }
            w.v
        }
        other => bail!("Nicht unterstützter Chunk-Typ 0x{other:08x}"),
    };
    if out.len() < out_len {
        bail!("Die DMG ist beschädigt (Chunk entpackt nur {} von {} Bytes).", out.len(), out_len);
    }
    let mut out = out;
    out.truncate(out_len);
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Partition maps for raw disks (or as fallback for UDIF whole disks)

const GUID_HFS: [u8; 16] = [0x00, 0x53, 0x46, 0x48, 0x00, 0x00, 0xAA, 0x11, 0xAA, 0x11, 0x00, 0x30, 0x65, 0x43, 0xEC, 0xAC];
const GUID_APFS: [u8; 16] = [0xEF, 0x57, 0x34, 0x7C, 0x00, 0x00, 0xAA, 0x11, 0xAA, 0x11, 0x00, 0x30, 0x65, 0x43, 0xEC, 0xAC];

/// Find HFS+/APFS filesystems on a disk: GPT, then Apple Partition Map, then the whole device.
pub fn find_fs_partitions(disk: Arc<dyn ReadAt>) -> Vec<(String, Arc<dyn ReadAt>)> {
    let mut v = gpt_partitions(&disk);
    if v.is_empty() { v = apm_partitions(&disk); }
    if v.is_empty() && detect_fs(&*disk).is_some() { v.push(("Volume".to_string(), disk)); }
    v
}

fn sub(disk: &Arc<dyn ReadAt>, off: u64, len: u64) -> Option<Arc<dyn ReadAt>> {
    let end = off.checked_add(len)?;
    if len == 0 || end > disk.size() { return None; }
    Some(Arc::new(SubDev { inner: disk.clone(), off, len }))
}

fn gpt_partitions(disk: &Arc<dyn ReadAt>) -> Vec<(String, Arc<dyn ReadAt>)> {
    let mut out = Vec::new();
    for bs in [512u64, 4096] {
        let mut hdr = [0u8; 92];
        if disk.size() < bs + 92 || disk.read_at(bs, &mut hdr).is_err() || &hdr[..8] != b"EFI PART" { continue; }
        let (Some(lba), Some(n), Some(esz)) = (le64(&hdr, 72), le32(&hdr, 80), le32(&hdr, 84)) else { continue };
        let (n, esz) = (n.min(1024) as u64, esz as u64);
        if !(128..=4096).contains(&esz) { continue; }
        let Some(table_off) = lba.checked_mul(bs) else { continue };
        let Ok(table) = read_vec(&**disk, table_off, n * esz, 4 << 20) else { continue };
        for i in 0..n as usize {
            let e = &table[i * esz as usize..(i + 1) * esz as usize];
            if e[..16].iter().all(|&b| b == 0) { continue; }
            let (Some(first), Some(last)) = (le64(e, 32), le64(e, 40)) else { continue };
            if last < first { continue; }
            let Some(len) = (last - first + 1).checked_mul(bs) else { continue };
            let Some(dev) = first.checked_mul(bs).and_then(|o| sub(disk, o, len)) else { continue };
            let apple = e[..16] == GUID_HFS || e[..16] == GUID_APFS;
            if !apple && detect_fs(&*dev).is_none() { continue; }
            let units: Vec<u16> = e[56..128].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
            let mut name = String::from_utf16_lossy(&units);
            if name.is_empty() { name = format!("Partition {}", i + 1); }
            out.push((name, dev));
        }
        if !out.is_empty() { break; }
    }
    out
}

fn apm_partitions(disk: &Arc<dyn ReadAt>) -> Vec<(String, Arc<dyn ReadAt>)> {
    let mut out = Vec::new();
    let mut b0 = [0u8; 4];
    if disk.size() < 1024 || disk.read_at(0, &mut b0).is_err() || &b0[..2] != b"ER" { return out; }
    let dd_bs = u16::from_be_bytes([b0[2], b0[3]]) as u64;
    let mut e = [0u8; 512];
    if disk.read_at(512, &mut e).is_err() || &e[..2] != b"PM" { return out; }
    let count = be32(&e, 4).unwrap_or(0).min(256) as u64;
    for i in 1..=count {
        if disk.read_at(i * 512, &mut e).is_err() || &e[..2] != b"PM" { break; }
        let (Ok(start), Ok(blocks)) = (be32(&e, 8), be32(&e, 12)) else { break };
        let cstr = |s: &[u8]| -> String {
            s.iter().take_while(|&&c| c != 0).map(|&c| if c.is_ascii() { c as char } else { '?' }).collect()
        };
        let name = cstr(&e[16..48]);
        let ty = cstr(&e[48..80]);
        let apple = matches!(ty.as_str(), "Apple_HFS" | "Apple_HFSX" | "Apple_APFS");
        // Entry units are normally 512-byte blocks; some CD images use the driver-descriptor block size.
        let mut units = vec![512u64];
        if dd_bs > 512 && dd_bs.is_power_of_two() { units.push(dd_bs); }
        let mut chosen: Option<Arc<dyn ReadAt>> = None;
        for u in units {
            let Some(dev) = sub(disk, start as u64 * u, blocks as u64 * u) else { continue };
            if detect_fs(&*dev).is_some() { chosen = Some(dev); break; }
            if apple && chosen.is_none() { chosen = Some(dev); }
        }
        if let Some(dev) = chosen.filter(|d| apple || detect_fs(&**d).is_some()) {
            out.push((if name.is_empty() { ty } else { name }, dev));
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// In-memory device for tests.
    pub(super) struct MemDev(pub Vec<u8>);
    impl ReadAt for MemDev {
        fn read_at(&self, off: u64, buf: &mut [u8]) -> std::io::Result<()> {
            let s = self.0.get(off as usize..off as usize + buf.len()).ok_or(std::io::ErrorKind::UnexpectedEof)?;
            buf.copy_from_slice(s);
            Ok(())
        }
        fn size(&self) -> u64 { self.0.len() as u64 }
    }

    /// Patterned test data, `n` bytes.
    fn pattern(seed: u8, n: usize) -> Vec<u8> {
        (0..n).map(|i| ((i / 7) as u8).wrapping_mul(31).wrapping_add(seed) ^ (i as u8 & 0x0f)).collect()
    }

    /// Naive ADC compressor: literals plus a run-length match where possible (exercises both forms).
    fn adc_compress(d: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < d.len() {
            // use a 3-byte match of length up to 67 with offset 0 if the byte repeats
            if i > 0 && d[i] == d[i - 1] {
                let mut n = 0;
                while i + n < d.len() && d[i + n] == d[i - 1] && n < 67 { n += 1; }
                if n >= 4 {
                    out.extend_from_slice(&[0x40 | (n - 4) as u8, 0, 0]);
                    i += n;
                    continue;
                }
            }
            let n = (d.len() - i).min(128).min(1);
            out.push(0x80 | (n - 1) as u8);
            out.extend_from_slice(&d[i..i + n]);
            i += n;
        }
        out
    }

    struct TChunk { kind: u32, sectors: u64, data: Vec<u8> }

    fn mish_blob(sector_number: u64, chunks: &[TChunk], offsets: &[(u64, u64)]) -> Vec<u8> {
        let total: u64 = chunks.iter().map(|c| c.sectors).sum();
        let mut b = Vec::new();
        b.extend_from_slice(b"mish");
        b.extend_from_slice(&1u32.to_be_bytes());
        b.extend_from_slice(&sector_number.to_be_bytes());
        b.extend_from_slice(&total.to_be_bytes());
        b.extend_from_slice(&0u64.to_be_bytes());
        b.extend_from_slice(&0u32.to_be_bytes());
        b.extend_from_slice(&0u32.to_be_bytes());
        b.resize(200, 0);
        b.extend_from_slice(&(chunks.len() as u32 + 2).to_be_bytes());
        // a comment entry first
        b.extend_from_slice(&CT_COMMENT.to_be_bytes());
        b.extend_from_slice(&[0u8; 36]);
        let mut s = 0u64;
        for (c, (off, len)) in chunks.iter().zip(offsets) {
            b.extend_from_slice(&c.kind.to_be_bytes());
            b.extend_from_slice(&0u32.to_be_bytes());
            b.extend_from_slice(&s.to_be_bytes());
            b.extend_from_slice(&c.sectors.to_be_bytes());
            b.extend_from_slice(&off.to_be_bytes());
            b.extend_from_slice(&len.to_be_bytes());
            s += c.sectors;
        }
        b.extend_from_slice(&CT_END.to_be_bytes());
        b.extend_from_slice(&[0u8; 4]);
        b.extend_from_slice(&s.to_be_bytes());
        b.extend_from_slice(&[0u8; 24]);
        b
    }

    fn b64(d: &[u8]) -> String {
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut s = String::new();
        for c in d.chunks(3) {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            for k in 0..4 {
                if k <= c.len() { s.push(T[(n >> (18 - 6 * k)) as usize & 63] as char) } else { s.push('=') }
            }
        }
        s
    }

    /// Build a UDIF image: a leading junk prefix (so data fork offset != 0), the data fork, XML, koly.
    /// Each partition is (name, start sector, chunks). Returns (image, expected disk bytes per partition).
    fn build(parts: Vec<(&str, u64, Vec<TChunk>)>, with_xml: bool) -> (Vec<u8>, Vec<Vec<u8>>) {
        let prefix = 100u64;
        let mut img = vec![0xEEu8; prefix as usize];
        let mut blobs = Vec::new();
        let mut expect = Vec::new();
        for (name, start, chunks) in &parts {
            let mut offs = Vec::new();
            let mut exp = Vec::new();
            for c in chunks {
                let raw = &c.data;
                let comp: Vec<u8> = match c.kind {
                    CT_ZERO | CT_IGNORE => Vec::new(),
                    CT_RAW => raw.clone(),
                    CT_ZLIB => {
                        let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
                        e.write_all(raw).unwrap();
                        e.finish().unwrap()
                    }
                    CT_BZIP2 => {
                        let mut e = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::default());
                        e.write_all(raw).unwrap();
                        e.finish().unwrap()
                    }
                    CT_LZFSE => {
                        let mut v = Vec::new();
                        lzfse_rust::encode_bytes(raw, &mut v).unwrap();
                        v
                    }
                    CT_LZMA => {
                        let mut v = Vec::new();
                        lzma_rs::xz_compress(&mut &raw[..], &mut v).unwrap();
                        v
                    }
                    CT_ADC => adc_compress(raw),
                    _ => unreachable!(),
                };
                offs.push((img.len() as u64 - prefix, comp.len() as u64));
                img.extend_from_slice(&comp);
                if matches!(c.kind, CT_ZERO | CT_IGNORE) { exp.extend(std::iter::repeat_n(0u8, c.sectors as usize * 512)) } else { exp.extend_from_slice(raw) }
            }
            blobs.push((name.to_string(), mish_blob(*start, chunks, &offs)));
            expect.push(exp);
        }
        let data_len = img.len() as u64 - prefix;
        let mut koly = vec![0u8; 512];
        koly[..4].copy_from_slice(b"koly");
        koly[4..8].copy_from_slice(&4u32.to_be_bytes());
        koly[8..12].copy_from_slice(&512u32.to_be_bytes());
        koly[24..32].copy_from_slice(&prefix.to_be_bytes());
        koly[32..40].copy_from_slice(&data_len.to_be_bytes());
        koly[60..64].copy_from_slice(&1u32.to_be_bytes());
        koly[80..84].copy_from_slice(&2u32.to_be_bytes());
        koly[84..88].copy_from_slice(&32u32.to_be_bytes());
        let crc = crc32fast::hash(&img[prefix as usize..]);
        koly[88..92].copy_from_slice(&crc.to_be_bytes());
        if with_xml {
            let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>resource-fork</key><dict><key>blkx</key><array>");
            for (i, (n, b)) in blobs.iter().enumerate() {
                xml += &format!("<dict><key>Attributes</key><string>0x0050</string><key>CFName</key><string>{n}</string><key>Data</key><data>{}</data><key>ID</key><string>{}</string><key>Name</key><string>{n}</string></dict>", b64(b), i as i32 - 1);
            }
            xml += "</array></dict></dict></plist>";
            let xo = img.len() as u64;
            img.extend_from_slice(xml.as_bytes());
            koly[216..224].copy_from_slice(&xo.to_be_bytes());
            koly[224..232].copy_from_slice(&(xml.len() as u64).to_be_bytes());
        } else {
            // classic resource fork with one 'blkx' type
            let mut data = Vec::new();
            let mut refs = Vec::new();
            let mut names = Vec::new();
            for (i, (n, b)) in blobs.iter().enumerate() {
                refs.push((i as i16 - 1, names.len() as u16, data.len() as u32));
                names.push(n.len() as u8);
                names.extend_from_slice(n.as_bytes());
                data.extend_from_slice(&(b.len() as u32).to_be_bytes());
                data.extend_from_slice(b);
            }
            let mut map = vec![0u8; 28];
            let tl = map.len();
            map[24..26].copy_from_slice(&(tl as u16).to_be_bytes());
            map.extend_from_slice(&0u16.to_be_bytes()); // 1 type
            map.extend_from_slice(b"blkx");
            map.extend_from_slice(&(refs.len() as u16 - 1).to_be_bytes());
            map.extend_from_slice(&10u16.to_be_bytes()); // ref list right after type list (2 + 8)
            for (id, no, doff) in &refs {
                map.extend_from_slice(&id.to_be_bytes());
                map.extend_from_slice(&no.to_be_bytes());
                map.extend_from_slice(&doff.to_be_bytes());
                map.extend_from_slice(&0u32.to_be_bytes());
            }
            let nl = map.len();
            map[26..28].copy_from_slice(&(nl as u16).to_be_bytes());
            map.extend_from_slice(&names);
            let mut r = vec![0u8; 256];
            r[0..4].copy_from_slice(&256u32.to_be_bytes());
            let mo = 256 + data.len() as u32;
            r[4..8].copy_from_slice(&mo.to_be_bytes());
            r.extend_from_slice(&data);
            r.extend_from_slice(&map);
            let ro = img.len() as u64;
            img.extend_from_slice(&r);
            koly[40..48].copy_from_slice(&ro.to_be_bytes());
            koly[48..56].copy_from_slice(&(r.len() as u64).to_be_bytes());
        }
        let total: u64 = parts.iter().map(|(_, s, c)| s + c.iter().map(|c| c.sectors).sum::<u64>()).max().unwrap();
        koly[492..500].copy_from_slice(&total.to_be_bytes());
        img.extend_from_slice(&koly);
        (img, expect)
    }

    fn all_codecs() -> Vec<TChunk> {
        let ch = |kind, seed, sectors: u64| TChunk { kind, sectors, data: pattern(seed, sectors as usize * 512) };
        vec![
            ch(CT_ZLIB, 1, 4),
            ch(CT_RAW, 2, 3),
            TChunk { kind: CT_ZERO, sectors: 2, data: vec![] },
            ch(CT_BZIP2, 3, 5),
            TChunk { kind: CT_IGNORE, sectors: 1, data: vec![] },
            ch(CT_ADC, 4, 2),
            ch(CT_LZFSE, 5, 6),
            ch(CT_LZMA, 6, 7),
            ch(CT_ZLIB, 7, 1),
        ]
    }

    fn check(with_xml: bool) {
        let (img, exp) = build(vec![("disk image (Apple_HFS : 1)", 0, all_codecs()), ("free", 40, vec![TChunk { kind: CT_ZERO, sectors: 3, data: vec![] }]), ("second", 50, vec![TChunk { kind: CT_LZMA, sectors: 2, data: pattern(9, 1024) }])], with_xml);
        let file: Arc<dyn ReadAt> = Arc::new(MemDev(img));
        assert!(is_udif(&*file));
        assert!(!is_encrypted(&*file));
        let u = Udif::open(file).unwrap();
        assert_eq!(u.partitions().len(), 3);
        assert_eq!(u.partitions()[0].name, "disk image (Apple_HFS : 1)");
        assert_eq!(u.partitions()[2].start_sector, 50);
        for (i, e) in exp.iter().enumerate() {
            let d = u.partition_dev(i);
            assert_eq!(d.size(), e.len() as u64);
            let mut all = vec![0u8; e.len()];
            d.read_at(0, &mut all).unwrap();
            assert_eq!(&all, e, "partition {i}");
            // odd, chunk-spanning reads
            for (o, l) in [(1usize, 3000usize), (511, 2), (2047, 4000), (e.len() - 5, 5)] {
                if o + l > e.len() { continue; }
                let mut b = vec![0u8; l];
                d.read_at(o as u64, &mut b).unwrap();
                assert_eq!(&b[..], &e[o..o + l]);
            }
            assert!(d.read_at(e.len() as u64 - 1, &mut [0u8; 2]).is_err());
        }
        // whole disk: partition 0 at 0, gap 29..40, free 40..43, gap, second at 50..52
        let w = u.whole_disk();
        assert_eq!(w.size(), 52 * 512);
        let mut all = vec![1u8; 52 * 512];
        w.read_at(0, &mut all).unwrap();
        assert_eq!(&all[..exp[0].len()], &exp[0][..]);
        assert!(all[exp[0].len()..50 * 512].iter().all(|&b| b == 0));
        assert_eq!(&all[50 * 512..], &exp[2][..]);
        assert_eq!(u.verify_data_crc(&|_, _| {}).unwrap(), Some(true));
    }

    #[test]
    fn udif_xml_all_codecs() { check(true); }

    #[test]
    fn udif_resource_fork_all_codecs() { check(false); }

    #[test]
    fn cache_eviction_and_threads() {
        let chunks: Vec<TChunk> = (0..40).map(|i| TChunk { kind: CT_ZLIB, sectors: 8, data: pattern(i as u8, 4096) }).collect();
        let (img, exp) = build(vec![("p", 0, chunks)], true);
        let u = Udif::open(Arc::new(MemDev(img))).unwrap();
        let d = u.partition_dev(0);
        let e = Arc::new(exp[0].clone());
        let hs: Vec<_> = (0..4)
            .map(|t| {
                let (d, e) = (d.clone(), e.clone());
                std::thread::spawn(move || {
                    for k in 0..200usize {
                        let o = (k * 7919 + t * 1237) % (e.len() - 9000);
                        let mut b = vec![0u8; 9000];
                        d.read_at(o as u64, &mut b).unwrap();
                        assert_eq!(&b[..], &e[o..o + 9000]);
                    }
                })
            })
            .collect();
        for h in hs { h.join().unwrap(); }
        assert!(u.shared.cache.lock().unwrap().entries.len() <= CACHE_ENTRIES);
    }

    #[test]
    fn malformed_images_error_cleanly() {
        let (img, _) = build(vec![("p", 0, all_codecs())], true);
        // truncation at many points: open must error or reads must error, never panic
        for cut in [0usize, 10, 511, 512, img.len() / 2] {
            let mut t = img[..cut].to_vec();
            if cut >= 512 { let k = img[img.len() - 512..].to_vec(); t.extend_from_slice(&k); }
            if let Ok(u) = Udif::open(Arc::new(MemDev(t))) {
                let d = u.partition_dev(0);
                let mut b = vec![0u8; d.size() as usize];
                let _ = d.read_at(0, &mut b);
            }
        }
        // random byte flips inside the data fork / XML
        let mut seed = 12345u64;
        for _ in 0..300 {
            let mut t = img.clone();
            for _ in 0..4 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let p = (seed >> 33) as usize % t.len();
                t[p] ^= (seed >> 13) as u8 | 1;
            }
            if let Ok(u) = Udif::open(Arc::new(MemDev(t))) {
                for i in 0..u.partitions().len() {
                    let d = u.partition_dev(i);
                    let mut b = vec![0u8; d.size().min(1 << 20) as usize];
                    let _ = d.read_at(0, &mut b);
                }
                let w = u.whole_disk();
                let mut b = vec![0u8; w.size().min(1 << 20) as usize];
                let _ = w.read_at(0, &mut b);
            }
        }
        // not a dmg
        let e = Udif::open(Arc::new(MemDev(vec![0u8; 4096]))).err().unwrap().to_string();
        assert!(e.contains("Keine gültige DMG-Datei"));
        let mut enc = b"encrcdsa".to_vec();
        enc.resize(4096, 0);
        assert!(is_encrypted(&MemDev(enc.clone())));
        assert!(Udif::open(Arc::new(MemDev(enc))).err().unwrap().to_string().contains("verschlüsselt"));
        assert!(u_invalid_index_is_empty());
    }

    fn u_invalid_index_is_empty() -> bool {
        let (img, _) = build(vec![("p", 0, all_codecs())], true);
        let u = Udif::open(Arc::new(MemDev(img))).unwrap();
        u.partition_dev(99).size() == 0
    }

    fn fake_hfs(len: usize) -> Vec<u8> {
        let mut v = vec![0u8; len];
        v[1024..1026].copy_from_slice(b"H+");
        v
    }

    #[test]
    fn gpt_detection() {
        let mut d = vec![0u8; 512 * 200];
        d[512..520].copy_from_slice(b"EFI PART");
        d[512 + 72..512 + 80].copy_from_slice(&2u64.to_le_bytes());
        d[512 + 80..512 + 84].copy_from_slice(&128u32.to_le_bytes());
        d[512 + 84..512 + 88].copy_from_slice(&128u32.to_le_bytes());
        let e = 1024;
        d[e..e + 16].copy_from_slice(&GUID_HFS);
        d[e + 32..e + 40].copy_from_slice(&40u64.to_le_bytes());
        d[e + 40..e + 48].copy_from_slice(&139u64.to_le_bytes());
        for (i, c) in "disk image".encode_utf16().enumerate() { d[e + 56 + 2 * i..e + 58 + 2 * i].copy_from_slice(&c.to_le_bytes()); }
        let hfs = fake_hfs(100 * 512);
        d[40 * 512..140 * 512].copy_from_slice(&hfs);
        let v = find_fs_partitions(Arc::new(MemDev(d)));
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].0, "disk image");
        assert_eq!(v[0].1.size(), 100 * 512);
        assert!(detect_fs(&*v[0].1).is_some());
    }

    #[test]
    fn apm_detection() {
        let mut d = vec![0u8; 512 * 100];
        d[0..2].copy_from_slice(b"ER");
        d[2..4].copy_from_slice(&512u16.to_be_bytes());
        let ents = [("Apple", "Apple_partition_map", 1u32, 2u32), ("disk image", "Apple_HFS", 10, 60)];
        for (i, (n, t, s, c)) in ents.iter().enumerate() {
            let o = 512 * (i + 1);
            d[o..o + 2].copy_from_slice(b"PM");
            d[o + 4..o + 8].copy_from_slice(&2u32.to_be_bytes());
            d[o + 8..o + 12].copy_from_slice(&s.to_be_bytes());
            d[o + 12..o + 16].copy_from_slice(&c.to_be_bytes());
            d[o + 16..o + 16 + n.len()].copy_from_slice(n.as_bytes());
            d[o + 48..o + 48 + t.len()].copy_from_slice(t.as_bytes());
        }
        d[10 * 512..70 * 512].copy_from_slice(&fake_hfs(60 * 512));
        let v = find_fs_partitions(Arc::new(MemDev(d)));
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].0, "disk image");
        assert!(detect_fs(&*v[0].1).is_some());
        // bare filesystem without partition map
        let v = find_fs_partitions(Arc::new(MemDev(fake_hfs(8192))));
        assert_eq!(v.len(), 1);
        assert!(find_fs_partitions(Arc::new(MemDev(vec![0u8; 8192]))).is_empty());
    }
}
