//! Reader for compiled asset catalogs (`Assets.car`): the bitmaps of named images.
//!
//! The file is a BOM container with named blocks: `FACETKEYS` maps image names to
//! key attributes, `RENDITIONS` holds one CSI record per scale / size / appearance.

use std::collections::HashMap;

/// One bitmap: straight rows, premultiplied BGRA.
#[derive(Clone)]
pub struct Bitmap {
    pub w: usize,
    pub h: usize,
    pub scale: f64,
    pub bgra: Vec<u8>,
    /// Stored as grey + alpha (monochrome artwork).
    pub gray: bool,
}

pub struct Catalog {
    data: Vec<u8>,
    blocks: Vec<(usize, usize)>,
    key_format: Vec<u32>,
    facets: HashMap<String, Vec<(u16, u16)>>,
    /// Rendition key (attribute → value, zero values left out) and block index.
    renditions: Vec<(HashMap<u32, u16>, usize)>,
}

const ATTR_APPEARANCE: u32 = 7;
const ATTR_SCALE: u32 = 12;
const ATTR_IDENTIFIER: u32 = 17;
const MAX_PIXELS: usize = 64 * 1024 * 1024;

fn be32(d: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(d.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}
fn le32(d: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(d.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}
fn be16(d: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_be_bytes(d.get(at..at.checked_add(2)?)?.try_into().ok()?) as usize)
}
fn le16(d: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(d.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

impl Catalog {
    pub fn parse(data: Vec<u8>) -> Option<Catalog> {
        if !data.starts_with(b"BOMStore") {
            return None;
        }
        let (index, vars) = (be32(&data, 16)?, be32(&data, 24)?);
        let n = be32(&data, index)?.min(data.len() / 8);
        let blocks: Vec<(usize, usize)> =
            (0..n).map_while(|i| Some((be32(&data, index + 4 + 8 * i)?, be32(&data, index + 8 + 8 * i)?))).collect();
        let mut names = HashMap::new();
        let mut p = vars + 4;
        for _ in 0..be32(&data, vars)?.min(1000) {
            let (block, len) = (be32(&data, p)?, *data.get(p + 4)? as usize);
            names.insert(String::from_utf8_lossy(data.get(p + 5..p + 5 + len)?).into_owned(), block);
            p += 5 + len;
        }
        let mut c = Catalog { data, blocks, key_format: Vec::new(), facets: HashMap::new(), renditions: Vec::new() };
        let kf = c.block(*names.get("KEYFORMAT")?)?;
        c.key_format = (0..le32(kf, 8)?.min(64)).map_while(|i| le32(kf, 12 + 4 * i).map(|v| v as u32)).collect();
        for (k, v) in c.tree(*names.get("FACETKEYS")?) {
            let (Some(k), Some(v)) = (c.block(k), c.block(v)) else { continue };
            let count = le16(v, 4).unwrap_or(0).min(64) as usize;
            let attrs = (0..count).map_while(|i| Some((le16(v, 6 + 4 * i)?, le16(v, 8 + 4 * i)?))).collect();
            c.facets.insert(String::from_utf8_lossy(k).trim_end_matches('\0').to_string(), attrs);
        }
        for (k, v) in c.tree(*names.get("RENDITIONS")?) {
            let Some(k) = c.block(k) else { continue };
            let key = c.key_format.iter().enumerate().filter_map(|(i, &a)| Some((a, le16(k, 2 * i)?))).filter(|e| e.1 != 0).collect();
            c.renditions.push((key, v));
        }
        Some(c)
    }

    fn block(&self, i: usize) -> Option<&[u8]> {
        let &(at, len) = self.blocks.get(i)?;
        self.data.get(at..at.checked_add(len)?)
    }

    /// (key block, value block) pairs of a BOM tree.
    fn tree(&self, i: usize) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        let Some(mut at) = self.block(i).filter(|b| b.starts_with(b"tree")).and_then(|b| be32(b, 8)) else { return out };
        // go down to the first leaf, then follow the forward links
        for _ in 0..32 {
            match self.block(at).map(|b| (be16(b, 0), be32(b, 12))) {
                Some((Some(0), Some(child))) => at = child,
                _ => break,
            }
        }
        for _ in 0..100_000 {
            let Some(b) = self.block(at) else { break };
            let (Some(count), Some(next)) = (be16(b, 2), be32(b, 4)) else { break };
            out.extend((0..count).map_while(|k| Some((be32(b, 16 + 8 * k)?, be32(b, 12 + 8 * k)?))));
            if next == 0 || next == at {
                break;
            }
            at = next;
        }
        out
    }

    /// All bitmaps of the named image in its light / default appearance.
    pub fn image(&self, name: &str) -> Vec<Bitmap> {
        let Some(id) = self.facets.get(name).and_then(|a| a.iter().find(|e| e.0 as u32 == ATTR_IDENTIFIER)).map(|e| e.1) else {
            return Vec::new();
        };
        self.renditions
            .iter()
            .filter(|(k, _)| k.get(&ATTR_IDENTIFIER) == Some(&id) && !k.contains_key(&ATTR_APPEARANCE))
            .filter_map(|(k, b)| {
                let mut m = self.bitmap(*b, 0)?;
                m.scale = k.get(&ATTR_SCALE).copied().unwrap_or(1).max(1) as f64;
                Some(m)
            })
            .collect()
    }

    /// The named colour in its light / default appearance.
    pub fn color(&self, name: &str) -> Option<[f64; 4]> {
        let id = self.facets.get(name)?.iter().find(|e| e.0 as u32 == ATTR_IDENTIFIER)?.1;
        let (_, b) = self.renditions.iter().find(|(k, _)| k.get(&ATTR_IDENTIFIER) == Some(&id) && !k.contains_key(&ATTR_APPEARANCE))?;
        let b = self.block(*b)?;
        // CSI header, then `RLOC`, version, colour space, number of components, doubles
        let p = b.get(184usize.checked_add(le32(b, 168)?)?..)?;
        if !b.starts_with(b"ISTC") || !p.starts_with(b"RLOC") {
            return None;
        }
        let n = le32(p, 12)?.min(5);
        let v: Vec<f64> = (0..n).map_while(|i| Some(f64::from_le_bytes(p.get(16 + 8 * i..24 + 8 * i)?.try_into().ok()?))).collect();
        match v[..] {
            [w, a] => Some([w, w, w, a]),
            [r, g, b, a] => Some([r, g, b, a]),
            _ => None,
        }
    }

    fn bitmap(&self, block: usize, depth: u32) -> Option<Bitmap> {
        let b = self.block(block)?;
        if !b.starts_with(b"ISTC") || depth > 2 {
            return None;
        }
        let (w, h) = (le32(b, 12)?, le32(b, 16)?);
        if w == 0 || h == 0 || w.checked_mul(h)? > MAX_PIXELS {
            return None;
        }
        let (tlv_len, data_len) = (le32(b, 168)?, le32(b, 180)?);
        let tlv = b.get(184..184usize.checked_add(tlv_len)?)?;
        let mut row = 0;
        let mut p = 0;
        while let (Some(tag), Some(len)) = (le32(tlv, p), le32(tlv, p + 4)) {
            let v = tlv.get(p + 8..(p + 8).checked_add(len)?)?;
            match tag {
                1007 => row = le32(v, 0)?,
                // part of a packed sheet
                1010 => return self.linked(v, w, h, depth),
                _ => {}
            }
            p += 8 + len;
        }
        let payload = b.get(184 + tlv_len..(184 + tlv_len).checked_add(data_len)?)?;
        match b.get(24..28)? {
            f @ (b"BGRA" | b" 8AG") => {
                let bpp = if f == b"BGRA" { 4 } else { 2 };
                let px = unpack(payload, w, bpp)?;
                // the newer codecs store rows without padding
                let row = if px.len() == w * h * bpp { w * bpp } else { row.max(w * bpp) };
                let mut out = Vec::with_capacity(w * h * 4);
                for y in 0..h {
                    let line = px.get(y * row..y * row + w * bpp)?;
                    if bpp == 4 {
                        out.extend_from_slice(line);
                    } else {
                        out.extend(line.as_chunks::<2>().0.iter().flat_map(|&[g, a]| [g, g, g, a]));
                    }
                }
                Some(Bitmap { w, h, scale: 1.0, bgra: out, gray: bpp == 2 })
            }
            // compressed photos are stored as they are
            b"GEPJ" | b"FIEH" => from_file_bytes(payload.get(12..).unwrap_or(payload), 1.0),
            _ => None,
        }
    }

    /// `INLK`: a rectangle inside another rendition.
    fn linked(&self, v: &[u8], w: usize, h: usize, depth: u32) -> Option<Bitmap> {
        let (x, y) = (le32(v, 8)?, le32(v, 12)?);
        let n = le32(v, 26)? / 4;
        let want: HashMap<u32, u16> =
            (0..n.min(64)).map_while(|i| Some((le16(v, 30 + 4 * i)? as u32, le16(v, 32 + 4 * i)?))).filter(|e| e.0 != 0 && e.1 != 0).collect();
        let sheet = self.renditions.iter().find(|(k, _)| *k == want)?.1;
        let s = self.bitmap(sheet, depth + 1)?;
        if x + w > s.w || y + h > s.h {
            return None;
        }
        // rectangles count from the lower left corner
        let top = s.h - y - h;
        let mut out = Vec::with_capacity(w * h * 4);
        for r in top..top + h {
            let at = (r * s.w + x) * 4;
            out.extend_from_slice(&s.bgra[at..at + w * 4]);
        }
        Some(Bitmap { w, h, scale: 1.0, bgra: out, gray: s.gray })
    }
}

/// `MLEC` container: one block or several `KCBC` chunks.
fn unpack(d: &[u8], w: usize, bpp: usize) -> Option<Vec<u8>> {
    if !d.starts_with(b"MLEC") {
        return None;
    }
    let (kind, len) = (le32(d, 8)?, le32(d, 12)?);
    let one = |b: &[u8], rows: usize| match kind {
        8 => palette(b, w, bpp),
        10 | 11 => deepmap(b, w, rows, bpp),
        _ => decode(b, kind),
    };
    let mut out = Vec::new();
    if d.get(16..20) == Some(b"KCBC") {
        let mut p = 16;
        while d.get(p..p + 4) == Some(b"KCBC") && out.len() < MAX_PIXELS * 4 {
            let (rows, n) = (le32(d, p + 12)?, le32(d, p + 16)?);
            out.extend(one(d.get(p + 20..(p + 20).checked_add(n)?)?, rows)?);
            p += 20 + n;
        }
    } else {
        out = one(d.get(16..16usize.checked_add(len)?).or(d.get(16..))?, 0)?;
    }
    Some(out)
}

/// LZFSE stream, or bare LZVN data that decodes to `n` bytes.
fn lz(b: &[u8], n: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    if b.starts_with(b"bvx") {
        return lzfse_rust::decode_bytes(b, &mut out).ok().map(|_| out);
    }
    let mut v = b"bvxn".to_vec();
    v.extend((n as u32).to_le_bytes());
    v.extend((b.len() as u32).to_le_bytes());
    v.extend(b);
    v.extend(b"bvx$");
    lzfse_rust::decode_bytes(&v, &mut out).ok().map(|_| out)
}

/// Colour table, then an index for every pixel.
fn palette(b: &[u8], w: usize, bpp: usize) -> Option<Vec<u8>> {
    let d = lz(b, 0)?;
    if le32(&d, 0)? != 0xCAFE_F00D || bpp != 4 {
        return None;
    }
    let n = le16(&d, 8)? as usize;
    let table = d.get(10..10 + 4 * n)?;
    let mut out = Vec::new();
    let size = if n > 256 { 2 } else { 1 };
    for i in d.get(10 + 4 * n..)?.chunks_exact(size) {
        let k = i[0] as usize | if size == 2 { (i[1] as usize) << 8 } else { 0 };
        // the table has alpha first
        out.extend(table.get(4 * k..4 * k + 4).unwrap_or(&[0; 4]).iter().rev());
    }
    (out.len() % (w * 4) == 0).then_some(out)
}

/// `dmp2` (with a header of its own in front) and `dmap` blocks: pixels as they are, a
/// colour table, or differences to the neighbouring pixels in Y/Co/Cg.
fn deepmap(b: &[u8], w: usize, rows: usize, bpp: usize) -> Option<Vec<u8>> {
    let at = b.windows(4).take(32).position(|x| x == b"dmp2" || x == b"dmap")?;
    let b = &b[at..];
    let (version, comps) = (b[4], *b.get(7)? as usize);
    if comps != bpp {
        return None;
    }
    let (h, p) = if b.starts_with(b"dmap") { (rows, 8) } else { ((le16(b, 10)? as usize), 12) };
    if b.starts_with(b"dmp2") && (le16(b, 8)? as usize) != w || w.checked_mul(h)? > MAX_PIXELS || w * h == 0 {
        return None;
    }
    let body = |p: usize, n: usize| lz(b.get(p + 4..(p + 4).checked_add(le32(b, p)?)?)?, n);
    let k = w * h;
    match version {
        3 => body(p, k * comps).filter(|o| o.len() >= k * comps).map(|mut o| {
            o.truncate(k * comps);
            o
        }),
        4 => {
            let n = le16(b, p)? as usize;
            let table = b.get(p + 4..p + 4 + n * comps)?;
            let idx = body(p + 4 + n * comps, k)?;
            let mut out = Vec::with_capacity(k * comps);
            for &i in idx.get(..k)? {
                out.extend_from_slice(table.get(i as usize * comps..(i as usize + 1) * comps)?);
            }
            Some(out)
        }
        2 => {
            let c = comps - 1;
            let o = body(p, (k * (2 * c + 1) + h).next_multiple_of(if b.starts_with(b"dmap") { 8 } else { 16 }))?;
            let (alpha, rest) = o.split_at_checked(k)?;
            let (filters, rest) = rest.split_at_checked(h)?;
            let (hi, lo) = rest.split_at_checked(k * c)?;
            let lo = lo.get(..k * c)?;
            // sign in the lowest bit
            let diff = |i: usize| {
                let v = lo[i] as i32 | (hi[i] as i32) << 8;
                if v & 1 == 0 { v >> 1 } else { -(v >> 1) }
            };
            let mut px = vec![[0i32; 3]; k];
            for y in 0..h {
                for x in 0..w {
                    let i = y * w + x;
                    let left = if x > 0 { px[i - 1] } else { [0; 3] };
                    let up = if y > 0 { px[i - w] } else { [0; 3] };
                    let corner = if x > 0 && y > 0 { px[i - w - 1] } else { [0; 3] };
                    let guess = match filters[y] {
                        0 => [0; 3],
                        1 if (up[0] - corner[0]).abs() <= (left[0] - corner[0]).abs() => left,
                        1 | 3 => up,
                        2 => left,
                        4 => std::array::from_fn(|j| (left[j] + up[j] + 1) / 2),
                        _ => return None,
                    };
                    for j in 0..c {
                        px[i][j] = guess[j] + diff(i * c + j);
                    }
                }
            }
            let mut out = Vec::with_capacity(k * comps);
            for (p, &a) in px.iter().zip(alpha) {
                let u = |v: i32| v.clamp(0, 255) as u8;
                if c == 1 {
                    out.extend([u(p[0]), a]);
                } else if b.starts_with(b"dmap") {
                    // rounded Y/Co/Cg
                    let t = p[0] - p[2];
                    out.extend([u(t + p[1]), u(p[0] + p[2]), u(t - p[1]), a]);
                } else {
                    let t = p[0] - (p[2] >> 1);
                    let b = t - (p[1] >> 1);
                    out.extend([u(b), u(p[2] + t), u(b + p[1]), a]);
                }
            }
            Some(out)
        }
        _ => None,
    }
}

fn decode(d: &[u8], kind: usize) -> Option<Vec<u8>> {
    use std::io::Read;
    if d.starts_with(b"bvx") {
        let mut out = Vec::new();
        return lzfse_rust::decode_bytes(d, &mut out).ok().map(|_| out);
    }
    match kind {
        0 => Some(d.to_vec()),
        2 => {
            let mut out = Vec::new();
            flate2::read::GzDecoder::new(d).take(MAX_PIXELS as u64 * 4).read_to_end(&mut out).ok()?;
            Some(out)
        }
        _ => None,
    }
}

/// PNG / JPEG / ICO file contents.
pub fn from_file_bytes(b: &[u8], scale: f64) -> Option<Bitmap> {
    let img = image::load_from_memory(b).ok()?.into_rgba8();
    let (w, h) = (img.width() as usize, img.height() as usize);
    let mut bgra = img.into_raw();
    let mut gray = true;
    for p in bgra.as_chunks_mut::<4>().0 {
        let [r, g, b, a] = *p;
        gray &= r == g && g == b;
        let m = |v: u8| ((v as u32 * a as u32 + 127) / 255) as u8;
        *p = [m(b), m(g), m(r), a];
    }
    Some(Bitmap { w, h, scale, bgra, gray })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes every picture of a catalogue (`MACHDOCK_CAR`) as PNG into `MACHDOCK_CAR_OUT`.
    #[test]
    fn dump_catalogue() {
        let (Ok(car), Ok(out)) = (std::env::var("MACHDOCK_CAR"), std::env::var("MACHDOCK_CAR_OUT")) else { return };
        let c = Catalog::parse(std::fs::read(car).unwrap()).unwrap();
        for n in c.facets.keys() {
            let v = c.image(n);
            eprintln!("{n}: {:?}", v.iter().map(|b| (b.w, b.h, b.scale)).collect::<Vec<_>>());
            for b in v {
                let mut px = b.bgra.clone();
                px.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2));
                let name = n.replace(['/', ':', ' '], "_");
                image::RgbaImage::from_raw(b.w as u32, b.h as u32, px).unwrap().save(format!("{out}/{name}@{}.png", b.scale)).unwrap();
            }
        }
    }

    /// Damaged catalogues must be refused or give no picture, never crash.
    #[test]
    fn damaged_catalogues_do_not_crash() {
        assert!(Catalog::parse(Vec::new()).is_none());
        assert!(Catalog::parse(b"BOMStore".to_vec()).is_none());
        let mut seed = 0x1234_5678u32;
        for len in [8usize, 31, 32, 64, 512, 4096] {
            for _ in 0..200 {
                let mut d: Vec<u8> = (0..len)
                    .map(|_| {
                        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        // many small numbers, so that offsets stay in range
                        if seed >> 28 < 11 { 0 } else { (seed >> 16) as u8 }
                    })
                    .collect();
                d[..8].copy_from_slice(b"BOMStore");
                if let Some(c) = Catalog::parse(d) {
                    let _ = c.image("AppIcon");
                }
            }
        }
        assert!(from_file_bytes(b"kein Bild", 1.0).is_none());
    }
}
