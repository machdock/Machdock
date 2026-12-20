//! Apple Data Compression (ADC), used by old UDCO disk images (chunk type 0x80000004).
//!
//! Format: a stream of opcodes. For opcode byte `b`:
//! * `b & 0x80`: literal run of `(b & 0x7f) + 1` bytes following the opcode.
//! * `b & 0x40`: 3-byte match, length `(b & 0x3f) + 4`, offset = big-endian u16 of the next two bytes.
//! * otherwise:  2-byte match, length `((b & 0x3c) >> 2) + 3`, offset = `((b & 0x03) << 8) | next`.
//!
//! A match copies byte by byte from `out[pos - offset - 1]` (copies may overlap).

use anyhow::{bail, Result};

/// Decompress `input` into exactly `out_len` bytes (or fewer if the stream ends early, which is an error).
pub fn decompress(input: &[u8], out_len: usize) -> Result<Vec<u8>> {
    let mut out: Vec<u8> = Vec::with_capacity(out_len);
    let mut i = 0usize;
    while i < input.len() && out.len() < out_len {
        let b = input[i];
        i += 1;
        if b & 0x80 != 0 {
            let n = (b & 0x7f) as usize + 1;
            let Some(src) = input.get(i..i + n) else { bail!("ADC: Literal-Lauf über das Eingabeende hinaus") };
            let take = n.min(out_len - out.len());
            out.extend_from_slice(&src[..take]);
            i += n;
            continue;
        }
        let (len, off) = if b & 0x40 != 0 {
            let (Some(&hi), Some(&lo)) = (input.get(i), input.get(i + 1)) else { bail!("ADC: abgeschnittener Match") };
            i += 2;
            ((b & 0x3f) as usize + 4, u16::from_be_bytes([hi, lo]) as usize)
        } else {
            let Some(&lo) = input.get(i) else { bail!("ADC: abgeschnittener Match") };
            i += 1;
            (((b & 0x3c) >> 2) as usize + 3, (((b & 0x03) as usize) << 8) | lo as usize)
        };
        let dist = off + 1;
        if dist > out.len() { bail!("ADC: ungültiger Rückverweis (Offset {off} bei Position {})", out.len()); }
        let len = len.min(out_len - out.len());
        let start = out.len() - dist;
        for k in 0..len {
            let v = out[start + k];
            out.push(v);
        }
    }
    if out.len() < out_len { bail!("ADC: Daten zu kurz ({} von {} Bytes)", out.len(), out_len); }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::decompress;

    #[test]
    fn literal_only() {
        let inp = [0x82, b'a', b'b', b'c'];
        assert_eq!(decompress(&inp, 3).unwrap(), b"abc");
    }

    #[test]
    fn two_byte_match_overlapping() {
        // literal "ab", then 2-byte match len 3+1=4 (b&0x3c = 0x04), offset 1 -> copy from pos-2: "abab"
        let inp = [0x81, b'a', b'b', 0x04, 0x01];
        assert_eq!(decompress(&inp, 6).unwrap(), b"ababab");
    }

    #[test]
    fn three_byte_match() {
        // literal "xyz", then 3-byte match len (0)+4 = 4, offset 2 -> start pos-3 -> "xyzx"
        let inp = [0x82, b'x', b'y', b'z', 0x40, 0x00, 0x02];
        assert_eq!(decompress(&inp, 7).unwrap(), b"xyzxyzx");
    }

    #[test]
    fn run_of_single_byte() {
        // literal "a", then 2-byte match len 18 (0x3c -> 15+3), offset 0 -> repeat 'a'
        let inp = [0x80, b'a', 0x3c, 0x00];
        assert_eq!(decompress(&inp, 19).unwrap(), vec![b'a'; 19]);
    }

    #[test]
    fn malformed_inputs_error() {
        assert!(decompress(&[0x04, 0x05], 4).is_err()); // back-reference before start
        assert!(decompress(&[0x85, b'a'], 6).is_err()); // truncated literal
        assert!(decompress(&[0x80, b'a', 0x40, 0x00], 6).is_err()); // truncated 3-byte match
        assert!(decompress(&[0x80, b'a'], 5).is_err()); // too short
        assert!(decompress(&[], 0).unwrap().is_empty());
    }
}
