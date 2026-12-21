//! The archive AirDrop sends files in: a cpio stream ("odc" or "newc"), gzip-compressed by the caller.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const MAX_ODC: u64 = 0o77_777_777_777;

fn bad(m: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, m.into())
}

fn header<W: Write>(w: &mut W, ino: u32, mode: u32, nlink: u32, mtime: u64, name: &str, size: u64) -> io::Result<()> {
    if size > MAX_ODC {
        return Err(bad(format!("„{name}“ ist größer als 8 GB; das Archivformat von AirDrop fasst das nicht")));
    }
    write!(
        w,
        "070707{:06o}{:06o}{:06o}{:06o}{:06o}{:06o}{:06o}{:011o}{:06o}{:011o}",
        0,
        ino & 0o777_777,
        mode,
        0,
        0,
        nlink,
        0,
        mtime & MAX_ODC,
        name.len() + 1,
        size
    )?;
    w.write_all(name.as_bytes())?;
    w.write_all(&[0])
}

fn mtime(m: &fs::Metadata) -> u64 {
    m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
}

fn add<W: Write>(w: &mut W, path: &Path, name: &str, ino: &mut u32, progress: &mut dyn FnMut(u64)) -> io::Result<()> {
    let m = fs::metadata(path)?;
    *ino += 1;
    if m.is_dir() {
        header(w, *ino, 0o040755, 2, mtime(&m), name, 0)?;
        let mut kids: Vec<_> = fs::read_dir(path)?.filter_map(Result::ok).collect();
        kids.sort_by_key(|e| e.file_name());
        for k in kids {
            let n = k.file_name().to_string_lossy().into_owned();
            add(w, &k.path(), &format!("{name}/{n}"), ino, progress)?;
        }
        return Ok(());
    }
    header(w, *ino, 0o100644, 1, mtime(&m), name, m.len())?;
    let mut f = fs::File::open(path)?;
    let mut left = m.len();
    let mut buf = vec![0u8; 1 << 16];
    while left > 0 {
        let want = left.min(buf.len() as u64) as usize;
        let n = f.read(&mut buf[..want])?;
        if n == 0 {
            // the file shrank while it was read: the header already promised the size
            buf[..want].fill(0);
            w.write_all(&buf[..want])?;
            left -= want as u64;
            continue;
        }
        w.write_all(&buf[..n])?;
        left -= n as u64;
        progress(n as u64);
    }
    Ok(())
}

/// Bytes of all files below `roots` (what `write_archive` reports to `progress` in total).
pub fn total_size(roots: &[PathBuf]) -> u64 {
    fn one(p: &Path) -> u64 {
        match fs::metadata(p) {
            Ok(m) if m.is_dir() => fs::read_dir(p).map_or(0, |d| d.filter_map(Result::ok).map(|e| one(&e.path())).sum()),
            Ok(m) => m.len(),
            Err(_) => 0,
        }
    }
    roots.iter().map(|p| one(p)).sum()
}

/// Writes `roots` (files or folders) as `./name` entries.
pub fn write_archive<W: Write>(mut w: W, roots: &[PathBuf], progress: &mut dyn FnMut(u64)) -> io::Result<W> {
    let mut ino = 0;
    header(&mut w, 0, 0o040755, 2, 0, ".", 0)?;
    for p in roots {
        let name = p.file_name().ok_or_else(|| bad("Datei ohne Namen"))?.to_string_lossy().into_owned();
        add(&mut w, p, &format!("./{name}"), &mut ino, progress)?;
    }
    header(&mut w, 0, 0, 1, 0, "TRAILER!!!", 0)?;
    Ok(w)
}

/// A name from the archive as a path below the target folder: no way out of it, no characters Windows rejects.
fn clean(name: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for part in name.split(['/', '\\']) {
        match part {
            "" | "." => continue,
            ".." => return None,
            _ => {}
        }
        let mut s: String = part.chars().map(|c| if c < ' ' || "<>:\"|?*".contains(c) { '_' } else { c }).collect();
        while s.ends_with(['.', ' ']) {
            s.pop();
        }
        if s.is_empty() {
            s.push('_');
        }
        let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
        let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit());
        if reserved {
            s.insert(0, '_');
        }
        out.push(s);
    }
    if out.is_empty() || out.len() > 64 { None } else { Some(out) }
}

/// A name in `dir` that is still free: `Bild.jpg`, `Bild (2).jpg` …
fn free_name(dir: &Path, name: &str) -> String {
    if !dir.join(name).exists() {
        return name.to_string();
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    (2..).map(|n| format!("{stem} ({n}){ext}")).find(|n| !dir.join(n).exists()).unwrap_or_default()
}

fn exact<R: Read>(r: &mut R, n: usize) -> io::Result<Vec<u8>> {
    let mut b = vec![0u8; n];
    r.read_exact(&mut b)?;
    Ok(b)
}

fn num(b: &[u8], radix: u32) -> io::Result<u64> {
    std::str::from_utf8(b).ok().and_then(|s| u64::from_str_radix(s, radix).ok()).ok_or_else(|| bad("beschädigtes Archiv"))
}

fn skip<R: Read>(r: &mut R, n: u64) -> io::Result<()> {
    let got = io::copy(&mut r.take(n), &mut io::sink())?;
    if got == n { Ok(()) } else { Err(io::ErrorKind::UnexpectedEof.into()) }
}

/// Unpacks into `dir` and returns the top-level files and folders it made. `progress` gets the bytes
/// written and may stop the unpacking with an error. After an error nothing of the archive is left behind.
pub fn extract<R: Read>(r: R, dir: &Path, progress: &mut dyn FnMut(u64) -> io::Result<()>) -> io::Result<Vec<PathBuf>> {
    let mut made = Vec::new();
    match extract_into(r, dir, progress, &mut made) {
        Ok(()) => Ok(made),
        Err(e) => {
            for p in &made {
                let _ = if p.is_dir() { fs::remove_dir_all(p) } else { fs::remove_file(p) };
            }
            Err(e)
        }
    }
}

fn extract_into<R: Read>(mut r: R, dir: &Path, progress: &mut dyn FnMut(u64) -> io::Result<()>, made: &mut Vec<PathBuf>) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let mut tops: HashMap<String, String> = HashMap::new();
    let mut buf = vec![0u8; 1 << 16];
    for _ in 0..100_000 {
        let magic = exact(&mut r, 6)?;
        let (mode, size, name, pad) = match &magic[..] {
            b"070707" => {
                let h = exact(&mut r, 70)?;
                let (mode, name_len, size) = (num(&h[12..18], 8)?, num(&h[53..59], 8)?, num(&h[59..70], 8)?);
                (mode, size, exact(&mut r, name_len.min(4096) as usize)?, 0)
            }
            b"070701" | b"070702" => {
                let h = exact(&mut r, 104)?;
                let (mode, size, name_len) = (num(&h[8..16], 16)?, num(&h[48..56], 16)?, num(&h[88..96], 16)?);
                let name = exact(&mut r, name_len.min(4096) as usize)?;
                if name.starts_with(b"TRAILER!!!") {
                    return Ok(());
                }
                skip(&mut r, (4 - (110 + name_len) % 4) % 4)?;
                (mode, size, name, (4 - size % 4) % 4)
            }
            _ => return Err(bad("kein cpio-Archiv")),
        };
        let name = String::from_utf8_lossy(&name).trim_end_matches('\0').to_string();
        if name == "TRAILER!!!" {
            return Ok(());
        }
        let kind = mode & 0o170000;
        let parts = if kind == 0o040000 || kind == 0o100000 { clean(&name) } else { None };
        let Some(mut parts) = parts else {
            skip(&mut r, size + pad)?;
            continue;
        };
        // the first part is renamed once if something of that name is already there
        let top = match tops.get(&parts[0]) {
            Some(t) => t.clone(),
            None => {
                let t = free_name(dir, &parts[0]);
                tops.insert(parts[0].clone(), t.clone());
                made.push(dir.join(&t));
                t
            }
        };
        parts[0] = top;
        let path = parts.iter().fold(dir.to_path_buf(), |p, s| p.join(s));
        if kind == 0o040000 {
            fs::create_dir_all(&path)?;
            skip(&mut r, size + pad)?;
            continue;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut f = fs::File::create(&path)?;
        let mut left = size;
        while left > 0 {
            let want = left.min(buf.len() as u64) as usize;
            r.read_exact(&mut buf[..want])?;
            f.write_all(&buf[..want])?;
            left -= want as u64;
            progress(want as u64)?;
        }
        skip(&mut r, pad)?;
    }
    Err(bad("zu viele Einträge im Archiv"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("machdock-cpio-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn airdrop_cpio_round_trip() {
        let src = tmp("src");
        fs::write(src.join("a.txt"), b"Hallo").unwrap();
        fs::create_dir_all(src.join("Ordner/tief")).unwrap();
        fs::write(src.join("Ordner/tief/b.bin"), vec![7u8; 100_000]).unwrap();
        let roots = vec![src.join("a.txt"), src.join("Ordner")];
        let mut sent = 0;
        let data = write_archive(Vec::new(), &roots, &mut |n| sent += n).unwrap();
        assert_eq!(sent, 100_005);
        assert_eq!(total_size(&roots), 100_005);
        let dst = tmp("dst");
        fs::write(dst.join("a.txt"), b"schon da").unwrap();
        let made = extract(&data[..], &dst, &mut |_| Ok(())).unwrap();
        assert_eq!(made, vec![dst.join("a (2).txt"), dst.join("Ordner")]);
        assert_eq!(fs::read(dst.join("a (2).txt")).unwrap(), b"Hallo");
        assert_eq!(fs::read(dst.join("a.txt")).unwrap(), b"schon da");
        assert_eq!(fs::read(dst.join("Ordner/tief/b.bin")).unwrap().len(), 100_000);
        let _ = fs::remove_dir_all(src);
        let _ = fs::remove_dir_all(dst);
    }

    #[test]
    fn airdrop_cpio_rejects_paths_out_of_the_folder() {
        assert_eq!(clean("./../x"), None);
        assert_eq!(clean("/etc/passwd"), Some(vec!["etc".into(), "passwd".into()]));
        assert_eq!(clean("./C:\\Windows\\x"), Some(vec!["C_".into(), "Windows".into(), "x".into()]));
        assert_eq!(clean("./con.txt"), Some(vec!["_con.txt".into()]));
        let mut a = Vec::new();
        header(&mut a, 1, 0o100644, 1, 0, "../raus.txt", 3).unwrap();
        a.extend_from_slice(b"abc");
        header(&mut a, 2, 0o120777, 1, 0, "./link", 4).unwrap();
        a.extend_from_slice(b"ziel");
        header(&mut a, 0, 0, 1, 0, "TRAILER!!!", 0).unwrap();
        let dst = tmp("evil");
        assert!(extract(&a[..], &dst, &mut |_| Ok(())).unwrap().is_empty());
        assert_eq!(fs::read_dir(&dst).unwrap().count(), 0);
        let _ = fs::remove_dir_all(dst);
    }

    #[test]
    fn airdrop_cpio_reads_newc() {
        let mut a = Vec::new();
        let name = b"./n.txt\0";
        a.extend_from_slice(format!("070701{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}", 1, 0o100644, 0, 0, 1, 0, 5, 0, 0, 0, 0, name.len(), 0).as_bytes());
        a.extend_from_slice(name);
        a.extend(std::iter::repeat_n(0, (4 - (110 + name.len()) % 4) % 4));
        a.extend_from_slice(b"12345\0\0\0");
        let t = b"TRAILER!!!\0";
        a.extend_from_slice(format!("070701{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}", 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, t.len(), 0).as_bytes());
        a.extend_from_slice(t);
        let dst = tmp("newc");
        let made = extract(&a[..], &dst, &mut |_| Ok(())).unwrap();
        assert_eq!(fs::read(&made[0]).unwrap(), b"12345");
        let _ = fs::remove_dir_all(dst);
    }

    #[test]
    fn stopped_unpacking_leaves_nothing_behind() {
        let dst = std::env::temp_dir().join(format!("machdock-cpio-stop-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dst);
        // one file of 5 bytes in the old format, then the trailer is missing: the archive ends early
        let mut a = Vec::new();
        a.extend_from_slice(format!("070707{:06o}{:06o}{:06o}{:06o}{:06o}{:06o}{:06o}{:011o}{:06o}{:011o}", 0, 0, 0o100644, 0, 0, 1, 0, 0, 6, 5).as_bytes());
        a.extend_from_slice(b"a.txt\0hello");
        assert!(extract(&a[..], &dst, &mut |_| Ok(())).is_err());
        assert!(!dst.join("a.txt").exists());
        // the receiver may stop it too
        assert!(extract(&a[..], &dst, &mut |_| Err(io::Error::other("voll"))).is_err());
        assert!(!dst.join("a.txt").exists());
        let _ = fs::remove_dir_all(&dst);
    }
}
