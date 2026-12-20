//! Transparent file compression as used by HFS+ and APFS (`com.apple.decmpfs`).
//!
//! A compressed file has an empty data fork, the `com.apple.decmpfs` xattr (16-byte header
//! 'fpmc' + type + uncompressed size, optionally followed by inline data) and, for the
//! "resource fork" types, the compressed blocks in the resource fork
//! (HFS+: the real resource fork, APFS: the `com.apple.ResourceFork` xattr).
//!
//! Supported types:
//! * 1  uncompressed, inline
//! * 3  zlib, inline                 4  zlib, resource fork (classic resource-fork layout)
//! * 7  LZVN, inline                 8  LZVN, resource fork (offset table layout)
//! * 9  uncompressed, inline         10 uncompressed, resource fork (offset table layout)
//! * 11 LZFSE, inline                12 LZFSE, resource fork (offset table layout)
//! * 13/14 (LZBITMAP) are reported as unsupported.

use anyhow::{Result, anyhow, bail};
use std::io::Read;

pub const XATTR_NAME: &str = "com.apple.decmpfs";
pub const RSRC_XATTR_NAME: &str = "com.apple.ResourceFork";

const HEADER_LEN: usize = 16;
const MAGIC: &[u8; 4] = b"fpmc";
/// Uncompressed size of one block in the resource-fork based types.
const BLOCK: u64 = 0x10000;
/// Refuse absurd sizes from corrupt headers (the result is held in memory).
const MAX_UNCOMPRESSED: u64 = 4 << 30;
/// Upper bound for a single compressed block / offset table read from the resource fork.
const MAX_RSRC_CHUNK: u64 = 64 << 20;

/// Uncompressed file size stored in the decmpfs header, if the header is well-formed.
pub fn uncompressed_size(header: &[u8]) -> Option<u64> {
    if header.len() < HEADER_LEN || &header[0..4] != MAGIC {
        return None;
    }
    Some(le64(header, 8))
}


/// `header` = the com.apple.decmpfs xattr bytes ('fpmc' magic, LE u32 type, LE u64 uncompressed size, then inline data).
/// `rsrc` = the resource fork contents (HFS+: resource fork; APFS: com.apple.ResourceFork xattr data) — needed for types 4, 8, 12, 14.
pub fn decompress(header: &[u8], rsrc: Option<&dyn super::ReadAt>) -> Result<Vec<u8>> {
    let size = uncompressed_size(header).ok_or_else(|| anyhow!("decmpfs: ungültiger Komprimierungs-Header"))?;
    let typ = le32(header, 4);
    if size > MAX_UNCOMPRESSED {
        bail!("decmpfs: unplausible Dateigröße {size} Bytes");
    }
    let inline = &header[HEADER_LEN..];
    let need_rsrc = || rsrc.ok_or_else(|| anyhow!("decmpfs: Resource-Fork fehlt (Typ {typ})"));
    let mut out = match typ {
        1 | 9 => {
            // Uncompressed inline data. Tolerate a one-byte marker in front of it.
            if inline.len() as u64 == size + 1 { inline[1..].to_vec() } else { inline.to_vec() }
        }
        3 => zlib_block(inline, size)?,
        7 => lzvn_block(inline, size)?,
        11 => lzfse_block(inline, size)?,
        4 => rsrc_zlib(need_rsrc()?, size)?,
        8 | 10 | 12 => rsrc_table(need_rsrc()?, size, typ)?,
        13 | 14 => bail!("decmpfs: LZBITMAP-Komprimierung (Typ {typ}) wird nicht unterstützt"),
        5 => bail!("decmpfs: Datei ist „dataless“ (Inhalt liegt nur in der Cloud)"),
        other => bail!("decmpfs: unbekannter Komprimierungstyp {other}"),
    };
    if (out.len() as u64) < size {
        bail!("decmpfs: Daten unvollständig ({} von {size} Bytes)", out.len());
    }
    out.truncate(size as usize);
    Ok(out)
}

fn le32(b: &[u8], o: usize) -> u32 {
    let mut a = [0u8; 4];
    if let Some(s) = b.get(o..o + 4) { a.copy_from_slice(s); }
    u32::from_le_bytes(a)
}
fn le64(b: &[u8], o: usize) -> u64 {
    let mut a = [0u8; 8];
    if let Some(s) = b.get(o..o + 8) { a.copy_from_slice(s); }
    u64::from_le_bytes(a)
}
fn be32(b: &[u8], o: usize) -> u32 {
    let mut a = [0u8; 4];
    if let Some(s) = b.get(o..o + 4) { a.copy_from_slice(s); }
    u32::from_be_bytes(a)
}

fn read_vec(dev: &dyn super::ReadAt, off: u64, len: u64) -> Result<Vec<u8>> {
    if len > MAX_RSRC_CHUNK || off.checked_add(len).is_none_or(|e| e > dev.size()) {
        bail!("decmpfs: Resource-Fork-Verweis außerhalb der Daten");
    }
    let mut v = vec![0u8; len as usize];
    dev.read_at(off, &mut v).map_err(|e| anyhow!("decmpfs: Lesefehler im Resource-Fork: {e}"))?;
    Ok(v)
}

/// zlib block; a first byte with low nibble 0xF marks data stored without compression.
fn zlib_block(data: &[u8], max: u64) -> Result<Vec<u8>> {
    match data.first() {
        None => Ok(Vec::new()),
        Some(b) if b & 0x0F == 0x0F => Ok(data[1..].to_vec()),
        Some(_) => {
            let mut out = Vec::with_capacity(max.min(BLOCK * 16) as usize);
            flate2::read::ZlibDecoder::new(data)
                .take(max)
                .read_to_end(&mut out)
                .map_err(|e| anyhow!("decmpfs: zlib-Daten defekt: {e}"))?;
            Ok(out)
        }
    }
}

/// LZVN block; a first byte 0x06 (the end-of-stream opcode) marks data stored without compression.
fn lzvn_block(data: &[u8], max: u64) -> Result<Vec<u8>> {
    match data.first() {
        None => Ok(Vec::new()),
        Some(0x06) => Ok(data[1..].to_vec()),
        Some(_) => lzvn_decode(data, max),
    }
}

/// LZFSE stream ("bvx2"/"bvx1"/"bvxn"/"bvx-" blocks ending in "bvx$").
fn lzfse_block(data: &[u8], max: u64) -> Result<Vec<u8>> {
    if data.is_empty() {
        return Ok(Vec::new());
    }
    if data.len() >= 3 && &data[..3] == b"bvx" {
        let mut out = Capped { v: Vec::with_capacity(max.min(BLOCK * 16) as usize), limit: max.max(BLOCK * 16) as usize };
        lzfse_rust::LzfseRingDecoder::default().decode(&mut &data[..], &mut out).map_err(|e| anyhow!("decmpfs: LZFSE-Daten defekt: {e}"))?;
        return Ok(out.v);
    }
    if data[0] == 0x06 || data[0] == 0xFF {
        // Stored block with a "not compressed" marker byte.
        return Ok(data[1..].to_vec());
    }
    bail!("decmpfs: LZFSE-Daten defekt (kein Blockkopf)")
}

/// Type 4: zlib blocks in a classic resource fork.
/// Layout: 256-byte resource header (BE: data offset, map offset, data length, map length),
/// at the data offset a BE u32 resource length, then the 'cmpf' resource:
/// LE u32 block count, then (offset, size) LE pairs relative to data_offset + 4.
fn rsrc_zlib(rsrc: &dyn super::ReadAt, size: u64) -> Result<Vec<u8>> {
    let hdr = read_vec(rsrc, 0, 16.min(rsrc.size()))?;
    if hdr.len() < 16 {
        bail!("decmpfs: Resource-Fork zu kurz");
    }
    let base = be32(&hdr, 0) as u64 + 4;
    let cnt = le32(&read_vec(rsrc, base, 4)?, 0) as u64;
    let expected = size.div_ceil(BLOCK);
    if cnt > expected + 1 || cnt > (rsrc.size() / 8) {
        bail!("decmpfs: Blocktabelle im Resource-Fork unplausibel");
    }
    let table = read_vec(rsrc, base + 4, cnt * 8)?;
    let mut out = Vec::with_capacity(size.min(MAX_RSRC_CHUNK) as usize);
    for i in 0..cnt as usize {
        let off = le32(&table, i * 8) as u64;
        let len = le32(&table, i * 8 + 4) as u64;
        let blk = read_vec(rsrc, base + off, len)?;
        let want = (size - (out.len() as u64).min(size)).min(BLOCK);
        out.extend_from_slice(&zlib_block(&blk, want)?);
        if out.len() as u64 >= size {
            break;
        }
    }
    Ok(out)
}

/// Types 8/10/12: LE u32 offset table at the start of the resource data, the first entry being
/// the table size in bytes; block i spans offsets[i]..offsets[i+1]; each block is 64 KiB uncompressed.
fn rsrc_table(rsrc: &dyn super::ReadAt, size: u64, typ: u32) -> Result<Vec<u8>> {
    let first = le32(&read_vec(rsrc, 0, 4)?, 0) as u64;
    if first < 4 || first % 4 != 0 {
        bail!("decmpfs: Blocktabelle im Resource-Fork unplausibel");
    }
    let table = read_vec(rsrc, 0, first)?;
    let offs: Vec<u64> = (0..table.len() / 4).map(|i| le32(&table, i * 4) as u64).collect();
    let nblocks = offs.len() - 1;
    if (nblocks as u64) < size.div_ceil(BLOCK) {
        bail!("decmpfs: Blocktabelle im Resource-Fork zu kurz");
    }
    let mut out = Vec::with_capacity(size.min(MAX_RSRC_CHUNK) as usize);
    for i in 0..nblocks {
        if out.len() as u64 >= size {
            break;
        }
        let (a, b) = (offs[i], offs[i + 1]);
        if b < a {
            bail!("decmpfs: Blocktabelle im Resource-Fork unplausibel");
        }
        let blk = read_vec(rsrc, a, b - a)?;
        let want = (size - out.len() as u64).min(BLOCK);
        let dec = match typ {
            8 => lzvn_block(&blk, want)?,
            12 => lzfse_block(&blk, want)?,
            _ => blk,
        };
        out.extend_from_slice(&dec);
    }
    Ok(out)
}

/// Native LZVN decoder (the LZ77 variant used for small blocks in LZFSE and by decmpfs types 7/8).
/// Stops at the end-of-stream opcode, at the end of the input, or after `max` output bytes.
pub fn lzvn_decode(src: &[u8], max: u64) -> Result<Vec<u8>> {
    let max = max as usize;
    let mut out: Vec<u8> = Vec::with_capacity(max.min(BLOCK as usize * 4));
    let mut i = 0usize;
    let mut d: usize = 0; // previous match distance
    let bad = || anyhow!("decmpfs: LZVN-Daten defekt");
    let byte = |j: usize| src.get(j).copied().ok_or_else(bad);
    while i < src.len() && out.len() < max {
        let op = src[i];
        let (lit, mlen, dist, hdr): (usize, usize, Option<usize>, usize);
        match op {
            0x06 => break, // end of stream
            0x0E | 0x16 => { i += 1; continue; } // nop
            0x70..=0x7F | 0xD0..=0xDF => return Err(bad()),
            0x1E | 0x26 | 0x2E | 0x36 | 0x3E => return Err(bad()),
            0xA0..=0xBF => {
                // medium distance: 101LLMMM DDDDDDMM DDDDDDDD
                let b1 = byte(i + 1)? as usize;
                let b2 = byte(i + 2)? as usize;
                lit = ((op >> 3) & 3) as usize;
                mlen = ((((op & 7) as usize) << 2) | (b1 & 3)) + 3;
                dist = Some((b2 << 6) | (b1 >> 2));
                hdr = 3;
            }
            0xE0 => { lit = byte(i + 1)? as usize + 16; mlen = 0; dist = None; hdr = 2; }
            0xE1..=0xEF => { lit = (op & 0x0F) as usize; mlen = 0; dist = None; hdr = 1; }
            0xF0 => { lit = 0; mlen = byte(i + 1)? as usize + 16; dist = None; hdr = 2; }
            0xF1..=0xFF => { lit = 0; mlen = (op & 0x0F) as usize; dist = None; hdr = 1; }
            _ => {
                lit = (op >> 6) as usize;
                mlen = ((op >> 3) & 7) as usize + 3;
                match op & 7 {
                    6 => { dist = None; hdr = 1; } // previous distance
                    7 => {
                        dist = Some(byte(i + 1)? as usize | (byte(i + 2)? as usize) << 8);
                        hdr = 3;
                    }
                    _ => {
                        dist = Some((((op & 7) as usize) << 8) | byte(i + 1)? as usize);
                        hdr = 2;
                    }
                }
            }
        }
        i += hdr;
        if lit > 0 {
            let s = src.get(i..i + lit).ok_or_else(bad)?;
            out.extend_from_slice(s);
            i += lit;
        }
        if let Some(nd) = dist {
            d = nd;
        }
        if mlen > 0 {
            if d == 0 || d > out.len() {
                return Err(bad());
            }
            let start = out.len() - d;
            for k in 0..mlen {
                let c = out[start + k];
                out.push(c);
            }
        }
    }
    out.truncate(max);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dmgfs::ReadAt;
    use std::io::Write;

    struct Mem(Vec<u8>);
    impl ReadAt for Mem {
        fn read_at(&self, off: u64, buf: &mut [u8]) -> std::io::Result<()> {
            let s = self.0.get(off as usize..off as usize + buf.len()).ok_or(std::io::ErrorKind::UnexpectedEof)?;
            buf.copy_from_slice(s);
            Ok(())
        }
        fn size(&self) -> u64 { self.0.len() as u64 }
    }

    fn header(typ: u32, size: u64, inline: &[u8]) -> Vec<u8> {
        let mut h = b"fpmc".to_vec();
        h.extend_from_slice(&typ.to_le_bytes());
        h.extend_from_slice(&size.to_le_bytes());
        h.extend_from_slice(inline);
        h
    }
    fn sample(n: usize) -> Vec<u8> {
        (0..n).map(|i| ((i * 7) % 251) as u8 ^ ((i / 1000) as u8)).collect()
    }
    fn zlib(d: &[u8]) -> Vec<u8> {
        let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(d).unwrap();
        e.finish().unwrap()
    }
    fn lzfse(d: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        lzfse_rust::encode_bytes(d, &mut out).unwrap();
        out
    }
    /// Offset-table resource fork (types 8/10/12).
    fn table_rsrc(blocks: &[Vec<u8>]) -> Vec<u8> {
        let tsize = (blocks.len() + 1) * 4;
        let mut offs = vec![tsize as u32];
        let mut body = Vec::new();
        for b in blocks {
            body.extend_from_slice(b);
            offs.push((tsize + body.len()) as u32);
        }
        let mut r: Vec<u8> = offs.iter().flat_map(|o| o.to_le_bytes()).collect();
        r.extend_from_slice(&body);
        r
    }

    #[test]
    fn type1_and_9() {
        let h = header(1, 5, b"hello");
        assert_eq!(decompress(&h, None).unwrap(), b"hello");
        assert_eq!(uncompressed_size(&h), Some(5));
        let h = header(9, 3, b"abc");
        assert_eq!(decompress(&h, None).unwrap(), b"abc");
    }

    #[test]
    fn type3_zlib_and_stored() {
        let d = sample(3000);
        assert_eq!(decompress(&header(3, d.len() as u64, &zlib(&d)), None).unwrap(), d);
        let mut stored = vec![0xFF];
        stored.extend_from_slice(b"raw!");
        assert_eq!(decompress(&header(3, 4, &stored), None).unwrap(), b"raw!");
    }

    #[test]
    fn type4_zlib_rsrc() {
        let d = sample(150_000);
        let blocks: Vec<Vec<u8>> = d.chunks(BLOCK as usize).enumerate().map(|(i, c)| {
            if i == 1 { let mut s = vec![0xFF]; s.extend_from_slice(c); s } else { zlib(c) }
        }).collect();
        // cmpf resource: count, (off,size) pairs relative to data_offset+4, then blocks
        let mut cmpf = (blocks.len() as u32).to_le_bytes().to_vec();
        let mut off = 4 + blocks.len() * 8;
        for b in &blocks {
            cmpf.extend_from_slice(&(off as u32).to_le_bytes());
            cmpf.extend_from_slice(&(b.len() as u32).to_le_bytes());
            off += b.len();
        }
        for b in &blocks { cmpf.extend_from_slice(b); }
        let mut r = vec![0u8; 256];
        r[0..4].copy_from_slice(&256u32.to_be_bytes());
        r[8..12].copy_from_slice(&((cmpf.len() + 4) as u32).to_be_bytes());
        r.extend_from_slice(&(cmpf.len() as u32).to_be_bytes());
        r.extend_from_slice(&cmpf);
        let m = Mem(r);
        assert_eq!(decompress(&header(4, d.len() as u64, &[]), Some(&m)).unwrap(), d);
        assert!(decompress(&header(4, d.len() as u64, &[]), None).is_err());
    }

    #[test]
    fn lzvn_literal_only_and_match() {
        // sml_l: 0xE5 = 5 literals, then sml_d with L=0,M=3,D=5 (0b00_000_000, 5), lrg_l, eos.
        let mut s = vec![0xE5, b'a', b'b', b'c', b'd', b'e', 0x00, 5, 0xE0, 0];
        s.extend_from_slice(&[b'x'; 16]);
        s.extend_from_slice(&[0x06, 0, 0, 0, 0, 0, 0, 0]);
        let mut want = b"abcdeabc".to_vec();
        want.extend_from_slice(&[b'x'; 16]);
        assert_eq!(decompress(&header(7, want.len() as u64, &s), None).unwrap(), want);
        // stored variant
        assert_eq!(decompress(&header(7, 3, &[0x06, 1, 2, 3]), None).unwrap(), vec![1, 2, 3]);
        // corrupt: match before any output
        assert!(decompress(&header(7, 10, &[0x00, 5, 0x06, 0, 0, 0, 0, 0, 0, 0]), None).is_err());
    }

    #[test]
    fn lzvn_matches_reference_encoder() {
        // The LZFSE encoder emits a single "bvxn" (LZVN) block for small inputs.
        let d: Vec<u8> = b"The quick brown fox jumps over the lazy dog. ".iter().cycle().take(2000).copied().collect();
        let enc = lzfse(&d);
        assert_eq!(&enc[..4], b"bvxn");
        let n_payload = le32(&enc, 8) as usize;
        let payload = &enc[12..12 + n_payload];
        assert_eq!(lzvn_decode(payload, d.len() as u64).unwrap(), d);
        // type 7 inline and type 8 in resource fork
        assert_eq!(decompress(&header(7, d.len() as u64, payload), None).unwrap(), d);
        let r = Mem(table_rsrc(&[payload.to_vec()]));
        assert_eq!(decompress(&header(8, d.len() as u64, &[]), Some(&r)).unwrap(), d);
    }

    #[test]
    fn type11_and_12_lzfse() {
        let d = sample(200_000);
        assert_eq!(decompress(&header(11, 1000, &lzfse(&d[..1000])), None).unwrap(), &d[..1000]);
        let blocks: Vec<Vec<u8>> = d.chunks(BLOCK as usize).map(lzfse).collect();
        let r = Mem(table_rsrc(&blocks));
        assert_eq!(decompress(&header(12, d.len() as u64, &[]), Some(&r)).unwrap(), d);
    }

    #[test]
    fn type10_raw_rsrc() {
        let d = sample(70_000);
        let blocks: Vec<Vec<u8>> = d.chunks(BLOCK as usize).map(|c| c.to_vec()).collect();
        let r = Mem(table_rsrc(&blocks));
        assert_eq!(decompress(&header(10, d.len() as u64, &[]), Some(&r)).unwrap(), d);
    }

    #[test]
    fn malformed() {
        assert!(decompress(b"nope", None).is_err());
        assert!(decompress(&header(3, 100, &[0x78, 0x9c, 1, 2, 3]), None).is_err());
        assert!(decompress(&header(14, 10, &[]), None).is_err());
        let r = Mem(vec![0xFF; 8]);
        assert!(decompress(&header(12, 10, &[]), Some(&r)).is_err());
        assert!(decompress(&header(1, u64::MAX, &[]), None).is_err());
    }
}

/// Collects decompressed bytes up to a limit, so that crafted data cannot fill the memory.
struct Capped {
    v: Vec<u8>,
    limit: usize,
}

impl std::io::Write for Capped {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        if self.v.len() + b.len() > self.limit {
            return Err(std::io::Error::other("mehr Daten als angegeben"));
        }
        self.v.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
